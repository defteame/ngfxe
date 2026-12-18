// SPDX-License-Identifier: MPL-2.0

//! The 6230's self-test parts on its node: the current gauge on the power chip's CBUS lines, the FM tuner on the PDA
//! GPIO's pins, the IrDA transceiver's shutdown on a GENIO line and the Bluetooth module on five, composed from the
//! board's points; and, on 05.50's firmware (`NGFXE_FIRMWARES`), the power-up radio self-test passing unforced. Needs
//! `--features tiku`. No firmware byte is kept.

use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
use ngfxe_emu_core::{AgentId, Diag, DiagEvent, Node, StepNode, Time};
use ngfxe_emu_session::open::tiku::{self, DieBoard, ImageFlag, Nor};
use ngfxe_node_tiku::{TIME_BASE, TikuBuilder, TikuNode, TikuOptions};
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};
use ngfxe_testkit::{Corpus, Root};
use ngfxe_tests::fail;
use ngfxe_tests::tiku::{NOR, V05_50, ZIP, decrypted};

/// Steps run: past the radio self-test's last exchange (its enable lowered at step 9,451,590 \[C:run\]).
const STEPS: u64 = 9_700_000;
/// The registers the pass path leaves: the standby frame from a cleared buffer \[C:fw\].
const STANDBY: [u8; 5] = [0x00, 0x00, 0x00, 0x40, 0x00];

/// A node of `board`'s, its media `media`.
fn build(board: &'static ngfxe_desc::Board, media: LaidMedia) -> Result<TikuNode, Failed> {
    let r = ResolvedNode::of(board, board.step_node.id).ok_or_else(|| fail("the board's node"))?;
    TikuBuilder::build(
        &r,
        &NodeBuildOptions {
            power_key_held: true,
            trace: None,
        },
        &TikuOptions::default(),
        net_off(&TikuOptions::default())?,
        media,
        &Accel::default(),
    )
    .map_err(fail)
}

/// No cell on the air (`--net off`): the network as `ngfxe run` builds it, the radio hearing the noise floor.
fn net_off(k: &TikuOptions) -> Result<Box<dyn ngfxe_bts::Network>, Failed> {
    let w = ngfxe_assembly::WorldOptions {
        cell: None,
        ..ngfxe_assembly::WorldOptions::default()
    };
    let net = ngfxe_assembly::world::tiku_network(&w, k, TIME_BASE.step_hz()).map_err(fail)?;
    Ok(net)
}

/// Each board of the family fits the four parts at its descriptors' points, with their sections: the gauge at CBUS
/// device 4, the tuner, the transceiver powered by its shutdown line's level at reset, the Bluetooth module on its
/// reset, wake-up, RTS, CTS and host wake-up lines (GENIO 15, 13, 22, 16, 12) in reset.
fn the_parts_are_composed() -> Result<(), Failed> {
    let mut boards = 0;
    let (product, _) = ngfxe_catalogue::CATALOGUE
        .build("rh12-v0550")
        .ok_or_else(|| fail("05.50 is not registered"))?;
    {
        for board in product.boards {
            let mut blank = LaidMedia::default();
            blank.media.push(LaidMedium {
                slot: ngfxe_node_tiku::NOR_SLOT,
                bytes: vec![0xFF; NOR.1 as usize].into_boxed_slice(),
            });
            let n = build(board, blank)?;
            let d = &n.fab().d;
            let z = d
                .zocus
                .as_ref()
                .ok_or_else(|| fail(format!("{}: no current gauge", board.id)))?;
            if z.device() != 4 {
                return Err(fail(format!("{}: the gauge at CBUS device {}", board.id, z.device())));
            }
            let t = d
                .tuner
                .as_ref()
                .ok_or_else(|| fail(format!("{}: no tuner", board.id)))?;
            if (t.wr, t.clk, t.data, t.enable) != (22, 24, 25, 40) || t.tuner.enabled() {
                return Err(fail(format!(
                    "{}: the tuner's lines {:?}",
                    board.id,
                    (t.wr, t.clk, t.data, t.enable)
                )));
            }
            let ir = d.ir.ok_or_else(|| fail(format!("{}: no IrDA transceiver", board.id)))?;
            if ir.sd != 23 || !d.accif.ir.powered {
                return Err(fail(format!(
                    "{}: the transceiver's shutdown {} unpowered",
                    board.id, ir.sd
                )));
            }
            let bt =
                d.bt.as_deref()
                    .ok_or_else(|| fail(format!("{}: no Bluetooth module", board.id)))?;
            let p = bt.pins;
            if (p.reset, p.wake, p.rts, p.cts, p.host_wake) != (15, 13, 22, 16, 12) || bt.chip.awake() {
                return Err(fail(format!("{}: the Bluetooth module's lines {p:?}", board.id)));
            }
            let names: Vec<String> = n.sections().iter().map(|s| s.name.to_string()).collect();
            for want in ["zocus", "tea5767", "three_wire", "bc213143a", "lport"] {
                if !names.iter().any(|s| s == want) {
                    return Err(fail(format!("{}: no section {want} in {names:?}", board.id)));
                }
            }
            boards += 1;
        }
    }
    if boards == 0 {
        return Err(fail("no board of the family"));
    }
    Ok(())
}

/// 05.50's radio self-test passes on the node's tuner, and the gauge answers its driver. The self-test (`0x987D6`,
/// steps 5.79 M to 7.40 M): a wake-up frame (`0x7226A`), the presence test (`0x7207C`: `3A AA 60 10 00` written, the
/// PLL word wanted back), then on a pass the standby frame twice (`0x72172`, then the test's). Only the pass path
/// writes its standby frame from a cleared buffer (the fail path, `0x720EA`, writes the presence bytes with STBY set),
/// so [`STANDBY`] after four write frames is the pass path's. No gauge access falls to the CBUS's fault policy or
/// reaches a register without a row.
fn the_radio_self_test_passes(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let (plain, base) = decrypted(fw, &V05_50)?;
    if base != 0 {
        return Err(fail("05.50 does not lie at the flash's base"));
    }
    let (_, b) = ngfxe_catalogue::CATALOGUE
        .build("rh12-v0550")
        .ok_or_else(|| fail("05.50 is not registered"))?;
    let board = b.pins.ok_or_else(|| fail("05.50 has no pins"))?.board;
    let die = DieBoard {
        id: board.id,
        nor: Nor { base: 0, size: NOR.1 },
    };
    let raw = tiku::raw("mcu.bin", &plain, ImageFlag::Firmware, &die).map_err(fail)?;
    let mut media = LaidMedia::default();
    media.media.push(LaidMedium {
        slot: ngfxe_node_tiku::NOR_SLOT,
        bytes: raw.die.into_boxed_slice(),
    });
    let mut n = build(board, media)?;
    let tps = TIME_BASE.master_hz() / TIME_BASE.step_hz();
    let (mut out, mut gauge_faults) = (Vec::<DiagEvent>::new(), 0usize);
    for s in 0..STEPS {
        let end = (s + 1) * tps;
        let _ = n.run_agent(AgentId(0), Time(end));
        n.device_phase(Time(end));
        n.take_diags(&mut out);
        for d in out.drain(..) {
            if let Diag::Line { text, .. } = &d.diag
                && text.contains("no target at device 4")
            {
                gauge_faults += 1;
            }
        }
        if let Some(stop) = n.take_stop() {
            return Err(fail(format!("step {s}: {stop}")));
        }
    }
    let d = &n.fab().d;
    let t = d.tuner.as_ref().unwrap();
    c.eq(
        "the radio self-test's four write frames and four read frames: wake-up, presence, standby twice",
        (
            t.tuner.bus.n_write_frames,
            t.tuner.bus.n_short_frames,
            t.tuner.bus.n_read_frames,
        ),
        (4, 0, 4),
    )?;
    c.eq(
        "the tuner's registers as the pass path leaves them (the standby frame from a cleared buffer)",
        *t.tuner.registers(),
        STANDBY,
    )?;
    c.eq("the bus off after the test", t.tuner.enabled(), false)?;
    let z = d.zocus.as_ref().unwrap();
    c.eq("no gauge access answered by the fault policy", gauge_faults, 0)?;
    c.eq("no gauge register without a row", (z.unknown(), z.refused()), (0, 0))?;
    trial::say(&format!(
        "05.50 to step {STEPS}: tuner frames {} write, {} read, registers {:02X?}; gauge {} reads, {} writes",
        t.tuner.bus.n_write_frames,
        t.tuner.bus.n_read_frames,
        t.tuner.registers(),
        z.reads(),
        z.writes()
    ));
    Ok(())
}

fn main() {
    trial::run(vec![
        Trial::test(
            "tiku: the 6230's self-test parts composed from its boards, no firmware",
            the_parts_are_composed,
        ),
        trial::root_trial(
            "tiku: the 6230's 05.50 power-up radio self-test passing on its tuner",
            Root::Firmwares,
            &[ZIP],
            the_radio_self_test_passes,
        ),
    ]);
}
