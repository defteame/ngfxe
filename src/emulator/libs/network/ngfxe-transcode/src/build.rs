// SPDX-License-Identifier: MPL-2.0

//! A page's tokens ([`crate::html`]) built into the gateway's document ([`crate::doc`]).
//!
//! Kept: text with white space collapsed (`pre` keeps its lines); each block element as a paragraph; headings; list
//! items with a bullet or number; table rows, cells joined by ` | `; bold; line breaks; links, resolved against the
//! page or its `<base>` and rewritten for the phone; images, at most [`IMAGES_MAX`] (a lazy loader's `data-src` when
//! `src` is a placeholder, else the first of `srcset`; never a `data:` URI, an SVG, or one 2 pixels wide or high or
//! less), for a page as HTML with the size the site gives them, scaled as the pictures are ([`image::fit`]); forms
//! ([`crate::doc::Field`]); a `<meta refresh>` target as a first link; `noscript` content (the phone runs
//! no script). Dropped: the elements in [`SKIP`], a button outside a form, and every element marked hidden (`hidden`,
//! `aria-hidden="true"`, inline `display:none` or `visibility:hidden`). The title is `<title>`, else the first
//! heading, else the host.
//!
//! The page's main content (`<main>` or `role="main"`) comes first, then the rest (header, menus, side bars, footer)
//! \[S: on a 128-pixel screen a site's menu would otherwise fill the first screens\].

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::doc::{Block, Doc, Field, Form, FormPart, Inline};
use crate::html::{self, Tok};
use crate::{image, url};

/// The most images a document keeps \[S\]: each is another request over a slow link.
pub(crate) const IMAGES_MAX: usize = 16;
/// The most text a document keeps, in octets \[S\]; past it, a note says the rest was cut.
pub(crate) const TEXT_MAX: usize = 256 * 1024;
/// The most tokens read from a page \[S\].
pub(crate) const TOKENS_MAX: usize = 200_000;

/// Elements whose whole content is dropped.
const SKIP: &[&str] = &[
    "script", "style", "template", "svg", "math", "canvas", "iframe", "object", "video", "audio", "noembed",
    "noframes", "datalist", "dialog",
];
/// Elements that take no content.
const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr",
    "keygen",
];
/// Elements that start a new block.
const BLOCKS: &[&str] = &[
    "p",
    "div",
    "section",
    "article",
    "header",
    "footer",
    "nav",
    "aside",
    "main",
    "ul",
    "ol",
    "li",
    "dl",
    "dt",
    "dd",
    "table",
    "tr",
    "tbody",
    "thead",
    "tfoot",
    "caption",
    "blockquote",
    "pre",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "form",
    "fieldset",
    "legend",
    "figure",
    "figcaption",
    "address",
    "details",
    "summary",
    "hr",
    "center",
    "body",
    "html",
    "noscript",
    "card",
    "menu",
    "hgroup",
    "picture",
];

/// A choice's options: value and label.
type Options = Vec<(String, String)>;
/// A `select` being read: name, options, the selected index, and the option being read (value, text).
type Select = (String, Options, usize, Option<(String, String)>);
/// A radio group being read: name, options, the checked index.
type Radios = (String, Options, usize);

/// The value of an option without `value`, replaced by its text when the option ends.
const VALUE_IS_TEXT: &str = "\u{0}";

/// Adds the option being read (`cur`), if any, to `opts`: its text trimmed, and used as the value when it had none
/// ([`VALUE_IS_TEXT`]).
fn finish_option(opts: &mut Options, cur: &mut Option<(String, String)>) {
    if let Some((mut v, t)) = cur.take() {
        let t = String::from(t.trim());
        if v == VALUE_IS_TEXT {
            v.clone_from(&t);
        }
        opts.push((v, t));
    }
}

#[derive(Default)]
struct Builder<'a> {
    base: String,
    /// The browser's pictures, when its pages name their size.
    sizes: Option<&'a image::Policy>,
    doc: Doc,
    cur: Vec<Inline>,
    heading: bool,
    bold: u32,
    pre: u32,
    link: Option<(String, String, bool)>,
    skip: Vec<String>,
    title: Option<String>,
    in_title: bool,
    lists: Vec<(bool, u32)>,
    row_cells: u32,
    form: Option<Form>,
    form_text: String,
    select: Option<Select>,
    textarea: Option<(String, String)>,
    button: Option<(String, String)>,
    radios: Vec<Radios>,
    images: usize,
    text_len: usize,
    refresh: Option<String>,
    cut: bool,
    /// Inside the main content: its element name and how deep that name nests.
    main: Option<(String, u32)>,
    /// Whether each block of `doc.blocks` came from the main content.
    in_main: Vec<bool>,
}

fn hidden(attrs: &[(String, String)]) -> bool {
    if html::attr(attrs, "hidden").is_some() || html::attr(attrs, "aria-hidden") == Some("true") {
        return true;
    }
    html::attr(attrs, "style").is_some_and(|s| {
        let s: String = s
            .chars()
            .filter(|c| !c.is_ascii_whitespace())
            .collect::<String>()
            .to_ascii_lowercase();
        s.contains("display:none") || s.contains("visibility:hidden")
    })
}

impl Builder<'_> {
    fn resolve(&self, href: &str) -> Option<String> {
        url::resolve(&self.base, href).and_then(|u| url::for_phone(&u))
    }

    /// Adds text where it belongs (the title, a form control, a link or the line), white space collapsed.
    fn text(&mut self, t: &str) {
        if self.in_title {
            self.title.get_or_insert_with(String::new).push_str(t);
            return;
        }
        if let Some((_, s)) = &mut self.textarea {
            s.push_str(t);
            return;
        }
        if let Some((_, _, _, Some((_, s)))) = &mut self.select {
            s.push_str(t);
            return;
        }
        if let Some((_, s)) = &mut self.button {
            s.push_str(t);
            return;
        }
        if self.text_len > TEXT_MAX {
            self.cut = true;
            return;
        }
        self.text_len += t.len();
        if self.pre > 0 {
            for (i, line) in t.split('\n').enumerate() {
                if i > 0 {
                    self.push(Inline::Break);
                }
                if !line.is_empty() {
                    self.push_str(&line.replace('\t', "    "));
                }
            }
            return;
        }
        let mut s = String::with_capacity(t.len());
        let mut space = false;
        for c in t.chars() {
            if c.is_whitespace() && c != '\u{A0}' {
                space = true;
            } else {
                if space {
                    s.push(' ');
                    space = false;
                }
                s.push(c);
            }
        }
        if space {
            s.push(' ');
        }
        if s.is_empty() {
            return;
        }
        if self.form.is_some() {
            if !(self.form_text.is_empty() && s == " ") {
                self.form_text.push_str(&s);
            }
            return;
        }
        if let Some((_, lt, _)) = &mut self.link {
            lt.push_str(&s);
            return;
        }
        self.push_str(&s);
    }

    fn at_line_start(&self) -> bool {
        match self.cur.last() {
            None | Some(Inline::Break) => true,
            Some(Inline::Text(t) | Inline::Bold(t)) => t.ends_with(' '),
            _ => false,
        }
    }

    fn push_str(&mut self, s: &str) {
        let s = if self.at_line_start() && self.pre == 0 {
            s.trim_start_matches(' ')
        } else {
            s
        };
        if s.is_empty() {
            return;
        }
        let bold = self.bold > 0 && !self.heading;
        match self.cur.last_mut() {
            Some(Inline::Text(t)) if !bold => t.push_str(s),
            Some(Inline::Bold(t)) if bold => t.push_str(s),
            _ => self.cur.push(if bold {
                Inline::Bold(String::from(s))
            } else {
                Inline::Text(String::from(s))
            }),
        }
    }

    fn push(&mut self, i: Inline) {
        if matches!(i, Inline::Break) && self.cur.is_empty() {
            return;
        }
        self.cur.push(i);
    }

    fn end_block(&mut self) {
        self.close_link();
        // no trailing space or break
        while let Some(last) = self.cur.last_mut() {
            match last {
                Inline::Break => {
                    self.cur.pop();
                }
                Inline::Text(t) | Inline::Bold(t) => {
                    let n = t.trim_end().len();
                    t.truncate(n);
                    if t.is_empty() {
                        self.cur.pop();
                    } else {
                        break;
                    }
                }
                _ => break,
            }
        }
        if !self.cur.is_empty() {
            let v = core::mem::take(&mut self.cur);
            let b = if self.heading {
                Block::Heading(v)
            } else {
                Block::Para(v)
            };
            self.push_block(b);
        }
        self.row_cells = 0;
    }

    fn push_block(&mut self, b: Block) {
        self.doc.blocks.push(b);
        self.in_main.push(self.main.is_some());
    }

    fn close_link(&mut self) {
        if let Some((href, text, had_img)) = self.link.take() {
            if href.is_empty() {
                return; // a link the phone cannot follow (a script, a fragment): its text is dropped too
            }
            let lead = text.starts_with(' ') && !self.at_line_start();
            let trail = text.ends_with(' ');
            let t = text.trim();
            let t = if t.is_empty() && !had_img {
                String::from("[link]")
            } else {
                String::from(t)
            };
            if !t.is_empty() {
                if lead {
                    self.push_str(" ");
                }
                self.cur.push(Inline::Link(href, t));
                if trail {
                    self.cur.push(Inline::Text(String::from(" ")));
                }
            } else if let Some(Inline::Image(_, alt, _)) = self.cur.last() {
                // an image link: the image, then a link with its alt text below
                let alt = if alt.is_empty() {
                    String::from("[link]")
                } else {
                    alt.clone()
                };
                self.cur.push(Inline::Break);
                self.cur.push(Inline::Link(href, alt));
            }
        }
    }

    fn flush_form_text(&mut self) {
        let t = self.form_text.trim();
        if !t.is_empty() {
            let t = String::from(t);
            if let Some(f) = &mut self.form {
                f.parts.push(FormPart::Text(t));
            }
        }
        self.form_text.clear();
    }

    fn field(&mut self, f: Field) {
        self.flush_form_text();
        if let Some(form) = &mut self.form {
            form.parts.push(FormPart::Field(f));
        }
    }

    fn image(&mut self, attrs: &[(String, String)]) {
        let given = |k: &str| html::attr(attrs, k).and_then(|v| v.trim_end_matches("px").parse::<u32>().ok());
        let (width, height) = (given("width"), given("height"));
        if [width, height].into_iter().flatten().any(|v| v <= 2) {
            return;
        }
        let size = self
            .sizes
            .and_then(|p| Some(image::fit(width?, height?, p.max_w, p.max_h)));
        let pick = |k: &str| html::attr(attrs, k).filter(|v| !v.trim().is_empty() && !v.trim().starts_with("data:"));
        let src = pick("src")
            .filter(|s| !s.contains("placeholder") && !s.contains("blank.gif") && !s.contains("spacer"))
            .or_else(|| pick("data-src"))
            .or_else(|| pick("data-original"))
            .or_else(|| pick("data-lazy-src"))
            .or_else(|| pick("src"))
            .map(String::from)
            .or_else(|| {
                let set = pick("srcset").or_else(|| pick("data-srcset"))?;
                set.split(',')
                    .next()
                    .and_then(|c| c.split_whitespace().next())
                    .map(String::from)
            });
        let alt = html::attr(attrs, "alt").unwrap_or("").trim();
        let alt: String = alt.chars().take(80).collect();
        let Some(src) = src else {
            return;
        };
        let lower = src.to_ascii_lowercase();
        let svg = lower.split(['?', '#']).next().unwrap_or("").ends_with(".svg");
        match self.resolve(&src) {
            Some(u) if !svg && self.images < IMAGES_MAX => {
                self.images += 1;
                if let Some(l) = &mut self.link {
                    l.2 = true;
                }
                if self.form.is_none() {
                    self.cur.push(Inline::Image(u, alt, size));
                }
            }
            _ => {
                if !alt.is_empty() {
                    self.text(&format!("[{alt}]"));
                }
            }
        }
    }

    fn start(&mut self, name: &str, attrs: &[(String, String)], self_closing: bool) {
        let void = VOID.contains(&name) || self_closing;
        if !self.skip.is_empty() {
            if !void && self.skip.last().is_some_and(|s| s == name) {
                self.skip.push(String::from(name));
            }
            return;
        }
        if name == "title" {
            self.in_title = self.title.is_none();
            return;
        }
        let hide = hidden(attrs);
        if !void && !hide {
            match &mut self.main {
                Some((t, n)) if t == name => *n += 1,
                None if name == "main" || html::attr(attrs, "role").is_some_and(|r| r.eq_ignore_ascii_case("main")) => {
                    self.end_block();
                    self.main = Some((String::from(name), 1));
                }
                _ => {}
            }
        }
        if hide && name != "input" || (SKIP.contains(&name) && !void) || (name == "button" && self.form.is_none()) {
            if !void {
                self.skip.push(String::from(name));
            }
            return;
        }
        match name {
            "base" => {
                if let Some(h) = html::attr(attrs, "href")
                    && let Some(u) = url::resolve(&self.base, h)
                {
                    self.base = u;
                }
            }
            "meta" => {
                if html::attr(attrs, "http-equiv").is_some_and(|v| v.eq_ignore_ascii_case("refresh")) {
                    let c = html::attr(attrs, "content").unwrap_or("");
                    if let Some(p) = c.to_ascii_lowercase().find("url=") {
                        let target = c[p + 4..].trim().trim_matches(['\'', '"']);
                        self.refresh = self.resolve(target);
                    }
                }
            }
            "br" => {
                if self.form.is_some() {
                    self.form_text.push(' ');
                } else {
                    self.close_link();
                    self.push(Inline::Break);
                }
            }
            "img" => self.image(attrs),
            "a" => {
                self.close_link();
                if self.form.is_none()
                    && let Some(h) = html::attr(attrs, "href")
                {
                    let dead = h.trim().starts_with('#');
                    let to = if dead { None } else { self.resolve(h) };
                    self.link = Some((to.unwrap_or_default(), String::new(), false));
                }
            }
            "b" | "strong" => self.bold += 1,
            "td" | "th" => {
                if self.row_cells > 0 && !self.cur.is_empty() && self.form.is_none() {
                    self.close_link();
                    self.push_str(" | ");
                }
                self.row_cells += 1;
            }
            "form" => {
                self.end_block();
                self.form_text.clear();
                let action = html::attr(attrs, "action")
                    .filter(|a| !a.trim().is_empty())
                    .unwrap_or("");
                let action = if action.is_empty() {
                    self.resolve(&self.base.clone())
                } else {
                    self.resolve(action)
                };
                let post = html::attr(attrs, "method").is_some_and(|m| m.eq_ignore_ascii_case("post"));
                self.form = action.map(|action| Form {
                    action,
                    post,
                    parts: Vec::new(),
                });
            }
            "input" if self.form.is_some() => {
                let ty = html::attr(attrs, "type").unwrap_or("text").to_ascii_lowercase();
                let name = String::from(html::attr(attrs, "name").unwrap_or(""));
                let value = String::from(html::attr(attrs, "value").unwrap_or(""));
                match ty.as_str() {
                    "hidden" => {
                        if !name.is_empty() {
                            self.field(Field::Hidden { name, value });
                        }
                    }
                    "submit" | "image" => self.field(Field::Submit {
                        name,
                        label: if value.is_empty() {
                            String::from("Submit")
                        } else {
                            value
                        },
                    }),
                    "checkbox" => {
                        if !name.is_empty() {
                            let v = if value.is_empty() { String::from("on") } else { value };
                            let on = html::attr(attrs, "checked").is_some();
                            self.field(Field::Select {
                                name,
                                options: alloc::vec![(String::new(), String::from("No")), (v, String::from("Yes"))],
                                selected: usize::from(on),
                            });
                        }
                    }
                    "radio" => {
                        if !name.is_empty() {
                            let on = html::attr(attrs, "checked").is_some();
                            match self.radios.iter_mut().find(|(n, _, _)| *n == name) {
                                Some((_, opts, sel)) => {
                                    if on {
                                        *sel = opts.len();
                                    }
                                    opts.push((value.clone(), value));
                                }
                                None => {
                                    self.flush_form_text();
                                    self.radios.push((name.clone(), alloc::vec![(value.clone(), value)], 0));
                                    // the group's place: a select filled in when the form ends
                                    if let Some(f) = &mut self.form {
                                        f.parts.push(FormPart::Field(Field::Select {
                                            name,
                                            options: Vec::new(),
                                            selected: 0,
                                        }));
                                    }
                                }
                            }
                        }
                    }
                    "reset" | "file" | "button" => {}
                    _ => {
                        if !name.is_empty() {
                            self.field(Field::Text {
                                name,
                                value,
                                password: ty == "password",
                            });
                        }
                    }
                }
            }
            "select" if self.form.is_some() => {
                let name = String::from(html::attr(attrs, "name").unwrap_or(""));
                self.select = Some((name, Vec::new(), 0, None));
            }
            "option" => {
                if let Some((_, opts, sel, cur)) = &mut self.select {
                    finish_option(opts, cur);
                    if html::attr(attrs, "selected").is_some() {
                        *sel = opts.len();
                    }
                    let v = html::attr(attrs, "value").unwrap_or(VALUE_IS_TEXT);
                    *cur = Some((String::from(v), String::new()));
                }
            }
            "textarea" if self.form.is_some() => {
                self.textarea = Some((String::from(html::attr(attrs, "name").unwrap_or("")), String::new()));
            }
            "button" => {
                let ty = html::attr(attrs, "type").unwrap_or("submit");
                if ty.eq_ignore_ascii_case("submit") {
                    self.button = Some((String::from(html::attr(attrs, "name").unwrap_or("")), String::new()));
                } else {
                    self.skip.push(String::from(name));
                }
            }
            "pre" | "textarea" | "listing" => {
                self.end_block();
                self.pre += 1;
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.end_block();
                self.heading = true;
            }
            "ul" | "ol" | "menu" => {
                self.end_block();
                self.lists.push((name == "ol", 0));
            }
            "li" => {
                self.end_block();
                let mark = match self.lists.last_mut() {
                    Some((true, n)) => {
                        *n += 1;
                        format!("{n}. ")
                    }
                    _ => String::from("- "),
                };
                if self.form.is_none() {
                    self.push_str(&mark);
                }
            }
            _ => {
                if BLOCKS.contains(&name) {
                    self.end_block();
                }
            }
        }
    }

    fn end(&mut self, name: &str) {
        if !self.skip.is_empty() {
            if self.skip.last().is_some_and(|s| s == name) {
                self.skip.pop();
            }
            return;
        }
        if let Some((t, n)) = &mut self.main
            && t == name
        {
            *n -= 1;
            if *n == 0 {
                self.close_link();
                self.end_block();
                self.main = None;
            }
        }
        match name {
            "title" => self.in_title = false,
            "a" => self.close_link(),
            "b" | "strong" => self.bold = self.bold.saturating_sub(1),
            "form" => {
                self.flush_form_text();
                if let Some(mut f) = self.form.take() {
                    // fill in the radio groups' selects
                    for part in &mut f.parts {
                        if let FormPart::Field(Field::Select {
                            name,
                            options,
                            selected,
                        }) = part
                            && options.is_empty()
                            && let Some((_, o, s)) = self.radios.iter().find(|(n, _, _)| n == name)
                        {
                            options.clone_from(o);
                            *selected = *s;
                        }
                    }
                    self.radios.clear();
                    let fields = f
                        .parts
                        .iter()
                        .any(|p| matches!(p, FormPart::Field(Field::Text { .. } | Field::Select { .. })));
                    if fields {
                        if !f
                            .parts
                            .iter()
                            .any(|p| matches!(p, FormPart::Field(Field::Submit { .. })))
                        {
                            f.parts.push(FormPart::Field(Field::Submit {
                                name: String::new(),
                                label: String::from("Submit"),
                            }));
                        }
                        self.push_block(Block::Form(f));
                    } else {
                        // no field to fill: the form's text as paragraphs
                        for p in f.parts {
                            if let FormPart::Text(t) = p {
                                self.cur.push(Inline::Text(t));
                                self.end_block();
                            }
                        }
                    }
                }
            }
            "option" | "select" => {
                if let Some((_, opts, _, cur)) = &mut self.select {
                    finish_option(opts, cur);
                }
                if name == "select"
                    && let Some((n, options, selected, _)) = self.select.take()
                    && !n.is_empty()
                    && !options.is_empty()
                {
                    self.field(Field::Select {
                        name: n,
                        options,
                        selected,
                    });
                }
            }
            "textarea" => {
                self.pre = self.pre.saturating_sub(1);
                if let Some((n, v)) = self.textarea.take()
                    && !n.is_empty()
                {
                    self.field(Field::Text {
                        name: n,
                        value: v,
                        password: false,
                    });
                }
            }
            "button" => {
                if let Some((n, t)) = self.button.take() {
                    let t = String::from(t.trim());
                    self.field(Field::Submit {
                        name: n,
                        label: if t.is_empty() { String::from("Submit") } else { t },
                    });
                }
            }
            "pre" | "listing" => {
                self.end_block();
                self.pre = self.pre.saturating_sub(1);
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.end_block();
                self.heading = false;
            }
            "ul" | "ol" | "menu" => {
                self.end_block();
                self.lists.pop();
            }
            _ => {
                if BLOCKS.contains(&name) {
                    self.end_block();
                }
            }
        }
    }
}

/// The document built from the page text `src`, found at the URL `base`; its images keep the size their site gives, as
/// `sizes` scales them (`None`: no size).
#[must_use]
pub(crate) fn build(src: &str, base: &str, sizes: Option<&image::Policy>) -> Doc {
    let mut b = Builder {
        base: String::from(base),
        sizes,
        ..Builder::default()
    };
    for t in html::tokenize(src, TOKENS_MAX) {
        match t {
            Tok::Start(n, a, sc) => b.start(&n, &a, sc),
            Tok::End(n) => b.end(&n),
            Tok::Text(s) => {
                if b.skip.is_empty() {
                    b.text(&s);
                }
            }
            Tok::Raw(_) => {}
        }
    }
    b.end("form");
    b.end_block();
    // the main content first; each part keeps its order
    if b.in_main.iter().any(|&m| m) && b.in_main.iter().any(|&m| !m) {
        let blocks = core::mem::take(&mut b.doc.blocks);
        let (mut main, mut rest): (Vec<Block>, Vec<Block>) = (Vec::new(), Vec::new());
        for (bl, m) in blocks.into_iter().zip(b.in_main.iter()) {
            if *m {
                main.push(bl);
            } else {
                rest.push(bl);
            }
        }
        main.extend(rest);
        b.doc.blocks = main;
    }
    if let Some(r) = b.refresh.take() {
        b.doc
            .blocks
            .insert(0, Block::Para(alloc::vec![Inline::Link(r, String::from("Continue"))]));
    }
    if b.cut {
        b.doc.blocks.push(Block::Para(alloc::vec![Inline::Text(String::from(
            "(The rest of this page was cut.)"
        ))]));
    }
    let title = b
        .title
        .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
        .unwrap_or_default();
    b.doc.title = if title.is_empty() {
        b.doc
            .blocks
            .iter()
            .find_map(|bl| match bl {
                Block::Heading(v) => v.iter().find_map(|i| match i {
                    Inline::Text(t) => Some(t.clone()),
                    _ => None,
                }),
                _ => None,
            })
            .unwrap_or_else(|| url::parse(base).map(|p| p.host()).unwrap_or_default())
    } else {
        title
    };
    b.doc
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(t: &str) -> String {
        String::from(t)
    }

    #[test]
    fn a_modern_page_keeps_its_text_and_links() {
        let page = r#"<!doctype html><html lang="en"><head><title> The   News </title>
            <meta charset="utf-8"><script>var x = "<p>no</p>";</script><style>.a{}</style>
            <link rel="stylesheet" href="/s.css"></head>
            <body><header><nav><a href="/">Home</a> <a href="https://ex.org/world">World</a></nav></header>
            <main><article><h1>Big   story</h1><p>First <b>bold</b> line.<br>Second line with
            <a href="story/2?x=1&amp;y=2#top">a link</a>.</p>
            <div hidden>secret</div><div style="display: none">gone</div><span aria-hidden="true">x</span>
            <ul><li>one</li><li>two <a href="javascript:void(0)">js</a></li></ul>
            <ol><li>first</li><li>second</li></ol>
            <table><tr><td>a</td><td>b</td></tr></table>
            <img src="data:image/gif;base64,R0lGOD" data-src="/pics/a.jpg" alt="A picture">
            <img src="/pixel.gif" width="1" height="1"><img src="/logo.svg" alt="Logo">
            <noscript>Turn on scripts</noscript><svg><text>no</text></svg>
            <button onclick="x()">Menu</button><template><p>no</p></template>
            </article></main></body></html>"#;
        let d = build(page, "https://ex.org/news/today", None);
        assert_eq!(d.title, "The News");
        let want = [
            Block::Heading(alloc::vec![Inline::Text(s("Big story"))]),
            Block::Para(alloc::vec![
                Inline::Text(s("First ")),
                Inline::Bold(s("bold")),
                Inline::Text(s(" line.")),
                Inline::Break,
                Inline::Text(s("Second line with ")),
                Inline::Link(s("http://ex.org/news/story/2?x=1&y=2"), s("a link")),
                Inline::Text(s(".")),
            ]),
            Block::Para(alloc::vec![Inline::Text(s("- one"))]),
            Block::Para(alloc::vec![Inline::Text(s("- two"))]),
            Block::Para(alloc::vec![Inline::Text(s("1. first"))]),
            Block::Para(alloc::vec![Inline::Text(s("2. second"))]),
            Block::Para(alloc::vec![Inline::Text(s("a | b"))]),
            Block::Para(alloc::vec![
                Inline::Image(s("http://ex.org/pics/a.jpg"), s("A picture"), None),
                Inline::Text(s(" [Logo]")),
            ]),
            Block::Para(alloc::vec![Inline::Text(s("Turn on scripts"))]),
            // the header's menu after the main content
            Block::Para(alloc::vec![
                Inline::Link(s("http://ex.org/"), s("Home")),
                Inline::Text(s(" ")),
                Inline::Link(s("http://ex.org/world"), s("World")),
            ]),
        ];
        assert_eq!(d.blocks, want, "{:#?}", d.blocks);
    }

    #[test]
    fn a_form_keeps_its_fields() {
        let page = r#"<form action="/search" method="GET"><label>Find:</label>
            <input type="search" name="q" value="x"><input type="hidden" name="t" value="1">
            <input type="checkbox" name="all" checked> All
            <input type="radio" name="r" value="a"><input type="radio" name="r" value="b" checked>
            <select name="s"><option>One<option value="2" selected>Two</select>
            <textarea name="m">hi</textarea><button type="submit">Go</button></form>"#;
        let d = build(page, "http://ex.org/", None);
        let Block::Form(f) = &d.blocks[0] else {
            panic!("{:?}", d.blocks)
        };
        assert_eq!((f.action.as_str(), f.post), ("http://ex.org/search", false));
        let want = [
            FormPart::Text(s("Find:")),
            FormPart::Field(Field::Text {
                name: s("q"),
                value: s("x"),
                password: false,
            }),
            FormPart::Field(Field::Hidden {
                name: s("t"),
                value: s("1"),
            }),
            FormPart::Field(Field::Select {
                name: s("all"),
                options: alloc::vec![(s(""), s("No")), (s("on"), s("Yes"))],
                selected: 1,
            }),
            FormPart::Text(s("All")),
            FormPart::Field(Field::Select {
                name: s("r"),
                options: alloc::vec![(s("a"), s("a")), (s("b"), s("b"))],
                selected: 1,
            }),
            FormPart::Field(Field::Select {
                name: s("s"),
                options: alloc::vec![(s("One"), s("One")), (s("2"), s("Two"))],
                selected: 1,
            }),
            FormPart::Field(Field::Text {
                name: s("m"),
                value: s("hi"),
                password: false,
            }),
            FormPart::Field(Field::Submit {
                name: s(""),
                label: s("Go"),
            }),
        ];
        assert_eq!(f.parts, want);
    }

    #[test]
    fn a_refresh_and_a_base_are_followed() {
        let d = build(
            r#"<head><base href="http://cdn.ex.org/x/"><meta http-equiv="refresh" content="0; URL='next.html'"></head>
               <body><a href="a">A</a></body>"#,
            "http://ex.org/",
            None,
        );
        assert_eq!(
            d.blocks[0],
            Block::Para(alloc::vec![Inline::Link(
                s("http://cdn.ex.org/x/next.html"),
                s("Continue")
            )])
        );
        assert_eq!(
            d.blocks[1],
            Block::Para(alloc::vec![Inline::Link(s("http://cdn.ex.org/x/a"), s("A"))])
        );
        assert_eq!(d.title, "ex.org", "no title, no heading: the host");
    }
}
