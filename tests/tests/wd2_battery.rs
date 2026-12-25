// SPDX-License-Identifier: MPL-2.0

//! The WD2 phones' battery (the 7610's and the 6600's, [`PHONES`]) with a charge a person chose: what the phone shows
//! and does follows it. Needs `--features wd2` and each phone's die in the die cache (`NGFXE_CACHE`; `ngfxe factory
//! build rh51-v4.0421.4 nhl10-v5.53.0` makes them): a loud skip of the phone without it.
//!
//! The die started for the first time, its battery always full, S60's two questions answered as they stand, the phone
//! switched off once its time's first minute is over. Every other session starts from the flash and the clock it left,
//! as an app opens a kept phone, with a charge of its own. All of it is the phone's own software's doing:
//!
//! - no charge chosen: a kept phone opens with all seven bars, and it stays full;
//! - [`HALF`]: fewer bars; the charger in: "Charging", and the charge rises by the charger's current less the phone's
//!   own draw; the charger out: the current is off;
//! - [`NEAR_FULL`] with the charger in: the phone charges in ever shorter pulses, ends it and says "Battery full";
//! - [`TWO_BARS`], then [`LOW`]: two bars, then one, and it says "Battery low", the 7610 after its battery's watch has
//!   gone round twice (V 4.0421.4 at `0x529A3DF8`), the 6600 after 60 rounds, so once an hour (V 5.53.0 at
//!   `0x52994A40`) \[C:fw\]. The last bar and the warning are two limits: one bar alone doesn't bring the note;
//! - [`LAST`]: it says "Battery empty. Recharge." and switches itself off; the charger in, it starts and charges.
//!
//! It prints charges and voltages, never a pixel. No firmware byte is kept.

use std::ops::Range;
use std::sync::OnceLock;

use ngfxe_digest::sha256_hex;
use ngfxe_emu_core::surface::Supply;
use ngfxe_emu_proto::common::RtcState;
use ngfxe_emu_proto::payload::PowerKind;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::soak::{SECOND, secs};
use ngfxe_tests::wd2::PHONES;
use ngfxe_tests::wd2::phone::{MINUTE_OVER, Phone, SOFT_KEYS, Start};
use ngfxe_tests::{fail, read_image};

/// The voltage of an always full battery on each of [`PHONES`], in millivolts: the boards' reading by their own scale.
const FULL_MV: [u32; 2] = [4099, 4114];
/// A charge between the ends, in percent, and the bars each of [`PHONES`] draws for it \[C:run\]: they judge the
/// battery by its voltage and its current, each by its own rule.
const HALF: (&str, [usize; 2]) = ("45", [6, 5]);
/// A charge from which the charger takes the battery to its end in a few minutes.
const NEAR_FULL: &str = "99";
/// A charge at which both phones still draw two bars \[C:run: at 16.5 percent they draw one\].
const TWO_BARS: &str = "18";
/// A charge at which both phones say that the battery is low.
const LOW: &str = "5";
/// The least charge the phones start with, near enough \[C:run: at 0.8 percent they switch off after 3 s\].
const LAST: &str = "1";
/// How long the phone takes to say it charges, and to close its charge switch.
const CHARGING_BY: u64 = 20 * SECOND;
/// How long the phone charges in the trial, and the charge that puts in: 542 mA on the 7610 and 421 mA on the 6600,
/// less 15 mA, into 850 mAh.
const CHARGES_FOR: u64 = 120 * SECOND;
/// How long the last percent takes the charger at most.
const FULL_BY: u64 = 1_500 * SECOND;
/// How long after "Battery full" the phone goes on with the charge's last pulses at most \[C:run: about a second\].
const FULL_ENDS: u64 = 3 * SECOND;
/// How long each of [`PHONES`] started with [`LOW`] takes to say so at most \[C:run: 121 s and 3,537 s\].
const LOW_BY: [u64; 2] = [200 * SECOND, 3_700 * SECOND];
/// The charge at which the phones switch off, in permille: 3.3 V at rest, on the pack's fall to its cut-off \[C:run\].
const EMPTY: Range<u32> = 6..9;
/// How long the phone runs from [`LAST`] to there at most: 1.7 mAh at 15 mA is seven minutes.
const EMPTY_BY: u64 = 700 * SECOND;
/// A charge the charger gives in a minute, in permille.
const CHARGED: u32 = 15;

/// The battery's bars on the display: their columns, each bar three rows high and one row apart from the next, the
/// fullest at the top.
const BARS: (Range<usize>, usize) = (168..175, 7);
/// A note's text on the display.
const NOTE: (Range<usize>, Range<usize>) = (8..120, 118..152);

/// The SHA-256 of [`NOTE`]'s pixels on each of [`PHONES`], read by eye \[C:run\].
struct Notes {
    charging: &'static str,
    full: &'static str,
    low: &'static str,
    empty: &'static str,
}
const NOTES: [Notes; 2] = [
    Notes {
        charging: "f96046a82cc53df279bdd520db74ae26ebfeff55e772198a404b9d0335ac281f",
        full: "2afb884452bf6398aaf5e59cbea8f683799c3b3d0e600f51f9abe581dd06a20f",
        low: "80d89b0dec1b6993d046e52fdb991b70a1aefe8eaf6649cae61df48422aacf6a",
        empty: "984798965737fbb3ae831cf8e2ebd63200f6c0dec1d1d94784fa35bf4b7c0f8a",
    },
    Notes {
        charging: "e8e06b8d508fabd4199b61f97e1f5f3de2110d4f41c220a4b4267b1be1a3448b",
        full: "298be5bc5d80e3634b8bc63ed2e0e687aa2c6cb69435caebdaf48d4a2f8d8021",
        low: "c408b0e0128a4e44c647e3e781a4fa0a8778128bd44579feeda673998e6c6a23",
        empty: "680120fd42082730a4168da3bcf0a143fbe2775ed93be34fc477013febf961dc",
    },
];

/// A phone kept after its first start: its flash, its clock, its idle screen's soft keys and all seven bars.
struct Kept {
    die: Vec<u8>,
    clock: RtcState,
    keys: String,
    bars: Vec<u8>,
}

/// Each of [`PHONES`]' first starts, made once for the run.
static FIRST: [OnceLock<Result<Kept, String>>; 2] = [const { OnceLock::new() }; 2];

/// The bars' part of the display.
fn bars_part(p: &Phone) -> Vec<u8> {
    p.part(BARS.0, 0..BARS.1 * 4)
}

/// The supply as the front panel gives it.
fn supply(p: &Phone) -> Supply {
    p.f.s.panel().supply.unwrap_or_default()
}

/// The charge in permille; an always full battery has none.
fn charge(p: &Phone) -> Option<u32> {
    supply(p).cell_permille
}

fn first(at: usize) -> Result<&'static Kept, Failed> {
    let made = FIRST[at].get_or_init(|| {
        let (build, _) = PHONES[at];
        let make = || -> Result<Kept, Failed> {
            let what = format!("wd2_battery {build}: the first session");
            let mut p = Phone::first_start(&what, build, read_image(build)?)?;
            let (keys, bars) = (p.rows(SOFT_KEYS), bars_part(&p));
            p.run_to(MINUTE_OVER)?;
            p.falls()?;
            Ok(Kept {
                die: p.f.flash(),
                clock: p.f.s.rtc(),
                keys,
                bars,
            })
        };
        make().map_err(|e| format!("{e:?}"))
    });
    made.as_ref().map_err(|e| fail(e.clone()))
}

impl Kept {
    /// The phone started again with `battery` percent of its charge, or always full.
    fn open(&self, at: usize, battery: Option<&'static str>) -> Result<Phone, Failed> {
        let charge = battery.map_or_else(|| String::from("always full"), |b| format!("{b} %"));
        let start = Start {
            clock: Some(self.clock),
            battery,
            ..Start::default()
        };
        Phone::open(
            &format!("wd2_battery {}: {charge}", PHONES[at].0),
            self.die.clone(),
            start,
        )
    }

    /// The phone at its idle screen, `battery` percent of its charge in it, or always full.
    fn idle(&self, at: usize, battery: Option<&'static str>) -> Result<Phone, Failed> {
        let mut p = self.open(at, battery)?;
        p.registers()?;
        p.until_drawn("the idle screen", 20 * SECOND, SOFT_KEYS, &self.keys)?;
        Ok(p)
    }

    /// The bars drawn: those of the full battery's that stand there too.
    fn bars(&self, p: &Phone) -> usize {
        let (now, w) = (bars_part(p), BARS.0.len() * 3);
        // the middle row of each
        let row = |i: usize| (4 * i + 2) * w..(4 * i + 3) * w;
        (0..BARS.1).filter(|&i| now[row(i)] == self.bars[row(i)]).count()
    }
}

/// Runs until the note whose text is `sha256` stands on the display, for at most `within`.
fn says(p: &mut Phone, what: &str, sha256: &str, within: u64) -> Result<(), Failed> {
    let note = |p: &Phone| sha256_hex(&p.part(NOTE.0, NOTE.1)).to_string();
    p.until(&format!("the note {what:?}"), within, |p| note(p) == sha256)
}

/// Full for good, then half full and charged (the module's text).
fn levels(c: &mut Checks, at: usize) -> Result<(), Failed> {
    let (kept, notes) = (first(at)?, &NOTES[at]);
    let mut p = kept.idle(at, None)?;
    c.eq(
        "always full: no charge, all the bars",
        (charge(&p), kept.bars(&p)),
        (None, 7),
    )?;
    p.on(60 * SECOND)?;
    c.eq("a minute on", (charge(&p), supply(&p).battery_mv), (None, FULL_MV[at]))?;
    drop(p);

    let (percent, bars) = HALF;
    let mut p = kept.idle(at, Some(percent))?;
    c.eq(&format!("the bars at {percent} %"), kept.bars(&p), bars[at])?;
    let before = supply(&p);
    c.ok("no charger", !before.charger && !before.charging)?;
    p.key("charger", true);
    says(&mut p, "Charging", notes.charging, CHARGING_BY)?;
    p.until("charging", CHARGING_BY, |p| supply(p).charging)?;
    let (from, at_step) = (charge(&p), p.at());
    p.on(CHARGES_FOR)?;
    let now = supply(&p);
    say(&format!(
        "wd2_battery {}: {percent} % shows {} bar(s) at {} mV; charged from {from:?} to {:?} permille in {}, {} mV",
        PHONES[at].0,
        bars[at],
        before.battery_mv,
        now.cell_permille,
        secs(p.at() - at_step),
        now.battery_mv,
    ));
    c.ok("still charging", now.charger && now.charging)?;
    let gained = now.cell_permille.zip(from).map_or(0, |(now, from)| now - from);
    // 120 s of 406 to 527 mA into 850 mAh: 16 to 21 permille
    c.ok(
        &format!("the charge rose by {gained} permille"),
        (15..=22).contains(&gained),
    )?;
    c.ok(
        "its voltage stands above the one at rest",
        now.battery_mv > before.battery_mv,
    )?;
    p.key("charger", false);
    p.on(SECOND)?;
    let out = supply(&p);
    c.ok("the charger out, its current is off", !out.charger && !out.charging)
}

/// Charged to its end (the module's text).
fn full(c: &mut Checks, at: usize) -> Result<(), Failed> {
    let (kept, notes) = (first(at)?, &NOTES[at]);
    let mut p = kept.idle(at, Some(NEAR_FULL))?;
    p.key("charger", true);
    says(&mut p, "Charging", notes.charging, CHARGING_BY)?;
    let from = p.at();
    says(&mut p, "Battery full", notes.full, FULL_BY)?;
    let now = supply(&p);
    say(&format!(
        "wd2_battery {}: from {NEAR_FULL} % to full in {}, {:?} permille, {} mV",
        PHONES[at].0,
        secs(p.at() - from),
        now.cell_permille,
        now.battery_mv
    ));
    c.ok("full", now.cell_permille.is_some_and(|c| c >= 990))?;
    // the note comes in the charge's last pulses
    p.on(FULL_ENDS)?;
    let mut on = 0;
    for _ in 0..64 {
        p.on(SECOND / 32)?;
        on += u32::from(supply(&p).charging);
    }
    c.eq("the charger in, its current off", (supply(&p).charger, on), (true, 0))
}

/// Two bars, then one and the warning (the module's text).
fn low(c: &mut Checks, at: usize) -> Result<(), Failed> {
    let (kept, notes) = (first(at)?, &NOTES[at]);
    let p = kept.idle(at, Some(TWO_BARS))?;
    c.eq(&format!("the bars at {TWO_BARS} %"), kept.bars(&p), 2)?;
    drop(p);

    let mut p = kept.idle(at, Some(LOW))?;
    c.eq(&format!("the bars at {LOW} %"), kept.bars(&p), 1)?;
    says(&mut p, "Battery low", notes.low, LOW_BY[at])?;
    let now = supply(&p);
    say(&format!(
        "wd2_battery {}: the warning at {}, {:?} permille, {} mV",
        PHONES[at].0,
        secs(p.at()),
        now.cell_permille,
        now.battery_mv
    ));
    // the note lights the display; the idle screen under it is back when it goes
    p.until_drawn("the idle screen", 20 * SECOND, SOFT_KEYS, &kept.keys)?;
    c.eq("still one bar", kept.bars(&p), 1)
}

/// The last of it, and the charger (the module's text).
fn empty(c: &mut Checks, at: usize) -> Result<(), Failed> {
    let (kept, notes) = (first(at)?, &NOTES[at]);
    let mut p = kept.idle(at, Some(LAST))?;
    c.eq(&format!("the bars at {LAST} %"), kept.bars(&p), 1)?;
    says(&mut p, "Battery empty. Recharge.", notes.empty, EMPTY_BY)?;
    let (from, now) = (p.at(), supply(&p));
    p.until("off", 20 * SECOND, |p| !p.powered())?;
    let how = p.power(from);
    say(&format!(
        "wd2_battery {}: empty at {}, {:?} permille, {} mV, then {how:?}",
        PHONES[at].0,
        secs(from),
        now.cell_permille,
        now.battery_mv
    ));
    c.eq("it switched itself off", how.first().map(|h| h.0), Some(PowerKind::Off))?;
    c.ok("empty", now.cell_permille.is_some_and(|c| EMPTY.contains(&c)))?;
    p.on(10 * SECOND)?;
    c.ok("it stays off", !p.powered())?;
    p.key("charger", true);
    p.until("charging", 60 * SECOND, |p| p.powered() && supply(p).charging)?;
    p.until("a charge", 120 * SECOND, |p| charge(p) >= Some(CHARGED))
}

/// A trial's body, of the phone at that place in [`PHONES`].
type Body = fn(&mut Checks, usize) -> Result<(), Failed>;

fn main() {
    let what: [(&str, Body); 4] = [
        ("follows the charge chosen, and charges", levels),
        ("is charged to its end", full),
        ("draws two bars, then one, and is low", low),
        ("runs empty: the phone switches off, and charges again", empty),
    ];
    let trials = PHONES
        .iter()
        .enumerate()
        .flat_map(|(at, &(build, phone))| {
            what.iter().map(move |&(name, body)| {
                trial::on_die(&format!("wd2: the {phone}'s battery {name}"), build, false, move |c| {
                    body(c, at)
                })
            })
        })
        .collect();
    trial::run(trials);
}
