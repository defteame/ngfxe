// SPDX-License-Identifier: MPL-2.0

//! IrLAP 1.1: discovery in both roles (§6.11), the connection (SNRM/UA with the QoS of §6.6), NRM data transfer with a
//! window of one and the F timer, and the disconnection.
//!
//! The primary (the side that discovered and connected) polls; the secondary answers. One side always holds the line:
//! the secondary answers every poll, the primary polls once per answer, and the F timer re-polls a lost one.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use ngfxe_bytes::endian::le_u32;

use super::{Error, NICKNAME, Peer};
use crate::io::secs;

/// The Poll/Final bit.
pub const P: u8 = 0x10;
/// Set Normal Response Mode (U, command).
pub const SNRM: u8 = 0x83;
/// Disconnect (U, command).
pub const DISC: u8 = 0x43;
/// Unnumbered Acknowledge (U, response).
pub const UA: u8 = 0x63;
/// Disconnected Mode (U, response).
pub const DM: u8 = 0x0F;
/// Frame Reject (U, response).
pub const FRMR: u8 = 0x87;
/// Exchange Station Identification, command.
pub const XID_CMD: u8 = 0x2F;
/// Exchange Station Identification, response.
pub const XID_RSP: u8 = 0xAF;
/// Unnumbered Information.
pub const UI: u8 = 0x03;
/// Test.
pub const TEST: u8 = 0xE3;
/// The broadcast connection address.
pub const BCAST: u8 = 0x7F;

/// The baud rates this peer declares: 9,600 … 115,200 (not 0x80, 1.152 Mbit/s MIR).
pub const QOS_BAUD: u8 = 0x3E;
/// The QoS this peer declares (IrLAP §6.6), in sending order. Type 0 parameters (baud rate, link disconnect
/// threshold) are negotiated; type 1 (max turnaround, data size, window, additional BOFs, min turnaround) are each
/// station's own: here the phone's SNRM values, except a data size of up to 2,048 bytes.
pub const QOS: [(u8, u8); 7] = [
    (0x01, QOS_BAUD),
    (0x82, 0x0F),
    (0x83, 0x3F),
    (0x84, 0x01),
    (0x85, 0xFC),
    (0x86, 0x07),
    (0x08, 0x0F),
];
/// The baud-rate bits, fastest first.
const BAUDS: [(u8, u32); 5] = [
    (0x20, 115_200),
    (0x10, 57_600),
    (0x08, 38_400),
    (0x04, 19_200),
    (0x02, 9_600),
];
/// The data sizes of parameter 0x83's bits.
const DATA_SIZES: [usize; 6] = [64, 128, 256, 512, 1024, 2048];

/// QoS parameters as they go on the air: identifier, length, value.
#[must_use]
pub fn qos_encode(params: &[(u8, u8)]) -> Vec<u8> {
    params.iter().flat_map(|&(pi, pv)| [pi, 1, pv]).collect()
}

/// QoS parameters off the air (a later one of the same identifier wins).
#[must_use]
pub fn qos_decode(b: &[u8]) -> BTreeMap<u8, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut i = 0usize;
    while i + 2 <= b.len() {
        let (pi, pl) = (b[i], usize::from(b[i + 1]));
        let end = (i + 2 + pl).min(b.len());
        out.insert(pi, b[i + 2..end].to_vec());
        i += 2 + pl;
    }
    out
}

/// The control byte's name in the peer's log.
#[must_use]
pub fn name_of(a: u8, c: u8) -> String {
    if c & 1 == 0 {
        return format!("I ns={} nr={}", (c >> 1) & 7, c >> 5);
    }
    if c & 3 == 1 {
        const S: [&str; 4] = ["RR", "RNR", "REJ", "SREJ"];
        return format!("{} nr={}", S[usize::from((c >> 2) & 3)], c >> 5);
    }
    String::from(match c & !P {
        SNRM if a & 1 != 0 => "SNRM",
        SNRM => "RNRM",
        DISC if a & 1 != 0 => "DISC",
        DISC => "RD",
        UA => "UA",
        DM => "DM",
        FRMR => "FRMR",
        XID_CMD => "XID-cmd",
        XID_RSP => "XID-rsp",
        UI => "UI",
        TEST => "TEST",
        _ => "U?",
    })
}

/// The slots a discovery offers (IrLAP §6.11).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Slots {
    /// One slot.
    One,
    /// Six (a session's discovery).
    Six,
    /// Eight.
    Eight,
    /// Sixteen.
    Sixteen,
}

impl Slots {
    /// The number of slots.
    #[must_use]
    pub const fn count(self) -> u8 {
        match self {
            Slots::One => 1,
            Slots::Six => 6,
            Slots::Eight => 8,
            Slots::Sixteen => 16,
        }
    }

    /// The XID's slot flags (its discovery flags' low two bits).
    #[must_use]
    pub const fn flags(self) -> u8 {
        match self {
            Slots::One => 0,
            Slots::Six => 1,
            Slots::Eight => 2,
            Slots::Sixteen => 3,
        }
    }
}

/// How long the far end has said nothing when it has given up asking for a connection.
const QUIET: Duration = Duration::from_secs(1);
/// The longest we wait for that: a phone that never stops asking is not waited for.
const ASKS: Duration = Duration::from_secs(10);

/// The pump's stop test, called after each frame it takes; true stops the pump.
pub type Until<'a> = dyn FnMut(&mut Peer) -> Result<bool, Error> + 'a;

impl Peer {
    // --- discovery ---------------------------------------------------------------------------------------------------

    /// Our discovery information: hints (Computer + extension; IrOBEX), the character set (ASCII), the nickname.
    #[must_use]
    pub fn discovery_info() -> Vec<u8> {
        let mut v = vec![0x84, 0x20, 0x00];
        v.extend_from_slice(NICKNAME.as_bytes());
        v
    }

    /// The slot of the search `f` belongs to, `0xFF` for its last frame, which says who searches; `None` when it is
    /// another frame.
    fn searched(&mut self, f: &[u8]) -> Option<u8> {
        let i = &f[2..];
        if f[1] & !P != XID_CMD || i.len() < 11 || i[0] != 0x01 {
            return None;
        }
        if i[10] == 0xFF {
            self.peer_info = i.get(12..).unwrap_or(&[]).to_vec();
        }
        Some(i[10])
    }

    /// Answers the search's frame `f` in its slot.
    fn answer_slot(&mut self, f: &[u8]) {
        let i = &f[2..];
        self.daddr = le_u32(i, 1).unwrap_or(0);
        let mut rsp = vec![0x01];
        rsp.extend_from_slice(&self.saddr.to_le_bytes());
        rsp.extend_from_slice(&self.daddr.to_le_bytes());
        rsp.extend_from_slice(&[i[9], i[10], 0x00]);
        rsp.extend(Self::discovery_info());
        self.air_send(0xFE, XID_RSP | P, &rsp);
        let line = format!("discovered by {:#010x}", self.daddr);
        self.log_info(&line);
    }

    /// As the listening PC: answers the phone's discovery in the slot it heard, once; false when nothing came in
    /// `timeout`.
    ///
    /// # Errors
    ///
    /// [`Error::Closed`].
    pub async fn answer_discovery(&mut self, timeout: Duration) -> Result<bool, Error> {
        let deadline = self.now().saturating_add(timeout);
        while let Some(f) = self.air_recv(deadline.saturating_sub(self.now())).await? {
            if self.searched(&f).is_some_and(|slot| slot != 0xFF) {
                self.answer_slot(&f);
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// As the listening PC: answers each search, once a round, until the phone asks for a connection, and takes it;
    /// false when it asked for none in `timeout`. A phone may search again and again before it connects, or never do.
    ///
    /// # Errors
    ///
    /// [`Error::Closed`].
    pub async fn answer(&mut self, timeout: Duration) -> Result<bool, Error> {
        let deadline = self.now().saturating_add(timeout);
        // the slot answered in this round; the next round starts below it, though its last frame was missed
        let mut answered: Option<u8> = None;
        while let Some(f) = self.air_recv(deadline.saturating_sub(self.now())).await? {
            match self.searched(&f) {
                Some(0xFF) => answered = None,
                Some(slot) if answered.is_none_or(|k| slot <= k) => {
                    self.answer_slot(&f);
                    answered = Some(slot);
                }
                Some(_) => {}
                None if self.accept(&f) => return Ok(true),
                None => {}
            }
        }
        Ok(false)
    }

    /// While the far end asks for a connection of its own, ours waits until it has been quiet for [`QUIET`]: a 6600 finds
    /// a computer by itself, asks it five times, half a second apart, and takes a connection of ours that comes between,
    /// but then answers nothing on it \[C:run\].
    async fn let_it_ask(&mut self) -> Result<(), Error> {
        self.log_info("the phone asks for a connection of its own; waiting");
        let by = self.now() + ASKS;
        while self.now() < by && self.air_recv(QUIET).await?.is_some() {}
        Ok(())
    }

    /// As the primary: an XID per slot, then the final XID (slot 0xFF, our discovery information), repeated until a
    /// device answers (IrLAP §6.11) that does not ask for a connection itself; false when none did in `timeout`.
    ///
    /// # Errors
    ///
    /// [`Error::Closed`].
    pub async fn discover(&mut self, timeout: Duration, slots: Slots) -> Result<bool, Error> {
        let flags = slots.flags();
        let deadline = self.now() + timeout;
        'round: while self.now() < deadline {
            let mut found = false;
            for s in 0..slots.count() {
                let mut xid = vec![0x01];
                xid.extend_from_slice(&self.saddr.to_le_bytes());
                xid.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF, flags, s, 0x00]);
                self.air_send(0xFF, XID_CMD | P, &xid);
                let mut f = self.air_recv(secs(0.6)).await?;
                while let Some(fr) = f {
                    if fr[1] & !P == SNRM {
                        self.let_it_ask().await?;
                        continue 'round;
                    }
                    if fr[1] & !P == XID_RSP && fr.len() >= 13 && !found {
                        let i = &fr[2..];
                        self.daddr = le_u32(i, 1).unwrap_or(0);
                        self.peer_info = i.get(12..).unwrap_or(&[]).to_vec();
                        found = true;
                    }
                    f = self.air_recv(secs(0.05)).await?;
                }
            }
            let mut last = vec![0x01];
            last.extend_from_slice(&self.saddr.to_le_bytes());
            last.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF, flags, 0xFF, 0x00]);
            last.extend(Self::discovery_info());
            self.air_send(0xFF, XID_CMD | P, &last);
            if found {
                // the final slot's time on the air
                if !matches!(self.air_recv(secs(0.3)).await?, Some(f) if f[1] & !P == SNRM) {
                    return Ok(true);
                }
                self.let_it_ask().await?;
                continue;
            }
            self.sleep(secs(0.5)).await;
        }
        Ok(false)
    }

    // --- the connection ----------------------------------------------------------------------------------------------

    /// A new connection starts with nothing of the last one's: the frames' numbers, what waited, the LSAPs.
    fn begin(&mut self, primary: bool) {
        (self.vs, self.vr, self.unacked, self.awaiting) = (0, 0, None, false);
        self.txq.clear();
        self.rxq.clear();
        self.conns.clear();
        self.events.clear();
        (self.connected, self.primary) = (true, primary);
    }

    /// Applies the far end's QoS: its largest data size, and a log line on what both can do.
    fn apply_qos(&mut self, theirs: BTreeMap<u8, Vec<u8>>) {
        let first = |k: u8, d: u8| theirs.get(&k).and_then(|v| v.first().copied()).unwrap_or(d);
        let ds = first(0x83, 0x01);
        self.max_i = (0..6)
            .filter(|k| ds >> k & 1 != 0)
            .map(|k| DATA_SIZES[k])
            .max()
            .unwrap_or(64);
        let common = QOS_BAUD & first(0x01, 0x02);
        let baud = BAUDS
            .iter()
            .find(|(bit, _)| common & bit != 0)
            .map_or(9600, |&(_, r)| r);
        let window = theirs
            .get(&0x84)
            .map_or_else(|| String::from("3f"), |v| ngfxe_bytes::hex::Hex(v).to_string());
        let line = format!(
            "QoS: {baud} bit/s, the far end takes {}-byte frames, its window {window}",
            self.max_i
        );
        self.peer_qos = theirs;
        self.log_info(&line);
    }

    /// Takes the connection `f` asks this station for, with a UA and our QoS; whether it does ask for one.
    fn accept(&mut self, f: &[u8]) -> bool {
        let i = &f[2..];
        if f[1] & !P != SNRM || i.len() < 9 || le_u32(i, 4) != Some(self.saddr) {
            return false;
        }
        self.daddr = le_u32(i, 0).unwrap_or(0);
        self.ca = i[8] >> 1;
        self.apply_qos(qos_decode(&i[9..]));
        let mut ua = self.saddr.to_le_bytes().to_vec();
        ua.extend_from_slice(&self.daddr.to_le_bytes());
        ua.extend(qos_encode(&QOS));
        self.air_send(self.ca << 1, UA | P, &ua);
        self.begin(false);
        true
    }

    /// As the secondary: takes the phone's SNRM and answers UA with our QoS; false when none came in `timeout`.
    ///
    /// # Errors
    ///
    /// [`Error::Closed`].
    pub async fn accept_connection(&mut self, timeout: Duration) -> Result<bool, Error> {
        let deadline = self.now().saturating_add(timeout);
        while let Some(f) = self.air_recv(deadline.saturating_sub(self.now())).await? {
            if self.searched(&f).is_none() && self.accept(&f) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// As the primary: SNRM with a new connection address (bits 7..1, bit 0 clear, as the phone's own SNRM and Linux's
    /// IrLAP have it), every second until the UA; false when none came in `timeout`.
    ///
    /// # Errors
    ///
    /// [`Error::Closed`].
    pub async fn connect(&mut self, timeout: Duration) -> Result<bool, Error> {
        self.ca = 1 + (self.rng.next_u64() % 0x7E) as u8; // 1..=0x7E
        let mut snrm = self.saddr.to_le_bytes().to_vec();
        snrm.extend_from_slice(&self.daddr.to_le_bytes());
        snrm.push(self.ca << 1);
        snrm.extend(qos_encode(&QOS));
        let deadline = self.now() + timeout;
        while self.now() < deadline {
            self.air_send(0xFF, SNRM | P, &snrm);
            let f = self.air_recv(secs(1.0)).await?;
            let Some(f) = f else { continue };
            if f[1] & !P == SNRM {
                self.let_it_ask().await?;
            } else if f[1] & !P == UA {
                let theirs = qos_decode(f.get(10..).unwrap_or(&[]));
                self.apply_qos(theirs);
                self.begin(true);
                self.sleep(secs(0.2)).await; // the far end changes its speed after the UA
                return Ok(true);
            }
        }
        Ok(false)
    }

    // --- data transfer -----------------------------------------------------------------------------------------------

    /// An I frame's control byte.
    fn i_ctrl(&self, pf: bool) -> u8 {
        (self.vr << 5) | (if pf { P } else { 0 }) | (self.vs << 1)
    }

    /// An RR frame's control byte.
    fn rr(&self, pf: bool) -> u8 {
        (self.vr << 5) | (if pf { P } else { 0 }) | 0x01
    }

    /// Handles a frame for our connection (DISC, DM, an I frame in sequence, an acknowledgement); true if it carried
    /// the poll/final bit, which gives us the line.
    pub(super) fn handle(&mut self, f: &[u8]) -> bool {
        let (a, c, i) = (f[0], f[1], &f[2..]);
        if (a >> 1) != self.ca && (a >> 1) != BCAST {
            return false;
        }
        if c & !P == DISC {
            self.air_send(self.ca << 1, UA | P, &[]);
            self.connected = false;
            return true;
        }
        if c & !P == DM {
            self.connected = false;
            return true;
        }
        if c & 1 == 0 {
            let (ns, nr) = ((c >> 1) & 7, c >> 5);
            self.ack(nr);
            if ns == self.vr {
                self.vr = (self.vr + 1) & 7;
                self.rxq.push_back(i.to_vec());
            }
        } else if c & 3 == 1 {
            self.ack(c >> 5);
        }
        c & P != 0
    }

    /// The far end's N(R): the frame out is acknowledged when it names the next.
    fn ack(&mut self, nr: u8) {
        if self.unacked.is_some() && nr == ((self.vs + 1) & 7) {
            self.vs = (self.vs + 1) & 7;
            self.unacked = None;
        }
    }

    /// Our turn on the line: one I frame (new, or not yet acknowledged) or an RR, with the poll/final bit.
    pub(super) fn turn(&mut self) {
        if self.unacked.is_none() {
            self.unacked = self.txq.pop_front();
        }
        let addr = (self.ca << 1) | u8::from(self.primary);
        match self.unacked.clone() {
            Some(i) => {
                let c = self.i_ctrl(true);
                self.air_send(addr, c, &i);
            }
            None => {
                let c = self.rr(true);
                self.air_send(addr, c, &[]);
            }
        }
    }

    /// Whether every frame queued for the phone has been sent and acknowledged.
    #[must_use]
    pub fn tx_idle(&self) -> bool {
        self.txq.is_empty() && self.unacked.is_none()
    }

    /// Queues an I-field for the phone.
    pub fn queue(&mut self, i: Vec<u8>) {
        self.txq.push_back(i);
    }

    /// Runs the link until `until` says so, or `timeout` passes.
    ///
    /// # Errors
    ///
    /// [`Error::Timeout`] when `timeout` passed first; what `until` returned; the air's.
    pub async fn pump(&mut self, until: &mut Until<'_>, timeout: Duration) -> Result<(), Error> {
        let deadline = self.now() + timeout;
        if self.primary && !self.awaiting {
            self.turn();
            self.awaiting = true;
        }
        while self.connected {
            if until(self)? {
                return Ok(());
            }
            if self.now() > deadline {
                return Err(Error::Timeout(String::from("the link went quiet")));
            }
            let Some(f) = self.air_recv(self.f_timer).await? else {
                if self.primary {
                    self.turn(); // the F timer: poll again
                }
                continue;
            };
            if !self.handle(&f) || !self.connected {
                continue;
            }
            self.awaiting = false;
            let done = until(self)?; // what arrived may want an answer
            self.sleep(secs(0.005)).await; // the far end's turnaround
            if self.primary {
                if done {
                    return Ok(());
                }
                if self.tx_idle() {
                    self.sleep(secs(0.02)).await; // nothing to say: poll gently
                }
                self.turn();
                self.awaiting = true;
            } else {
                self.turn();
                if done {
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    /// As the primary: DISC, up to three times, until a UA or DM; the connection is down either way.
    ///
    /// # Errors
    ///
    /// The air's.
    pub async fn disconnect(&mut self) -> Result<(), Error> {
        if !self.connected {
            return Ok(());
        }
        if self.primary {
            for _ in 0..3 {
                self.air_send((self.ca << 1) | 1, DISC | P, &[]);
                if let Some(f) = self.air_recv(secs(1.0)).await?
                    && matches!(f[1] & !P, UA | DM)
                {
                    break;
                }
            }
        }
        self.connected = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::air::{run, station};
    use super::*;
    use crate::io::Task;

    #[test]
    fn qos_encodes_and_round_trips() {
        let q = qos_encode(&QOS);
        assert_eq!(
            q,
            [
                0x01, 1, 0x3E, 0x82, 1, 0x0F, 0x83, 1, 0x3F, 0x84, 1, 0x01, 0x85, 1, 0xFC, 0x86, 1, 0x07, 0x08, 1, 0x0F
            ]
        );
        let d = qos_decode(&q);
        assert_eq!(d.get(&0x83), Some(&vec![0x3F]));
        assert_eq!(d.len(), 7);
        // a length past the end is clamped
        assert_eq!(qos_decode(&[0x01, 4, 0x3E]).get(&0x01), Some(&vec![0x3E]));
    }

    #[test]
    fn the_slot_counts_and_their_flags() {
        let all = [Slots::One, Slots::Six, Slots::Eight, Slots::Sixteen];
        assert_eq!(all.map(Slots::count), [1, 6, 8, 16]);
        assert_eq!(all.map(Slots::flags), [0, 1, 2, 3]);
    }

    #[test]
    fn control_bytes_are_named_as_the_log_names_them() {
        assert_eq!(name_of(0xFF, 0x93), "SNRM");
        assert_eq!(name_of(0xFE, 0x93), "RNRM");
        assert_eq!(name_of(0x09, 0x53), "DISC");
        assert_eq!(name_of(0x08, 0x73), "UA");
        assert_eq!(name_of(0xFF, 0x3F), "XID-cmd");
        assert_eq!(name_of(0xFE, 0xBF), "XID-rsp");
        assert_eq!(name_of(0x09, 0x31), "RR nr=1");
        assert_eq!(name_of(0x09, 0x52), "I ns=1 nr=2");
        assert_eq!(name_of(0x09, 0x07), "U?");
    }

    // --- the air -----------------------------------------------------------------------------------------------------

    /// A phone that answers the search and then asks for a connection of its own, as the 6600 does: whether the computer
    /// let it finish, and then came again.
    async fn phone(mut p: Peer) -> Result<bool, Error> {
        assert!(p.answer_discovery(secs(5.0)).await?, "no search");
        p.sleep(secs(1.0)).await;
        let mut snrm = p.saddr.to_le_bytes().to_vec();
        snrm.extend_from_slice(&p.daddr.to_le_bytes());
        snrm.push(0x88);
        let mut let_finish = true;
        for _ in 0..5 {
            p.air_send(0xFF, SNRM | P, &snrm);
            let next = p.now() + secs(0.5);
            while p.now() < next {
                let left = next.saturating_sub(p.now());
                let heard = p.air_recv(left).await?;
                let_finish &= !matches!(heard, Some(f) if f[1] & !P == SNRM);
            }
        }
        Ok(let_finish && p.answer_discovery(secs(10.0)).await? && p.accept_connection(secs(10.0)).await?)
    }

    async fn computer(mut p: Peer) -> Result<bool, Error> {
        Ok(p.discover(secs(20.0), Slots::Six).await? && p.connect(secs(10.0)).await?)
    }

    #[test]
    fn a_phone_asking_for_a_connection_is_let_finish() {
        let ((a, ph), (b, pc)) = (station(1), station(2));
        assert_eq!(run(&a, Task::new(phone(ph)), &b, Task::new(computer(pc))), Ok(true));
    }
}
