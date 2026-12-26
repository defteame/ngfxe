// SPDX-License-Identifier: MPL-2.0

//! The plugs: the charger, a headset and its button, and the SIM card's holder, each an input of the power chip that
//! the board names as a key (`KeyWire::Pmic`), and the USB cable (`KeyWire::UsbCable`), which the power chip has no part
//! in \[C:doc: the 6230's service manual has the connector's voltage at the USB transceiver alone\]. The levels the
//! others put on the power chip's A/D are the board's ([`levels`], from its UEM setup).
//!
//! What each moves is the UPP node's, through the same power chip model (`ngfxe_pmic_uem`): the charger its status
//! bit, VCHAR and `UEMID1R` bit 4 on both edges; a headset channels 5 and 13 and bit 13; the button channel 13 and bit
//! 14; the SIM holder the card's contacts, the card detect and bit 6.

use alloc::format;
use alloc::string::String;

use ngfxe_desc::companion::uem::UemSetup;
use ngfxe_desc::{CompanionSetup, Fact, ResolvedNode};
use ngfxe_emu_core::build::NodeRefusal;
use ngfxe_emu_core::surface::{Applied, PlugHow};
use ngfxe_ip_upp::simif::CardSlot;
use ngfxe_pmic_uem::BoardLevels;

use crate::TikuNode;
use crate::keys::KeyLine;
use crate::ports::UemPeers;

/// An input of the power chip that a person plugs, pulls or presses.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Plug {
    /// The charger's jack: held = a charger in.
    Charger,
    /// A headset on the accessory connector: held = in.
    Headset,
    /// The headset's button: no plug, it springs back.
    Hook,
    /// The SIM card's holder: held = the card out.
    SimOut,
    /// The USB cable: held = in, with a PC or a charger's voltage behind it (`crate::usb`).
    Usb,
}

/// The levels the board's charger input and accessory connector put on the power chip's A/D, with its readings `adc`.
///
/// # Errors
///
/// [`NodeRefusal`]: a level the board does not record, or no UEM setup.
pub(crate) fn levels<'a>(n: &ResolvedNode, adc: &'a [(u8, u16)]) -> Result<BoardLevels<'a>, NodeRefusal> {
    let refuse = |what: &str| NodeRefusal(format!("board {}: {what}", n.board.id));
    let c = n
        .node
        .companion()
        .ok_or_else(|| refuse("the node names no companion"))?;
    let CompanionSetup::Uem(UemSetup { charger, headset, .. }) = c.setup else {
        return Err(refuse("the board records no setup of its companion"));
    };
    let need = |f: &Fact<u16>, what: &str| match f.value() {
        Some(v) => Ok(v),
        None => Err(refuse(&format!("{what} is not recorded"))),
    };
    Ok(BoardLevels {
        adc,
        vchar_in: need(&charger.vchar_in, "VCHAR with a charger in")?,
        vchar_out: need(&charger.vchar_out, "VCHAR with no charger")?,
        ichar_on: need(&charger.ichar_on, "ICHAR with the charge switch closed")?,
        ichar_off: need(&charger.ichar_off, "ICHAR with the charge switch open")?,
        detect_in: need(&headset.detect_in, "the detect line with a headset in")?,
        detect_out: need(&headset.detect_out, "the detect line with nothing plugged in")?,
        hook_open: need(&headset.hook_open, "the hook line with nothing plugged in")?,
        hook_up: need(&headset.hook_up, "the hook line with the button up")?,
        hook_down: need(&headset.hook_down, "the hook line with the button down")?,
    })
}

impl TikuNode {
    /// Moves plug `p` to `down`: a plug's edge, as a key's.
    pub(crate) fn move_plug(&mut self, p: Plug, down: bool) {
        let f = &mut *self.fab;
        match p {
            Plug::Charger => {
                let d = &mut *f.d;
                let mut peers = UemPeers {
                    simif: &mut d.simif,
                    card: d.card.as_deref_mut(),
                    pack: &mut d.pack,
                    vibra: &mut d.vibra,
                    accline: d.accline.as_deref_mut(),
                    probe: None,
                };
                d.uem.set_charger(&mut f.cx, &mut peers, down);
            }
            Plug::Headset => f.d.uem.set_headset(&mut f.cx, down),
            // the accessory's own button where one with a button is on the line, else the basic headset's
            Plug::Hook => match f.d.accline.as_deref_mut().and_then(|a| a.button(down)) {
                Some(true) => f.d.uem.accessory_line_event(&mut f.cx),
                Some(false) => {}
                None => f.d.uem.set_hook(&mut f.cx, down),
            },
            Plug::SimOut => {
                f.d.simif.card_out(down);
                let present = f.d.card.is_some() && !down;
                f.d.uem.set_sim_card(&mut f.cx, present);
            }
            Plug::Usb => {
                f.d.usb.chip.cable = down;
                f.d.usb_follow();
            }
        }
    }

    /// The level `how` leaves plug `p` at, resolved against the node now; `None` when nothing moves (a plug already
    /// where it is put, a SIM holder with no card) or it is no plug.
    fn plug_level(&self, p: Plug, how: PlugHow) -> Option<bool> {
        let d = &*self.fab.d;
        let (now, movable) = match p {
            Plug::Charger => (d.uem.charger_present, true),
            Plug::Headset => (d.uem.headset_present, true),
            Plug::SimOut => (d.simif.card == CardSlot::Out, d.simif.card != CardSlot::Empty),
            Plug::Usb => (d.usb.chip.cable, true),
            Plug::Hook => return None,
        };
        // In and Out name the plug: for the SIM card "in" is back in its holder, the key released
        let held = |plugged: bool| plugged != (p == Plug::SimOut);
        let to = match how {
            PlugHow::Edge(level) => return Some(level),
            PlugHow::Toggle => !now,
            PlugHow::In => held(true),
            PlugHow::Out => held(false),
        };
        (movable && to != now).then_some(to)
    }

    /// Key `id`'s plug moved as `how` says; unsupported where the key is no plug here.
    pub(crate) fn plug_input(&mut self, id: u16, how: PlugHow) -> Applied {
        let plug = self.keys.iter().find_map(|&(k, l)| match l {
            KeyLine::Plug(p) if k == id && p != Plug::Hook => Some(p),
            _ => None,
        });
        let Some(p) = plug else {
            return Applied::Unsupported;
        };
        let Some(level) = self.plug_level(p, how) else {
            return Applied::Nothing;
        };
        self.press(KeyLine::Plug(p), level);
        Applied::Done {
            line: Some(edge_line(p, level, self.fab.cx.steps)),
        }
    }
}

/// The runner's line for a plug's edge, the UPP node's words.
pub(crate) fn edge_line(p: Plug, down: bool, steps: u64) -> String {
    let in_out = if down { "in" } else { "out" };
    match p {
        Plug::Charger => format!("CHARGER   step {steps} {in_out}"),
        Plug::Headset => format!("HEADSET   step {steps} {in_out}"),
        Plug::Hook => format!("KEY       step {steps} hook {}", if down { "down" } else { "up" }),
        Plug::SimOut => format!(
            "SIM       step {steps} card {} the holder",
            if down { "out of" } else { "back in" }
        ),
        Plug::Usb => format!("USB       step {steps} {in_out}"),
    }
}
