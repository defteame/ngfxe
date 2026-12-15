// SPDX-License-Identifier: MPL-2.0

//! A document cut into pages under the budget ([`crate::Profile::budget`]). Blocks are packed in order, each measured
//! as it will be sent (XHTML-MP, WML text or compiled WML), with the page's head, title and navigation counted. A
//! paragraph too long for a page is cut between its inlines, a long text between words. A form is never cut here, even
//! past the budget; a browser that takes no page so long gets it made shorter first ([`crate::fit`]).

use alloc::string::String;
use alloc::vec::Vec;

use crate::Markup;
use crate::doc::{Block, Doc, Inline};
use crate::render;
use crate::xml;

/// A block's size in octets as sent in `m`.
#[must_use]
pub(crate) fn cost(b: &Block, m: Markup) -> usize {
    match m {
        Markup::XhtmlMp | Markup::Xhtml => {
            let mut s = String::new();
            render::xhtml_block(&mut s, b);
            s.len()
        }
        Markup::Wml => {
            let mut s = String::new();
            let mut var = 0;
            xml::write(&mut s, &render::wml_block(b, &mut var));
            s.len()
        }
        Markup::Wmlc => {
            let mut var = 0;
            xml::wbxml_len(&render::wml_block(b, &mut var))
        }
    }
}

/// The octets a page adds to its blocks in `m`, for a document titled `title`, the URLs of its navigation `urls` octets
/// long together.
#[must_use]
pub(crate) fn overhead(m: Markup, title: &str, urls: usize) -> usize {
    match m {
        Markup::XhtmlMp | Markup::Xhtml => render::xhtml_overhead(title, urls),
        Markup::Wml => 220 + title.len() + urls + 80,
        Markup::Wmlc => render::wmlc_overhead(title, urls),
    }
}

/// `t` cut into pieces of at most `n` octets, between words where possible, never inside a character.
pub(crate) fn cut_text(t: &str, n: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = t;
    while rest.len() > n {
        let mut at = n;
        while !rest.is_char_boundary(at) {
            at -= 1;
        }
        if let Some(sp) = rest[..at].rfind(' ')
            && sp > n / 2
        {
            at = sp + 1;
        }
        out.push(String::from(&rest[..at]));
        rest = &rest[at..];
    }
    if !rest.is_empty() {
        out.push(String::from(rest));
    }
    out
}

/// `b` as blocks of at most `n` octets each (a form as it is).
fn split(b: Block, m: Markup, n: usize) -> Vec<Block> {
    if cost(&b, m) <= n {
        return alloc::vec![b];
    }
    let (heading, inlines) = match b {
        Block::Para(v) => (false, v),
        Block::Heading(v) => (true, v),
        f @ Block::Form(_) => return alloc::vec![f],
    };
    let make = |v: Vec<Inline>| if heading { Block::Heading(v) } else { Block::Para(v) };
    let mut out = Vec::new();
    let mut cur: Vec<Inline> = Vec::new();
    for i in inlines {
        // a text longer than half a page: cut in pieces
        let pieces: Vec<Inline> = match &i {
            Inline::Text(t) | Inline::Bold(t) if t.len() > n / 2 => {
                let bold = matches!(i, Inline::Bold(_));
                cut_text(t, n / 2)
                    .into_iter()
                    .map(|p| if bold { Inline::Bold(p) } else { Inline::Text(p) })
                    .collect()
            }
            _ => alloc::vec![i],
        };
        for p in pieces {
            cur.push(p);
            if cost(&make(cur.clone()), m) > n && cur.len() > 1 {
                let last = cur.pop();
                out.push(make(core::mem::take(&mut cur)));
                cur.extend(last);
            }
        }
    }
    if !cur.is_empty() {
        out.push(make(cur));
    }
    out
}

/// `doc`'s pages for `m` under `budget` octets (at least one page); `urls` as in [`overhead`].
#[must_use]
pub(crate) fn paginate(doc: &Doc, m: Markup, budget: usize, urls: usize) -> Vec<Vec<Block>> {
    let room = budget.saturating_sub(overhead(m, &doc.title, urls)).max(256);
    let mut pages: Vec<Vec<Block>> = Vec::new();
    let mut cur: Vec<Block> = Vec::new();
    let mut used = 0usize;
    for b in doc.blocks.iter().cloned().flat_map(|b| split(b, m, room)) {
        let c = cost(&b, m);
        if !cur.is_empty() && used + c > room {
            pages.push(core::mem::take(&mut cur));
            used = 0;
        }
        used += c;
        cur.push(b);
    }
    if !cur.is_empty() || pages.is_empty() {
        pages.push(cur);
    }
    pages
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_doc(paras: usize, words: usize) -> Doc {
        let mut d = Doc {
            title: String::from("T"),
            blocks: Vec::new(),
        };
        for p in 0..paras {
            let mut t = String::new();
            for w in 0..words {
                t.push_str(&alloc::format!("word{p}x{w} "));
            }
            d.blocks.push(Block::Para(alloc::vec![Inline::Text(t)]));
        }
        d
    }

    /// A block's text, link and alt texts included, then a newline.
    fn text(b: &Block) -> String {
        let mut s = String::new();
        match b {
            Block::Para(v) | Block::Heading(v) => {
                for i in v {
                    match i {
                        Inline::Text(t) | Inline::Bold(t) | Inline::Link(_, t) | Inline::Image(_, t) => {
                            s.push_str(t);
                        }
                        Inline::Break => s.push('\n'),
                    }
                }
            }
            Block::Form(f) => {
                for p in &f.parts {
                    if let crate::doc::FormPart::Text(t) = p {
                        s.push_str(t);
                    }
                }
            }
        }
        s.push('\n');
        s
    }

    #[test]
    fn pages_stay_under_the_budget_and_keep_every_word() {
        for m in [Markup::XhtmlMp, Markup::Wml, Markup::Wmlc] {
            let d = text_doc(40, 30);
            let pages = paginate(&d, m, 3000, 80);
            assert!(pages.len() > 3, "{m:?}");
            for p in &pages {
                let n: usize = p.iter().map(|b| cost(b, m)).sum::<usize>() + overhead(m, "T", 80);
                assert!(n <= 3000, "{m:?}: {n}");
            }
            let all: String = pages.iter().flatten().map(text).collect();
            assert!(all.contains("word0x0 ") && all.contains("word39x29"), "{m:?}");
        }
    }

    #[test]
    fn a_giant_paragraph_is_cut_between_words() {
        let d = text_doc(1, 2000);
        let pages = paginate(&d, Markup::Wmlc, 2500, 60);
        assert!(pages.len() > 5);
        let first = match &pages[0][0] {
            Block::Para(v) => match &v[0] {
                Inline::Text(t) => t.clone(),
                _ => String::new(),
            },
            _ => String::new(),
        };
        assert!(first.ends_with(' '), "cut after a word: {first:?}");
        assert_eq!(cut_text("aé bc", 2), ["a", "é", " b", "c"]);
    }
}
