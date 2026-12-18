// SPDX-License-Identifier: MPL-2.0

//! LLE mode's radio: the receive path, the RF front end, the RX FSM and the cell's air.

use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_part_rf::RfDie;

use super::*;

/// `CTSIFTCLR`, `CTSIRTR`, `CTSIRTCSR`, `CTSIRTCCR` and `MFIRXSR` as DSP ports (`o = 2p`).
const P_FTCLR: u16 = 0x8073;

const P_RTR: u16 = 0x805B;

const P_RTCSR: u16 = 0x8037;

const P_RTCCR: u16 = 0x8038;

const P_RXSR: u16 = 0x8484 + 6;

/// Whether agent 1's sampled lines hold the MFI's receive request (vector 2).
fn v2_up(n: &UppNode) -> bool {
    let v2 = ngfxe_cpu_c55x::int_line(ngfxe_node_upp::wiring::MFI_RX_VECTOR).unwrap();
    n.lle().unwrap().agent.lines().any(v2)
}

/// The MFI's receive path at the noise floor, the DSP held: with `CTSIRTC` bit 0 set the window opens at the RX
/// strobe, and each 16-sample block (768 steps) raises vector 2 until the DSP reads its 32 words.
#[test]
fn the_receive_path_paces_the_noise_floor_to_v2() {
    let bf = facts(BOARD);
    // the network off: the noise floor
    let mut n = node_off(&bf, &lle_options(), false);
    dsp_wr(&mut n, P_FTCLR, 4_999);
    dsp_wr(&mut n, P_RTR, 200);
    dsp_wr(&mut n, P_RTCSR, 1);
    let strobes = |n: &UppNode| n.fab().devs().ctsi().tdma_outputs().unwrap().1[0];
    let before = strobes(&n);
    let open = |n: &UppNode| n.fab().devs().lle().unwrap().mfi.rx.open;
    let start = step_until(&mut n, 20_000, open).expect("the window opens");
    assert_eq!(strobes(&n), before + 1, "at the RX strobe");
    assert_eq!(n.fab().devs().lle().unwrap().mfi.rx.start, start);
    assert!(!v2_up(&n));
    // the first block: 16 samples of 48 steps, starting `FIRST_SAMPLE` periods after the strobe
    let lead = ngfxe_ip_upp::mfi::FIRST_SAMPLE;
    let first = step_until(&mut n, 2_000, v2_up).expect("the first request");
    assert_eq!(first, start + (15 + lead) * 48);
    let r = &n.fab().devs().lle().unwrap().mfi.rx;
    assert_eq!((r.ring.count(), r.n_requests, r.blocks), (32, 1, 1));
    // the next block's completion is due
    assert!(n.next_due() <= Time((start + (31 + lead) * 48) * TPS));
    // the DSP takes the block; the line falls at the next sampling
    let words: Vec<u16> = (0..32).map(|_| dsp_rd(&mut n, P_RXSR)).collect();
    assert!(words.iter().any(|&w| w != 0), "the noise floor's samples");
    let _ = steps(&mut n, 1);
    assert!(!v2_up(&n));
    // a twin carried mid-window goes on identically
    let mut b = node_off(&bf, &lle_options(), false);
    carry(&mut n, &mut b);
    let _ = steps(&mut n, 2_000);
    let _ = steps(&mut b, 2_000);
    assert_eq!(sections_of(&mut n), sections_of(&mut b));
    let blocks = n.fab().devs().lle().unwrap().mfi.rx.n_blocks;
    assert!(blocks >= 3, "{blocks}");
    // the bit's fall closes the window
    dsp_wr(&mut n, P_RTCCR, 1);
    let _ = steps(&mut n, 1);
    let r = &n.fab().devs().lle().unwrap().mfi.rx;
    assert!(!r.open);
    let _ = steps(&mut n, 3_000);
    assert_eq!(n.fab().devs().lle().unwrap().mfi.rx.n_blocks, blocks);
}

/// The receive chain's delay (`ngfxe_desc::RfPart::rx_delay`, the line `ngfxe_node_upp::lle::air::RxDelay`): on a
/// board whose RF die names one, the window still opens at its strobe, and the noise floor's first block reaches the
/// FIFO and raises vector 2 the delay after its last sample; a twin carried with blocks on their way goes on
/// identically; the bit's fall drops what is on its way, and no request follows. The board with no delay (a Helgo's)
/// has no line and no `mfi.delay` section, and raises the request at the block's last sample.
#[test]
fn a_block_reaches_the_fifo_the_receive_delay_after_its_last_sample() {
    const QB: u16 = 104;
    // a quarter bit is 24 machine ticks on the board's clocks
    let ticks = u64::from(QB) * 24;
    let lead = ngfxe_ip_upp::mfi::FIRST_SAMPLE;
    for delay in [None, Some(QB)] {
        let mut bf = facts(BOARD);
        let rf_part = bf.rf.as_ref().unwrap().expect("the board fits an RF die");
        bf.rf = Ok(Some(ngfxe_node_upp::board::RfFacts {
            rx_delay: delay,
            ..rf_part
        }));
        let mut n = node_off(&bf, &lle_options(), false);
        let line = |n: &UppNode| n.fab().devs().lle().unwrap().rx_delay.as_deref().cloned();
        assert_eq!(line(&n).is_some(), delay.is_some(), "the line, with a delay only");
        let has_section = n.sections().iter().any(|d| d.name.to_string().contains("mfi.delay"));
        assert_eq!(has_section, delay.is_some(), "its section, with a delay only");
        dsp_wr(&mut n, P_FTCLR, 4_999);
        dsp_wr(&mut n, P_RTR, 200);
        dsp_wr(&mut n, P_RTCSR, 1);
        let open = |n: &UppNode| n.fab().devs().lle().unwrap().mfi.rx.open;
        let start = step_until(&mut n, 20_000, open).expect("the window opens");
        // the first block's last sample, `FIRST_SAMPLE` periods after the strobe and 15 more
        let last = start + (15 + lead) * 48;
        let first = step_until(&mut n, 8_000, v2_up).expect("the first request");
        assert_eq!(first, last + delay.map_or(0, |_| ticks), "{delay:?}");
        let r = &n.fab().devs().lle().unwrap().mfi.rx;
        assert_eq!((r.ring.count(), r.n_requests), (32, 1), "{delay:?}");
        if delay.is_some() {
            // the window has completed the blocks of the delay meanwhile, and they are on their way
            let d = line(&n).unwrap();
            assert_eq!(u64::from(d.n), ticks / (16 * 48), "{d:?}");
            assert_eq!(r.blocks, 1 + u64::from(d.n));
        }
        let _ = (0..32).map(|_| dsp_rd(&mut n, P_RXSR)).count();
        // a twin carried with blocks on their way goes on identically
        let mut b = node_off(&bf, &lle_options(), false);
        carry(&mut n, &mut b);
        let _ = steps(&mut n, 2_000);
        let _ = steps(&mut b, 2_000);
        assert_eq!(sections_of(&mut n), sections_of(&mut b), "{delay:?}");
        // the bit's fall: what is on its way is dropped, and no request follows
        dsp_wr(&mut n, P_RTCCR, 1);
        let _ = steps(&mut n, 1);
        let requests = n.fab().devs().lle().unwrap().mfi.rx.n_requests;
        let on_way = line(&n).map(|d| (d.n, d.n_dropped));
        let _ = steps(&mut n, ticks + 3_000);
        assert_eq!(n.fab().devs().lle().unwrap().mfi.rx.n_requests, requests, "{delay:?}");
        if let Some((n_on_way, dropped)) = on_way {
            assert_eq!(n_on_way, 0);
            assert!(dropped > 0, "the blocks on their way at the close");
        }
    }
}

// --- the RF front end (`ngfxe_node_upp::lle::rf`) ---------------------------------------------------------

/// SCU's ports (`o = 2p` from `0x06010700`): `SCUAR`, `SCULDR`, `SCUHDR`, `SCUDLR`.
const P_SCUAR: u16 = 0x8381;

const P_SCULDR: u16 = 0x8382;

const P_SCUHDR: u16 = 0x8383;

const P_SCUDLR: u16 = 0x8384;

/// MFI's SIO-A ports (`o = 2p` from `0x06010900`): `MFISIOAAR`, `MFISIOALDR`, `MFISIOADLR`.
const P_SIOAAR: u16 = 0x8490;

const P_SIOALDR: u16 = 0x8491;

const P_SIOADLR: u16 = 0x8493;

/// `CTSITTR`, `CTSITSTR` as DSP ports.
const P_TTR: u16 = 0x8059;

const P_TSTR: u16 = 0x805A;

/// PUP's GenIO bank-0 set and clear registers (the MCU's).
const PUP_SET: u32 = 0x0601_0202;

const PUP_CLR: u32 = 0x0601_0204;

/// The board's RF die: a Helgo on this board.
fn helgo_of(n: &UppNode) -> &ngfxe_part_rf::Helgo {
    let die = n.fab().devs().lle().unwrap().rf.die.as_deref();
    die.and_then(RfDie::helgo).expect("a Helgo")
}

/// Sends a frame on the RF bus as the builds' code does (`ngfxe_ip_upp::scu`); returns a read's answer.
fn rf(n: &mut UppNode, addr: u8, bits: u8, data: u32) -> u32 {
    assert_eq!(dsp_rd(n, P_SCUAR) & 0x1000, 0x1000, "idle");
    dsp_wr(n, P_SCUDLR, u16::from(bits - 1));
    if addr & 1 == 0 {
        dsp_wr(n, P_SCUHDR, (data >> 16) as u16);
        dsp_wr(n, P_SCULDR, data as u16);
    }
    dsp_wr(n, P_SCUAR, 0x0400 | u16::from(addr));
    assert_eq!(dsp_rd(n, P_SCUAR) & 0x1000, 0x1000, "idle at once");
    (u32::from(dsp_rd(n, P_SCUHDR)) << 16) | u32::from(dsp_rd(n, P_SCULDR))
}

/// Sends a frame on DBUS as the builds' SIO-A routines do; returns a read's answer.
fn dbus(n: &mut UppNode, addr: u8, bits: u8, data: u16) -> u16 {
    dsp_wr(n, P_SIOADLR, u16::from(bits - 1));
    if addr & 1 == 0 {
        dsp_wr(n, P_SIOALDR, data);
    }
    dsp_wr(n, P_SIOAAR, 0x0200 | u16::from(addr));
    assert_eq!(dsp_rd(n, P_SIOAAR) & 0x1000, 0x1000, "idle at once");
    dsp_rd(n, P_SIOALDR)
}

/// In LLE mode the DSP's serial units reach the board's RF die and the UEM's DBUS target; the sections carry both.
#[test]
fn the_serial_units_reach_the_rf_die_and_the_uems_dbus_target() {
    use ngfxe_part_rf::helgo::{Band, synth_transfer};
    let bf = facts(BOARD);
    let rf_part = bf.rf.as_ref().unwrap().expect("the board fits an RF die");
    assert_eq!(
        (rf_part.part, rf_part.model, rf_part.version),
        ("HELGO73A", "helgo", 0x0A)
    );
    assert_eq!(rf_part.reset, Some((6, true)));
    let mut n = node(&bf, &lle_options(), false);
    // the version at boot (the code keeps bits 15-12)
    assert_eq!(rf(&mut n, 0x1D, 16, 0), 0xA000);
    // ARFCN 37 of GSM900: the VCO at 4 x 942.4 MHz (N 9424); the band as the RX FSM writes it
    let (addr, data) = synth_transfer(9424);
    let _ = rf(&mut n, addr, 16, data);
    let _ = rf(&mut n, 2 << 1, 16, 0x6801);
    let _ = rf(&mut n, 22 << 1, 22, 0x000C_5C00);
    let h = helgo_of(&n);
    assert_eq!(h.tuned(), Some((Band::Gsm900, 37)));
    assert_eq!(h.reg(22), Some(0x000C_5C00), "22 bits");
    assert_eq!((h.transfers(), h.n_width), ((3, 1), 0));
    // DBUS: register 1 in 8 bits, register 13 read back
    let _ = dbus(&mut n, 0x02, 8, 0x06);
    let _ = dbus(&mut n, 0x1A, 16, 0x0100);
    let _ = dbus(&mut n, 0x02, 8, 0x06);
    assert_eq!(
        dbus(&mut n, 0x1B, 16, 0),
        0x0100,
        "register 13, not the last data written"
    );
    let d = &n.fab().devs().lle().unwrap().rf.dbus;
    assert_eq!((d.reg(1), d.reg(13), d.transfers()), (Some(6), Some(0x0100), (3, 1)));
    let mut r = String::new();
    n.write_lle_report(&mut r).unwrap();
    assert!(r.contains("rf.helgo  the RF die (version 10)"), "{r}");
    assert!(r.contains("tuned to GSM900 ARFCN 37"), "{r}");
    assert!(
        r.contains("uem.dbus  the UEM's DBUS target: 3 write(s), 1 read(s)"),
        "{r}"
    );
    // a twin carried from the sections holds the same die and file
    let mut b = node(&bf, &lle_options(), false);
    carry(&mut n, &mut b);
    assert_eq!(sections_of(&mut n), sections_of(&mut b));
    let hb = helgo_of(&b);
    assert_eq!(hb.tuned(), Some((Band::Gsm900, 37)));
}

/// The board with its RF part naming the Mjoelner's model.
fn mjoelner_board() -> BoardFacts {
    let mut bf = facts(BOARD);
    let rf_part = bf.rf.as_ref().unwrap().expect("the board fits an RF die");
    bf.rf = Ok(Some(ngfxe_node_upp::board::RfFacts {
        part: "MJOELNER",
        model: ngfxe_part_rf::mjoelner::MODEL_KEY,
        ..rf_part
    }));
    bf
}

/// The board's RF die, a Mjoelner.
fn mjoelner_of(n: &UppNode) -> &ngfxe_part_rf::Mjoelner {
    let die = n.fab().devs().lle().unwrap().rf.die.as_deref();
    die.and_then(RfDie::mjoelner).expect("a Mjoelner")
}

/// The RF die seam (`ngfxe_part_rf::RfDie`): a board whose part names the Mjoelner builds that model, which takes the
/// SCU's frames and keeps its own section; a key with no model is refused in words.
#[test]
fn the_board_s_part_picks_the_rf_die_s_model() {
    use ngfxe_part_rf::{Band, mjoelner};
    let mut bf = mjoelner_board();
    let rf_part = facts(BOARD).rf.unwrap().expect("the board fits an RF die");
    let mut n = node(&bf, &lle_options(), false);
    // ARFCN 62 of GSM900 for receiving, the band and a gain as the AGC's words carry them, then the measurement
    let (addr, data) = mjoelner::synth_transfer(9474);
    let _ = rf(&mut n, addr, 16, data);
    let _ = rf(&mut n, mjoelner::REG_GAIN << 1, 16, 0x4800);
    let _ = rf(&mut n, mjoelner::REG_MEASURE << 1, 16, 0x70);
    assert_eq!(rf(&mut n, (mjoelner::REG_MEASURE << 1) | 1, 16, 0) >> 8, 128);
    let die = n.fab().devs().lle().unwrap().rf.die.as_deref().unwrap();
    let m = die.mjoelner().expect("a Mjoelner");
    // 0x4800: EGSM900, the front end on, the field's 0 dB: its 36 dB at the band's level of -7 dB
    assert_eq!((m.rx_tuned(), m.gain()), (Some((Band::Gsm900, 62)), Some(29)));
    assert_eq!((m.transfers(), m.n_width), ((3, 1), 0));
    assert!(die.helgo().is_none());
    let names = sections_of(&mut n)
        .into_iter()
        .map(|(name, _)| name)
        .collect::<Vec<_>>();
    assert!(names.iter().any(|s| s == "rf.mjoelner"), "{names:?}");
    assert!(!names.iter().any(|s| s == "rf.helgo"), "{names:?}");
    // a twin carried from the sections holds the same die
    let mut b = node(&bf, &lle_options(), false);
    carry(&mut n, &mut b);
    let mb = b
        .fab()
        .devs()
        .lle()
        .unwrap()
        .rf
        .die
        .as_deref()
        .and_then(RfDie::mjoelner)
        .cloned();
    assert_eq!(mb.and_then(|m| m.rx_tuned()), Some((Band::Gsm900, 62)));
    // no model for the key
    bf.rf = Ok(Some(ngfxe_node_upp::board::RfFacts {
        part: "HAGAR5",
        model: "hagar",
        ..rf_part
    }));
    let refused = UppNode::build(
        &bf,
        &NodeBuildOptions {
            power_key_held: true,
            trace: None,
        },
        &lle_options(),
        Quiet::on(),
        LaidMedia::one(NOR, vec![0xFFu8; bf.flash_bytes as usize].into_boxed_slice()),
        BootState::at(MCU_PC),
        &Accel::default(),
    )
    .err()
    .expect("refused");
    assert!(
        refused
            .0
            .contains("no model `hagar` in this build for the RF die HAGAR5"),
        "{}",
        refused.0
    );
}

/// The SCU's scheduled command (`SCUSCAR`, `SCUSCLDR`) and the CTSI's `SCSBFTCR`, `CTSIFTC` and `CTSIFTCLR` as DSP
/// ports (`o = 2p`).
const P_SCUSCAR: u16 = 0x8386;

const P_SCUSCLDR: u16 = 0x8388;

const P_SCSBFTCR: u16 = 0x8024;

const P_FTC: u16 = 0x8072;

/// `CTSIIIDR6` as a DSP port: a write of 1 clears its bit (RH-19 06.31's handler acknowledges bit 1 so, `0x019B21`).
const P_IIDR6: u16 = 0x8083;

/// IIDR6 bit 1, the DSP-only source of the `SCSBFTCR` match, pending in the CTSI.
fn scsb_pending(n: &UppNode) -> bool {
    let c = n.fab().devs().ctsi();
    c.pending_of(ngfxe_ip_upp::ctsi::tdma::SCSB_GROUP) & ngfxe_ip_upp::ctsi::tdma::SCSB_BIT != 0
}

/// Queues a scheduled frame as RH-19 06.31's synthesiser routine does (`ngfxe_ip_upp::scu`): the synthesiser word's low
/// 16 bits in `SCUSCLDR`, `0x1E48` with its bits 17-16 in `SCUSCAR`, the time in `SCSBFTCR`.
fn queue_divider(n: &mut UppNode, n_div: u32, ftc: u16) {
    let word = ngfxe_part_rf::mjoelner::synth_transfer(n_div).1;
    dsp_wr(n, P_SCUSCLDR, word as u16);
    dsp_wr(n, P_SCUSCAR, 0x1E48 | (word >> 16) as u16);
    dsp_wr(n, P_SCSBFTCR, ftc);
}

/// The SCU's scheduled frame (`ngfxe_ip_upp::scu::Scu::scheduled`): a divider queued as RH-19's code queues one reaches a
/// Mjoelner at the CTSI's `SCSBFTCR` match, in the step IIDR6 bit 1 rises and not before; an empty `SCUSCAR` sends
/// nothing; a Helgo takes no scheduled frame, the CTSI the same.
#[test]
fn the_scheduled_frame_reaches_the_mjoelner_at_the_scsbftcr_match() {
    use ngfxe_part_rf::{Band, mjoelner};
    let mut n = node(&mjoelner_board(), &lle_options(), false);
    dsp_wr(&mut n, P_FTCLR, 4_999);
    // received on ARFCN 62 of EGSM900 (N 9474), by a frame the code sends at once
    let (addr, data) = mjoelner::synth_transfer(9474);
    let _ = rf(&mut n, addr, 16, data);
    let _ = rf(&mut n, mjoelner::REG_GAIN << 1, 16, 0x4800);
    // the transmit divider of ARFCN 62 (N 9024) queued for quarter bit 300
    queue_divider(&mut n, 9024, 300);
    let mut k = 0;
    while !scsb_pending(&n) {
        assert_eq!(
            mjoelner_of(&n).synth_n(),
            Some(9474),
            "nothing before the match (step {k})"
        );
        let _ = steps(&mut n, 1);
        k += 1;
        assert!(k < 20_000, "no match");
    }
    let m = mjoelner_of(&n);
    assert_eq!(m.synth_n(), Some(9024), "the frame in the match's step");
    assert_eq!((m.tx_tuned(), m.rx_tuned()), (Some((Band::Gsm900, 62)), None));
    assert_eq!((m.n_scheduled, m.transfers()), (1, (3, 0)));
    let ftc = dsp_rd(&mut n, P_FTC);
    assert!((300..=301).contains(&ftc), "at the compare's quarter bit: {ftc}");
    let mut r = String::new();
    n.write_lle_report(&mut r).unwrap();
    assert!(r.contains("3 write(s) (1 scheduled)"), "{r}");
    // the DSP's handler acknowledges and queues the receive divider back for quarter bit 900; then nothing (SCUSCAR 0)
    // for the frame after
    dsp_wr(&mut n, P_IIDR6, ngfxe_ip_upp::ctsi::tdma::SCSB_BIT);
    assert!(!scsb_pending(&n));
    queue_divider(&mut n, 9474, 900);
    let _ = step_until(&mut n, 20_000, scsb_pending).expect("the second match");
    assert_eq!(
        (mjoelner_of(&n).rx_tuned(), mjoelner_of(&n).n_scheduled),
        (Some((Band::Gsm900, 62)), 2)
    );
    dsp_wr(&mut n, P_IIDR6, ngfxe_ip_upp::ctsi::tdma::SCSB_BIT);
    dsp_wr(&mut n, P_SCUSCLDR, 0);
    dsp_wr(&mut n, P_SCUSCAR, 0);
    dsp_wr(&mut n, P_SCSBFTCR, 1_500);
    let _ = step_until(&mut n, 20_000, scsb_pending).expect("the third match");
    assert_eq!(
        (mjoelner_of(&n).synth_n(), mjoelner_of(&n).n_scheduled),
        (Some(9474), 2),
        "nothing queued, nothing sent"
    );
    // a Helgo: the match raises IIDR6 bit 1 the same, and its die takes no frame
    let mut h = node(&facts(BOARD), &lle_options(), false);
    dsp_wr(&mut h, P_FTCLR, 4_999);
    let (addr, data) = ngfxe_part_rf::helgo::synth_transfer(9474);
    let _ = rf(&mut h, addr, 16, data);
    queue_divider(&mut h, 9024, 300);
    let _ = step_until(&mut h, 20_000, scsb_pending).expect("the match");
    assert_eq!(helgo_of(&h).synth_n(), Some(9474), "a Helgo takes no scheduled frame");
    assert_eq!(helgo_of(&h).transfers(), (1, 0));
}

/// The board with a Hugin+ and no reset line to it (`UppPoint::RfBusNoReset`).
fn hugin_board() -> BoardFacts {
    let mut bf = facts(BOARD);
    let rf_part = bf.rf.as_ref().unwrap().expect("the board fits an RF die");
    bf.rf = Ok(Some(ngfxe_node_upp::board::RfFacts {
        part: "HUGIN +",
        model: ngfxe_part_rf::hugin::MODEL_KEY,
        reset: None,
        ..rf_part
    }));
    bf
}

/// The board's RF die, a Hugin+.
fn hugin_of(n: &UppNode) -> &ngfxe_part_rf::Hugin {
    let die = n.fab().devs().lle().unwrap().rf.die.as_deref();
    die.and_then(RfDie::hugin).expect("a Hugin+")
}

/// A Hugin+ on the node: the DSP's 25-bit write sends it a whole word at once, the scheduled slot another at the CTSI's
/// `SCSBFTCR` match and not before; no line holds it in reset; its section carries it.
#[test]
fn a_hugin_takes_whole_words_at_once_and_at_the_scsbftcr_match() {
    use ngfxe_part_rf::{Band, hugin};
    let mut n = node(&hugin_board(), &lle_options(), false);
    dsp_wr(&mut n, P_FTCLR, 4_999);
    let send = |n: &mut UppNode, w: u32| {
        assert_eq!(dsp_rd(n, P_SCUAR) & 0x1000, 0x1000, "idle");
        dsp_wr(n, P_SCUDLR, 24);
        dsp_wr(n, P_SCULDR, w as u16);
        dsp_wr(n, P_SCUHDR, (((w >> 21) << 6) | ((w >> 16) & 0x1F)) as u16);
        dsp_wr(n, P_SCUAR, 0);
    };
    let queue = |n: &mut UppNode, w: u32, ftc: u16| {
        dsp_wr(n, P_SCUSCLDR, w as u16);
        dsp_wr(n, P_SCUSCAR, 0x1E00 | (w >> 16) as u16);
        dsp_wr(n, P_SCSBFTCR, ftc);
    };
    // ARFCN 62 of EGSM900 for receiving, 947.4 MHz, and setting 8 of the AGC in a lower band
    let (rx, tx) = (
        hugin::synth_word(true, false, 9_474),
        hugin::synth_word(false, false, 9_024),
    );
    let gain = 0xC0_28DA;
    send(&mut n, rx);
    send(&mut n, gain);
    let h = hugin_of(&n);
    assert_eq!((h.rx_tuned(), h.gain()), (Some((Band::Gsm900, 62)), Some(21)));
    assert_eq!((h.words(), h.n_addressed), (2, 0));
    queue(&mut n, tx, 300);
    let mut k = 0;
    while !scsb_pending(&n) {
        assert_eq!(hugin_of(&n).words(), 2, "nothing before the match (step {k})");
        let _ = steps(&mut n, 1);
        k += 1;
        assert!(k < 20_000, "no match");
    }
    let h = hugin_of(&n);
    assert_eq!((h.tx_tuned(), h.rx_tuned()), (Some((Band::Gsm900, 62)), None));
    assert_eq!((h.words(), h.n_retunes), (3, 2));
    // GenIO 6 is another part's line on such a board
    n.fab_mut().write(By::Cpu(MCU_PC), 2, PUP_SET, 1 << 6);
    assert_eq!((hugin_of(&n).in_reset, hugin_of(&n).n_resets), (false, 0));
    let names = sections_of(&mut n)
        .into_iter()
        .map(|(name, _)| name)
        .collect::<Vec<_>>();
    assert!(names.iter().any(|s| s == "rf.hugin"), "{names:?}");
    assert!(!names.iter().any(|s| s == "rf.helgo"), "{names:?}");
    let mut b = node(&hugin_board(), &lle_options(), false);
    carry(&mut n, &mut b);
    assert_eq!(hugin_of(&b), hugin_of(&n));
    let mut r = String::new();
    n.write_lle_report(&mut r).unwrap();
    assert!(r.contains("rf.hugin  the RF die: 3 word(s)"), "{r}");
}

/// GenIO 6 high holds the RF die in reset (the board's `UppPoint::RfBus`): its registers clear and reads get no answer
/// until the line falls.
#[test]
fn genio_6_resets_the_rf_die() {
    let bf = facts(BOARD);
    let mut n = node(&bf, &lle_options(), false);
    let (addr, data) = ngfxe_part_rf::helgo::synth_transfer(9214);
    let _ = rf(&mut n, addr, 16, data);
    let helgo = |n: &UppNode| helgo_of(n).clone();
    assert_eq!(helgo(&n).synth_n(), Some(9214));
    n.fab_mut().write(By::Cpu(MCU_PC), 2, PUP_SET, 1 << 6);
    assert!(helgo(&n).in_reset);
    assert_eq!(helgo(&n).synth_n(), None, "cleared");
    assert_eq!(rf(&mut n, 0x1D, 16, 0), 0, "held: no answer");
    n.fab_mut().write(By::Cpu(MCU_PC), 2, PUP_CLR, 1 << 6);
    let h = helgo(&n);
    assert_eq!((h.in_reset, h.n_resets, h.n_ignored), (false, 1, 1));
    assert_eq!(rf(&mut n, 0x1D, 16, 0), 0xA000);
    // another line moves nothing
    n.fab_mut().write(By::Cpu(MCU_PC), 2, PUP_SET, 1 << 7);
    assert!(!helgo(&n).in_reset);
}

/// The CTSI's TX window arms the UEM's burst sample: each window's TX rise at `CTSITTR` reports one burst, and the UEM
/// takes an armed sample (ADCSDR 8, 459 µs) that much later.
#[test]
fn the_tx_window_arms_the_uems_burst_sample() {
    let bf = facts(BOARD);
    let mut n = node(&bf, &lle_options(), false);
    {
        let u = n.fab_mut().devs_mut().uem_mut();
        u.power_mode = ngfxe_pmic_uem::mode::PWR_ON;
        u.reg[0x09] = 8;
    }
    dsp_wr(&mut n, P_FTCLR, 4_999);
    dsp_wr(&mut n, P_TTR, 300);
    dsp_wr(&mut n, P_TSTR, 900);
    let reported = |n: &UppNode| n.fab().devs().lle().unwrap().rf.net.n_tx_bursts;
    let rise = step_until(&mut n, 20_000, |n| reported(n) == 1).expect("the TX window opens");
    let u = n.fab().devs().uem();
    assert_eq!(u.n_tx_bursts, 1);
    let delay = u64::from(ngfxe_pmic_uem::adc_sample_delay_us(8)) * u.ticks_per_second / 1_000_000;
    assert_eq!(
        u.adc_sample_at,
        rise + delay,
        "armed for the burst's start plus ADCSDR's delay"
    );
    assert!(n.next_due() <= Time(u.adc_sample_at * TPS), "the sample is due");
    let taken = step_until(&mut n, delay + 10, |n| n.fab().devs().uem().n_adc_samples == 1).expect("the sample");
    assert_eq!(taken, rise + delay);
    let u = n.fab().devs().uem();
    assert_eq!(u.reg[0x09], 0, "ADCSDR back to 0");
    assert_ne!(u.int_raw1 & 0x1000, 0, "UEMID1R bit 12");
    // the next frame's window is another burst, with nothing armed (a frame: 5,000 quarter bits of 24 ticks)
    let _ = step_until(&mut n, 130_000, |n| reported(n) == 2).expect("the next frame's window");
    assert_eq!(n.fab().devs().uem().n_tx_bursts, 2);
    assert_eq!(n.fab().devs().uem().n_adc_samples, 1);
    // negative control: a window closing at the edge it opens at is no burst, though the engine counts the rise
    let tx_on = |n: &UppNode| n.fab().devs().ctsi().tdma_outputs().unwrap().0 & 1 != 0;
    let _ = step_until(&mut n, 130_000, |n| !tx_on(n)).expect("the window closes");
    dsp_wr(&mut n, P_TSTR, 300);
    let rises = |n: &UppNode| n.fab().devs().ctsi().dsp_half().unwrap().tdma.rises[0];
    let r0 = rises(&n);
    let _ = step_until(&mut n, 130_000, |n| rises(n) == r0 + 1).expect("the next frame's edge");
    let _ = steps(&mut n, 10);
    assert_eq!(reported(&n), 2, "no burst");
    assert_eq!(n.fab().devs().uem().n_tx_bursts, 2);
}

// The RX FSM and the cell's air ------------------------------------------------------------------------

/// MFI's FSM ports (`o = 2p` from `0x06010900`): `MFIFPRAR`, `MFIRXPTR`, `MFIFSMCR`.
const P_FPRAR: u16 = 0x849F;

const P_RXPTR: u16 = 0x8495;

const P_FSMCR: u16 = 0x84A6;

/// Writes an RX program entry as the builds' code does: its address, then its low and high halfwords.
fn entry(n: &mut UppNode, at: u16, w: u32) {
    dsp_wr(n, P_FPRAR, at);
    dsp_wr(n, P_RXPTR, w as u16);
    dsp_wr(n, P_RXPTR, (w >> 16) as u16);
}

/// An RF-bus write of `data` to the die's register `reg` (`ngfxe_ip_upp::mfi::fsm`'s layout).
const fn rf_entry(reg: u32, data: u32) -> u32 {
    (1 << 31) | (1 << 27) | (reg << 21) | (data << 5) | 0x1E
}

/// A wait of `clocks` system clocks.
const fn wait_entry(clocks: u32) -> u32 {
    (clocks << 5) | 0x0B
}

/// An event with id `id`.
const fn event_entry(id: u32) -> u32 {
    (id << 21) | 0x07
}

/// A window's program in the builds' shape: the band at the start, then an event where the run waits for the RX strobe;
/// from it 5 quarter bits to the pre-measure's gain (the LNA alone), 128 more to `gain`.
fn window_program(n: &mut UppNode, band: u32, gain: u32) {
    let program = [
        rf_entry(2, band),
        wait_entry(24),
        event_entry(1),
        wait_entry(60),
        rf_entry(13, 0x8000),
        wait_entry(1_536),
        rf_entry(13, gain),
        event_entry(1),
    ];
    for (k, w) in program.into_iter().enumerate() {
        entry(n, k as u16, w);
    }
}

/// The RF die as it stands.
fn die(n: &UppNode) -> ngfxe_part_rf::Helgo {
    helgo_of(n).clone()
}

/// The RX FSM (`ngfxe_ip_upp::mfi::fsm`): `MFIFSMCR` bit 10 starts it and sends the band at once, the gains reach the
/// die after their waits from the RX strobe, to the step, and bit 2 stops it.
#[test]
fn the_rx_fsm_sends_the_band_at_its_start_and_the_gains_from_the_strobe() {
    use ngfxe_part_rf::helgo::Band;
    let bf = facts(BOARD);
    let mut n = node(&bf, &lle_options(), false);
    window_program(&mut n, 0x6801, 0x8005);
    let fsm = |n: &UppNode| n.fab().devs().lle().unwrap().mfi.fsm.clone();
    assert_eq!(fsm(&n).program[4], rf_entry(13, 0x8000), "the low half first");
    dsp_wr(&mut n, P_FSMCR, 0x0400);
    let _ = steps(&mut n, 1);
    assert_eq!(die(&n).band(), Some(Band::Gsm900), "the band at the start");
    assert_eq!(die(&n).gain(), None, "no gain word before the strobe");
    let _ = steps(&mut n, 100);
    assert_eq!(fsm(&n).rx, ngfxe_ip_upp::mfi::fsm::RX_STROBE, "waiting at the event");
    // the window: the strobe sends the run on
    dsp_wr(&mut n, P_FTCLR, 4_999);
    dsp_wr(&mut n, P_RTR, 200);
    dsp_wr(&mut n, P_RTCSR, 1);
    let open = |n: &UppNode| n.fab().devs().lle().unwrap().mfi.rx.open;
    let strobe = step_until(&mut n, 20_000, open).expect("the window opens");
    // 60 system clocks, 120 machine ticks, to the LNA's gain: 25 dB in GSM900
    let first = step_until(&mut n, 1_000, |n| die(n).gain().is_some()).unwrap();
    assert_eq!((first - strobe, die(&n).gain()), (120, Some(25)));
    // 1,536 more, 3,072 ticks, to the AGC's gain: the LNA and baseband code 5, 55 dB
    let second = step_until(&mut n, 10_000, |n| die(n).gain() == Some(55)).unwrap();
    assert_eq!(second - strobe, 120 + 3_072);
    let f = fsm(&n);
    assert_eq!(
        (f.rx, f.n_starts, f.n_rf, f.n_waits, f.n_events, f.n_resumed),
        (ngfxe_ip_upp::mfi::fsm::RX_STROBE, 1, 3, 3, 2, 1)
    );
    // a twin carried from the sections holds the program and the run
    let mut b = node(&bf, &lle_options(), false);
    carry(&mut n, &mut b);
    assert_eq!(sections_of(&mut n), sections_of(&mut b));
    assert_eq!(fsm(&b), fsm(&n));
    dsp_wr(&mut n, P_FSMCR, 0x0004);
    assert_eq!(fsm(&n).rx, ngfxe_ip_upp::mfi::fsm::IDLE);
}

/// Saved while the RX run waits at `WAIT_CLOSE` for its window's close (`ngfxe_ip_upp::mfi::fsm::RX_CLOSE`: a
/// search's window held open over the next frame's strobe): a twin carried from the sections holds the wait as the
/// unbroken node does, goes on at the close with it, through the power-down to the program's end, and every section of
/// the two stays the same at each point.
#[test]
fn a_twin_carried_while_the_run_waits_for_the_close_runs_on_as_the_unbroken_node() {
    use ngfxe_ip_upp::mfi::fsm::{EVENT_END, IDLE, RX_CLOSE, WAIT_CLOSE};
    let bf = facts(BOARD);
    // the measuring program's shape: the band, the strobe's event, the gain, an event, the wait, the power-down
    let program = [
        rf_entry(2, 0x6801),
        event_entry(1),
        wait_entry(60),
        rf_entry(13, 0x8005),
        event_entry(1),
        WAIT_CLOSE,
        rf_entry(13, 0x0025),
        rf_entry(2, 0xFFFF),
        event_entry(0) | EVENT_END,
    ];
    let mut n = node(&bf, &lle_options(), false);
    for (k, w) in program.into_iter().enumerate() {
        entry(&mut n, k as u16, w);
    }
    let fsm = |n: &UppNode| n.fab().devs().lle().unwrap().mfi.fsm.clone();
    let open = |n: &UppNode| n.fab().devs().lle().unwrap().mfi.rx.open;
    dsp_wr(&mut n, P_FSMCR, 0x0400);
    dsp_wr(&mut n, P_FTCLR, 4_999);
    dsp_wr(&mut n, P_RTR, 200);
    dsp_wr(&mut n, P_RTCSR, 1);
    let _ = step_until(&mut n, 20_000, open).expect("the window opens");
    // the next frame's strobe, 5,000 quarter bits on, sends the run on to the wait, the window still open
    let _ = step_until(&mut n, 130_000, |n| fsm(n).rx == RX_CLOSE).expect("the run waits at 0x0180001F");
    assert!(open(&n));
    let mut b = node(&bf, &lle_options(), false);
    carry(&mut n, &mut b);
    assert_eq!(fsm(&b).rx, RX_CLOSE);
    assert_eq!(sections_of(&mut n), sections_of(&mut b));
    // a frame and more on, over the next strobe: both still wait, alike
    let _ = steps(&mut n, 130_000);
    let _ = steps(&mut b, 130_000);
    assert_eq!((fsm(&n).rx, fsm(&n).n_closed), (RX_CLOSE, 0));
    assert_eq!(sections_of(&mut n), sections_of(&mut b));
    // the DSP closes the window: both go on at the close, through the power-down, to the end
    dsp_wr(&mut n, P_RTCCR, 1);
    dsp_wr(&mut b, P_RTCCR, 1);
    let _ = steps(&mut n, 100);
    let _ = steps(&mut b, 100);
    let f = fsm(&n);
    assert_eq!((f.rx, f.n_closed, f.n_ends), (IDLE, 1, 1));
    assert_eq!(fsm(&b), f);
    assert_eq!(sections_of(&mut n), sections_of(&mut b));
}

/// A block's 32 words as `Iq` samples, I then Q.
fn samples(w: &[u16]) -> Vec<ngfxe_um::iq::Iq> {
    w.chunks(2)
        .map(|p| ngfxe_um::iq::Iq {
            i: p[0] as i16,
            q: p[1] as i16,
        })
        .collect()
}

/// Reads `count` blocks as the DSP does: 32 words at each request, each within a block's time and the board's receive
/// delay (its delay line's, `ngfxe_node_upp::lle::air::RxDelay`: the HAGAR 5's 92 quarter bits on the NHM-7).
fn take_blocks(n: &mut UppNode, count: usize) -> Vec<Vec<ngfxe_um::iq::Iq>> {
    let delay = n.fab().devs().lle().unwrap().rx_delay.as_deref().map_or(0, |d| d.ticks);
    let mut out = Vec::new();
    while out.len() < count {
        let _ = step_until(n, 2_000 + delay, v2_up).expect("a block");
        let w: Vec<u16> = (0..32).map(|_| dsp_rd(n, P_RXSR)).collect();
        out.push(samples(&w));
        let _ = steps(n, 1);
    }
    out
}

/// The NHM-7's SCU tunes the HAGAR PLL and its MFI writes the band and gain on the same RF bus.
#[test]
fn the_nhm7_hears_the_cell_through_hagar() {
    let bf = facts("nhm7-0801");
    for (word, delay) in [(0x9054, 0), (0x1054, 16)] {
        let mut n = node(&bf, &lle_options(), false);
        let _ = rf(&mut n, 8 << 1, 16, 0x49C2);
        entry(&mut n, 0, rf_entry(2, word));
        entry(&mut n, 1, rf_entry(13, 0x8019));
        dsp_wr(&mut n, P_FSMCR, 0x0400);
        dsp_wr(&mut n, P_FTCLR, 4_999);
        dsp_wr(&mut n, P_RTR, 200);
        dsp_wr(&mut n, P_RTCSR, 1);
        let open = |n: &UppNode| n.fab().devs().lle().unwrap().mfi.rx.open;
        let strobe = step_until(&mut n, 20_000, open).expect("the window opens");
        let samples = &n.fab().devs().lle().unwrap().mfi.rx;
        assert_eq!(samples.start, strobe + delay * samples.period, "{word:#06x}");
        let _ = take_blocks(&mut n, 4);
        let l = n.fab().devs().lle().unwrap();
        // the HAGAR 5's receive delay: 92 quarter bits of 24 machine ticks
        assert_eq!(l.rx_delay.as_deref().map(|d| d.ticks), Some(92 * 24));
        let Some(RfDie::Hagar(h)) = l.rf.die.as_deref() else {
            panic!("the board fits HAGAR");
        };
        assert_eq!(h.tuned(), Some((ngfxe_part_rf::Band::Gsm900, 62)));
        let rx = &l.cell.as_ref().unwrap().rx;
        assert!(rx.n_burst >= 64 && rx.n_quiet == 0, "{rx:?}");
    }
}

/// The cell's air (`ngfxe_node_upp::lle::air::CellAir`): a window on the die's carrier (ARFCN 62 of GSM900, the default
/// cell's) hears the cell at its level through the FSM's gain, before and after the AGC; the next carrier hears the
/// noise floor.
#[test]
fn the_cell_is_heard_where_the_die_is_tuned_through_its_gain() {
    use ngfxe_node_upp::lle::air::cell_format;
    use ngfxe_part_rf::helgo::synth_transfer;
    use ngfxe_um::iq::Iq;
    use ngfxe_um::level;
    let bf = facts(BOARD);
    let mut n = node(&bf, &lle_options(), false);
    let _ = steps(&mut n, 1);
    // the network's frames, pushed from the first device phase: the next boundary is due
    let bts = |n: &UppNode| n.fab().devs().lle().unwrap().cell.as_deref().unwrap().bts.clone();
    let tpf = bts(&n).layout().ticks_per_frame;
    assert_eq!(tpf, 120_000);
    let boundary = (n.fab().ctx().now / tpf + 1) * tpf;
    assert_eq!(bts(&n).next_due(), Some(boundary));
    assert!(n.next_due() <= Time(boundary * TPS));
    // the die on the cell's carrier: N 9474 (4 x 947.4 MHz), the band by the FSM, the gains after the strobe
    let (addr, data) = synth_transfer(9_474);
    let _ = rf(&mut n, addr, 16, data);
    window_program(&mut n, 0x6801, 0x8005);
    dsp_wr(&mut n, P_FSMCR, 0x0400);
    dsp_wr(&mut n, P_FTCLR, 4_999);
    dsp_wr(&mut n, P_RTR, 200);
    dsp_wr(&mut n, P_RTCSR, 1);
    let open = |n: &UppNode| n.fab().devs().lle().unwrap().mfi.rx.open;
    let _ = step_until(&mut n, 20_000, open).expect("the window opens");
    assert_eq!(die(&n).tuned(), Some((ngfxe_part_rf::helgo::Band::Gsm900, 62)));
    let blocks = take_blocks(&mut n, 12);
    // the cell at -62 dBm, centred at -61.5 in its class: blocks 1-3 through the LNA's 25 dB, 5 on through 55 dB
    // (the first sample 8 periods after the strobe, the AGC's gain 3,192 ticks after it, in block 4)
    let read = |b: &[Vec<Iq>], gain: i32| {
        let all: Vec<Iq> = b.iter().flatten().copied().collect();
        level::window_cdbm(&cell_format(gain), &all).unwrap()
    };
    for got in [read(&blocks[0..3], 25), read(&blocks[4..12], 55)] {
        assert!((got - -6_150).abs() <= 20, "the cell reads {got} cdBm");
    }
    let c = n.fab().devs().lle().unwrap().cell.as_deref().unwrap().rx.clone();
    assert!(c.n_burst >= 12 * 16 && c.n_outside == 0 && c.n_quiet == 0, "{c:?}");
    // a twin carried mid-window goes on identically
    let mut b = node(&bf, &lle_options(), false);
    carry(&mut n, &mut b);
    let _ = steps(&mut n, 3_000);
    let _ = steps(&mut b, 3_000);
    assert_eq!(sections_of(&mut n), sections_of(&mut b));
    // the next carrier (N 9476): the floor through the same 55 dB, NOISE_DBM + 3 dB unfiltered at 2 samples a symbol,
    // after the FIFO's backlog of the cell is drained
    let (addr, data) = synth_transfer(9_476);
    let _ = rf(&mut n, addr, 16, data);
    let backlog = n.fab().devs().lle().unwrap().mfi.rx.ring.count();
    for _ in 0..backlog {
        let _ = dsp_rd(&mut n, P_RXSR);
    }
    let floor: Vec<Iq> = take_blocks(&mut n, 8).into_iter().skip(1).flatten().collect();
    let got = level::window_cdbm(&cell_format(55), &floor).unwrap();
    assert!(
        (got - (100 * ngfxe_um::NOISE_DBM + 301)).abs() <= 60,
        "the floor reads {got} cdBm"
    );
}
