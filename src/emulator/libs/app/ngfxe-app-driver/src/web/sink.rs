// SPDX-License-Identifier: MPL-2.0

//! The page's audio worklet as the core speaks to it ([`Sink`]): its port, and the memory it shares for the sound.

use std::cell::Cell;

use js_sys::{Array, Atomics, Int32Array, SharedArrayBuffer, Uint8Array};
use ngfxe_app_proto::protocol::sound_ring::share;
use wasm_bindgen::JsValue;
use web_sys::MessagePort;

/// The sound's sink: what the core says to it is heard in the order it was said.
pub(super) struct Sink {
    port: MessagePort,
    shared: Option<Memory>,
    /// The messages posted on the port.
    posted: Cell<u32>,
}

/// The sound's shared memory ([`share`]), the core's side.
struct Memory {
    words: Int32Array,
    bytes: Uint8Array,
    /// The slots written.
    written: Cell<u32>,
}

impl Sink {
    /// The worklet at `port`; `memory`: what the page shared with it for the sound.
    pub(super) fn new(port: MessagePort, memory: Option<SharedArrayBuffer>) -> Sink {
        let shared = memory
            .filter(|m| m.byte_length() as usize == share::LEN)
            .map(|m| Memory {
                words: Int32Array::new(&m),
                bytes: Uint8Array::new(&m),
                written: Cell::new(0),
            });
        Sink {
            port,
            shared,
            posted: Cell::new(0),
        }
    }

    /// Says `what` on the port.
    pub(super) fn say(&self, what: &JsValue) {
        let _ = self.port.post_message(what);
        self.count();
    }

    /// Hands `pcm` over, a PCM message (`ngfxe_emu_proto::PcmHeader`): in shared memory where a slot is free, else on
    /// the port.
    pub(super) fn sound(&self, pcm: &[u8]) {
        if self.shared.as_ref().is_some_and(|s| s.put(pcm, self.posted.get())) {
            return;
        }
        let buf = Uint8Array::from(pcm).buffer();
        let _ = self.port.post_message_with_transferable(&buf, &Array::of1(&buf));
        self.count();
    }

    fn count(&self) {
        self.posted.set(self.posted.get().wrapping_add(1));
    }
}

impl Memory {
    /// Writes `pcm` into the next slot, after `posted` messages on the port. False: the worklet doesn't have the memory,
    /// or [`share::slot`] has no place for it.
    fn put(&self, pcm: &[u8], posted: u32) -> bool {
        let word = |at| Atomics::load(&self.words, at).map_or(0, i32::cast_unsigned);
        let written = self.written.get();
        let Some(at) = share::slot(written, word(share::READ), pcm.len()).filter(|_| word(share::READY) == 1) else {
            return false;
        };
        // in bounds: a slot's place, and a message no longer than its room
        let (word, from, len) = (at as u32 / 4, (at + share::SLOT_HEAD) as u32, pcm.len() as u32);
        self.words.set_index(word, len.cast_signed());
        self.words.set_index(word + 1, posted.cast_signed());
        self.bytes.subarray(from, from + len).copy_from(pcm);
        self.written.set(written.wrapping_add(1));
        Atomics::store(&self.words, share::WRITTEN, self.written.get().cast_signed()).is_ok()
    }
}
