// SPDX-License-Identifier: MPL-2.0

//! A run, and the ladder read from its records.

use super::*;

use ngfxe_bytes::endian::{be_u16, be_u24};
use ngfxe_node_upp::inspect::Insides as _;

/// Whether `class` is a radio class, on layer 1's resource (the DSP's `0x3C`, the model's `0xF0`) or GPRS's (`0xFD`).
/// The predictor hears no network (`ngfxe_dsp_hle_mdi::predict`: `air: None`), so it cannot predict these over the
/// air.
fn radio_class(class: &Class) -> bool {
    match class.key {
        Key::Msg { resources, .. } | Key::Resource { resources } => resources
            .iter()
            .any(|&r| matches!(r, res::L1_DSP | res::GSM_DSP_CS | res::DSP_GPRS)),
        Key::First => false,
    }
}

/// The default cell's block on `chan` whose last burst is in frame `last`.
fn network_block(net: &mut Vnet, chan: UmChan, last: u32) -> L2Block {
    let mut fx = Effects::default();
    let mut l2: L2Block = [0; 23];
    let b = UmBlock {
        arfcn: VnetCell::default().arfcn,
        tn: 0,
        chan,
        sub: 0,
        frame: last.saturating_sub(3),
    };
    let _ = net.dl(&mut fx, &b, &mut l2);
    l2
}

/// A CCCH block for this handset rather than the fill. An IMMEDIATE ASSIGNMENT (44.018 §9.1.18: after the L2 pseudo
/// length, the protocol discriminator and the message type, the page mode, the channel description, with its timeslot
/// in bits 3–1 and an SDCCH/8's subchannel in bits 6–4 of its first octet, then the request reference) whose request
/// reference names an access burst the DSP reported (`RA_INFO`'s RA and frame, T1'·T3·T2 of 45.002 §3.3.2.2) gives its
/// RA, timeslot and subchannel; a PAGING REQUEST TYPE 1 for the subscriber gives `None`.
fn for_us(b: &L2Block, ra_info: &[(u64, u8, u32)]) -> Option<Option<(u8, u8, u8)>> {
    match b[2] {
        0x3F => {
            let ra = b[7];
            let (t1p, t3, t2) = (
                u32::from(b[8] >> 3),
                (u32::from(b[8] & 7) << 3) | u32::from(b[9] >> 5),
                u32::from(b[9] & 0x1F),
            );
            ra_info
                .iter()
                .any(|&(_, r, f)| r == ra && (f / 1326) % 32 == t1p && f % 51 == t3 && f % 26 == t2)
                .then_some(Some((ra, b[4] & 7, (b[4] >> 3) & 7)))
        }
        0x21 if b[4..13] == IMSI_IE => Some(None),
        _ => None,
    }
}

/// The ladder read from a run's records and the air's counts.
fn read_ladder(records: &[Record], heard: (u64, u64)) -> Ladder {
    let cell = VnetCell::default();
    let mut net = Vnet::new(&NetConfig::new(cell, 26_000_000));
    let fill = network_block(&mut net, UmChan::Ccch, 9);
    let mut l = Ladder {
        heard,
        ..Ladder::default()
    };
    let mut on_sdcch = false;
    for r in records {
        let e = r.as_entry();
        let p = r.bytes.get(10..).unwrap_or(&[]);
        match (r.dir, e.resource(), e.msg_id()) {
            (Dir::D2m, res::L1_DSP, l1::ALL_RSSI_RESULTS) if l.scan.is_none() && p.len() >= 6 => {
                let n = usize::from(be_u16(p, 0).unwrap());
                let ents: Vec<(u16, i16)> = (0..n)
                    .filter_map(|k| {
                        let o = 2 + 4 * k;
                        (o + 4 <= p.len()).then(|| (be_u16(p, o).unwrap(), be_u16(p, o + 2).unwrap() as i16))
                    })
                    .collect();
                if let Some(&(a, lv)) = ents.first() {
                    let other = ents.iter().skip(1).map(|x| x.1).max().unwrap_or(i16::MIN);
                    l.scan = Some((r.at, a, lv, other));
                }
            }
            (Dir::M2d, res::GSM_DSP_CS, l1::SEARCH_LIST) if l.scan.is_some() && l.search.is_none() && p.len() >= 4 => {
                l.search = Some(be_u16(p, 2).unwrap());
            }
            (Dir::D2m, res::L1_DSP, l1::RA_INFO) if p.len() >= 4 => l.ra_info.push((r.at, p[0], be_u24(p, 1).unwrap())),
            (Dir::D2m, res::L1_DSP, l1::RECEIVED_BLOCK) if p.len() >= 14 => {
                let fn_ = be_u24(p, 3).unwrap();
                let air = r.at / FRAME;
                match p[0] {
                    lc::SCH => {
                        if p[2] != 0 {
                            l.sch_bad += 1;
                        } else if l.sch.is_none() {
                            let info = SchInfo::from_octets(&[p[10], p[11], p[12], p[13] & 1]);
                            let agrees = SchInfo::at(info.bsic, fn_) == Some(info);
                            l.sch = Some((r.at, info.bsic, fn_, agrees, air));
                        }
                    }
                    lc::BCCH | lc::CCCH if p.len() >= 33 => {
                        let got: L2Block = p[10..33].try_into().unwrap();
                        let ours = if p[0] == lc::CCCH {
                            for_us(&got, &l.ra_info)
                        } else {
                            None
                        };
                        match ours {
                            Some(Some((ra, tn, sub))) => l.ia.push((r.at, ra, tn, sub)),
                            Some(None) => l.pages.push(r.at),
                            None => {}
                        }
                        let d = i64::from(fn_) - air as i64;
                        if l.offsets.last().is_none_or(|x| x.0 != d) {
                            l.offsets.push((d, r.at));
                        }
                        // the block ending in the frame on the air at the post, until the second change of the
                        // DSP's frame label (the paging block read early in DRX)
                        let last = (air % u64::from(ngfxe_gsm::tdma::HYPERFRAME)) as u32;
                        let chan = match last % 51 {
                            5 => Some(UmChan::Bcch),
                            9 | 15 | 19 | 25 | 29 | 35 | 39 | 45 | 49 => Some(UmChan::Ccch),
                            _ => None,
                        };
                        match chan {
                            _ if l.offsets.len() > 2 => l.air_later += 1,
                            Some(ch) => {
                                l.air.0 += 1;
                                if ours.is_some() || got == network_block(&mut net, ch, last) {
                                    l.air.1 += 1;
                                }
                            }
                            None => l.air.2 += 1,
                        }
                        if p[0] == lc::BCCH {
                            l.bcch.0 += 1;
                            let want = network_block(&mut net, UmChan::Bcch, fn_);
                            if got == want {
                                l.bcch.1 += 1;
                                // SI 1-4: the message type in the block's third octet (44.018 §9.1.31-§9.1.36)
                                if let Some(k) = [0x19u8, 0x1A, 0x1B, 0x1C].iter().position(|&t| t == want[2]) {
                                    l.si[k].get_or_insert(r.at);
                                }
                            }
                        } else {
                            l.ccch.0 += 1;
                            if got == fill || ours.is_some() {
                                l.ccch.1 += 1;
                            }
                        }
                    }
                    // the SDCCH: an I frame's layer-3 message (44.006: the address, the control, the length octet)
                    lc::SDCCH if p.len() >= 33 && p[11] & 1 == 0 && p[12] >> 2 >= 2 => {
                        l.dl_l3.push((r.at, p[13] & 0x0F, p[14] & 0x3F));
                    }
                    _ => {}
                }
            }
            (Dir::M2d, res::GSM_DSP_CS, l1::CHANNEL_CONFIGURE) if p.len() >= 9 => {
                if l.sch.is_some() && l.bcch_cfg.is_none() && p[8] == lc::BCCH {
                    l.bcch_cfg = Some(r.at);
                }
                if p[7] == l1::ch::SDCCH8 {
                    l.sdcch_cfg.push((r.at, p[6], p[3]));
                    on_sdcch = true;
                } else if on_sdcch && p[6] == 0 && p[8] == lc::CCCH {
                    l.back_cfg.push(r.at);
                    on_sdcch = false;
                }
                // a paging block: 0x10 + the block, not 0x1A (every block)
                if (0x10..=0x18).contains(&p[7]) && p[8] == lc::CCCH {
                    l.paging_cfg.push((r.at, p[7] - 0x10));
                }
            }
            (Dir::M2d, res::GSM_DSP_CS, l1::MSI) if l.msi.is_none() => l.msi = Some(r.at),
            (Dir::M2d, res::DSP_MIDI, midi::PLAY) if l.tune.0.is_none() => l.tune.0 = Some(r.at),
            (Dir::D2m, res::DSP_MIDI, midi::ENDED) if l.tune.1.is_none() && l.tune.0.is_some_and(|p| r.at > p) => {
                l.tune.1 = Some(r.at);
            }
            (Dir::D2m, res::L1_DSP, l1::RSSI_RESULTS) if p.len() >= 3 => l.rssi.push(p[2] as i8),
            (Dir::M2d, res::GSM_DSP_CS, l1::IDLE_RA) if p.len() >= 4 => l.idle_ra.push((r.at, p[2], p[1], p[3])),
            (Dir::M2d, res::GSM_DSP_CS, l1::SEND_BLOCK) if p.len() >= 27 => {
                let b: L2Block = p[4..27].try_into().unwrap();
                l.sends.push((r.at, p[1], b));
                match p[1] {
                    // the SDCCH: an I frame's layer-3 message, and the DISC (44.006 §3.8: 010P0011)
                    lc::SDCCH if b[1] & 1 == 0 && b[2] >> 2 >= 2 => l.ul_l3.push((r.at, b[3] & 0x0F, b[4] & 0x3F)),
                    // the SABM carries one too (the location update's request, the paging's response)
                    lc::SDCCH if b[1] & 0xEF == 0x2F && b[2] >> 2 >= 2 => {
                        l.ul_l3.push((r.at, b[3] & 0x0F, b[4] & 0x3F));
                    }
                    lc::SDCCH if b[1] & 0xEF == 0x43 => {
                        l.disc.get_or_insert(r.at);
                    }
                    // the SACCH: the layer-1 header's two octets, then a UI frame with the MEASUREMENT REPORT
                    lc::SACCH_SDCCH if b[5] == 0x06 && b[6] == 0x15 => l.meas.push(Meas {
                        at: r.at,
                        valid: b[8] & 0x40 == 0,
                        rxlev_full: b[7] & 0x3F,
                        rxqual_full: (b[9] >> 4) & 7,
                        rxqual_sub: (b[9] >> 1) & 7,
                    }),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    l
}

/// One run to `budget`, with the host's short message at `sms_at` if any: the ladder, the network's side and, in
/// `Shadow`, the comparator's table. The network gives its time, as by default.
pub(super) fn run(
    build: &str,
    air: AirConfig,
    timing: DspTiming,
    budget: u64,
    sms_at: Option<u64>,
    dsp: DspSetup,
) -> Result<(Ladder, Net, Option<Table>), Failed> {
    run_with(build, air, timing, budget, sms_at, dsp, true)
}

/// [`run`] with the network's time given or not (`net_time`, `--net time=`).
pub(super) fn run_with(
    build: &str,
    air: AirConfig,
    timing: DspTiming,
    budget: u64,
    sms_at: Option<u64>,
    dsp: DspSetup,
    net_time: bool,
) -> Result<(Ladder, Net, Option<Table>), Failed> {
    let image = read_image(build)?;
    let mut a = Rig {
        dsp,
        net: Some(VnetCell {
            time: net_time,
            ..VnetCell::default()
        }),
        ..Rig::on_air(air, timing)
    }
    .machine(&image)?;
    if let Some(at) = sms_at {
        let e = HostEvent {
            at,
            kind: HostKind::Sms,
            from: "+15551234",
            text: "Hello from the host",
        };
        if !a.machine.node_mut(0).world().host_event(&e) {
            return Err(fail("the host's script is full"));
        }
    }
    let mut r = Keeping::default();
    let s = a.machine.run(&mut r, budget);
    if !matches!(s, RunStop::Reached) {
        return Err(fail(format!("{build}: the run stopped: {s:?}")));
    }
    let n = upp(&mut a);
    let table = n.fab().devs().dsp().shadow().map(|slot| {
        let cmp = slot.finished(n.fab().ctx().now);
        let rows = cmp
            .map()
            .iter()
            .enumerate()
            .filter_map(|(k, cl)| {
                let x = cmp.counts(k);
                (x.predicted != 0 || x.actual != 0).then(|| {
                    let v = [
                        x.predicted,
                        x.actual,
                        x.paired,
                        x.mismatched,
                        x.out_of_window,
                        x.missing,
                        x.extra,
                        x.pending_predicted,
                        x.pending_actual,
                    ];
                    (cl.name.to_owned(), radio_class(cl), v)
                })
            })
            .collect();
        let mut report = String::new();
        let _ = n.write_dsp_report(&mut report);
        Table {
            rows,
            unmapped: !cmp.unmapped().is_empty(),
            report: report
                .lines()
                .filter(|l| l.starts_with("dsp-shadow") && !l.contains(" learned "))
                .collect::<Vec<_>>()
                .join("\n"),
        }
    });
    let f = n.fab();
    let mut net = Net::default();
    if let Some(l) = f.devs().lle() {
        net.tx_windows = l.mfi.tx.windows;
        net.tx_underrun = l.mfi.tx.n_underrun;
        net.coder = (l.coder.unit.n_checks, l.coder.unit.n_good, l.coder.unit.n_encodes);
        if let Some(c) = l.cell.as_deref() {
            net.stats = *c.bts.stats();
            net.ups = c.bts.uplink_log().to_vec();
            net.timing = c.bts.uplink_timing();
            net.last_ra = match c.bts.last_access() {
                Some(Ok(ngfxe_bts::access::Decoded {
                    access: ngfxe_bts::access::Access::Eight(ra),
                    ..
                })) => Some(ra),
                _ => None,
            };
        }
    }
    let v = rig::vnet(n);
    (net.rach, net.assign, net.lu_accept, net.release, net.page, net.sms_mt) =
        (v.n_rach, v.n_assign, v.n_lu_accept, v.n_release, v.n_page, v.n_sms_mt);
    (net.tx_bursts, net.adc_samples) = (f.devs().uem().n_tx_bursts, f.devs().uem().n_adc_samples);
    let heard = f
        .devs()
        .lle()
        .and_then(|l| l.cell.as_deref())
        .map_or((0, 0), |c| (c.rx.n_burst, c.rx.n_outside));
    let mut bytes = Vec::new();
    let _ = n.drain_mdi_transcript(|b| bytes.extend_from_slice(b));
    let (_, t) = mdit::decode(&bytes).map_err(|e| fail(format!("{e:?}")))?;
    let records: Vec<Record> = t.records().cloned().collect();
    Ok((read_ladder(&records, heard), net, table))
}
