// SPDX-License-Identifier: MPL-2.0

//! What the phones of this family with an Edit key do with several of their keys.

use ngfxe_desc::{Ev, Keypad, Stroke};

/// The Edit key held with the navigation key or a soft key.
const MARKS: Ev = Ev::c(
    "survey:runs (6600 and 7610, in a message's text: with the Edit key held, the navigation key marks a sign for each \
     press that comes 800 ms or more after the Edit key went down, and up marks to the same place in the row above; a \
     press at 750 ms is lost, and an Edit key let go within 780 ms opens its menu; while it is held the soft keys are \
     Copy and Paste: three signs marked, copied and inserted elsewhere stand there) [C:run]",
);

/// The Edit key held for so long before the first press of the other, milliseconds.
const LEAD_MS: u32 = 850;

/// What such a phone does, by name.
pub(crate) static STROKES: &[Stroke] = &[
    Keypad::PLUS,
    Stroke::with("mark-up", &["edit"], "up", MARKS).after(LEAD_MS),
    Stroke::with("mark-down", &["edit"], "down", MARKS).after(LEAD_MS),
    Stroke::with("mark-left", &["edit"], "left", MARKS).after(LEAD_MS),
    Stroke::with("mark-right", &["edit"], "right", MARKS).after(LEAD_MS),
    Stroke::with("copy", &["edit"], "lsk", MARKS).after(LEAD_MS),
    Stroke::with("paste", &["edit"], "rsk", MARKS).after(LEAD_MS),
];
