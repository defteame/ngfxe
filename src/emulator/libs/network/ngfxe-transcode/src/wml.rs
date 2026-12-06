// SPDX-License-Identifier: MPL-2.0

//! A WML deck's text read into the element tree ([`crate::xml`]), to be compiled for a WSP browser (WAP-191 §14). The
//! HTML tokenizer reads it tolerantly, so a deck that is not quite XML still reads: a start tag opens an element, an
//! end tag closes the nearest open element of its name and all inside it, and text has its white space collapsed
//! (WAP-191 §11.8.1) except inside `pre`.

use alloc::string::String;
use alloc::vec::Vec;

use crate::html::{self, Tok};
use crate::xml::{El, Node};

/// The most tokens read from a deck \[S\].
const TOKENS_MAX: usize = 100_000;

/// `src` (a WML deck's text) as its `wml` element, if it has one.
#[must_use]
pub(crate) fn parse(src: &str) -> Option<El> {
    let mut stack: Vec<El> = alloc::vec![El::new("#root")];
    let mut pre = 0u32;
    for t in html::tokenize(src, TOKENS_MAX) {
        match t {
            Tok::Start(name, attrs, self_closing) => {
                let mut e = El::new(&name);
                e.attrs = attrs;
                let void = self_closing
                    || matches!(
                        name.as_str(),
                        "br" | "img"
                            | "input"
                            | "postfield"
                            | "setvar"
                            | "noop"
                            | "meta"
                            | "access"
                            | "timer"
                            | "prev"
                            | "refresh"
                    );
                if void {
                    // no content: a `setvar` inside `prev` or `refresh` lands beside it
                    if let Some(top) = stack.last_mut() {
                        top.kids.push(Node::El(e));
                    }
                } else {
                    if name == "pre" {
                        pre += 1;
                    }
                    stack.push(e);
                }
            }
            Tok::End(name) => {
                let Some(at) = stack.iter().rposition(|e| e.name == name) else {
                    continue;
                };
                if at == 0 {
                    continue;
                }
                while stack.len() > at {
                    let Some(e) = stack.pop() else { break };
                    if e.name == "pre" {
                        pre = pre.saturating_sub(1);
                    }
                    if let Some(top) = stack.last_mut() {
                        top.kids.push(Node::El(e));
                    }
                }
            }
            Tok::Text(s) => {
                let s = if pre > 0 {
                    s
                } else {
                    let mut o = String::with_capacity(s.len());
                    let mut space = false;
                    for c in s.chars() {
                        if c.is_ascii_whitespace() {
                            space = true;
                        } else {
                            if space && !o.is_empty() {
                                o.push(' ');
                            }
                            space = false;
                            o.push(c);
                        }
                    }
                    if space && !o.is_empty() {
                        o.push(' ');
                    }
                    if s.starts_with(|c: char| c.is_ascii_whitespace()) && !o.is_empty() {
                        o.insert(0, ' ');
                    }
                    o
                };
                if !s.is_empty()
                    && stack.len() > 1
                    && let Some(top) = stack.last_mut()
                {
                    top.push_text(&s);
                }
            }
            Tok::Raw(_) => {}
        }
    }
    while stack.len() > 1 {
        let Some(e) = stack.pop() else { break };
        if let Some(top) = stack.last_mut() {
            top.kids.push(Node::El(e));
        }
    }
    let root = stack.pop()?;
    root.kids.into_iter().find_map(|k| match k {
        Node::El(e) if e.name == "wml" => Some(e),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xml;

    #[test]
    fn a_deck_reads_and_compiles() {
        let src = "<?xml version=\"1.0\"?>\n<!DOCTYPE wml PUBLIC \"-//WAPFORUM//DTD WML 1.1//EN\" \
                   \"http://www.wapforum.org/DTD/wml_1.1.xml\">\n<wml><card id=\"a\" title=\"Hi\">\n  <p>Price: $$5\n   \
                   <br/><a href=\"#b\">next</a></p></card><card id=\"b\"><p>Name? <input name=\"n\"/>\
                   <anchor>Go<go href=\"/s\" method=\"post\"><postfield name=\"n\" value=\"$(n)\"/></go></anchor></p>\
                   </card></wml>";
        let deck = parse(src).unwrap();
        assert_eq!(deck.kids.len(), 2);
        let mut t = String::new();
        xml::write(&mut t, &deck);
        assert_eq!(
            t,
            "<wml><card id=\"a\" title=\"Hi\"><p>Price: $$5 <br/><a href=\"#b\">next</a></p></card><card id=\"b\">\
             <p>Name? <input name=\"n\"/><anchor>Go<go href=\"/s\" method=\"post\"><postfield name=\"n\" \
             value=\"$(n)\"/></go></anchor></p></card></wml>"
        );
        let c = xml::wbxml(&deck);
        // the postfield's value a variable reference, the text's $$ a dollar
        assert!(c.windows(4).any(|w| w == [0x42, b'n', 0, 0x01]), "{c:02X?}");
        assert!(c.windows(3).any(|w| w == b"$5 "));
    }
}
