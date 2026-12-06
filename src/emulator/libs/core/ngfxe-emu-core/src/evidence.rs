// SPDX-License-Identifier: MPL-2.0

//! How a fact is known: the evidence tags of `CONTRIBUTING.md#evidence-tags`, carried by a descriptor's facts
//! (`ngfxe_desc::Ev`) and a model's notes (the DSP's shadow map). The ISA crates' tables depend on no emulator crate
//! and keep their own copy (`ngfxe_c55x_deltas::Tag`).

/// An evidence tag (`CONTRIBUTING.md#evidence-tags`).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Tag {
    /// Measured or read directly: a firmware trace, a register dump, a document, a source line, a run.
    C,
    /// Derived: the reasoning is stated at the source cited.
    D,
    /// Plausible and chosen; revisited on evidence.
    S,
    /// Unknown: a placeholder, or a hypothesis kept live beside the chosen value.
    U,
    /// Read in a source that gives facts only: one whose licence allows no more (GPL, LGPL, code with no licence, a
    /// third party's capture), proprietary documents (data sheets, patents, service manuals), or a simulator's word
    /// kept as commentary (ESIM's); nothing copied.
    R,
}

impl Tag {
    /// Its letter, as a note prints it: `'C'` … `'R'`.
    #[must_use]
    pub const fn letter(self) -> char {
        match self {
            Tag::C => 'C',
            Tag::D => 'D',
            Tag::S => 'S',
            Tag::U => 'U',
            Tag::R => 'R',
        }
    }

    /// The tag as the documents write it: `"\[C\]"` … `"\[R\]"`.
    #[must_use]
    pub const fn bracketed(self) -> &'static str {
        match self {
            Tag::C => "[C]",
            Tag::D => "[D]",
            Tag::S => "[S]",
            Tag::U => "[U]",
            Tag::R => "[R]",
        }
    }

    /// Its name, the letter alone (`"C"` … `"R"`): what a serialised descriptor writes.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Tag::C => "C",
            Tag::D => "D",
            Tag::S => "S",
            Tag::U => "U",
            Tag::R => "R",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Tag;

    #[test]
    fn a_tags_letter_name_and_bracketed_form_agree() {
        for t in [Tag::C, Tag::D, Tag::S, Tag::U, Tag::R] {
            let mut b = [0u8; 4];
            assert_eq!(t.name(), t.letter().encode_utf8(&mut b));
            assert_eq!(t.bracketed().len(), 3);
            assert_eq!(&t.bracketed()[1..2], t.name());
        }
    }
}
