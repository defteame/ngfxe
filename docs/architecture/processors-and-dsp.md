<!-- SPDX-License-Identifier: MPL-2.0 -->

# Processors and the DSP

This page covers how ngfxe runs the UPP's two processors: the cores, the code translator, the DSP's two
implementations (its own code, LLE, or a stand-in, HLE) and how each is checked. It is for contributors.

The two processors:

- The MCU is an ARM7TDMI that runs the phone's operating system.
- The DSP is a Lead3, Texas Instruments' early C55x core. It runs GSM's layer 1 (the bursts, the channels and their
  timing), the speech codecs and the audio.

[The overview](overview.md#where-the-processors-sit) says where they sit, and [the step](machine.md#the-step) how the
machine runs them.

<a id="the-crates"></a>

| What | Crates | Folder |
|---|---|---|
| the decoders and the Lead3's delta register, with no emulator dependency (the tools use them too) | `ngfxe-isa-arm`, `ngfxe-isa-c55x`, `ngfxe-c55x-deltas` | `src/shared/libs/isa/` |
| the cores | `ngfxe-cpu-arm`, `ngfxe-cpu-c55x` | `src/emulator/libs/cpu/` |
| the code translator | `ngfxe-xlat` and its front ends and executors | `src/emulator/libs/translator/` |
| the DSP's boundary, the mailbox's codec, the stand-in | `ngfxe-dsp`, `ngfxe-mdi`, `ngfxe-dsp-hle-mdi` | `src/emulator/libs/dsp/` |
| the DSP as an agent | `ngfxe-subsys-lead3` | `src/emulator/libs/nodes/` |
| the independent C55x reference and its tools | `ngfxe-c55x-ref`, `ngfxe-c55x-kit`, `ngfxe-c55x-radare` | `tools/c55x/` |

No core holds global state or a constant of a particular phone.

## How a core meets the machine

Every core implements two traits of `ngfxe-emu-core`:

- `Processor`, the machine's side (interrupt inputs, reset, code invalidation, state, a `DebugPort`);
- `RunOn<B>`, a run over a bus of type `B` until a time limit, a yield, a gate or a trap.

Each instruction set has its bus trait (`ArmBus`, `C55xBus`), which the node's fabric implements. The pair
(core variant, bus) is monomorphic, so no call is virtual.

The DSP's core and the architecture core (the main processor of the TIKU, WD2 and OMAP1 nodes) run a run at a time. The
UPP node drives the mGBA core step by step instead. It does its own work between the core's two pieces of
[the step](machine.md#the-step):

- item 14, the instruction with its trace record (`Arm7tdmi::traced_step`);
- item 16, the interrupt delivery (`Arm7tdmi::deliver`).

A core's section is named by its instruction set under its agent (`mcu.arm`, `dsp.c55x`). A one-node UPP board keeps
`cpu` and `lead3` ([sections](machine.md#sections)).

## The ARM core

`ngfxe-cpu-arm` holds two interpreters and what they share: the registers and modes, the `ArmBus` physical bus, the
`Mmu` and `Coprocessor` traits. [Its README](../../src/emulator/libs/cpu/ngfxe-cpu-arm/) lists the parts.

- The mGBA core (`mgba::Arm7tdmi<V, B>`: ARMv4T, ARM and Thumb) is a Rust port of the ARM7TDMI core of
  [mGBA](https://mgba.io) (MPL-2.0), with the UPP's differences. `Arm7tdmiBe32` is the UPP's variant (word-invariant
  big-endian, no MMU, no coprocessor).

  The mGBA core keeps mGBA's results on the 14 forms where mGBA departs from the architecture (the forms it fails
  SingleStepTests on). It keeps the two-word prefetch, the base-updated data abort, LDM and STM word by word, and
  mGBA's cycle counts. A scenario run that executes one of the 14 forms fails its checks (the tripwire, below).

- The architecture core (`Arm<V, B>`) is ARMv4T as the architecture manual writes it, for the ARM9 parts: no
  pipeline, base-restored aborts, a coprocessor seam, an MMU and a clock ratio. Its instructions take the ARM9TDMI's
  cycles (ARM's table, a load's interlock with the instructions after it, a multiply's early termination) and, from a
  memory behind the caches, a fold that stands for the caches' misses; its count is eighths of a cycle. One table in
  `ngfxe-isa-arm` times the interpreter and the translator's blocks alike. A variant may carry its caches instead of the
  fold (`CoreVariant::Caches`): the lines they hold, for their time alone, never what is in them. The phones run three
  variants of it:

  - `Ti925tLe`, TIKU's TI925T (the 6230): little-endian, a section MMU with ROM protection, TI's CP15.
  - `Ti915tLe`, WD2's TI915T (the 7610, UPP_WD2 v3.2E, and the 6600): little-endian, the same CP15 with the main id and
    cache type read on a 7610, and ARMv4's page MMU of two levels, whose TLB keeps an entry until the software
    invalidates it.
  - `Ti925tPagesLe`, the OMAP1510's TI925T (the application engine of the 9500 and the 7710): `Ti925tLe` with that page
    MMU, and with its caches and write buffer line by line in place of the fold.

  A variant may state a regime lag (`CoreVariant::REGIME_LAG`), the one place this core shows a pipeline: how many
  instructions after a write that moves the fetch's translation, as turning the MMU on does, still run as fetched
  before the write. An ARM9TDMI has fetched two by then, and a taken branch or an exception drops them. `Ti915tLe`
  and `Ti925tPagesLe` state 2. `Ti925tLe` states 0: TIKU's software maps each megabyte onto itself, so it fetches the
  same words either way.

Beside them:

- the tripwire counts the runs of mGBA's 14 departing forms;
- LST1, the lockstep trace ([the format](../formats/lst1.md)), has a writer, a reader and a replayer
  (`ngfxe trace replay`, `ngfxe trace diff`);
- run-ahead's exact accelerators are here too.

## The code translator

The DSP runs at 117 to 130 MHz on the UPP boards, and an interpreter spends much of its time decoding and dispatching.
The translator turns guest code into host code a block at a time. It runs a block in place of the interpreter's steps
wherever the core is in the state the block assumes. The interpreter stays the reference and the fallback.

| Part | Crate |
|---|---|
| the engine, which depends on no guest: the IR, the `Guest` interface, the block table, a safe-Rust executor | `ngfxe-xlat` |
| the desktop executor: [Cranelift](https://cranelift.dev), compiling on compiler threads | `ngfxe-xlat-native` |
| the browser executor: WebAssembly modules generated and compiled on a second worker | `ngfxe-xlat-wasm` |
| the DSP's front end: blocks from the core's decoded bundles, cached by their bytes' hash | `ngfxe-xlat-c55x` |
| the MCU's front ends, the UPP's ARM7TDMI, TIKU's and the OMAP1510's TI925T and WD2's TI915T: ARM and Thumb blocks over a soft TLB of the MCU's memory | `ngfxe-xlat-arm` |

The run loop's block lookup and the soft TLB follow [QEMU](https://www.qemu.org)'s design. Generating WebAssembly at
run time over the core's own memory follows [v86](https://github.com/copy/v86).

The IR's guest services (page attributes, the instruction cache, the ports, a far read) are optional. The DSP's front
end uses them all. The MCU's uses none but WD2's a far read, for the few device words whose read moves nothing. All
its other I/O leaves the block through the soft TLB's slow path. The OMAP1510's asks its node for what the caches leave
to wait for, and for a device's register.

The core never names a translator. It offers its next bundles through its own trait (`Blocks<B>` in
`ngfxe-cpu-c55x`). `ngfxe-node-upp` binds both translators (`src/lle/crates/xlat.rs`, `src/mcu_xlat.rs`), its cargo
features choosing the executor.

`ngfxe-node-tiku` binds the MCU's translator (`src/mcu_xlat.rs`) and one for each DSP (`src/dsp_xlat.rs`) on
desktop and in the browser. Each DSP normally starts a block on the 128th visit. After an instruction changes
interrupt enables or clears INTM, the block can check the new state before linking to another block
(`FrontOptions::link_rechecks`, off on UPP).

The DSP's front end knows both models of the core, the Lead3 (`Config::lead3()`) and TI's revision 2
(`Config::rev2()`), and takes the one its core has. On revision 2 each pointer has a page of its own. A block takes
the pages of the pointers it uses as it found them, and checks them at its entry. A pointer loaded in the block is
checked where it is used. The C54x-compatible mode (C54CM set) stays the interpreter's there.

`ngfxe-node-wd2` binds the MCU's translator (`src/mcu_xlat.rs`), which runs inside the stretches of the MCU's quiet
steps. Its blocks hold code of the flash, and of the RAM's pages that User may read and not write, as a loaded program
is mapped. They go by virtual address, together with the page tables' words that map the code. After a write to one of
those words the tables are looked at again. No block runs while the core's TLB still holds a page of code otherwise than
the tables say it. A block's own fetches put nothing into that TLB: software that changes a page's entry and calls the
page before it empties the TLB may run the new page where the interpreter runs the old one. The processor promises
neither. A load seen to read an interrupt controller's empty `SOURCE` or a timer time and again asks the node for the
word inside its block, and leaves it where more than the value would come of the read. While the MCU runs ahead of the
DSP (`mcu-lead`) its code is translated too (`mcu-lead.blocks`): each store then notes the old value first, so that a
set-back can undo it, and such a load leaves its block.

A program can also unpack or load code into pages of its own, which User may not read by their access bits and only
the running program's domain opens. That code has a side of its own in the translator (`mcu-xlat.program`), for one
program at a time. Its blocks run only while the domains' register and the tables' words for those pages are what they
were when the pages were met. A page written where its blocks lie while its program is away, or written often, is left
to the interpreter.

The node binds one for its DSP on desktop and in the browser (`src/dsp_xlat.rs`, the speed switch `dsp-xlat`), in the
runs the switches `dsp-batch` and `mcu-lead` take across the machine's steps. A block reaches the DSP's internal RAM
directly. The rest of its memory and the phone's SDRAM it reads through the bus's own calls, and of these it writes
only the memory no one else sees.

`ngfxe-node-omap1` binds one for its main processor (`src/mpu_xlat.rs`, the switch `mpu-xlat`) and one for its DSP
(`src/dsp_xlat.rs`, the switch `app-dsp-xlat`). Both are off as built and on in the apps.

The apps keep a profile of the DSPs' translators beside each phone (`dsp-xlat.xlp`): the addresses of the blocks made
and the state each was made for, no code. In the phone's next session these blocks are made at their first meeting,
from the code as it stands then. Another firmware's profile is not taken, and a stale one costs time only. A flash image
from a registry may bring [a profile of its own](../formats/registry.md#a-translators-profile), for the phone's first
session.

On WD2 the profile also lists the MCU's flash blocks, each by its address with a hash of the first bytes there. Where
the code hashes otherwise the entry is dropped and the address counted like any other. A full list keeps the blocks of
the latest sessions, and of one session those it made first.

On a phone with an application engine the profile lists the blocks of both nodes: of the modem's DSP, and of the
engine's MPU and DSP. It is known by the start of the modem's flash and by what the engine's DiskOnChip was made with.

TIKU's A-DSP uses TI's image and video extensions for transforms, motion estimation and pixel interpolation.
The DSP of an application engine has them too. A block can call the model directly through `Inst::Copr`
(`FrontOptions::copr`). The TIKU and OMAP1 nodes turn on the translator's `copr` feature.

Staying exact:

- A block is entered only between instructions, with nothing pending and the state passing its entry checks. Every
  guard (a soft-TLB miss, an access the block cannot make, the budget) leaves at an instruction boundary, with the
  state the interpreter would leave.
- Blocks keep every count that is state: the bus's reads and writes, the cycles, the instruction cache.
- A block that may meet an event is capped at the step's edge, so its accesses fall in the interpreter's step.
- A write to code drops the blocks over it. The DSP of an application engine isn't told of writes to its code outside
  its own RAM. It sees them after its program clears its cache, as the code stands when it first runs again. So no
  block goes on into such code over a branch, a call or a return (`C55xBus::UNTOLD_CODE`). The time at which a block
  arrives from a compiler thread never changes the state.
- A bundle calls the coprocessor once, after every guard and before any write. A side exit cannot repeat the call.
  The node owns the coprocessor state.
- Blocks kept across a load or power-on must pass new checks on first entry. The translator hashes the bytes again
  and checks the memory windows. On UPP the poll detector must also have seen each instruction since its reset.
- While TIKU's MCU runs ahead of the DSPs, each TI925T block records the previous value of every store. The node
  marks the start of each run. To roll back to a step inside the run, it restores that starting point and runs the
  MCU again to the required step, temporarily setting aside visible DSP writes from the final step. See
  [the machine](machine.md#where-it-lives). In check mode the interpreter verifies each lead and rollback.
- The node enables `mcu-lead.xlat` by default. During a lead the software TLB masks direct writes into SDRAM
  visible through DSP windows. This routes the writes to the interpreter so the node can record them in step
  order or end the lead. With `mcu-lead.lazy-mask` enabled, the mask stays until the next translated run outside
  the lead. TLB updates preserve the mask. The `mcu-lead.mask-check` switch checks it against an unmasked TLB.
- On TIKU five switches of the DSPs' translator are on by default. With `dsp-xlat.plain-fetch` a block charges the wait
  of an uncached fetch from the DSP's own memory itself. With `dsp-xlat.close-trial` a block about to be dropped because
  it leaves at its first bundle first counts every pass. With `dsp-xlat.failing-pass` a conditional repeat (`RPTCC`)
  also ends in its block: the pass whose condition fails still stores and steps the pointers. With `dsp-xlat.look` the
  run loop itself goes on to the next block wherever the dispatcher would choose it: after a side exit, at a resume
  point, at a block with entry checks. With `dsp-xlat.wide-checks` a link in the code checks the 40 bits of an
  accumulator in two halves.
- In the browser a block's module is compiled on another worker, and the core's worker takes it in between two of its
  turns. A slower stand-in runs the block until then. On TIKU `xlat-stands`, on by default, compiles blocks at once in
  the core's worker when the stand-ins have run 4,096 steps, for the MCU's translator and the DSPs'. Blocks are made one
  after another on that worker. A session that knows its blocks from the time before (`Session::take_xlat_caches`, a
  kept list) finds many of them hot at once, and so does a phone's start. So a translator has at most a few of them made
  at a time (`xlat-makings` on TIKU and UPP, on by default), and a place just hot beyond those asks again 64 meetings
  later. The places met most then get their blocks first. The machine's state never depends on when a block is ready.

A session can pass its translators and compiled code to a later session in the same process or browser worker
(`Session::take_xlat_caches`, `SessionInputs::xlat_caches`). Each block is checked as after a load.

With `SessionInputs::xlat_record`, the translator records blocks in order of first use. The store
(`Session::xlat_store`, `SessionInputs::xlat_store`) holds their IR, byte hashes and memory windows. A later
session compiles a few at a time, checking each at its first entry. The key identifies the app build by version
and program hash, the firmware by the MCU span hash used in snapshots, and the target. Each part identifies its
guest and wire version. A wrong key or damaged record causes a cold start with a diagnostic. The benchmark and
probe support stores. [The apps](apps.md#where-a-phone-is-kept) leave them off because tests found no saving.

Both translators are on by default in LLE mode, natively and in the browser. HLE mode has neither. The web app's flags
`dsp.xlat` and `mcu.xlat` ([feature flags](apps.md#feature-flags)) and the node's speed switch `mcu-xlat` turn them
off for a diagnosis.

## The Lead3 DSP

The Lead3 is TI's early C55x core inside the UPP. Around it sits its megacell (`ngfxe-ip-lead3`): the bridge to the
RHEA bus, private I/O pages and a DMA. The RHEA bus is TI's peripheral bus, through which the DSP reaches the blocks
it shares with the MCU. The core is written from TI's public manuals, read for facts: the
[CPU Reference Guide](https://www.ti.com/lit/pdf/spru371) (SPRU371) and the
[mnemonic instruction set](https://www.ti.com/lit/pdf/spru374) (SPRU374).

`ngfxe-cpu-c55x` is `Lead3<B: C55xBus>`. `Config::lead3()` is the machine the firmware runs on (its page model, its
status register layout). `Config::rev2()` is TI's revision-2 machine as the manuals describe it, for their
conformance suites.

- The decoder is `ngfxe-isa-c55x`'s: one row per row of TI's opcode table and one per Lead3 delta. An unknown form
  decodes as an explicit unknown, never as a no-op. The encoding (rows, fields, addressing modes, the memory-mapped
  registers' names) lives there. The core holds what an instruction does.
- The delta register (`ngfxe-c55x-deltas`) lists every place the Lead3 departs from TI's documents, with its
  evidence and the test that decides it. The core's tests and the reference's are both checked against it.
- Stop and report: the core stops on every unknown (an undecoded form, an undeclared memory-mapped register, an
  access nothing decodes) rather than guess.
- Eleven rows stop too where a reserved bit of theirs is set (the register's `R2-LATER-FORMS`). TI's
  [manual of revision 3](https://www.ti.com/lit/ug/swpu067e/swpu067e.pdf) has other instructions in those bits, and
  which of the two these cores have is not known. The core stops when it is about to run one, not when it or the
  translator reads over the bytes. In the apps the modem's DSP goes on with the older instruction and the log says so
  (`Switch::DspReadsOn`).
- Time: a cost model per instruction class [S], the bus's wait states, an instruction-cache model and an exact
  clock ratio (`Clock { num, den }`).
- The die's facts (`CoreFacts`: how its vectors, `mmap()` operands and status bits behave) are a constant of the
  bus type, `C55xBus::CORE`. The bus is already one type per die, so the core needs no knob and no state for them.

The DSP as an agent is the Lead3 subsystem's `agent::Agent<B: C55xBus>` (`ngfxe-subsys-lead3`). It is the core with
its gate (hold, clock control, `IDLE`, power, a stalled bus access), its reset pulses, its interrupt inputs and its
local time. The machine runs it beside the MCU in each step, and run-ahead lets it run past step boundaries
(`Lead3::run_ahead`).

## LLE and HLE

### The MDI boundary

The MCU and the DSP talk through a mailbox, the MDI. It is a window of RAM both reach (the API RAM). The window holds
two rings (MCU to DSP, DSP to MCU), their cursors and a frame counter. Its interrupts tell the MCU the DSP posted or
took a record.

The layouts are measured facts of the DSP programs [C]: two rings of 250 elements on the 6220, 6610i, 7250i, 3100 and
8310 builds; a DSP-to-MCU ring of 500 on the 3220, 5140 and 6020 builds, the later DSP generation
(`ngfxe-products-upp`'s `src/shared/dsp.rs`).

`ngfxe-dsp` holds the boundary: `MailboxModel`, the contract of a timed model behind the mailbox (the stand-in, a
replay, nothing), and its ports.

The mailbox itself is one codec, `ngfxe-mdi`:

- the window's geometry;
- the rings and records that both the machine's MDI block and the stand-in use;
- the tap, which reads both sides' records from the API RAM alone, so its transcript compares implementations.

The records' vocabulary is there too (`ngfxe_mdi::msg`).

LLE and HLE on the UPP boards:

| | LLE: the phone's own DSP code | HLE: the stand-in |
|---|---|---|
| what runs | the Lead3 core, running the DSP program the MCU image carries | `ngfxe-dsp-hle-mdi`'s `HleDsp`, answering the MCU at the mailbox |
| how the MCU meets it | through the hardware: shared memory, the DSP interface block, the interrupt and timer block | through `MailboxModel`'s hooks, a timed model in the device phase |
| the radio | bursts through the modelled RF path to the network's burst front end (`ngfxe-bts`'s `Bts`, section `net.air`); the DSP is its own modem | layer 2 blocks at the network's port (`AirL2`) |
| speech in calls | the phone's own codecs | no speech coding: the far end's built-in sound, by the number called, is played straight to the mixer |
| translator, run-ahead | yes | no |
| snapshots | D4SN version 3 | D4SN version 2 |

The other nodes run the DSP's own code alone, and all have translators. TIKU's and WD2's have run-ahead too. A machine
with more than one medium or node writes D4SN version 4: the 6230 (NOR and NAND), the 9500 and the 7710 always, the
7610 and the 6600 with a memory card in the slot. Without a card these two write version 3.

### The stand-in

The stand-in models layer 1, the tones, the MIDI player and the speech functions, but not speech coding, ciphering or
neighbour cells. The phones' DSP runs Beatnik's synthesiser as Nokia built it in. The stand-in's model of it is
written from the DSP's program as measured, and carries six tables of Beatnik's
[miniBAE](https://github.com/heyigor/miniBAE) that the program holds word for word.

This layering, a stand-in behind one seam that the real DSP can take over, follows the DCT-3 emulators
[nokia-dct3-re](https://github.com/bitplane/nokia-dct3-re) and [Noks](https://github.com/jmacato/Noks).

The stand-in needs a second composition of the UPP node, with its own memory map (`ngfxe-node-upp`'s
`config::MemoryMap`) and model halves per mode. That idiom is allowed only in the UPP's crates and at the sites
`repo-policy.toml`'s `[compositions]` lists (`cargo xtask check-compositions`).

### Which runs by default

Every build runs LLE by default. Every product's pairing names the DSP's own code (`DspDefaults::All(DspImpl::Lle)`
on the UPP products; per slot on the 6230), and no registered build overrides it. The phone's own code is the truth,
carries speech and needs no knowledge of the program.

The stand-in is offered only for the programs it knows: the six builds of the 6220 (MCU 04.08, 06.34) and the 6610i
(03.10, 04.10, 04.20, 04.40). Their reference dies and goldens were recorded on it (`recorded_dsp` in
`ngfxe-products-upp`'s `src/shared/builds.rs`), so the factory and the scenario tiers run those six builds on it. The
3220, 5140, 6020, 7250i, 3100 and 8310 builds run their own DSP code only.

How a session decides (`ngfxe-emu-session`'s and `ngfxe-catalogue`'s `src/dsp.rs`):

- `--dsp` left out: each slot runs its build's override, else its pairing's rule, else the DSP's own code where this
  build of ngfxe offers it. A build without LLE mode (the web's `ngfxe_web_core` module) runs the stand-in instead
  where it knows the program, and says so. A slot it can run nothing of is refused in words.
- `--dsp lle`, `hle`, `null`, `replay:FILE` or `shadow` sets every slot. `--dsp upp.dsp=lle` names one.
- `--dsp hle` on a program the stand-in does not know is refused in words, never degraded silently.
- `ngfxe identify --json` lists each slot with its default and what it can run.

Four defaults, each where it is decided, on purpose:

| Where | Default | Why |
|---|---|---|
| the options as saved (`DspChoice`'s default) and the app protocol's `DspMode` | `hle` | options written before the run's default was resolved at the edge read as they were written |
| a run with `--dsp` left out | the catalogue's, per slot | the rule above, resolved by the session at the edge (`ngfxe-emu-session`'s `dsp::at_the_edge`) |
| the launchers (the desktop's `dsp.toml`, the web app's) | `lle` | the phone's own code, the first the launchers offer (`ngfxe-app-shell`'s `dsp::DEFAULT`) |
| the app's probe | `hle` | the protocol's default (`DspMode::default`), where a probe names none |

## The DSP slot

The implementation is chosen per DSP slot, named `<node id>.<agent>` (the UPP boards have one, `upp.dsp`), as an
`ngfxe_emu_core::DspImpl`:

| `DspImpl` | Behind the mailbox | The Lead3 agent |
|---|---|---|
| `Lle` | the phone's DSP code on the core | runs |
| `Hle` | the stand-in, at the device phase's DSP slot | gated for good |
| `Null` | nothing: the mailbox is never serviced; what the MCU does then is the measurement | gated for good |
| `Replay` | a recorded mailbox transcript played back: a regression instrument | gated for good |
| `Shadow` | LLE drives; the stand-in predicts from the tap; a comparator counts the differences in the fields it compares, the pairs too far apart in time and the records missing or extra | runs |

`Replay` and `Shadow` are instruments, never a default.

The slot is `ngfxe-dsp`'s `DspSlot<H, R, S>` (`src/slot.rs`), generic over what each implementation is on its node.
Its variants' order (`Null`, `Hle`, `Replay`, `Lle`, `Shadow`) is fixed, since the nodes' matches compile to it. The
slot saves only its implementation's own section. In the `Lle` and `Shadow` arms the Lead3 is the node's agent 1,
beside the ARM, with its own bus master.

## How processors are checked

A core is checked against references written apart from it. Firmware trials need dies, which never enter the tree,
and skip loudly without them.

| Core | Checks |
|---|---|
| ARM | the [SingleStepTests](https://github.com/SingleStepTests/ARM7TDMI) vectors (kept outside git, `NGFXE_SINGLESTEP`): the core fails exactly the vectors mGBA fails; every decode class against mGBA's dispatch tables; the quirks, cycles, tripwire, LST1 and accelerators against the interpreter (`ngfxe-cpu-arm`'s `tests/`); the 6230's image from reset to its MMU on, in step with [Unicorn](https://www.unicorn-engine.org) 2's TI925T run out of process (`tests/tests/tiku_mcu_boot.rs`); the 7610's from reset to its kernel's first thread switch the same way, with one difference declared, a branch into ARM state at a halfword address, which ARMv4T leaves UNPREDICTABLE (`tests/tests/wd2_boot.rs`) |
| C55x | the encoding table's round trip; the firmware's DSP code as a decode corpus, compared with a stock [radare2](https://github.com/radareorg/radare2) run out of process; TI's worked examples; the N-version differential against `ngfxe-c55x-ref` (every row, random programs, the mode matrices, the firmware's own paths replayed); mutation testing. The suites (the encoding round trip to the mutation tests) are in [the core's test table](../../src/emulator/libs/cpu/ngfxe-cpu-c55x/README.md#tests) |
| translators | lockstep against the interpreter over every executor and compile schedule (`tests/tests/xlat_*.rs`); the browser executor in Node and a headless browser (`cargo xtask xlat-web gate`); the engine with a toy guest |

The reference is independent. `ngfxe-c55x-ref` is a second C55x, written apart from the core:

- its decoder is transcribed from TI's [algebraic instruction set](https://www.ti.com/lit/pdf/spru375) (SPRU375),
  where the core's comes from the mnemonic one;
- its semantics are a naive executable specification that stops wherever the sources leave a case open.

The reference never reaches the core, its decoder or the translator, by any chain (`repo-policy.toml`'s
`[layers.forbidden]`, `cargo xtask check-layers`). The two share only the delta register and a plain description of
machine state, a row identity and raw field bits. `ngfxe-c55x-kit` adapts the core to the reference's drivers. A
disagreement changes the reference only where its own sources decide.

The machine around them is checked the same way. Run-ahead's levers are switched on and off over the same state,
and the snapshots must be byte-identical ([how run-ahead stays exact](machine.md#how-it-stays-exact)).
