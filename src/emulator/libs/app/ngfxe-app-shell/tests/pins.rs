// SPDX-License-Identifier: MPL-2.0

//! What a kept phone was made as, and keeps (`ngfxe_app_shell::pins`), on the registered boards: what a phone made now
//! pins, that pins equal to the current defaults add no option, and that a pin other than a later default keeps the
//! phone as it was made.

use std::collections::BTreeMap;

use ngfxe_app_model::folder::PhoneRecord;
use ngfxe_app_shell::pins::{apply, made};
use ngfxe_emu_proto::options::SessionOptions;

fn rh20(board: &str, dsp: &str) -> PhoneRecord {
    let mut r = PhoneRecord::default();
    made(&mut r, board, dsp);
    r
}

#[test]
fn a_phone_pins_its_board_its_dsp_per_slot_and_its_fitted_parts() {
    let r = rh20("rh20-0901", "hle");
    assert_eq!(r.board, "rh20-0901");
    assert_eq!(
        r.slots,
        BTreeMap::from([(String::from("upp.dsp"), String::from("hle"))])
    );
    assert_eq!(
        r.fitted,
        BTreeMap::from([(String::from("upp.I004"), String::from("lds172"))])
    );
    // RM-37's display module has no designator on record: its position by its index
    let r = rh20("rm37", "lle");
    assert_eq!(r.slots.get("upp.dsp").map(String::as_str), Some("lle"));
    assert_eq!(r.fitted.values().map(String::as_str).collect::<Vec<_>>(), ["lds172"]);
    assert!(r.fitted.keys().all(|k| k.starts_with("upp.part")), "{:?}", r.fitted);
    // a board the catalogue does not hold: its id alone
    let r = rh20("no-such-board", "hle");
    assert_eq!(
        (r.board.as_str(), r.slots.len(), r.fitted.len()),
        ("no-such-board", 0, 0)
    );
}

#[test]
fn pins_equal_to_today_s_defaults_add_no_option() {
    for board in ["rh20-0901", "rh20-0910", "rh20-0913", "rm37"] {
        let r = rh20(board, "hle");
        let mut o = SessionOptions::default();
        apply(&r, &mut o, board);
        assert_eq!(o, SessionOptions::default(), "{board}");
    }
    // a record written before pins pins nothing
    let mut o = SessionOptions::default();
    apply(&PhoneRecord::default(), &mut o, "rh20-0901");
    assert_eq!(o, SessionOptions::default());
}

#[test]
fn a_pin_another_than_today_s_default_keeps_the_phone_as_it_was_made() {
    // made on HWID 0913; the image now resolves to 0901 by default: the phone stays on 0913
    let mut r = rh20("rh20-0913", "hle");
    let mut o = SessionOptions::default();
    apply(&r, &mut o, "rh20-0901");
    assert_eq!(o.board.id.as_deref(), Some("rh20-0913"));
    // made with another display module than the board's default now: it keeps its own
    r.fitted.insert(String::from("upp.I004"), String::from("x4"));
    let mut o = SessionOptions::default();
    apply(&r, &mut o, "rh20-0913");
    assert_eq!((o.board.id, o.board.lcd.as_deref()), (None, Some("x4")));
    // the person's own choices stand
    let mut o = SessionOptions::default();
    o.board.id = Some(String::from("rh20-0910"));
    o.board.lcd = Some(String::from("sed15g10ito"));
    apply(&r, &mut o, "rh20-0901");
    assert_eq!(
        (o.board.id.as_deref(), o.board.lcd.as_deref()),
        (Some("rh20-0910"), Some("sed15g10ito"))
    );
    // a pinned part the board in effect cannot fit is no option
    r.fitted.insert(String::from("upp.I004"), String::from("no-such-panel"));
    let mut o = SessionOptions::default();
    apply(&r, &mut o, "rh20-0913");
    assert_eq!(o.board.lcd, None);
}
