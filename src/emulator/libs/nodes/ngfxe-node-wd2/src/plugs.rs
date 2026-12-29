// SPDX-License-Identifier: MPL-2.0

//! What a person plugs in: a charger, a headset with its button, the SIM card, the USB cable. Each is an input of the
//! power chip or, the cable, of the USB controller that a key of the board holds (`crate::keys`), so it moves as that
//! key's edge or as a plug put in, pulled out or turned about (`Input::Plug`).
//!
//! | Plug | What the node moves |
//! |---|---|
//! | a charger | the power chip's charger bit (`UEMStatusR` bit 3), its VCHAR reading and its interrupt |
//! | a headset | the accessory line's reading and interrupt, and the button's line |
//! | its button | the button's reading and interrupt; nothing without a headset |
//! | the SIM card | the card-detect bit (`UEMStatusR` bit 2) and its interrupt; out of the holder, the card answers nothing |
//! | the USB cable | its voltage at the USB controller alone (`crate::usb`): nothing of the power chip's, so it charges nothing \[C:doc: Schematics 5.0 sheet A-3: the connector's VBUS leads to D440 and nowhere else\] |
//!
//! The readings are the board's levels (`ngfxe_desc::companion::uem`), which the build needs of a board with such a
//! key. The front panel reads the plugs back from the same parts, beside the rails, the sound, the vibra and the
//! battery's voltage. Nothing here is state of its own. An accessory that identifies itself on the accessory line is not
//! answered.

use alloc::format;
use alloc::string::String;

use ngfxe_emu_core::surface::{Applied, Headset, Panel, PlugHow, SimHolder, Supply, SurfaceParts, Tone, Vibra};
use ngfxe_emu_core::{Ctx, StepNode};
use ngfxe_ip_upp::simif::CardSlot;
use ngfxe_part_power::{Battery, Pack};
use ngfxe_pmic_uem::Uem;

use crate::Wd2Node;
use crate::battery::{PowerPeers, switch};
use crate::keys::KeyLine;

/// What the node answers of the panel, the network among it: its radio camps on the world's cell.
pub(crate) const ANSWERS: SurfaceParts = SurfaceParts::POWERED
    .with(SurfaceParts::TONE)
    .with(SurfaceParts::VIBRA)
    .with(SurfaceParts::SUPPLY)
    .with(SurfaceParts::HEADSET)
    .with(SurfaceParts::SIM)
    .with(SurfaceParts::NETWORK);

/// An input of the power chip that a key holds for something plugged in.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Plug {
    /// The charger: in while its key is held.
    Charger,
    /// A headset: in while its key is held.
    Headset,
    /// The headset's button: down while its key is held. A button, so it is neither put in nor pulled out.
    Hook,
    /// The SIM card: out of its holder while its key is held.
    SimOut,
}

impl Plug {
    /// Moves the plug, its key `held` or released. Called outside any callback, so its interrupts act at once.
    pub(crate) fn set(self, uem: &mut Uem, peers: &mut PowerPeers<'_>, cx: &mut Ctx, held: bool) {
        match self {
            Plug::Charger => uem.set_charger(cx, peers, held),
            Plug::Headset => uem.set_headset(cx, held),
            Plug::Hook => uem.set_hook(cx, held),
            Plug::SimOut => {
                peers.sim.simif.card_out(held);
                uem.set_sim_card(cx, peers.sim.card.is_some() && !held);
            }
        }
    }

    /// The level `how` leaves the plug's key at, the parts as they stand; `None` where nothing moves: a plug put in
    /// that is in or pulled out that is out, a holder with no card, and the headset's button.
    fn level(self, uem: &Uem, card: CardSlot, how: PlugHow) -> Option<bool> {
        let (now, movable) = match self {
            Plug::Charger => (uem.charger_present, true),
            Plug::Headset => (uem.headset_present, true),
            Plug::SimOut => (card == CardSlot::Out, card != CardSlot::Empty),
            Plug::Hook => return None,
        };
        // In and Out speak of the plug, and the card's key is held while the card is out
        let held = |plugged: bool| plugged != (self == Plug::SimOut);
        let to = match how {
            PlugHow::Edge(level) => return Some(level),
            PlugHow::Toggle => !now,
            PlugHow::In => held(true),
            PlugHow::Out => held(false),
        };
        (movable && to != now).then_some(to)
    }

    /// The runner's line for the plug's move at step count `steps`.
    pub(crate) fn line(self, held: bool, steps: u64) -> String {
        let way = if held { "in" } else { "out" };
        match self {
            Plug::Charger => format!("CHARGER   step {steps} {way}"),
            Plug::Headset => format!("HEADSET   step {steps} {way}"),
            Plug::Hook => format!("KEY       step {steps} hook {}", if held { "down" } else { "up" }),
            Plug::SimOut => format!(
                "SIM       step {steps} card {} the holder",
                if held { "out of" } else { "back in" }
            ),
        }
    }
}

/// The runner's line for the USB cable's move at step count `steps`.
pub(crate) fn usb_line(held: bool, steps: u64) -> String {
    format!("USB       step {steps} {}", if held { "in" } else { "out" })
}

/// Where `how` leaves a cable that is in where `now`; `None` where nothing moves.
fn cable_level(now: bool, how: PlugHow) -> Option<bool> {
    let to = match how {
        PlugHow::Edge(level) => return Some(level),
        PlugHow::Toggle => !now,
        PlugHow::In => true,
        PlugHow::Out => false,
    };
    (to != now).then_some(to)
}

/// The front panel at `now`, the phone `on` or off, its SIM holder at `card`, its mixer `sounding` or silent.
fn panel(uem: &Uem, pack: &Pack, card: CardSlot, sounding: bool, on: bool, now: u64) -> Panel {
    let v = uem.vibra();
    let charger = uem.charger_present;
    let charge = uem.charge_switch(now);
    Panel {
        powered: Some(on),
        tone: Some(Tone { on: on && sounding }),
        vibra: Some(Vibra {
            on: on && v.on,
            level: v.level,
        }),
        supply: Some(Supply {
            rails: on,
            charger,
            charging: charger && charge.closed,
            battery_mv: pack.millivolts(uem.adc_read(ngfxe_pmic_uem::ADC_CH_VBAT), switch(charge)),
            cell_permille: pack.cell().map(Battery::soc_permille),
        }),
        headset: Some(Headset {
            present: uem.headset_present,
            hook: uem.hook_pressed,
        }),
        sim: Some(match card {
            CardSlot::In => SimHolder::In,
            CardSlot::Out => SimHolder::Out,
            CardSlot::Empty => SimHolder::Empty,
        }),
        accessory: None,
        usb: None,
        telephone: None,
        display_asleep: None,
    }
}

impl Wd2Node {
    /// The front panel as it stands.
    pub(crate) fn panel_now(&self) -> Panel {
        let f = &*self.fab;
        let sounding = f.d.sound.mixer.sounding().0;
        Panel {
            usb: f.d.usb.as_deref().map(|u| u.chip.cable()),
            ..panel(&f.d.uem, &f.d.pack, f.d.simif.card, sounding, self.powered(), f.cx.now)
        }
    }

    /// Plug `id` of the board's set moved as `how` says: unsupported where the key is no plug here, nothing where it
    /// would not move.
    pub(crate) fn plug_input(&mut self, id: u16, how: PlugHow) -> Applied {
        if self.keys.contains(&(id, KeyLine::UsbCable)) {
            return self.usb_input(how);
        }
        let plug = self.keys.iter().find_map(|&(k, l)| match l {
            KeyLine::Plug(p) if k == id && p != Plug::Hook => Some(p),
            _ => None,
        });
        let Some(plug) = plug else {
            return Applied::Unsupported;
        };
        let d = &self.fab.d;
        let Some(held) = plug.level(&d.uem, d.simif.card, how) else {
            return Applied::Nothing;
        };
        self.press(KeyLine::Plug(plug), held);
        Applied::Done {
            line: Some(plug.line(held, self.fab.cx.steps)),
        }
    }

    /// The USB cable moved as `how` says.
    fn usb_input(&mut self, how: PlugHow) -> Applied {
        let now = self.fab.d.usb.as_deref().is_some_and(|u| u.chip.cable());
        let Some(held) = cable_level(now, how) else {
            return Applied::Nothing;
        };
        self.press(KeyLine::UsbCable, held);
        Applied::Done {
            line: Some(usb_line(held, self.fab.cx.steps)),
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::boxed::Box;

    use ngfxe_emu_core::ResetKind;
    use ngfxe_ip_upp::simif::Simif;
    use ngfxe_part_sim::Holder;
    use ngfxe_pmic_uem::{ADC_CH_HEAD, ADC_CH_HOOK, ADC_CH_VCHAR, Backend, BoardLevels, int};

    use super::*;
    use crate::sim::{Card, SimSide};

    /// The parts the plugs move, as the node starts them: the power chip on with a board's levels, `card` in the
    /// holder.
    struct Parts {
        cx: Ctx,
        uem: Uem,
        simif: Simif,
        card: Option<Box<Card>>,
        pack: Pack,
    }

    impl Parts {
        fn new(card: &Holder) -> Parts {
            let hz = crate::TIME_BASE.step_hz();
            let mut cx = Ctx::new("t");
            let mut uem = Uem::new(Backend::Uemek, hz).expect("a power chip");
            let levels = BoardLevels {
                adc: &[],
                vchar_in: 0x0174,
                vchar_out: 0x0002,
                ichar_on: 0x0180,
                ichar_off: 0x0004,
                detect_in: 0x0000,
                detect_out: 0x03FF,
                hook_open: 0x0000,
                hook_up: 0x0296,
                hook_down: 0x0195,
            };
            uem.apply_board(&mut cx, &levels);
            uem.reset(ResetKind::PowerOn, &mut cx);
            let mut simif = Simif::new(&crate::wiring::simif(hz)).expect("a clock");
            let card = card.card().expect("the holder's card");
            simif.attach_card(card.is_some());
            uem.sim_card_det = card.is_some();
            Parts {
                cx,
                uem,
                simif,
                card,
                pack: Pack::default(),
            }
        }

        /// Moves `plug`, its key `held` or released.
        fn set(&mut self, plug: Plug, held: bool) {
            let mut peers = PowerPeers {
                sim: SimSide {
                    simif: &mut self.simif,
                    card: self.card.as_deref_mut(),
                },
                pack: &mut self.pack,
            };
            plug.set(&mut self.uem, &mut peers, &mut self.cx, held);
        }

        /// The readings of VCHAR, the accessory line and the button's line.
        fn readings(&self) -> [u16; 3] {
            [ADC_CH_VCHAR, ADC_CH_HEAD, ADC_CH_HOOK].map(|ch| self.uem.adc_read(ch))
        }

        /// The events latched so far: the charger's, the headset's, its button's and the card's.
        fn events(&self) -> [u64; 4] {
            [int::EM, int::HEAD, int::HOOK, int::SIM].map(|b| self.uem.n_int_events[b.trailing_zeros() as usize])
        }

        fn level(&self, plug: Plug, how: PlugHow) -> Option<bool> {
            plug.level(&self.uem, self.simif.card, how)
        }

        fn panel(&self) -> Panel {
            panel(&self.uem, &self.pack, self.simif.card, true, true, self.cx.now)
        }
    }

    /// Each plug puts the board's levels on its readings and raises its own event once a change; the headset's button
    /// does nothing without a headset, and comes up with the headset pulled out.
    #[test]
    fn a_plug_moves_its_readings_and_its_event() {
        let mut p = Parts::new(&Holder::Mini);
        assert_eq!(p.readings(), [0x0002, 0x03FF, 0x0000], "nothing plugged in");
        p.set(Plug::Charger, true);
        assert_eq!((p.readings(), p.events()), ([0x0174, 0x03FF, 0x0000], [1, 0, 0, 0]));
        p.set(Plug::Charger, true);
        assert_eq!(p.events(), [1, 0, 0, 0], "in already");
        p.set(Plug::Hook, true);
        assert_eq!(
            (p.readings(), p.events()),
            ([0x0174, 0x03FF, 0x0000], [1, 0, 0, 0]),
            "no headset, no button"
        );
        p.set(Plug::Headset, true);
        assert_eq!((p.readings(), p.events()), ([0x0174, 0x0000, 0x0296], [1, 1, 0, 0]));
        p.set(Plug::Hook, true);
        assert_eq!((p.readings(), p.events()), ([0x0174, 0x0000, 0x0195], [1, 1, 1, 0]));
        p.set(Plug::Headset, false);
        assert_eq!((p.readings(), p.events()), ([0x0174, 0x03FF, 0x0000], [1, 2, 2, 0]));
        p.set(Plug::Charger, false);
        assert_eq!((p.readings(), p.events()), ([0x0002, 0x03FF, 0x0000], [2, 2, 2, 0]));
    }

    /// The SIM card out of its holder and back: the SIM UART's slot and the power chip's card-detect bit, one event
    /// each way. With no card there is nothing to move.
    #[test]
    fn the_card_leaves_its_holder_and_comes_back() {
        let mut p = Parts::new(&Holder::Mini);
        p.set(Plug::SimOut, true);
        assert_eq!((p.simif.card, p.uem.sim_card_det), (CardSlot::Out, false));
        assert_eq!((p.events(), p.panel().sim), ([0, 0, 0, 1], Some(SimHolder::Out)));
        p.set(Plug::SimOut, false);
        assert_eq!((p.simif.card, p.uem.sim_card_det), (CardSlot::In, true));
        assert_eq!((p.events(), p.panel().sim), ([0, 0, 0, 2], Some(SimHolder::In)));
        let mut none = Parts::new(&Holder::Empty);
        none.set(Plug::SimOut, false);
        assert_eq!((none.simif.card, none.uem.sim_card_det), (CardSlot::Empty, false));
        assert_eq!((none.events(), none.panel().sim), ([0; 4], Some(SimHolder::Empty)));
        assert_eq!(none.level(Plug::SimOut, PlugHow::Out), None);
        assert_eq!(none.level(Plug::SimOut, PlugHow::Toggle), None);
    }

    /// Put in, pulled out and turned about against what the parts hold: nothing where it would not move; the card's
    /// key is held while the card is out; the headset's button is no plug.
    #[test]
    fn a_plug_s_level_is_read_against_the_parts() {
        let mut p = Parts::new(&Holder::Mini);
        for plug in [Plug::Charger, Plug::Headset] {
            assert_eq!(p.level(plug, PlugHow::Out), None, "{plug:?} is out");
            assert_eq!(p.level(plug, PlugHow::In), Some(true));
            assert_eq!(p.level(plug, PlugHow::Toggle), Some(true));
            p.set(plug, true);
            assert_eq!(p.level(plug, PlugHow::In), None, "{plug:?} is in");
            assert_eq!(p.level(plug, PlugHow::Out), Some(false));
            assert_eq!(p.level(plug, PlugHow::Toggle), Some(false));
            assert_eq!(
                p.level(plug, PlugHow::Edge(true)),
                Some(true),
                "a script's edge as given"
            );
        }
        assert_eq!(p.level(Plug::SimOut, PlugHow::In), None, "the card is in");
        assert_eq!(p.level(Plug::SimOut, PlugHow::Out), Some(true));
        assert_eq!(p.level(Plug::SimOut, PlugHow::Toggle), Some(true));
        assert_eq!(p.level(Plug::Hook, PlugHow::In), None);
        let panel = p.panel();
        assert_eq!(
            panel.headset,
            Some(Headset {
                present: true,
                hook: false
            })
        );
        let supply = panel.supply.expect("the supply");
        assert_eq!((supply.rails, supply.charger, supply.charging), (true, true, false));
        assert_eq!((panel.powered, panel.tone), (Some(true), Some(Tone { on: true })));
        let off = super::panel(&p.uem, &p.pack, p.simif.card, true, false, p.cx.now);
        assert_eq!((off.powered, off.tone), (Some(false), Some(Tone { on: false })));
    }

    /// The USB cable put in and taken out against where it is.
    #[test]
    fn a_cable_in_is_not_put_in_again() {
        assert_eq!(cable_level(false, PlugHow::In), Some(true));
        assert_eq!(cable_level(true, PlugHow::In), None);
        assert_eq!(cable_level(false, PlugHow::Out), None);
        assert_eq!(cable_level(true, PlugHow::Toggle), Some(false));
        assert_eq!(
            cable_level(true, PlugHow::Edge(true)),
            Some(true),
            "a script's edge as given"
        );
        assert_eq!(usb_line(true, 7), "USB       step 7 in");
    }

    /// The runner's lines, in every node's words.
    #[test]
    fn the_lines_are_every_node_s() {
        for (plug, held, line) in [
            (Plug::Charger, true, "CHARGER   step 7 in"),
            (Plug::Headset, false, "HEADSET   step 7 out"),
            (Plug::Hook, true, "KEY       step 7 hook down"),
            (Plug::SimOut, true, "SIM       step 7 card out of the holder"),
            (Plug::SimOut, false, "SIM       step 7 card back in the holder"),
        ] {
            assert_eq!(plug.line(held, 7), line);
        }
    }
}
