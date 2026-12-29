// SPDX-License-Identifier: MPL-2.0

//! What the 9500 does with several of its keys that a computer has one key for.
//!
//! The keyboard has no Home, End, Page or Delete key. Its software does their work for Chr with the joystick and for
//! Shift with the Backspace key.

use ngfxe_desc::{Ev, Keypad, Stroke};

/// Which keys do what.
const DOES: Ev = Ev::c(
    "survey:9500 (05.22, a document of several pages: Chr with the joystick left and right goes to the ends of the \
     line, up and down by a page, with Ctrl too to the ends of the text; Ctrl with an arrow key goes by a word or a \
     paragraph; Shift with Backspace takes away the sign after the cursor; Chr with the arrow keys up and down zooms) \
     [C:run]",
);

/// What the phone does, by name.
pub(super) static STROKES: &[Stroke] = &[
    Keypad::PLUS,
    Stroke::with("kb-home", &["kb-func"], "kb-stick-left", DOES),
    Stroke::with("kb-end", &["kb-func"], "kb-stick-right", DOES),
    Stroke::with("kb-page-up", &["kb-func"], "kb-stick-up", DOES),
    Stroke::with("kb-page-down", &["kb-func"], "kb-stick-down", DOES),
    Stroke::with("kb-text-start", &["kb-ctrl", "kb-func"], "kb-stick-left", DOES),
    Stroke::with("kb-text-end", &["kb-ctrl", "kb-func"], "kb-stick-right", DOES),
    Stroke::with("kb-word-left", &["kb-ctrl"], "kb-left", DOES),
    Stroke::with("kb-word-right", &["kb-ctrl"], "kb-right", DOES),
    Stroke::with("kb-paragraph-up", &["kb-ctrl"], "kb-up", DOES),
    Stroke::with("kb-paragraph-down", &["kb-ctrl"], "kb-down", DOES),
    Stroke::with("kb-delete", &["kb-lshift"], "kb-backspace", DOES),
    Stroke::with("kb-zoom-in", &["kb-func"], "kb-up", DOES),
    Stroke::with("kb-zoom-out", &["kb-func"], "kb-down", DOES),
];
