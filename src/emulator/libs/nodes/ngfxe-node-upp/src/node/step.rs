// SPDX-License-Identifier: MPL-2.0

//! One step of the MCU agent, items 6-16 (`docs/architecture/machine.md#the-step`). The fast variants (`crate::plain`,
//! `crate::dsp_batch`) share the tripwire, the abort report and item 16's two pieces.

use ngfxe_cpu_arm::{FIQ_LINE, IRQ_LINE};
use ngfxe_emu_core::IrqInputs;
use ngfxe_emu_instruments::panic::PanicKind;

use super::*;

impl UppNode {
    /// One step of the MCU agent, items 6–16. `Stop`, with the count unmoved, when the panic check halts.
    pub(super) fn step(&mut self) -> RunExit {
        let (cpu, f) = (&mut self.cpu, &mut self.fab);
        cpu.settle(f);
        let n = f.cx.steps;
        let now = f.cx.now;
        // the MCU clock gate, and the wake
        let mcu_clock = f.d.ctsi.mcu_clock_step(now);
        if f.lst1.is_some() {
            lst1_window(cpu, f, n);
        }
        let pc = cpu.exec_pc();
        if mcu_clock {
            f.obs.poll.block(pc);
        } else {
            f.obs.poll.sleep();
        }
        // before the instruction, while the registers hold its inputs: --pc-hist, then --watch (r15 = the executing pc)
        if mcu_clock && let Some(p) = f.obs.probe.get_mut() {
            p.pc(pc);
            if p.watch_maybe(pc) {
                let mut g = cpu.core().gprs;
                g[ngfxe_cpu_arm::PC] = pc;
                p.watch_hit(&mut f.cx.fx, pc, n, &g, cpu.cpsr());
            }
        }
        // the fold point (--fold-at)
        if f.run.guard.armed() {
            let g = cpu.core().gprs;
            f.run.guard.step(n, pc, &g, cpu.cpsr());
        }
        if f.panic.at(pc) && self.panic_check(pc, n) {
            return RunExit::Stop;
        }
        let (cpu, f) = (&mut self.cpu, &mut self.fab);
        if mcu_clock && f.nor_busy() {
            nor_tripwire(cpu, f, pc, n, now);
        }
        // the CPU tripwire, the LST1 `S` record, the instruction and an abort's `A` or `P` record
        if mcu_clock {
            let r = cpu.traced_step(f, n);
            if r != StepResult::Ran {
                report_cpu_abort(cpu, f);
            }
        }
        // after the instruction: --swi-log, then --watch-pc
        if mcu_clock && let Some(s) = f.swi.as_mut() {
            let b = cpu.binding();
            let e = &b.last_swi;
            let core = SwiCore {
                n_swi: b.n_swi,
                last: SwiEntry {
                    seq: e.seq,
                    pc: e.pc,
                    imm: e.imm,
                    r0: e.r0,
                    r1: e.r1,
                    ret: e.ret,
                    mode: e.mode,
                    thumb: e.thumb,
                },
                exec_pc: cpu.exec_pc(),
                cpsr: cpu.cpsr(),
                thumb: cpu.is_thumb(),
                r0: cpu.gpr(0),
            };
            let peek = SpacePeek {
                view: &f.view,
                stores: &f.stores,
            };
            s.step(&mut f.cx.fx, &core, n, &peek);
        }
        if f.sw.watch_pc != 0 && !f.run.watch_hit && cpu.exec_pc() == f.sw.watch_pc {
            f.run.watch_regs = cpu.core().gprs;
            f.run.watch_at = n;
            f.run.watch_hit = true;
        }
        // item 16: the I-bit observer, the count, the delivery
        step_ibit(cpu, f, n);
        f.cx.steps = n.wrapping_add(1);
        cpu.set_steps(f.cx.steps);
        step_deliver(cpu, f);
        f.take_trace();
        RunExit::Limit
    }

    /// The panic check: prints the capture's lines (stdout, unless `--quiet`) and notes the reset reason on the reset
    /// path. Returns whether the run halts before the instruction.
    fn panic_check(&mut self, pc: u32, n: u64) -> bool {
        let (cpu, f) = (&self.cpu, &mut *self.fab);
        let core = cpu.core();
        let regs = PanicRegs {
            pc,
            r0: core.gprs[0],
            r1: core.gprs[1],
            r2: core.gprs[2],
            sp: core.gprs[ngfxe_cpu_arm::SP],
            lr: core.gprs[ngfxe_cpu_arm::LR],
            cpsr: cpu.cpsr(),
        };
        let peek = SpacePeek {
            view: &f.view,
            stores: &f.stores,
        };
        let Some(hit) = f.panic.check(&regs, &peek, n) else {
            return false;
        };
        if !f.sw.quiet {
            for l in &hit.lines {
                f.line(Stream::Stdout, format_args!("{l}"));
            }
        }
        if let Some(r) = hit.note_reason {
            f.d.resetpath.latch.note_reason(r);
        }
        // an assert or an unplanned reset is a failure the rewind ring can go back before
        if f.sw.rewind
            && let Some(what) = hit.rewind_what
        {
            let restarts = hit.restarts;
            let reset = hit.kind == PanicKind::Reset && !restarts;
            f.cx.fx.diag(Diag::Rewind {
                what,
                step: n,
                reset,
                restarts,
            });
        }
        hit.halt
    }
}

/// Opens the LST1 window at the top of its first step, with the view's regions (and bytes, where backed) and the
/// registers; closes it when its length has run.
fn lst1_window(cpu: &Arm7tdmi<Arm7tdmiBe32, Fab>, f: &mut Fab, n: u64) {
    let Some(l) = f.lst1.as_mut() else { return };
    if l.opens_at(n) {
        let stores = &f.stores;
        let regions: Vec<Lst1RegionRef<'_>> = f
            .view
            .regions()
            .iter()
            .map(|r| Lst1RegionRef {
                base: r.base,
                size: r.size,
                kind: u32::from(r.kind.0),
                exec_ok: r.exec_ok,
                alias_delta: r.alias_delta,
                writable: r.writable,
                name: r.name,
                bytes: r.backing.and_then(|b| {
                    let at = b.offset as usize;
                    stores.bytes(b.store).get(at..at.checked_add(r.size as usize)?)
                }),
            })
            .collect();
        l.open(Lst1Writer::open(&regions, cpu), n);
    }
    l.close_at(n);
}

/// Item 16's I-bit observer: with interrupt delivery on, a change of CPSR.I records the exec pc (and lr on a set) at
/// step `n`, before the count moves.
#[inline(always)]
pub(crate) fn step_ibit(cpu: &Arm7tdmi<Arm7tdmiBe32, Fab>, f: &mut Fab, n: u64) {
    if !f.sw.irq_deliver {
        return;
    }
    let i_now = i32::from(cpu.cpsr() & ngfxe_cpu_arm::psr::I != 0);
    if f.run.i_prev >= 0 && i_now != f.run.i_prev {
        ibit_moved(cpu, f, n, i_now);
    }
    f.run.i_prev = i_now;
}

/// Records an I-bit change.
#[cold]
#[inline(never)]
fn ibit_moved(cpu: &Arm7tdmi<Arm7tdmiBe32, Fab>, f: &mut Fab, n: u64, i_now: i32) {
    if i_now != 0 {
        f.run.i_set_pc = cpu.exec_pc();
        f.run.i_set_lr = cpu.gpr(ngfxe_cpu_arm::LR);
        f.run.i_set_step = n;
        f.run.n_i_set += 1;
    } else {
        f.run.i_clr_pc = cpu.exec_pc();
        f.run.i_clr_step = n;
        f.run.n_i_clr += 1;
    }
}

/// Item 16's delivery, after the count moves: the CTSI's lines ([`Fab::lines`]), FIQ first, then IRQ against the CPSR
/// the FIQ entry left.
#[inline(always)]
pub(crate) fn step_deliver(cpu: &mut Arm7tdmi<Arm7tdmiBe32, Fab>, f: &mut Fab) {
    if !f.sw.irq_deliver {
        return;
    }
    let (irq, fiq) = f.lines();
    if irq || fiq {
        let mut lines = IrqInputs::NONE;
        lines.set(IRQ_LINE, irq);
        lines.set(FIQ_LINE, fiq);
        let _ = cpu.deliver(f, lines);
    }
}

/// The NOR tripwire: counts a fetch while the die answers status (reporting the first eight), and a fetch from another
/// bank while one works. Out of line to keep the plain step small (a busy die is rare).
#[inline(never)]
pub(crate) fn nor_tripwire(cpu: &Arm7tdmi<Arm7tdmiBe32, Fab>, f: &mut Fab, pc: u32, n: u64, now: u64) {
    let nf = f.d.nor.fetch(pc, now);
    if nf == NorFetch::Array && f.d.nor.nor.op != nor::die::op::NONE {
        f.run.n_nor_rww_fetch += 1;
    }
    if nf == NorFetch::Status {
        let k = f.run.n_nor_bad_fetch;
        f.run.n_nor_bad_fetch += 1;
        if k < 8 {
            let die = &f.d.nor.nor;
            let text = format!(
                "[nor] FETCH at 0x{pc:08X} lr=0x{:08X} cpsr=0x{:08X} while the die is not answering the array (op={} \
                 mode={} suspended={} busy_until={} now={now}) step {n}",
                cpu.gpr(ngfxe_cpu_arm::LR),
                cpu.cpsr(),
                die.op,
                die.mode,
                i32::from(die.suspended),
                die.busy_until
            );
            f.line(Stream::Stderr, format_args!("{text}"));
        }
    }
}

/// Reports the first eight aborts the CPU takes.
pub(crate) fn report_cpu_abort(cpu: &Arm7tdmi<Arm7tdmiBe32, Fab>, f: &mut Fab) {
    let b = cpu.binding();
    let n = b.n_dabt + b.n_pabt;
    if n > 8 {
        if n == 9 {
            f.line(
                Stream::Stdout,
                format_args!("abort     ... more not printed (counted in the `aborts` line at the end)"),
            );
        }
        return;
    }
    let a = &b.last_abort;
    let mode = cpu_mode_str(a.mode);
    let state = if a.thumb { "Thumb" } else { "ARM" };
    let text = if a.prefetch {
        format!(
            "pabt      step {}, fetch 0x{:08X} ({state}, {mode} mode) -- {}: the prefetch abort is taken, LR 0x{:08X}, \
             vector 0x0C",
            a.step,
            a.pc,
            a.source.as_str(),
            a.pc.wrapping_add(4)
        )
    } else {
        format!(
            "abort     step {}, {} 0x{:08X} at pc 0x{:08X} ({} byte(s), {state}, {mode} mode) -- {}: the data abort is \
             taken, LR 0x{:08X}, vector 0x10",
            a.step,
            if a.is_write { "write" } else { "read" },
            a.addr,
            a.pc,
            a.size,
            a.source.as_str(),
            a.pc.wrapping_add(8)
        )
    };
    f.line(Stream::Stdout, format_args!("{text}"));
    // each is a failure the rewind ring can go back before
    if f.sw.rewind {
        let what = if a.prefetch { "prefetch abort" } else { "data abort" };
        let step = a.step;
        f.cx.fx.diag(Diag::Rewind {
            what: String::from(what),
            step,
            reset: false,
            restarts: false,
        });
    }
}

/// The abort report's name for CPU mode `mode` (its low five bits).
const fn cpu_mode_str(mode: u8) -> &'static str {
    match mode & 0x1F {
        0x10 => "User",
        0x11 => "FIQ",
        0x12 => "IRQ",
        0x13 => "Supervisor",
        0x17 => "Abort",
        0x1B => "Undefined",
        0x1F => "System",
        _ => "an invalid",
    }
}
