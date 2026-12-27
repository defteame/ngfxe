// SPDX-License-Identifier: MPL-2.0

//! The operator's picture server, `http://pictures.operator`: the image uploader of the 7610 and the 6600 (in Gallery)
//! posts its pictures here, and the host has them ([`Pictures::take_news`]). Nothing leaves the machine.
//!
//! The uploader gives the person's name and password to the address in its settings, reads there where to go on, asks for
//! the folders, may make one, and posts each picture in a request of its own, all of them forms (RFC 7578). The server
//! takes any name and password and says neither to anybody. It answers with a digit, `DONE` or `REFUSED`, and lines of
//! `Key=value` \[C:fw 7610 v4.0421.4\]. At `REFUSED` the phone goes on with the next picture and says at the end how many it
//! couldn't upload; at an HTTP error it asks whether to connect again and leaves the others \[C:run\].
//!
//! The server keeps nothing: there is one folder, [`FOLDER`], and one the phone makes is that one under another name.
//! What the host has yet to hear is no state.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::upload::Upload;

use crate::tcp::{Conn, State};
use crate::{gate, http};

/// The server's host name.
pub const HOST: &str = "pictures.operator";
/// Its address as a person types it into the uploader's settings.
pub const URL: &str = "http://pictures.operator";
/// The folder every picture goes to.
pub const FOLDER: &str = "Pictures";
/// The largest picture, octets \[S\]: over a megapixel, and two or three times the 7610's own largest.
pub const PICTURE_MAX: usize = 1024 * 1024;
/// The largest request: the picture, and the form around it.
pub const BODY_MAX: usize = PICTURE_MAX + 4096;
/// The longest name of a file or a folder kept, characters \[S\].
const NAME_MAX: usize = 200;
/// Most fields of a form read \[S\]; the uploader sends four at most.
const FIELDS_MAX: usize = 16;
/// Pictures kept until the host takes them (at every stop), at most \[S\].
const NEWS_MAX: usize = 8;

/// An answer's first line: it is done.
const DONE: &str = "0\r\n";
/// An answer's first line: it isn't.
const REFUSED: &str = "1\r\n";

/// The server: what the host has yet to hear.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Pictures {
    /// The picture coming now: its connection (its initial sequence number), its file's name and how much of its request
    /// was here when the host was last told.
    coming: Option<(u32, String, usize)>,
    /// What the host has to hear, in order.
    news: Vec<Upload>,
    /// What the server did, for the network's notes.
    notes: Vec<String>,
}

/// The fields of the form `body` of `content_type` (RFC 7578), each with its value; none where it is no form or its end
/// is missing.
fn form<'a>(content_type: &str, body: &'a [u8]) -> Option<Vec<(String, &'a [u8])>> {
    let key = "boundary=";
    let at = content_type.to_ascii_lowercase().find(key)? + key.len();
    let boundary = content_type.get(at..)?.split(';').next()?.trim().trim_matches('"');
    if boundary.is_empty() {
        return None;
    }
    let between = format!("\r\n--{boundary}");
    let mut rest = body.strip_prefix(between.get(2..)?.as_bytes())?;
    let mut fields = Vec::new();
    loop {
        if rest.starts_with(b"--") {
            return Some(fields);
        }
        rest = rest.strip_prefix(b"\r\n")?;
        let head = find(rest, b"\r\n\r\n")?;
        let (lines, value) = (&rest[..head], &rest[head + 4..]);
        let end = find(value, between.as_bytes())?;
        if fields.len() >= FIELDS_MAX {
            return None;
        }
        fields.push((name_of(lines)?, &value[..end]));
        rest = &value[end + between.len()..];
    }
}

/// Where `what` begins in `b`.
fn find(b: &[u8], what: &[u8]) -> Option<usize> {
    b.windows(what.len()).position(|w| w == what)
}

/// The field a part's head names (`Content-Disposition: form-data; name="…"`).
fn name_of(head: &[u8]) -> Option<String> {
    let head = String::from_utf8_lossy(head);
    let words = head.split(['\r', '\n', ';']).filter_map(|w| w.split_once('='));
    let (_, field) = words
        .map(|(k, v)| (k.trim(), v.trim()))
        .find(|(k, _)| k.eq_ignore_ascii_case("name"))?;
    Some(String::from(field.trim_matches('"')))
}

/// A name the phone sent, on one line and at most [`NAME_MAX`] characters.
fn name(b: &[u8]) -> String {
    let s = String::from_utf8_lossy(b);
    s.trim().chars().filter(|c| !c.is_control()).take(NAME_MAX).collect()
}

/// The name of the file whose upload begins with `body`, once it has come.
fn file_name(body: &[u8]) -> Option<String> {
    let head = &body[..body.len().min(2048)];
    let at = find(head, b"name=\"Filename\"")?;
    let value = &head[at + find(&head[at..], b"\r\n\r\n")? + 4..];
    Some(name(&value[..find(value, b"\r\n--")?]))
}

/// Whether `r` posts something to the server.
pub(crate) fn is_for(r: &http::Request<'_>) -> bool {
    r.method == b"POST" && http::host_of(r).eq_ignore_ascii_case(HOST.as_bytes())
}

/// Whether `c` brings a request for the server, and not all of it has come.
pub(crate) fn comes(c: &Conn) -> bool {
    !c.fin_queued && http::parse_request(&c.recv).is_some_and(|r| is_for(&r))
}

impl Pictures {
    /// `done` octets of a request of `total` are here, by the connection `conn`; it begins with `body`.
    pub(crate) fn coming(&mut self, conn: u32, body: &[u8], total: usize) {
        let known = self.coming.as_ref().is_some_and(|(c, ..)| *c == conn);
        if !known {
            let Some(name) = file_name(body) else {
                return;
            };
            self.broken_off();
            self.coming = Some((conn, name, 0));
        }
        let Some((_, name, told)) = &mut self.coming else {
            return;
        };
        if core::mem::replace(told, body.len()) == body.len() {
            return;
        }
        let word = Upload::Coming {
            name: name.clone(),
            done: u32::try_from(body.len()).unwrap_or(u32::MAX),
            total: u32::try_from(total).unwrap_or(u32::MAX),
        };
        // the host hears the last one alone
        match self.news.last_mut() {
            Some(last @ Upload::Coming { .. }) => *last = word,
            _ => self.news.push(word),
        }
    }

    /// The picture that was coming stopped before its end.
    fn broken_off(&mut self) {
        if self.coming.take().is_some() {
            self.news.push(Upload::Broken);
            self.notes
                .push(String::from("the operator's picture server: a picture broke off"));
        }
    }

    /// The connections as they are now: a picture whose own is gone has broken off.
    pub(crate) fn settle(&mut self, conns: &[Conn]) {
        let up = |iss: u32| conns.iter().any(|c| c.state != State::Closed && c.iss == iss);
        if self.coming.as_ref().is_some_and(|(c, ..)| !up(*c)) {
            self.broken_off();
        }
    }

    /// What came since the last call, oldest first, for the host.
    pub fn take_news(&mut self) -> Vec<Upload> {
        core::mem::take(&mut self.news)
    }

    /// The notes since the last call.
    pub(crate) fn take_notes(&mut self) -> Vec<String> {
        core::mem::take(&mut self.notes)
    }

    /// Answers a request of `octets`, more than [`BODY_MAX`], before they come.
    pub(crate) fn too_large(&mut self, octets: usize) -> gate::Resp {
        self.notes.push(format!(
            "the operator's picture server: a picture of {octets} octets is refused: at most {PICTURE_MAX}"
        ));
        answer(REFUSED)
    }

    /// Answers the phone's request `r` to [`HOST`].
    pub fn serve(&mut self, r: &gate::Req) -> gate::Resp {
        let (_, path) = gate::split(&r.url);
        let path = path.split('?').next().unwrap_or_default();
        match (r.method.as_str(), path) {
            ("GET", "/addresses") => answer(&addresses()),
            ("GET", "/folders") => answer(&format!("{DONE}1\r\n2\r\nDId=1\r\nDirName={FOLDER}\r\n")),
            ("POST", "/folder") => {
                let fields = form(&r.content_type, &r.body).unwrap_or_default();
                let asked = value(&fields, "DirName").map(name).filter(|n| !n.is_empty());
                answer(&format!(
                    "{DONE}DId=1\r\nDirName={}\r\n",
                    asked.as_deref().unwrap_or(FOLDER)
                ))
            }
            ("POST", "/upload") => self.upload(r),
            // the address as the person typed it, whatever stands after the host
            ("POST", _) => answer(&addresses()),
            _ => {
                let mut a = answer("A phone's image uploader posts its pictures here.\r\n");
                a.status = 404;
                a
            }
        }
    }

    /// Takes a picture, or refuses it.
    fn upload(&mut self, r: &gate::Req) -> gate::Resp {
        let fields = form(&r.content_type, &r.body);
        let picture = fields.as_deref().and_then(|f| value(f, "ImageData"));
        let Some(data) = picture.filter(|d| !d.is_empty() && d.len() <= PICTURE_MAX) else {
            let n = picture.map_or(r.body.len(), <[u8]>::len);
            self.broken_off();
            self.notes.push(format!(
                "the operator's picture server: {n} octets refused: {}",
                if n > PICTURE_MAX {
                    "too large"
                } else {
                    "no whole picture"
                }
            ));
            return answer(REFUSED);
        };
        self.coming = None;
        let here = |u: &Upload| matches!(u, Upload::Here { .. });
        if self.news.iter().filter(|u| here(u)).count() >= NEWS_MAX
            && let Some(i) = self.news.iter().position(here)
        {
            self.news.remove(i);
            self.notes.push(String::from(
                "the operator's picture server: a picture dropped, never taken by the host",
            ));
        }
        self.notes.push(format!(
            "the operator's picture server: a picture is here, {} octets",
            data.len()
        ));
        self.news.push(Upload::Here {
            name: value(fields.as_deref().unwrap_or_default(), "Filename")
                .map(name)
                .unwrap_or_default(),
            data: data.to_vec(),
        });
        let mut a = answer(DONE);
        a.what = format!("a picture of {} octets", data.len());
        a
    }
}

/// The value of the field `key`, any case.
fn value<'a>(fields: &[(String, &'a [u8])], key: &str) -> Option<&'a [u8]> {
    fields
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| *v)
}

/// The answer to a name and a password, and to the request for the addresses after it: the session's number, which the
/// phone puts after a `?` to each of them.
fn addresses() -> String {
    format!(
        "{DONE}SId=1\r\nRSURL={URL}/addresses\r\nCreateDirURL={URL}/folder\r\nUploadURL={URL}/upload\r\n\
         DirListURL={URL}/folders\r\n"
    )
}

fn answer(text: &str) -> gate::Resp {
    gate::Resp::ok("text/html", Vec::from(text.as_bytes()))
}

#[cfg(test)]
mod tests;
