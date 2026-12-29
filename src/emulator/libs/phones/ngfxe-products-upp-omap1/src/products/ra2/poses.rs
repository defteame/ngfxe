// SPDX-License-Identifier: MPL-2.0

//! The 9500's two positions: closed, with the cover's display and keypad, as a person has it before them first; open,
//! with the inner display, the command buttons beside it and the keyboard. The lid is the keyboard controller's to tell,
//! the application engine's switch 0.

use ngfxe_desc::light::LightKind;
use ngfxe_desc::{Ev, Fact, Hold, KeyWire, Pose, PoseLight, SwitchAt};

use super::keypad::KEYPAD;

/// Why the lid decides which keys count.
const LID: &str = "survey:9500 (the software, 05.22: its EKeyb.dll drops every key of the keyboard unless the lid \
                   counts as open, and tells the cover keypad's driver of the lid, which lets the command buttons \
                   through while it is open) [C:fw]; the power key held with the lid open changes nothing, with \
                   the lid closed it switches the telephone on, and off again [C:run]";

/// What the lights do.
const LIT: &str = "survey:9500 (the software, 05.22, on a new phone: with the lid open the inner display's light is at \
                   46 %, the third of its five steps, 6, 26, 46, 66 and 100 %, and at 6 % once it has dimmed by \
                   itself; with the lid closed it is dark, and the cover's display is lit with the cover's keys, at \
                   100 %) [C:run]";

/// Where the inner display says what the command buttons do.
const COMMANDS: &str = "survey:9500 (the software, 05.22: the column of the four commands begins at column 555 of 640 \
                        in Desk, Documents and Calendar, at 554 in Messaging and Contacts, and at 547 in Telephone and \
                        Web, whose first eight are its frame) [C:run]";

/// The light `of`, which a new phone's software lights at `usual` percent.
const fn lit(of: LightKind, usual: u8) -> Fact<PoseLight> {
    Fact::c(PoseLight { of, usual }, LIT)
}

/// The lid open, or closed.
const fn lid(open: bool) -> Option<SwitchAt> {
    Some(SwitchAt {
        node: "ape",
        switch: 0,
        position: open as u8,
    })
}

/// The command buttons beside the inner display, then the `N` keys of the keyboard: those its controller has.
const fn inside<const N: usize>() -> [&'static str; N] {
    let mut names = [""; N];
    let (mut i, mut n) = (0, 0);
    while i < KEYPAD.keys.len() {
        let key = &KEYPAD.keys[i];
        let command = matches!(key.name.as_bytes(), [b'c', b'b', b'a', _]);
        if command || matches!(key.wires, [(_, KeyWire::Controller { .. })]) {
            names[n] = key.name;
            n += 1;
        }
        i += 1;
    }
    assert!(n == N, "a key more or fewer than the board has");
    names
}

/// The keys reached with the lid open.
static INSIDE: [&str; 4 + 71] = inside();

/// The phone's positions. The key `special` is in neither: no picture of the phone shows it. Open, it is held sideways:
/// the hinge is along the closed phone's left edge, so the lid comes up with the cover's top at the right hand
/// (Nokia's pictures of the phone) \[C:doc\].
pub(super) static POSES: [Pose; 2] = [
    Pose {
        id: "closed",
        title: "Closed",
        at: lid(false),
        hold: Hold::Upright,
        displays: &[1],
        commands: None,
        light: lit(LightKind::Keypad, 100),
        keys: &[
            "power", "lsk", "rsk", "up", "down", "left", "right", "select", "send", "end", "1", "2", "3", "4", "5",
            "6", "7", "8", "9", "*", "0", "#",
        ],
        unanswered: &[],
        ev: Ev::c(LID),
    },
    Pose {
        id: "open",
        title: "Open",
        at: lid(true),
        hold: Hold::Right,
        displays: &[0],
        commands: Some(Fact::c(85, COMMANDS)),
        light: lit(LightKind::Display, 46),
        keys: &INSIDE,
        unanswered: &["power"],
        ev: Ev::c(LID),
    },
];
