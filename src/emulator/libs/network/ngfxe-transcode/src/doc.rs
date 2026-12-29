// SPDX-License-Identifier: MPL-2.0

//! The gateway's document: what is kept of a page (a title and blocks of text, links, images and simple forms),
//! whatever the page came as and whatever markup it is rendered in ([`crate::render`]). Its text has white space
//! collapsed, and its links are absolute and rewritten for the phone ([`crate::url::for_phone`]).

use alloc::string::String;
use alloc::vec::Vec;

/// A document.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Doc {
    /// Its title (the page's `<title>`, else its first heading, else the host).
    pub title: String,
    /// Its blocks, in order.
    pub blocks: Vec<Block>,
}

/// A block, starting on a new line.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Block {
    /// A paragraph (a `<p>`, a block element's text, a list item, a table row …).
    Para(Vec<Inline>),
    /// A heading, shown bold.
    Heading(Vec<Inline>),
    /// A form.
    Form(Form),
}

/// An inline item.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Inline {
    /// Text.
    Text(String),
    /// Bold text.
    Bold(String),
    /// A link: its target (for the phone) and its text.
    Link(String, String),
    /// An image: its source (for the phone), its alt text and, for a page as HTML, the size it is shown at (width,
    /// height) when its site gives one.
    Image(String, String, Option<(u32, u32)>),
    /// A line break.
    Break,
}

/// A form.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Form {
    /// Its action URL, for the phone.
    pub action: String,
    /// POST (else GET).
    pub post: bool,
    /// Its text and fields, in order.
    pub parts: Vec<FormPart>,
}

/// A form's text or field.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum FormPart {
    /// Text between fields (a label, an explanation).
    Text(String),
    /// A field.
    Field(Field),
}

/// A form field, of a kind both XHTML-MP and WML have.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Field {
    /// A line of text (`text`, `search`, `email`, `url`, `tel`, `number`, a `textarea`), or a password.
    Text {
        /// Its name.
        name: String,
        /// Its value.
        value: String,
        /// Whether it is a password (shown as stars).
        password: bool,
    },
    /// A value sent unchanged.
    Hidden {
        /// Its name.
        name: String,
        /// Its value.
        value: String,
    },
    /// A choice: a `select`, a radio group, or a checkbox (two options: off and its value).
    Select {
        /// Its name.
        name: String,
        /// The options: value and label.
        options: Vec<(String, String)>,
        /// The index of the option selected at first.
        selected: usize,
    },
    /// The button that sends the form: its name (empty: none sent) and label.
    Submit {
        /// Its name.
        name: String,
        /// Its label, and the value sent under its name.
        label: String,
    },
}
