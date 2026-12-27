// SPDX-License-Identifier: MPL-2.0

//! The section `net.ota`, version 1: the over-the-air push service ([`Ota`]), registered beside `net` only with the
//! internet option on.
//!
//! **Layout.** The internet option and the format as build facts; mark `OTA\x01`; `q_n` and that many parts (TP-DCS,
//! number, count, length, the whole TP-UD); `in_flight`; the next reference and transaction id; `welcomed`; the
//! counters. A load refuses a count past the queue, a part longer than a short message's user data, and a channel
//! outside the network's.

use alloc::format;

use ngfxe_emu_core::ResultCode;
use ngfxe_emu_state::{Fact, Visit, Visitor};
use ngfxe_gsm::sms::UD_MAX;

use super::{OTA_Q, Ota, SettingsFormat, prov};
use crate::cell::internet_code;
use crate::{DED, Internet};

/// The section's leaf (`net.ota` on the UPP node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("net.ota", STATE_VERSION);
/// The section's version.
pub const STATE_VERSION: u32 = 1;

/// The format as a fact's code.
const fn format_code(f: SettingsFormat) -> u8 {
    match f {
        SettingsFormat::Browser => 0,
        SettingsFormat::Prov(prov::Sec::None) => 1,
        SettingsFormat::Prov(prov::Sec::NetwPin) => 2,
        SettingsFormat::Prov(prov::Sec::UserPin) => 3,
        SettingsFormat::Cp(prov::Sec::UserPin) => 5,
        SettingsFormat::Cp(_) => 4,
        SettingsFormat::CpMms => 6,
        SettingsFormat::OtaMms => 7,
        SettingsFormat::OtaSync => 8,
    }
}

impl Visit for Ota {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("o->internet");
        // the operator's own internet and the one through the host are one service here: this network's stays
        let own = internet_code(self.internet).fact_bits();
        let on =
            |i| i == internet_code(Internet::Operator).fact_bits() || i == internet_code(Internet::Host).fact_bits();
        v.fact_or(own, "the network's internet option (--net internet=)", on);
        v.field("o->format");
        v.fact(
            format_code(self.format).fact_bits(),
            "the provisioning format the operator sends",
        );
        v.mark(0x4F54_4101);
        let mut q_n = self.q_n;
        v.field("o->q_n");
        v.u32(&mut q_n);
        if v.ok() && q_n as usize > OTA_Q {
            v.fail(ResultCode::ErrFormat, format!("{q_n} settings messages held"));
            return;
        }
        for p in &mut self.q[..q_n as usize] {
            v.field("o->q[i].dcs");
            v.u8(&mut p.dcs);
            v.field("o->q[i].seq");
            v.u8(&mut p.seq);
            v.field("o->q[i].of");
            v.u8(&mut p.of);
            v.field("o->q[i].len");
            v.u8(&mut p.len);
            if v.ok() && usize::from(p.len) > UD_MAX {
                v.fail(ResultCode::ErrFormat, format!("a settings message of {} octets", p.len));
                return;
            }
            v.field("o->q[i].ud");
            v.bytes(&mut p.ud);
        }
        if v.loading() && v.ok() {
            self.q_n = q_n;
        }
        v.field("o->in_flight");
        v.int(&mut self.in_flight);
        if v.ok() && !(-1..DED as i32).contains(&self.in_flight) {
            v.fail(
                ResultCode::ErrFormat,
                format!("a settings message on channel {}", self.in_flight),
            );
            return;
        }
        v.field("o->reference");
        v.u8(&mut self.reference);
        v.field("o->tid");
        v.u8(&mut self.tid);
        v.field("o->welcomed");
        v.bool(&mut self.welcomed);
        v.field("o->n_sent");
        v.u32(&mut self.n_sent);
        v.field("o->n_delivered");
        v.u32(&mut self.n_delivered);
        v.field("o->n_refused");
        v.u32(&mut self.n_refused);
    }
}
