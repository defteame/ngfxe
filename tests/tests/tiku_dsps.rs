// SPDX-License-Identifier: MPL-2.0

//! The 6230's two DSPs on their own code (two Lead3 agents), on 05.50's firmware (`NGFXE_FIRMWARES`) laid raw. Needs
//! `--features tiku`. The step of each mark is printed, not pinned, so a longer boot moves only those. No firmware
//! byte is kept.

use ngfxe_cpu_c55x::{C55xBus, Lead3};
use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::{Accel, LaidMedia, LaidMedium, NodeBuildOptions};
use ngfxe_emu_core::{Node as _, Origin};
use ngfxe_emu_machine::{Fire, Flow, Machine, MachineConfig, RunStop, Runner};
use ngfxe_emu_session::open::tiku::{self, DieBoard, ImageFlag, Nor};
use ngfxe_emu_state::d4sn::SnapId;
use ngfxe_fw_mcu::tiku::dsp::{self, Handover, Slot, Window};
use ngfxe_ip_upp::dspmif::tiku::held;
use ngfxe_node_tiku::fabric::Fab;
use ngfxe_node_tiku::{TIME_BASE, TikuBuilder, TikuNode, TikuOptions};
use ngfxe_subsys_lead3::instance::{DspAccess, DspAccessKind};
use ngfxe_subsys_lead3::run::{DspObserver, DspStep};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_testkit::{Corpus, Root};
use ngfxe_tests::fail;
use ngfxe_tests::session::sections_differing;
use ngfxe_tests::tiku::{NOR, V05_50, ZIP, decrypted};

type M = Machine<TikuNode>;

/// The DSPs, in the node's order.
const DSPS: [&str; 2] = ["cdsp", "adsp"];
/// The tools' slots, in the node's order.
const SLOTS: [Slot; 2] = [Slot::Cdsp, Slot::Adsp];
/// The steps a run takes at most to reach each mark: past both DSPs' release (about step 20.29 M on 05.50) and their
/// first `IDLE` under the node's timing (about 23.06 M) \[C:run\].
const BY: u64 = 30_000_000;
/// Steps per chunk; the trial looks between chunks.
const CHUNK: u64 = 2_000;
/// How many first pcs a DSP's observer keeps.
const FIRSTS: usize = 8;
/// Each DSP's descriptor data word, the C-DSP's first \[C:fw\].
const DESCRIPTOR: [u32; 2] = [0x40_8200, 0x40_FF80];

/// A runner that does nothing at the cadences.
struct Quiet;

impl Runner<TikuNode> for Quiet {
    fn fire(&mut self, _: &mut [TikuNode], _: &mut Fire<'_>) -> Flow {
        Flow::Go
    }
}

/// A DSP's first steps: the pc after each.
#[derive(Default)]
struct Firsts {
    pcs: std::sync::Arc<std::sync::Mutex<Vec<u32>>>,
}

impl DspObserver<Fab> for Firsts {
    fn step(&mut self, core: &Lead3<Fab>, _: &Fab, _: &[DspAccess], how: DspStep) {
        let mut p = self.pcs.lock().unwrap();
        if how == DspStep::Ran && p.len() < FIRSTS {
            p.push(core.regs().pc);
        }
    }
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

/// 05.50 laid raw on its first board, and its image.
fn machine(fw: &Corpus) -> Result<(M, Vec<u8>), Failed> {
    let (plain, base) = decrypted(fw, &V05_50)?;
    if base != 0 {
        return Err(fail("05.50 does not lie at the flash's base"));
    }
    let (_, build) = ngfxe_catalogue::CATALOGUE
        .build("rh12-v0550")
        .ok_or_else(|| fail("05.50 is not registered"))?;
    let board = build.pins.ok_or_else(|| fail("05.50 has no pins"))?.board;
    let r = ResolvedNode::of(board, board.step_node.id).ok_or_else(|| fail("the board's node"))?;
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
    let mut k = TikuOptions::default();
    k.run.quiet = true;
    let net = net_off(&k)?;
    let n = TikuBuilder::build(
        &r,
        &NodeBuildOptions {
            power_key_held: true,
            trace: None,
        },
        &k,
        net,
        media,
        &Accel::default(),
    )
    .map_err(fail)?;
    if n.dsp_agents().is_none() {
        return Err(fail("the node holds no DSP agents: a build without LLE mode"));
    }
    let m = Machine::stepped(n, MachineConfig::stepped(TIME_BASE)).map_err(|e| fail(format!("{e:?}")))?;
    Ok((m, plain))
}

/// Runs `m` in chunks until `until` holds of its node or step `BY` passes; a node stop fails the leg.
fn run_until(m: &mut M, mut until: impl FnMut(&TikuNode) -> bool) -> Result<u64, Failed> {
    loop {
        if until(&m.nodes()[0]) {
            return Ok(m.steps());
        }
        if m.steps() >= BY {
            return Err(fail(format!("not reached by step {BY}")));
        }
        let to = m.steps() + CHUNK;
        match m.run(&mut Quiet, to) {
            RunStop::Reached => {}
            other => return Err(fail(format!("the run stopped at step {}: {other:?}", m.steps()))),
        }
    }
}

/// The tools' reading of each DSP's hand-over.
fn handovers(plain: &[u8]) -> Result<(Window, [Handover; 2]), Failed> {
    let window = Window::of(plain);
    let programs = dsp::programs(plain);
    let one = |slot: Slot| -> Result<Handover, Failed> {
        let p = programs
            .iter()
            .find(|p| p.slot == slot)
            .ok_or_else(|| fail(format!("no {} program", slot.name())))?;
        dsp::handover(&window, p).map_err(fail)
    };
    let h = [one(SLOTS[0])?, one(SLOTS[1])?];
    Ok((window, h))
}

/// Each DSP is held from the die's reset until the MCU writes its `DMIFCR2` without the hold bits and sets its
/// system-select bit again, its mailbox ready; the C-DSP first. Each core steps from its vector record's reset target
/// into its boot block, with the dual stacks and fast return its `10` reads as on TIKU.
fn released(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let (mut m, plain) = machine(fw)?;
    let (_, h) = handovers(&plain)?;
    let firsts: [Firsts; 2] = Default::default();
    let pcs = [firsts[0].pcs.clone(), firsts[1].pcs.clone()];
    for (k, o) in firsts.into_iter().enumerate() {
        let _ = m.node_mut(0).observe_dsp(k, Some(Box::new(o)));
    }
    let at = run_until(&mut m, |n| {
        n.dsp_agents()
            .is_some_and(|a| a.iter().all(|x| x.released_at.is_some()))
            && pcs.iter().all(|p| p.lock().unwrap().len() >= FIRSTS)
    })?;
    let a = m.nodes()[0].dsp_agents().unwrap();
    let (rc, ra) = (a[0].released_at.unwrap(), a[1].released_at.unwrap());
    say(&format!(
        "released: the C-DSP at step {rc}, the A-DSP at step {ra}; both stepping by step {at}"
    ));
    c.ok("the C-DSP released before the A-DSP", rc < ra)?;
    for k in 0..2 {
        let p = pcs[k].lock().unwrap().clone();
        let (lo, hi) = (h[k].boot_dst, h[k].boot_dst + dsp::BOOT_BYTES);
        say(&format!(
            "the {}: its reset target 0x{:06X}, its first pcs {:06X?}",
            DSPS[k], h[k].reset, p
        ));
        c.ok(
            &format!("the {}'s first step from its reset target", DSPS[k]),
            p.first().is_some_and(|&pc| pc > h[k].reset && pc <= h[k].reset + 8),
        )?;
        c.ok(
            &format!("the {}'s first steps inside its boot block", DSPS[k]),
            p.iter().all(|&pc| (lo..hi).contains(&pc)),
        )?;
        c.ok(
            &format!("the {}'s rings bit set before it ran", DSPS[k]),
            a[k].rings_ready_at.is_some_and(|r| r <= a[k].released_at.unwrap()),
        )?;
        c.eq(
            &format!("the {}'s stacks as its vector record reads on TIKU", DSPS[k]),
            a[k].agent.core().regs().stack,
            ngfxe_cpu_c55x::StackMode::DualFast,
        )?;
    }
    Ok(())
}

/// What a DSP's memory view holds at program bytes `[at, at + len)`, as its core fetches them.
fn fetched(n: &mut TikuNode, k: usize, at: u32, len: usize) -> Vec<u8> {
    let f = n.fab_mut();
    f.running = 1 + k as u8;
    f.d.running = f.running;
    let mut out = vec![0u8; len];
    let got = C55xBus::fetch(f, at, &mut out);
    out.truncate(got);
    f.running = 0;
    f.d.running = 0;
    out
}

/// A DSP's data word `w`, as its core reads it.
fn word(n: &mut TikuNode, k: usize, w: u32) -> Option<u16> {
    let f = n.fab_mut();
    f.running = 1 + k as u8;
    f.d.running = f.running;
    let v = C55xBus::read(f, w, Origin { pc: 0, lr: 0, mode: 0 }).ok();
    f.running = 0;
    f.d.running = 0;
    v
}

/// Once both DSPs are released, each DSP's memory view holds the vector record at the reset vector's page, the
/// 1,280-byte boot block and the descriptor's page as the firmware tools read the image (`ngfxe_fw_mcu::tiku::dsp`):
/// the MCU's copies through its swapped windows land as the DSP reads them.
fn boot_block(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let (mut m, plain) = machine(fw)?;
    let (window, h) = handovers(&plain)?;
    let at = run_until(&mut m, |n| n.fab().d.dspmif.iter().all(|x| !held(x)))?;
    say(&format!("both interfaces released by step {at}"));
    let n = m.node_mut(0);
    for k in 0..2 {
        let vec_want = window
            .at_flash(h[k].vector_at)
            .and_then(|b| b.get(..dsp::VECTOR_BYTES as usize))
            .ok_or_else(|| fail("the vector record past the window"))?;
        let vec_got = fetched(n, k, dsp::VECTOR_PAGE, vec_want.len());
        c.ok(
            &format!("the {}'s vector record at its reset vector's page", DSPS[k]),
            vec_got == vec_want,
        )?;
        let reset = fetched(n, k, 0xFF_FF00, vec_want.len());
        c.ok(&format!("the {}'s reset page shows it", DSPS[k]), reset == vec_want)?;
        let boot_want = window
            .at_flash(h[k].boot_at)
            .and_then(|b| b.get(..dsp::BOOT_BYTES as usize))
            .ok_or_else(|| fail("the boot block past the window"))?;
        let boot_got = fetched(n, k, h[k].boot_dst, boot_want.len());
        c.ok(
            &format!("the {}'s 1,280-byte boot block where it lands", DSPS[k]),
            boot_got == boot_want,
        )?;
        let page = word(n, k, DESCRIPTOR[k] + 1);
        say(&format!(
            "the {}: its descriptor's page {page:?}, the tools' {}",
            DSPS[k], h[k].page
        ));
        c.ok(
            &format!("the {}'s descriptor names its program's page", DSPS[k]),
            page == Some(h[k].page as u16),
        )?;
    }
    Ok(())
}

/// The reference's bus: 16 MiB of flat program memory, laid from the node's stores when the lockstep starts (the flash
/// window in the DSP's byte order). Its port reads return the node's, in order; every data and port access must match
/// the node's.
struct RefBus {
    mem: Vec<u8>,
    /// The program bytes other masters write too (the API RAM, the RAM the DSPs share): read as the node read them.
    others: [(u32, u32); 2],
    /// The node's accesses this step, in order, and the next to meet.
    want: Vec<DspAccess>,
    at: usize,
    /// The first difference, described.
    differs: Option<String>,
}

impl RefBus {
    /// The node's DSP `k`'s memory as its views show it.
    fn of(f: &Fab, k: usize) -> RefBus {
        use ngfxe_node_tiku::dsp_views::{
            API_RAM, BLOCK_BASE, FLASH_BASE, FLASH_BYTES, RESET_IN_BLOCK, RESET_PAGE, SHARED_RAM,
        };
        let mut mem = vec![0u8; 1 << 24];
        let ids = f.ids;
        let (iram, block, api) = if k == 0 {
            (ids.cdsp_iram, ids.cdsp, ids.api_c)
        } else {
            (ids.adsp_iram, ids.adsp, ids.api_a)
        };
        let iram = &f.stores.bytes(iram)[..0x2_8000];
        mem[..iram.len()].copy_from_slice(iram);
        let block = f.stores.bytes(block);
        mem[BLOCK_BASE as usize..BLOCK_BASE as usize + block.len()].copy_from_slice(block);
        for (at, store) in [(API_RAM, api), (SHARED_RAM, ids.dsp_shared)] {
            let b = f.stores.bytes(store);
            mem[at as usize..at as usize + b.len()].copy_from_slice(b);
        }
        let nor = f.stores.bytes(ids.nor);
        let base = f.dsps[k].flash.1 as usize;
        for i in 0..FLASH_BYTES as usize {
            mem[FLASH_BASE as usize + i] = nor.get((base + i) ^ 1).copied().unwrap_or(0);
        }
        let r = RESET_IN_BLOCK as usize;
        mem[RESET_PAGE as usize..RESET_PAGE as usize + 0x100].copy_from_slice(&block[r..r + 0x100]);
        RefBus {
            mem,
            others: [
                (API_RAM, 0x1000),
                (SHARED_RAM, ngfxe_node_tiku::dsp_views::SHARED_BYTES),
            ],
            want: Vec::new(),
            at: 0,
            differs: None,
        }
    }

    /// The node's next access, held to `got`.
    fn meet(&mut self, got: DspAccess) -> Option<DspAccess> {
        let want = self.want.get(self.at).copied();
        self.at += 1;
        if self.differs.is_none() && want.map(|w| (w.kind, w.addr)) != Some((got.kind, got.addr)) {
            self.differs = Some(format!("the reference's {got:?}, the node's {want:?}"));
        }
        want
    }
}

impl ngfxe_emu_core::StepCrossing for RefBus {}

impl C55xBus for RefBus {
    const CORE: ngfxe_cpu_c55x::CoreFacts = <Fab as C55xBus>::CORE;

    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        let a = (addr & 0xFF_FFFF) as usize;
        let n = buf.len().min(self.mem.len() - a);
        buf[..n].copy_from_slice(&self.mem[a..a + n]);
        n
    }

    fn read(&mut self, word: u32, _: Origin) -> Result<u16, ngfxe_cpu_c55x::BusFault> {
        let b = (2 * word as usize) & 0xFF_FFFF;
        let mut v = u16::from_be_bytes([self.mem[b], self.mem[b + 1]]);
        let got = DspAccess {
            kind: DspAccessKind::DataRead,
            addr: word,
            value: v,
        };
        let want = self.meet(got);
        // a word another master may have written since the reference was laid: the node's
        if let Some(w) = want
            && self.others.iter().any(|&(at, n)| (b as u32).wrapping_sub(at) < n)
        {
            v = w.value;
            self.mem[b..b + 2].copy_from_slice(&v.to_be_bytes());
        }
        if let Some(w) = want
            && w.value != v
            && self.differs.is_none()
        {
            self.differs = Some(format!(
                "data word 0x{word:06X}: the reference reads 0x{v:04X}, the node 0x{:04X}",
                w.value
            ));
        }
        Ok(v)
    }

    fn write(&mut self, word: u32, value: u16, _: Origin) -> Result<(), ngfxe_cpu_c55x::BusFault> {
        let b = (2 * word as usize) & 0xFF_FFFF;
        self.mem[b..b + 2].copy_from_slice(&value.to_be_bytes());
        let got = DspAccess {
            kind: DspAccessKind::DataWrite,
            addr: word,
            value,
        };
        if let Some(w) = self.meet(got)
            && w.value != value
            && self.differs.is_none()
        {
            self.differs = Some(format!(
                "data word 0x{word:06X}: the reference writes 0x{value:04X}, the node 0x{:04X}",
                w.value
            ));
        }
        Ok(())
    }

    fn io_read(&mut self, port: u16, _: Origin) -> Result<u16, ngfxe_cpu_c55x::BusFault> {
        let got = DspAccess {
            kind: DspAccessKind::IoRead,
            addr: u32::from(port),
            value: 0,
        };
        Ok(self.meet(got).map_or(0, |w| w.value))
    }

    fn io_write(&mut self, port: u16, value: u16, _: Origin) -> Result<(), ngfxe_cpu_c55x::BusFault> {
        let got = DspAccess {
            kind: DspAccessKind::IoWrite,
            addr: u32::from(port),
            value,
        };
        if let Some(w) = self.meet(got)
            && w.value != value
            && self.differs.is_none()
        {
            self.differs = Some(format!(
                "port 0x{port:04X}: the reference writes 0x{value:04X}, the node 0x{:04X}",
                w.value
            ));
        }
        Ok(())
    }
}

/// The lockstep's state, shared with the trial.
#[derive(Default)]
struct Step {
    /// The reference, once the node's DSP made its first step.
    reference: Option<(Lead3<RefBus>, RefBus)>,
    /// Steps compared.
    steps: u64,
    /// The first difference, with the step it fell in.
    differs: Option<String>,
    /// The last few pcs compared (what a difference follows).
    pcs: std::collections::VecDeque<u32>,
}

/// The lockstep observer: after each of the node's DSP steps, the reference's same step, their registers and accesses
/// compared, to `limit` steps.
struct InStep {
    k: usize,
    limit: u64,
    s: std::sync::Arc<std::sync::Mutex<Step>>,
}

impl DspObserver<Fab> for InStep {
    fn step(&mut self, core: &Lead3<Fab>, fab: &Fab, accesses: &[DspAccess], how: DspStep) {
        let mut s = self.s.lock().unwrap();
        if s.differs.is_some() || s.steps >= self.limit || how != DspStep::Ran {
            return;
        }
        let Some((mut r, mut bus)) = s.reference.take() else {
            // the first step: the reference starts from the node's registers and memory
            let mut r = Lead3::new(ngfxe_cpu_c55x::Config::lead3());
            r.force_pc(core.regs().pc);
            *r.regs_mut() = *core.regs();
            s.reference = Some((r, RefBus::of(fab, self.k)));
            return;
        };
        bus.want = accesses.to_vec();
        bus.at = 0;
        // the reference takes the interrupt lines the node's core ran this step on
        ngfxe_emu_core::Processor::set_irq_inputs(&mut r, core.irq_lines());
        let step = r.step(&mut bus);
        let n = s.steps;
        let pc = core.regs().pc;
        if step != ngfxe_cpu_c55x::Step::Ran {
            s.differs = Some(format!(
                "step {n}: the reference {step:?}, the node ran (pc 0x{pc:06X})"
            ));
        } else if let Some(d) = bus.differs.take() {
            s.differs = Some(format!("step {n}, pc 0x{pc:06X}: {d}"));
        } else if bus.at != accesses.len() {
            s.differs = Some(format!(
                "step {n}, pc 0x{pc:06X}: the node made {} accesses, the reference {}",
                accesses.len(),
                bus.at
            ));
        } else if r.regs() != core.regs() {
            s.differs = Some(format!("step {n}, pc 0x{pc:06X}: the registers differ"));
        }
        s.steps += 1;
        if s.pcs.len() == 8 {
            s.pcs.pop_front();
        }
        s.pcs.push_back(pc);
        s.reference = Some((r, bus));
    }
}

/// The most steps of each DSP the lockstep compares: past the A-DSP's RAM test and its loaders (about 1.7 M and 0.4 M
/// steps on 05.50 \[C:run\]) and the C-DSP's. It also ends at the DSP's first `IDLE`.
const IN_STEP: u64 = 3_000_000;

/// Each DSP from its first step against the same core on a flat memory ([`RefBus`]): the registers after each step
/// and the data and port accesses, in order, match, so the node's views and bus decode as a flat memory does.
fn in_step(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let (mut m, _) = machine(fw)?;
    let states: [std::sync::Arc<std::sync::Mutex<Step>>; 2] = Default::default();
    for (k, st) in states.iter().enumerate() {
        let o = InStep {
            k,
            limit: IN_STEP,
            s: st.clone(),
        };
        let _ = m.node_mut(0).observe_dsp(k, Some(Box::new(o)));
    }
    let done = |n: &TikuNode, k: usize, st: &std::sync::Arc<std::sync::Mutex<Step>>| {
        let s = st.lock().unwrap();
        let idle = n.dsp_agents().is_some_and(|a| a[k].first_idle.is_some());
        s.differs.is_some() || s.steps >= IN_STEP || idle
    };
    let ran = run_until(&mut m, |n| states.iter().enumerate().all(|(k, st)| done(n, k, st)));
    let at = m.steps();
    for (k, st) in states.iter().enumerate() {
        let s = st.lock().unwrap();
        say(&format!(
            "the {}: {} steps in step by machine step {at}, the last pcs {:06X?}",
            DSPS[k], s.steps, s.pcs
        ));
        if let Some(d) = &s.differs {
            say(&format!("the {}: {d}", DSPS[k]));
        }
        c.eq(
            &format!("the {}'s first steps in step with the reference", DSPS[k]),
            s.differs.clone(),
            None,
        )?;
    }
    ran.map(|_| ())
}

/// How far [`dsps_idle`] runs: past about step 140.7 M, where the firmware resets itself if a DSP has not reported.
const B8_TO: u64 = 200_000_000;

/// The run to step 200 M, past the firmware's power-state reset: each DSP posted mail the MCU drained (the MCU's line
/// raised by the UPP's rule from the DSP's cursors \[S\], `ngfxe_node_tiku::mail`), took the MCU's mail through its
/// interrupt (vector 14), idles with that vector enabled, and was released once, never reset.
fn dsps_idle(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    use ngfxe_node_tiku::mail::{HEAD, MAIL, TAIL, cursor};
    let (mut m, _) = machine(fw)?;
    let mut r = RunStop::Reached;
    while m.steps() < B8_TO {
        let to = (m.steps() + 10_000_000).min(B8_TO);
        r = m.run(&mut Quiet, to);
        if r != RunStop::Reached {
            break;
        }
    }
    let at = m.steps();
    let stop = m.nodes()[0].fab().stop.clone();
    say(&format!("the run: {r:?} at step {at}"));
    c.eq("the run reaches step 200 M", (r, at), (RunStop::Reached, B8_TO))?;
    c.eq("no stop of the node's", stop, None)?;
    let n = &m.nodes()[0];
    let f = n.fab();
    let a = n.dsp_agents().unwrap();
    for k in 0..2 {
        let g = &a[k];
        let s = g.agent.stats();
        let api = f.stores.bytes(if k == 0 { f.ids.api_c } else { f.ids.api_a });
        let mail = f.d.mail[k];
        let (head, tail) = (cursor(api, MAIL[k].cursors, HEAD), cursor(api, MAIL[k].cursors, TAIL));
        say(&format!(
            "the {}: first IDLE at step {:?}, idles {}, wakes {}, resets {}, releases {}; mail: {} raised to the MCU, {} \
             took, {} to the DSP; its head 0x{head:04X}, the MCU's tail 0x{tail:04X}; INTM {} at step {at}",
            DSPS[k],
            g.first_idle,
            s.idles,
            s.wakes,
            s.resets,
            s.releases,
            mail.n_d2m,
            mail.n_m2d,
            mail.n_in,
            g.agent.core().mode(ngfxe_cpu_c55x::Mode::Intm),
        ));
        c.ok(
            &format!("the {} posted mail and the MCU drained it", DSPS[k]),
            mail.n_d2m >= 1 && head == tail,
        )?;
        c.ok(
            &format!("the {} took the MCU's mail", DSPS[k]),
            mail.n_in >= 1 && s.wakes >= 1,
        )?;
        // the C-DSP idles with INTM set, the A-DSP with it clear: either wakes on the request
        c.ok(
            &format!("the {} idles, its mail's vector enabled", DSPS[k]),
            g.first_idle.is_some() && !g.agent.gate().is_open() && g.agent.core().regs().ier[0] & (1 << 14) != 0,
        )?;
        // the power-on reset alone
        c.eq(
            &format!("the {} released once, never reset since", DSPS[k]),
            (s.releases, s.resets),
            (1, 1),
        )?;
    }
    Ok(())
}

/// Where the round trip saves: past both DSPs' release and the DSP PLL's lock (about step 20.29 M on 05.50) and their
/// first `IDLE` (about 23.06 M) \[C:run\].
const SAVED_AT: u64 = 25_000_000;
/// How far both machines run on from the save.
const RUN_ON: u64 = 4_000_000;

/// A snapshot taken after the DSP PLL's lock loads into a new machine that runs on as the one that saved it: the DSPs
/// keep the rate of that lock (the PLL's DSP side is in the snapshot), and the MCU's read count leaves out the MMU's
/// table walks, which follow its TLB (not state). The loaded machine saves the bytes it loaded, and both end on the
/// same bytes.
fn round_trip(fw: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let id = SnapId::default();
    let run = |m: &mut M, to: u64| match m.run(&mut Quiet, to) {
        RunStop::Reached => Ok(()),
        other => Err(fail(format!("the run stopped at step {}: {other:?}", m.steps()))),
    };
    // each DSP's clock as the machine holds it: its ratio of the master
    let clocks = |m: &M| -> Vec<(u64, u64)> { m.nodes()[0].agents()[1..].iter().map(|a| a.domain.ratio()).collect() };
    let (mut a, _) = machine(fw)?;
    run(&mut a, SAVED_AT)?;
    let saved = a.snapshot(id).map_err(|e| fail(e.why))?;
    run(&mut a, SAVED_AT + RUN_ON)?;
    let end = a.snapshot(id).map_err(|e| fail(e.why))?;
    let (mut b, _) = machine(fw)?;
    b.restore(&saved, &id, "the snapshot at 25 M").map_err(fail)?;
    c.ok(
        "the loaded machine saves the bytes it loaded",
        b.snapshot(id).map_err(|e| fail(e.why))? == saved,
    )?;
    run(&mut b, SAVED_AT + RUN_ON)?;
    say(&format!(
        "each DSP's clock, unbroken {:?}, loaded {:?}",
        clocks(&a),
        clocks(&b)
    ));
    c.eq(
        "each DSP's clock after the load, as the unbroken run's",
        clocks(&b),
        clocks(&a),
    )?;
    let again = b.snapshot(id).map_err(|e| fail(e.why))?;
    c.ok(
        &format!(
            "the loaded machine ends as the unbroken one: {}",
            sections_differing(&end, &again)
        ),
        again == end,
    )?;
    Ok(())
}

fn main() {
    trial::run(vec![
        trial::root_trial(
            "tiku: the 6230's two DSPs released by 05.50's start, each from its reset target",
            Root::Firmwares,
            &[ZIP],
            released,
        ),
        trial::root_trial(
            "tiku: each DSP's vector record, boot block and descriptor as 05.50's MCU copies them",
            Root::Firmwares,
            &[ZIP],
            boot_block,
        ),
        trial::root_trial(
            "tiku: each DSP's first 3 M steps on 05.50, or to its first IDLE, in step with the core on a flat memory",
            Root::Firmwares,
            &[ZIP],
            in_step,
        ),
        trial::root_trial(
            "tiku: the DSPs on 05.50 -- each DSP's mail answered and its idle, the run past the self-reset to 200 M",
            Root::Firmwares,
            &[ZIP],
            dsps_idle,
        ),
        trial::root_trial(
            "tiku: a snapshot taken after the DSP PLL's lock loads into a machine that runs on as the one that saved it",
            Root::Firmwares,
            &[ZIP],
            round_trip,
        ),
    ]);
}
