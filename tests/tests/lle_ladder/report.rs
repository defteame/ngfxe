// SPDX-License-Identifier: MPL-2.0

//! The report lines and the start-up tune's time.

use super::*;

/// The ladder's report line.
pub(super) fn report(build: &str, what: &str, l: &Ladder) -> String {
    let m = |s: Option<u64>| s.map_or_else(|| "-".to_owned(), |v| format!("{:.1} M", v as f64 / 1e6));
    let ms = |v: &[u64]| v.iter().map(|&s| m(Some(s))).collect::<Vec<_>>().join(", ");
    format!(
        "{build} ({what}): heard {} burst sample(s), {} outside; the band scan {:?} (step, first carrier, its dBm, the \
         highest other); search list {:?}; SCH {:?} (step, BSIC, FN, reduced FN agrees, the air's frame), {} with \
         another status; BCCH configured at {}; BCCH {}/{} intact, SI 1-4 at [{}, {}, {}, {}]; MSI at {}; CCCH {}/{} \
         intact; RSSI_RESULTS' serving levels {:?}; IDLE_RA at [{}]; RA_INFO {:?}; assignments {:?} (step, RA, TN, \
         sub); SDCCH configured {:?}; the MCU's blocks {} ({} SDCCH, {} SACCH); layer 3 down {:?}, up {:?}; DISC at {}; \
         back on the CCCH at [{}]; paging block configured {:?}; paged at [{}]; measurement reports {:?}; the DSP's \
         frame labels less the air's {:?}; against the air heard: {}/{} intact, {} straddling, {} after its second \
         change; the start-up tune {}",
        l.heard.0,
        l.heard.1,
        l.scan,
        l.search,
        l.sch,
        l.sch_bad,
        m(l.bcch_cfg),
        l.bcch.1,
        l.bcch.0,
        m(l.si[0]),
        m(l.si[1]),
        m(l.si[2]),
        m(l.si[3]),
        m(l.msi),
        l.ccch.1,
        l.ccch.0,
        {
            let mut v = l.rssi.clone();
            v.dedup();
            v
        },
        l.idle_ra
            .iter()
            .map(|&(s, ra, mode, delay)| format!("{} RA {ra:02X} mode {mode} delay {delay}", m(Some(s))))
            .collect::<Vec<_>>()
            .join(", "),
        l.ra_info,
        l.ia,
        l.sdcch_cfg,
        l.sends.len(),
        l.sends.iter().filter(|s| s.1 == lc::SDCCH).count(),
        l.sends.iter().filter(|s| s.1 == lc::SACCH_SDCCH).count(),
        l.dl_l3.iter().map(|x| (x.1, x.2)).collect::<Vec<_>>(),
        l.ul_l3.iter().map(|x| (x.1, x.2)).collect::<Vec<_>>(),
        m(l.disc),
        ms(&l.back_cfg),
        l.paging_cfg,
        ms(&l.pages),
        l.meas
            .iter()
            .map(|x| format!(
                "{}{} RXLEV {} RXQUAL {}/{}",
                m(Some(x.at)),
                if x.valid { "" } else { " (not valid)" },
                x.rxlev_full,
                x.rxqual_full,
                x.rxqual_sub
            ))
            .collect::<Vec<_>>(),
        l.offsets
            .iter()
            .map(|&(d, at)| format!("{d} from {:.1} M", at as f64 / 1e6))
            .collect::<Vec<_>>(),
        l.air.1,
        l.air.0,
        l.air.2,
        l.air_later,
        tune_secs(l).map_or_else(
            || "not played to its end".to_owned(),
            |t| format!("{t:.3} s from the play to its end")
        ),
    )
}

/// The start-up tune's time from the play to its end, seconds, when both came.
pub(super) fn tune_secs(l: &Ladder) -> Option<f64> {
    match l.tune {
        (Some(p), Some(e)) => Some((e - p) as f64 / 26e6),
        _ => None,
    }
}

/// The start-up tune's schedule, seconds from the play to its end, as `lle_melodies` reads it from the song (the HLE's
/// reader and scheduler); `None` for a build whose row names no program family.
pub(super) fn tune_schedule(build: &str) -> Option<f64> {
    match ngfxe_tests::builds::upp::family_of(build) {
        Some(ngfxe_tests::builds::upp::ProgramFamily::A) => Some(4.614),
        Some(ngfxe_tests::builds::upp::ProgramFamily::B) => Some(4.593),
        None => None,
    }
}

/// The network's side of a run, a line.
pub(super) fn report_net(build: &str, n: &Net) -> String {
    format!(
        "{build}: the network heard {} uplink burst(s) ({} lost), {} access burst(s) (the last RA {:?}), {} block(s) \
         ({} failed their check), the bursts' timing {:?} τ; the engine: {} RACH, {} assignment(s), {} location \
         update(s) accepted, {} release(s), {} page(s), {} short message(s) delivered; the MFI: {} TX window(s), {} \
         sample(s) from an empty FIFO; the coder: {} block(s) checked, {} good, {} encoded; the UEM: {} burst(s) \
         reported, {} burst sample(s) taken",
        n.stats.ul_bursts,
        n.stats.ul_lost,
        n.stats.rach,
        n.last_ra,
        n.stats.ul_blocks,
        n.stats.ul_bad,
        n.timing,
        n.rach,
        n.assign,
        n.lu_accept,
        n.release,
        n.page,
        n.sms_mt,
        n.tx_windows,
        n.tx_underrun,
        n.coder.0,
        n.coder.1,
        n.coder.2,
        n.tx_bursts,
        n.adc_samples
    )
}
