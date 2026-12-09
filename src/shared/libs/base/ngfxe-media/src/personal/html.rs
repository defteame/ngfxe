// SPDX-License-Identifier: MPL-2.0

//! The text messages as a page to read in any browser, by conversation, and the templates as a list. The page runs
//! nothing and asks the network for nothing: its policy allows its own style and the pictures it carries, and every text in
//! it is escaped.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Reverse;

use super::csv::words;
use super::{Bitmap, MessageKind, Names, TextMessage, When, digits, joined, plain, same_number};

/// The page's head: what it may do (nothing but show itself).
const HEAD: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'">
<meta name="referrer" content="no-referrer">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Text messages</title>
"#;

/// How it looks: dark on a screen, as the apps are, and dark on light on paper.
const STYLE: &str = "<style>
:root{color-scheme:dark;--ground:#141517;--card:#1e2023;--sent:#22384a;--text:#e8e8e6;--quiet:#a3a5a8;--line:#303338}
@media print{:root{color-scheme:light;--ground:#fff;--card:#f3f3f1;--sent:#e3edf5;--text:#111;--quiet:#555;--line:#ccc}}
*{box-sizing:border-box}
body{margin:0 auto;max-width:44rem;padding:1.5rem 1rem 4rem;background:var(--ground);color:var(--text);\
font:16px/1.45 system-ui,sans-serif}
h1{font-size:1.4rem;margin:0 0 .25rem}
h2{font-size:1.1rem;margin:2.5rem 0 .75rem;padding-bottom:.4rem;border-bottom:1px solid var(--line);\
overflow-wrap:anywhere}
h2 span,p.about,nav span,.when{color:var(--quiet);font-weight:400}
h2 span,nav span{margin-left:.5rem;font-size:.9rem}
nav ul{list-style:none;margin:1rem 0 0;padding:0}
nav li{padding:.2rem 0;overflow-wrap:anywhere}
a{color:inherit}
.m{width:fit-content;max-width:85%;margin:.5rem 0;padding:.5rem .75rem;border-radius:.6rem;background:var(--card)}
.m.out{margin-left:auto;background:var(--sent)}
.m p,.t p{margin:0;white-space:pre-wrap;overflow-wrap:anywhere}
.m img,.t img{display:block;margin-bottom:.4rem;image-rendering:pixelated;max-width:100%}
.t{list-style:none;margin:0;padding:0}
.t li{padding:.6rem 0}
.t li+li{border-top:1px solid var(--line)}
.when{margin-top:.25rem;font-size:.8rem}
</style>
</head>
<body>
<h1>Text messages</h1>
";

/// The page of `messages`, each conversation titled by the name `names` has for its number, the most recent first, its
/// messages in the order they came; then the templates, in the phone's order, under a heading of their own.
#[must_use]
pub fn conversations(messages: &[TextMessage], names: &Names) -> String {
    let (templates, all): (Vec<_>, Vec<_>) = joined(messages).into_iter().partition(|m| m.template);
    let talks = talks(&all);
    let mut out = String::from(HEAD);
    out.push_str(STYLE);
    let held: Vec<String> = [(all.len(), "message"), (templates.len(), "template")]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, what)| count(n, what))
        .collect();
    out.push_str(&format!("<p class=\"about\">{}</p>\n", held.join(", ")));
    if talks.len() > usize::from(templates.is_empty()) {
        out.push_str("<nav><ul>\n");
        for (i, (number, t)) in talks.iter().enumerate() {
            let name = title(number, names).0;
            let many = count(t.len(), "message");
            out.push_str(&format!("<li><a href=\"#c{i}\">{name}</a><span>{many}</span></li>\n"));
        }
        if !templates.is_empty() {
            let many = count(templates.len(), "template");
            out.push_str(&format!(
                "<li><a href=\"#templates\">Templates</a><span>{many}</span></li>\n"
            ));
        }
        out.push_str("</ul></nav>\n");
    }
    for (i, (number, t)) in talks.iter().enumerate() {
        let (name, beside) = title(number, names);
        out.push_str(&format!("<h2 id=\"c{i}\">{name}{beside}</h2>\n"));
        for m in t {
            message(&mut out, m);
        }
    }
    if !templates.is_empty() {
        list(&mut out, &templates);
    }
    out.push_str("</body>\n</html>\n");
    out
}

/// The templates: a list of texts and pictures. What came with the phone is said once where all of it did, else of each.
fn list(out: &mut String, templates: &[TextMessage]) {
    let came = templates.iter().all(|m| m.prebuilt);
    let beside = if came { "<span>Pre-built</span>" } else { "" };
    out.push_str(&format!(
        "<h2 id=\"templates\">Templates{beside}</h2>\n<ul class=\"t\">\n"
    ));
    for m in templates {
        out.push_str("<li>");
        body(out, m);
        if m.prebuilt && !came {
            out.push_str("<div class=\"when\">Pre-built</div>");
        }
        out.push_str("</li>\n");
    }
    out.push_str("</ul>\n");
}

/// The conversations of `all`, each with its number as it was first written (empty for what has none) and its messages,
/// oldest first. The last to have a message comes first, what has no number after the others.
fn talks(all: &[TextMessage]) -> Vec<(&str, Vec<&TextMessage>)> {
    let mut talks: Vec<(&str, Vec<&TextMessage>)> = Vec::new();
    let mut known: BTreeMap<String, usize> = BTreeMap::new();
    for m in all {
        let d = digits(&m.number);
        // a sender named by letters has no digits to compare
        let key = if d.is_empty() { m.number.clone() } else { d };
        let like = || known.iter().find(|(k, _)| same_number(k, &key)).map(|(_, i)| *i);
        let at = known.get(&key).copied().or_else(like).unwrap_or(talks.len());
        known.insert(key, at);
        match talks.get_mut(at) {
            Some((_, t)) => t.push(m),
            None => talks.push((&m.number, Vec::from([m]))),
        }
    }
    for (_, t) in &mut talks {
        t.sort_by_key(|m| m.time);
    }
    talks.sort_by_key(|(number, t)| (number.is_empty(), Reverse(t.iter().filter_map(|m| m.time).max())));
    talks
}

/// A conversation's title, and its number beside the title where that is a name.
fn title(number: &str, names: &Names) -> (String, String) {
    let name = names.name(number);
    match (name.is_empty(), number.is_empty()) {
        (false, _) => (text(name), format!("<span>{}</span>", text(number))),
        (true, false) => (text(number), String::new()),
        (true, true) => (String::from("Without a number"), String::new()),
    }
}

/// `1 message`, `2 messages`.
fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// One message: what it says, then when and what it is.
fn message(out: &mut String, m: &TextMessage) {
    let sent = matches!(m.kind, MessageKind::Sent | MessageKind::Draft);
    out.push_str(if sent {
        "<div class=\"m out\">"
    } else {
        "<div class=\"m\">"
    });
    body(out, m);
    let mut facts: Vec<String> = m.time.map(When::spaced).into_iter().collect();
    if matches!(m.kind, MessageKind::Draft | MessageKind::Report) {
        facts.push(m.kind.name().into());
    }
    if m.unread {
        facts.push("Unread".into());
    }
    if !m.folder.is_empty() {
        facts.push(text(&m.folder));
    }
    facts.push(m.keeper.name().into());
    out.push_str(&format!("<div class=\"when\">{}</div></div>\n", facts.join(" · ")));
}

/// What a message or a template says: its picture, its text.
fn body(out: &mut String, m: &TextMessage) {
    let shown = m.picture.as_ref().and_then(|p| Some((p, bmp(p)?)));
    if let Some((p, src)) = &shown {
        let (w, h) = (
            u32::from(p.width).saturating_mul(3),
            u32::from(p.height).saturating_mul(3),
        );
        out.push_str(&format!(
            "<img alt=\"The message's picture\" width=\"{w}\" height=\"{h}\" src=\"data:image/bmp;base64,{src}\">"
        ));
    }
    if shown.is_none() || !m.text.is_empty() {
        out.push_str(&format!("<p dir=\"auto\">{}</p>", text(words(m))));
    }
}

/// `s` as a page's text: what HTML gives a meaning to escaped, with no character of control and none that turns the
/// direction of the text after it.
#[must_use]
pub fn text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in plain(s).chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\u{61C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' => {}
            c => out.push(c),
        }
    }
    out
}

/// The picture as a Windows bitmap of one bit a pixel, in Base64; `None` where its rows are cut short.
fn bmp(p: &Bitmap) -> Option<String> {
    let (across, down) = (usize::from(p.width).div_ceil(8), usize::from(p.height));
    if across == 0 || down == 0 || p.rows.len() < across.checked_mul(down)? {
        return None;
    }
    // each row is of whole words
    let row = across.next_multiple_of(4);
    let size = u32::try_from(row.checked_mul(down)?).ok()?;
    let mut b = Vec::from(*b"BM");
    for v in [
        size.checked_add(62)?, // the file's length
        0,
        62, // where the rows begin
        40, // the header's length
        u32::from(p.width),
        u32::from(p.height),
        0x0001_0001, // one plane of one bit
        0,
        size,
        0,
        0,
        2, // two colours: a clear bit white, a set one black
        0,
        0x00FF_FFFF,
        0,
    ] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    // the last row first
    for r in p.rows.chunks_exact(across).take(down).rev() {
        b.extend_from_slice(r);
        b.extend(core::iter::repeat_n(0u8, row.checked_sub(across)?));
    }
    Some(ngfxe_bytes::base64::base64(&b))
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;
    use alloc::vec;

    use super::super::tests::{at, sample};
    use super::*;

    #[test]
    fn the_messages_are_a_page_by_conversation() {
        let p = sample();
        let names = Names::of(p.contacts.as_deref().unwrap());
        let mut all = p.messages.clone().unwrap();
        all.push(TextMessage {
            kind: MessageKind::Draft,
            text: "Not sent yet".into(),
            ..TextMessage::default()
        });
        let page = conversations(&all, &names);
        // the last to write comes first; the number is beside the name; what has no number is after them, and the
        // templates are a list under a heading of their own, the last
        let place = |h: &str| page.find(h).expect("a heading");
        let stranger = place("<h2 id=\"c0\">+15550177</h2>");
        let ada = place("<h2 id=\"c1\">Ada Example<span>+15550123</span></h2>");
        let nobody = place("<h2 id=\"c2\">Without a number</h2>");
        let came = place(
            "<h2 id=\"templates\">Templates<span>Pre-built</span></h2>\n<ul class=\"t\">\n<li><p dir=\"auto\">See",
        );
        assert!(stranger < ada && ada < nobody && nobody < came);
        assert!(place(">Not sent yet<") < came && came < place(">See you soon<"));
        assert!(page.contains("<p dir=\"auto\">Hello &lt;b&gt;there&lt;/b&gt;</p>"));
        assert!(page.contains("<p dir=\"auto\">=1+1 and the rest</p>"));
        assert!(page.contains("2026-12-07 10:32:00 · Unread · Inbox · SIM card"));
        assert!(page.contains("<p class=\"about\">3 messages, 1 template</p>"));
        assert!(page.contains("<li><a href=\"#templates\">Templates</a><span>1 template</span></li>"));
        // one of a person's own among them: what came with the phone is said of each, and none has a time or a place
        all.push(TextMessage {
            kind: MessageKind::Draft,
            template: true,
            text: "On my way".into(),
            time: Some(at("2026-12-07T10:00:00")),
            ..TextMessage::default()
        });
        let page = conversations(&all, &names);
        let own = page
            .split("<h2 id=\"templates\">Templates</h2>")
            .nth(1)
            .expect("the list");
        assert!(own.contains("See you soon</p><div class=\"when\">Pre-built</div></li>"));
        assert!(own.contains("<li><p dir=\"auto\">On my way</p></li>"));
        // templates alone
        all.retain(|m| m.template);
        let page = conversations(&all, &names);
        assert!(page.contains("<p class=\"about\">2 templates</p>") && !page.contains("<nav>"));
    }

    /// Nothing a sender writes becomes the page's: no element, no attribute, no script, whichever field holds it.
    #[test]
    fn the_page_is_only_text_whatever_it_is_sent() {
        let evil = "\"><script>alert(1)</script><img src=x onerror=alert(1)>&lt;'\u{202E}\u{0}";
        let m = TextMessage {
            text: evil.to_string(),
            number: evil.to_string(),
            folder: evil.to_string(),
            time: Some(at("2026-12-07T10:00:00")),
            ..TextMessage::default()
        };
        let known = TextMessage {
            number: "5550100".into(),
            ..TextMessage::default()
        };
        let names = Names {
            known: vec![("5550100".into(), evil.into())],
        };
        let page = conversations(&[m, known], &names);
        assert!(!page.contains(['\u{202E}', '\u{0}']));
        assert!(page.contains("content=\"default-src 'none'; style-src 'unsafe-inline'; img-src data:;"));
        // every element is one the page writes itself
        let own = [
            "!doctype", "html", "head", "meta", "title", "style", "body", "h1", "h2", "p", "nav", "ul", "li", "a",
            "span", "div",
        ];
        for tag in page.split('<').skip(1).filter_map(|t| t.split(['>', ' ', '\n']).next()) {
            assert!(own.contains(&tag.trim_start_matches('/')), "<{tag}>");
        }
    }

    #[test]
    fn a_picture_is_a_bitmap_the_page_carries() {
        let p = Bitmap {
            width: 10,
            height: 2,
            rows: vec![0x80, 0x40, 0x01, 0x00],
        };
        let b = ngfxe_bytes::base64::unbase64(&bmp(&p).unwrap()).unwrap();
        assert_eq!(b.len(), 62 + 8);
        assert_eq!(b[..2], *b"BM");
        assert_eq!(b[62..], [0x01, 0x00, 0, 0, 0x80, 0x40, 0, 0], "the last row first");
        let with = |picture| TextMessage {
            picture: Some(picture),
            ..TextMessage::default()
        };
        let page = conversations(&[with(p.clone())], &Names::default());
        assert!(page.contains("width=\"30\" height=\"6\" src=\"data:image/bmp;base64,Qk"));
        let cut = Bitmap { rows: vec![0], ..p };
        let page = conversations(&[with(cut)], &Names::default());
        assert!(page.contains("<p dir=\"auto\">(a picture)</p>") && !page.contains("<img"));
    }
}
