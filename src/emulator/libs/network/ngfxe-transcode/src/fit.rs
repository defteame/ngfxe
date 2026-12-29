// SPDX-License-Identifier: MPL-2.0

//! A document made to fit a browser that takes only short replies ([`crate::Profile::room`]). [`crate::page`] cuts a
//! document between its blocks and a paragraph between its words; here the items that alone are longer than a page are
//! made shorter: the title, a link's text, a picture's text, a form. A document without such items is unchanged.
//!
//! A form gives up its longer texts first (they become paragraphs around it), then the last choices of its longest
//! lists, with a sentence saying so. A form that is still too long, as one with a page-long hidden value is, could not
//! be sent from a shorter page, so a sentence stands in its place.

use alloc::string::String;
use alloc::vec::Vec;

use crate::Markup;
use crate::doc::{Block, Doc, Field, Form, FormPart, Inline};
use crate::page::{cost, cut_text, overhead, pieces, pieces_left};

/// The octets kept of a title that leaves its page too little room \[S\].
const TITLE_MAX: usize = 64;
/// The longest text that stays in a shortened form as the label of the field beside it, in octets \[S\].
const LABEL_MAX: usize = 64;
/// What a form says when choices of its lists are left out \[S\].
const CHOICES_CUT: &str = "Not all the choices fit on the phone.";
/// What stands in place of a form that does not fit \[S\].
const FORM_TOO_LARGE: &str = "This form is too large for the phone.";

/// `doc` with no item longer than a page of at most `room` octets in `m` can hold, and no form of more pieces than one
/// of at most `most`; `urls` as in [`overhead`].
#[must_use]
pub(crate) fn fit(mut doc: Doc, m: Markup, room: usize, most: usize, urls: usize) -> Doc {
    if overhead(m, &doc.title, urls) > room / 2 {
        doc.title = first_of(&doc.title, TITLE_MAX);
    }
    let n = room.saturating_sub(overhead(m, &doc.title, urls));
    let k = pieces_left(most);
    doc.blocks = doc.blocks.into_iter().flat_map(|b| fit_block(b, m, n, k)).collect();
    doc
}

/// The first at most `n` octets of `t`, cut between words where possible.
fn first_of(t: &str, n: usize) -> String {
    cut_text(t, n).into_iter().next().unwrap_or_default()
}

fn para(t: String) -> Block {
    Block::Para(alloc::vec![Inline::Text(t)])
}

/// `b` as blocks whose items are at most `n` octets each, a form's pieces at most `k`.
fn fit_block(b: Block, m: Markup, n: usize, k: usize) -> Vec<Block> {
    if cost(&b, m) <= n && !(matches!(b, Block::Form(_)) && pieces(&b) > k) {
        return alloc::vec![b];
    }
    match b {
        Block::Para(v) => alloc::vec![Block::Para(v.into_iter().flat_map(|i| fit_inline(i, m, n)).collect())],
        Block::Heading(v) => alloc::vec![Block::Heading(
            v.into_iter().flat_map(|i| fit_inline(i, m, n)).collect()
        )],
        Block::Form(f) => fit_form(f, m, n, k),
    }
}

/// `i`, at most `n` octets in a heading of its own: a long link's text goes on after the link, a picture's is cut. A
/// plain text is left for [`crate::page`] to cut.
fn fit_inline(i: Inline, m: Markup, n: usize) -> Vec<Inline> {
    let alone = |i: &Inline| cost(&Block::Heading(alloc::vec![i.clone()]), m);
    if alone(&i) <= n {
        return alloc::vec![i];
    }
    match i {
        Inline::Link(href, t) => {
            let left = n.saturating_sub(alone(&Inline::Link(href.clone(), String::new())));
            let lead = first_of(&t, (left / 2).max(1));
            let rest = String::from(&t[lead.len()..]);
            alloc::vec![Inline::Link(href, lead), Inline::Text(rest)]
        }
        Inline::Image(src, alt, size) => alloc::vec![Inline::Image(src, first_of(&alt, LABEL_MAX), size)],
        i => alloc::vec![i],
    }
}

/// The octets of a list's choices as a page carries them, at least.
fn choices_len(options: &[(String, String)]) -> usize {
    options.iter().map(|(v, l)| v.len() + l.len() + 6).sum()
}

/// `f`, longer than `n` octets in `m` or of more than `k` pieces, as a form that fits and the paragraphs around it.
fn fit_form(mut f: Form, m: Markup, n: usize, k: usize) -> Vec<Block> {
    let cost_of = |f: &Form| cost(&Block::Form(f.clone()), m);
    let shown = |p: &FormPart| matches!(p, FormPart::Field(Field::Text { .. } | Field::Select { .. }));
    // a short text beside a field is its label; the others go before the form, or after it past the last field
    let last = f.parts.iter().rposition(shown).unwrap_or(0);
    let (mut before, mut after, mut kept) = (Vec::new(), Vec::new(), Vec::new());
    for (k, p) in f.parts.iter().enumerate() {
        let beside = f.parts.get(k + 1).is_some_and(shown) || k > 0 && shown(&f.parts[k - 1]);
        match p {
            FormPart::Text(t) if t.len() > LABEL_MAX || !beside => {
                if k < last { &mut before } else { &mut after }.push(para(t.clone()));
            }
            p => kept.push(p.clone()),
        }
    }
    f.parts = kept;
    let mut cut = false;
    loop {
        let over = cost_of(&f).saturating_sub(n);
        if over == 0 {
            break;
        }
        let longest = f
            .parts
            .iter_mut()
            .filter_map(|p| match p {
                FormPart::Field(Field::Select { options, selected, .. }) if options.len() > 2 => {
                    Some((options, selected))
                }
                _ => None,
            })
            .max_by_key(|(options, _)| choices_len(options));
        let Some((options, selected)) = longest else { break };
        // the last choices go, but never the one chosen at first
        let (mut k, mut gone) = (options.len(), 0);
        while k > 0 && gone < over && options.len() > 2 {
            k -= 1;
            if k != *selected {
                let (v, l) = options.remove(k);
                gone += v.len() + l.len() + 6;
                if k < *selected {
                    *selected -= 1;
                }
            }
        }
        if !cut {
            cut = true;
            f.parts.insert(0, FormPart::Text(String::from(CHOICES_CUT)));
        }
    }
    let form = Block::Form(f);
    before.push(if cost(&form, m) <= n && pieces(&form) <= k {
        form
    } else {
        para(String::from(FORM_TOO_LARGE))
    });
    before.append(&mut after);
    before
}
