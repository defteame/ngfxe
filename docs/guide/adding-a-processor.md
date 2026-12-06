<!-- SPDX-License-Identifier: MPL-2.0 -->

# Adding a processor

How to add an instruction-set core, the code that runs a CPU's or a DSP's instructions, and optionally a translator
front end for it. ngfxe has three: the ARM7TDMI that runs a UPP phone's main firmware (the MCU), the ARMv4T core that
runs TIKU's TI925T, and the Lead3, the C55x-family DSP beside the UPP's ARM
([processors and the DSP](../architecture/processors-and-dsp.md);
[where they sit](../architecture/overview.md#where-the-processors-sit)).

## The crates

| Piece | Crate | Folder | Layer |
|---|---|---|---|
| the decoder: encoding table, lengths, disassembler | `ngfxe-isa-<isa>` (`ngfxe-isa-arm`, `ngfxe-isa-c55x`) | `src/shared/libs/isa/` | `isa` |
| the core: the interpreter | `ngfxe-cpu-<isa>` (`ngfxe-cpu-arm`, `ngfxe-cpu-c55x`) | `src/emulator/libs/cpu/` | `cores` |
| a translator front end, optional | `ngfxe-xlat-<isa>` (`ngfxe-xlat-arm`, `ngfxe-xlat-c55x`) | `src/emulator/libs/translator/` | `translator` |
| an independent reference, where one exists | a development crate (`ngfxe-c55x-ref`) | `tools/c55x/` | `dev` |

The decoder depends on nothing of the emulator, so any tool may use it: the firmware tools decode the DSP's code with
`ngfxe-isa-c55x`. A core variant (a byte order, an MMU, a coprocessor) is a type in its core crate, never a crate
of its own: `ngfxe-cpu-arm` has `Arm7tdmiBe32` (the UPP's), `Arm7tdmiLe` and `Ti925tLe` (TIKU's), each a
`CoreVariant`. The decoder, the core and the front end are `no_std`, build for `wasm32-unknown-unknown` as well as
natively, and hold no host access and no global state (`cargo xtask check-no-globals`); `cargo xtask check-layers`
holds their dependencies to [the layering rules](../architecture/overview.md#the-layering-rules).

## The steps

1. The decoder, `ngfxe-isa-<isa>`, with its row in `repo-policy.toml`.
2. The core, `ngfxe-cpu-<isa>`: its bus trait, the machine's traits ([below](#what-a-core-implements)), its saved
   state ([below](#its-saved-state)).
3. The kind: a `CoreKind` or `DspKind` member in `src/emulator/libs/phones/ngfxe-desc/src/silicon.rs`, with its
   key in the machine digest and its name (`CoreKind::name` and `article`, `DspKind::name`); the SoC revision's
   literal in `ngfxe-parts` names it in its `cores` or `dsps`. The names match every kind, so a new kind does not
   compile until its name is written.
4. The family's verdict: the kind in the family's `Capabilities` (`cores`, `dsps`) in its products crate's
   `src/lib.rs`. The catalogue refuses, in words, a board whose core no crate runs (`ngfxe-catalogue`'s
   `src/modelled.rs`).
5. The node builds the core from the SoC revision's facts, implements the core's bus trait over its fabric, lists
   the core among its agents (`Node::agents`, each an `AgentInfo` with its bus master and clock domain), runs it from
   `Node::run_agent`, and adds its section to the node's section table. The node crate's lists of what it runs (such
   as `ngfxe-node-upp`'s `CORES` and `DSPS`) must equal the family's; `ngfxe-assembly`'s `tests/capabilities.rs`
   holds them.
6. Its checks ([below](#its-checks)), and optionally [a translator front end](#a-translator-front-end).

A core is a measured fact of its chip: the SoC revision's descriptor lists its cores (`CoreFacts`: a `CoreKind`, its
byte order, the identification registers the firmware reads) and its DSPs (`DspFacts`). The vocabulary names kinds no
crate runs (`Arm926ejs`, `Lead3Ph3`, `C54x`), and a core whose kind no evidence names is `Fact::Unknown`: their boards
are refused. A processor beside the SoC with a program of its own is an item of the product catalog's hardware
inventory, whose `processor:` block says its instruction set, its program and its interface; how the emulator models it
is that item's `processor:` block in the emulator's data (`src/emulator/data/hardware.yaml`).

## What a core implements

The traits are `ngfxe-emu-core`'s
([how a core meets the machine](../architecture/processors-and-dsp.md#how-a-core-meets-the-machine)):

| Trait | What |
|---|---|
| `Processor` | its interrupt inputs (`set_irq_inputs`), `reset`, `invalidate_code`, `visit` (its state, to the snapshot visitor) and `debug` |
| `RunOn<B>` | `run(bus, limit)`, the hot path, returning a `RunExit` (`Gated` for an idle instruction or a stopped clock) |
| `DebugPort` | registers by name, the pc, breakpoints |
| its own bus trait (`ArmBus`, `C55xBus`) | what the node's fabric implements; a core names no SoC and holds no constant of one |

A node crate composes each core as one of its agents
([nodes and agents](../architecture/machine.md#nodes-agents-and-links)). On the UPP node the ARM is the MCU, and the
Lead3 sits in the [DSP slot](../architecture/processors-and-dsp.md#the-dsp-slot) `upp.dsp`, beside the megacell TI
puts around the core (its bus bridge, I/O pages and DMA: `ngfxe-ip-lead3`). Under
[LLE](../architecture/processors-and-dsp.md#lle-and-hle), the Lead3 subsystem (`ngfxe-subsys-lead3`) wraps the core
as an agent with its gate, reset pulses and interrupt lines.

## A node crate's layout

A node crate (`ngfxe-node-<line>`, in `src/emulator/libs/nodes/`) composes one SoC line's die. The two that exist,
`ngfxe-node-upp` and `ngfxe-node-tiku`, keep the seams they share in files of the same names; a new one starts from
them.

| File | What it holds |
|---|---|
| `lib.rs` | the crate's docs, its modules and re-exports, and the node kind's facts others read by name: `BEHAVIOUR` (one `pub const` line, which `cargo xtask images` reads as text; a new node kind starts its table under [the behaviour number](../architecture/machine.md#versions-and-the-behaviour-number)), the time base, the bus masters |
| `builder.rs`, `config.rs` | the builder, `<Line>Builder::build`, of the shape in `ngfxe_emu_core::build`; the node's knobs, `<Line>Options`, holding `run: RunKnobs` (`ngfxe-emu-instruments`' run knobs) beside the line's own |
| `build.rs`, `board.rs` | the node built from its resolved node; what the assembly reads of a board without building its node (`BoardFacts`; TIKU's few sit in `build.rs`) |
| `node.rs`, `fabric.rs` | the node (`Node`, `StepNode`, the step, its sections); the bus under the core, the device phase, the reset |
| `devs.rs`, `ports.rs`, `wiring.rs` | the models and their `DeviceSet`; the adapters between them; what each block's outputs drive |
| `surface.rs`, `bootrom.rs`, `keys.rs` | `PhoneIo` and `Inspect`; the on-chip boot ROM's stand-ins; the board's keys (the UPP's in `board/keys.rs`) |
| `capabilities.rs`, `coverage.rs`, `runner.rs` | what the crate models, as tables its family's `Capabilities` is held to; the blocks as `--coverage` reads them; the instruments that look between instructions |

A new line's crate also takes an arm in the assembly's dispatch (`ngfxe-assembly`'s `src/build.rs`: its `NodeKnobs`
variant and its arm of `node`), which fills the framework's `BootState` (`ngfxe_emu_core::build`: where the CPU starts
and the word its die's boot rule read) and the machine's `MachineFacts` (`ngfxe-assembly`'s `src/facts.rs`), so the
machine names no type of the new crate. A module that grows parts keeps its file and gains a folder of the same name
(`node.rs` and `node/`). A debt row no model's `FIDELITY` carries is an entry of its module's `DEBT` list
([how a model declares its rung](../reference/known-limitations.md#how-a-model-declares-its-rung)).

## Its saved state

A core's state is one [section](../architecture/machine.md#sections) whose leaf is named for its instruction set,
`arm` or `c55x`, declared through `ngfxe_emu_core::section`; the node composes `<agent>.<leaf>`. Its layout is fixed,
versioned and written byte for byte. Add its line to `tests/golden/schema/shapes.tsv` (held by
`tests/tests/section_shapes.rs`); a shape that moves takes a new version.

## Its checks

Check a core against references written apart from it
([how processors are checked](../architecture/processors-and-dsp.md#how-processors-are-checked)):

- unit tests in the core crate, by behaviour: quirks, cycles, the state section, the trace;
- a single-step suite where one exists: the ARM core runs
  [SingleStepTests/ARM7TDMI](https://github.com/SingleStepTests/ARM7TDMI)'s vectors
  (`src/emulator/libs/cpu/ngfxe-cpu-arm/tests/singlestep.rs`); otherwise vectors of your own;
- an independent reference sharing no code with the core, as `ngfxe-c55x-ref` is for the C55x, kept apart by a
  `[layers.forbidden]` row in `repo-policy.toml`: an error both share proves nothing;
- the firmware: the decoder walks its code, and the trials run it on the core, each claim resting on the
  firmware's own evidence ([evidence tags](../../CONTRIBUTING.md#evidence-tags)).

## A translator front end

A translator turns guest code into blocks run natively, and must leave the machine exactly as the interpreter does
([the code translator](../architecture/processors-and-dsp.md#the-code-translator)). The engine, `ngfxe-xlat`, depends
on no guest crate; its executors `ngfxe-xlat-native` (desktop) and `ngfxe-xlat-wasm` (browser) serve every front end.
A front end, `ngfxe-xlat-<isa>`, depends on the engine and on what it decodes with (`ngfxe-xlat-arm` on
`ngfxe-isa-arm`, `ngfxe-xlat-c55x` on `ngfxe-cpu-c55x`'s pre-decoded bundles), and:

1. implements `Guest` (the register file and field table, its part of the frame, the memory lowering, the helpers a
   block calls) and `Wire`, which carries a block's making as bytes so the browser's second worker can make blocks
   from copies of the code. The IR's optional services (`Guest::ATTR`, `Guest::MIRROR`, `Inst::PortRead` and the
   rest) are a guest's to leave out: the C55x uses them all, the ARM and the tests' toy guest (`ngfxe-xlat-testkit`)
   none;
2. makes blocks from the core's own decode, each instruction's semantics the interpreter's, cycles and counts
   included; whatever it leaves out ends the block, and the interpreter runs it;
3. runs them through a dispatcher: blocks made at a hot count, linked, and dropped when their code is written;
4. reaches the core without the core naming it: through a trait of the core's own (`Blocks<B>` in
   `src/emulator/libs/cpu/ngfxe-cpu-c55x/src/xlat.rs`) or from the node between the interpreter's steps
   (`ngfxe-node-upp`'s `mcu_xlat`); the host's executors reach the node through its builder's `Accel`;
5. passes the lockstep: `tests/tests/xlat_lockstep.rs` and `cargo xtask xlat-web gate` run it against the interpreter
   on every executor, with one-instruction blocks over the core's single-step vectors where they exist
   (`src/emulator/libs/translator/ngfxe-xlat-arm/tests/singlestep.rs`).
