// SPDX-License-Identifier: MPL-2.0

//! **The second call** and what the subscriber's services make of a call (`--net services=on`; `services.rs` keeps
//! what the phone set). Without the option there is one call at a time, as `cc.rs` has it.
//!
//! | | |
//! |---|---|
//! | a call for the phone during a call (24.083 s1) | with call waiting on: SETUP with the waiting tone on the same channel → CALL CONFIRMED (cause 17) → ALERTING; with it off, or with two calls already, the caller hears the busy tone |
//! | a call from the phone beside its call | CM SERVICE REQUEST → ACCEPT → SETUP → CALL PROCEEDING → ALERTING → CONNECT, on the channel it has |
//! | on hold and back (24.083 s2) | HOLD → HOLD ACKNOWLEDGE, RETRIEVE → RETRIEVE ACKNOWLEDGE; changing between two calls is one of each |
//! | the two joined (24.084), one of them alone again, the two connected without the phone (24.091) | FACILITY with the operation → its result |
//! | a call the subscriber diverts (24.082) | not offered to the phone (*all calls*), or taken from it: busy or turned away with *user busy*, not answered in time, out of reach |
//! | a call the subscriber bars (24.088) | refused: to the caller, or to the phone in RELEASE COMPLETE |
//!
//! [`Vnet::call`] is the call the phone speaks on, or the only one; the other stays in [`Beside`] with it. A message
//! about the other is acted on with the two exchanged ([`Vnet::on_other`]), so `cc.rs` knows one call.

use alloc::format;

use ngfxe_emu_core::ResultCode;
use ngfxe_emu_core::visit::visit_enum;
use ngfxe_emu_state::{Visit, Visitor};
use ngfxe_gsm::ie::{cstr, strcpy};
use ngfxe_gsm::l3::cc;
use ngfxe_gsm::ss::{self, Ber, Component, code, error, op, tag};

use crate::services::Diverted;
use crate::{CHAN_TCHF, CStr, Call, CallState, DED, Effects, OtherCall, Vnet, vlog, vout};

/// What the network keeps of a call beside [`Call`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
struct Aux {
    /// The phone has it on hold.
    held: bool,
    /// Ringing: when the divert *if not answered* takes it, in machine ticks; 0 = never.
    on_at: u64,
}

/// The other call, and both calls' state beyond [`Call`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Beside {
    /// The other call: waiting, on hold, being made, or joined to the first.
    call: Call,
    /// [`Vnet::call`]'s state, then the other's.
    aux: [Aux; 2],
    /// The two are joined.
    joined: bool,
}

impl Default for Beside {
    fn default() -> Self {
        Beside {
            call: Call::NONE,
            aux: [Aux::default(); 2],
            joined: false,
        }
    }
}

/// Whether the phone speaks on a call.
const fn spoken(state: CallState, aux: Aux) -> bool {
    matches!(state, CallState::Active | CallState::ConnectInd) && !aux.held
}

/// Whether `m`'s transaction is `c`'s (24.007 s11.2.3.1.3: the phone sets the flag on a call of the network's).
const fn names(c: &Call, m: &[u8]) -> bool {
    (m[0] & 0x80 != 0) == c.mt && (m[0] >> 4) & 7 == c.ti
}

impl Vnet {
    fn beside(&self) -> Option<&Beside> {
        self.services.as_deref().map(|s| &s.beside)
    }

    /// The other call, if there is one.
    pub(crate) fn other_call(&self) -> Option<&Call> {
        self.beside().map(|b| &b.call).filter(|c| c.state != CallState::Null)
    }

    /// Whether the phone has [`Vnet::call`] on hold.
    pub(crate) fn call_held(&self) -> bool {
        self.beside().is_some_and(|b| b.aux[0].held)
    }

    /// The other call as [`Vnet::status`] gives it.
    pub(crate) fn other_status(&self) -> Option<OtherCall<'_>> {
        let held = self.beside().is_some_and(|b| b.aux[1].held);
        self.other_call().map(|c| OtherCall {
            call: c.state,
            peer: cstr(&c.peer),
            held,
        })
    }

    fn call_aux(&mut self) -> Option<&mut Aux> {
        self.services.as_deref_mut().map(|s| &mut s.beside.aux[0])
    }

    fn calls_exchange(&mut self) {
        if let Some(s) = self.services.as_deref_mut() {
            core::mem::swap(&mut self.call, &mut s.beside.call);
            s.beside.aux.swap(0, 1);
        }
    }

    /// Runs `f` with the other call in [`Vnet::call`]'s place.
    fn on_other(&mut self, f: impl FnOnce(&mut Vnet)) {
        self.calls_exchange();
        f(self);
        self.calls_exchange();
    }

    /// The second call the phone asked for on `di` is taken back before its SETUP.
    pub(crate) fn other_aborted(&mut self, fx: &mut Effects, di: usize) {
        if self.other_call().is_some() {
            self.on_other(|n| n.cc_aborted(fx, di));
        }
    }

    /// After anything that may end a call or change which one the phone speaks on: that one, or the only one, is
    /// [`Vnet::call`].
    pub(crate) fn calls_settle(&mut self) {
        let mine = self.call.state;
        let Some(s) = self.services.as_deref_mut() else { return };
        let b = &mut s.beside;
        let other = b.call.state;
        if mine == CallState::Null {
            b.aux[0] = Aux::default();
        }
        if other == CallState::Null {
            b.aux[1] = Aux::default();
        }
        if mine == CallState::Null || other == CallState::Null {
            b.joined = false;
        }
        if other != CallState::Null && (mine == CallState::Null || (!spoken(mine, b.aux[0]) && spoken(other, b.aux[1])))
        {
            self.calls_exchange();
        }
    }

    /// Every call is gone with its channel.
    pub(crate) fn calls_lost(&mut self) {
        if let Some(s) = self.services.as_deref_mut() {
            s.beside = Beside::default();
        }
    }

    /// Whether the connection `di` is on the TCH/F: a further call needs no assignment there.
    pub(crate) fn on_tch(&self, di: usize) -> bool {
        self.ded[di].chan == CHAN_TCHF
    }

    // --- the phone's messages --------------------------------------------------------------------------------------

    /// A call control message `m` from the phone on `di`: the call it is about.
    pub(crate) fn calls_l3(&mut self, fx: &mut Effects, di: usize, m: &[u8]) {
        if m.len() < 2 {
            return;
        }
        let setup = matches!(m[1] & 0x3F, cc::SETUP | cc::EMERGENCY_SETUP);
        let is = |c: &Call| {
            if setup {
                c.state == CallState::MoInitiated
            } else {
                c.state != CallState::Null && names(c, m)
            }
        };
        if self.other_call().is_some_and(is) {
            self.on_other(|n| n.cc_l3(fx, di, m));
        } else if self.other_call().is_none() || is(&self.call) {
            self.cc_l3(fx, di, m);
        } else {
            vlog!(self, fx, "VNET cc: message 0x{:02X} of no call, ignored", m[1] & 0x3F);
        }
        self.calls_settle();
    }

    /// Whether the phone may make a further call on `di`: beside its one call, which is through.
    pub(crate) fn may_call_beside(&self, di: usize) -> bool {
        self.services.is_some()
            && self.other_call().is_none()
            && self.call.state == CallState::Active
            && self.call.ded == di as i32
    }

    /// The phone's further call is accepted on `di`: its SETUP follows.
    pub(crate) fn call_beside(&mut self, di: usize) {
        self.on_other(|n| n.cc_mo_accepted(di));
    }

    /// HOLD, RETRIEVE, FACILITY and the keys pressed during [`Vnet::call`], the call `m` is about.
    pub(crate) fn cc_beside(&mut self, fx: &mut Effects, m: &[u8]) {
        let (ty, held) = (m[1] & 0x3F, self.call_held());
        let through = self.call.state == CallState::Active;
        let other_spoken = self
            .beside()
            .is_some_and(|b| spoken(b.call.state, b.aux[1]) && !b.joined);
        match ty {
            cc::HOLD if through && !held => {
                self.hold(fx, true);
                self.cc_send(cc::HOLD_ACK, &[]);
            }
            cc::RETRIEVE if through && held && !other_spoken => {
                self.hold(fx, false);
                self.cc_send(cc::RETRIEVE_ACK, &[]);
            }
            // 24.083 s2.1.2: cause 29, facility rejected
            cc::HOLD => self.cc_send(cc::HOLD_REJECT, &[0x02, 0xE0, 0x80 | 29]),
            cc::RETRIEVE => self.cc_send(cc::RETRIEVE_REJECT, &[0x02, 0xE0, 0x80 | 29]),
            cc::START_DTMF => {
                // 24.008 s9.3.24: the keypad facility (10.5.4.17), TV, which the answer repeats
                if let [0x2C, key, ..] = m[2..] {
                    vout!(self, fx, "NET  the phone sends the tone {}", char::from(key & 0x7F));
                    self.cc_send(cc::START_DTMF_ACK, &[0x2C, key]);
                }
            }
            cc::STOP_DTMF => self.cc_send(cc::STOP_DTMF_ACK, &[]),
            _ => {
                if let Some(Component::Invoke { id, op: what, .. }) = ss::facility_of(m).and_then(ss::component) {
                    self.cc_facility(fx, id, what);
                }
            }
        }
    }

    /// [`Vnet::call`] on hold, or back.
    fn hold(&mut self, fx: &mut Effects, held: bool) {
        if let Some(a) = self.call_aux() {
            a.held = held;
        }
        vout!(
            self,
            fx,
            "NET  {} is {}",
            CStr(&self.call.peer),
            if held { "on hold" } else { "back from hold" }
        );
    }

    /// An operation on the calls (24.084 s1, 24.091), asked on [`Vnet::call`]'s transaction.
    fn cc_facility(&mut self, fx: &mut Effects, id: u8, what: u8) {
        let through = self.call.state == CallState::Active;
        let both = through && self.other_call().is_some_and(|c| c.state == CallState::Active);
        let (held, joined) = (self.call_held(), self.beside().is_some_and(|b| b.joined));
        let done = match what {
            op::BUILD_MPTY if both && !joined => {
                if let Some(s) = self.services.as_deref_mut() {
                    s.beside.joined = true;
                    s.beside.aux = [Aux::default(); 2];
                }
                self.pair_line(fx, "talk together with the phone");
                true
            }
            op::SPLIT_MPTY if both && joined && !held => {
                if let Some(s) = self.services.as_deref_mut() {
                    s.beside.joined = false;
                }
                self.on_other(|n| n.hold(fx, true));
                true
            }
            op::HOLD_MPTY | op::RETRIEVE_MPTY if through && held == (what == op::RETRIEVE_MPTY) => {
                let hold = what == op::HOLD_MPTY;
                self.hold(fx, hold);
                if joined {
                    self.on_other(|n| n.hold(fx, hold));
                }
                true
            }
            op::EXPLICIT_CT if both && !joined => {
                self.pair_line(fx, "talk to each other, without the phone");
                let b = Ber::default().result(id, what);
                self.clear_with(fx, cc::CAUSE_NORMAL_CLEARING, b.done().unwrap_or_default());
                self.on_other(|n| n.send_disconnect(fx, cc::CAUSE_NORMAL_CLEARING));
                return;
            }
            op::BUILD_MPTY | op::SPLIT_MPTY | op::HOLD_MPTY | op::RETRIEVE_MPTY | op::EXPLICIT_CT => false,
            _ => return self.facility_send(&Ber::reject(id, ss::PROBLEM_UNRECOGNIZED_OPERATION)),
        };
        self.facility_send(&if done {
            Ber::default().result(id, what)
        } else {
            Ber::error(id, error::SS_ERROR_STATUS)
        });
    }

    /// `NET  A and B <what>`.
    fn pair_line(&self, fx: &mut Effects, what: &str) {
        if let Some(o) = self.other_call() {
            vout!(self, fx, "NET  {} and {} {what}", CStr(&self.call.peer), CStr(&o.peer));
        }
    }

    /// FACILITY on [`Vnet::call`]'s transaction (24.008 s9.3.9).
    fn facility_send(&mut self, b: &Ber) {
        let f = b.done().unwrap_or_default();
        let mut m = [0u8; 62];
        if let Some(to) = m.get_mut(1..=f.len()) {
            to.copy_from_slice(f);
            m[0] = f.len() as u8;
            self.cc_send(cc::FACILITY, &m[..=f.len()]);
        }
    }

    /// DISCONNECT with `facility` (24.008 s9.3.7.1).
    fn clear_with(&mut self, fx: &mut Effects, cause: u8, facility: &[u8]) {
        let mut m = [0u8; 62];
        m[..5].copy_from_slice(&[0x02, 0xE0, 0x80 | cause, 0x1C, facility.len() as u8]);
        if let Some(to) = m.get_mut(5..5 + facility.len()) {
            to.copy_from_slice(facility);
            self.cc_send(cc::DISCONNECT, &m[..5 + facility.len()]);
            self.call.state = CallState::Disconnect;
            self.cc_say(fx, "DISCONNECT");
        } else {
            self.send_disconnect(fx, cause);
        }
    }

    /// STATUS's auxiliary states (10.5.4.4) for [`Vnet::call`]; `None` for a call neither held nor joined.
    pub(crate) fn aux_states(&self) -> Option<[u8; 3]> {
        let b = self.beside()?;
        let (held, joined) = (b.aux[0].held, b.joined);
        (held || joined).then(|| [0x24, 0x01, 0x80 | u8::from(held) << 3 | u8::from(joined) << 1])
    }

    // --- the host's side ----------------------------------------------------------------------------------------------

    /// Whether the far end that hangs up is the other call's: one not through yet gives up before the one the phone
    /// speaks on, and a call being cleared is not hung up again.
    fn other_hangs_up(&self) -> bool {
        self.other_call().is_some_and(|c| match c.state {
            CallState::Disconnect | CallState::Release => false,
            CallState::Active | CallState::ConnectInd => {
                matches!(self.call.state, CallState::Disconnect | CallState::Release)
            }
            _ => true,
        })
    }

    /// The far end clears its call, whatever state it is in; of two, one still waiting or being called first, else
    /// the one the phone speaks on.
    pub fn call_hangup(&mut self, fx: &mut Effects) {
        if self.other_hangs_up() {
            self.on_other(|n| n.far_hangs_up(fx));
        } else {
            self.far_hangs_up(fx);
        }
        self.calls_settle();
    }

    /// The far end `who` clears its call; with no number, as [`Vnet::call_hangup`].
    pub fn call_hangup_of(&mut self, fx: &mut Effects, who: &[u8]) {
        if who.is_empty() {
            self.call_hangup(fx);
        } else if self.call.state != CallState::Null && cstr(&self.call.peer) == who {
            self.far_hangs_up(fx);
            self.calls_settle();
        } else if self.other_call().is_some_and(|c| cstr(&c.peer) == who) {
            self.on_other(|n| n.far_hangs_up(fx));
            self.calls_settle();
        } else {
            vout!(self, fx, "NET  no call with {} to hang up", CStr(who));
        }
    }

    /// The calls' timed actions: the RELEASE of one the phone hung up, a far end's answer, and a call nobody answers going
    /// on to the number it is diverted to.
    pub fn cc_tick(&mut self, fx: &mut Effects) {
        self.far_acts(fx);
        if self.other_call().is_some() {
            self.on_other(|n| n.far_acts(fx));
            self.calls_settle();
        }
    }

    fn far_acts(&mut self, fx: &mut Effects) {
        self.releases(fx);
        self.far_answers(fx);
        let on_at = self.beside().map_or(0, |b| b.aux[0].on_at);
        if self.call.state != CallState::MtReceived || on_at == 0 || self.now < on_at {
            return;
        }
        if let Some(a) = self.call_aux() {
            a.on_at = 0;
        }
        if self.goes_on(fx, code::CFNRY) {
            self.send_disconnect(fx, 102); // 24.083 s1.3.4: recovery on timer expiry
        }
    }

    /// The phone rings: from now on the wait of the divert *if not answered* runs.
    pub(crate) fn rings(&mut self) {
        let Some(after_s) = self.diverted(code::CFNRY).map(|d| d.after_s) else {
            return;
        };
        let at = self.now.wrapping_add(self.ms_ticks(u64::from(after_s) * 1000));
        if let Some(a) = self.call_aux() {
            a.on_at = at;
        }
    }

    fn diverted(&self, kind: u8) -> Option<Diverted> {
        self.services.as_deref()?.diverted(kind)
    }

    /// [`Vnet::call`] goes on to the number the subscriber diverts it to for `kind`; false without that divert.
    pub(crate) fn goes_on(&mut self, fx: &mut Effects, kind: u8) -> bool {
        let from = self.call.peer;
        self.goes_on_from(fx, kind, &from)
    }

    fn goes_on_from(&mut self, fx: &mut Effects, kind: u8, from: &[u8]) -> bool {
        let Some(d) = self.diverted(kind) else { return false };
        vout!(
            self,
            fx,
            "NET  the call from {} goes on to {} (call divert, {})",
            CStr(from),
            CStr(&d.number),
            d.what
        );
        self.mailbox_takes(fx, &d.number, from);
        true
    }

    /// The phone turned [`Vnet::call`] away, before it was through, with `cause`: *user busy* is the subscriber's own
    /// busy (24.082 s2.1), which the divert *if busy* takes.
    pub(crate) fn turned_away(&mut self, fx: &mut Effects, cause: u8) {
        let ringing = matches!(
            self.call.state,
            CallState::MtPresent | CallState::MtConfirmed | CallState::MtReceived
        );
        if ringing && cause == cc::CAUSE_USER_BUSY {
            self.goes_on(fx, code::CFB);
        }
    }

    /// What the subscriber's services make of a call for the phone from `from`: true when it is not a call to page
    /// for, being barred, diverted, waiting beside the phone's call, or met with the busy tone.
    pub(crate) fn services_take(&mut self, fx: &mut Effects, from: &[u8]) -> bool {
        let Some(s) = self.services.as_deref() else {
            return false;
        };
        let busy = self.call.state != CallState::Null;
        let (barred, waiting) = (s.bars(code::BAIC), s.call_waiting());
        let everything = s.diverted(code::CFU).is_some();
        let away = !self.sub.registered && s.diverted(code::CFNRC).is_some();
        if !(barred || everything || away || (busy && self.sub.registered)) {
            return false;
        }
        vout!(self, fx, "NET  call for the phone from {}", CStr(from));
        if barred {
            vout!(self, fx, "NET  the phone bars incoming calls: the call is refused");
        } else if everything {
            self.goes_on_from(fx, code::CFU, from);
        } else if away {
            self.goes_on_from(fx, code::CFNRC, from);
        } else if waiting && self.other_call().is_none() && self.call.state == CallState::Active {
            self.call_waits(fx, from);
        } else if !self.goes_on_from(fx, code::CFB, from) {
            vout!(self, fx, "NET  the phone is busy: {} hears the busy tone", CStr(from));
        }
        true
    }

    /// Offers the call from `from` beside the phone's call: SETUP on the channel it has, with the waiting tone.
    fn call_waits(&mut self, fx: &mut Effects, from: &[u8]) {
        let ded = self.call.ded;
        // a transaction of the network's that is not the first call's
        let ti = u8::from(self.call.mt && self.call.ti == 0);
        vout!(self, fx, "NET  the phone is in a call: {} waits", CStr(from));
        self.on_other(|n| {
            n.call = Call {
                mt: true,
                ti,
                ded,
                ..Call::NONE
            };
            strcpy(&mut n.call.peer, from);
            n.send_setup(fx, true);
        });
    }

    /// Whether the subscriber bars [`Vnet::call`], made by the phone; an emergency call never is.
    pub(crate) fn barred_out(&self) -> bool {
        let peer = cstr(&self.call.peer);
        self.services.as_deref().is_some_and(|s| {
            s.bars(code::BAOC)
                || ((s.bars(code::BOIC) || s.bars(code::BOIC_EX_HOME)) && abroad(peer, cstr(&self.cell.smsc)))
        })
    }

    /// Refuses [`Vnet::call`], which the subscriber bars: RELEASE COMPLETE that says so (24.088 s1.1).
    pub(crate) fn refuse_barred(&mut self, fx: &mut Effects) {
        vout!(self, fx, "NET  the phone bars this call: refused");
        let f = notice(code::ALL_OUTGOING_BARRING);
        let f = f.done().unwrap_or_default();
        let mut m = [0u8; 32];
        // [S] cause 21, call rejected: the specification names none
        m[..6].copy_from_slice(&[0x08, 0x02, 0xE0, 0x80 | 21, 0x1C, f.len() as u8]);
        m[6..6 + f.len()].copy_from_slice(f);
        self.cc_send(cc::RELEASE_COMPLETE, &m[..6 + f.len()]);
        self.cc_say(fx, "RELEASE COMPLETE");
    }

    /// Sends ALERTING for a call from the phone, with the notice that calls to it are diverted (24.082 s1.1.1).
    pub(crate) fn send_alerting(&mut self) {
        let conditional = [code::CFB, code::CFNRY, code::CFNRC];
        let about = if self.diverted(code::CFU).is_some() {
            Some(code::CFU)
        } else {
            conditional
                .iter()
                .any(|&k| self.diverted(k).is_some())
                .then_some(code::ALL_CONDITIONAL_DIVERTS)
        };
        let mut m = [0u8; 32];
        let mut n = 0;
        if let Some(c) = about {
            let f = notice(c);
            let f = f.done().unwrap_or_default();
            m[..2].copy_from_slice(&[0x1C, f.len() as u8]);
            n = 2 + f.len();
            m[2..n].copy_from_slice(f);
        }
        self.cc_send(cc::ALERTING, &m[..n]);
    }
}

/// NotifySS (24.080 s3.6.7): the service `c` is on.
fn notice(c: u8) -> Ber {
    let mut b = Ber::default();
    b.tlv(0x84, &[ss::STATUS_PROVISIONED | ss::STATUS_ACTIVE]);
    b.tlv(0x81, &[c]);
    b.wrap(tag::SEQUENCE, 0);
    b.invoke(1, None, op::NOTIFY_SS)
}

/// The digits of a country code that begins `d` (E.164: zones 1 and 7 have one digit, these two, the rest three).
fn country(d: &[u8]) -> &[u8] {
    let n = match d {
        [b'1' | b'7', ..] => 1,
        [b'2', b'0' | b'7', ..]
        | [b'3', b'0'..=b'4' | b'6' | b'9', ..]
        | [b'4', b'0' | b'1' | b'3'..=b'9', ..]
        | [b'5', b'1'..=b'8', ..]
        | [b'6', b'0'..=b'6', ..]
        | [b'8', b'1' | b'2' | b'4' | b'6', ..]
        | [b'9', b'0'..=b'5' | b'8', ..] => 2,
        _ => 3,
    };
    &d[..n.min(d.len())]
}

/// Whether the number `n` is in another country than the network, whose service centre is `home`.
fn abroad(n: &[u8], home: &[u8]) -> bool {
    let Some(d) = n.strip_prefix(b"+").or_else(|| n.strip_prefix(b"00")) else {
        return false;
    };
    !d.starts_with(country(home.strip_prefix(b"+").unwrap_or(home)))
}

impl Visit for Beside {
    fn visit(&mut self, v: &mut dyn Visitor) {
        let c = &mut self.call;
        v.field("beside.call.state");
        visit_enum(v, &mut c.state, 4, "beside.call.state");
        v.field("beside.call.mt");
        v.bool(&mut c.mt);
        v.field("beside.call.ti");
        v.u8(&mut c.ti);
        v.field("beside.call.peer");
        v.bytes(&mut c.peer);
        v.field("beside.call.ded");
        v.int(&mut c.ded);
        if v.ok() && !(-1..DED as i32).contains(&c.ded) {
            v.fail(ResultCode::ErrFormat, format!("the second call on channel {}", c.ded));
            return;
        }
        v.field("beside.call.answer_at");
        v.u64(&mut c.answer_at);
        v.field("beside.call.active_at");
        v.u64(&mut c.active_at);
        v.field("beside.call.hangup_pending");
        v.bool(&mut c.hangup_pending);
        for a in &mut self.aux {
            v.field("beside.aux[i].held");
            v.bool(&mut a.held);
            v.field("beside.aux[i].on_at");
            v.u64(&mut a.on_at);
        }
        v.field("beside.joined");
        v.bool(&mut self.joined);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_abroad_has_another_country_code() {
        assert!(!abroad(b"5550100", b"+15550999"));
        assert!(!abroad(b"+15550100", b"+15550999"));
        assert!(!abroad(b"0015550100", b"+15550999"));
        assert!(abroad(b"+442079460000", b"+15550999"));
        assert!(abroad(b"00442079460000", b"+15550999"));
        assert!(!abroad(b"+358401234567", b"+3584055"));
        assert!(abroad(b"+3591234567", b"+3584055"));
    }

    #[test]
    fn the_notice_is_24_080s() {
        let b = notice(code::CFU);
        assert_eq!(
            b.done().unwrap(),
            [
                0xA1, 0x0E, 0x02, 0x01, 0x01, 0x02, 0x01, 0x10, 0x30, 0x06, 0x81, 0x01, 0x21, 0x84, 0x01, 0x05
            ]
        );
    }
}
