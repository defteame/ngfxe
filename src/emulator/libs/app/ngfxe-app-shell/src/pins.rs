// SPDX-License-Identifier: MPL-2.0

//! What a kept phone was made as, and keeps, so kept phones do not follow defaults that later change: when a phone is
//! made, its record pins the board it runs as, what each DSP slot runs and the part fitted at each interchangeable
//! position ([`made`]); when it is started, a pin that differs from what a fresh resolution would give becomes the
//! session option that keeps it ([`apply`]). A pin equal to the current default adds nothing, so a new phone opens with
//! exactly the options, and the options identity, it would have without pins, and a record without pins pins nothing.
//!
//! The DSP is the launcher's to give the session (the page's choice for the phone, [`PhoneRecord::dsp`]); the per-slot
//! pins are kept beside it for a session that carries a choice per slot (options format 8). Both hosts make and start
//! phones through here.

use std::collections::BTreeMap;

use ngfxe_app_model::folder::PhoneRecord;
use ngfxe_catalogue::CATALOGUE;
use ngfxe_catalogue::fitted::alternatives;
use ngfxe_emu_proto::options::SessionOptions;

/// What a phone made now on the board `board` (its id) with the DSP `dsp` (`hle`, `lle`) pins: the board, each of its
/// DSP slots running `dsp`, each position's default part. `record`'s other fields stay; a board the catalogue lacks
/// pins its id alone.
pub fn made(record: &mut PhoneRecord, board: &str, dsp: &str) {
    board.clone_into(&mut record.board);
    record.slots = BTreeMap::new();
    record.fitted = BTreeMap::new();
    let Some(b) = CATALOGUE.board(board) else {
        return;
    };
    for s in ngfxe_catalogue::dsp::slots(b) {
        record.slots.insert(s.path, dsp.to_owned());
    }
    for a in alternatives(b) {
        record.fitted.insert(a.key, a.default.to_owned());
    }
}

/// The options that keep `record`'s pins in a session `o` whose image resolves, with no board named, to the board
/// `resolved` (its id): the pinned board where it differs and the options name none; on the board in effect, a pinned
/// display module where it differs from the board's default and the options name none. Anything already named in `o`
/// stands (the person's own choice).
pub fn apply(record: &PhoneRecord, o: &mut SessionOptions, resolved: &str) {
    if o.board.id.is_none() && !record.board.is_empty() && record.board != resolved {
        o.board.id = Some(record.board.clone());
    }
    let in_effect = o.board.id.as_deref().unwrap_or(resolved);
    let Some(b) = CATALOGUE.board(in_effect) else {
        return;
    };
    for a in alternatives(b) {
        let Some(pinned) = record.fitted.get(&a.key) else {
            continue;
        };
        let fits = a.parts.iter().any(|p| p == pinned);
        if a.display && fits && pinned != a.default && o.board.lcd.is_none() {
            o.board.lcd = Some(pinned.clone());
        }
    }
}
