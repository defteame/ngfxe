// SPDX-License-Identifier: MPL-2.0

//! The network side of one LAPDm data link, 3GPP TS 44.006.
//!
//! One entity per SAPI per dedicated channel, window size 1 (§5.8.4). Frame format B: N201 = 20 on the SDCCH, 18 on
//! the SACCH behind a 2-octet layer-1 header the caller strips and adds.
//!
//! The mobile establishes with contention resolution (the UA echoes the SABM's information field, §5.4.1.4); the
//! network with a SABM without information ([`Lapdm::establish`], §5.4.1.2; SAPI 3 for a short message to the
//! mobile). Acknowledged transfer segments and reassembles with the M bit and drops duplicates; a REJ resends the
//! outstanding frame. T200 is counted in downlink blocks.
//!
//! Frame formats (clause 3): address `0 | LPD 00 | SAPI (3) | C/R | EA=1`; control I `N(R) P N(S) 0`,
//! S `N(R) P/F SS 01`, U `MMM P/F MM 11`; length `L (6) | M | EL=1`. C/R (table 1): the network sends commands with
//! C/R = 1 and responses with 0, the mobile the reverse.
//!
//! State: every field in a fixed order, whole buffers and stale tails included, inside the network's `net` section.
//! Changing the order takes a new `net` version and moves the schema goldens (`tests/golden/schema/`).

use ngfxe_emu_core::ResultCode;
use ngfxe_emu_state::{Visit, Visitor};

use crate::PAD;

/// Maximum length of an L3 message, octets.
pub const L3_MAX: usize = 251;
/// Capacity of the downlink L3 queue, messages.
pub const TXQ: usize = 8;

const U_SABM: u8 = 0x2F;
const U_DM: u8 = 0x0F;
const U_UI: u8 = 0x03;
const U_DISC: u8 = 0x43;
const U_UA: u8 = 0x63;

const S_REJ: u8 = 0x2;

/// T200 in downlink blocks offered to the link, not real time: 44.006 table 8 gives a little over one block period for
/// SAPI 0 on an SDCCH.
const T200_BLOCKS: u32 = 2;
const N200: u32 = 5;

/// What a received frame means for layer 3.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum LapdmEvent {
    /// Nothing for layer 3.
    None,
    /// The link is established; the SABM's L3 is delivered.
    EstInd,
    /// An acknowledged L3 message, reassembled.
    DataInd,
    /// A UI frame's L3.
    UnitInd,
    /// The peer released the link (DISC), or refused the network's SABM (DM).
    RelInd,
    /// The link the network asked for is up (UA).
    EstConf,
}

/// One data link.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Lapdm {
    /// The SAPI.
    pub sapi: u8,
    /// Information octets per frame.
    pub n201: u8,
    /// Established.
    pub est: bool,
    /// V(S), modulo 8.
    pub vs: u8,
    /// V(A), modulo 8.
    pub va: u8,
    /// V(R), modulo 8.
    pub vr: u8,
    /// A UA is owed.
    pub resp_ua: bool,
    /// A DM is owed.
    pub resp_dm: bool,
    /// An RR is owed.
    pub owe_rr: bool,
    /// The next response carries F.
    pub owe_f: bool,
    /// The network's SABM, until the UA or N200.
    pub sabm_pending: bool,
    /// Blocks since the network's SABM was sent.
    pub sabm_t200: u32,
    /// SABMs sent.
    pub sabm_tries: u32,
    /// The SABM's information field, echoed in the UA (contention resolution).
    pub ua_info: [u8; 20],
    /// Its length.
    pub ua_info_len: u8,
    /// The downlink L3 queue.
    pub txq: [[u8; L3_MAX]; TXQ],
    /// Each queued message's length.
    pub txq_len: [u8; TXQ],
    /// Messages queued.
    pub txq_n: u32,
    /// Octets of `txq[0]` already acknowledged.
    pub cur_off: u32,
    /// Octets in the outstanding I frame (0: none).
    pub seg_len: u32,
    /// Blocks since the outstanding frame was sent.
    pub t200: u32,
    /// Retransmissions of it.
    pub retries: u32,
    /// Uplink reassembly.
    pub rx: [u8; L3_MAX],
    /// Octets reassembled.
    pub rx_len: u32,
    /// I frames received.
    pub n_i_rx: u32,
    /// I frames sent.
    pub n_i_tx: u32,
    /// Duplicates received.
    pub n_dup: u32,
    /// Retransmissions.
    pub n_retx: u32,
}

impl Default for Lapdm {
    /// Every field zero, buffers included.
    fn default() -> Self {
        Lapdm {
            sapi: 0,
            n201: 0,
            est: false,
            vs: 0,
            va: 0,
            vr: 0,
            resp_ua: false,
            resp_dm: false,
            owe_rr: false,
            owe_f: false,
            sabm_pending: false,
            sabm_t200: 0,
            sabm_tries: 0,
            ua_info: [0; 20],
            ua_info_len: 0,
            txq: [[0; L3_MAX]; TXQ],
            txq_len: [0; TXQ],
            txq_n: 0,
            cur_off: 0,
            seg_len: 0,
            t200: 0,
            retries: 0,
            rx: [0; L3_MAX],
            rx_len: 0,
            n_i_rx: 0,
            n_i_tx: 0,
            n_dup: 0,
            n_retx: 0,
        }
    }
}

/// Fills a frame: [`PAD`] padding, the address, the control field, the length octet, the information.
fn frame(f: &mut [u8], addr: u8, ctl: u8, info: &[u8], more: bool) {
    f.fill(PAD);
    f[0] = addr;
    f[1] = ctl;
    f[2] = ((info.len() as u8) << 2) | if more { 0x02 } else { 0x00 } | 0x01;
    f[3..3 + info.len()].copy_from_slice(info);
}

/// Writes a UI command frame carrying `l3` (a System Information on the SACCH, say) into `f`.
pub fn ui(sapi: u8, l3: &[u8], f: &mut [u8]) {
    frame(f, (sapi << 2) | 0x03, U_UI, l3, false);
}

/// The downlink fill frame (44.006 s5.4.2.3): a UI frame, SAPI 0, L = 0.
pub fn fill(f: &mut [u8]) {
    frame(f, 0x01, U_UI, &[], false);
}

impl Lapdm {
    /// A link on `sapi` with `n201` information octets per frame.
    #[must_use]
    pub fn new(sapi: u8, n201: u8) -> Lapdm {
        Lapdm {
            sapi,
            n201,
            ..Lapdm::default()
        }
    }

    const fn addr_cmd(&self) -> u8 {
        (self.sapi << 2) | 0x02 | 0x01
    }

    const fn addr_resp(&self) -> u8 {
        (self.sapi << 2) | 0x01
    }

    /// Nothing queued, outstanding or owed.
    #[must_use]
    pub const fn idle(&self) -> bool {
        self.txq_n == 0 && self.seg_len == 0 && !self.resp_ua && !self.owe_rr && !self.sabm_pending
    }

    /// Whether the link still has a frame to send: an answer, or a message until the peer has it or N200 is reached.
    #[must_use]
    pub const fn speaks(&self) -> bool {
        self.resp_ua || self.owe_rr || (self.est && self.txq_n != 0 && self.retries < N200)
    }

    fn reset_link(&mut self) {
        self.vs = 0;
        self.va = 0;
        self.vr = 0;
        self.txq_n = 0;
        self.cur_off = 0;
        self.seg_len = 0;
        self.t200 = 0;
        self.retries = 0;
        self.rx_len = 0;
        self.owe_rr = false;
        self.owe_f = false;
    }

    /// N(R) acknowledges every frame before it: with window 1, at most the outstanding frame.
    fn ack(&mut self, nr: u8) {
        if self.seg_len != 0 && nr == self.vs {
            self.cur_off = self.cur_off.wrapping_add(self.seg_len);
            self.seg_len = 0;
            self.t200 = 0;
            self.retries = 0;
            if self.txq_n != 0 && self.cur_off >= u32::from(self.txq_len[0]) {
                let n = self.txq_n as usize;
                self.txq.copy_within(1..n, 0);
                self.txq_len.copy_within(1..n, 0);
                self.txq_n -= 1;
                self.cur_off = 0;
            }
        }
        self.va = nr;
    }

    /// Takes a received frame `f` (address, control, length, information). An event's L3 message is copied to `l3`
    /// and its length returned with the event.
    pub fn rx(&mut self, f: &[u8], l3: &mut [u8; L3_MAX]) -> (LapdmEvent, usize) {
        let n = f.len();
        if n < 3 || f[0] & 0x01 == 0 {
            return (LapdmEvent::None, 0);
        }
        let c = f[1];
        let len = usize::from(f[2] >> 2);
        let more = f[2] & 0x02 != 0;
        let ilen = if len <= n - 3 { len } else { n - 3 };
        let info = &f[3..3 + ilen];
        let pf = c & 0x10 != 0;

        if c & 0x01 == 0 {
            // I frame
            if !self.est {
                self.resp_dm = true;
                self.owe_f = pf;
                return (LapdmEvent::None, 0);
            }
            self.ack(c >> 5);
            if pf {
                self.owe_f = true;
            }
            self.owe_rr = true;
            if (c >> 1) & 7 != self.vr {
                self.n_dup = self.n_dup.wrapping_add(1);
                return (LapdmEvent::None, 0);
            }
            self.vr = (self.vr.wrapping_add(1)) & 7;
            self.n_i_rx = self.n_i_rx.wrapping_add(1);
            let at = self.rx_len as usize;
            if at + ilen <= L3_MAX {
                self.rx[at..at + ilen].copy_from_slice(info);
                self.rx_len += ilen as u32;
            }
            if more {
                return (LapdmEvent::None, 0);
            }
            let got = self.rx_len as usize;
            l3[..got].copy_from_slice(&self.rx[..got]);
            self.rx_len = 0;
            return (LapdmEvent::DataInd, got);
        }
        if c & 0x03 == 0x01 {
            // S frame
            if !self.est {
                return (LapdmEvent::None, 0);
            }
            self.ack(c >> 5);
            if (c >> 2) & 3 == S_REJ && self.seg_len != 0 {
                self.t200 = T200_BLOCKS;
            }
            if pf {
                self.owe_rr = true;
                self.owe_f = true;
            }
            return (LapdmEvent::None, 0);
        }
        match c & 0xEF {
            U_SABM => {
                let known = usize::from(self.ua_info_len);
                if self.est && ilen == known && info == &self.ua_info[..known] {
                    self.resp_ua = true; // our UA was lost: repeat it
                    self.owe_f = pf;
                    return (LapdmEvent::None, 0);
                }
                self.reset_link();
                self.est = true;
                self.sabm_pending = false; // both asked: the link is up
                self.resp_ua = true;
                self.owe_f = pf;
                let keep = ilen.min(self.ua_info.len());
                self.ua_info_len = keep as u8;
                self.ua_info[..keep].copy_from_slice(&info[..keep]);
                l3[..ilen].copy_from_slice(info);
                (LapdmEvent::EstInd, ilen)
            }
            U_DISC => {
                let was = self.est;
                self.reset_link();
                self.est = false;
                self.resp_ua = true;
                self.ua_info_len = 0;
                self.owe_f = pf;
                (if was { LapdmEvent::RelInd } else { LapdmEvent::None }, 0)
            }
            U_UI => {
                l3[..ilen].copy_from_slice(info);
                if ilen != 0 {
                    (LapdmEvent::UnitInd, ilen)
                } else {
                    (LapdmEvent::None, 0)
                }
            }
            U_UA => {
                // the UA to our SABM
                if !self.sabm_pending {
                    return (LapdmEvent::None, 0);
                }
                self.reset_link();
                self.sabm_pending = false;
                self.est = true;
                self.ua_info_len = 0;
                (LapdmEvent::EstConf, 0)
            }
            U_DM => {
                if !self.sabm_pending {
                    return (LapdmEvent::None, 0);
                }
                self.sabm_pending = false;
                (LapdmEvent::RelInd, 0)
            }
            _ => (LapdmEvent::None, 0),
        }
    }

    /// Establishes the link from the network: a SABM in the next frame offered, repeated every T200 until the peer's
    /// UA (`EstConf`) or DM (`RelInd`), at most N200 times. False if already established.
    pub fn establish(&mut self) -> bool {
        if self.est {
            return false;
        }
        self.sabm_pending = true;
        self.sabm_t200 = T200_BLOCKS; // due in the next frame
        self.sabm_tries = 0;
        true
    }

    /// Queues an L3 message for acknowledged transfer. False if the queue is full, the link is not established or
    /// the message is empty or too long.
    pub fn send(&mut self, l3: &[u8]) -> bool {
        let n = l3.len();
        if !self.est || self.txq_n as usize >= TXQ || n == 0 || n > L3_MAX {
            return false;
        }
        let i = self.txq_n as usize;
        self.txq[i][..n].copy_from_slice(l3);
        self.txq_len[i] = n as u8;
        self.txq_n += 1;
        true
    }

    fn i_frame(&mut self, f: &mut [u8], ns: u8, p: bool) {
        let rem = u32::from(self.txq_len[0]).wrapping_sub(self.cur_off);
        let n201 = u32::from(self.n201);
        let seg = if rem > n201 { n201 } else { rem };
        let at = self.cur_off as usize;
        let ctl = (self.vr << 5) | if p { 0x10 } else { 0 } | (ns << 1);
        let addr = self.addr_cmd();
        // The segment is read at `cur_off` in the queue's flat view. It never leaves row 0; if it did, it would read
        // on into row 1.
        let flat = self.txq.as_flattened();
        frame(f, addr, ctl, &flat[at..at + seg as usize], rem > n201);
        self.seg_len = seg;
    }

    /// Builds the next downlink frame into `f` (padded 0x2B). False when there is nothing to send; the caller then
    /// sends a fill frame.
    pub fn tx(&mut self, f: &mut [u8]) -> bool {
        if self.resp_ua {
            let ctl = U_UA | if self.owe_f { 0x10 } else { 0 };
            let len = usize::from(self.ua_info_len);
            let info = self.ua_info;
            frame(f, self.addr_resp(), ctl, &info[..len], false);
            self.resp_ua = false;
            self.owe_f = false;
            return true;
        }
        if self.resp_dm {
            let ctl = U_DM | if self.owe_f { 0x10 } else { 0 };
            frame(f, self.addr_resp(), ctl, &[], false);
            self.resp_dm = false;
            self.owe_f = false;
            return true;
        }
        if self.sabm_pending {
            // The network's SABM, P = 1, repeated every T200 until the UA or N200.
            self.sabm_t200 = self.sabm_t200.wrapping_add(1);
            if self.sabm_t200 <= T200_BLOCKS {
                return false;
            }
            if self.sabm_tries >= N200 {
                self.sabm_pending = false;
                return false;
            }
            frame(f, self.addr_cmd(), U_SABM | 0x10, &[], false);
            self.sabm_t200 = 0;
            self.sabm_tries += 1;
            return true;
        }
        if self.est && self.seg_len != 0 {
            // Outstanding: wait T200, then resend it with P = 1.
            self.t200 = self.t200.wrapping_add(1);
            if self.t200 > T200_BLOCKS && self.retries < N200 {
                self.i_frame(f, (self.vs.wrapping_add(7)) & 7, true);
                self.t200 = 0;
                self.retries += 1;
                self.n_retx = self.n_retx.wrapping_add(1);
                self.owe_rr = false;
                return true;
            }
        } else if self.est && self.txq_n != 0 {
            self.i_frame(f, self.vs, false);
            self.vs = (self.vs.wrapping_add(1)) & 7;
            self.t200 = 0;
            self.n_i_tx = self.n_i_tx.wrapping_add(1);
            self.owe_rr = false; // the I frame carries N(R)
            return true;
        }
        if self.owe_rr {
            let ctl = (self.vr << 5) | if self.owe_f { 0x10 } else { 0 } | 0x01;
            frame(f, self.addr_resp(), ctl, &[], false);
            self.owe_rr = false;
            self.owe_f = false;
            return true;
        }
        false
    }

    /// Why a just-loaded link could not run (a count or index past its buffers); such a snapshot is refused. `None`
    /// if usable.
    #[must_use]
    pub fn unusable(&self) -> Option<&'static str> {
        if usize::from(self.n201) > 20 {
            Some("a LAPDm link's N201 is larger than a frame holds")
        } else if usize::from(self.ua_info_len) > self.ua_info.len() {
            Some("a LAPDm link's contention-resolution field is longer than its buffer")
        } else if self.txq_n as usize > TXQ {
            Some("a LAPDm link queues more messages than it holds")
        } else if self.txq_len.iter().any(|&l| usize::from(l) > L3_MAX) {
            Some("a LAPDm link queues a message longer than an L3 message")
        } else if self.cur_off > u32::from(self.txq_len[0]) {
            // cur_off stays 0 while nothing is queued (ack and reset_link zero it with the queue)
            Some("a LAPDm link has sent more of a message than it holds")
        } else if self.seg_len != 0 && self.txq_n == 0 {
            Some("a LAPDm link has a segment outstanding but no message queued")
        } else if self.seg_len > u32::from(self.n201) {
            Some("a LAPDm link's outstanding segment is longer than N201")
        } else if self.rx_len as usize > L3_MAX {
            Some("a LAPDm link reassembles more than an L3 message")
        } else {
            None
        }
    }
}

/// Every field in a fixed order, part of the `net` section's layout; on load, a link that could not run is refused
/// ([`Lapdm::unusable`]).
impl Visit for Lapdm {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("l->sapi");
        v.u8(&mut self.sapi);
        v.field("l->n201");
        v.u8(&mut self.n201);
        v.field("l->est");
        v.bool(&mut self.est);
        v.field("l->vs");
        v.u8(&mut self.vs);
        v.field("l->va");
        v.u8(&mut self.va);
        v.field("l->vr");
        v.u8(&mut self.vr);
        v.field("l->resp_ua");
        v.bool(&mut self.resp_ua);
        v.field("l->resp_dm");
        v.bool(&mut self.resp_dm);
        v.field("l->owe_rr");
        v.bool(&mut self.owe_rr);
        v.field("l->owe_f");
        v.bool(&mut self.owe_f);
        v.field("l->sabm_pending");
        v.bool(&mut self.sabm_pending);
        v.field("l->sabm_t200");
        v.u32(&mut self.sabm_t200);
        v.field("l->sabm_tries");
        v.u32(&mut self.sabm_tries);
        v.field("l->ua_info");
        v.bytes(&mut self.ua_info);
        v.field("l->ua_info_len");
        v.u8(&mut self.ua_info_len);
        v.field("l->txq");
        v.bytes(self.txq.as_flattened_mut());
        v.field("l->txq_len");
        v.bytes(&mut self.txq_len);
        v.field("l->txq_n");
        v.u32(&mut self.txq_n);
        v.field("l->cur_off");
        v.u32(&mut self.cur_off);
        v.field("l->seg_len");
        v.u32(&mut self.seg_len);
        v.field("l->t200");
        v.u32(&mut self.t200);
        v.field("l->retries");
        v.u32(&mut self.retries);
        v.field("l->rx");
        v.bytes(&mut self.rx);
        v.field("l->rx_len");
        v.u32(&mut self.rx_len);
        v.field("l->n_i_rx");
        v.u32(&mut self.n_i_rx);
        v.field("l->n_i_tx");
        v.u32(&mut self.n_i_tx);
        v.field("l->n_dup");
        v.u32(&mut self.n_dup);
        v.field("l->n_retx");
        v.u32(&mut self.n_retx);
        if v.loading()
            && v.ok()
            && let Some(why) = self.unusable()
        {
            let why = alloc::format!("section {}: {why}", v.section());
            v.fail(ResultCode::ErrFormat, why);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Segmentation and acknowledged transfer: after the mobile's SABM, a 45-octet message is sent in three I frames,
    /// each waiting for its RR; a repeated I frame is acknowledged again and delivered once.
    #[test]
    fn lapdm_segmentation() {
        let mut l = Lapdm::new(0, 20);
        let mut f = [0u8; 23];
        let mut l3 = [0u8; L3_MAX];
        let sabm = [0x01u8, 0x3F, 0x01];
        assert_eq!(l.rx(&sabm, &mut l3).0, LapdmEvent::EstInd);
        assert!(l.tx(&mut f)); // the UA
        let mut big = [0u8; 45];
        for (i, b) in big.iter_mut().enumerate() {
            *b = i as u8;
        }
        assert!(l.send(&big));
        // 20 + 20 + 5 octets, M set on the first two; each waits for its RR.
        for seg in 0..3u8 {
            assert!(l.tx(&mut f));
            assert_eq!((f[1] >> 1) & 7, seg);
            assert_eq!(f[2] >> 2, if seg < 2 { 20 } else { 5 });
            assert_eq!((f[2] >> 1) & 1, u8::from(seg < 2));
            assert_eq!(f[3], seg * 20);
            let rr = [0x03u8, (((seg + 1) & 7) << 5) | 0x01, 0x01];
            assert_eq!(l.rx(&rr, &mut l3).0, LapdmEvent::None);
        }
        assert!(l.idle());
        let i0 = [0x01u8, 0x00, 0x09, 0x05, 0x14];
        assert_eq!(l.rx(&i0, &mut l3).0, LapdmEvent::DataInd);
        assert_eq!(l.rx(&i0, &mut l3).0, LapdmEvent::None);
        assert_eq!(l.n_dup, 1);
        assert!(l.tx(&mut f));
        assert_eq!(f[1], (1 << 5) | 0x01); // RR, N(R) = 1
    }

    #[test]
    fn the_networks_sabm_repeats_on_t200_then_gives_up() {
        let mut l = Lapdm::new(3, 20);
        let mut f = [0u8; 23];
        assert!(l.establish());
        let mut sent = 0;
        for _ in 0..40 {
            if l.tx(&mut f) {
                assert_eq!(f[..3], [0x0F, 0x3F, 0x01]);
                sent += 1;
            }
        }
        assert_eq!(sent, 5, "N200 SABMs, then nothing");
        assert!(!l.sabm_pending);
    }

    #[test]
    fn a_load_refuses_what_would_overrun() {
        let mut l = Lapdm::new(0, 20);
        l.txq_n = 9;
        let bytes = ngfxe_emu_state::save("t", &mut l).unwrap();
        assert_eq!(
            bytes.len(),
            2 + 1 + 3 + 5 + 8 + 20 + 1 + 2008 + 8 + 20 + 251 + 4 + 16,
            "the fields' sizes"
        );
        let mut t = Lapdm::new(0, 20);
        let e = ngfxe_emu_state::load("t", &mut t, &bytes).unwrap_err();
        assert!(e.why.contains("queues more messages"), "{}", e.why);
        let mut ok = Lapdm::new(3, 20);
        ok.establish();
        let bytes = ngfxe_emu_state::save("t", &mut ok).unwrap();
        let mut back = Lapdm::default();
        ngfxe_emu_state::load("t", &mut back, &bytes).unwrap();
        assert_eq!(back, ok);
    }
}
