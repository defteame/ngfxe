// SPDX-License-Identifier: MPL-2.0

//! The built-in sounds a machine has been given, by SHA-256, and the wants: what a consumer (a station, a call's far
//! end, the microphone) asked for and has not been given, each asked of the host once. The content is never state:
//! like the microphone's file and the camera's scene, it is the world outside the phone, so no snapshot holds it and a
//! load keeps it.
//!
//! A consumer asks with [`SoundStore::content`] or [`SoundStore::pcm`] whenever it would play the sound. Until the host
//! gives it, the consumer gets nothing and plays silence, and the want is recorded ([`SoundStore::drain_wants`]). The
//! host's answer comes between steps ([`SoundStore::give`], from
//! [`PhoneIo::sound_supply`](super::PhoneIo::sound_supply)), so the sound is heard from a step the replay log records;
//! a late answer (a browser's fetch) is silence until then, the same in the replay. `ngfxe_sounds::find` says which
//! sound a SHA-256 names.

use alloc::sync::Arc;
use alloc::vec::Vec;

/// A built-in sound as the host gives it: samples (a decoding the set names) or frames (an item's far end's, a
/// codec's), shared, never state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SoundContent {
    /// 16-bit samples, interleaved, at the rate and channels the decoding names.
    Pcm(Arc<[i16]>),
    /// Frames as stored (`ngfxe_sounds::Codec::octets` each).
    Frames(Arc<[u8]>),
}

/// The given sounds and the wants.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SoundStore {
    have: Vec<([u8; 32], SoundContent)>,
    /// Asked for and not handed to the host yet.
    wants: Vec<[u8; 32]>,
    /// Ever asked for (each is asked once).
    asked: Vec<[u8; 32]>,
}

impl SoundStore {
    /// The content of `sha256`, if given; else the want is recorded (once).
    fn get(&mut self, sha256: &[u8; 32]) -> Option<&SoundContent> {
        if let Some(k) = self.have.iter().position(|(s, _)| s == sha256) {
            return self.have.get(k).map(|(_, c)| c);
        }
        if !self.asked.contains(sha256) {
            self.asked.push(*sha256);
            self.wants.push(*sha256);
        }
        None
    }

    /// The content of `sha256`, if given (else asked for).
    pub fn content(&mut self, sha256: &[u8; 32]) -> Option<SoundContent> {
        self.get(sha256).cloned()
    }

    /// The samples of `sha256`, if given (else asked for).
    pub fn pcm(&mut self, sha256: &[u8; 32]) -> Option<Arc<[i16]>> {
        match self.get(sha256)? {
            SoundContent::Pcm(p) => Some(Arc::clone(p)),
            SoundContent::Frames(_) => None,
        }
    }

    /// Whether `sha256` has been given.
    #[must_use]
    pub fn has(&self, sha256: &[u8; 32]) -> bool {
        self.have.iter().any(|(s, _)| s == sha256)
    }

    /// Whether `sha256` has been asked for and not given: what a host's answer may be for.
    #[must_use]
    pub fn awaits(&self, sha256: &[u8; 32]) -> bool {
        self.asked.contains(sha256) && !self.has(sha256)
    }

    /// The host's answer: `content` is the sound `sha256` (the caller checked it is). False when it was given before.
    pub fn give(&mut self, sha256: [u8; 32], content: SoundContent) -> bool {
        if self.has(&sha256) {
            return false;
        }
        if !self.asked.contains(&sha256) {
            self.asked.push(sha256);
        }
        self.wants.retain(|w| *w != sha256);
        self.have.push((sha256, content));
        true
    }

    /// The wants not handed to the host yet, onto `out`, each once.
    pub fn drain_wants(&mut self, out: &mut Vec<[u8; 32]>) {
        out.append(&mut self.wants);
    }

    /// Pushes onto `out` every sound asked for and not given (after a load, the host is asked again for what still
    /// waits). The wants not handed over yet are among them, so they count as handed over now.
    pub fn waiting(&mut self, out: &mut Vec<[u8; 32]>) {
        self.wants.clear();
        out.extend(self.asked.iter().filter(|a| !self.has(a)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_want_is_asked_once_and_given_once() {
        let mut s = SoundStore::default();
        let a = [1u8; 32];
        assert!(s.pcm(&a).is_none());
        assert!(s.pcm(&a).is_none());
        let mut w = Vec::new();
        s.drain_wants(&mut w);
        assert_eq!(w, [a]);
        s.drain_wants(&mut w);
        assert_eq!(w.len(), 1, "asked once");
        assert!(s.awaits(&a));
        assert!(s.give(a, SoundContent::Pcm(Arc::from(&[1i16, 2][..]))));
        assert!(!s.give(a, SoundContent::Pcm(Arc::from(&[3i16][..]))), "given once");
        assert_eq!(s.pcm(&a).as_deref(), Some(&[1i16, 2][..]));
        assert!(!s.awaits(&a));
    }
}
