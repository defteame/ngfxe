// SPDX-License-Identifier: MPL-2.0

//! A document cut into pages under the budget ([`crate::Profile::budget`]). Blocks are packed in order, each measured
//! as it will be sent (XHTML-MP, WML text or compiled WML), with the page's head, title and navigation counted. A
//! paragraph too long for a page is cut between its inlines, a long text between words. A form is never cut here, even
//! past the budget; a browser that takes no page so long gets it made shorter first ([`crate::fit`]). A page has no
//! more pieces either than the browser has memory for ([`crate::Profile::pieces`]).

use alloc::string::String;
use alloc::vec::Vec;

use crate::Markup;
use crate::doc::{Block, Doc, Field, FormPart, Inline};
use crate::render;
use crate::xml;

/// A block's size in octets as sent in `m`.
#[must_use]
pub(crate) fn cost(b: &Block, m: Markup) -> usize {
    match m {
        Markup::XhtmlMp | Markup::Xhtml | Markup::Html => {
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

/// The most pieces of a page's navigation: two links, a space after each, and the page's number.
const NAV_PIECES: usize = 5;

/// The pieces a browser keeps of a block, by the memory NHM-7 06.20's takes for them \[C:run\]: a text, a link, an empty
/// line and a form's text or field are one each, a picture two; a break after a text and a list's choices are none.
#[must_use]
pub(crate) fn pieces(b: &Block) -> usize {
    match b {
        Block::Para(v) | Block::Heading(v) => {
            let (mut n, mut line_empty) = (0, true);
            for i in v {
                n += match i {
                    Inline::Text(_) | Inline::Bold(_) | Inline::Link(..) => 1,
                    Inline::Image(..) => 2,
                    Inline::Break => usize::from(line_empty),
                };
                line_empty = matches!(i, Inline::Break);
            }
            n
        }
        Block::Form(f) => {
            let hidden = |p: &&FormPart| matches!(p, FormPart::Field(Field::Hidden { .. }));
            f.parts.iter().filter(|p| !hidden(p)).count()
        }
    }
}

/// The pieces left for a page's blocks when it may have `most`: its navigation's come off, but one always stays.
#[must_use]
pub(crate) fn pieces_left(most: usize) -> usize {
    most.saturating_sub(NAV_PIECES).max(1)
}

/// The octets a page adds to its blocks in `m`, for a document titled `title`, the URLs of its navigation `urls` octets
/// long together.
#[must_use]
pub(crate) fn overhead(m: Markup, title: &str, urls: usize) -> usize {
    match m {
        Markup::XhtmlMp | Markup::Xhtml | Markup::Html => render::xhtml_overhead(title, urls),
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

/// `b` as blocks of at most `n` octets and `k` pieces each (a form as it is).
fn split(b: Block, m: Markup, n: usize, k: usize) -> Vec<Block> {
    if cost(&b, m) <= n && pieces(&b) <= k {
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
        let cuts: Vec<Inline> = match &i {
            Inline::Text(t) | Inline::Bold(t) if t.len() > n / 2 => {
                let bold = matches!(i, Inline::Bold(_));
                cut_text(t, n / 2)
                    .into_iter()
                    .map(|p| if bold { Inline::Bold(p) } else { Inline::Text(p) })
                    .collect()
            }
            _ => alloc::vec![i],
        };
        for p in cuts {
            cur.push(p);
            let b = make(cur.clone());
            if (cost(&b, m) > n || pieces(&b) > k) && cur.len() > 1 {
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

/// `doc`'s pages for `m` under `budget` octets and of at most `most` pieces (at least one page); `urls` as in
/// [`overhead`].
#[must_use]
pub(crate) fn paginate(doc: &Doc, m: Markup, budget: usize, most: usize, urls: usize) -> Vec<Vec<Block>> {
    let room = budget.saturating_sub(overhead(m, &doc.title, urls)).max(256);
    let most = pieces_left(most);
    let mut pages: Vec<Vec<Block>> = Vec::new();
    let mut cur: Vec<Block> = Vec::new();
    let (mut used, mut held) = (0usize, 0usize);
    for b in doc.blocks.iter().cloned().flat_map(|b| split(b, m, room, most)) {
        let (c, k) = (cost(&b, m), pieces(&b));
        if !cur.is_empty() && (used + c > room || held + k > most) {
            pages.push(core::mem::take(&mut cur));
            (used, held) = (0, 0);
        }
        used += c;
        held += k;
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
                        Inline::Text(t) | Inline::Bold(t) | Inline::Link(_, t) | Inline::Image(_, t, _) => {
                            s.push_str(t);
                        }
                        Inline::Break => s.push('\n'),
                    }
                }
            }
            Block::Form(f) => {
                for p in &f.parts {
                    if let FormPart::Text(t) = p {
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
            let pages = paginate(&d, m, 3000, usize::MAX, 80);
            assert!(pages.len() > 3, "{m:?}");
            for p in &pages {
                let n: usize = p.iter().map(|b| cost(b, m)).sum::<usize>() + overhead(m, "T", 80);
                assert!(n <= 3000, "{m:?}: {n}");
            }
            let all: String = pages.iter().flatten().map(text).collect();
            assert!(all.contains("word0x0 ") && all.contains("word39x29"), "{m:?}");
        }
    }

    /// A page keeps to its pieces, however short they are: many paragraphs, and one paragraph of many links.
    #[test]
    fn pages_stay_under_the_most_pieces() {
        let mut d = text_doc(200, 1);
        let mut row = Vec::new();
        for k in 0..90 {
            row.push(Inline::Link(alloc::format!("/{k}"), alloc::format!("link{k}")));
            row.push(Inline::Text(String::from(" ")));
        }
        d.blocks.push(Block::Para(row));
        assert_eq!(paginate(&d, Markup::Wmlc, 10_000, usize::MAX, 80).len(), 1);
        let pages = paginate(&d, Markup::Wmlc, 10_000, 45, 80);
        assert_eq!(pages.len(), 380_usize.div_ceil(40));
        assert!(pages.iter().all(|p| p.iter().map(pieces).sum::<usize>() <= 40));
        let all: String = pages.iter().flatten().map(text).collect();
        assert!((0..200).all(|k| all.contains(&alloc::format!("word{k}x0 \n"))) && all.contains("link0 link1 "));
        assert!(all.contains("link89"));
    }

    #[test]
    fn a_giant_paragraph_is_cut_between_words() {
        let d = text_doc(1, 2000);
        let pages = paginate(&d, Markup::Wmlc, 2500, usize::MAX, 60);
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
