// SPDX-License-Identifier: MPL-2.0

//! The CTSI's device tests: UEMINT as a level, `irq_active` against `poll_irq`, the MCU clock gate, the saved state
//! and the ports.

use super::*;

/// UEMINT is a level into 0x400: the UEM raises it when an enabled event latches and lowers it when the handlers have
/// cleared the UEM, so the pending bit follows the line. The UEM (`ngfxe-pmic-uem`) is replaced by the raises and
/// lowers it makes.
#[test]
fn test_uemint_is_a_level() {
    let mut f = Fix::new("uemint");
    f.wr16(0x0012, 0x8000);
    assert_eq!(f.ctsi.poll_irq(), ctsi::IRQ_NONE);
    f.raise(UEM_INT); // a press: UEMINT up
    assert_eq!(f.ctsi.poll_irq(), UEM_INT);
    assert!(f.ctsi.irq_active());
    assert_ne!(f.rd16(0x0100) & 0x8000, 0);
    f.wr16(0x0010, 0x8000); // the ISR masks 0x400
    assert!(!f.ctsi.irq_active());
    f.lower(UEM_INT); // the handler cleared the UEM: UEMINT down
    assert_eq!(
        f.rd16(0x0100) & 0x8000,
        0,
        "0x400 drops with UEMINT; the firmware never acks it"
    );
    f.wr16(0x0012, 0x8000);
    assert_eq!(
        f.ctsi.poll_irq(),
        ctsi::IRQ_NONE,
        "a handled UEM interrupt does not re-enter"
    );
    assert!(!f.ctsi.irq_active());
    f.raise(UEM_INT); // an enabled event nobody clears
    f.wr16(0x0010, 0x8000);
    f.wr16(0x0012, 0x8000);
    assert_eq!(f.ctsi.poll_irq(), UEM_INT, "the level, not an edge that fired once");
    f.lower(UEM_INT); // the event masked at the UEM: the line drops
    assert_eq!(f.ctsi.poll_irq(), ctsi::IRQ_NONE);
}

#[test]
fn test_irq_active_matches_poll() {
    let mut f = Fix::new("irq-active");
    for g in 0..7usize {
        for b in 0..16u32 {
            for masked in [false, true] {
                f.ctsi.pending = [0; 7];
                for k in 0..7 {
                    f.ctsi.mask[k] = if k == g && masked { 1 << b } else { 0 };
                }
                f.ctsi.mask[2] |= ctsi::SWINT_MASK;
                if g == 2 {
                    f.ctsi.mask[2] &= !(1 << b);
                }
                if g == 2 && masked {
                    f.ctsi.mask[2] |= 1 << b;
                }
                f.ctsi.pending[g] = 1 << b;
                f.ctsi.immcvr = 0;
                let want = f.ctsi.poll_irq() != ctsi::IRQ_NONE;
                assert_eq!(
                    f.ctsi.irq_active(),
                    want,
                    "irq_active disagrees with poll_irq: g{g} b{b}"
                );
                f.ctsi.immcvr = 1;
                assert!(!f.ctsi.irq_active());
            }
        }
    }
}

#[test]
fn test_mcu_clock_gate() {
    let mut f = Fix::timer("ctsi-mcu-clock");
    assert_eq!(f.rd16(0x0030), ctsi::CC1_RESET);
    assert!(f.ctsi.mcu_clock_on());
    assert!(f.ctsi.mcu_clock_step(0));
    assert_eq!(f.ctsi.n_mcu_stops, 0);
    f.wr16(mask_clear(2), 0x0080);
    f.wr16(ctsi::IMMR, 0x0010);
    f.wr16(ctsi::IMMR, 0x0004);
    f.wr16(ctsi::FMMR, 0x0004);
    f.ctx.now = T_PERIOD;
    let base = f.rd16(ctsi::MTCR);
    f.wr16(ctsi::MTITR, base + 3);
    let t_stop = f.ctx.now;
    f.wr16(0x0032, 0x0010);
    assert!(!f.ctsi.mcu_clock_on());
    assert_eq!(f.rd16(0x0030) & 0x0030, 0);
    assert_eq!(f.ctsi.n_mcu_stops, 1);
    assert_eq!(f.ctsi.n_mcu_deep_stops, 0);
    f.ctx.now = (1 + 2 * DIV) * T_PERIOD;
    f.tick();
    let now = f.ctx.now;
    assert!(!f.ctsi.mcu_clock_step(now));
    assert!(!f.ctsi.mcu_clock_on());
    f.ctx.now = (1 + 3 * DIV) * T_PERIOD;
    f.tick();
    assert_eq!(f.latched2(), 0x0080);
    let now = f.ctx.now;
    assert!(f.ctsi.mcu_clock_step(now), "the OS tick's match wakes a sleeping MCU");
    assert!(f.ctsi.mcu_clock_on());
    assert_eq!(f.rd16(0x0030) & 0x0010, 0x0010);
    assert_eq!(f.ctsi.n_mcu_wakes, 1);
    assert_eq!(f.ctsi.mcu_stopped_ticks, f.ctx.now - t_stop);
    f.wr16(0x0100, 0x0080);
    f.wr16(0x0032, 0x0010);
    f.raise(0x40D);
    let now = f.ctx.now;
    assert!(!f.ctsi.mcu_clock_step(now), "a masked source does not wake");
    f.wr16(ctsi::IMMR, 0x0010);
    f.wr16(mask_clear(2), 0x0004);
    assert_eq!(f.latched2() & 0x0004, 0x0004);
    assert!(!f.ctsi.mcu_clock_step(now), "nor one behind a closed master");
    assert_eq!(f.ctsi.n_mcu_wakes, 1);
    f.wr16(ctsi::IMMR, 0x0004);
    assert!(f.ctsi.mcu_clock_step(now), "the master opening is the wake-up");
    assert_eq!(f.ctsi.n_mcu_wakes, 2);
    f.wr16(0x0100, 0x0004);
    assert!(!f.ctsi.irq_active());
    f.wr16(0x0030, 0x0020);
    f.wr16(0x0032, 0x0010);
    assert_eq!(f.rd16(0x0030) & 0x0030, 0x0020);
    assert_eq!(f.ctsi.n_mcu_stops, 3);
    assert_eq!(f.ctsi.n_mcu_deep_stops, 1);
    assert!(!f.ctsi.mcu_clock_step(now));
    assert_eq!(ctsi::src_lookup(0x009), Some((0, 2)));
    f.wr16(mask_clear(0), 0x0004);
    f.raise(0x009);
    assert!(f.ctsi.fiq_active());
    assert!(!f.ctsi.irq_active());
    assert!(f.ctsi.mcu_clock_step(now), "a FIQ wakes the MCU as an IRQ does");
    assert_eq!(f.rd16(0x0030) & 0x0030, 0x0010);
    assert_eq!(f.ctsi.n_mcu_wakes, 3);
    f.wr16(0x0030, 0x0A80);
    f.wr16(0x0032, 0x0A80);
    assert!(f.ctsi.mcu_clock_on());
    assert_eq!(f.ctsi.n_mcu_stops, 3);
    f.wr16(0x0032, 0x0010);
    f.reset();
    assert!(f.ctsi.mcu_clock_on());
    assert_eq!(f.rd16(0x0030), ctsi::CC1_RESET);
}

#[test]
fn test_ctsi_state_roundtrip() {
    let mut a = Fix::timer("ctsi-state-a");
    let mut b = Fix::timer("ctsi-state-b");
    a.wr16(mask_clear(2), 0x0080);
    a.wr16(ctsi::IMMR, 0x0008);
    a.ctx.now = T_PERIOD;
    let base = a.rd16(ctsi::MTCR);
    a.wr16(ctsi::MTITR, base + 3);
    a.wr16(mask_set(5), 0x0003);
    a.ctx.now = (1 + DIV + 37) * T_PERIOD + 5;
    let _ = a.rd16(ctsi::MTPCR);
    b.ctx.now = a.ctx.now;
    // the round trip: the load consumes exactly, the twin re-saves byte-identically, every state field equal
    let bytes = save(ctsi::SECTION.name, &mut a.ctsi).unwrap();
    load(ctsi::SECTION.name, &mut b.ctsi, &bytes).unwrap();
    assert_eq!(save(ctsi::SECTION.name, &mut b.ctsi).unwrap(), bytes);
    assert_eq!(a.ctsi, b.ctsi);
    let mut diff = 0;
    for _ in 0..4 * DIV {
        a.ctx.now += T_PERIOD;
        b.ctx.now = a.ctx.now;
        a.tick();
        b.tick();
        if a.rd16(ctsi::MTCR) != b.rd16(ctsi::MTCR)
            || a.rd16(ctsi::MTPCR) != b.rd16(ctsi::MTPCR)
            || a.latched2() != b.latched2()
        {
            diff += 1;
        }
    }
    assert_eq!(diff, 0);
    assert_eq!(a.ctsi.n_match, 1);
    assert_eq!(b.ctsi.n_match, 1);
    assert!(b.ctsi.irq_active());
}

/// The section's recorded layout: 483 bytes, the first mark at 218, six facts of 8 bytes each. A machine on another
/// clock refuses it by the fact's name, and a damaged mark names the drift.
#[test]
fn the_section_has_its_recorded_size_and_its_facts_refuse() {
    let mut a = Ctsi::build(&ctsi::CtsiConfig::machine(26_000_000), 0).unwrap();
    let bytes = save(ctsi::SECTION.name, &mut a).unwrap();
    // controller 218 | mark 4 | timer 104 | mark 4 | SCC/RET 34 | call timer 35 + facts 16 + audit 28 + 6 | mark 4 |
    // clock 46
    assert_eq!(bytes.len(), 483);
    assert_eq!(bytes[218..222], 0x4354_0001u32.to_le_bytes());
    let mut other = Ctsi::build(&ctsi::CtsiConfig::machine(13_000_000), 0).unwrap();
    let e = load(ctsi::SECTION.name, &mut other, &bytes).unwrap_err();
    assert!(e.why.contains("the timer's input period"), "{}", e.why);
    // a mark in the wrong place names the drift
    let mut bad = bytes.clone();
    bad[218] ^= 0xFF;
    let mut twin = Ctsi::build(&ctsi::CtsiConfig::machine(26_000_000), 0).unwrap();
    let e = load(ctsi::SECTION.name, &mut twin, &bad).unwrap_err();
    assert!(e.why.contains("mark"), "{}", e.why);
}

/// The calls a register write makes through the ports: the acknowledge, the SIM clock (with the access's time) and the
/// reset path's decode, each the handler's last act; nothing wired (`()`) they go nowhere.
#[test]
fn the_port_calls_are_the_recorded_ones() {
    let mut f = Fix::new("ctsi-hooks");
    f.pc = 0x0134_CF9A;
    f.wr16(pending(2), 0x0004);
    f.ctx.now = 1_000;
    f.wr16(0x002C, 0x0008);
    f.ctx.now = 2_000;
    f.wr16(0x0030, 0x0200);
    f.wr16(ctsi::ARR, 0x0004);
    f.wr16(0x0034, 0x0003); // CC2: no port call
    assert_eq!(
        f.ports.hooks,
        [
            Hook::Ack { group: 2, bits: 0x0004 },
            Hook::Clock {
                now: 1_000,
                sfs: 0x0008,
                cc1: 0x0018
            },
            Hook::Clock {
                now: 2_000,
                sfs: 0x0008,
                cc1: 0x0218
            },
            Hook::Arr {
                pc: 0x0134_CF9A,
                value: 0x0004
            },
        ]
    );
    assert_eq!(f.ctsi.n_arr_writes, 1);
    f.ctsi.set_reset_cause(0x0008);
    assert_eq!(f.rd16(ctsi::ARR), 0x0008);
    f.reset();
    assert_eq!(f.rd16(ctsi::ARR), 0, "a power-up clears the cause");
}

/// The keypad's acknowledge, as the node's adapter filters it: group 2 bit 2.
#[derive(Default)]
struct KeypadAck {
    n: u32,
}

impl AckPort for KeypadAck {
    fn ack(&mut self, group: u32, bits: u16) {
        if group == 2 && bits & 0x0004 != 0 {
            self.n += 1;
        }
    }
}

/// The ports as the node binds them, one adapter per peer ([`ctsi::Ports`]): the keypad's acknowledge, no SIM UART, the
/// DSP's arrivals collected, and the reset latch itself, which latches the software reset a CTSIARR store requests.
#[test]
fn the_ports_reach_each_peer() {
    let mut f = Fix::timer("ctsi-ports");
    let (mut keypad, mut rp, mut arrivals) = (KeypadAck::default(), ResetLatch::new(), RegEvents::default());
    let mut ports = ctsi::Ports {
        ack: &mut keypad,
        sim_clock: (),
        regevent: &mut arrivals,
        resetpath: &mut rp,
    };
    let wr = |f: &mut Fix, ports: &mut dyn CtsiPorts, off, v: u16| {
        let acc = f.access(off, AccessKind::Write);
        let cb = f.ctx.fx.enter_callback(true);
        f.ctsi.write_with(&acc, u32::from(v), &mut f.ctx.fx, ports);
        if f.ctx.fx.leave_callback(cb) {
            f.drain();
        }
    };
    wr(&mut f, &mut ports, pending(2), 0x0004);
    wr(&mut f, &mut ports, pending(2), 0x0001);
    wr(&mut f, &mut ports, pending(3), 0x0004);
    // RET five edges ahead of SCC (0 at reset): the tick eight edges on passes it once
    wr(&mut f, &mut ports, ctsi::RETHR, 0x0000);
    wr(&mut f, &mut ports, ctsi::RETLR, 0x0005);
    f.ctx.now += 32 * 8;
    let now = f.ctx.now;
    f.ctsi.tick(now, &mut f.ctx.fx, &mut ports);
    f.drain();
    f.pc = 0x0117_DEEE;
    wr(&mut f, &mut ports, ctsi::ARR, 0x0008);
    assert_eq!(keypad.n, 1, "only group 2 bit 2 is the keypad's");
    assert_eq!((arrivals.count, arrivals.ret), (1, 0x0_0005));
    assert_eq!(f.ctsi.n_regev, 1);
    let ev = rp.take().expect("CTSIARR's store latched a request");
    assert_eq!((ev.code, ev.pc), (0x0008, 0x0117_DEEE));
    assert!(rp.take().is_none());
}
