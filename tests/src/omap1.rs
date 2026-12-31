// SPDX-License-Identifier: MPL-2.0

//! The phones with an application engine beside their modem (the 9500 and the 7710, [`PHONES`]) in a session, as an app
//! holds one: what the shared hand and eye ([`crate::phone`]) have on these, a lid, a pen and a second display, and the
//! desk each phone's trials start from ([`desk`]).
//!
//! A phone is a die of the factory's with the engine's DiskOnChip beside it ([`Memory`]). No firmware byte is kept: a
//! picture is known by its digest.

pub mod saves;
pub mod sound;
pub mod typing;

use std::ops::Range;
use std::sync::{LazyLock, OnceLock};

use ngfxe_assembly::any::AnyNode;
use ngfxe_catalogue::CATALOGUE;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::{DisplayId, PoseId};
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_testkit::trial::Failed;

use crate::fail;
use crate::phone::{LOOK, MORNING, Made, Phone, STILL, Start};
use crate::session::steady;
use crate::soak::SECOND;

/// The phones: each one's build and its marketing name.
pub const PHONES: [(&str, &str); 2] = [(RA2, "9500"), (RM12, "7710")];
/// The 9500's build.
pub const RA2: &str = "ra2-v4.55.01";
/// The 7710's build.
pub const RM12: &str = "rm12-v02300";

/// The main display: the 9500's inner one, of 640 by 200, and the 7710's, of 640 by 320.
pub const MAIN: DisplayId = DisplayId(0);
/// The display on the 9500's cover, of 130 by 130.
pub const COVER: DisplayId = DisplayId(1);
/// The slot of the engine's DiskOnChip, and the file it lies in beside a die.
const DISK: (&str, &str) = ("ape.nand", "final.nand");
/// The slot of the modem's flash.
const MODEM: &str = "cmt.nor";
/// The slot of the memory card.
const CARD: &str = "ape.mmc";

/// How long a key is held, and the pen at one place \[C:run: both phones take every one\].
pub const HOLD: u64 = 120 * SECOND / 1_000;
/// How long the 9500's power key is held, its lid closed, to switch its telephone on or off \[C:run\].
pub const TELEPHONE: u64 = 3 * SECOND;
/// How long the 9500's lid is closed before its power key is held: at 10 s the phone's Messaging has opened its log
/// before the telephone is on. With a shorter wait it can do so in the 4 to 15 ms in which the phone's log server ends,
/// 5 s after its last user, and Messaging then closes with KERN-EXEC 0, its box over the desk \[C:run\].
const CLOSED: u64 = 10 * SECOND;
/// How long a desk may take from the start \[C:run: 62 s for the 9500, 101 s for the 7710\].
pub const STARTED_BY: u64 = 120 * SECOND;
/// How long the network may take to have the phone \[C:run: 45 s from the 9500's power key, 45 s from the 7710's desk\].
pub const REGISTERED_BY: u64 = 90 * SECOND;
/// How long a phone may take to draw what a key or the pen opens, a program's start included.
pub const DRAWN_BY: u64 = 20 * SECOND;
/// How long a phone has the network before it is looked at: the 9500 says over its desk that the network's time is taken
/// \[C:run: within 5 s of its lid's opening\], and that is over.
const RESTS: u64 = 8 * SECOND;

/// A part of a display.
#[derive(Clone, Debug)]
pub struct Part {
    /// The display.
    pub display: DisplayId,
    /// Its columns.
    pub columns: Range<usize>,
    /// Its rows.
    pub rows: Range<usize>,
}

/// A part of a display and what stands there, by its pixels' SHA-256.
#[derive(Clone, Debug)]
pub struct Drawn {
    /// Where.
    pub part: Part,
    /// What.
    pub sha256: &'static str,
}

/// Each of [`PHONES`]' desk, known where no clock, date or sign changes, as the factory knows it at the end of a new
/// phone's first start (`FirstStartRule::desk`): on the 9500 the command buttons beside the list of its programs, on the
/// 7710 the desk's title, which a box over the desk covers.
pub static DESK: LazyLock<[Drawn; 2]> = LazyLock::new(|| {
    PHONES.map(|(build, name)| {
        let rule = CATALOGUE.build(build).and_then(|(p, b)| p.package_of(b));
        let desk = rule.and_then(|(_, r)| r.first_desk());
        let desk = desk.unwrap_or_else(|| panic!("the {name}'s package rule says its desk"));
        let part = |(from, to): (u16, u16)| usize::from(from)..usize::from(to);
        Drawn {
            part: Part {
                display: MAIN,
                columns: part(desk.columns),
                rows: part(desk.rows),
            },
            sha256: desk.sha256,
        }
    })
});

/// What a phone keeps: its modem's flash and its engine's DiskOnChip.
#[derive(Clone)]
pub struct Memory {
    /// The modem's flash.
    pub modem: Vec<u8>,
    /// The DiskOnChip, as its file.
    pub disk: Vec<u8>,
}

/// `build`'s place in [`PHONES`].
///
/// # Errors
///
/// It is none of them.
pub fn place(build: &str) -> Result<usize, Failed> {
    PHONES
        .iter()
        .position(|&(b, _)| b == build)
        .ok_or_else(|| fail("no such phone"))
}

/// `build`'s phone as the factory made it: its die, and the DiskOnChip beside it.
///
/// # Errors
///
/// One of them is not there, or cannot be read.
pub fn made(build: &str) -> Result<Memory, Failed> {
    let die = crate::die(build).ok_or_else(|| fail("the die vanished"))?;
    let read = |p: &std::path::Path| std::fs::read(p).map_err(|e| fail(format!("{}: {e}", p.display())));
    Ok(Memory {
        modem: read(&die)?,
        disk: read(&die.with_file_name(DISK.1))?,
    })
}

/// The session `what` on `memory`, the DSP's own code running, every speed switch on unless `start` says otherwise.
///
/// # Errors
///
/// It does not open.
pub fn open(what: &str, memory: Memory, start: Start) -> Result<Phone, Failed> {
    let made = Made {
        power_hold: None,
        dsp: DspChoice::Lle,
        card: CARD,
        disk: Some((DISK.0, memory.disk)),
    };
    Phone::open_made(what, memory.modem, start, made)
}

/// How every desk is started: the operator's GPRS with its own internet on the air, and the network's time, nine in the
/// morning. A trial goes on from [`desk`] with the same.
#[must_use]
pub fn morning() -> Start {
    Start {
        packet_data: true,
        time: MORNING,
        ..Start::default()
    }
}

/// What `e` says.
fn words(e: &Failed) -> String {
    e.message().unwrap_or_default().to_owned()
}

/// `build`'s phone at its desk: what it was made with, and the whole machine there, for a [`Start::snapshot`]. The phone
/// is started once for all trials of a program. The network has it, the 9500 is open with its telephone on, and nothing
/// was pressed but what that takes.
///
/// # Errors
///
/// The desk does not come, the network does not have the phone, or it fell on the way.
pub fn desk(build: &str) -> Result<(Memory, Vec<u8>), Failed> {
    static DESKS: [OnceLock<Result<Vec<u8>, String>>; 2] = [const { OnceLock::new() }; 2];
    let (at, memory) = (place(build)?, made(build)?);
    let saved = DESKS[at].get_or_init(|| {
        let what = format!("{build}: the start to its desk");
        let mut p = open(&what, memory.clone(), morning()).map_err(|e| words(&e))?;
        p.to_desk(build)
            .and_then(|()| steady(&p.f.s))
            .and_then(|()| p.save())
            .map_err(|e| words(&e))
    });
    Ok((memory, saved.clone().map_err(fail)?))
}

/// `build`'s phone gone on from its desk ([`desk`]), as `start` says; its machine is the desk's whatever `start` has.
///
/// # Errors
///
/// As [`desk`]'s, or it does not open.
pub fn from_desk(what: &str, build: &str, start: Start) -> Result<Phone, Failed> {
    let (memory, saved) = desk(build)?;
    let start = Start {
        snapshot: Some(saved),
        ..start
    };
    open(what, memory, start)
}

/// The network's counts of the phone's speech frames: those taken, and those of them that failed their check.
///
/// # Errors
///
/// The session's machine has no modem with a cell.
pub fn speech(p: &Phone) -> Result<(u32, u32), Failed> {
    let cell = match p.f.s.assembled().machine.nodes().first() {
        Some(AnyNode::Upp(n)) => n.fab().devs().lle().and_then(|l| l.cell.as_deref()),
        _ => None,
    };
    let st = cell.ok_or_else(|| fail("no modem with a cell"))?.bts.stats();
    Ok((st.ul_speech, st.ul_speech_bad))
}

impl Phone {
    /// Opens or closes the 9500's lid.
    pub fn lid(&mut self, open: bool) {
        self.give(Command::Pose(PoseId(String::from(if open {
            "open"
        } else {
            "closed"
        }))));
    }

    /// The pen on the display at `x`, `y` for [`HOLD`].
    ///
    /// # Errors
    ///
    /// As [`Phone::run_to`]'s.
    pub fn tap(&mut self, x: u16, y: u16) -> Result<(), Failed> {
        let (display, down) = (MAIN, true);
        self.give(Command::Pointer { display, x, y, down });
        self.on(HOLD)?;
        self.give(Command::Pointer {
            display,
            x,
            y,
            down: false,
        });
        Ok(())
    }

    /// The SHA-256 of what stands in `part`.
    #[must_use]
    pub fn sum(&self, part: &Part) -> String {
        sha256_hex(&self.part_of(part.display, part.columns.clone(), part.rows.clone())).to_string()
    }

    /// Runs until `drawn` has stood for half a second, for at most `within` steps from now.
    ///
    /// # Errors
    ///
    /// It does not come: what stands there, by its SHA-256.
    pub fn until_shown(&mut self, what: &str, within: u64, drawn: &Drawn) -> Result<(), Failed> {
        let mut stood = 0;
        let came = self.until(what, within, |p| {
            stood = if p.sum(&drawn.part) == drawn.sha256 {
                stood + LOOK
            } else {
                0
            };
            stood > STILL
        });
        came.map_err(|e| {
            fail(format!(
                "{}; columns {:?}, rows {:?} of {:?} have the sha256 {}",
                words(&e),
                drawn.part.columns,
                drawn.part.rows,
                drawn.part.display,
                self.sum(&drawn.part)
            ))
        })
    }

    /// Runs until `part` shows another picture than `before` ([`Phone::sum`]) that has stood for `stands` steps, for at
    /// most `within` steps from now: its SHA-256.
    ///
    /// # Errors
    ///
    /// It does not come.
    pub fn until_still(&mut self, part: &Part, before: &str, stands: u64, within: u64) -> Result<String, Failed> {
        let (mut last, mut stood) = (String::new(), 0);
        self.until("another picture that stands", within, |p| {
            let now = p.sum(part);
            stood = if now == last { stood + LOOK } else { 0 };
            last = now;
            last != before && stood > stands
        })?;
        Ok(last)
    }

    /// The phone, `build`'s, comes to its desk, the 9500 with its lid open; the network has it, the 9500 after its
    /// telephone was switched on where it is off; and the desk stands there again once what that brings is over. No
    /// phone asks for the time on the way: the network gives it.
    ///
    /// # Errors
    ///
    /// One of these does not come.
    pub fn to_desk(&mut self, build: &str) -> Result<(), Failed> {
        let shown = &DESK[place(build)?];
        if build == RA2 {
            self.lid(true);
        }
        self.until_shown("the desk", STARTED_BY, shown)?;
        if build == RA2 && self.f.s.telephone() != Some(true) {
            self.lid(false);
            self.on(CLOSED)?;
            self.press("power", TELEPHONE)?;
        }
        self.until("the network's", REGISTERED_BY, |p| p.f.s.status().network.registered)?;
        if build == RA2 {
            self.lid(true);
        }
        self.on(RESTS)?;
        self.until_shown("the desk with the network", DRAWN_BY, shown)
    }

    /// What the phone keeps when it is put away: its modem's flash and its DiskOnChip as they are now.
    ///
    /// # Errors
    ///
    /// The session has no such media, or one cannot be read.
    pub fn kept(&self) -> Result<Memory, Failed> {
        let media = self.f.s.media();
        let of = |slot: &str| {
            let (_, m) = media
                .iter()
                .find(|(s, _)| s.0 == slot)
                .ok_or_else(|| fail(format!("no {slot}")))?;
            m.whole()
                .map(std::borrow::Cow::into_owned)
                .map_err(|e| fail(format!("{slot}: {e:?}")))
        };
        Ok(Memory {
            modem: of(MODEM)?,
            disk: of(DISK.0)?,
        })
    }
}
