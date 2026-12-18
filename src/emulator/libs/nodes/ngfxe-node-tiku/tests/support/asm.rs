// SPDX-License-Identifier: MPL-2.0

//! ARM code for the node's tests, assembled from words, literals and named places.

#![allow(dead_code, reason = "not every test binary assembles ARM code")]

use ngfxe_node_tiku::ENTRY;

/// ARM words with their literals after them, and branches to places by name.
#[derive(Default)]
pub(crate) struct Asm {
    words: Vec<u32>,
    literals: Vec<(usize, u32)>,
    to: Vec<(usize, &'static str)>,
    at: Vec<(&'static str, usize)>,
}

impl Asm {
    pub(crate) fn op(&mut self, w: u32) -> &mut Asm {
        self.words.push(w);
        self
    }
    /// `LDR rd, =v`.
    pub(crate) fn lit(&mut self, rd: u32, v: u32) -> &mut Asm {
        self.literals.push((self.words.len(), v));
        self.op(0xE59F_0000 | rd << 12)
    }
    /// A branch of condition and link `w` (bits 31–24) to `name`.
    pub(crate) fn b(&mut self, w: u32, name: &'static str) -> &mut Asm {
        self.to.push((self.words.len(), name));
        self.op(w << 24)
    }
    pub(crate) fn label(&mut self, name: &'static str) -> &mut Asm {
        self.at.push((name, self.words.len()));
        self
    }
    /// Where label `name` lies in the die.
    pub(crate) fn addr(&self, name: &str) -> u32 {
        ENTRY + 4 * self.at.iter().find(|a| a.0 == name).unwrap().1 as u32
    }
    pub(crate) fn done(&mut self) -> Vec<u32> {
        let mut w = self.words.clone();
        for &(i, name) in &self.to {
            let t = self.at.iter().find(|a| a.0 == name).unwrap().1;
            w[i] |= (t as u32).wrapping_sub(i as u32 + 2) & 0x00FF_FFFF;
        }
        for &(i, v) in &self.literals {
            w[i] |= 4 * (w.len() - i - 2) as u32;
            w.push(v);
        }
        w
    }
}
