// SPDX-License-Identifier: MPL-2.0

//! A page of the gateway's document in the browser's markup: XHTML Mobile Profile for WAP 2.0 (HTTP) browsers, WML 1.1
//! for WSP browsers, as text or compiled ([`crate::xml::wbxml`]).
//!
//! XHTML-MP: the XML declaration (UTF-8), the XHTML Mobile 1.0 doctype and a `title`; paragraphs, headings as bold
//! paragraphs, `a`, `img` with `alt`, `br`; a form as `form` with `input` (`text`, `password`, `hidden`, `submit`) and
//! `select`, from XHTML-MP 1.0's forms module \[R: WAP-277\].
//!
//! WML: one card with the page's title, each block in a `p`. A form's fields become `input` and `select` with
//! variables `f1`, `f2` …, and an `anchor` whose `go` sends them as `postfield`s (`method` get or post, WAP-191 §9.5)
//! \[D: WML has no form element\]. Both end with the navigation line (*Next*, *Prev*).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::Markup;
use crate::doc::{Block, Field, Form, FormPart, Inline};
use crate::xml::{self, El, dollars as d, escape};

/// The navigation between a document's pages.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Nav {
    /// The previous page's URL.
    pub prev: Option<String>,
    /// The next page's URL.
    pub next: Option<String>,
    /// This page, 1-based.
    pub n: u16,
    /// The page count (1: no navigation line).
    pub of: u16,
}

/// The navigation line's text for the next page \[S\].
pub(crate) const NEXT: &str = "Next >";
/// The navigation line's text for the previous page \[S\].
pub(crate) const PREV: &str = "< Prev";

const XHTML_HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html PUBLIC \"-//WAPFORUM//DTD XHTML \
                          Mobile 1.0//EN\" \"http://www.wapforum.org/DTD/xhtml-mobile10.dtd\">\n<html \
                          xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>";

fn xhtml_inlines(o: &mut String, v: &[Inline]) {
    for i in v {
        match i {
            Inline::Text(t) => escape(o, t),
            Inline::Bold(t) => {
                o.push_str("<b>");
                escape(o, t);
                o.push_str("</b>");
            }
            Inline::Link(h, t) => {
                o.push_str("<a href=\"");
                escape(o, h);
                o.push_str("\">");
                escape(o, t);
                o.push_str("</a>");
            }
            Inline::Image(s, a, size) => {
                o.push_str("<img src=\"");
                escape(o, s);
                o.push_str("\" alt=\"");
                escape(o, a);
                if let Some((w, h)) = size {
                    o.push_str(&format!("\" width=\"{w}\" height=\"{h}"));
                }
                o.push_str("\"/>");
            }
            Inline::Break => o.push_str("<br/>"),
        }
    }
}

fn xhtml_form(o: &mut String, f: &Form) {
    o.push_str("<form action=\"");
    escape(o, &f.action);
    o.push_str(if f.post {
        "\" method=\"post\"><p>"
    } else {
        "\" method=\"get\"><p>"
    });
    for p in &f.parts {
        match p {
            FormPart::Text(t) => {
                escape(o, t);
                o.push_str("<br/>");
            }
            FormPart::Field(Field::Text { name, value, password }) => {
                o.push_str(if *password {
                    "<input type=\"password\" name=\""
                } else {
                    "<input type=\"text\" name=\""
                });
                escape(o, name);
                o.push_str("\" value=\"");
                escape(o, value);
                o.push_str("\"/><br/>");
            }
            FormPart::Field(Field::Hidden { name, value }) => {
                o.push_str("<input type=\"hidden\" name=\"");
                escape(o, name);
                o.push_str("\" value=\"");
                escape(o, value);
                o.push_str("\"/>");
            }
            FormPart::Field(Field::Select {
                name,
                options,
                selected,
            }) => {
                o.push_str("<select name=\"");
                escape(o, name);
                o.push_str("\">");
                for (k, (v, l)) in options.iter().enumerate() {
                    o.push_str("<option value=\"");
                    escape(o, v);
                    o.push_str(if k == *selected {
                        "\" selected=\"selected\">"
                    } else {
                        "\">"
                    });
                    escape(o, l);
                    o.push_str("</option>");
                }
                o.push_str("</select><br/>");
            }
            FormPart::Field(Field::Submit { name, label }) => {
                o.push_str("<input type=\"submit\"");
                if !name.is_empty() {
                    o.push_str(" name=\"");
                    escape(o, name);
                    o.push('"');
                }
                o.push_str(" value=\"");
                escape(o, label);
                o.push_str("\"/>");
            }
        }
    }
    o.push_str("</p></form>");
}

/// Appends a block as XHTML-MP.
pub(crate) fn xhtml_block(o: &mut String, b: &Block) {
    match b {
        Block::Para(v) => {
            o.push_str("<p>");
            xhtml_inlines(o, v);
            o.push_str("</p>\n");
        }
        Block::Heading(v) => {
            o.push_str("<p><b>");
            xhtml_inlines(o, v);
            o.push_str("</b></p>\n");
        }
        Block::Form(f) => {
            xhtml_form(o, f);
            o.push('\n');
        }
    }
}

fn nav_inlines(nav: &Nav) -> Option<Vec<Inline>> {
    if nav.of <= 1 {
        return None;
    }
    let mut v = Vec::new();
    if let Some(p) = &nav.prev {
        v.push(Inline::Link(p.clone(), String::from(PREV)));
        v.push(Inline::Text(String::from(" ")));
    }
    if let Some(n) = &nav.next {
        v.push(Inline::Link(n.clone(), String::from(NEXT)));
        v.push(Inline::Text(String::from(" ")));
    }
    v.push(Inline::Text(format!("{}/{}", nav.n, nav.of)));
    Some(v)
}

/// A page as XHTML-MP: `title`, `blocks`, the navigation.
#[must_use]
pub fn xhtml(title: &str, blocks: &[Block], nav: &Nav) -> Vec<u8> {
    let mut o = String::with_capacity(1024);
    o.push_str(XHTML_HEAD);
    escape(&mut o, title);
    o.push_str("</title></head><body>\n");
    for b in blocks {
        xhtml_block(&mut o, b);
    }
    if let Some(v) = nav_inlines(nav) {
        xhtml_block(&mut o, &Block::Para(v));
    }
    o.push_str("</body></html>\n");
    o.into_bytes()
}

/// The octets an XHTML-MP page adds to its blocks: head, title and navigation (two links, their URLs `urls` octets).
#[must_use]
pub(crate) fn xhtml_overhead(title: &str, urls: usize) -> usize {
    XHTML_HEAD.len() + title.len() * 6 / 5 + 32 + urls + 80 + 24
}

fn wml_inlines(p: &mut El, v: &[Inline]) {
    for i in v {
        match i {
            Inline::Text(t) => p.push_text(&d(t)),
            Inline::Bold(t) => p.push(El::new("b").text(&d(t))),
            Inline::Link(h, t) => p.push(El::new("a").attr("href", &d(h)).text(&d(t))),
            Inline::Image(s, a, _) => p.push(El::new("img").attr("src", &d(s)).attr("alt", &d(a))),
            Inline::Break => p.push(El::new("br")),
        }
    }
}

/// A form as WML: the fields' variables numbered from `*var + 1`.
fn wml_form(f: &Form, var: &mut u32) -> El {
    let mut p = El::new("p");
    let mut go = El::new("go")
        .attr("href", &d(&f.action))
        .attr("method", if f.post { "post" } else { "get" });
    let mut label = String::from("Send");
    let field = |go: &mut El, name: &str, value: &str| {
        go.push(El::new("postfield").attr("name", &d(name)).attr("value", value));
    };
    for part in &f.parts {
        match part {
            FormPart::Text(t) => {
                p.push_text(&d(t));
                p.push(El::new("br"));
            }
            FormPart::Field(Field::Text { name, value, password }) => {
                *var += 1;
                let v = format!("f{var}");
                let mut i = El::new("input").attr("name", &v).attr("title", &d(name));
                if !value.is_empty() {
                    i = i.attr("value", &d(value));
                }
                if *password {
                    i = i.attr("type", "password");
                }
                p.push(i);
                p.push(El::new("br"));
                field(&mut go, name, &format!("$({v})"));
            }
            FormPart::Field(Field::Hidden { name, value }) => field(&mut go, name, &d(value)),
            FormPart::Field(Field::Select {
                name,
                options,
                selected,
            }) => {
                *var += 1;
                let v = format!("f{var}");
                let mut s = El::new("select").attr("name", &v).attr("title", &d(name));
                // the default by index (`ivalue`, 1-based): given `value=""` to select an option whose value is
                // empty, RM-37's browser showed the next option [C: the form page]
                if *selected < options.len() {
                    s = s.attr("ivalue", &format!("{}", selected + 1));
                }
                for (val, l) in options {
                    let l = if l.is_empty() { "-" } else { l };
                    s.push(El::new("option").attr("value", &d(val)).text(&d(l)));
                }
                p.push(s);
                p.push(El::new("br"));
                field(&mut go, name, &format!("$({v})"));
            }
            FormPart::Field(Field::Submit { name, label: l }) => {
                label = d(l);
                if !name.is_empty() {
                    field(&mut go, name, &d(l));
                }
            }
        }
    }
    p.push(El::new("anchor").text(&label).kid(go));
    p
}

/// A block as WML's `p`; `var` numbers a form's variables across the deck.
#[must_use]
pub(crate) fn wml_block(b: &Block, var: &mut u32) -> El {
    match b {
        Block::Para(v) => {
            let mut p = El::new("p");
            wml_inlines(&mut p, v);
            p
        }
        Block::Heading(v) => {
            let mut bold = El::new("b");
            wml_inlines(&mut bold, v);
            El::new("p").kid(bold)
        }
        Block::Form(f) => wml_form(f, var),
    }
}

/// A page as a WML deck of one card: `title`, `blocks`, the navigation.
#[must_use]
pub fn wml(title: &str, blocks: &[Block], nav: &Nav) -> El {
    let mut card = El::new("card").attr("id", "c").attr("title", &d(title));
    let mut var = 0;
    for b in blocks {
        card.push(wml_block(b, &mut var));
    }
    if let Some(v) = nav_inlines(nav) {
        card.push(wml_block(&Block::Para(v), &mut var));
    }
    El::new("wml").kid(card)
}

/// A WML deck as text (the XML declaration, WML 1.1's doctype).
#[must_use]
pub fn wml_text(deck: &El) -> Vec<u8> {
    let mut o = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE wml PUBLIC \"-//WAPFORUM//DTD WML 1.1//EN\" \
         \"http://www.wapforum.org/DTD/wml_1.1.xml\">\n",
    );
    xml::write(&mut o, deck);
    o.push('\n');
    o.into_bytes()
}

/// The octets a compiled deck adds to its blocks: header, card and title, navigation (two links, their URLs `urls`
/// octets).
#[must_use]
pub(crate) fn wmlc_overhead(title: &str, urls: usize) -> usize {
    4 + 2 + 6 + title.len() + 4 + urls + 32 + 16
}

/// A page (`title`, `blocks`, the navigation) in `markup`, with its content type ([`Markup::content_type`]).
#[must_use]
pub fn page(markup: Markup, title: &str, blocks: &[Block], nav: &Nav) -> (&'static str, Vec<u8>) {
    let body = match markup {
        Markup::XhtmlMp | Markup::Xhtml | Markup::Html => xhtml(title, blocks, nav),
        Markup::Wml => wml_text(&wml(title, blocks, nav)),
        Markup::Wmlc => xml::wbxml(&wml(title, blocks, nav)),
    };
    (markup.content_type(), body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocks() -> Vec<Block> {
        alloc::vec![
            Block::Heading(alloc::vec![Inline::Text(String::from("News"))]),
            Block::Para(alloc::vec![
                Inline::Text(String::from("See ")),
                Inline::Link(String::from("http://x/a?b=1&c=2"), String::from("this")),
                Inline::Break,
                Inline::Image(String::from("http://x/i.gif"), String::from("[pic]"), None),
            ]),
            Block::Form(Form {
                action: String::from("http://x/s"),
                post: false,
                parts: alloc::vec![
                    FormPart::Text(String::from("Search:")),
                    FormPart::Field(Field::Text {
                        name: String::from("q"),
                        value: String::new(),
                        password: false,
                    }),
                    FormPart::Field(Field::Hidden {
                        name: String::from("t"),
                        value: String::from("1"),
                    }),
                    FormPart::Field(Field::Submit {
                        name: String::new(),
                        label: String::from("Go"),
                    }),
                ],
            }),
        ]
    }

    #[test]
    fn a_page_as_xhtml_mp() {
        let nav = Nav {
            prev: None,
            next: Some(String::from("http://x/?ngfxe-page=1")),
            n: 1,
            of: 2,
        };
        let s = String::from_utf8(xhtml("T & U", &blocks(), &nav)).unwrap();
        assert!(s.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html PUBLIC"));
        assert!(s.contains("<title>T &amp; U</title>"));
        assert!(s.contains("<p><b>News</b></p>"));
        assert!(
            s.contains("<a href=\"http://x/a?b=1&amp;c=2\">this</a><br/><img src=\"http://x/i.gif\" alt=\"[pic]\"/>")
        );
        assert!(s.contains(
            "<form action=\"http://x/s\" method=\"get\"><p>Search:<br/><input type=\"text\" name=\"q\" value=\"\"/><br/>\
             <input type=\"hidden\" name=\"t\" value=\"1\"/><input type=\"submit\" value=\"Go\"/></p></form>"
        ));
        assert!(s.contains("<a href=\"http://x/?ngfxe-page=1\">Next &gt;</a> 1/2</p>"));
    }

    #[test]
    fn a_page_as_wml() {
        let deck = wml("T", &blocks(), &Nav::default());
        let s = String::from_utf8(wml_text(&deck)).unwrap();
        assert!(s.contains("<card id=\"c\" title=\"T\"><p><b>News</b></p>"));
        assert!(s.contains(
            "<p>Search:<br/><input name=\"f1\" title=\"q\"/><br/><anchor>Go<go href=\"http://x/s\" method=\"get\">\
             <postfield name=\"q\" value=\"$(f1)\"/><postfield name=\"t\" value=\"1\"/></go></anchor></p>"
        ));
        let c = xml::wbxml(&deck);
        assert_eq!(&c[..6], &[0x03, 0x04, 0x6A, 0x00, 0x7F, 0xE7]);
    }
}
