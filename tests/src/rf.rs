// SPDX-License-Identifier: MPL-2.0

//! The RF front end's traffic as the DSP's code drives it, and the serial units' transfers read back from it.
//!
//! The rig's machine runs with the DR4T trace open (version 2, with the master column), keeping the DSP's accesses to
//! SCU, MFI and the CTSI's timing strobes, and either master's to PUP's GenIO registers. `ngfxe-lab rf-traffic` uses
//! this module too.

use ngfxe_assembly::Assembled;
use ngfxe_emu_instruments::trace::{Header, RECORD_BYTES, RECORD_BYTES_V2, TraceRec, decode_v2};
use ngfxe_emu_machine::RunStop;
use ngfxe_ip_upp::{cdma, coder, ctsi, mfi, pup, rxm, scu};
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_node_upp::masters::DSP;

use crate::rig::{Keeping, upp};

/// The CTSI's registers the rig keeps: the timing strobes, the RX/TX control, the serial unit's compare.
const CTSI_KEPT: [u32; 18] = [
    ctsi::tdma::SCSBFTCR,
    ctsi::tdma::TTR,
    ctsi::tdma::TSTR,
    ctsi::tdma::RTR,
    ctsi::tdma::GIOOFFTRA,
    ctsi::tdma::GIOONTRB,
    ctsi::tdma::GIOOFFTRB,
    ctsi::tdma::PABONTR,
    ctsi::tdma::PABOFFTR,
    ctsi::tdma::MFICLKONTXTR,
    ctsi::tdma::MFICLKOFFTXTR,
    ctsi::tdma::MFICLKONRXTR,
    ctsi::tdma::MFICLKOFFRXTR,
    ctsi::tdma::GIOONTRA,
    ctsi::tdma::TASTR,
    // the RX/TX control (bit 0 the RX window's enable, ngfxe_ip_upp::mfi)
    ctsi::dsp::RTCSR,
    ctsi::dsp::RTCCR,
    // CTSIDSTR
    0x0E2,
];
/// PUP's GenIO set, clear and status registers and `PUPCR` (`ngfxe_ip_upp::pup`).
const PUP_GENIO: [u32; 10] = [
    pup::PUPCR,
    pup::PSR1,
    pup::PCR1,
    pup::PSR2,
    pup::PCR2,
    pup::PSTR1,
    pup::PSTR2,
    pup::PSR3,
    pup::PCR3,
    pup::PSTR3,
];
/// Steps between drains of the trace.
const CHUNK: u64 = 1_000_000;

/// Which kept block a record's address falls in, and the register's name there.
#[must_use]
pub fn classify(addr: u32) -> Option<(&'static str, String)> {
    let a = addr & !1;
    if (scu::BASE..scu::BASE + scu::SIZE).contains(&a) {
        let off = a - scu::BASE;
        let name = scu::BLOCK
            .reg(off)
            .map_or_else(|| format!("SCU+0x{off:03X}"), |(_, r)| r.name.to_owned());
        return Some(("SCU", name));
    }
    if (mfi::BASE..mfi::BASE + mfi::SIZE).contains(&a) {
        let off = a - mfi::BASE;
        let name = mfi::BLOCK
            .reg(off)
            .map_or_else(|| format!("MFI+0x{off:03X}"), |(_, r)| r.name.to_owned());
        return Some(("MFI", name));
    }
    if (ctsi::BASE..ctsi::BASE + 0x200).contains(&a) && CTSI_KEPT.contains(&(a - ctsi::BASE)) {
        let off = a - ctsi::BASE;
        let name = ctsi::dsp::row_at(off).map_or_else(|| format!("CTSI+0x{off:03X}"), |r| r.name.to_owned());
        return Some(("CTSI", name));
    }
    if (pup::BASE..pup::BASE + pup::SPAN).contains(&a) && PUP_GENIO.contains(&(a - pup::BASE)) {
        let off = a - pup::BASE;
        return Some(("PUP", format!("PUP+0x{off:02X}")));
    }
    // the DSP-only blocks a transmit path might reach (CODER, RxM, the 0x06011000 block); the receive path reaches none
    for (blk, base, b) in [
        ("CODR", coder::BASE, &coder::BLOCK),
        ("RXM", rxm::BASE, &rxm::BLOCK),
        ("CDMA", cdma::BASE, &cdma::BLOCK),
    ] {
        if (base..base + b.size).contains(&a) {
            let off = a - base;
            let name = b
                .reg(off)
                .map_or_else(|| format!("{blk}+0x{off:03X}"), |(_, r)| r.name.to_owned());
            return Some((blk, name));
        }
    }
    None
}

/// One kept access.
#[derive(Clone, Debug)]
pub struct Kept {
    /// Its step.
    pub step: u64,
    /// The bus master that made it.
    pub master: u8,
    /// The master's pc.
    pub pc: u32,
    /// The address.
    pub addr: u32,
    /// The value read or written.
    pub value: u32,
    /// A write.
    pub write: bool,
}

/// A traced run's result.
pub struct Traced {
    /// Why the run stopped.
    pub stop: RunStop,
    /// The kept accesses.
    pub kept: Vec<Kept>,
    /// The DR4T records seen.
    pub records: u64,
}

/// Runs `a` (the rig's machine) to `budget` or its stop with the DR4T trace open, keeping what the RF front end's
/// blocks see.
pub fn run_traced(a: &mut Assembled, r: &mut Keeping, budget: u64) -> Traced {
    upp(a).open_trace(&Header::v2(0, 0));
    let mut pending: Vec<u8> = Vec::new();
    let mut header_seen = false;
    let mut kept: Vec<Kept> = Vec::new();
    let mut records = 0u64;
    let stop = loop {
        let at = upp(a).fab().ctx().steps;
        let target = ((at / CHUNK + 1) * CHUNK).min(budget);
        let s = a.machine.run(r, target);
        upp(a).drain_trace(|b| pending.extend_from_slice(b));
        let mut from = 0;
        if !header_seen && pending.len() >= RECORD_BYTES {
            header_seen = true;
            from = RECORD_BYTES;
        }
        let whole = (pending.len() - from) / RECORD_BYTES_V2;
        for i in 0..whole {
            let b = &pending[from + i * RECORD_BYTES_V2..from + (i + 1) * RECORD_BYTES_V2];
            let Some(TraceRec {
                ts,
                pc,
                addr,
                value,
                is_write,
                master,
                ..
            }) = decode_v2(b)
            else {
                continue;
            };
            records += 1;
            let Some((blk, _)) = classify(addr) else { continue };
            // the DSP's accesses to every kept block; the MCU's to PUP's GenIO only (it never reaches SCU or MFI)
            if master != DSP && blk != "PUP" {
                continue;
            }
            kept.push(Kept {
                step: ts,
                master: master.0,
                pc,
                addr,
                value,
                write: is_write,
            });
        }
        pending.drain(..from + whole * RECORD_BYTES_V2);
        let steps = upp(a).fab().ctx().steps;
        if !matches!(s, RunStop::Reached) || steps >= budget {
            break s;
        }
    };
    Traced { stop, kept, records }
}

/// A serial unit the DSP's code drives, the SCU (the RF bus) or the MFI's SIO-A (DBUS), by its registers' names.
pub struct Unit {
    /// Its name in a report.
    pub name: &'static str,
    /// Its address register.
    pub ar: &'static str,
    /// Its data-length register.
    pub dlr: &'static str,
    /// Its low data register.
    pub ldr: &'static str,
    /// Its high data register.
    pub hdr: &'static str,
}

/// The SCU, the RF bus's master.
pub const SCU: Unit = Unit {
    name: "SCU (the RF bus)",
    ar: "SCUAR",
    dlr: "SCUDLR",
    ldr: "SCULDR",
    hdr: "SCUHDR",
};
/// SIO-A, DBUS's master.
pub const SIOA: Unit = Unit {
    name: "SIO-A (DBUS)",
    ar: "MFISIOAAR",
    dlr: "MFISIOADLR",
    ldr: "MFISIOALDR",
    hdr: "MFISIOAHDR",
};
/// Both.
pub const UNITS: [Unit; 2] = [SCU, SIOA];

/// One transfer as the code drives a unit.
#[derive(Clone, Debug)]
pub struct Transfer {
    /// The step of the address register's write.
    pub step: u64,
    /// The address register's write.
    pub ar: u16,
    /// The data length.
    pub dlr: u16,
    /// The data registers as they stood (a write's data, cut to its own bits).
    pub data: u32,
    /// The data register read next (a read's answer).
    pub answer: Option<u32>,
}

impl Transfer {
    /// The frame's 6-bit address field.
    #[must_use]
    pub const fn addr(&self) -> u8 {
        (self.ar & 0x3F) as u8
    }

    /// The data's length in bits.
    #[must_use]
    pub const fn bits(&self) -> u8 {
        ((self.dlr & 0x1F) + 1) as u8
    }

    /// A read.
    #[must_use]
    pub const fn read(&self) -> bool {
        self.ar & 1 != 0
    }
}

/// The transfers the DSP drove on unit `u`, in order: one per write of its address register (each sets the start bit,
/// `ngfxe_ip_upp::scu`), a read's answer taken from the next read of the data register.
#[must_use]
pub fn transfers(kept: &[Kept], u: &Unit) -> Vec<Transfer> {
    let (mut dlr, mut ldr, mut hdr) = (0u16, 0u16, 0u16);
    let mut out: Vec<Transfer> = Vec::new();
    let mut waiting: Option<usize> = None;
    for k in kept.iter().filter(|k| k.master == DSP.0) {
        let Some((_, name)) = classify(k.addr) else { continue };
        let v = (k.value & 0xFFFF) as u16;
        match (k.write, name.as_str()) {
            (true, n) if n == u.dlr => dlr = v,
            (true, n) if n == u.ldr => ldr = v,
            (true, n) if n == u.hdr => hdr = v,
            (true, n) if n == u.ar => {
                let bits = u32::from((dlr & 0x1F) + 1);
                let mask = if bits >= 32 { u32::MAX } else { (1u32 << bits) - 1 };
                out.push(Transfer {
                    step: k.step,
                    ar: v,
                    dlr,
                    data: ((u32::from(hdr) << 16) | u32::from(ldr)) & mask,
                    answer: None,
                });
                waiting = (v & 1 != 0).then(|| out.len() - 1);
            }
            (false, n) if n == u.ldr => {
                if let Some(i) = waiting.take() {
                    out[i].answer = Some(u32::from(v));
                }
            }
            _ => {}
        }
    }
    out
}
