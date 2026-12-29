// SPDX-License-Identifier: MPL-2.0

//! What a network is built of ([`NetConfig`]) as bytes, for a copy of it in a module of its own
//! (`ngfxe_bts::Network::facts`): a browser's second worker, where a phone's radio hears the network ahead of the
//! phone's own.

use alloc::boxed::Box;
use alloc::vec::Vec;

use ngfxe_emu_core::ResultCode;
use ngfxe_emu_core::net_options::{Content, Internet};
use ngfxe_emu_state::{Loader, Saver, Visitor};

use crate::cell::internet_code;
use crate::{Codec, Cs, Handset, Lines, NetConfig, Speech, Takes, Vnet, VnetCell};

/// The name in a refusal.
const NAME: &str = "network";

/// `at`'s place in `all`, as a byte or from one.
fn one_of<T: Copy + PartialEq>(v: &mut dyn Visitor, all: &[T], at: &mut T) {
    let mut k = all.iter().position(|a| a == at).unwrap_or(0) as u8;
    v.u8(&mut k);
    match all.get(usize::from(k)) {
        Some(a) => *at = *a,
        None => v.fail(
            ResultCode::ErrInval,
            alloc::format!("the network's setting {k} of {}", all.len()),
        ),
    }
}

fn cell(v: &mut dyn Visitor, c: &mut VnetCell) {
    v.u16(&mut c.arfcn);
    v.u8(&mut c.bsic);
    v.u16(&mut c.mcc);
    v.u16(&mut c.mnc);
    v.bool(&mut c.mnc3);
    v.u16(&mut c.lac);
    v.u16(&mut c.ci);
    v.i32(&mut c.rxlev_dbm);
    v.u8(&mut c.sdcch_tn);
    v.u8(&mut c.t3212);
    v.raw(&mut c.name_long);
    v.raw(&mut c.name_short);
    v.raw(&mut c.smsc);
    v.u64(&mut c.epoch);
    v.u8(&mut c.tch_tn);
    v.u32(&mut c.answer_ms);
    v.bool(&mut c.gprs);
    v.u8(&mut c.rac);
    v.u8(&mut c.pdch_tn);
    v.u8(&mut c.pdchs);
    let mut internet = internet_code(c.internet);
    v.u8(&mut internet);
    c.internet = match internet {
        0 => Internet::Off,
        1 => Internet::Operator,
        _ => Internet::Host,
    };
    one_of(v, &Content::ALL, &mut c.content);
    v.bool(&mut c.poc);
    v.bool(&mut c.relay);
    v.bool(&mut c.stream);
    v.bool(&mut c.services);
    v.bool(&mut c.broadcast);
    v.bool(&mut c.mail);
    v.bool(&mut c.sync);
    v.bool(&mut c.sync_by_pc);
    v.u64(&mut c.start);
    v.bool(&mut c.start_given);
    v.i8(&mut c.zone_q);
    v.u8(&mut c.dst);
    v.bool(&mut c.time);
}

fn config(v: &mut dyn Visitor, c: &mut NetConfig) {
    cell(v, &mut c.cell);
    v.u64(&mut c.machine_hz);
    let (mut speech, mut codec) = (c.speech as u8, c.codec.to_u8());
    v.u8(&mut speech);
    v.u8(&mut codec);
    match (Speech::from_u8(speech), Codec::from_u8(codec)) {
        (Some(s), Some(k)) => (c.speech, c.codec) = (s, k),
        _ => v.fail(
            ResultCode::ErrInval,
            alloc::format!("the network's speech {speech} in codec {codec}"),
        ),
    }
    one_of(v, &Cs::ALL, &mut c.cs);
    v.bool(&mut c.on_air);
    one_of(
        v,
        &[
            None,
            Some(Takes::Ota),
            Some(Takes::Cp),
            Some(Takes::CpByName),
            Some(Takes::CpThroughProxy),
            Some(Takes::CpAppAddr),
            Some(Takes::Nothing),
        ],
        &mut c.handset.takes,
    );
    v.bool(&mut c.handset.poc);
    v.bool(&mut c.handset.mail);
    v.bool(&mut c.handset.stream);
    v.u8(&mut c.handset.port_wait_s);
    v.u8(&mut c.handset.first_settings_s);
    v.bool(&mut c.handset.sync);
    v.bool(&mut c.handset.sync_alone);
}

impl Vnet {
    /// What it is built of, as bytes; `None` for a network that authenticates, whose key stays with it.
    pub(crate) fn to_facts(&self) -> Option<Vec<u8>> {
        if self.cell.auth.is_some() {
            return None;
        }
        let mut c = NetConfig {
            speech: self.far.speech,
            codec: self.codec,
            cs: self.pdch_cs,
            on_air: self.on_air,
            handset: Handset {
                port_wait_s: self.port_wait_s,
                ..self.ota.as_deref().map_or(Handset::default(), |o| o.handset)
            },
            ..NetConfig::new(self.cell, self.machine_hz)
        };
        let mut v = Saver::new(NAME);
        config(&mut v, &mut c);
        v.finish().ok()
    }

    /// A network just built of `facts` (`ngfxe_bts::Network::facts`), which prints nothing; `None` where they are not a
    /// network's.
    #[must_use]
    pub fn of_facts(facts: &[u8]) -> Option<Box<Vnet>> {
        let mut c = NetConfig {
            lines: Lines::default(),
            ..NetConfig::new(VnetCell::default(), 0)
        };
        c.cell.auth = None;
        let mut v = Loader::new(NAME, facts);
        config(&mut v, &mut c);
        (v.remaining() == 0 && v.into_error().is_none()).then(|| Vnet::boxed(&c))
    }

    /// A frame of its own, for a network is large.
    #[inline(never)]
    fn boxed(c: &NetConfig) -> Box<Vnet> {
        Box::new(Vnet::new(c))
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_bts::Network;

    use super::*;
    use crate::NetSection;

    /// Every setting goes across: a network of settings that are none the default, built again of its facts, is of the
    /// same settings and has the same sections; a key keeps it here; bytes cut short make none.
    #[test]
    fn a_network_is_built_again_of_its_facts() {
        let c = NetConfig {
            cell: VnetCell {
                arfcn: 77,
                bsic: 0o52,
                mnc3: true,
                rxlev_dbm: -81,
                t3212: 9,
                answer_ms: 1234,
                gprs: true,
                internet: Internet::Host,
                content: Content::Served,
                poc: true,
                relay: true,
                stream: true,
                services: true,
                broadcast: true,
                mail: true,
                sync: true,
                sync_by_pc: true,
                start: 123_456_789,
                start_given: true,
                zone_q: -14,
                dst: 1,
                time: false,
                auth: None,
                ..VnetCell::default().with_pdchs(3)
            },
            speech: Speech::Echo,
            codec: Codec::Efr,
            cs: Cs::Cs3,
            on_air: false,
            handset: Handset {
                takes: Some(Takes::CpByName),
                poc: true,
                mail: true,
                stream: true,
                port_wait_s: 15,
                first_settings_s: 120,
                sync: true,
                sync_alone: true,
            },
            ..NetConfig::new(VnetCell::default(), 13_000_000)
        };
        let n = Vnet::new(&c);
        let facts = Network::facts(&n).expect("its facts");
        let t = Vnet::of_facts(&facts).expect("a network");
        assert_eq!((t.cell, t.machine_hz), (n.cell, 13_000_000));
        assert_eq!(
            (t.far.speech, t.codec, t.pdch_cs, t.on_air, t.port_wait_s),
            (c.speech, c.codec, c.cs, c.on_air, c.handset.port_wait_s)
        );
        assert_eq!(t.ota.as_deref().map(|o| o.handset), Some(c.handset));
        let (mut a, mut b) = (Vec::new(), Vec::new());
        Network::sections(&n, &mut a);
        Network::sections(&*t, &mut b);
        assert!(a.iter().map(|s| s.0).eq(b.iter().map(|s| s.0)) && a.len() == NetSection::ALL.len());
        assert!(Vnet::of_facts(&facts[..facts.len() - 1]).is_none());
        let keyed = Vnet::new(&NetConfig {
            cell: VnetCell {
                auth: Some(crate::Auc(|_, _, _| {})),
                ..c.cell
            },
            ..c
        });
        assert!(Network::facts(&keyed).is_none());
    }
}
