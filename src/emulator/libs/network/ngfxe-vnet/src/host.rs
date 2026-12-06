// SPDX-License-Identifier: MPL-2.0

//! The host's script: the rest of the world, as the network sees it. `--sms-in`, `--call-in`, `--hangup` and
//! `--settings-in` become events at a machine step, fired when due by the network pump ([`Vnet::pump`]).
//!
//! The script is the run's input, never state: a restore keeps the restored run's list and treats every event before
//! `host_through` as fired ([`crate::state`]).

use ngfxe_emu_core::net_options::SettingsFormat;
use ngfxe_emu_core::surface::{HostEvent, HostKind};
use ngfxe_gsm::ie::{cstr, strcpy_cut};
use ngfxe_gsm::sms::{ADDR_MAX, TEXT_MAX};

use crate::{CStr, Effects, Vnet, vout};

/// One event of the host's script.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct HostEv {
    /// The machine step it fires at.
    pub at: u64,
    /// What it does.
    pub kind: HostKind,
    /// The originator, NUL-terminated.
    pub from: [u8; ADDR_MAX + 2],
    /// The text, NUL-terminated.
    pub text: [u8; TEXT_MAX + 1],
}

impl Default for HostEv {
    /// Step 0, empty buffers, kind short message (an unused slot is never read).
    fn default() -> Self {
        HostEv {
            at: 0,
            kind: HostKind::Sms,
            from: [0; ADDR_MAX + 2],
            text: [0; TEXT_MAX + 1],
        }
    }
}

impl From<&HostEvent<'_>> for HostEv {
    /// Copies `from` and `text` into the fixed buffers, cut to fit (the options' grammar refuses what does not fit).
    fn from(e: &HostEvent<'_>) -> HostEv {
        let mut ev = HostEv {
            at: e.at,
            kind: e.kind,
            ..HostEv::default()
        };
        strcpy_cut(&mut ev.from, e.from.as_bytes());
        strcpy_cut(&mut ev.text, e.text.as_bytes());
        ev
    }
}

/// A host event was not taken: the script is full ([`Vnet::host_add`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct BadEvent;

impl Vnet {
    /// Adds a host event; events fire in step order, equal steps in the order added, and an insertion never moves a
    /// fired event.
    ///
    /// # Errors
    ///
    /// [`BadEvent`] when the script holds [`crate::HOST_MAX`] events.
    pub fn host_add(&mut self, e: &HostEv) -> Result<(), BadEvent> {
        if self.host_n as usize >= self.host.len() {
            return Err(BadEvent);
        }
        let mut i = self.host_n as usize;
        while i > self.host_i as usize && self.host[i - 1].at > e.at {
            self.host[i] = self.host[i - 1];
            i -= 1;
        }
        self.host[i] = *e;
        self.host_n += 1;
        Ok(())
    }

    /// Fires the host events due at `steps` (the first part of [`Vnet::pump`]).
    pub(crate) fn fire_script(&mut self, fx: &mut Effects, steps: u64) {
        self.host_through = steps.wrapping_add(1);
        while self.host_i < self.host_n && self.host[self.host_i as usize].at <= steps {
            let e = self.host[self.host_i as usize];
            self.host_i += 1;
            match e.kind {
                HostKind::Sms => {
                    if !self.sms_to_ms(fx, &e.from, &e.text) {
                        vout!(
                            self,
                            fx,
                            "NET  sms for the phone from {}: the service centre is full",
                            CStr(&e.from)
                        );
                    }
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
                HostKind::Hangup => self.call_hangup(fx),
                HostKind::Settings => {
                    let named = core::str::from_utf8(cstr(&e.text))
                        .ok()
                        .and_then(SettingsFormat::from_name);
                    match named.and_then(crate::ota::Carry::of) {
                        Some(c) => self.carry_to_ms(fx, c),
                        None => self.settings_to_ms(fx, named.and_then(crate::SettingsFormat::of)),
                    };
                }
            }
        }
    }
}
