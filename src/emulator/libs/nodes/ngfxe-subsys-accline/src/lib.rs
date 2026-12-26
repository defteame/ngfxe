// SPDX-License-Identifier: MPL-2.0

//! The Pop-Port's accessory line as nodes compose it: the engine behind it, the accessory on it and its supply's
//! switch.
//!
//! An identified accessory is fitted with `--fit pop-port=ACCESSORY`. The engine is the one behind PUP `+0x34` …
//! `+0x44` (`ngfxe_ip_upp::pup::accline`), the accessory is `ngfxe_part_input::aci`; [`AccLineFit`] joins them and the
//! node wires it:
//!
//! | The accessory's | Reaches the phone at |
//! |---|---|
//! | answers, the words it takes | the engine's registers, in place of PUP's latches |
//! | the line's level | the power chip's ADC channel 5 at each conversion ([`AccLineFit::adc`]) |
//! | supply | the Pop-Port's `VOUT` switch: a GenIO pin (RH-20, RM-37, NHL-4JX) or a UEMEK's second device's register `0x19` bit 7 (RH-37, NPL-5, RH-12) \[C:run\] |
//!
//! Without the option there is no engine and no section. Fitted, the engine and the accessory are the `accline`
//! section ([`SECTION`]), and what is on the line is state. An accessory can be plugged in or pulled
//! out while the phone runs ([`AccLineFit::plug`]); the power chip then raises its HEAD event, the line being
//! HEADINT's \[S\]. The phone takes the line off HEADINT for the engine; given back with an accessory on it, it raises
//! the event too ([`AccLineFit::given_back`]).
//!
//! The section is optional: a snapshot of a phone made without the line restores onto one with it, and
//! [`AccLineFit::restored_without`] makes it the machine such a phone would be, with nothing on the line.

#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::String;

use ngfxe_emu_core::surface::PlugHow;
use ngfxe_emu_core::{Effects, Leaf, NetId, leaf};
use ngfxe_emu_state::Visit;
use ngfxe_ip_upp::pup::accline::{self, AccLine, AccLinePort, Pace};
use ngfxe_part_input::aci::{self, Identified, Line};

/// The `accline` section's version.
pub const STATE_VERSION: u32 = 2;
/// The section: the engine's state, then the accessory's. Registered optional.
pub const SECTION: Leaf = leaf!("accline", STATE_VERSION);

/// The ADC channel the accessory line is converted on: 5.
pub const LINE_CHANNEL: u8 = ngfxe_pmic_uem::ADC_CH_HEAD;

/// An accessory's inputs with nothing done to it: the first, its button's line, high.
///
/// The phone's server takes that line's low as the button pressed, for the headset, the loopset and the music stand
/// alike \[C:fw: 05.50's at `0xAF6F2`\]. With it low, a headset left in for two seconds began voice dialling by itself
/// on the 6220, the 5140, the 3220, the 6020 and the 6230 \[C:run\]. The others read 0 \[S\].
pub const AT_REST: u8 = 0x01;

/// The button's line among the inputs.
const BUTTON: u8 = 0x01;

/// Whether an accessory of identity `word` has a button: one whose first input the phone reads as one \[C:fw: the
/// headset's, the loopset's and the music stand's rows of 05.50's table; the handsfree's has no input, and the car
/// kit's first is an output\].
const fn has_button(word: u16) -> bool {
    let (class, ty) = (word >> 10, (word >> 5) & 0x1F);
    class == 1 || (class == 2 && ty == 2)
}

/// Where the Pop-Port's accessory supply is switched (the board's `VOUT` line).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Vout {
    /// A GenIO pin: on while the phone drives it high.
    Pin(u8),
    /// The UEMEK's own output: its second device's register `0x19` bit 7 ([`ngfxe_pmic_uem::uemek::VOUT_REG`]).
    Uemek,
}

impl Vout {
    /// Whether the phone has the supply on.
    #[must_use]
    pub fn on(self, pup: &ngfxe_ip_upp::pup::Pup, uem: &ngfxe_pmic_uem::Uem) -> bool {
        match self {
            Vout::Pin(pin) => pup.driven(u32::from(pin)) == Some(true),
            Vout::Uemek => uem
                .uemek()
                .is_some_and(|ek| ek.reg[ngfxe_pmic_uem::uemek::VOUT_REG] & ngfxe_pmic_uem::uemek::VOUT_BIT != 0),
        }
    }
}

/// The Pop-Port on a node, from its board.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct PopPort {
    /// The supply's switch.
    pub vout: Vout,
}

/// The identified accessory a session fits (`--fit pop-port=ACCESSORY`, checked against the build's table), or
/// [`AccessoryFit::EMPTY`].
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct AccessoryFit {
    /// Its catalogue id (`car-kit`).
    pub id: &'static str,
    /// Its class.
    pub class: u8,
    /// Its type.
    pub ty: u8,
    /// Its version.
    pub version: u8,
}

/// The id `--fit pop-port=empty` fits.
pub const EMPTY_ID: &str = "empty";

impl AccessoryFit {
    /// The Pop-Port with nothing on its line, ready for an accessory plugged in while the phone runs.
    pub const EMPTY: AccessoryFit = AccessoryFit {
        id: EMPTY_ID,
        class: 0,
        ty: 0,
        version: 0,
    };

    /// Whether it is [`AccessoryFit::EMPTY`].
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.id == EMPTY_ID
    }

    /// Its identity word (`ngfxe_part_input::aci::word`).
    #[must_use]
    pub const fn word(&self) -> u16 {
        aci::word(self.class, self.ty, self.version)
    }
}

/// A move of the line ([`AccLineFit::plug`]).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Moved {
    /// The line's edges, one for a pull and one for a plug: the power chip's HEAD events the node raises.
    pub edges: u8,
    /// The run's line that says it.
    pub line: String,
}

/// An identity word as the lines spell it: `2.1 v1`.
fn identity_words(word: u16) -> String {
    format!("{}.{} v{}", word >> 10, (word >> 5) & 0x1F, word & 0x1F)
}

/// The engine and the accessory, and their state visit: the `accline` section.
#[derive(Clone, Debug, Visit)]
pub struct AccLineFit {
    /// The UPP's engine.
    #[state]
    engine: AccLine,
    /// The accessory on the line.
    #[state]
    acc: Identified,
    /// Where the supply is switched.
    #[skip(wiring)]
    vout: Vout,
    /// The line's released reading: the board's with nothing plugged in.
    #[skip(wiring)]
    high: u16,
    /// What is fitted.
    #[skip(wiring)]
    fit: AccessoryFit,
    /// A load visited the section ([`AccLineFit::loading`]).
    #[skip(transient)]
    loaded: bool,
}

/// The accessory as the engine reaches it.
struct Peer<'a>(&'a mut Identified);

impl accline::Peer for Peer<'_> {
    fn measure(&mut self) -> Option<u16> {
        self.0.measure()
    }
    fn word(&mut self, w: u16) {
        self.0.word_in(w);
    }
    fn answer(&mut self) -> Option<u8> {
        self.0.answer()
    }
}

impl AccLineFit {
    /// `fit` at a Pop-Port switched at `vout`, the line reading `high` when released, the engine's interrupt on `fiq`;
    /// unpowered. The node's tick is the 26 MHz system clock's ([`ngfxe_ip_upp::clock`]).
    #[must_use]
    pub fn new(fit: AccessoryFit, vout: Vout, high: u16, fiq: NetId) -> AccLineFit {
        let mut acc = if fit.is_empty() {
            Identified::empty(ngfxe_ip_upp::clock::SYSCLK_HZ)
        } else {
            Identified::new(fit.class, fit.ty, fit.version, ngfxe_ip_upp::clock::SYSCLK_HZ)
        };
        acc.rest_at(AT_REST);
        AccLineFit {
            engine: AccLine::new(fiq),
            acc,
            vout,
            high,
            fit,
            loaded: false,
        }
    }

    /// The same with the engine at `pace` (the chip's).
    #[must_use]
    pub const fn paced(mut self, pace: Pace) -> AccLineFit {
        self.engine.set_pace(pace);
        self
    }

    /// A load begins (`false`) or visits the section (`true`).
    pub const fn loading(&mut self, visited: bool) {
        self.loaded = visited;
    }

    /// Whether the load that ended visited the section; the mark cleared.
    pub const fn take_loaded(&mut self) -> bool {
        core::mem::replace(&mut self.loaded, false)
    }

    /// After a snapshot without the section is restored: moves PUP's latches at the engine's offsets (`latches`,
    /// indexed `off >> 1`) into the engine and clears them, and switches the supply to `on` at the node's tick `now`.
    pub fn restored_without(&mut self, latches: &mut [u16], on: bool, now: u64) {
        let at = |off: u32| latches.get((off >> 1) as usize).copied().unwrap_or(0);
        self.engine.from_latches(at);
        for off in [accline::CTRL, accline::TX, accline::RX, accline::EVENTS, accline::MASK] {
            if let Some(r) = latches.get_mut((off >> 1) as usize) {
                *r = 0;
            }
        }
        self.supply(on, now);
    }

    /// What is fitted.
    #[must_use]
    pub const fn fit(&self) -> AccessoryFit {
        self.fit
    }

    /// The identity word of what is on the line; `None` when nothing is.
    #[must_use]
    pub const fn on_line(&self) -> Option<u16> {
        self.acc.identity()
    }

    /// Whether the line came back to HEADINT with an accessory holding it low, which is an edge of HEADINT: `taken` as
    /// [`ngfxe_pmic_uem::Uem::line_taken`] was before the CBUS's transfers, `uem` after them.
    #[must_use]
    pub fn given_back(&self, taken: bool, uem: &ngfxe_pmic_uem::Uem) -> bool {
        taken && !uem.line_taken() && self.on_line().is_some()
    }

    /// The accessory of identity `word` put in or pulled out as `how` says, at the node's tick `now` and step `steps`,
    /// resolved against what is on the line: `In` puts it on (another there comes out first), `Out` pulls it (word 0:
    /// whatever is on the line), `Toggle` the other way. `None`: nothing moves.
    pub fn plug(&mut self, word: u16, how: PlugHow, now: u64, steps: u64) -> Option<Moved> {
        let on = self.on_line();
        let to = match how {
            PlugHow::In | PlugHow::Edge(true) => Some(word),
            PlugHow::Out | PlugHow::Edge(false) if word == 0 || on == Some(word) => None,
            PlugHow::Out | PlugHow::Edge(false) => return None,
            PlugHow::Toggle if on == Some(word) => None,
            PlugHow::Toggle => Some(word),
        };
        let (moved, out) = self.set_on_line(to, now);
        if !moved {
            return None;
        }
        let line = match (out, to) {
            (Some(o), Some(i)) => format!(
                "ACCESSORY step {steps} {} out, {} in",
                identity_words(o),
                identity_words(i)
            ),
            (Some(o), None) => format!("ACCESSORY step {steps} {} out", identity_words(o)),
            (None, Some(i)) => format!("ACCESSORY step {steps} {} in", identity_words(i)),
            (None, None) => return None,
        };
        Some(Moved {
            edges: u8::from(out.is_some()) + u8::from(to.is_some()),
            line,
        })
    }

    /// The button of the accessory on the line pressed (`down`) or let go. `None`: what is on the line has none, or
    /// nothing is there. `Some`: whether its input moved, which the accessory tells by an edge of the line, and the
    /// phone reads the inputs again \[C:fw: 05.50's server at `0xAFB6A`, an edge with the line still low\].
    pub const fn button(&mut self, down: bool) -> Option<bool> {
        match self.on_line() {
            Some(word) if has_button(word) => Some(self.acc.pull_low(BUTTON, down)),
            _ => None,
        }
    }

    /// Whether the button of the accessory on the line is held ([`AccLineFit::button`]).
    #[must_use]
    pub const fn button_held(&self) -> bool {
        match self.on_line() {
            Some(word) => has_button(word) && self.acc.inputs() & BUTTON == 0,
            None => false,
        }
    }

    /// Puts the accessory of identity `word` on the line (pulling out any other first), or with `None` pulls out the
    /// one there, at the node's tick `now`. Returns whether the line changed and what came out.
    const fn set_on_line(&mut self, word: Option<u16>, now: u64) -> (bool, Option<u16>) {
        let was = self.acc.identity();
        match (was, word) {
            (None, None) => (false, None),
            (Some(a), Some(b)) if a == b => (false, None),
            (Some(a), None) => {
                self.acc.pull();
                (true, Some(a))
            }
            (out, Some(b)) => {
                if out.is_some() {
                    self.acc.pull();
                }
                self.acc.plug(b, now);
                (true, out)
            }
        }
    }

    /// Where its supply is switched.
    #[must_use]
    pub const fn vout(&self) -> Vout {
        self.vout
    }

    /// A read of the engine's register at PUP offset `off`.
    #[must_use]
    pub const fn read(&self, off: u32) -> u16 {
        self.engine.read(off)
    }

    /// A write of the engine's register at PUP offset `off` at the node's tick `now`.
    pub fn write(&mut self, off: u32, v: u16, now: u64, fx: &mut Effects) {
        self.engine.write(off, v, now, &mut Peer(&mut self.acc), fx);
    }

    /// The engine's due.
    #[must_use]
    pub fn due(&self) -> u64 {
        self.engine.due()
    }

    /// The engine at the node's tick `now`.
    pub fn tick(&mut self, now: u64, fx: &mut Effects) {
        self.engine.tick(now, fx);
    }

    /// The supply's switch at `on`, at the node's tick `now`.
    pub const fn supply(&mut self, on: bool, now: u64) {
        self.acc.supply(on, now);
    }

    /// The line's reading at a conversion of `channel` at the node's tick `now`; another channel's `stored` stands.
    ///
    /// One wire, two pulls: the power chip's reading (`stored`: the board's level, or a basic headset's ~0 V) and the
    /// identified accessory's (low, or released to `high`). The lower wins \[D\].
    #[must_use]
    pub const fn adc(&self, channel: u8, stored: u16, now: u64) -> u16 {
        if channel != LINE_CHANNEL {
            return stored;
        }
        let acc = match self.acc.line(now) {
            Line::Low => aci::LINE_LOW,
            Line::High => self.high,
        };
        if stored < acc { stored } else { acc }
    }

    /// What stands at the Pop-Port, as the machine's lines say it: the accessory fitted, the line's channel, where the
    /// supply is switched, the engine.
    #[must_use]
    pub fn words(&self) -> String {
        let fit = self.fit;
        let vout = match self.vout {
            Vout::Pin(pin) => format!("GenIO {pin}"),
            Vout::Uemek => String::from("the UEMEK's device 2 register 0x19 bit 7"),
        };
        let what = if fit.is_empty() {
            String::from("none yet (an identified accessory can be plugged in while the phone runs)")
        } else {
            format!("{} ({}.{} v{})", fit.id, fit.class, fit.ty, fit.version)
        };
        format!(
            "accessory {what} at the Pop-Port: its line on ADC channel {LINE_CHANNEL}, its supply switched by {vout}; \
             the accessory line's engine at PUP +0x34"
        )
    }

    /// The report: the engine's counts, then the accessory's line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        let (words, answers, measures, raises) = self.engine.counts();
        writeln!(
            f,
            "accline   engine: words sent={words} answers={answers} measurements={measures} interrupts={raises}"
        )?;
        let mut s = String::new();
        self.acc.report(&mut s)?;
        f.write_str(&s)
    }
}

/// PUP's view of the engine's registers.
impl AccLinePort for AccLineFit {
    fn read(&self, off: u32) -> u16 {
        AccLineFit::read(self, off)
    }

    fn write(&mut self, off: u32, v: u16, now: u64, fx: &mut Effects) {
        AccLineFit::write(self, off, v, now, fx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The engine's interrupt.
    const FIQ: NetId = NetId(11);
    /// The board's levels: released, and a basic headset's ~0 V.
    const RELEASED: u16 = 0x03F0;
    const BASIC_HEADSET: u16 = 0x0000;

    /// The headset and the loopset.
    const HEADSET: u16 = aci::word(1, 1, 1);
    const LOOPSET: AccessoryFit = AccessoryFit {
        id: "loopset",
        class: 1,
        ty: 2,
        version: 1,
    };

    /// The inputs as the phone reads them.
    fn inputs(a: &mut AccLineFit) -> Option<u8> {
        a.supply(true, 0);
        a.acc.word_in(0x2A);
        a.acc.answer()
    }

    /// The button's line is high at rest, of the accessory there from the start and of one put in later: the phone takes
    /// its low for the button held.
    #[test]
    fn an_accessory_s_button_is_up_at_rest() {
        let mut a = AccLineFit::new(LOOPSET, Vout::Pin(0), RELEASED, FIQ);
        assert_eq!(inputs(&mut a), Some(AT_REST));
        let m = a
            .plug(HEADSET, PlugHow::In, 100, 7)
            .expect("the headset in the loopset's place");
        assert_eq!(m.edges, 2);
        assert_eq!(inputs(&mut a), Some(AT_REST));
    }

    /// The button moves the first input of an accessory that has one, once a press and once a release; the handsfree
    /// and the car kit have none, nor has an empty line.
    #[test]
    fn a_press_moves_the_first_input_of_an_accessory_with_a_button() {
        let mut a = AccLineFit::new(AccessoryFit::EMPTY, Vout::Pin(0), RELEASED, FIQ);
        assert_eq!(a.button(true), None, "nothing on the line");
        for (class, ty, has) in [(1, 1, true), (1, 2, true), (2, 2, true), (2, 0, false), (2, 1, false)] {
            let _ = a.plug(aci::word(class, ty, 1), PlugHow::In, 100, 7);
            assert_eq!(a.button(true), has.then_some(true), "{class}.{ty} pressed");
            assert_eq!(inputs(&mut a), Some(if has { 0 } else { AT_REST }));
            assert_eq!(a.button(true), has.then_some(false), "held already");
            assert_eq!(a.button_held(), has);
            assert_eq!(a.button(false), has.then_some(true), "let go");
            assert!(!a.button_held());
            assert_eq!(inputs(&mut a), Some(AT_REST));
        }
        // held as it is pulled out: the next one in comes with its button up
        let _ = a.plug(HEADSET, PlugHow::In, 100, 7);
        assert_eq!(a.button(true), Some(true));
        let _ = a.plug(0, PlugHow::Out, 200, 8);
        let _ = a.plug(HEADSET, PlugHow::In, 300, 9);
        assert_eq!(a.button(false), Some(false));
    }

    /// One wire, two pulls: the lower of the power chip's reading and the identified accessory's wins.
    #[test]
    fn a_basic_headset_pulls_the_line_of_a_ready_pop_port() {
        let mut a = AccLineFit::new(AccessoryFit::EMPTY, Vout::Pin(0), RELEASED, FIQ);
        assert_eq!(a.adc(LINE_CHANNEL, RELEASED, 0), RELEASED);
        assert_eq!(a.adc(LINE_CHANNEL, BASIC_HEADSET, 0), BASIC_HEADSET);
        // another channel's reading stands
        assert_eq!(a.adc(13, 0x0296, 0), 0x0296);
        // an identified accessory on the line, unpowered: it holds the line low
        let (moved, _) = a.set_on_line(Some(aci::word(2, 1, 1)), 0);
        assert!(moved);
        assert_eq!(a.adc(LINE_CHANNEL, RELEASED, 0), aci::LINE_LOW);
        assert_eq!(a.adc(LINE_CHANNEL, BASIC_HEADSET, 0), BASIC_HEADSET);
    }

    /// A snapshot of a phone made without the line restores onto one with it: PUP's latches at the engine's offsets
    /// move into the engine (the events cleared, as the engine's writes clear them) and the supply follows the phone's
    /// switch.
    #[test]
    fn a_machine_made_without_the_line_takes_it_at_its_load() {
        let mut a = AccLineFit::new(AccessoryFit::EMPTY, Vout::Pin(0), RELEASED, FIQ);
        let mut latches = [0u16; 40];
        latches[(accline::EVENTS >> 1) as usize] = 0xFF;
        latches[(accline::MASK >> 1) as usize] = 0xFF;
        latches[(0x40 >> 1) as usize] = 0x1234;
        a.loading(false);
        assert!(!a.take_loaded(), "the load lacked the section");
        a.restored_without(&mut latches, true, 1_000);
        assert_eq!(
            [accline::CTRL, accline::TX, accline::RX, accline::EVENTS, accline::MASK].map(|o| a.read(o)),
            [0, 0, 0, 0, 0xFF]
        );
        assert_eq!(latches[(accline::EVENTS >> 1) as usize], 0);
        assert_eq!(latches[(accline::MASK >> 1) as usize], 0);
        assert_eq!(latches[(0x40 >> 1) as usize], 0x1234, "PUP's own latches stay");
        assert!(a.acc.powered());
        assert_eq!(a.on_line(), None);
        assert_eq!(a.adc(LINE_CHANNEL, RELEASED, 2_000), RELEASED);
        // a load that carried the section says so, once
        a.loading(true);
        assert!(a.take_loaded() && !a.take_loaded());
    }

    /// A plug against what is on the line: its edges for the power chip and its line; what is there already, and a pull
    /// of another accessory, move nothing.
    #[test]
    fn a_plug_is_resolved_against_the_line() {
        let (kit, stand) = (aci::word(2, 1, 1), aci::word(2, 2, 1));
        let mut a = AccLineFit::new(AccessoryFit::EMPTY, Vout::Uemek, RELEASED, FIQ);
        let mut go = |word, how| a.plug(word, how, 100, 7).map(|m| (m.edges, m.line));
        let says = |edges, line: &str| Some((edges, String::from(line)));
        assert_eq!(go(kit, PlugHow::Out), None);
        assert_eq!(go(kit, PlugHow::In), says(1, "ACCESSORY step 7 2.1 v1 in"));
        assert_eq!(go(kit, PlugHow::In), None);
        assert_eq!(go(stand, PlugHow::Out), None);
        assert_eq!(
            go(stand, PlugHow::In),
            says(2, "ACCESSORY step 7 2.1 v1 out, 2.2 v1 in")
        );
        assert_eq!(go(stand, PlugHow::Toggle), says(1, "ACCESSORY step 7 2.2 v1 out"));
        assert_eq!(go(stand, PlugHow::Toggle), says(1, "ACCESSORY step 7 2.2 v1 in"));
        assert_eq!(go(0, PlugHow::Out), says(1, "ACCESSORY step 7 2.2 v1 out"));
        assert_eq!(a.on_line(), None);
    }
}
