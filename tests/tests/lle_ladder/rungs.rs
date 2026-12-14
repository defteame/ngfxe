// SPDX-License-Identifier: MPL-2.0

//! The rungs (numbered as in `lle_ladder.rs`) and the two machines' trials.

use super::*;

/// Rungs 1–3 and the BCCH configured.
fn lower_rungs(l: &Ladder, c: &mut Checks) -> Result<(), Failed> {
    scan_rungs(l, c)?;
    sch_rungs(l, c)
}

/// Heard, the band scan, the search list.
fn scan_rungs(l: &Ladder, c: &mut Checks) -> Result<(), Failed> {
    let cell = VnetCell::default();
    c.ok("heard: the cell's bursts reach the MFI", l.heard.0 > 0)?;
    c.eq("heard: none outside the frame on the air", l.heard.1, 0)?;
    let (_, first, level, other) = l.scan.ok_or_else(|| fail("no band scan answered"))?;
    c.eq("the band scan: the cell's carrier first", first, cell.arfcn)?;
    c.ok(
        &format!(
            "the band scan: the cell within 4 dB of its {} dBm ({level})",
            cell.rxlev_dbm
        ),
        (i32::from(level) - cell.rxlev_dbm).abs() <= 4,
    )?;
    c.ok(
        &format!("the band scan: the floor at {FLOOR_DBM} dBm or below ({other})"),
        other <= FLOOR_DBM,
    )?;
    c.eq("the search list: the cell's carrier first", l.search, Some(cell.arfcn))
}

/// The SCH decoded, the BCCH configured.
fn sch_rungs(l: &Ladder, c: &mut Checks) -> Result<(), Failed> {
    let cell = VnetCell::default();
    let (_, bsic, fn_, agrees, air) = l.sch.ok_or_else(|| fail("no SCH decoded"))?;
    c.eq("SCH: the cell's BSIC", bsic, cell.bsic)?;
    c.ok("SCH: its reduced frame number the frame number's", agrees)?;
    c.ok(
        &format!("SCH: the frame the air had (FN {fn_}, the air's {air} at the post)"),
        air >= u64::from(fn_) && air - u64::from(fn_) <= 2,
    )?;
    c.ok("BCCH: the MCU configures it", l.bcch_cfg.is_some())
}

/// LLE mode's own machine, with the Lead3's instruction cache over its external memory, filled a 16-byte block at a
/// time as the firmware configures it (`ngfxe_cpu_c55x::icache`), or `NGFXE_LLE_TIMING`'s timing. It climbs every
/// rung (`climbed`; pinned as measured: without the cache it stops at BCCH, no block intact and no `MSI`) and plays
/// the start-up tune within 1 % of its schedule with the network on, as `lle_melodies` holds it with the network off
/// (1.14 × long on family B without the cache).
pub(super) fn own_machine(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let t = timing::or(DspTiming::UPP8M);
    let what = if t == DspTiming::UPP8M {
        "LLE mode's timing, UPP8M".to_owned()
    } else {
        format!("a scan's timing, {t:?}")
    };
    let (l, n, _) = run(build, AirConfig::default(), t, BUDGET, Some(SMS_AT), DspSetup::Lle)?;
    say(&report(build, &what, &l));
    say(&report_net(build, &n));
    climbed(build, &l, &n, c)?;
    // a row that names no program family has no schedule: the tune's length is reported
    match tune_schedule(build) {
        Some(sched) => {
            let secs = tune_secs(&l).ok_or_else(|| fail("the start-up tune not played to its end"))?;
            c.ok(
                &format!(
                    "the start-up tune on time with the network on: {secs:.3} s within 1 % of the schedule's {sched} s"
                ),
                (secs / sched - 1.0).abs() <= 0.01,
            )
        }
        None => {
            say(&format!(
                "{build}: the start-up tune {}; its row names no program family, no schedule to hold it to",
                tune_secs(&l).map_or_else(
                    || "not seen played to its end".to_owned(),
                    |s| format!("played in {s:.3} s")
                )
            ));
            Ok(())
        }
    }
}

/// Every rung, with the DSP's frame labels pinned: the air's through the registration, then the paging block's read
/// early.
fn climbed(build: &str, l: &Ladder, n: &Net, c: &mut Checks) -> Result<(), Failed> {
    let _ = downlink_rungs(l, c)?;
    let jumps: Vec<i64> = l.offsets.iter().map(|x| x.0).take(2).collect();
    c.eq(
        "the frame labels (pin): the air's through the registration, then the paging block read early",
        jumps,
        vec![0, 2],
    )?;
    uplink_rungs(build, l, n, c, true)
}

/// Rungs 1–5 and the access request; returns its step.
fn downlink_rungs(l: &Ladder, c: &mut Checks) -> Result<u64, Failed> {
    let cell = VnetCell::default();
    lower_rungs(l, c)?;
    c.ok("BCCH: SI 1-4 each intact", l.si.iter().all(Option::is_some))?;
    let si_all = l.si.iter().flatten().max().copied().unwrap_or(u64::MAX);
    let msi = l.msi.ok_or_else(|| fail("the MCU never camped (no MSI)"))?;
    c.ok("camped: the MSI after SI 1-4", msi > si_all)?;
    c.ok("camped: the paging fill intact", l.ccch.1 >= 1)?;
    c.ok(
        &format!("camped: RSSI_RESULTS within 3 dB of the cell's {} dBm", cell.rxlev_dbm),
        !l.rssi.is_empty() && l.rssi.iter().all(|&v| (i32::from(v) - cell.rxlev_dbm).abs() <= 3),
    )?;
    let &(ra_at, ..) = l.idle_ra.first().ok_or_else(|| fail("no access requested"))?;
    c.ok("access requested: IDLE_RA after the MSI", ra_at > msi)?;
    Ok(ra_at)
}

/// Rungs 6–12, rung 11 only when `paged`.
fn uplink_rungs(build: &str, l: &Ladder, n: &Net, c: &mut Checks, paged: bool) -> Result<(), Failed> {
    // 6: access
    let &(ra_at, ra, ..) = l.idle_ra.first().unwrap();
    let &(info_at, info_ra, _) = l
        .ra_info
        .iter()
        .find(|x| x.0 > ra_at)
        .ok_or_else(|| fail("no RA_INFO after the access request"))?;
    c.eq("access: RA_INFO's RA the MCU's", info_ra, ra)?;
    c.ok(
        "access: the network hears the access burst",
        n.rach >= 1 && n.stats.rach >= 1,
    )?;
    c.eq(
        "access: every uplink burst the network hears is taken",
        n.stats.ul_lost,
        0,
    )?;
    // both DSP generations at 0: the board's radio chain sets the transmit lead (the HELGO85's 109 against the first
    // chain's 118; without it the later generation's sit 144 tau, 9 quarter bits, late), but where a build's row names
    // its own place (`burst_timing`: the 5140's 32 tau, its frame's alignment)
    let want = ngfxe_tests::builds()
        .get(build)
        .and_then(|b| b.upp())
        .and_then(|f| f.burst_timing)
        .unwrap_or(0);
    c.eq(
        "access: every burst at its instant (timing 0, or its row's own)",
        n.timing,
        Some((want, want)),
    )?;
    // 7: assignment
    let &(ia_at, ia_ra, ia_tn, ia_sub) =
        l.ia.iter()
            .find(|x| x.0 > info_at)
            .ok_or_else(|| fail("no IMMEDIATE ASSIGNMENT for the access burst reached the MCU"))?;
    c.eq("assignment: for the access burst's RA", ia_ra, ra)?;
    let &(cfg_at, cfg_tn, cfg_sub) = l
        .sdcch_cfg
        .iter()
        .find(|x| x.0 > ia_at)
        .ok_or_else(|| fail("the MCU never configured the SDCCH"))?;
    c.eq(
        "assignment: the MCU configures the SDCCH/8 it names",
        (cfg_tn, cfg_sub),
        (ia_tn, ia_sub),
    )?;
    // 8: the registration, the uplink channel by channel
    let dcch = |chan: UmChan, lc: u8| {
        let sent: Vec<L2Block> = l.sends.iter().filter(|s| s.1 == lc).map(|s| s.2).collect();
        let got: Vec<L2Block> = n.ups.iter().filter(|u| u.0.chan == chan).map(|u| u.1).collect();
        (sent, got)
    };
    let (sent, got) = dcch(UmChan::Sdcch, lc::SDCCH);
    c.ok("the registration: the MCU hands the DSP SDCCH blocks", !sent.is_empty())?;
    c.ok(
        &format!(
            "the registration: every SDCCH block the MCU handed the DSP reaches the network as sent ({} sent, {} heard)",
            sent.len(),
            got.len()
        ),
        sent == got,
    )?;
    // the SACCH's two octets of layer-1 header are the DSP's own (44.004 §7.1: the power level it transmits at and
    // the timing advance it applies), the rest the MCU's
    let (sent, got) = dcch(UmChan::Sacch, lc::SACCH_SDCCH);
    let headers: Vec<[u8; 2]> = got.iter().map(|b| [b[0], b[1]]).collect();
    say(&format!(
        "the SACCH's layer-1 headers the network heard: {headers:02X?}; the MCU's: {:02X?}",
        sent.iter().map(|b| [b[0], b[1]]).collect::<Vec<_>>()
    ));
    c.ok(
        &format!(
            "the registration: every SACCH block the MCU handed the DSP reaches the network as sent behind the DSP's \
             layer-1 header ({} sent, {} heard)",
            sent.len(),
            got.len()
        ),
        !sent.is_empty() && sent.len() == got.len() && sent.iter().zip(&got).all(|(a, b)| a[2..] == b[2..]),
    )?;
    c.ok(
        "the registration: the SACCH's layer-1 header the DSP's, timing advance 0 (the assignment's)",
        got.iter().all(|b| b[1] & 0x7F == 0),
    )?;
    c.eq("the registration: no uplink block failed its check", n.stats.ul_bad, 0)?;
    let at =
        |v: &[(u64, u8, u8)], pd: u8, mt: u8| v.iter().find(|x| x.0 > cfg_at && x.1 == pd && x.2 == mt).map(|x| x.0);
    let lur = at(&l.ul_l3, 0x05, 0x08).ok_or_else(|| fail("no LOCATION UPDATING REQUEST on the SDCCH"))?;
    let lua = at(&l.dl_l3, 0x05, 0x02).ok_or_else(|| fail("no LOCATION UPDATING ACCEPT reached the MCU"))?;
    c.ok("the registration: the LU ACCEPT after the request", lua > lur)?;
    c.ok(
        "the registration: the network accepted the location update",
        n.lu_accept >= 1,
    )?;
    let info = at(&l.dl_l3, 0x05, 0x32).ok_or_else(|| fail("no MM INFORMATION reached the MCU"))?;
    let rel = at(&l.dl_l3, 0x06, 0x0D).ok_or_else(|| fail("no CHANNEL RELEASE reached the MCU"))?;
    c.ok(
        "the registration: MM INFORMATION, then the CHANNEL RELEASE",
        info > lua && rel > info,
    )?;
    let disc = l.disc.ok_or_else(|| fail("the MCU never sent its DISC"))?;
    c.ok("the registration: the MCU's DISC after the release", disc > rel)?;
    let back = l
        .back_cfg
        .iter()
        .find(|&&s| s > disc)
        .ok_or_else(|| fail("the MCU never went back to the CCCH"))?;
    // 9: the measurement reports
    let valid: Vec<&Meas> = l.meas.iter().filter(|x| x.valid).collect();
    c.ok("the measurement reports: valid ones on the SACCH", !valid.is_empty())?;
    c.ok(
        &format!("the measurement reports: RXLEV-FULL within 2 of the cell's {CELL_RXLEV}"),
        valid.iter().all(|x| x.rxlev_full.abs_diff(CELL_RXLEV) <= 2),
    )?;
    c.ok(
        "the measurement reports: RXQUAL-FULL and -SUB 0 on the ideal channel",
        valid.iter().all(|x| x.rxqual_full == 0 && x.rxqual_sub == 0),
    )?;
    // 10: idle, DRX (pinned)
    let &(drx_at, _) = l
        .paging_cfg
        .iter()
        .find(|x| x.0 > *back)
        .ok_or_else(|| fail("the MCU never configured its paging block"))?;
    let drx_offsets: Vec<i64> = l.offsets.iter().filter(|x| x.1 > drx_at).map(|x| x.0).collect();
    c.eq(
        "DRX (pin): the paging block read from its first two bursts, its label two frames past its post's",
        drx_offsets.first().copied(),
        Some(2),
    )?;
    // 11: paged
    if paged {
        let page = l
            .pages
            .iter()
            .find(|&&s| s > drx_at)
            .ok_or_else(|| fail("no PAGING REQUEST for the subscriber reached the MCU"))?;
        let answer = l
            .idle_ra
            .iter()
            .find(|x| x.0 > *page)
            .ok_or_else(|| fail("the MCU never answered the page"))?;
        // 44.018 §9.1.8: 100xxxxx, answer to paging
        c.eq(
            "paged: the access burst's cause, answer to paging",
            answer.1 & 0xE0,
            0x80,
        )?;
        c.ok(
            "paged: the PAGING RESPONSE reaches the network",
            l.ul_l3.iter().any(|x| x.0 > answer.0 && x.1 == 0x06 && x.2 == 0x27),
        )?;
        c.ok(
            "paged: the network delivered the short message (the MCU's RP-ACK)",
            n.sms_mt >= 1,
        )?;
    }
    // 12: the VBAT sample
    c.ok(
        "the battery sample: a burst took the UEM's armed sample (UEMID1R bit 12)",
        n.adc_samples >= 1,
    )
}

/// The comparison machine with no memory waits: every rung.
pub(super) fn comparison(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let (l, n, _) = run(
        build,
        AirConfig::default(),
        DspTiming::NONE,
        BUDGET,
        Some(SMS_AT),
        DspSetup::Lle,
    )?;
    say(&report(build, "the comparison, the no-wait timing", &l));
    say(&report_net(build, &n));
    climbed(build, &l, &n, c)
}
