// SPDX-License-Identifier: MPL-2.0

//! The content rules run inside the machine, where a panic would stop the phone, so nothing the internet sends may
//! panic them. Valid pages and pictures, each also cut short at many lengths, and the fuzzer's findings go through
//! `for_phone` and `as_served` for each browser and through each picture decoder, and must return an answer. The
//! random inputs are the `gateway` harness's in `ngfxe-fuzz` (its smoke in the fast tier, libFuzzer in the long tier);
//! the named cases are inputs it found.

use ngfxe_transcode::image::{self, Image};
use ngfxe_transcode::{Profile, Upstream, as_served, for_phone, url};

fn picture() -> Image {
    let (w, h) = (97u32, 61u32);
    let mut img = Image::new(w, h);
    for y in 0..h {
        for x in 0..w {
            img.px[(y * w + x) as usize] = [
                (x * 3) as u8,
                (y * 4) as u8,
                ((x + y) * 2) as u8,
                if x % 7 == 0 { 0 } else { 255 },
            ];
        }
    }
    img
}

fn seeds() -> Vec<(&'static str, Vec<u8>)> {
    let img = picture();
    let (idx, pal, t) = image::quantize(&img, 256);
    let gif = image::gif::encode(img.w as u16, img.h as u16, &idx, &pal, t);
    let png = image::png::encode(img.w, img.h, &idx, &pal, t);
    let jpg = image::jpeg::encode(&img, 70);
    let wbmp = image::wbmp::encode(&img);
    let html = b"<!doctype html><html><head><title>T &amp; t</title><base href=\"https://a.b/c/\"><script>x<y</script>\
        <meta http-equiv=refresh content=\"0;url=next\"></head><body><main><h1>Head</h1><p>Text &eacute;&#233;&#x1F600; \
        <a href=\"x?y=1#z\">link</a><img src=\"data:,\" data-src=\"p.jpg\" alt=\"pic\"></p><ul><li>a<li>b</ul>\
        <table><tr><td>1<td>2</table><form action=/s method=post><input name=q value=v><select name=s><option>1\
        <option selected>2</select><input type=radio name=r value=a><input type=radio name=r value=b checked>\
        <input type=checkbox name=c><textarea name=t>x</textarea><button>Go</button></form><pre>a\n b</pre></main>\
        <nav><a href=/>Home</a></nav></body></html>"
        .to_vec();
    let wml = b"<?xml version=\"1.0\"?><wml><card id=\"a\" title=\"$(t)\"><p>A $$ <a href=\"#b\">b</a>\
        <input name=\"n\"/><select name=\"s\"><option value=\"1\">x</option></select>\
        <anchor>Go<go href=\"/s\" method=\"post\"><postfield name=\"n\" value=\"$(n)\"/></go></anchor></p></card>\
        <card id=\"b\"><p>B</p></card></wml>"
        .to_vec();
    vec![
        ("text/html; charset=utf-8", html.clone()),
        ("application/xhtml+xml", html.clone()),
        ("application/vnd.wap.xhtml+xml; charset=iso-8859-1", html),
        ("text/vnd.wap.wml", wml),
        (
            "text/plain; charset=windows-1251",
            b"line\n\nline two \xcf\xf0\n".to_vec(),
        ),
        ("image/gif", gif),
        ("image/png", png),
        ("image/jpeg", jpg),
        ("image/vnd.wap.wbmp", wbmp),
        ("application/octet-stream", b"\x00\x01garbage".to_vec()),
    ]
}

fn run(ct: &str, body: &[u8], profiles: &[Profile]) {
    for p in profiles {
        for page in [0u16, 1, 7] {
            let up = Upstream {
                url: "https://ex.org/a/b?c=d",
                status: 200,
                content_type: ct,
                encoding: "",
                location: "",
                body,
            };
            let a = for_phone(&up, page, p);
            assert!(a.status >= 200);
            // what the gateway makes fits the browser's session
            assert!(a.body.len() <= p.room, "{ct}: {} octets, {}", a.body.len(), a.what);
            let gz = Upstream { encoding: "gzip", ..up };
            let _ = for_phone(&gz, page, p);
            // as served: only a deck for the WSP browser is read, to compile it
            assert!(as_served(&up, p).status >= 200);
            let _ = as_served(&gz, p);
        }
    }
    let _ = image::decode(body);
    let _ = image::sniff(body);
}

fn profiles() -> [Profile; 4] {
    [
        Profile::of(
            false,
            "application/vnd.wap.xhtml+xml, image/gif, image/jpeg, text/vnd.wap.wml",
        ),
        Profile::of(true, "application/vnd.wap.wmlc, image/gif, image/vnd.wap.wbmp"),
        Profile::of(true, "application/vnd.wap.wmlc, image/gif, image/vnd.wap.wbmp").within(1_396),
        Profile::of(false, "text/vnd.wap.wml"),
    ]
}

#[test]
fn nothing_the_internet_sends_panics_the_gateway() {
    let profiles = profiles();
    for (ct, body) in seeds() {
        run(ct, &body, &profiles);
        // cut short
        for k in 0..24 {
            let n = body.len() * k / 24;
            run(ct, &body[..n], &profiles);
        }
    }
}

/// The `gateway` harness's findings, each the smallest input of its kind, do not panic.
#[test]
fn what_the_gateway_harness_found_panics_no_more() {
    let profiles = profiles();
    // an XHTML page with a character across byte 512 (the doctype is looked for in the first 512 bytes)
    let mut page = b"<html><body><p>".to_vec();
    page.resize(511, b'a');
    page.extend_from_slice("é and on</p></body></html>".as_bytes());
    run("application/xhtml+xml", &page, &profiles);
    // a WML attribute value that starts like a token's prefix and has a character across the prefix's length
    let wml = "<?xml version=\"1.0\"?><wml><card><p><a href=\"http:/é\">x</a></p></card></wml>";
    run("text/vnd.wap.wml", wml.as_bytes(), &profiles);
    // an authority that opens an IPv6 literal and never closes it
    assert_eq!(
        url::parse("http://[::1/x").map(|p| p.host()),
        Some(String::from("[::1"))
    );
    // a PNG cut inside its IHDR, past the width and height
    let mut png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
    png.extend_from_slice(&[0, 0, 0, 4, 0, 0, 0, 4, 8, 6]);
    assert!(image::decode(&png).is_err());
    run("image/png", &png, &profiles);
}
