// SPDX-License-Identifier: MPL-2.0

//! The picture server's answers to an uploader's requests, and what the host hears of them.

use alloc::string::ToString;
use alloc::vec;

use super::*;

const TYPE: &str = "multipart/form-data; boundary=b1i7zh1cn";

/// A form as the 7610 v4.0421.4 writes it, a picture's field with its file's name.
fn posted(fields: &[(&str, &[u8])]) -> Vec<u8> {
    let mut b = Vec::new();
    for (name, value) in fields {
        let more = if *name == "ImageData" {
            "; Filename=\"Image(001).jpg\"\r\nContent-Type: image/jpeg"
        } else {
            "\r\nContent-Type: text/plain; charset=utf-8"
        };
        b.extend_from_slice(
            format!("--b1i7zh1cn\r\nContent-Disposition: form-data; name=\"{name}\"{more}\r\n\r\n").as_bytes(),
        );
        b.extend_from_slice(value);
        b.extend_from_slice(b"\r\n");
    }
    b.extend_from_slice(b"--b1i7zh1cn--\r\n");
    b
}

fn picture(data: &[u8]) -> Vec<u8> {
    posted(&[
        ("DirId", b"1"),
        ("Filename", b"Image(001).jpg"),
        ("MimeType", b"image/jpeg"),
        ("ImageData", data),
    ])
}

/// What the server answers to `body`, posted to `path`, or to a request without one.
fn ask(p: &mut Pictures, path: &str, body: Option<Vec<u8>>) -> (u16, String) {
    let r = gate::Req {
        method: String::from(if body.is_some() { "POST" } else { "GET" }),
        url: format!("{URL}{path}"),
        headers: Vec::new(),
        content_type: String::from(TYPE),
        body: body.unwrap_or_default(),
    };
    let a = p.serve(&r);
    (a.status, String::from_utf8(a.body).unwrap())
}

fn here(name: &str, data: &[u8]) -> Upload {
    Upload::Here {
        name: String::from(name),
        data: data.to_vec(),
    }
}

/// The way of an uploader: a name and a password, the addresses, the folders, a picture. Neither the name nor the password
/// is in anything the network says.
#[test]
fn a_picture_comes_with_any_name_and_password() {
    let mut p = Pictures::default();
    let login = posted(&[
        ("Version", b"1.0"),
        ("Username", b"ann"),
        ("Password", b"secret"),
        ("Language", b"EN"),
    ]);
    let want = "0\r\nSId=1\r\nRSURL=http://pictures.operator/addresses\r\n\
                CreateDirURL=http://pictures.operator/folder\r\nUploadURL=http://pictures.operator/upload\r\n\
                DirListURL=http://pictures.operator/folders\r\n";
    // the address with nothing after the host, and as a person may type it
    for typed in ["", "/", "/upload.php", "/album/ann?x=1"] {
        assert_eq!(
            ask(&mut p, typed, Some(login.clone())),
            (200, want.to_string()),
            "{typed}"
        );
    }
    assert_eq!(ask(&mut p, "/addresses?1", None), (200, want.to_string()));
    assert_eq!(
        ask(&mut p, "/folders?1", None).1,
        "0\r\n1\r\n2\r\nDId=1\r\nDirName=Pictures\r\n"
    );
    assert!(p.take_news().is_empty());
    // octets that look like the form's own lines, but for their boundary
    let data = b"\xFF\xD8\r\n--b1i7zh1c\r\n\r\n\0\xFF\xD9";
    assert_eq!(
        ask(&mut p, "/upload?1", Some(picture(data))),
        (200, String::from("0\r\n"))
    );
    assert_eq!(p.take_news(), [here("Image(001).jpg", data)]);
    let said = p.take_notes().concat();
    assert!(said.contains("a picture is here, 21 octets"), "{said}");
    assert!(!said.contains("ann") && !said.contains("secret"), "{said}");
    // a browser at the address
    assert_eq!(ask(&mut p, "/", None).0, 404);
}

/// A folder the phone makes is taken under its name, and is the one there is.
#[test]
fn a_new_folder_is_taken() {
    let mut p = Pictures::default();
    for (asked, told) in [
        (&b"Trip"[..], "Trip"),
        ("Übung".as_bytes(), "Übung"),
        (b" a\tb\0c ", "abc"),
        (b"", "Pictures"),
    ] {
        let a = ask(&mut p, "/folder?1", Some(posted(&[("DirName", asked)])));
        assert_eq!(a, (200, format!("0\r\nDId=1\r\nDirName={told}\r\n")));
    }
    let long = [b'x'; 1000];
    let a = ask(&mut p, "/folder?1", Some(posted(&[("DirName", &long)])));
    assert_eq!(a.1.len(), "0\r\nDId=1\r\nDirName=\r\n".len() + NAME_MAX);
}

/// A picture of the largest size is taken, one an octet larger refused, and so is a request with no picture, or with a part
/// of one: the phone hears [`REFUSED`] and goes on with its next.
#[test]
fn what_is_too_large_or_no_picture_is_refused() {
    let mut p = Pictures::default();
    let largest = vec![7; PICTURE_MAX];
    let whole = picture(&largest);
    assert!(whole.len() <= BODY_MAX, "the form around it has room");
    assert_eq!(ask(&mut p, "/upload?1", Some(whole.clone())).1, DONE);
    assert_eq!(p.take_news(), [here("Image(001).jpg", &largest)]);
    let cut = whole[..whole.len() - 5].to_vec();
    for (what, body) in [
        ("an octet more", picture(&vec![7; PICTURE_MAX + 1])),
        ("its end missing", cut),
        ("no picture in it", posted(&[("DirId", b"1"), ("Filename", b"a.jpg")])),
        ("an empty one", picture(b"")),
        ("no form", b"picture".to_vec()),
        ("nothing", Vec::new()),
    ] {
        assert_eq!(
            ask(&mut p, "/upload?1", Some(body)),
            (200, REFUSED.to_string()),
            "{what}"
        );
        assert!(p.take_news().is_empty(), "{what}");
    }
    p.take_notes();
    let a = p.too_large(BODY_MAX + 1);
    assert_eq!((a.status, a.body.as_slice()), (200, REFUSED.as_bytes()));
    assert!(p.take_notes()[0].contains("at most 1048576"));
}

/// A form whose lines are not whole, or which names no field, is none; the reader never goes past its end.
#[test]
fn a_form_is_read_to_its_end_or_not_at_all() {
    let whole = picture(b"\xFF\xD8\xFF");
    let fields = form(TYPE, &whole).unwrap();
    let names: Vec<&str> = fields.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["DirId", "Filename", "MimeType", "ImageData"]);
    let quoted = "Multipart/Form-Data; charset=utf-8; Boundary=\"b1i7zh1cn\"; x=y";
    assert_eq!(form(quoted, &whole), Some(fields));
    let end = whole.len() - "--\r\n".len();
    for n in 0..=end {
        assert_eq!(form(TYPE, &whole[..n]), None, "its first {n} octets");
    }
    assert!(form(TYPE, &whole[..end + 2]).is_some());
    for t in [
        "",
        "multipart/form-data",
        "multipart/form-data; boundary=",
        "text/plain; boundary=\"\"",
    ] {
        assert_eq!(form(t, &whole), None, "{t}");
    }
    assert_eq!(
        form(TYPE, b"--b1i7zh1cn\r\nContent-Type: a/b\r\n\r\nx\r\n--b1i7zh1cn--"),
        None
    );
    assert_eq!(form(TYPE, &posted(&[("a", b"1".as_slice()); FIELDS_MAX + 1])), None);
}

/// The host hears of a picture once its name is here, the last word alone, and once that it broke off.
#[test]
fn the_host_hears_how_far_a_picture_is() {
    let mut p = Pictures::default();
    let body = picture(&[7; 4000]);
    let up = |iss| Conn {
        state: State::Established,
        iss,
        ..Conn::default()
    };
    let coming = |done| Upload::Coming {
        name: String::from("Image(001).jpg"),
        done,
        total: 5000,
    };
    p.coming(5, &body[..100], 5000);
    assert!(p.take_news().is_empty(), "no name yet");
    for n in [900, 1700, 2500] {
        p.coming(5, &body[..n], 5000);
        p.settle(&[up(5), Conn::default()]);
    }
    assert_eq!(p.take_news(), [coming(2500)]);
    // nothing more came
    p.coming(5, &body[..2500], 5000);
    assert!(p.take_news().is_empty());
    p.settle(&[Conn::default(), up(6)]);
    p.settle(&[Conn::default(), up(6)]);
    assert_eq!(p.take_news(), [Upload::Broken]);
    // another begins while the first has not ended
    p.coming(6, &body[..1000], 5000);
    p.coming(7, &body[..1700], 5000);
    assert_eq!(p.take_news(), [coming(1000), Upload::Broken, coming(1700)]);
    // one refused once it is all here
    assert_eq!(ask(&mut p, "/upload?1", Some(body[..1700].to_vec())).1, REFUSED);
    assert_eq!(p.take_news(), [Upload::Broken]);
}

/// A host that never takes the pictures has the last of them.
#[test]
fn pictures_nobody_takes_do_not_pile_up() {
    let mut p = Pictures::default();
    for k in 0..NEWS_MAX as u8 + 2 {
        assert_eq!(ask(&mut p, "/upload?1", Some(picture(&[k + 1]))).1, DONE);
    }
    let news = p.take_news();
    assert_eq!((news.len(), &news[0]), (NEWS_MAX, &here("Image(001).jpg", &[3])));
}
