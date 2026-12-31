// SPDX-License-Identifier: MPL-2.0

//! The host's script: the rest of the world, as the network sees it. `--sms-in`, `--call-in`, `--hangup`,
//! `--settings-in`, `--service-in`, `--broadcast-in`, `--port-in`, `--smart-in`, `--flash-in`, `--position-in` and
//! `--time-in` become events at a machine step, fired when due by the network pump ([`Vnet::pump`]).
//!
//! The script is the run's input, never state: a restore keeps the restored run's list and treats every event before
//! `host_through` as fired ([`crate::state`]).

use alloc::string::String;

use ngfxe_emu_core::net_options::SettingsFormat;
use ngfxe_emu_core::surface::{HostEvent, HostKind};
use ngfxe_gsm::ie::{cstr, strcpy_cut};
use ngfxe_gsm::sms::ADDR_MAX;

use crate::{CStr, Effects, Vnet, vout};

/// One event of the host's script.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct HostEv {
    /// The machine step it fires at.
    pub at: u64,
    /// What it does.
    pub kind: HostKind,
    /// The originator, or a broadcast's language, NUL-terminated.
    pub from: [u8; ADDR_MAX + 2],
    /// The text, the name of the settings' format, a service message's page and, after a space, its text, or a special
    /// text's content.
    pub text: String,
}

impl Default for HostEv {
    /// Step 0, no originator and no text, kind short message (an unused slot is never read).
    fn default() -> Self {
        HostEv {
            at: 0,
            kind: HostKind::Sms,
            from: [0; ADDR_MAX + 2],
            text: String::new(),
        }
    }
}

impl From<&HostEvent<'_>> for HostEv {
    /// `from` goes into the fixed buffer, cut to fit (the options' grammar refuses what does not fit).
    fn from(e: &HostEvent<'_>) -> HostEv {
        let mut ev = HostEv {
            at: e.at,
            kind: e.kind,
            text: String::from(e.text),
            ..HostEv::default()
        };
        strcpy_cut(&mut ev.from, e.from.as_bytes());
        ev
    }
}

/// A host event was not taken: the script is full of events still to come ([`Vnet::host_add`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct BadEvent;

impl Vnet {
    /// Adds a host event; events fire in step order, equal steps in the order added, and an insertion never moves a
    /// fired event. In a full script the oldest fired event makes room, so a session takes any number of them.
    ///
    /// # Errors
    ///
    /// [`BadEvent`] when the script holds [`crate::HOST_MAX`] events still to come.
    pub fn host_add(&mut self, e: &HostEv) -> Result<(), BadEvent> {
        if self.host_n as usize >= self.host.len() {
            if self.host_i == 0 {
                return Err(BadEvent);
            }
            self.host.rotate_left(1);
            self.host_n -= 1;
            self.host_i -= 1;
        }
        let mut i = self.host_n as usize;
        while i > self.host_i as usize && self.host[i - 1].at > e.at {
            self.host.swap(i, i - 1);
            i -= 1;
        }
        self.host[i] = e.clone();
        self.host_n += 1;
        Ok(())
    }

    /// Fires the host events due at `steps` (the first part of [`Vnet::pump`]).
    pub(crate) fn fire_script(&mut self, fx: &mut Effects, steps: u64) {
        self.host_through = steps.wrapping_add(1);
        while self.host_i < self.host_n && self.host[self.host_i as usize].at <= steps {
            let e = self.host[self.host_i as usize].clone();
            self.host_i += 1;
            match e.kind {
                HostKind::Sms => {
                    self.sms_to_ms(fx, &e.from, &e.text);
                }
                HostKind::Call => {
                    if !self.call_to_ms(fx, &e.from) {
                        vout!(
                            self,
                            fx,
                            "NET  call for the phone from {}: a call is in progress",
                            CStr(&e.from)
                        );
                    }
                }
                HostKind::Hangup => self.call_hangup_of(fx, cstr(&e.from)),
                HostKind::Settings => {
                    let named = SettingsFormat::from_name(&e.text);
                    match named.and_then(crate::ota::Carry::of) {
                        Some(c) => self.carry_to_ms(fx, c),
                        None => self.settings_to_ms(fx, named.and_then(crate::SettingsFormat::of)),
                    };
                }
                HostKind::Service { opens } => {
                    let (url, text) = e.text.split_once(' ').unwrap_or((&e.text, ""));
                    self.service_to_ms(fx, opens, url, text);
                }
                HostKind::Broadcast { topic } => {
                    let language = core::str::from_utf8(cstr(&e.from)).unwrap_or_default();
                    self.broadcast_put(fx, topic, language, &e.text);
                }
                HostKind::Port { port } => {
                    self.port_to_ms(fx, &e.from, port, &e.text);
                }
                HostKind::Smart(kind) => {
                    self.smart_to_ms(fx, &e.from, kind, &e.text);
                }
                HostKind::Flash => {
                    self.flash_to_ms(fx, &e.from, &e.text);
                }
                HostKind::Position { notice } => {
                    let who = core::str::from_utf8(cstr(&e.from)).unwrap_or_default();
                    self.position_to_ms(fx, who, notice);
                }
                HostKind::Time {
                    seconds,
                    zone_q,
                    dst,
                    page,
                } => self.time_to_ms(fx, seconds, (zone_q, dst), page),
            }
        }
    }
}
