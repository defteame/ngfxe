<!-- SPDX-License-Identifier: MPL-2.0 -->

# Adding a processor

How to add an instruction-set core, the code that runs a CPU's or a DSP's instructions, and optionally a translator
front end for it. This page is for contributors.

ngfxe has three instruction-set cores:

- the ARM7TDMI that runs a UPP phone's main firmware (the MCU);
- the ARMv4T core that runs TIKU's TI925T and the 7610's TI915T;
- the Lead3, the C55x-family DSP beside the UPP's ARM.

See [processors and the DSP](../architecture/processors-and-dsp.md), and the overview for
[where they sit](../architecture/overview.md#where-the-processors-sit). The words used here are
[the overview's](../architecture/overview.md#words).

## The crates

| Piece | Crate | Folder | Layer |
|---|---|---|---|
| the decoder: encoding table, lengths, disassembler | `ngfxe-isa-<isa>` (`ngfxe-isa-arm`, `ngfxe-isa-c55x`) | `src/shared/libs/isa/` | `isa` |
| the core: the interpreter | `ngfxe-cpu-<isa>` (`ngfxe-cpu-arm`, `ngfxe-cpu-c55x`) | `src/emulator/libs/cpu/` | `cores` |
| a translator front end, optional | `ngfxe-xlat-<isa>` (`ngfxe-xlat-arm`, `ngfxe-xlat-c55x`) | `src/emulator/libs/translator/` | `translator` |
| an independent reference, where one exists | a development crate (`ngfxe-c55x-ref`) | `tools/c55x/` | `dev` |

The decoder depends on nothing of the emulator, so any tool may use it. The firmware tools decode the DSP's code with
`ngfxe-isa-c55x`.

A core variant (a byte order, an MMU, a coprocessor, a regime lag) is a type in its core crate, never a crate of its
own. `ngfxe-cpu-arm` has these, each a `CoreVariant`:

- `Arm7tdmiBe32`, the UPP's;
- `Arm7tdmiLe`;
- `Ti925tLe`, TIKU's;
- `Ti915tLe`, the 7610's.

A die's identification registers are a type of its coprocessor's (`Ti915tIds`).

The decoder, the core and the front end are `no_std` and build for `wasm32-unknown-unknown` as well as natively. They
hold no host access and no global state (`cargo xtask check-no-globals`). `cargo xtask check-layers` holds their
dependencies to [the layering rules](../architecture/overview.md#the-layering-rules).

## The steps

1. The decoder, `ngfxe-isa-<isa>`, with its row in `repo-policy.toml`.
2. The core, `ngfxe-cpu-<isa>`: its bus trait, [the machine's traits](#what-a-core-implements) and
   [its saved state](#its-saved-state).
3. The kind: a `CoreKind` or `DspKind` member in `src/emulator/libs/phones/ngfxe-desc/src/silicon.rs`, with its key in
   the machine digest and its name (`CoreKind::name` and `article`, `DspKind::name`). The names match every kind, so a
   new kind does not compile until its name is written. The SoC revision's literal in `ngfxe-parts` names it in its
   `cores` or `dsps`.
4. The family's verdict: the kind in the family's `Capabilities` (`cores`, `dsps`) in its products crate's
   `src/lib.rs`. The catalogue refuses, in words, a board whose core no crate runs (`ngfxe-catalogue`'s
   `src/modelled.rs`).
5. The node, which:
   - builds the core, of a type named in its code (`Arm7tdmi::<Arm7tdmiBe32, Fab>` on the UPP,
     `Arm<Ti925tLe, Fab>` on TIKU, `Arm<Ti915tLe, Fab>` on WD2);
   - implements the core's bus trait over its fabric;
   - lists the core among its agents (`Node::agents`, each an `AgentInfo` with its bus master and clock domain);
   - runs it from `Node::run_agent`;
   - adds its section to the node's section table.

   The node crate's lists of what it runs (such as `ngfxe-node-upp`'s `CORES` and `DSPS`) must equal the family's.
   `ngfxe-assembly`'s `tests/capabilities.rs` holds them.
6. [Its checks](#its-checks), and optionally [a translator front end](#a-translator-front-end).

### A core's facts

A core is a measured fact of its chip. The SoC revision's descriptor lists:

- its cores, each a `CoreFacts`: a `CoreKind`, its byte order, the identification registers the firmware reads;
- its DSPs, each a `DspFacts`.

The vocabulary names kinds no crate runs (`Arm926ejs`, `Lead3Ph3`, `C54x`). A core whose kind no evidence names is
`Fact::Unknown`. Boards with either are refused.

A kind leaves some of a core's behaviour open, and only a die's software shows which way it goes. The core takes it
from a type:

- the Lead3 takes its facts from its bus (`C55xBus::CORE`);
- the ARM takes its regime lag from its variant (`CoreVariant::REGIME_LAG`): 0 unless a die's software relies on the
  instructions its pipeline has already fetched.

A processor beside the SoC with a program of its own is a node or an item of the product catalog's hardware
inventory. Its entry's `processor:` block says its instruction set, its program and its interface. How the emulator
models it is that entry's `processor:` block in the emulator's data (`src/emulator/data/hardware.yaml`).

## What a core implements

The traits are `ngfxe-emu-core`'s, except the core's own bus trait
([how a core meets the machine](../architecture/processors-and-dsp.md#how-a-core-meets-the-machine)):

| Trait | What |
|---|---|
| `Processor` | its interrupt inputs (`set_irq_inputs`), `reset`, `invalidate_code`, `visit` (its state, to the snapshot visitor) and `debug` |
| `RunOn<B>` | `run(bus, limit)`, the hot path, returning a `RunExit` (`Gated` for an idle instruction or a stopped clock) |
| `DebugPort` | registers by name, the pc, breakpoints |
| its own bus trait (`ArmBus`, `C55xBus`) | what the node's fabric implements; a core names no SoC and holds no constant of one |

A node crate composes each core as one of its agents
([nodes and agents](../architecture/machine.md#nodes-agents-and-links)). On the UPP node the ARM is the MCU. The Lead3
sits in the [DSP slot](../architecture/processors-and-dsp.md#the-dsp-slot) `upp.dsp`, beside the megacell TI puts
around the core (`ngfxe-ip-lead3`): its bus bridge, I/O pages and DMA. Under
[LLE](../architecture/processors-and-dsp.md#lle-and-hle), the Lead3 subsystem (`ngfxe-subsys-lead3`) wraps the core
as an agent with its gate, reset pulses and interrupt lines.
[Where each kind of work lands](../architecture/hardware-coverage.md#where-each-kind-of-work-lands) says a DSP is served
by its megacell's subsystem.

## A node crate's layout

A node crate (`ngfxe-node-<line>`, in `src/emulator/libs/nodes/`) composes one SoC line's die. `ngfxe-node-upp` and
`ngfxe-node-tiku` keep the seams they share in files of the same names. A new one starts from them, as
`ngfxe-node-wd2` does.

| File | What it holds |
|---|---|
| `lib.rs` | the crate's docs, its modules and re-exports, and the node kind's facts others read by name: `BEHAVIOUR` (one `pub const` line, which `cargo xtask images` reads as text; a new node kind starts its table under [the behaviour number](../architecture/machine.md#versions-and-the-behaviour-number)), the time base, the bus masters |
| `builder.rs`, `config.rs` | the builder, `<Line>Builder::build`, of the shape in `ngfxe_emu_core::build`; the node's knobs, `<Line>Options`, holding `run: RunKnobs` (`ngfxe-emu-instruments`' run knobs) beside the line's own |
| `build.rs`, `board.rs` | the node built from its resolved node; what the assembly reads of a board without building its node (`BoardFacts`; TIKU's few sit in `build.rs`) |
| `node.rs`, `fabric.rs` | the node (`Node`, `StepNode`, the step, its sections); the bus under the core, the device phase, the reset |
| `devs.rs`, `ports.rs`, `wiring.rs` | the models and their `DeviceSet`; the adapters between them; what each block's outputs drive |
| `surface.rs`, `bootrom.rs`, `keys.rs` | `PhoneIo` and `Inspect`; the on-chip boot ROM's stand-ins; the board's keys (the UPP's in `board/keys.rs`) |
| `capabilities.rs`, `coverage.rs`, `runner.rs` | what the crate models, as tables its family's `Capabilities` is held to; the blocks as `--coverage` reads them; the instruments that look between instructions |

A new line's crate also takes its place in the assembly, `ngfxe-assembly`:

- its feature `node-<line>`, in the assembly's `Cargo.toml`;
- its variant of `AnyNode`, in `src/any.rs`;
- in `src/build.rs`, its variant of `NodeKnobs` and its arm in each dispatch on `SocKind`.

Its arm of `node` fills the framework's `BootState` and the machine's `MachineFacts`, so the machine names no type of
the new crate. `BootState` (`ngfxe_emu_core::build`) holds where the CPU starts and the word its die's boot rule read.
`MachineFacts` is in `ngfxe-assembly`'s `src/facts.rs`.

A module that grows parts keeps its file and gains a folder of the same name (`node.rs` and `node/`).

A debt row no model's `FIDELITY` carries is an entry of its module's `DEBT` list
([how a model declares its rung](../reference/known-limitations.md#how-a-model-declares-its-rung)).

## Its saved state

A core's state is one [section](../architecture/machine.md#sections) whose leaf is named for its instruction set,
`arm` or `c55x`, declared with `ngfxe_emu_core::leaf!` (`ngfxe-cpu-arm`'s is `leaf!("arm", STATE_VERSION)`). The node
composes `<agent>.<leaf>`. The section's layout is fixed, versioned and written byte for byte.

Add its line to `tests/golden/schema/shapes.tsv`, which `tests/tests/section_shapes.rs` holds. A shape that moves
takes a new version.

## Its checks

Check a core against references written apart from it
([how processors are checked](../architecture/processors-and-dsp.md#how-processors-are-checked)):

- Unit tests in the core crate, by behaviour: quirks, cycles, the state section, the trace.
- A single-step suite where one exists, otherwise vectors of your own. The ARM core runs
  [SingleStepTests/ARM7TDMI](https://github.com/SingleStepTests/ARM7TDMI)'s vectors
  (`src/emulator/libs/cpu/ngfxe-cpu-arm/tests/singlestep.rs`).
- An independent reference sharing no code with the core, as `ngfxe-c55x-ref` is for the C55x. A `[layers.forbidden]`
  row in `repo-policy.toml` keeps it apart. An error both share proves nothing.
- The firmware: the decoder walks its code, and the trials run it on the core. Each claim rests on the firmware's own
  evidence ([evidence tags](../../CONTRIBUTING.md#evidence-tags)).

[The gate](../../CONTRIBUTING.md#the-gate) says how to run them: its `default` tier adds the firmware trials, `long` the
SingleStepTests. [Setup](../../CONTRIBUTING.md#setup) names the data folders those tiers read, `NGFXE_SINGLESTEP` among
them.

## A translator front end

A translator turns guest code into blocks run natively. It must leave the machine exactly as the interpreter does
([the code translator](../architecture/processors-and-dsp.md#the-code-translator)).

The engine, `ngfxe-xlat`, depends on no guest crate. Its executors serve every front end: `ngfxe-xlat-native` on the
desktop and `ngfxe-xlat-wasm` in the browser.

A front end, `ngfxe-xlat-<isa>`, depends on the engine and on what it decodes with:

- `ngfxe-xlat-arm` on `ngfxe-isa-arm`;
- `ngfxe-xlat-c55x` on `ngfxe-cpu-c55x`'s pre-decoded bundles.

A front end:

1. Implements `Guest` and `Wire`:
   - `Guest`: the register file and field table, its part of the frame, the memory lowering, the helpers a block
     calls;
   - `Wire`, which carries a block's making as bytes so the browser's second worker can make blocks from copies of
     the code.

   The IR's optional services (`Guest::ATTR`, `Guest::MIRROR`, `Inst::PortRead` and the rest) are a guest's to leave
   out. The C55x uses them all. The ARM and the tests' toy guest (`ngfxe-xlat-testkit`) use none.
2. Makes blocks from the core's own decode. Each instruction's semantics are the interpreter's, cycles and counts
   included. Whatever it leaves out ends the block, and the interpreter runs it.
3. Runs them through a dispatcher: blocks made at a hot count, linked, and dropped when their code is written.
4. Reaches the core without the core naming it, either:
   - through a trait of the core's own (`Blocks<B>` in `src/emulator/libs/cpu/ngfxe-cpu-c55x/src/xlat.rs`), or
   - from the node between the interpreter's steps (`ngfxe-node-upp`'s `mcu_xlat`).

   The host's executors reach the node through its builder's `Accel`.
   [The code translator](../architecture/processors-and-dsp.md#the-code-translator) says where `ngfxe-node-upp` binds
   both translators, its cargo features choosing the executor.
5. Passes its own lockstep against the interpreter. The C55x's runs the recorded worlds on every executor:
   `tests/tests/xlat_lockstep.rs` on the engine's safe executor and the desktop one, `cargo xtask xlat-web gate` on
   the browser's. [`ngfxe-xlat-web`'s README](../../tools/lab/ngfxe-xlat-web/README.md) says what the worlds are and
   where they come from. The ARM's runs the core's single-step vectors as one-instruction blocks on the safe executor,
   and every fourth one on the desktop executor too
   (`src/emulator/libs/translator/ngfxe-xlat-arm/tests/singlestep.rs`).
