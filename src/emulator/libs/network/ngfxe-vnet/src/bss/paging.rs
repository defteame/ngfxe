// SPDX-License-Identifier: MPL-2.0

//! Paging: the Paging Request Type 1 blocks (the fill, one IMSI), an IMSI's paging group, the page for a call or for
//! what the service centre holds (`smsc.rs`), and the host's call to the phone.

use ngfxe_bytes::cnum;

use super::*;

/// Paging Request Type 1 with no identity (44.018 §9.1.22): the fill a CCCH block carries when nobody is paged.
pub(super) fn paging_fill(out: &mut L2Block) {
    const M: [u8; 5] = [PD_RR, rr::PAGING_REQUEST_1, 0x00, 0x01, 0xF0];
    b4(out, &M, 5);
}

/// Paging Request Type 1 for one IMSI: normal paging, any channel needed.
pub(super) fn paging_imsi(imsi: &[u8], out: &mut L2Block) {
    let mut m = [0u8; 12];
    m[0] = PD_RR;
    m[1] = rr::PAGING_REQUEST_1;
    m[2] = 0x00; // channel needed: any | page mode: normal
    let k = ie::mi_imsi(imsi, &mut m[4..]);
    m[3] = k as u8;
    b4(out, &m[..4 + k as usize], 4 + k);
}

/// 45.002 §6.5.2: an IMSI's paging group is (IMSI mod 1000) mod N, N the paging blocks of a whole paging cycle (one
/// CCCH); it is block `BS_AG_BLKS_RES + group mod (N / BS_PA_MFRMS)` of the multiframes with (FN div 51) mod
/// `BS_PA_MFRMS` = group div (N / `BS_PA_MFRMS`). The MS computes it to listen, the network to page.
pub(crate) fn is_paging_block(imsi: &[u8], fn_: u32, blk: u8) -> bool {
    let len = imsi.len();
    if len < 3 {
        return false;
    }
    // the C library's `atoi` of the last three characters (`strtol` base 10; three cannot overflow): their value where
    // all are digits
    let mod1000 = cnum::strtol(&imsi[len - 3..], 10).0 as u32;
    let per_mf = CELL_CCCH_BLOCKS - CELL_AG_BLKS;
    let group = mod1000 % (per_mf * CELL_PA_MFRMS);
    u32::from(blk) == CELL_AG_BLKS + group % per_mf && (fn_ / 51) % CELL_PA_MFRMS == group / per_mf
}

impl Vnet {
    /// Pages the subscriber if the network holds a call, messages or the time for it and it is registered and not on a
    /// channel. There it needs no page: the call is set up on the connection it has, a message goes beside its call,
    /// and the time before the channel's release.
    pub(crate) fn page(&mut self, fx: &mut Effects) {
        let held = self.sms_due() || self.services_due() || self.time_pages() || self.call.state == CallState::MtPaging;
        if !held || !self.sub.registered {
            return;
        }
        let me = cstr(&self.sub.imsi);
        let on = |d: &Dedicated| d.active && d.has_imsi && cstr(&d.imsi) == me;
        if let Some(di) = self.ded.iter().position(on) {
            if !self.call_joins(fx, di) {
                self.text_beside_call(fx);
            }
            return;
        }
        self.page_left = self.page_tries();
        vlog!(self, fx, "VNET paging IMSI {}", CStr(&self.sub.imsi));
    }

    /// The paging occasions of a page begun now: a call's, or a message's.
    fn page_tries(&self) -> u32 {
        if self.call.state == CallState::MtPaging {
            CALL_PAGE_TRIES
        } else {
            PAGE_TRIES
        }
    }

    /// A call for the subscriber from `from`: paged, set up, rings, or as the subscriber's services have it
    /// (`second.rs`). False if a call is already in progress (without those services) or `from` is not a number.
    pub fn call_to_ms(&mut self, fx: &mut Effects, from: &[u8]) -> bool {
        let from = cstr(from);
        let mut probe = [0u8; 16];
        if (self.call.state != CallState::Null && self.services.is_none())
            || from.len() >= self.call.peer.len()
            || ngfxe_gsm::sms::tp_addr(from, &mut probe) == 0
        {
            return false;
        }
        if self.services_take(fx, from) {
            return true;
        }
        self.call = Call {
            mt: true,
            state: CallState::MtPaging,
            ..Call::NONE
        };
        ie::strcpy(&mut self.call.peer, from);
        vout!(self, fx, "NET  call for the phone from {}", CStr(from));
        if !self.sub.registered {
            vout!(self, fx, "NET  the phone is not registered: call failed");
            self.call.state = CallState::Null;
            return true;
        }
        if self.page_left == 0 {
            self.page(fx);
        } else {
            self.page_left = self.page_tries(); // a message's page goes on as the call's
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atoi_reads_space_sign_and_digits() {
        let atoi = |s: &[u8]| cnum::strtol(s, 10).0;
        assert_eq!(atoi(b"789"), 789);
        assert_eq!(atoi(b"1:5"), 1);
        assert_eq!(atoi(b"?89"), 0);
        assert_eq!(atoi(b" -12"), -12);
        assert_eq!(atoi(b"\t+7"), 7);
        assert_eq!(atoi(b"- 7"), 0);
    }

    #[test]
    fn the_paging_group_is_45_002s() {
        // IMSI ...789: 789 mod 16 = 5 -> block 1 + 5 of even multiframes
        assert!(is_paging_block(b"001010123456789", 51 * 42 + 36, 6));
        assert!(!is_paging_block(b"001010123456789", 51 * 41 + 36, 6));
        assert!(!is_paging_block(b"89", 0, 0));
    }
}
