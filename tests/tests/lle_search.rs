// SPDX-License-Identifier: MPL-2.0

//! The 3100's cell search (long tier, `--ignored`; up to 400 M steps a run; a loud skip without the die). The factory's
//! die of 06.31 (`rh19-v0631`: laid with its product file's store, its factory set run), and that die with its store
//! padded by one, two and four superseded copies of a record, each register on the default cell within 400 M steps.
//!
//! A superseded copy changes no live record: the boot's scan of the store reads a little more, which moves the MCU's
//! messages to the DSP by a few tens of steps. The DSP sets its frame from when the FCCH's samples reach it, so the
//! receive chain's delay the board's RF die names (`ngfxe_desc::RfPart::rx_delay`, the Mjoelner's) places its SCH window
//! around the burst at every such phase. Without it the factory's die never found the cell (its SCH window cut the
//! burst's end, attempt after attempt), where a padded die's phase sometimes let a window through.
//!
//! The trials print the step, to the chunk, at which each die registered.

use ngfxe_bts::AirConfig;
use ngfxe_emu_machine::RunStop;
use ngfxe_fmt_pm::store::{FRAG_SIMPLE, PAGE_HDR, PAGE_MAGIC, REC_HDR};
use ngfxe_node_upp::lle::one_fabric::DspTiming;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::fail;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::{self, Keeping, Rig, upp};

/// The build: 06.31, its factory's die.
const BUILD: &str = "rh19-v0631";
/// How far a run may go \[S\]: the bar a die of the scenario tier meets (the 7250i's bare die, `ngfxe-products-upp`).
const BUDGET: u64 = 400_000_000;
/// The registration is read at the end of each chunk of this many steps.
const CHUNK: u64 = 25_000_000;
/// The flash's first byte, and the store's area on the 8 MiB die (the package rule's layout): [`PAGES`] pages of
/// [`PAGE`] bytes from `0x01680000`.
const FLASH: usize = 0x0100_0000;
/// The store's first page.
const STORE: usize = 0x0168_0000;
/// A page's bytes.
const PAGE: usize = 0x1_0000;
/// The store's pages.
const PAGES: usize = 23;
/// A superseded copy's state (`ngfxe_fmt_pm::store`: the old copy of a record written again).
const SUPERSEDED: u16 = 0xCC30;
/// The record the padding repeats, with its sub-index; each copy holds two payload bytes.
const PAD_RECORD: (u16, u16) = (8, 9);

/// `image` with `n` superseded copies of [`PAD_RECORD`] after the last record of the store's first page with room for
/// them and 64 bytes more; `None` when no page has.
fn padded(image: &[u8], n: usize) -> Option<Vec<u8>> {
    let mut b = image.to_vec();
    let size = REC_HDR as usize + 2;
    for k in 0..PAGES {
        let o = STORE - FLASH + k * PAGE;
        if u16::from_be_bytes([*b.get(o)?, *b.get(o + 1)?]) != PAGE_MAGIC {
            continue;
        }
        // the records from the page's header to the erased tail
        let mut p = PAGE_HDR as usize;
        while p + REC_HDR as usize <= PAGE - 2 {
            if u16::from_be_bytes([b[o + p], b[o + p + 1]]) == 0xFFFF {
                break;
            }
            let len = u32::from_be_bytes(b[o + p + 8..o + p + 12].try_into().ok()?) as usize;
            p += REC_HDR as usize + len + (len & 1);
        }
        if p + n * size + 64 < PAGE - 2 && b[o + p..o + p + n * size].iter().all(|&x| x == 0xFF) {
            for _ in 0..n {
                let mut h = [0xFF; REC_HDR as usize];
                h[0..2].copy_from_slice(&SUPERSEDED.to_be_bytes());
                h[2..4].copy_from_slice(&PAD_RECORD.0.to_be_bytes());
                h[4..6].copy_from_slice(&PAD_RECORD.1.to_be_bytes());
                h[6] = FRAG_SIMPLE;
                h[8..12].copy_from_slice(&2_u32.to_be_bytes());
                h[12..16].copy_from_slice(&2_u32.to_be_bytes());
                b[o + p..o + p + REC_HDR as usize].copy_from_slice(&h);
                b[o + p + REC_HDR as usize..o + p + size].copy_from_slice(&[0, 0]);
                p += size;
            }
            return Some(b);
        }
    }
    None
}

/// The die `image` on the default cell, LLE mode's own timing, to [`BUDGET`]: the first chunk's end at which the
/// network has the subscriber registered; `None` if it never has.
fn registers(image: &[u8]) -> Result<Option<u64>, Failed> {
    let mut a = Rig::on_air(AirConfig::default(), DspTiming::UPP8M)
        .machine(image)
        .map_err(fail)?;
    let mut r = Keeping::default();
    let mut at = 0;
    while at < BUDGET {
        at = (at + CHUNK).min(BUDGET);
        let s = a.machine.run(&mut r, at);
        if !matches!(s, RunStop::Reached) {
            return Err(fail(format!("the run stopped at {at}: {s:?}")));
        }
        if rig::vnet(upp(&mut a)).status().registered {
            return Ok(Some(at));
        }
    }
    Ok(None)
}

/// The factory's die with `n` superseded copies in its store (none: the die as made) registers.
fn one(n: usize, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(BUILD)?;
    let image = if n == 0 {
        image
    } else {
        padded(&image, n).ok_or_else(|| fail("no page of the store has room for the copies"))?
    };
    let at = registers(&image)?;
    say(&format!(
        "{BUILD}, {n} superseded cop(ies) in its store: registered {}",
        at.map_or_else(|| "never".to_owned(), |s| format!("by {} M steps", s / 1_000_000))
    ));
    c.ok(
        &format!("registered on the default cell within {} M steps", BUDGET / 1_000_000),
        at.is_some(),
    )
}

fn main() {
    let trials = [0, 1, 2, 4]
        .into_iter()
        .map(|n| {
            let name = if n == 0 {
                format!("lle_search {BUILD}: the factory's die registers within 400 M steps (--ignored)")
            } else {
                format!("lle_search {BUILD}: its store padded by {n} superseded cop(ies), it registers (--ignored)")
            };
            trial::on_die(&name, BUILD, true, move |c| one(n, c))
        })
        .collect();
    trial::run_within_jobs(trials);
}
