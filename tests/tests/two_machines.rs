// SPDX-License-Identifier: MPL-2.0

//! Two assembled machines in one process share no mutable state: the synthetic program on two boards and a twin,
//! interleaved one step at a time, ends where it ends alone (every section's bytes, and the fold). The twin folds
//! alike, the other board's machine does not.

use ngfxe_assembly::{Assembled, BasicRunner};
use ngfxe_emu_machine::RunStop;
use ngfxe_emu_session::open::dct4::{self, Signatures, Spec};

use ngfxe_emu_testkit::synthetic;

/// The synthetic image on `board`, opened as the session opens it.
fn machine(image: &[u8], board: &'static str) -> Assembled {
    *dct4::machine(
        &Spec::firmware("synthetic.img", image),
        Some(board),
        Signatures::default(),
        |_| {},
    )
    .unwrap_or_else(|e| panic!("the synthetic image assembles on {board}: {e}"))
}

/// One step.
fn step(a: &mut Assembled, r: &mut BasicRunner) {
    let at = a.machine.steps() + 1;
    assert_eq!(a.machine.run(r, at), RunStop::Reached);
}

/// The boot-guard fold of the machine's CPU as it stands (`{exec pc, r0-r15, CPSR}`).
fn fold(a: &Assembled) -> u64 {
    let n = a.machine.nodes()[0].upp().expect("a UPP node");
    let cpu = n.cpu();
    ngfxe_digest::fold::boot_guard(cpu.exec_pc(), &cpu.core().gprs, cpu.cpsr())
}

#[test]
fn interleaved_machines_end_where_each_ends_alone() {
    const STEPS: u64 = 3000;
    let img = synthetic::synthetic_image();
    let (mut a, mut b, mut c) = (machine(&img, "rm37"), machine(&img, "rh20-0901"), machine(&img, "rm37"));
    let (mut ra, mut rb, mut rc) = (BasicRunner::default(), BasicRunner::default(), BasicRunner::default());
    assert_eq!(
        fold(&a),
        fold(&b),
        "the same program at reset: the reset state is a control, not a confound"
    );
    // interleaved, one step at a time: any shared state is written by the others between each machine's own steps
    for _ in 0..STEPS {
        step(&mut a, &mut ra);
        step(&mut b, &mut rb);
        step(&mut c, &mut rc);
    }
    // alone
    let mut solo = machine(&img, "rm37");
    let mut rs = BasicRunner::default();
    assert_eq!(solo.machine.run(&mut rs, STEPS), RunStop::Reached);
    for m in [&a, &b, &c, &solo] {
        assert_eq!(m.machine.steps(), STEPS);
    }
    let snap = |m: &mut Assembled| {
        let id = m.id;
        m.machine.snapshot(id).expect("a snapshot")
    };
    let (sa, sc, ss) = (snap(&mut a), snap(&mut c), snap(&mut solo));
    assert!(sa == ss, "the interleaved machine ends where it ends alone");
    assert!(
        sa == sc,
        "the same program on the same board in two machines ends alike"
    );
    assert_eq!(fold(&a), fold(&c));
    assert_ne!(
        (a.id.machine_config, fold(&a)),
        (b.id.machine_config, fold(&b)),
        "two boards are two machines"
    );
}
