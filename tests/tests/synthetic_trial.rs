// SPDX-License-Identifier: MPL-2.0

//! The event-order test's synthetic trial: a 744-byte program generated here (no firmware in git), assembled on board
//! `rm37` as `--board` does, run 1.5 M steps and held to the reference implementation's recorded answers: the folds
//! before and after the first IRQ, the delivery's step, the CTSI and UEM counts, the context's deferred-effect
//! accounting at each snapshot, and the SHA-256 of every snapshot and of the DR4T trace.

use ngfxe_assembly::{AnyNode, BasicRunner};
use ngfxe_digest::sha256_hex;
use ngfxe_emu_machine::{Machine, RunStop};
use ngfxe_emu_session::open::dct4::{self, Signatures, Spec};
use ngfxe_node_upp::config::UppOptions;
use ngfxe_node_upp::inspect::Insides as _;

use ngfxe_emu_testkit::synthetic::synthetic_image;

/// The trial's machine: `--firmware <image> --board rm37 --fold-at 794,795,796,1000,250K,1M --snapshot-at 250K,1M
/// --snapshot-out S --trace S.dr4t`.
fn machine(image: &[u8]) -> ngfxe_assembly::Assembled {
    let mut options = UppOptions::default();
    options.run.fold_at = vec![794, 795, 796, 1000, 250_000, 1_000_000];
    let fill = |req: &mut ngfxe_assembly::Request<'_>| {
        req.knobs = options.into();
        req.die_hash = true;
        req.trace = true;
    };
    *dct4::machine(
        &Spec::firmware("synthetic.img", image),
        Some("rm37"),
        Signatures::default(),
        fill,
    )
    .unwrap_or_else(|e| panic!("the synthetic image assembles on rm37: {e}"))
}

/// A section's payload in a D4SN file.
fn section<'a>(file: &'a [u8], name: &str) -> &'a [u8] {
    let payload = &file[ngfxe_emu_state::d4sn::HEADER_BYTES..];
    for s in ngfxe_emu_state::Framing::new(payload) {
        let s = s.expect("a well-framed registry");
        if s.name == name.as_bytes() {
            return &payload[s.range];
        }
    }
    panic!("no section {name}");
}

/// Runs the trial; returns the snapshots at 250 K, 1 M and the end, the DR4T file, and the machine.
fn run(a: &mut ngfxe_assembly::Assembled) -> (Vec<Vec<u8>>, Vec<u8>, BasicRunner) {
    let m: &mut Machine<AnyNode> = &mut a.machine;
    let mut r = BasicRunner::default();
    let p1 = m.add_point(250_000, None).unwrap();
    let p2 = m.add_point(1_000_000, None).unwrap();
    let mut snaps = Vec::new();
    loop {
        match m.run(&mut r, 1_500_000) {
            RunStop::Point(p) => {
                assert!(p == p1 || p == p2);
                snaps.push(m.snapshot(a.id).expect("a snapshot at a point"));
            }
            RunStop::Reached => break,
            other => panic!("the trial stopped early: {other:?}"),
        }
    }
    snaps.push(m.snapshot(a.id).expect("the end's snapshot"));
    // the header (the machine's two identities) first, then the records
    let mut dr4t = Vec::new();
    if let Some(n) = m.node_mut(0).upp_mut() {
        n.drain_trace(|b| dr4t.extend_from_slice(b));
    }
    (snaps, dr4t, r)
}

#[test]
fn the_image_is_the_recorded_one() {
    assert_eq!(
        sha256_hex(&synthetic_image()).as_str(),
        "83ae0d5488d00f38cbdece998d856c38c9656c90ce82369171877eb29b2f632f",
        "the synthetic image's recorded SHA-256"
    );
}

#[test]
fn the_trial_gives_the_recorded_answers() {
    let img = synthetic_image();
    let mut a = machine(&img);
    let (snaps, dr4t, r) = run(&mut a);
    let n = a.machine.nodes()[0].upp().expect("a UPP node");
    // the folds
    let folds: Vec<(u64, u64)> = n
        .fab()
        .runner()
        .guard
        .points()
        .iter()
        .map(|p| (p.step, if p.taken { p.fold } else { 0 }))
        .collect();
    let f794 = 0x585A_5741_CA54_4D34u64;
    assert_eq!(
        folds,
        [
            (794, f794),
            (795, 0x6FA4_BC41_8A0B_576C),
            (796, 0x1429_77C8_6607_77BC),
            (1000, f794),
            (250_000, f794),
            (1_000_000, f794)
        ],
        "the folds: asleep at 794, at the IRQ vector at 795, entering the handler at 796"
    );
    // the report's counts
    let f = n.fab();
    assert_eq!(
        (f.runner().n_irq_delivered, f.runner().irq_first_step),
        (12, 795),
        "irq delivered=12 first@step=795"
    );
    let c = f.devs().ctsi();
    assert_eq!(
        (c.n_match, c.n_raise, c.n_lower),
        (12, 12, 0),
        "ctsi: matches=12 raises=12 lowers=0"
    );
    assert_eq!(
        (c.n_mcu_stops, c.n_mcu_deep_stops, c.n_mcu_wakes),
        (13, 0, 12),
        "ctsi: mcu-clock stops=13 (deep 0) wakes=12"
    );
    assert_eq!(f.devs().uem().n_wd_reloads, 13, "uem-wdog reloads=13");
    assert_eq!(n.trace_records(), 153, "trace 153 record(s)");
    // the snapshots byte for byte against the reference implementation's files, all 37 sections (the `cpu` section's
    // `cycles`, `nextEvent` and `shifterOperand` included), except sections a golden move changed
    // (`tests/golden/moves/`; `ngfxe snapshot diff` shows them)
    let got: Vec<String> = snaps.iter().map(|s| sha256_hex(s).to_string()).collect();
    assert_eq!(
        got,
        [
            "239bfb92b0ab05a6075731d51b8492a3a5e36ccf8808d056155bb7a219064c7b",
            "312dc395ce0bc7d3cbb0dce27cddd6815166cf7efb4c4cf974548dc1877df0b0",
            "a2dee74663cd5530b522bfc54782fd671cae9be8ded57a399b056502fc89df5b"
        ],
        "the snapshots at 250 K, 1 M and the end"
    );
    // the context's deferred-effect accounting (6/18/26 posted = drained; seq 7/19/27)
    for (s, (posted, seq, pending)) in snaps.iter().zip([(6u64, 7u64, 4u32), (18, 19, 10), (26, 27, 14)]) {
        let ctx = section(s, "ctx");
        let u64_at = |o: usize| u64::from_le_bytes(ctx[o..o + 8].try_into().unwrap());
        // now, steps, the fault policy (a fact), seq, n, the events (8+8+2+2+4 each), then the counters
        assert_eq!(u64_at(24), seq, "the scheduler's seq");
        let n = u32::from_le_bytes(ctx[32..36].try_into().unwrap());
        assert_eq!(n, pending, "the build's watchdog event and the accumulated ones");
        let c = 36 + 24 * n as usize;
        assert_eq!(
            (u64_at(c), u64_at(c + 8)),
            (posted, posted),
            "n_defer_posted = n_defer_drained"
        );
    }
    assert_eq!(
        sha256_hex(&dr4t).as_str(),
        "7378c8b20240718e9684d4cc8578f92d20c1642c4844836c234b3547c2ed9705",
        "the DR4T trace"
    );
    assert!(
        r.stderr().next().is_none(),
        "no stderr line: {:?}",
        r.stderr().collect::<Vec<_>>()
    );
}

/// The same trial with an LST1 window over the first IRQ (`--lstrace-from 780 --lstrace-steps 40`): the trace equals
/// the reference implementation's (35,676,489 bytes: the regions and 40 steps of records), and the window changes no
/// state (the sleep skip it turns off skips only idle steps).
#[test]
fn the_lst1_window_is_the_recorded_one() {
    let img = synthetic_image();
    let mut a = machine(&img);
    a.machine.node_mut(0).upp_mut().expect("a UPP node").trace_lst1(780, 40);
    let (snaps, _, _) = run(&mut a);
    let mut lst1 = Vec::new();
    let n = a.machine.node_mut(0).upp_mut().expect("a UPP node");
    let counts = n.drain_lst1(|b| lst1.extend_from_slice(b));
    assert_eq!(
        counts,
        [20, 19, 1],
        "20 instructions (the MCU asleep for the window's other steps), 19 data accesses, the IRQ's `I`"
    );
    assert_eq!(
        sha256_hex(&lst1).as_str(),
        "c902c78f035fe9b64d108c267a3578634b38e19b69a6a51366c28dfd84c610d2",
        "the LST1 window"
    );
    assert_eq!(
        sha256_hex(snaps.last().expect("the end's snapshot")).as_str(),
        "a2dee74663cd5530b522bfc54782fd671cae9be8ded57a399b056502fc89df5b",
        "the end's snapshot, as without the window"
    );
}
