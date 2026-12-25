// SPDX-License-Identifier: MPL-2.0

//! The built-in test card.
//!
//! It holds the files both RH-20 builds read at boot \[C\]: the MF 3F00 with ICCID, and DF_TELECOM 7F10 and DF_GSM
//! 7F20 with their EFs ([`MiniSim::new`]). With it the phone's SIM server reports "ready" after ~121 APDUs.
//!
//! The identity is a test identity, not subscriber data: IMSI 001-01-0123456789 on the ITU test network 001/01, ICCID
//! 98 10 10 …, service provider name "ngfxe". CHV1 (the PIN) is disabled unless one is given, as in Nokia's reference
//! SIM image. RUN GSM ALGORITHM answers a fixed SRES/Kc (twelve `5A`). Updates live in the pool, which is state; a kept
//! phone also keeps what a person put on the card between its sessions ([`MiniSim::kept`], [`MiniSim::lay`]).
//! Anything not class A0 answers `6E 00`, so the phone sees a plain GSM SIM (it probes `00 70` after init).

use alloc::vec;
use alloc::vec::Vec;

use ngfxe_card::sim::{self, File};
use ngfxe_emu_core::{Fidelity, ResultCode, Rung};
use ngfxe_emu_state::{Visit, Visitor};

use crate::card::{ApduBackend, CMD_MAX, DATA_MAX};

/// Files the card can hold.
pub const MINISIM_FILES: usize = 32;
/// Every EF's bytes, back to back, on a card with a phone book of [`NAMES`].
pub const MINISIM_POOL: usize = 3200;
/// The names a card's phone book holds unless a board asks for another ([`MiniSim::with_names`]).
pub const NAMES: u16 = 10;
/// The most names a phone book can hold: a record's number is a byte, and FF is reserved (GSM 11.11 §9.2.5).
const NAMES_MOST: u16 = 254;
/// A name's record: 14 bytes of name, then the number (GSM 11.11 §10.5.1).
const NAME_LEN: u8 = 28;
/// The `sim.minisim` section's version.
pub const STATE_VERSION: u32 = 1;

/// Whether `kept` reads as a kept card ([`MiniSim::kept`]'s), whatever of it a card takes.
///
/// # Errors
///
/// What it is not: another file, one of a later ngfxe's, or one cut short.
pub fn kept_reads(kept: &[u8]) -> Result<(), &'static str> {
    sim::files(kept)?.try_for_each(|f| f.map(|_| ()))
}

/// The files a kept card holds, as (parent, id): what a person or the phone's own settings put on it. The network's
/// files (the location, the keys, the forbidden networks) are left out: the virtual network starts anew with the
/// phone, and so does what it told the card. The card's facts (its identity, its services) are the build's.
const KEPT_FILES: [(u16, u16); 8] = [
    sim::CONTACTS,
    (0x7F10, 0x6F40), // the own numbers
    sim::MESSAGES,
    (0x7F10, 0x6F42), // the message settings
    (0x7F10, 0x6F43), // the message status
    (0x7F20, 0x6F05), // the language
    (0x7F20, 0x6F30), // the preferred networks
    (0x7F20, 0x6F45), // the cell broadcast topics
];
/// The built-in card's section leaf (`sim.minisim` on the UPP node, a flat name its format keeps).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("sim.minisim", STATE_VERSION);

/// One file of the card. Its fields are build facts.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct MiniSimFile {
    /// The file id.
    pub fid: u16,
    /// The parent DF's id (0 for the MF).
    pub parent: u16,
    /// 1 MF, 2 DF, 4 EF.
    pub typ: u8,
    /// 0 transparent, 1 linear fixed, 3 cyclic.
    pub structure: u8,
    /// A record's length (records only).
    pub reclen: u8,
    /// The EF's size in bytes.
    pub size: u16,
    /// Where the EF's data starts in the pool.
    pub pool_off: u16,
}

/// The built-in card. Its state is the `sim.minisim` section: the file table and the pool's size as build facts, the
/// pool (what UPDATE commands changed), the selection, the pending GET RESPONSE (the whole 64-byte buffer, stale tail
/// included), the last record, CHV1 and the counter.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct MiniSim {
    f: [MiniSimFile; MINISIM_FILES],
    nf: u32,
    pool: Vec<u8>,
    pool_used: u32,
    cur_df: i32,
    cur_ef: i32,
    resp: [u8; 64],
    resp_n: u32,
    last_rec: i32,
    chv1_enabled: bool,
    pin1: [u8; 8],
    n_unsupported: u64,
}

// The card's files.
const ICCID: [u8; 10] = [0x98, 0x10, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10];
/// IMSI 001 01 0123456789: MCC 001 / MNC 01 is the ITU test network.
const IMSI: [u8; 9] = [0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98];
/// Normal operation, a 2-digit MNC.
const AD: [u8; 4] = [0x00, 0x00, 0x00, 0x02];
/// Phase 2.
const PHASE: [u8; 1] = [0x02];
const SST: [u8; 5] = [0xCF, 0x30, 0xC3, 0x00, 0x03];
/// English.
const LP: [u8; 4] = [0x01, 0xFF, 0xFF, 0xFF];
/// 112, 999.
const ECC: [u8; 6] = [0x11, 0xF2, 0xFF, 0x99, 0xF9, 0xFF];
/// A 60-minute search.
const HPLMN: [u8; 1] = [0x0A];
const ACC: [u8; 2] = [0x00, 0x01];
const LOCI: [u8; 11] = [0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0xF1, 0x10, 0xFF, 0xFE, 0x00, 0x01];
const KC: [u8; 9] = [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x07];
const SPN: [u8; 17] = [
    0x00, b'n', b'g', b'f', b'x', b'e', 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
];
const SMSS: [u8; 2] = [0xFF, 0xFF];
/// EF_SMSP (GSM 11.11 §10.5.6), one parameter set as an operator provisions it \[S\]: no alpha tag; indicators `E1`
/// (service centre, PID, DCS and validity present); the test network's service centre +1 555 0100 as an RP address,
/// a made-up number in the style of NANP's fictional 555-01xx range, with no area code; PID 0, DCS 0; relative
/// validity 24 h.
const SMSP: [u8; 40] = [
    0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xE1, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
    0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x05, 0x91, 0x51, 0x55, 0x10, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00,
    0x00, 0xA7,
];

impl MiniSim {
    /// The model's fidelity; its known-limitations row is `ngfxe-part-sim::minisim`.
    pub const FIDELITY: Fidelity = Fidelity {
        device: "minisim",
        rung: Rung::L1,
        target: Rung::L1,
    };

    fn empty(pool: usize) -> MiniSim {
        MiniSim {
            f: [MiniSimFile::default(); MINISIM_FILES],
            nf: 0,
            pool: vec![0; pool],
            pool_used: 0,
            cur_df: 0,
            cur_ef: 0,
            resp: [0; 64],
            resp_n: 0,
            last_rec: 0,
            chv1_enabled: false,
            pin1: [0; 8],
            n_unsupported: 0,
        }
    }

    /// Adds a file and, for an EF, its bytes: `fill`, then `init` over them. `None` when the table or the pool is full.
    #[allow(clippy::too_many_arguments, reason = "a file's facts, one argument each")]
    fn add(
        &mut self,
        fid: u16,
        parent: u16,
        typ: u8,
        structure: u8,
        reclen: u8,
        size: u16,
        init: &[u8],
        fill: u8,
    ) -> Option<usize> {
        if self.nf as usize >= MINISIM_FILES || self.pool_used as usize + usize::from(size) > self.pool.len() {
            return None;
        }
        let i = self.nf as usize;
        let off = self.pool_used as u16;
        self.f[i] = MiniSimFile {
            fid,
            parent,
            typ,
            structure,
            reclen,
            size,
            pool_off: off,
        };
        if typ == 4 {
            let at = usize::from(off);
            let data = &mut self.pool[at..at + usize::from(size)];
            data.fill(fill);
            let n = init.len().min(usize::from(size));
            data[..n].copy_from_slice(&init[..n]);
            self.pool_used += u32::from(size);
        }
        self.nf += 1;
        Some(i)
    }

    /// The card with a phone book of [`NAMES`].
    ///
    /// # Errors
    ///
    /// [`MiniSim::with_names`]'s.
    pub fn new(pin: Option<&[u8]>) -> Result<MiniSim, ResultCode> {
        MiniSim::with_names(pin, NAMES)
    }

    /// The card, its phone book of `names` records: its files, the MF selected, CHV1 disabled unless `pin` gives one (up
    /// to 8 ASCII digits, read as a NUL-terminated string: the bytes before the first NUL; empty means none).
    ///
    /// # Errors
    ///
    /// `ERR_INVAL` for a PIN longer than 8 bytes, and for a phone book of fewer than [`NAMES`] or more than 254 records;
    /// `ERR_NOMEM` if the files outgrew the pool (they do not).
    pub fn with_names(pin: Option<&[u8]>, names: u16) -> Result<MiniSim, ResultCode> {
        if !(NAMES..=NAMES_MOST).contains(&names) {
            return Err(ResultCode::ErrInval);
        }
        let book = names * u16::from(NAME_LEN);
        let mut m = MiniSim::empty(MINISIM_POOL + usize::from(book - NAMES * u16::from(NAME_LEN)));
        let mut ok = true;
        let mf = m.add(0x3F00, 0x0000, 1, 0, 0, 0, &[], 0);
        ok &= mf.is_some();
        ok &= m.add(0x2FE2, 0x3F00, 4, 0, 0, 10, &ICCID, 0xFF).is_some();
        ok &= m.add(0x7F10, 0x3F00, 2, 0, 0, 0, &[], 0).is_some();
        ok &= m.add(0x7F20, 0x3F00, 2, 0, 0, 0, &[], 0).is_some();
        ok &= m.add(0x6F3A, 0x7F10, 4, 1, NAME_LEN, book, &[], 0xFF).is_some(); // the phone book
        ok &= m.add(0x6F40, 0x7F10, 4, 1, 28, 28, &[], 0xFF).is_some(); // MSISDN
        let sms = m.add(0x6F3C, 0x7F10, 4, 1, 176, 176 * 10, &[], 0xFF);
        ok &= sms.is_some();
        if let Some(i) = sms {
            let at = usize::from(m.f[i].pool_off);
            for r in 0..10 {
                m.pool[at + r * 176] = 0x00; // free
            }
        }
        ok &= m.add(0x6F42, 0x7F10, 4, 1, 40, 40, &SMSP, 0xFF).is_some(); // SMSP
        ok &= m.add(0x6F43, 0x7F10, 4, 0, 0, 2, &SMSS, 0xFF).is_some(); // SMSS
        ok &= m.add(0x6F05, 0x7F20, 4, 0, 0, 4, &LP, 0xFF).is_some();
        ok &= m.add(0x6F07, 0x7F20, 4, 0, 0, 9, &IMSI, 0xFF).is_some();
        ok &= m.add(0x6F20, 0x7F20, 4, 0, 0, 9, &KC, 0xFF).is_some();
        ok &= m.add(0x6F30, 0x7F20, 4, 0, 0, 24, &[], 0xFF).is_some(); // PLMNsel
        ok &= m.add(0x6F31, 0x7F20, 4, 0, 0, 1, &HPLMN, 0xFF).is_some();
        ok &= m.add(0x6F38, 0x7F20, 4, 0, 0, 5, &SST, 0xFF).is_some();
        ok &= m.add(0x6F45, 0x7F20, 4, 0, 0, 10, &[], 0xFF).is_some(); // CBMI
        ok &= m.add(0x6F46, 0x7F20, 4, 0, 0, 17, &SPN, 0xFF).is_some();
        ok &= m.add(0x6F48, 0x7F20, 4, 0, 0, 10, &[], 0xFF).is_some(); // CBMID
        ok &= m.add(0x6F52, 0x7F20, 4, 0, 0, 9, &KC, 0xFF).is_some(); // KcGPRS
        ok &= m.add(0x6F53, 0x7F20, 4, 0, 0, 14, &[], 0xFF).is_some(); // LOCIGPRS
        ok &= m.add(0x6F74, 0x7F20, 4, 0, 0, 16, &[], 0x00).is_some(); // BCCH
        ok &= m.add(0x6F78, 0x7F20, 4, 0, 0, 2, &ACC, 0xFF).is_some();
        ok &= m.add(0x6F7B, 0x7F20, 4, 0, 0, 12, &[], 0xFF).is_some(); // FPLMN
        ok &= m.add(0x6F7E, 0x7F20, 4, 0, 0, 11, &LOCI, 0xFF).is_some();
        ok &= m.add(0x6FAD, 0x7F20, 4, 0, 0, 4, &AD, 0xFF).is_some();
        ok &= m.add(0x6FAE, 0x7F20, 4, 0, 0, 1, &PHASE, 0xFF).is_some();
        ok &= m.add(0x6FB7, 0x7F20, 4, 0, 0, 6, &ECC, 0xFF).is_some();
        if !ok {
            return Err(ResultCode::ErrNomem); // the tables above outgrew the pool
        }
        m.cur_df = mf.map_or(-1, |i| i as i32);
        m.cur_ef = -1;
        m.pin1 = [0xFF; 8];
        let pin = pin.map(|p| p.split(|&b| b == 0).next().unwrap_or(&[]));
        if let Some(p) = pin.filter(|p| !p.is_empty()) {
            if p.len() > m.pin1.len() {
                return Err(ResultCode::ErrInval);
            }
            m.pin1[..p.len()].copy_from_slice(p);
            m.chv1_enabled = true;
        }
        Ok(m)
    }

    fn find(&self, fid: u16, parent: u16) -> i32 {
        for i in 0..self.nf as usize {
            if self.f[i].fid == fid && (parent == 0xFFFF || self.f[i].parent == parent) {
                return i as i32;
            }
        }
        -1
    }

    fn data_start(&self, i: i32) -> usize {
        usize::from(self.f[i as usize].pool_off)
    }

    /// GSM 11.11 §9.2.1: the response to SELECT of an MF or DF, 22 bytes over `r` (the rest of `r` untouched).
    fn df_resp(&self, i: i32, r: &mut [u8]) -> u32 {
        let f = self.f[i as usize];
        let (mut ndf, mut nef) = (0u8, 0u8);
        for k in 0..self.nf as usize {
            if self.f[k].parent == f.fid && k as i32 != i {
                if self.f[k].typ == 2 {
                    ndf = ndf.wrapping_add(1);
                } else if self.f[k].typ == 4 {
                    nef = nef.wrapping_add(1);
                }
            }
        }
        r[..22].fill(0);
        r[2] = 0x10; // free memory
        r[4] = (f.fid >> 8) as u8;
        r[5] = f.fid as u8;
        r[6] = f.typ;
        r[12] = 9; // GSM-specific data length
        // File characteristics: b8 = CHV1 disabled; class 3 (1.8 V) supported; clock stop allowed, low preferred.
        r[13] = (if self.chv1_enabled { 0x00 } else { 0x80 }) | 0x30 | 0x08 | 0x01;
        r[14] = ndf;
        r[15] = nef;
        r[16] = 4; // CHVs, UNBLOCK CHVs, admin
        r[18] = 0x83; // 3 tries left
        r[19] = 0x8A;
        r[20] = 0x83;
        r[21] = 0x8A;
        22
    }

    /// GSM 11.11 §9.2.1: the response to SELECT of an EF, 15 bytes over `r`, with the record length GET RESPONSE must
    /// carry (never 0).
    fn ef_resp(&self, i: i32, r: &mut [u8]) -> u32 {
        let f = self.f[i as usize];
        r[..15].fill(0);
        r[2] = (f.size >> 8) as u8;
        r[3] = f.size as u8;
        r[4] = (f.fid >> 8) as u8;
        r[5] = f.fid as u8;
        r[6] = 4;
        r[8] = 0x14; // access: read CHV1, update ADM
        r[9] = 0x00;
        r[10] = 0x44;
        r[11] = 0x01; // not invalidated
        r[12] = 2;
        r[13] = f.structure;
        r[14] = f.reclen;
        15
    }

    /// Whether CHV1 is enabled.
    #[must_use]
    pub const fn chv1_enabled(&self) -> bool {
        self.chv1_enabled
    }

    /// Commands of the GSM class the card does not know.
    #[must_use]
    pub const fn n_unsupported(&self) -> u64 {
        self.n_unsupported
    }

    /// The selected DF and EF (indices into the file table; the EF −1 when none).
    #[must_use]
    pub const fn selection(&self) -> (i32, i32) {
        (self.cur_df, self.cur_ef)
    }

    /// The file table's live entries.
    #[must_use]
    pub fn files(&self) -> &[MiniSimFile] {
        &self.f[..(self.nf as usize).min(MINISIM_FILES)]
    }

    /// The pool: every EF's bytes.
    #[must_use]
    pub fn pool(&self) -> &[u8] {
        &self.pool
    }

    /// What a kept phone keeps of its card between sessions (`KEPT_FILES`), as its file ([`ngfxe_card::sim`]).
    /// [`MiniSim::lay`] puts it back.
    #[must_use]
    pub fn kept(&self) -> Vec<u8> {
        let mut out = Vec::from(sim::HEAD);
        for (parent, fid) in KEPT_FILES {
            let i = self.find(fid, parent);
            if i < 0 {
                continue;
            }
            let f = self.f[i as usize];
            for n in [f.parent, f.fid, f.size] {
                out.extend_from_slice(&n.to_be_bytes());
            }
            out.push(f.reclen);
            let at = self.data_start(i);
            out.extend_from_slice(&self.pool[at..at + usize::from(f.size)]);
        }
        out
    }

    /// Lays what [`MiniSim::kept`] gave back onto a card just made. A file this card does not keep, or one whose records
    /// have another length here, stays as made; of a file of another size, as much as fits is laid.
    ///
    /// # Errors
    ///
    /// Bytes that are not a kept card, or one cut short; the card is then as it was.
    pub fn lay(&mut self, kept: &[u8]) -> Result<(), &'static str> {
        let mut pool = self.pool.clone();
        for f in sim::files(kept)? {
            let File { id, record, bytes } = f?;
            let i = self.find(id.1, id.0);
            if !KEPT_FILES.contains(&id) || i < 0 || self.f[i as usize].reclen != record {
                continue;
            }
            let at = self.data_start(i);
            let size = usize::from(self.f[i as usize].size);
            let n = bytes.len().min(size);
            pool[at..at + n].copy_from_slice(&bytes[..n]);
        }
        self.pool = pool;
        Ok(())
    }
}

impl ApduBackend for MiniSim {
    /// One command, answered as GSM 11.11 states.
    fn apdu(&mut self, cmd: &[u8; CMD_MAX], n: usize, rsp: &mut [u8; DATA_MAX]) -> (u16, usize) {
        let (cla, ins, p1, p2, p3) = (cmd[0], cmd[1], cmd[2], cmd[3], cmd[4]);
        let d = &cmd[5..];
        if cla != 0xA0 {
            return (0x6E00, 0); // not a GSM SIM command
        }
        match ins {
            0xA4 => {
                // SELECT
                if n < 7 {
                    return (0x6700, 0);
                }
                let fid = (u16::from(d[0]) << 8) | u16::from(d[1]);
                let cur = self.f[self.cur_df as usize];
                let mut i = -1;
                if fid == 0x3F00 {
                    i = self.find(0x3F00, 0xFFFF);
                }
                if i < 0 {
                    i = self.find(fid, cur.fid); // child
                }
                if i < 0 && cur.parent != 0 {
                    i = self.find(fid, cur.parent); // sibling
                }
                if i < 0 && fid == cur.parent {
                    i = self.find(fid, 0xFFFF);
                }
                if i < 0 {
                    i = self.find(fid, 0x3F00); // under MF
                }
                if i < 0 {
                    return (0x9404, 0);
                }
                let mut resp = self.resp;
                if self.f[i as usize].typ == 4 {
                    self.cur_ef = i;
                    self.resp_n = self.ef_resp(i, &mut resp);
                } else {
                    self.cur_df = i;
                    self.cur_ef = -1;
                    self.resp_n = self.df_resp(i, &mut resp);
                }
                self.resp = resp;
                (0x9F00 | self.resp_n as u16, 0)
            }
            0xC0 => {
                // GET RESPONSE
                if self.resp_n == 0 || u32::from(p3) > self.resp_n {
                    return (0x6700 | self.resp_n as u16, 0);
                }
                let k = usize::from(p3);
                rsp[..k].copy_from_slice(&self.resp[..k]);
                (0x9000, k)
            }
            0xF2 => {
                // STATUS: the current DF
                let mut r = [0u8; 32];
                let rn = self.df_resp(self.cur_df, &mut r);
                let k = if p3 != 0 { u32::from(p3).min(rn) } else { rn } as usize;
                rsp[..k].copy_from_slice(&r[..k]);
                for z in rsp.iter_mut().take(usize::from(p3)).skip(k) {
                    *z = 0;
                }
                (0x9000, if p3 != 0 { usize::from(p3) } else { k })
            }
            0xB0 => {
                // READ BINARY
                if self.cur_ef < 0 {
                    return (0x9400, 0);
                }
                let f = self.f[self.cur_ef as usize];
                if f.structure != 0 {
                    return (0x9408, 0);
                }
                let off = (u32::from(p1) << 8) | u32::from(p2);
                let len = if p3 != 0 { u32::from(p3) } else { 256 };
                if off + len > u32::from(f.size) {
                    return (0x9402, 0);
                }
                let at = self.data_start(self.cur_ef) + off as usize;
                rsp[..len as usize].copy_from_slice(&self.pool[at..at + len as usize]);
                (0x9000, len as usize)
            }
            0xB2 => {
                // READ RECORD
                if self.cur_ef < 0 {
                    return (0x9400, 0);
                }
                let f = self.f[self.cur_ef as usize];
                if f.structure == 0 || f.reclen == 0 {
                    return (0x9408, 0);
                }
                let nrec = i32::from(f.size / u16::from(f.reclen));
                let mut rec = self.last_rec;
                if p2 == 0x04 {
                    rec = i32::from(p1); // absolute
                } else if p2 == 0x02 {
                    rec = rec.wrapping_add(1); // next
                } else if p2 == 0x03 {
                    rec = rec.wrapping_sub(1); // previous
                }
                if rec < 1 || rec > nrec {
                    return (0x9402, 0);
                }
                self.last_rec = rec;
                let len = usize::from(f.reclen);
                let at = self.data_start(self.cur_ef) + (rec as usize - 1) * len;
                rsp[..len].copy_from_slice(&self.pool[at..at + len]);
                (0x9000, len)
            }
            0xD6 => {
                // UPDATE BINARY
                if self.cur_ef < 0 {
                    return (0x9400, 0);
                }
                let f = self.f[self.cur_ef as usize];
                let off = (u32::from(p1) << 8) | u32::from(p2);
                if off + u32::from(p3) > u32::from(f.size) {
                    return (0x9402, 0);
                }
                let at = self.data_start(self.cur_ef) + off as usize;
                let k = usize::from(p3);
                self.pool[at..at + k].copy_from_slice(&d[..k]);
                (0x9000, 0)
            }
            0xDC => {
                // UPDATE RECORD
                if self.cur_ef < 0 {
                    return (0x9400, 0);
                }
                let f = self.f[self.cur_ef as usize];
                if f.reclen == 0 {
                    return (0x9408, 0);
                }
                let nrec = i32::from(f.size / u16::from(f.reclen));
                let rec = if p2 == 0x04 { i32::from(p1) } else { self.last_rec };
                if rec < 1 || rec > nrec {
                    return (0x9402, 0);
                }
                let at = self.data_start(self.cur_ef) + (rec as usize - 1) * usize::from(f.reclen);
                let k = usize::from(p3.min(f.reclen));
                self.pool[at..at + k].copy_from_slice(&d[..k]);
                (0x9000, 0)
            }
            0x20 => {
                // VERIFY CHV
                if p3 != 8 {
                    return (0x6700, 0);
                }
                if p2 == 1 && d[..8] != self.pin1 {
                    return (0x9804, 0);
                }
                (0x9000, 0)
            }
            0x88 => {
                // RUN GSM ALGORITHM: SRES (4) + Kc (8), fixed
                self.resp[..12].fill(0x5A);
                self.resp_n = 12;
                (0x9F0C, 0)
            }
            0x04 | 0x44 | 0xFA | 0x10 | 0x26 | 0x28 | 0x24 | 0x2C | 0x32 | 0xA2 => (0x9000, 0), // no effect
            0x12 | 0xC2 | 0x14 => (0x6F00, 0),                                                  // no SIM Toolkit
            _ => {
                self.n_unsupported = self.n_unsupported.wrapping_add(1);
                (0x6D00, 0)
            }
        }
    }

    /// The MF selected, no EF, no pending response, no last record.
    fn reset(&mut self) {
        self.cur_df = self.find(0x3F00, 0xFFFF);
        self.cur_ef = -1;
        self.resp_n = 0;
        self.last_rec = 0;
    }
}

/// The `sim.minisim` section, field by field. The selection and the pending response's length are stored only once they
/// are known to fit the table and the buffer: else the card would index outside its arrays.
impl Visit for MiniSim {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("m->nf");
        v.fact(u64::from(self.nf), "the card's number of files");
        let nf = (self.nf as usize).min(MINISIM_FILES);
        for f in &self.f[..nf] {
            v.field("f->fid");
            v.fact(u64::from(f.fid), "a file's id");
            v.field("f->parent");
            v.fact(u64::from(f.parent), "a file's parent");
            v.field("f->type");
            v.fact(u64::from(f.typ), "a file's type");
            v.field("f->structure");
            v.fact(u64::from(f.structure), "a file's structure");
            v.field("f->reclen");
            v.fact(u64::from(f.reclen), "a file's record length");
            v.field("f->size");
            v.fact(u64::from(f.size), "a file's size");
            v.field("f->pool_off");
            v.fact(u64::from(f.pool_off), "a file's place in the pool");
        }
        v.field("m->pool");
        v.bytes(&mut self.pool);
        v.field("m->pool_used");
        v.fact(u64::from(self.pool_used), "the card's pool");
        let (mut df, mut ef) = (self.cur_df, self.cur_ef);
        v.field("m->cur_df");
        v.int(&mut df);
        v.field("m->cur_ef");
        v.int(&mut ef);
        if v.loading() && v.ok() && (df < 0 || df >= self.nf as i32 || ef < -1 || ef >= self.nf as i32) {
            let why = alloc::format!(
                "section {}: the selection reads DF {df} and EF {ef}, outside the card's {} files",
                v.section(),
                self.nf
            );
            v.fail(ResultCode::ErrFormat, why);
            return;
        }
        (self.cur_df, self.cur_ef) = (df, ef);
        v.field("m->resp");
        v.bytes(&mut self.resp);
        let mut resp_n = self.resp_n;
        v.field("m->resp_n");
        v.u32(&mut resp_n);
        if v.loading() && v.ok() && resp_n as usize > self.resp.len() {
            let why = alloc::format!(
                "section {}: the pending response reads {resp_n} bytes; its buffer holds 64",
                v.section()
            );
            v.fail(ResultCode::ErrFormat, why);
            return;
        }
        self.resp_n = resp_n;
        v.field("m->last_rec");
        v.int(&mut self.last_rec);
        v.field("m->chv1_enabled");
        v.bool(&mut self.chv1_enabled);
        v.field("m->pin1");
        v.bytes(&mut self.pin1);
        v.field("m->n_unsupported");
        v.u64(&mut self.n_unsupported);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes `data` over record `rec` of the file `fid` of DF_TELECOM, as the phone does.
    fn update(m: &mut MiniSim, fid: u16, rec: u8, data: &[u8]) {
        let mut rsp = [0u8; DATA_MAX];
        for (ins, p1, p2, d) in [
            (0xA4, 0, 0, &[0x7F, 0x10][..]),
            (0xA4, 0, 0, &fid.to_be_bytes()[..]),
            (0xDC, rec, 4, data),
        ] {
            let mut cmd = [0u8; CMD_MAX];
            cmd[..5].copy_from_slice(&[0xA0, ins, p1, p2, d.len() as u8]);
            cmd[5..5 + d.len()].copy_from_slice(d);
            let (sw, _) = m.apdu(&cmd, 5 + d.len(), &mut rsp);
            assert!(sw == 0x9000 || sw >> 8 == 0x9F, "{sw:04X}");
        }
    }

    /// What is on the card comes back on a new one, the PIN being the new card's; the network's files do not.
    #[test]
    fn a_kept_card_is_laid_back() {
        let mut a = MiniSim::new(None).unwrap();
        let fresh = a.kept();
        update(&mut a, 0x6F3A, 2, &[0x41; 28]);
        update(&mut a, 0x6F3C, 10, &[0x03; 176]);
        // the location, as the network gave it
        let loci = a.files().iter().find(|f| f.fid == 0x6F7E).copied().unwrap();
        a.pool[usize::from(loci.pool_off)] = 0x12;
        let kept = a.kept();
        assert_ne!(kept, fresh);
        let mut b = MiniSim::new(Some(b"1234")).unwrap();
        b.lay(&kept).unwrap();
        assert_eq!(b.kept(), kept);
        assert!(b.chv1_enabled());
        assert_eq!(
            b.pool()[usize::from(loci.pool_off)],
            0xFF,
            "the network's file is as made"
        );
        // a card nothing was put on is as made
        let mut c = MiniSim::new(None).unwrap();
        c.lay(&fresh).unwrap();
        assert_eq!(c, MiniSim::new(None).unwrap());
    }

    /// Bytes cut anywhere, or of another file, leave the card as made; a file or a record length this card does not have
    /// is left out, and a longer file is cut to the card's.
    #[test]
    fn a_damaged_kept_card_is_refused_whole() {
        let fresh = MiniSim::new(None).unwrap();
        let mut a = fresh.clone();
        update(&mut a, 0x6F3A, 1, &[0x42; 28]);
        let kept = a.kept();
        let mut whole = 0;
        for n in 0..kept.len() {
            let mut m = fresh.clone();
            let laid = m.lay(&kept[..n]);
            assert_eq!(laid, kept_reads(&kept[..n]), "told with no card at hand");
            match laid {
                Ok(()) => whole += 1,
                Err(_) => assert_eq!(m, fresh, "{n}"),
            }
        }
        assert_eq!(whole, KEPT_FILES.len(), "only a cut between two files reads");
        assert_eq!(fresh.clone().lay(b"PK\x03\x04"), Err("not a kept SIM card"));
        let mut later = kept.clone();
        later[4] = 2;
        for other in [&b""[..], b"PK\x03\x04", &later] {
            assert_eq!(kept_reads(other), Err("not a kept SIM card"));
        }
        let file = |parent: u16, fid: u16, reclen: u8, bytes: &[u8]| {
            let mut v = Vec::from(sim::HEAD);
            for n in [parent, fid, bytes.len() as u16] {
                v.extend_from_slice(&n.to_be_bytes());
            }
            v.push(reclen);
            v.extend_from_slice(bytes);
            v
        };
        for (f, why) in [
            (file(0x7F20, 0x6F07, 0, &[0; 9]), "the card's identity"),
            (file(0x7F10, 0x1234, 0, &[0; 9]), "no such file"),
            (file(0x7F10, 0x6F3A, 30, &[0; 60]), "other records"),
        ] {
            let mut m = fresh.clone();
            m.lay(&f).unwrap();
            assert_eq!(m, fresh, "{why}");
        }
        let mut m = fresh.clone();
        m.lay(&file(0x7F10, 0x6F3A, 28, &[0x43; 28 * 12])).unwrap();
        assert!(m.kept()[sim::HEAD.len() + 7..][..280].iter().all(|b| *b == 0x43));
        assert_eq!(m.kept().len(), fresh.kept().len());
    }

    /// A longer phone book lengthens that file alone, and takes what a card of ten names kept.
    #[test]
    fn a_phone_book_is_as_long_as_the_board_asks() {
        let (ten, long) = (MiniSim::new(None).unwrap(), MiniSim::with_names(None, 250).unwrap());
        assert_eq!((ten.pool().len(), long.pool().len()), (3200, 3200 + 240 * 28));
        for (a, b) in ten.files().iter().zip(long.files()) {
            let book = (a.parent, a.fid) == (0x7F10, 0x6F3A);
            assert_eq!(b.size, if book { 250 * 28 } else { a.size }, "{:04X}", a.fid);
        }
        let mut kept = ten.clone();
        let at = usize::from(ten.files()[ten.find(0x6F3A, 0x7F10) as usize].pool_off);
        kept.pool[at..at + 280].fill(0x43);
        let mut m = long.clone();
        m.lay(&kept.kept()).unwrap();
        assert!(m.pool()[at..at + 280].iter().all(|b| *b == 0x43));
        assert!(m.pool()[at + 280..at + 250 * 28].iter().all(|b| *b == 0xFF));
        for names in [0, 9, 255] {
            assert_eq!(MiniSim::with_names(None, names), Err(ResultCode::ErrInval));
        }
    }
}
