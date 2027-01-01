<!-- SPDX-License-Identifier: MPL-2.0 -->

# The machine

This page covers how ngfxe runs one phone: its processors, devices, clock and saved state. It is for contributors.

The machine names no chip. A phone's hardware comes in as nodes built by their own crates.

The machine's layers are in [the overview](overview.md#the-layers), its cores in
[processors and the DSP](processors-and-dsp.md).

| Crate | Holds |
|---|---|
| `ngfxe-emu-core` | time, events, effects, the node and processor traits, the surface and inspector seams, the pin kit |
| `ngfxe-emu-bus` | stores, views, devices |
| `ngfxe-emu-machine` | the step, snapshots |
| `ngfxe-emu-state` | sections, the snapshot file, the rewind ring |
| `ngfxe-emu-session`, `ngfxe-emu-proto` | the session frontends drive, and its protocol |

These crates keep no global state and leave the host to the host crates
([the host boundary](overview.md#host-boundary)). The machine computes in integers. Floats appear only in report lines,
and the root `clippy.toml` bans the float functions whose results differ between platforms. The session reaches a
concrete machine only through `ngfxe-assembly` ([the generic-machine rule](overview.md#generic-machine-rule)).

On this page:

- [Nodes, agents and links](#nodes-agents-and-links), [time](#time)
- [The step](#the-step), [timed models and events](#timed-models-and-events), [effects](#effects), [ports](#ports)
- [The host side](#the-host-side), [the world](#the-world)
- [An option, from flag to node](#an-option-from-flag-to-node)
- [State and saves](#state-and-saves): sections, snapshots, replay logs, media, versions and the behaviour number
- [Determinism](#determinism), [run-ahead](#run-ahead)

## Nodes, agents and links

A node is one SoC's fabric (stores, views, devices, nets) and the processors on it. An agent is the node's
record of one processor: its bus master, clock domain, local time and gate (why it is stopped). The traits, in
`ngfxe-emu-core`:

- `Node`, and `StepNode` for the node that carries the step clock (its agent 0, the MCU, is the step agent);
- `NodeRun`, for a node beside the step node, which runs its own loop to a horizon the machine gives;
- `Links`, the board's links as the machine runs them, and what crosses them: a port's items (`PortId`, `LinkItem`),
  which carry no time, as the machine stamps each send with the sender's time;
- `Processor`, with `RunOn<B>` for the hot run over a bus `B`;
- `Timed`, for a model with timed behaviour.

`ngfxe-assembly` builds `Machine<N: StepNode>` from a resolved board, with an enum over the node crates. So dispatch is
one `match` per call, and the CPU-to-bus path stays monomorphic. Every registered board is one node, built with
`Machine::stepped`. A board of several nodes runs as a joined machine ([several nodes](#several-nodes)); built with
`Machine::new`, it is saved and shown, but not run.

A view is one bus master's address map over the node's stores (`ngfxe-emu-bus`): a region table (`DecodeGeometry`)
and the master's byte order as its type (`View<Be32>`, `View<Le>`). A store holds bytes, never values, so masters of
either byte order share one store with no address swizzled. The UPP node builds every view big-endian, with 64 regions
below 256 MiB. Every node crate names its views' order (`cargo xtask check-view-orders`).

## Time

Time is `Time`, a `u64` count of master ticks. The board supplies its time base (`TimeBase`): a master frequency and a
step frequency that divides it.

On the UPP boards the master is 2.34 GHz and the step is the 26 MHz system clock, 90 ticks a step
(`ngfxe_ip_upp::clock::TIME_BASE`). So every clock of those boards (13, 26, 117, 130 MHz) and GSM's quarter-bit and
frame are whole numbers of ticks.

- The public step (`Steps`) is one tick of the ungated reference clock. `steps` and `now` advance together, through
  sleep and power-off too.
- On the UPP boards the MCU executes one instruction per step while its clock runs, an emulator convention [S]. The
  TIKU node's MCU runs at 26 MHz after reset and at 123.5 MHz [S] on its PLL. Each instruction costs the ARM9TDMI's
  cycles plus the cost of the memory it came from, counted in eighths of a cycle. The core runs each instruction
  that starts before the step ends.
- Clock domains are exact ratios (`ClockDomain`). A clock that divides no master, such as the 32,768 Hz sleep clock,
  is `num / den` ticks a cycle, so no error accumulates.

## The step

`Machine::run` runs steps in a fixed order, numbered 1 to 21 in `ngfxe-emu-machine`'s `src/step.rs` (the `StepNode`
docs map each item to a method):

| Items | What happens |
|---|---|
| 1–3 | the step's top: the run may stop (its budget, a snapshot point, a rewind capture) |
| 4 | switched off: no instruction; the machine jumps to the next possible wake |
| 5 | the plain batch, when allowed |
| 6–16 | the step agent: clock gate, observers, one instruction, the count + 1, interrupt delivery (FIQ before IRQ) |
| 16b | every other running agent (a DSP, or two), by index, from its local time to the step's boundary |
| 17 | the runner's cadences, `now` not yet advanced |
| 18 | `now + 1`, then the device phase |
| 19–20 | the next plain horizon; the tail: watchdog starvation, power-off, a software reset, a model's stop |
| 21 | the sleep skip |

An interrupt an instruction raises is delivered at item 16 of the same step. An interrupt a cadence or the device
phase raises is delivered after the next step's instruction.

The cadences (`Cadence`), in order:

1. the inputs due now;
2. the host links, every 1 ms;
3. the outputs and sound, every 10 ms;
4. a scenario's poll, every 262,144 steps;
5. the interactive session's frame, every off-branch iteration (while on, only its countdown, kept on its 1/60 s grid
   and saved, which ends no batch);
6. an FBUS script, every 256 steps;
7. the network's host script, every 4,096 steps;
8. a screenshot.

### The fast variants

- The plain batch runs many MCU steps in one node call. With both DSPs gated, the TIKU node runs consecutive
  instructions in one stretch until a step needs the machine's attention (`ngfxe-node-tiku`'s `plain`, `stretch`).
  It can skip whole turns of a recognised wait or delay loop (`mcu_wait`). With a DSP awake, the node can run the
  DSP batch while the MCU waits, or let the MCU run ahead and reconcile the processors at the next event
  (`mcu_lead`). Otherwise it interleaves their work step by step.
- The sleep skip jumps over steps while the MCU's clock is stopped, nothing was touched and every agent is gated.
- The switched-off jump passes the steps until a wake.

All three stop at the one horizon (`src/horizon.rs`): the earliest of every cadence, point, capture and the budget.
Audit mode (`Audit::Full`, `Audit::Sampled`) checks each skip against the work it replaced. `tests/event_order.rs`
checks the order item by item.

### Several nodes

A board of several nodes runs as a joined machine (`Machine::joined`, `src/joined.rs`). Node 0 carries the step clock
and runs the step above. Every other node runs beside it (`NodeRun`), its own loop to a time the machine gives. The
links (`Links`, built by `ngfxe-links`) carry what crosses: a UART's characters and flow-control lines, a net's level,
a PCM link's words, and which sound stands on an analogue line. Each link declares its latency, at least 2 master ticks.

- A node's earliest send is its time while an agent runs; with every agent gated, its next due time or the next item
  due to it; and never later than another node's earliest send plus that link's latency, as a send can wake it.
- The step node runs every step whose top comes before anything another node sends can arrive, then hands off. A node
  beside it runs until something another node sends could reach it, and never past the step node's next cadence,
  snapshot point or target.
- The step node's sends leave at the next step's top, stamped with its time there, and its batches end at a step that
  sent. What is due to it is delivered at the first top at or after the due time. A node beside it returns at each
  send and is given each item at its due time.
- Before every cadence and at every stop of `Machine::run`, each node beside the step node is brought to the step
  node's time. A breakpoint in one stops the run (`RunStop::NodeHalted`) with that node where it stopped; a character
  faster than its link was declared for stops the run as a model's stop.

So a run does not depend on how it is sliced or where it is saved; `tests/joined.rs` checks this on two toy nodes.
While the step node is off, what reaches it waits for the next off-branch iteration; with nothing to switch it on, the
run ends only once no other node runs, waits for a time of its own or is due an item. The links' sections (`link.<id>`)
follow the nodes', and the `machine` section counts the links.

## Timed models and events

A timed model implements `Timed`. `next_due` is the earliest time it may change anything, and `advance` brings it to
`now`. All its timed behaviour is in the due function and an idle tick changes nothing, so skipping the quiet window
between dues is exact.

The device phase runs all or nothing. When `now` reaches the earliest due, or a device was touched, every timed model
ticks in the node's fixed order, then the due events fire. The UPP node in LLE mode takes one shortcut. In a phase that
only the CTSI is due at and that nothing touched, the CTSI ticks alone (a phase the audit forces runs whole). The rest
of the phase runs only if that tick changed an output another model or an agent reads, or raised, printed or traced
something. Otherwise ticking the others would have changed nothing. A device access, a write to a watched shared store
and a cadence that reaches a model each end the quiet window.

Events live in one queue (`EventQueue`) sorted by `(deadline, seq)`, where `seq` counts posts. So ties fire in the
order posted on every host. A pending event names a stable callback id (`CallbackId`), never a function, so a snapshot
saves the queue as data.

## Effects

Inside a device access a model gets `&mut self` and `&mut Effects`, nothing else. It may change its own state and queue
work, but never reach the bus, another device, a line or the scheduler. So the borrow checker proves that a device
never re-enters the machine (`ngfxe-emu-core`'s `src/effects.rs`).

- Queued, then applied: raises, lowers and scheduler posts wait until the outermost access returns. The drain
  (`Ctx::drain`) applies them in order.
- A raise or a lower is a command, not a level: a source raised twice is raised twice.
- Bus changes (`BusChange`: a flash chip switching its window between array and command mode) apply first.
- Outside an access (a tick, a scheduler callback, a reset) code acts at once.

## Ports

Where one part calls another synchronously on the hardware, the caller takes a port: a split borrow of the other part,
called at exactly that point. A query port returns an answer (a battery's voltage). A signal port notifies (a pin
changed). What the callee raises joins the same `Effects`.

The calling model defines the port as a trait and the node wraps the concrete model (`ngfxe-dsp`'s `VoicePort`;
`AirL2`, the radio's port to the network).

An unbound peer takes one of three forms, by what the port asks of it:

- `()`, where every method of the port has a default: `impl Port for () {}`, its doc line saying what an unbound
  port does (the CTSI's ports, the UEM's `UemPorts`).
- A named unit struct `NoX`, where the port has methods without a default. The null answers are written once, under a
  name that says what is missing (`ngfxe-ip-upp`'s `pup::NoBoard`, `scu::NoDie`, `mfi::NoTarget`; the ARM core's
  `NoMmu`).
- An uninhabited `enum NoX {}`, where only the peer's type is needed and no value of it ever exists: a peer held as
  an `Option` that stays `None` (`ngfxe-ip-upp`'s `uif::NoPanel` and `uif::NoCamera`, as in `UifPorts::none()`). Each
  method is `match *self {}`.

### The pin kit

The pin kit (`ngfxe-emu-core`'s `src/pins.rs`) carries a bus on a block's pins. A part implements a target once, as
transactions (the three-wire bus's frames). A decoder that knows the pins by their role turns their edges into those
transactions. So the node can place a part behind any block's pins: the TEA5767 FM tuner sits behind the UPP's GenIO
pins and TIKU's PDA GPIO alike. A decoder's bit state is a section of its own.

## The host side

The machine never touches the host. What crosses to the outside is data the session carries:

- through the node's `PhoneIo` (`ngfxe-emu-core`'s `src/surface.rs`): keys, plugs and sensors at the inputs cadence,
  and the cable's and the infrared's bytes at the 1 ms cadence ([host links](apps.md#host-links));
- through [the world](#the-world): calls and short messages at the network's cadence, and web requests and answers as
  plain data, every answer the network takes logged ([the phone's internet](apps.md#the-phones-internet)).

The session (`ngfxe-emu-session`) is host-free and `Send` ([the Send rule](overview.md#send-rule)). Every command
enters through its scripted twin's slot, so a session driven by hand replays as a scripted run.

## The world

The world is what lies outside the phone:

- the virtual operator, `ngfxe-vnet`: one cell and, behind it, just enough BSC, MSC, SMSC and SGSN;
- behind the GGSN, the operator's IP network, `ngfxe-ipnet`.

The world is no node, and `PhoneIo` carries none of it. A node only declares the radio the network binds
(`SurfaceParts::NETWORK`).

- The assembly builds the world (`ngfxe-assembly`'s `world`) from `WorldOptions` (the cell, or none on the air with
  `--net off`, and the host's script) and the node's knobs it takes, before the node. With `--net off` the network is
  still built and saves its sections, but the radio hears none of it.
- The node holds one port of it for the machine's life: the radio layer's `ngfxe_bts::Network`. The node names no
  network crate (the `nodes` layer never reaches `world`).
- The node calls it at its own positions in the step. In HLE mode the DSP calls it through `AirL2` from its tick, in the
  device phase, and inside the MCU's DSPMIF writes it only asks the network for the frame on the air, which brings the
  network's clock up to that write. In LLE mode the burst front end calls it through `Engine`, in the device phase. The
  TIKU node's C-DSP reaches it as the UPP's does in LLE mode.
- Its state is saved where the node registers it: the sections `net` and, with their options, `net.ota`, `net.ip`,
  `net.inet`, `net.poc`, `net.mms` and `net.relay`.

The host reaches the world through the assembly (`ngfxe-assembly`'s `World`):

- the host's script and the network's pump, at the step's item 17;
- the internet port, the relay, the push-to-talk link and the MMSC;
- a suite offered over the air;
- the network as a person sees it (`AnyNode::network`).

On a node without a network every call refuses, as a phone with no network would.

## An option, from flag to node

An option crosses five layers on its way to the models. Each value has one home for its check, its default and its
place in the options' identity:

| Layer | Where | What it owns |
|---|---|---|
| the spelling | `ngfxe-args` (the command line); `ngfxe-app-model`'s `PhoneOptions::apply` (an app's phone) | the flags and a phone's choices, written into `SessionOptions` as the command line spells them; what needs no image is refused here |
| the options | `ngfxe-emu-proto`'s `SessionOptions` | every value's default, the caps a value is judged against, the encoding the replay log's header pins |
| the open | `ngfxe-emu-session`'s `open` | what needs the image or the board: a `--dsp` mode the build does not run, `--keys` against the keypad, the late options judged with `ngfxe-emu-spec`'s grammar |
| the knobs | the session's `upp_options`; the assembly's `NodeKnobs::of_line` | the node's options (`UppOptions`, `TikuOptions`); the run's knobs every node takes (`RunKnobs`, `ngfxe-emu-instruments`); what the machine asks of every node (`NodeBuildOptions`); the world's options (`WorldOptions`) |
| the node | its crate's builder | its models' configurations (`<Block>Config`, [the descriptor rule](overview.md#descriptor-rule)) |

The identity has one formatter, the assembly's `options_text`. The session prints a session's options through it
(`identity_text`) and replaces the hash the assembly made. A machine built without a session (a trial, the bench)
keeps the assembly's own. The DSP mode folds into the hash outside the text (the session's `identity.rs`), so a
snapshot of another mode is refused by its mode's name.

A value written on both sides of a layer boundary, because neither side may name the other, is held equal where both
are seen (the [copy rule](overview.md#copy-rule)):

- the probes' and the rewind ring's caps and the poll detector's threshold, by `const` assertions in the session
  (`probes.rs`, `open.rs`);
- the probes' defaults, by a test in the session.

The network options' names need no copy, since `ngfxe-net-vocab` holds them once.

## State and saves

### Sections

Every model saves through `Visit` (`#[derive(Visit)]` or by hand) into one named, versioned section.

A node composes local names from its models' leaves (`ctsi`, `mcu.arm`, `dsp.c55x`). The machine puts the node's id in
front (the 6230's `tiku.…`), except where a node keeps a format of record. The UPP boards keep the names their saved
files already use, as `ngfxe-node-upp`'s `src/sections.rs` lists them:

- the SoC's blocks and its companion under `upp.` (`upp.ctsi`, `upp.uem`);
- everything else flat (`ctx`, `cpu`, `lead3`).

The machine's own sections (`runner`, a scenario's) go where the node says: on the UPP boards before `cpu`, elsewhere
after the node's.

The saved buffer is a section count, then each section's name, version, length and payload, little-endian
(`ngfxe-emu-state`'s `src/registry.rs`). A load refuses an unknown, missing or duplicated section, or another version,
before it touches a model. Each model must then read its section to the last byte.

### Snapshots

A snapshot (D4SN, `src/d4sn.rs`) is a 64-byte header and that buffer. The header holds four identities (the machine's
configuration, the firmware, the options that shape the machine, the die), the tick and the step count. A snapshot
whose identities differ from the running machine's is refused before anything is touched.

| Version | For |
|---|---|
| 2 | the HLE machine |
| 3 | every other machine; adds a `machine` section: the node table (each agent's master, rate and gate) and an identity list (the header's identities, the DSP implementation, the behaviour number) |
| 4 | a machine with more than one medium (the 6230's NOR and NAND): the `machine` section adds a row per medium (its slot, source, length and digest); an older build refuses the file at its header |

Snapshots are taken at a step's top. `Machine::load` checks everything first. A refusal keeps the running machine, and
a load resets the step's caches. The rewind ring (`ngfxe_emu_state::Rewind`) keeps whole-machine captures in memory,
in the bytes a file holds; of a 4 KB page of one byte, as memory never written is, a capture keeps that byte alone. A
full ring writes the next over its oldest, once the machine agreed to be saved. The apps give every phone a ring of
four. A phone of one node keeps it in every state; one of more nodes has two captures, twice as far apart, where four
with no empty page would take more than 128 MB.

### Options and replay logs

The replay log (magic `NGRL`, `REPLAY_FORMAT` 23, formats 10 to 23 are read) opens with a header in
[postcard](https://github.com/jamesmunns/postcard) (a compact binary encoding of Rust data). The header pins the
options (`SessionOptions`), the SHA-256 of each start medium and host blob, the real-time clock's state and the
behaviour number.

Commands are keyed by `(epoch, step)`. A snapshot load adds one to the epoch. Log format 10 uses options format 6,
formats 11 to 19 use 7 and later formats use 8 (`OPTIONS_FORMAT`). Format 19 adds records for the dedicated headset
jack. Format 20 adds the streaming server option and stores the headset flag after the header, before the records.
Format 21 adds the network's time after the headset flag (`NetTime`: whether MM INFORMATION carries it, the clock it
starts from, its zone and daylight saving); a log of an earlier format ran without it. In the apps that is the
computer's clock and time zone as the phone started, so a replay log, and a phone instance exported with its history,
tells when and in which time zone each session ran. Format 22 adds, after the time, that the operator doesn't send its
settings by itself (`CellOptions::settings`): so the apps start a phone that has had them. Format 23 adds a list of
options by name after that, so an option added later needs a name and no new format. A log names an option only where it
differs from what earlier logs ran with, and a build that does not know the name refuses the log by it. A log of a
board that takes a USB cable names that, as it may hold the cable's plug, and a log of the 7710 names its stereo headset
likewise. A log of the apps names that the network's clock may be set anew (`CellOptions::clock_again`): after the phone
stood still it holds the computer's clock and time zone again, and once more where the phone is paged for them. The
writer chooses the oldest format that holds the session.

`ngfxe run --replay LOG` reproduces an interactive session exactly. Its RTC starts from the state the header pins: the
`--rtc` file the options name, which a kept phone keeps on after the session, is neither read nor written, and `--rtc`
beside `--replay` is refused.

### Media

A machine's media are a list, each node's own (`PhoneIo::media`, read off its parts' roles by `ngfxe-desc`'s
`media::of`). Each is named `node.slot`: a UPP board's NOR is `upp.nor`, and the 6230's NOR and NAND are `tiku.nor`
and `tiku.nand`.

A die is a set of files sharing a stem. `--flash` names the image's medium, and each other medium is the file beside it
named by its slot (`final.nor`, `final.nand`). A missing medium stops the run with a message naming it. The
factory requests an erased NAND for the phone to format on its first boot, and the apps do so for a phone made from
its NOR alone. An MCU image (`--firmware`) also starts with erased NAND. Each path reports this. A replay checks the
SHA-256 of every medium and names a missing or mismatched file.

#### The SIM card

The SIM card's contents lie beside the die the same way (`final.sim`, a kept phone's `upp.sim`). They are the contacts,
messages and settings a person or the phone put on the built-in card. They are read through `PhoneIo::sim_card` and
laid back before the phone first reads the card. What the network told the card is left out, since the network starts
anew with the phone.

There are two built-in cards. The plain one (`--sim mini`, `pin:NNNN`) is the default, which the factory's images and the
recorded runs are made with. On the full one (`--sim full`, `full:NNNN`) the codes and fixed dialling work as GSM 11.11
states them. The apps make every phone with it. It has the plain card's files in the same places and one more, so a
plain card's file is laid on it as on its own. A snapshot of a phone made with the plain card restores onto one made
with the full card (the session's `made_before`). Both have the phone book that the board asks for.

With no file there, the card is a new one. A run whose card's file is there and cannot be read is refused, since a
frontend that keeps what the session leaves would write a new card over it.

A file that reads and holds no card this ngfxe knows (a damaged one, or a later version's) is moved aside by the apps
before the phone starts, and by `ngfxe run --nor-out` before it writes or removes the card beside the die it wrote. Its
new name is its own with the first free one of `.bad`, `.bad2`, `.bad3` and so on added, so a kept phone's `upp.sim`
becomes `upp.sim.bad`, and the next one `upp.sim.bad2`. The phone starts with a new card and says so.

`ngfxe run --nor-out` writes the card beside the die where something was put on it, and removes one that an earlier run
left there where nothing was.

### Versions and the behaviour number

A section of another version is refused, never migrated. The one exception is a version that reads the one before it as
its own (`Leaf::reading_from`), so that the snapshots saved before still load. `net.air` 4 reads 3 and `net.services` 2
reads 1: fields got names or more values, which moves the shape and no byte. `upp.cbus` 2 reads 1, which lacks one
value, whether the data register holds data no write has sent: it is read as held, as that version took it. The first
OMAP line's `mpuio` 2 reads 1, which lacks the pins' changes and masks on their way to the interrupt: none is. Its
`timer`, `dsp-timer` and `watchdog` 2 read 1, which lacks whether a start still waits for the clock: none does. Its
`camera` 2 reads 1, which counts a picture's bytes by its lines, all of one length and none before them. Its `links` 2
reads 1 and the `upp.xbus` 3 of the modem beside it reads 2, which lack the words of the voice bus: none is on its way.
Its DiskOnChip's `docg3` 2 reads 1, which lacks what last passed over the chip's window: a chip asleep reads as 0, as
that version had it, until the next access.

A section may be optional, so that a snapshot without it still restores: a scenario's section, the Pop-Port's accessory
line (`accline`), and what plays the FM radio in stereo on a phone with that line (`lm4855`, the headset's amplifier,
and `audio.side`, the second mixer). A snapshot of a phone made without the line, or before the radio's stereo, lacks
them. The node then makes each as a phone made with it would have it: nothing on the line, and the amplifier silent
until the phone next sets it, so a radio playing in the snapshot is heard in mono until then. So may the sections of the
subscriber's services (`net.services`), of the position requests beside them (`net.position`), of cell broadcast
(`net.broadcast`), of the mail service (`net.mail`) and of the Sync service (`net.sync`): the network then keeps them as
a new one does, nothing diverted or barred, the mailbox empty and nothing kept for the phone's next synchronisation.
And so may those of an OMAP1 node's Bluetooth chip, its infrared, its USB controller and its two voice ports (`mcsi`): a
snapshot from before a part had a model loads with it at its reset. So may that of the amplifier behind the engine's
codec (`lm4855`), which then has the word its serial port sent last, for the port still holds it, and that of the
codec's line inputs (`line-in`), which are silent until the other node tells them. The 9500's software sets its USB
controller up only while the phone starts. The voice bus to the modem (`link.xabus`) and the analogue lines
(`link.line-1`, `link.line-2`) are then empty; the `machine` section counts the board's links without one whose section
may be missing. The modem's port on that bus (`lead3.pcm`) was three latches of its page before, and goes on from them,
for the modem's software sets it up only once.

A landmark (the address of a routine the emulator watches, found by the software's
[signatures](../formats/signatures.md)) may be unknown to the version that saved a snapshot. The snapshot then holds 0
for it and restores, and the phone goes on with the address this version knows. Two that differ refuse.

The timeslots of packet data and their coding scheme (`--net slots=` and `cs=`) are the snapshot's after a load,
whatever the run's own options say: the phone sends on the timeslot it was given, and what is under way was begun in
that scheme. A snapshot taken after that holds them again, and the phone gets the options' own when it is next started
without one. Two cells of one timeslot and of two are the exception and refuse each other's: their uplink is on the
same timeslot, and the section does not say which it is. No app gives a phone two.

The settings a person changes under *Network and internet* are the run's own after a load, not the snapshot's. The
network's name is saved and passed over, and so is the other side of a call (`speech=`). A call under way keeps the codec
it was assigned to its end (`codec=`), and the next has the network's. The operator's own internet and the one through
the host are one to the services beside them, and the sections of what is on in one of the two alone (`net.inet`,
`net.relay`, `net.poc`) may lack or be left over. One the snapshot lacks starts as in a new network. One the network is
without is read after every other section (`Node::gone_sections`) and ends there, as what was switched off stays off: a
request that waited for a site is answered with the gateway's page that the network has no internet, a connection of the
relay is reset, and push-to-talk's state is let go. A network with no internet at all (`internet=off`) is another one and
refuses.

Some facts of the boards changed after snapshots had been saved with them. A snapshot the machine refuses is tried
once more with the fact from before, and that try checks everything the first did (`ngfxe-catalogue`'s `corrections`,
`ngfxe-emu-session`'s `die_ids`). A board whose digest moved more than once has an entry for each digest from before,
and the snapshot's header names the one it was saved with:

- The die's id. Up to 0.4.3 the 6220's, the 3220's and the 5140's UPP8M v3 dies answered the other id of their pair. A
  snapshot of one carries that id, and of the 3220 or the 5140 the configuration hash of the digest it was pinned at.
  On those five boards the second try has the die answer the pair's other id. The die keeps the snapshot's id for the
  rest of the session, and a fresh start answers the board's own.
- The screen's view. Up to 0.4.4 a colour phone showed the 128 × 128 picture in its 130 × 130 glass, and now it shows
  the whole glass. The view is in the machine digest, so a snapshot of the 3220, the 5140 or the 7250i carries another
  configuration hash, and the second try takes it under that one. The phone keeps today's view. The 6220's and the
  6610i's configuration ids carry no digest, so the view changes nothing for their snapshots.
- What the 9500's board gained after its phones could be kept. Its modem's boot ROM takes 600 ms after a reset, and the
  time is in the machine digest. A phone kept before goes on as it was, and its modem's next reset takes that time. Its
  Bluetooth chip, its infrared transceiver and its USB connector are in the digest too; the phone goes on with each at
  its reset.

#### The behaviour number

Each node crate declares its machines' behaviour number (`BEHAVIOUR`), raised with every
[golden move](../../CONTRIBUTING.md#golden-moves) of its machines. The assembly answers a line's and a board's
(`behaviour`, `board_behaviour`).

The number is folded in wherever a result must match the machine that made it:

- the factory keys every die by its board's number, and rebuilds a die of another;
- a snapshot (version 3 or 4) and a replay log's header carry it, and a run of another behaviour is refused or
  reported (a refused snapshot with whether an earlier or a later version took it, or the phone's other `--dsp` mode,
  `OpenError::taken_by`, by which the apps offer a phone made from its memory; a section whose form this version does
  not read, whichever it is, tells another version's too);
- a published image's id names it.

A node crate may name the oldest of its numbers whose phones go on (`GOES_ON_FROM`, the OMAP1510 node's), with the
number of the UPP node beside it. A phone kept under one of those numbers starts without the question, and a snapshot
is restored under the number it was taken under (`board_goes_on`). A die of an older number is still made anew, and a
replay log of one still reported. With another number of the UPP node none goes on. A change that a phone kept before
can't go on over raises `GOES_ON_FROM` too.

The session's `MACHINE_BEHAVIOUR` is the UPP node's, for readers with no board in hand. `cargo xtask images` reads the
constant's own line, never these tables. A bump adds its row below, in the commit that raises the number, with the
moves file that recorded it.

#### The UPP node's numbers

`ngfxe-node-upp`'s `BEHAVIOUR`. A row names a die only where a die moved.

| Number | What changed | Move |
|---|---|---|
| 1 | the first machine, at parity with [the reference implementation](overview.md#the-reference-implementation), the earlier emulator it was ported from (2026-09-24) | — |
| 2 | the DSP stand-in reports a stopped song's end, so the MIDI player opens the next tune | [`2026-09-25-gallery-tones`](../../tests/golden/moves/2026-09-25-gallery-tones.moves) |
| 3 | a stopped song falls silent at once: the notes the synthesiser sent ahead are withdrawn | [`2026-09-27-midi-stop`](../../tests/golden/moves/2026-09-27-midi-stop.moves) |
| 4 | the stand-in's MIDI synthesiser renders the phone's own instruments and samples as the DSP's code does (`dsp` section version 6) | [`2026-09-28-midi-soundbank`](../../tests/golden/moves/2026-09-28-midi-soundbank.moves) |
| 5 | the stand-in's speech server (voice tags, recording, playback, voice dialling) answers as the DSP's code does (`dsp` version 7) | [`2026-09-29-hle-speech`](../../tests/golden/moves/2026-09-29-hle-speech.moves) |
| 6 | the stand-in's audio chain after the synthesiser is the DSP's: filters, compressor, music path, the tones' level (`dsp` version 8) | [`2026-09-29-hle-audio-chain`](../../tests/golden/moves/2026-09-29-hle-audio-chain.moves) |
| 7 | the GPRS user plane: a PDP context, with the operator's IP network behind the GGSN; more layer-1 answers in the stand-in (section `net.ip`; `dsp` version 9) | [`2026-09-30-gprs-user-plane`](../../tests/golden/moves/2026-09-30-gprs-user-plane.moves) |
| 8 | the late downlink: the stand-in drops configurations waiting for their start time when one applies at once; the network's downlink assignments as a real one's (`net.ip` version 3) | [`2026-09-30-late-downlink`](../../tests/golden/moves/2026-09-30-late-downlink.moves) |
| 9 | the machine's own names: the default cell "ngfxe Test Net", the built-in SIM's provider name, the infrared peer's nickname; the 6220's and the 6610i's six dies moved | [`2026-10-08-test-net-name`](../../tests/golden/moves/2026-10-08-test-net-name.moves) |
| 10 | LLE mode's radio: the MFI's receive state machine raises its events to the DSP; the 7250i's die moved | [`2026-10-14-mfi-fsm-event`](../../tests/golden/moves/2026-10-14-mfi-fsm-event.moves) |
| 11 | LLE mode: the Lead3 takes a change of INTM five packets on, and the MFI's transmit state machine raises its events to the DSP; the 7250i's two dies moved | [`2026-10-15-intm-latency`](../../tests/golden/moves/2026-10-15-intm-latency.moves) |
| 12 | the FM radio's air: six stations of the emulator's own on every phone with a TEA5767 | [`2026-10-21-fm-stations`](../../tests/golden/moves/2026-10-21-fm-stations.moves) |
| 13 | a `--mic` sound is heard from the moment the microphone's path comes on | [`2026-10-23-mic-from-path`](../../tests/golden/moves/2026-10-23-mic-from-path.moves) |
| 14 | the built-in sounds: a call's far end by its number, the stations' music, the microphone's default sample | [`tests/golden/moves/`](../../tests/golden/moves/), of 2026-10-24 |
| 15 | the operator's provisioning settings mark their access point for the internet, so the 3220's Java reaches the network through it | [`2026-10-25-cp-internet`](../../tests/golden/moves/2026-10-25-cp-internet.moves) |
| 16 | a message for a phone that did not answer its page is marked not reachable and paged again at the phone's next contact (`net` version 4) | [`2026-10-25-sms-retry`](../../tests/golden/moves/2026-10-25-sms-retry.moves) |
| 17 | the codec interface's frame sync rises one word slot after a frame's end, so the later DSP generation's audio start no longer loses the MFI's requests; the 5140's die moved | [`2026-10-26-codec-sync`](../../tests/golden/moves/2026-10-26-codec-sync.moves) |
| 18 | a call's far end and the microphone's default sample are asked of the host ahead, so the far end starts at the call's activation | [`2026-10-30-far-end-ahead`](../../tests/golden/moves/2026-10-30-far-end-ahead.moves) |
| 19 | a basic headset on a ready Pop-Port reaches the phone | [`2026-11-01-headset-line`](../../tests/golden/moves/2026-11-01-headset-line.moves) |
| 20 | the built-in sounds cut to three pieces of music and the project's own test patterns | [`2026-11-01-three-pieces`](../../tests/golden/moves/2026-11-01-three-pieces.moves) |
| 21 | the 3220's Left and Right keys on their port lines latch and clear as the hardware's | [`2026-11-03-3220-side-keys`](../../tests/golden/moves/2026-11-03-3220-side-keys.moves) |
| 22 | the boot ROM's discovery mode leaves the saved state and the report (`runner` version 2) | [`2026-11-13-bootrom-discovery`](../../tests/golden/moves/2026-11-13-bootrom-discovery.moves) |
| 23 | the operator's own pages come from the gateway's page renderer, in the markup the browser's `Accept` asks for | [`2026-11-13-operator-pages`](../../tests/golden/moves/2026-11-13-operator-pages.moves) |
| 24 | the operator's network names 25 character sets by their numbers, where it named four or five | [`2026-11-13-charset-names`](../../tests/golden/moves/2026-11-13-charset-names.moves) |
| 25 | the FM receiver modelled once: the TEA5767 is `ngfxe-part-wireless`'s tuner behind the pin kit's three-wire decoder (`upp.stwire` version 2; sections `tea5767`, `three_wire`) | [`2026-11-13-fm-tuner-part`](../../tests/golden/moves/2026-11-13-fm-tuner-part.moves) |
| 26 | the operator's welcome after the first registration is every settings the phone takes, in its form: the internet's and the MMS settings, and the push-to-talk client's on the 5140 | [`2026-12-01-welcome-per-phone`](../../tests/golden/moves/2026-12-01-welcome-per-phone.moves) |
| 27 | the downlink's acknowledged mode: a block the phone reports missing goes again, and a resource request ends the uplink TBF the phone left (`net` version 5) | [`2026-12-01-downlink-arq`](../../tests/golden/moves/2026-12-01-downlink-arq.moves) |
| 28 | a camera transfer restarted on a frame not yet read whole is due at once, so a DMA resends the held frame without waiting for the sensor's next one | [`2026-12-01-camera-held-frame`](../../tests/golden/moves/2026-12-01-camera-held-frame.moves) |
| 29 | an MMS message's `Date` counts from 1970, as the MMS format does: a message at the default epoch is dated 2026-01-01, not 1996 | [`2026-12-02-mms-date`](../../tests/golden/moves/2026-12-02-mms-date.moves) |
| 30 | a new downlink TBF waits until the phone has left the last one's T3192: assigned there, the 6220 kept the old TBF's final ack and its page was lost until TCP sent it again; with pages converted, the operator's gateway passes a Java app's descriptor and archive whatever the browser's `Accept` names, so the 5140 and the 3220 download apps; the operator's TCP takes its first round trip from the handshake and keeps its retransmission timer running while data is outstanding, its timeout never shorter than the initial 4 s (RFC 6298; the 6220 in LLE mode acknowledges a page's first segment up to 3.3 s after it went), so a slow page is not sent twice and a segment lost after a partial ACK goes again in time | [`2026-12-04-downlink-t3193`](../../tests/golden/moves/2026-12-04-downlink-t3193.moves) |
| 31 | the network's own name is "ngfxe" (it was "ngfxe Test Net"), as its short name and the SIM's provider name already were: the phone keeps it in its permanent memory, so the dies, the boots and the starts move, and the idle and settings screens show it; with pages converted, a Java app's HTTP request (no browser `Accept-Charset` and not a picture's types, or over WSP its own `Accept`) gets its answer as served, not made into a page | [`2026-12-04-network-name`](../../tests/golden/moves/2026-12-04-network-name.moves) |
| 32 | LLE mode's radio: an RX run waits at `0x0180001F` for its open window's close, where it went on at the next frame's strobe, and the 8310's HAGAR 5 delivers its samples 92 quarter bits late (`mfi.delay`), so the 8310 finds a cell from -50 to -100 dBm. The 7250i, the 5140 and the 3100 move with the wait alone: the FSM's count of runs sent on at a close (`n_closed`) is one higher from before step 25 M of the boot, and from there the DSP's timing moves by up to about a symbol. No screen moves | [`2026-12-16-8310-cell-search`](../../tests/golden/moves/2026-12-16-8310-cell-search.moves) |
| 33 | each phone's sounds at its own volume: the power chip's codes set each source's level; the dies' sound sections moved | [`2026-12-16-volume`](../../tests/golden/moves/2026-12-16-volume.moves) |
| 34 | the network sends its time after each registration (MM INFORMATION's time zone, universal time and daylight saving, 2026-01-01 00:00 UTC on the command line), and ngfxe's factory makes the dies with Auto-update of date and time On (permanent-memory record 96/0), so a new phone sets its clock as it registers; every die but the 8310's moves | [`2026-12-16-network-time`](../../tests/golden/moves/2026-12-16-network-time.moves) |
| 35 | a release of the power key while the power chip is on latches its event (`UEMID1R` bit 9) as a press does: the firmware's start-up records the key as held and learns of its release only from the event, so the end of the start's hold is one event more on every phone, and the first key pressed after a start is no longer lost on the 1100 | [`2026-12-20-power-key-release`](../../tests/golden/moves/2026-12-20-power-key-release.moves) |
| 36 | LLE mode's records leave out the MCU's own memory: a load or store of the MCU in a bank of the DSP's RAM it holds (`DSP_DMIfCtrlR2`) is no poll of a register and no access through the shared banks' window, so the poll detector's sites and the window's count move on the phones that keep data there; the machine steps as it did | [`2026-12-22-own-bank-records`](../../tests/golden/moves/2026-12-22-own-bank-records.moves) |
| 38 | an accessory that names itself answers as one whose button is up, where it answered as one whose button is held and voice dialling began by itself. Its button and its pulling out reach the phone as an edge at the power chip's headset detection, also after the phone has taken the line to ask for its name and given it back. The camera accelerator follows the picture rate that night mode sets (a picture takes four times as long and gathers up to four times the light) and the quality register; its photo has a real photo's layout, the colour at half width and full height, and one whose scale is left open stays within 118,784 bytes. At 1 Hz the charge switch follows its width alone, so a phone switched off and almost empty charges. A battery with a chosen charge falls to 3.1 V in its last percent. A restart into a kept mode is performed whatever its reason, so the 1100, the 1600 and the 2300 switch on from their charging picture. The network pages the phone for 15 s when a call comes, and a new request for packet data ends the uplink block flow the phone has finished. The C55x takes a circular step of the buffer's own size, which ended a run before. A write to the power chip waits for its data: an interrupt between the write's start and the store of its data let the register's old value go out, and an old 0 in the watchdog's register switched the phone off ([`2026-12-27-power-chip-write-waits`](../../tests/golden/moves/2026-12-27-power-chip-write-waits.moves)). The network releases a call the phone ends 250 ms after the phone asks for it, where it did so in the next free block, and the 6020's 03.52 gets the operator's settings in the form it reads. The number stays, since what was saved under it goes on; a replay log recorded before can play back differently in seven cases, which the moves file names ([`2026-12-27-call-release-waits`](../../tests/golden/moves/2026-12-27-call-release-waits.moves)). The number 37 is left out: nothing was made under it | [`2026-12-27-features-two`](../../tests/golden/moves/2026-12-27-features-two.moves) |

The UPP8M v3 dies' ids corrected (2026-12-10,
[`2026-12-10-upp-die-ids`](../../tests/golden/moves/2026-12-10-upp-die-ids.moves)) moved the 6220's, the 3220's and the
5140's runs and left the number at 31: the number is there so that nothing recorded under one behaviour goes on under
another, and here every recorded snapshot still goes on as it did. Their dies did not move, and a snapshot saved
before the correction restores with the id it was saved with ([versions](#versions-and-the-behaviour-number)). A
replay log names no id, so one recorded from power-on before the correction plays back with the corrected id
([known limitations](../reference/known-limitations.md#by-feature)).

#### The TIKU node's numbers

`ngfxe-node-tiku`'s `BEHAVIOUR`, raised with every change of a TIKU machine's behaviour while the family is brought
up. No golden runs on a TIKU build, so a bump has a moves file only where it shares the UPP node's.

| Number | What changed |
|---|---|
| 1 | the first machine: the firmware to its scheduler, the DSP cores held |
| 2 | the two DSPs' sides of the fabric, their memories and views, and their cores on their own code |
| 3 | the panel, the keys, the SIM, the loop tests' wiring, the codec interface and the display transfer: the idle screen |
| 4 | the A-DSP's mail interrupts the MCU, the DSPs see the MCU's SDRAM, the A-DSP's sound reaches the host: the start-up tune, no reset after the idle screen |
| 5 | the direct keys on the keypad's port lines: the menus opened and moved through |
| 6 | the boot ROM's discovery mode leaves the saved state, with the UPP node's 22 ([`2026-11-13-bootrom-discovery`](../../tests/golden/moves/2026-11-13-bootrom-discovery.moves)) |
| 7 | the radio: the RF die, MFI's paths, CODER, the C-DSP's routes and the DSPs' mailbox, on the network the node is handed: the phone camps, calls with the far end heard, and sends and receives short messages |
| 8 | a loaded machine runs on as the one that saved it: the DSP PLL's lock rate is in the saved state, and the MCU's read count leaves out the MMU's table walks, which follow its TLB (not state) |
| 9 | the idle gate: the MCU's clock stops at the idle routine's store to `CCR.CLEAR` bit 23 until an interrupt, and the sleep skip jumps the steps it sleeps through; from the first sleep (step 163.8 M of the boot) the firmware's steps move |
| 10 | MFI's receive FSM: its program counter is the register the C-DSP reads and writes, and a run ends at the program's closing control entry: the packet channel's frames come out in their blocks, so the phone attaches to GPRS and its data goes through. The DSPs' mailbox's doorbell answers the C-DSP before each deep sleep, sound or no sound: the idle phone keeps the cell and answers its pages |
| 11 | the plugs, the camera and the microphone: the battery reads a full cell and takes the charger's current, the current gauge reads it, and the charger, a headset with its button and the SIM card's holder are the power chip's inputs; the FM radio's station is a second mixer source; the camera's sensor answers on its two GENIO lines, its port's interrupt is a level and its pictures reach memory through the copy engine, and the panel's tearing interrupt comes while the firmware waits for it; the interrupt controllers count a line's rises, not every raise of a line already high; a call and the recorder hear the built-in phrase where no microphone is given. With the sensor there the boot's first sleep comes at step 147.9 M |
| 12 | the MCU's time: each instruction takes the ARM9TDMI's cycles (ARM's table, the load interlocks with the next instructions, a multiply's operand) and, fetched from the NOR or the SDRAM, three quarters of a cycle more for the caches' misses; the MCU runs on its 26 MHz reset clock until the firmware sets BRAIN's `SCR` bit 0. The firmware's delay calibration stores 963 where it stored 1924, and the start's later steps move: from the factory's die the idle screen comes at about step 397 M, where it came at 281 M. The factory's stage C sends the factory set after the phone's own NORMAL announce (`dct4-tiku` revision 3) |
| 13 | the Bluetooth chip: the BlueCore2 module answers on the accessory block's third port and its five GenIO lines (the port's rings both ways, their interrupts and SDMA's request 3; PUP's lines 2 and 3 routed to GenIO 16 and 12); it starts with the phone and sleeps, so nothing holds the phone from its deepest sleep and the idle task takes its deep path; the Bluetooth menus are answered with nobody around |
| 14 | the A-DSP's transfer block: its four channels at the A-DSP's ports `0x1800`–`0x184F` move a started channel's words at once through the A-DSP's own view of its data space, the end on the CTSI's bank 5 bit 15 at the A-DSP's vector 6; music at 44.1 kHz plays, its output's table coming from the flash window through the block |
| 15 | the A-DSP's hardware extensions for image and video: its `copr()` instructions (the qualifier 0x9B, `copr(k6)`, the EB slot's store) run on the DCT/IDCT, the motion estimation and the pixel interpolation (`ngfxe-ip-tiku`'s `hwe`, a section of the A-DSP's), so a video recording runs to its end and is saved; a soft-dual packet's first member reads an MMR through its Xmem (`L3-SD-XMEM-MMR`), so the player opens a clip at its first frame |
| 16 | Timer4's line into the IRQ controller is a level: the counter holds it high from a zero until its count is set again (`COUNT`, `DELTA`), as 05.50's deadline-queue handler acknowledges nothing at the controller; a periodic deadline (the media player's 20 ms clock) takes one interrupt a period instead of keeping the MCU in its interrupt, and a deadline armed again after the queue emptied is taken at its zero: a video clip plays to its end with its sound |
| 17 | the card port's blocks after the first of a write are wanted as their command starts: 05.50's driver arms the copy engine's channel before it starts each block, and the node moves the block at the port's next tick, where it waited for a channel's start that had come already. A write of many blocks goes at the card's pace: the phone's own writes to its memory card, and a PC's over the cable at the cable's (0.40 s for 4,000 bytes, where each block after the first waited for the driver to give up and write it alone, 2.0 s) |
| 18 | the operator's settings after the first registration go out 15 s later, held in the service centre's wait, and the service centre sends what it holds on one connection ([`2026-12-10-settings-one-connection`](../../tests/golden/moves/2026-12-10-settings-one-connection.moves); the UPP node keeps its number and its sections, so its snapshots restore as before): the 6230 takes the settings the first time, at 24.3, 27.2 and 29.5 s after power-on, where it refused the first part at 11.9 s and took the three at 46.0, 51.4 and 56.3 s |
| 19 | the empty card slot reports a response timeout on bit 6 of `STATUS`. The card port reports work in progress and unread words, ends a response independently of the last read and times the busy interval after a status response |
| 20 | an RX run waits at `0x0180001F` for its open window's close, with the UPP node's ([`2026-12-16-8310-cell-search`](../../tests/golden/moves/2026-12-16-8310-cell-search.moves)): a run the next frame's strobe sent on with its window still open now goes on at the close. In the 6230's packet data one run in 70 s waits so, and the FSM's count of runs sent on at a close moves; its traffic and screens are the same |
| 21 | the 6230's sounds at its own volume: the UEME's codes set each sound's level against the board's references (`UemSetup::volume`), as the UPP node's 33 does; its key tones, its ringing tone and a call play as before |
| 22 | the network sends its time after each registration, with the UPP node's 34 ([`2026-12-16-network-time`](../../tests/golden/moves/2026-12-16-network-time.moves)) |
| 23 | a release of the power key latches its event, with the UPP node's 35 ([`2026-12-20-power-key-release`](../../tests/golden/moves/2026-12-20-power-key-release.moves)): the end of the start's hold is one event more |
| 24 | an interrupt input of a DSP that falls and rises again between two of its bundles is a second request (`ngfxe_cpu_c55x::LineFall`). A codec frame that ended in the step of the A-DSP's acknowledge of the last one was lost, and every later one with it: the phone was silent from then on, and its firmware reset it later. The fault is the shared core's; the other nodes' cores keep the old reading |
| 26 | a kept phone's clock goes on: the node starts the power chip's clock from what the session is given (`--rtc`) and hands it back, as the UPP node does; before, it started at 0 in every session. A reset the software asks for keeps its cause in `CTSIARR` bits 3:2, so the phone starts again where it switched itself off. Timer0 to Timer3 interrupt through their own lines, as Timer4 does. The accessory line at the Pop-Port, with the UPP phones' accessories, at this chip's own pace (8 ms a byte). The boot ROM entry at `0xF9A` returns at once. The SIM card's phone book has 100 names. The microphone's gain, the three microphone inputs and the headset's and the loudspeaker's levels follow the power chip; the radio reaches the loudspeaker through the converters; the sound has two channels. The camera's night exposure, in the picture's brightness and its time. The battery starts at a chosen charge, drains and is charged, 800 mA at 5.7 V from its own charger; at 1 Hz the charge switch follows its width alone. A write to the power chip waits for its data, as on the UPP node's 38 |
| 27 | Bluetooth with other devices: the module is the 7610's model with the 6230's numbers (section `bluecore2` in place of `bc213143a`), behind it the controller the phones share, and a host port `bt` for its air. The accessory port asks for a word at three waiting, so the driver takes every packet whole. A headset's voice goes over the A-DSP's own serial port (section `lead3.pcm`). A PC at the phone's USB: the die's controller (W2FC) and the transceiver behind the connector, a cable as a plug of the Pop-Port and a host port `usb`. A codec frame that ends while the last one's request still waits for the A-DSP is a request of its own; before, the A-DSP's sound could stand still once it went to a Bluetooth headset, and the phone reset itself after the next ring. A sound given to the microphone starts again where the phone's own sound ends. A sound ends with its output, where its rest was heard some 50 ms longer, and the radio's four loudest volumes on the loudspeaker are louder, where they moved the phone's bar alone; the radio chain delivers its samples 66 quarter bits late (section `mfi.delay`), so the phone's first search reads the cell at every start, where now and then it searched for up to 80 seconds |

A change that leaves every TIKU run as it was takes no number. One DSP's writes into the memory both DSPs reach, the
RAM they share and the SDRAM window, drop the other DSP's decoded code there, as the MCU's stores into an API RAM
always did (`ngfxe-node-tiku`'s `src/dsp_bus.rs`, its peer writes). That is latent in 05.50: across the bench's 16
TIKU classes no range handed over met a page of the other DSP's decoded code (the C-DSP wrote 100 to 132 words of that
memory a class, 1,684 in the boot and 14,146 in the call; the A-DSP 0 to 2, and 13,528 in the call), every class is
byte-identical against the node before it (`dsp-code.own`), and nothing recorded continues differently.

#### The WD2 node's numbers

`ngfxe-node-wd2`'s `BEHAVIOUR`, raised with every change of a WD2 machine's behaviour while the family is brought up.
No golden runs on a WD2 build.

| Number | What changed |
|---|---|
| 1 | the board's facts, the boot medium and the die's SoC table, with no machine yet: the assembly refuses one |
| 2 | the first machine: the MCU from its reset on the NOR, the SDRAM and the on-chip RAM, the blocks the boot uses, the DSP held; a run stops where the boot turns the MMU on |
| 3 | the two-level MMU: the boot runs on over its own page tables, to its first transfer to the power chip |
| 4 | the CBUS master in WD2's form, the six timers and an interrupt controller: the boot passes its power-on check, and a run stops before the kernel's first instruction |
| 5 | WD2's own interrupt controllers, one for the IRQ and one for the FIQ, and the on-chip ROM read as `0xFF`, as a phone reads it: the kernel starts, and a run stops at its first transfer to the current gauge |
| 6 | the current gauge, the CTSI, two more PLLs, the accessory interface, and stand-ins for the on-chip ROM's routines: the kernel reaches its first thread switch, and a run stops where the cellular software resets the chip |
| 7 | the trace window and STI: the kernel's and the cellular software's messages are printed as text, and a stop at a chip reset names its reason |
| 8 | the DSP's memories and the mailbox in the DSP's order, and in LLE mode the DSP on its own code: it starts and reports, and the cellular software no longer resets the chip for a DSP that failed to start |
| 9 | in LLE mode the DSP's interrupts: it answers the cellular software's mail, so the newly laid die runs on without a reset |
| 10 | the panel, with the DMA that feeds it: the screen shows what S60 draws, which is the note that the start-up failed |
| 11 | the wiring of the power-up self-tests and a charged backup cell: all nine pass, and the cellular software's normal start runs |
| 12 | the A/D inputs with nothing in the Pop-Port: the phone no longer finds a headset there |
| 13 | the NOR dies' top 64 KiB as eight blocks of 8 KiB, which an erase there clears one at a time |
| 14 | the FBUS cable's port: a PC, scripted or over TCP, and the factory reach the cellular software |
| 15 | the phone's own power-off ends a run as on the other phones, where it stopped with a message |
| 16 | the panel answers its status read, so the display driver no longer sets it up again and again |
| 17 | the PDA GPIO and the keypad's matrix and direct keys, with no keys on the 7610's board yet |
| 18 | the 7610's keys: at rest none is held, where select and the power key were. The power key has to be held past the boot's check of it, about a second after power-on |
| 19 | the Bluetooth chip's port reads empty, so its driver no longer waits on it for good: S60's start runs on to its "Insert SIM card" note |
| 20 | in LLE mode the receiver and its sequencers, with no network on the air: the DSP's search for one ends, where it waited on its first channel for good and the cellular software reset the chip for a silent DSP |
| 21 | the SIM UART with the run's card behind it (`--sim`), and the power chip's card-detect input |
| 22 | in LLE mode the DSP sees the phone's SDRAM past its own memory: it plays the start-up sound from there, where its first read of it ended the run |
| 23 | in LLE mode the codec interface, with the mixer behind it: the DSP's sound is heard, where no frame came and the DSP never took a sound's samples |
| 24 | an acknowledge of the power chip's interrupt leaves it pending while the chip holds its line: a charger, a headset or the SIM card reaches the cellular software, where Symbian's handler, called first, took the interrupt away |
| 25 | in LLE mode the burst coder: the DSP's fire code is computed for each block it sends and checked for each block it receives, where the block's catch-all read zero, so every block sent carried forty parity bits of 1 and every block received read as good |
| 26 | in LLE mode the built-in network on the air through the radio's join (`ngfxe-subsys-radio`), and the sequencers on TIKU's facts: the phone camps, registers and calls, where it heard no cell |
| 27 | the card port, TIKU's, with a memory card in its slot where the session lays one, its blocks through the DMA and its three interrupt sources from its `STATUS`; the empty slot answers that no card responded, where the port was a catch-all that read zero |
| 28 | the camera port, TIKU's, and the camera module on its two GenIO lines and its enable: S60's start sets it up, its pictures come in and go to memory through the DMA at each picture's end, and Camera shows its viewfinder, where the port was a catch-all that read zero and Camera said "Feature not supported" |
| 29 | the current gauge's interrupt on GPIO 8, where the board wires it: each integration period's end sets its status, a 1 clears it, and the line is high while the mask lets the status through. The cellular software's gauge sees its interrupt, masks it and measures every second, where it waited for one that never came and stopped measuring |
| 30 | in LLE mode the DSP's registers in the first words of every data page, the SDRAM window's too: an interrupt during the DSP's copy into the SDRAM saves and restores its registers whole, where its handler saved the SDRAM's words in their place and the DSP stopped at the recorder's start |
| 31 | the ARM core and clock of the other families: an instruction takes the ARM9TDMI's cycles, counted in eighths (ARM's table, the load interlocks with the next instructions, a multiply's operand), where it took one step of the MCU's clock; the NOR and the SDRAM have no wait states, so no fold rides on it (known-limitations row `ngfxe-node-wd2::mcu-memory`); the TI915T's CP15 waits for an interrupt on `c7, c0, 4` and `c15, c8, 2` as on `c15, c8, 0`, where the first did nothing and the second was undefined; the current gauge's counts are those its driver reads as 0 mA, where its count read the zero point and its samples a whole unit |
| 32 | a release of the power key while the power chip is on latches its event (`UEMID1R` bit 9) as a press does (`ngfxe-pmic-uem`): the end of the start's hold is one event more; the die, the boot's and the FBUS cable's times and every 7610 trial's pins are unchanged |
| 33 | the MCU stops at the store to `CCR.CLEAR` naming bit 25, where both of the cellular software's sleeps end, until an interrupt either controller would deliver (`ngfxe-node-wd2`'s `src/idle.rs`), and Timer5, the timer of the deeper one, counts 32,768 Hz: the phone's clock keeps the machine's time while it idles. Before, the software ran on through its sleeps: the phone's clock lost about a sixth of its time in the lighter one, and in the deeper one Timer5 ran at Timer0's 30.875 MHz, 942 times as fast, so the sleep was over at once and the clock went forward by all of it. The MBUS USART's two interrupt lines are wired too: the frame the phone broadcasts once its first start's questions are answered goes out, and the phone sleeps at its idle screen, where it waited for the idle bus for good before and stayed awake. The timers' clocks and what they are read from are in the table below |
| 34 | in LLE mode the transmit sequencer runs its program as the instructions its entries are (`ngfxe-ip-upp`'s `mfi::fsm`): it passes the entries a jump leaves out, holds only where the program waits for the transmit line, and raises the program's own interrupts at their own places. A call keeps its uplink: before, the run took a call's jump as an event and went on into the entry behind it, a word the DSP's stack held, and now and then that word read as a write to the RF die that tuned its synthesiser off the carrier |
| 35 | a call's far end is heard: the node asks the host for the sound the other number stands for and hands it to the network (`ngfxe-node-wd2`'s `src/sounds.rs`), as the UPP and TIKU nodes do. Before, the network had no sound to send, so every call's downlink was frames of silence. A phone in no call is unchanged, and so is the 7610's image |
| 37 | a kept phone's clock goes on: the node starts the power chip's clock from what the session is given (`--rtc`) and hands it back, as the UPP node does. Before, the clock started at 0 in every session and 0 was saved, so a phone opened again showed the time it was last set to. The log of a session that was given a clock replays differently; a new phone is unchanged, and so are both phones' images |
| 38 | the phone switches on again, and its chip is reset where its software asks for it. After a power-off the power key, a charger or the clock's alarm starts the power chip's sequence, and the phone boots with its RAM lost; before, it stayed off for good. A store of 4 or 8 to `CTSIARR` puts the chip's blocks, the MCU and the DSP at reset, keeps the RAM and the power chip, and the boot finds the cause; before, the run stopped there with a message. A run with neither is unchanged, and so are both phones' images |
| 39 | the card port runs its commands in their time with nothing in its slot too: one that has no response ends without an error, and one that has gets none in time. The phones' card driver knows an empty slot by these two, so Memory says that no card is inserted. Before, the port gave its first command the error as well, and the phone took the slot for a corrupted card and asked to format it. A phone with a card in is unchanged |
| 40 | in LLE mode the DSP's own DMA (`ngfxe-ip-lead3`'s `dma`, its words moved by `src/dma.rs`): a transfer ends, a machine tick a word after its start, and interrupts the DSP. Before, its ports were a catch-all that read zero, so none ever ended: from the first packet data on the 7610's DSP never idled again, and the check of a coding scheme 4 block had no table to put a wrong bit right by; the speech coders' tables never came on either phone |
| 41 | the NOR dies' banks are their sheets': sixteen of 4 Mbit on the 7610's C: die and sixteen of 8 Mbit on each die of its stack, where each die was one bank. The C: drive's driver reads on in the other banks while a sector is erased, and suspends the erase only for a read in the same 1 MiB; it took the erase's status words for the drive's data there, so File manager hung once the drive had to clean its blocks. A session that erases no sector of the drive ends as before. A word programmed while an erase is suspended leaves the erase waiting, on both phones, where it dropped the rest of the erase |
| 42 | the codec interface counts as started from reset, where it waited for the cellular software's first write to `UIFCRCR`. The software makes that write as it stops the interface, not as it starts it, so a 6600 that an alarm switches on showed the alarm's note without a sound, and it started without its start-up tune. The interface's clock, a bit of `CTSIMCUCCSR2` the software sets before each sound, is not followed yet. The 7610's DSP takes one frame of it in the kernel's start, as the software checks for accessories. A sound after the software's first stop is unchanged |
| 43 | the panel takes pixels of 12 bits as well as of 16, and the display port packs two of them into three bytes. S60 changes to 4,096 colours while a program's window asks for them; the panel dropped every pixel so sent, so the picture stood still while the program ran on, on the 7610 and the 6600 alike, and the 6600's first white frame never came. The panel widens each colour by the table the driver sends it (`RGBSET`), which it did not know before. In partial mode it lights the partial area's rows alone, where it showed every row, and it gives its pixels back when it is asked for them: the drivers write a row, read it back and compare, a check that failed every time before. A picture in 16 bits is unchanged. A timer's single run that has ended stays at 0 until its count is written. Before, `MODE` 1 written again sent it on past 0 for a whole turn: when a tick of the kernel's ended just as the light sleep set Timer0 to run once, the phone slept on until its next interrupt, counted more ticks than it had asked for and reset itself. The rule is chosen, no phone was measured. Both phones meet such a run in their first starts, so their images are made anew |
| 44 | the 6600's infrared: the accessory interface's receiving ring asks at the count set in `RBRXICWR`, its sending ring once it is empty enough, a frame's end with its last byte, and GPIO 18 switches the transceiver. The DSP waits at its ports as its bridge's control register says. The codec interface runs only while it is given its clock (the CTSI's bit) and a converter is on. The power chip's microphone inputs and gains, and every sound at the level the phone sets; the 6600's loudspeaker has its amplifier, switched by GenIO 8. A sound is silent while no output leads to an ear (the headset's output with no headset in, or none selected), where the rest of a loudspeaker's sound played on at the headset's level. The camera's night exposure, in the picture's brightness and its time. The battery starts at a chosen charge, drains and is charged, 800 mA at 5.7 V from its own charger, and the gauge reads its current; at 1 Hz the charge switch follows its width alone. A write to the power chip waits for its data, as on the UPP node's 38 |
| 45 | Bluetooth with other devices: the 7610's chip answers on the accessory interface's third port, where nothing did, and the 6600's module has the controller the phones share behind it, where its own knew no other device and dropped every data packet (its section is version 2). Each has a host port `bt` for its air. A headset's voice goes over the DSP's serial port on the 7610 and over the accessory interface's port on the 6600. The codec interface runs by its own clock alone, which the DSP can hold on, where a converter had to be on as well. The 7610's USB controller, a USB cable as a plug of its Pop-Port and a host port `usb`; the 6600 has none of them. A codec frame that ends in the step in which the DSP acknowledges the last one is a request of its own, so the sound goes on, where it was gone until the codec was started anew. The 7610's software meets its Bluetooth chip and its USB controller in its first starts, so its image is made anew; the 6600's stays |

The six timers of WD2's system page, as the 7610's 4.0421.4 uses them. The 6600's 5.53.0, whose MCU runs at 104 MHz
where the 7610's runs at 123.5 MHz, has the same routines with the counts given beside:

| Timer | Counts, 7610 | 6600 | What for | Clock | Basis |
|---|---|---|---|---|---|
| Timer0 | 482,421 in 15,625 µs | 406,250 | the kernel's tick; the light sleep | the MCU's over 4 | the counts and the kernel's tick |
| Timer1 | 30,875 a millisecond | 26,000 | the kernel's millisecond queue | the MCU's over 4 | the counts |
| Timer2 | | | a busy wait; nothing found calls it | taken as Timer0's | none |
| Timer3 | 450 in 15 µs | 390 | the flash driver's waits | the MCU's over 4 | the counts |
| Timer4 | 4,194,304 | 4,194,304 | a software interrupt, and one timeout of the cellular software's | taken as Timer0's | the same count in both, so it does not show the rate |
| Timer5 | 512 for each tick of the kernel's | 512 | the deep sleep | 32,768 Hz | the same count in both for the same time, and the conversion from Timer0's counts, 942 to one and 793 to one |

No register that selects a timer's clock was found. Before Timer5's first start the cellular software sets bits 6, 5 and
4 of the system controller's `SCR`, waits for bit 25 of its clock status and clears bit 15, and changes none of them
again; what they switch is unknown.

#### The OMAP1510 node's numbers

`ngfxe-node-omap1`'s `BEHAVIOUR`. No golden runs on a build of this node.

| Number | What changed |
|---|---|
| 1 | the first machine: the application processor of the 9500 and the 7710, beside their modem on the UPP node |
| 2 | an access to the static memories' bus takes the time its chip select's register sets, on both phones 107 ns to the DiskOnChip, where it took none. The processor's watchdog is stopped before Nokia's loader runs. Known: it bites 19.57 s after a reset, no loader stops it or serves it, the operating system stops it later, and the 7710's loader takes longer than that with the bus's time. Concluded: the DiskOnChip's boot code, which is in no firmware package, must have dealt with it. Both phones' dies moved ([`2026-12-30-static-bus-time`](../../tests/golden/moves/2026-12-30-static-bus-time.moves)) |
| 3 | the DiskOnChip in its power-down leaves the bus alone, so a register read there gives what last passed over the window, where it gave 0 and the driver of both phones waited some 40 ms for each floor's power register before it laid a sleeping chip to sleep again. Two pages come from the flash in 80 µs, by a 9500's own reading of a drive, where they took 50. Both phones' dies moved. A phone kept under 2 goes on, and so does a snapshot ([`2026-12-30-flash-asleep`](../../tests/golden/moves/2026-12-30-flash-asleep.moves)) |
| 4 | a row of the DSP's own DMA has the time it is due at, and so has all that the DSP's own blocks do, where it had the end of the bundle the DSP's core ran then. So a block that waits for no event takes the clocks of its accesses, whatever the core runs beside it. No die moved. A phone kept under 2 or 3 goes on, and so does a snapshot, one taken in the middle of such a block too ([`2027-01-01-dsp-dma-times`](../../tests/golden/moves/2027-01-01-dsp-dma-times.moves)) |

## Determinism

The same image, die, options and inputs give the same bytes anywhere:

- integer arithmetic;
- exact clock ratios;
- ordered events;
- no host time or randomness below the host crates;
- every host input logged with its step;
- one thread for the machine.

The translators compile on other threads, but the time at which a block arrives never changes the state
(`tests/tests/xlat_schedules.rs`).

## Run-ahead

### Why

In LLE mode the step runs the Lead3 DSP millions of times a guest second, a few instructions each time. Yet mostly only
the DSP works, and long stretches of its code touch nothing anyone else sees. Run-ahead lets a processor run past
step boundaries to the next event that matters, with every observable byte as if it had stopped at each boundary.

### The rule

A step is pure when nothing is due at its end and the DSP did nothing anything else could observe in it:

- no I/O access but to a quiet port;
- no write to memory another master or device reaches;
- nothing printed or raised.

Running the DSP through consecutive pure steps in one run is exact. The step in which an event happens is taken whole.
The next device phase's due, the machine's horizon and the MCU waking bound a run before it starts.

The ordinary two-DSP path stops at each step boundary in index order while both DSPs run. A gated DSP wakes
only where a crossing run would end anyway.

On TIKU, `dsps-apart` is on by default. The C-DSP runs first through a window of steps, stopping before an access
the A-DSP could observe. The node copies the private blocks (MFI, coder and SCU) before passing their quiet ports.
The A-DSP runs up to the C-DSP's stopping point. If it stops earlier, the node rolls back the C-DSP and the
copied state (`ngfxe-node-tiku`'s `dsps_apart`).

Five more switches, all on by default, let such runs go on for longer. The C-DSP's blocks make quiet reads of the timing
controller (`dsps-apart.reads`) and quiet accesses to MFI, the coder and the SCU (`dsps-apart.radio`) without leaving
for the interpreter. The memory it last wrote from the same place is saved as its run starts (`dsps-apart.recent`).
Beside a leading MCU, a DSP's write to its own block does not end its run, with both DSPs running
(`mcu-lead.pair-writes`) or one (`mcu-lead.lone-writes`).

The A-DSP can also run on a processor core of its own (`two-cores`, off as built, on in the apps). A second node runs it
up to 65,000 steps ahead, on copies of the blocks it reaches. The machine's node makes each of its accesses on the real
blocks, in the access's own step, and compares what was read. At the first difference the A-DSP goes back to a kept
point and runs again, so a wrong guess costs time and changes nothing. Its transfer block's moves are made there too.
One that reads the SDRAM takes the words as they last were, and the first that differs sets the A-DSP back once. It goes
out only while it has work and either the phone sends (from before the first ring to the end of a call, and with data on
the air) or the three cores together run three instructions a step for a quarter of a second, as while a game with sound
is loaded and played, or the A-DSP alone does for 31 ms, as a film's decoder does from its first frame on. Whatever
needs the whole machine, a saved state for one, brings it home first. Where the split gains nothing, as on a busy
computer, it stays home for some seconds of the phone's time. One long wait alone doesn't bring it home: then the whole
page stood still. Its translator there begins anew once its tables are full, for they keep a place for every link of
every block it ever made.

The WD2 node's DSP can do the same (`two-cores`, off as built, on in the apps), up to 130,000 steps ahead. It goes out
whenever it has work and stays until it has had none for ten milliseconds of the phone's time. With it goes a copy of
the network, so its receiver hears what the phone's will hear; a sum of each frame's bursts is compared. Most of its
accesses change nothing anyone else looks at. Those wait, and the machine's node makes them together, in their order and
each as of its own step, before anything could see them: a device phase, the MCU's access to a block or to the shared
memory, the DSP's way home. An access that moves a line, a due or a cell the MCU reads is made in its step. So is a read
of a word the MCU wrote since the DSP last read it, and each access to the SDRAM. The MCU's access to the DSP's own RAM
brings the DSP home first, as does a reset of the chip. So does the DSP's own DMA, and the DSP stays home while a
transfer runs. The serial port and the accessory interface's third, a Bluetooth headset's voice on the 7610 and the
6600, go along. The DSP's translator there keeps a place for every link of every block it ever made; once so many are
taken it begins anew. The blocks it made are kept with the phone, apart from those made at home, and it is told of them
as the DSP first goes out in a later session: it makes them ahead or at their first meeting. The microphone's sound goes
along. A live one comes from the host in pushes, further ahead than the DSP runs: the second node is told each, and only
a push that changes a sample it has taken already sets the DSP back.

A DSP that is out lives on the other side alone, and a browser can end a second worker without a word. The page sees
that by a lock the worker holds as long as it lives, and tells the machine's worker, which may be waiting for it at that
moment and hears nothing else. A debugger, a page in the background or a computer asleep frees no lock. Where there are
no locks, waiting without a sign of life counts as the end: ten seconds of it for the A-DSP, one for the others.

The WD2 node's DSP, and the UPP node's, then goes on from the running moment. The machine's node holds what the DSP went
out with and every record taken since, each with its true value. A fifth of a second of the phone's time apart, the
second node puts a later point by, of its memory only the pages that changed, and the records before it go. After a loss
a second node made at home goes the same way once more, and the DSP is at home from then on (`ngfxe-subsys-lead3`'s
`src/safe.rs`). The loss of the TIKU node's A-DSP ends the machine's core. The page then starts the phone again from its
memory, once, says so, and gives no core made after that a second worker until it is loaded again (`@ngfxe/core`'s
`src/index.ts`, the page's `src/store/store.ts`). On the desktop the thread's end is seen by itself; one that hangs is
waited for.

The UPP node's DSP does it the same way (`two-cores`, off as built). The apps turn it on where the node is one of
several, as the modem of a phone with an application engine is: there the DSP takes its turns beside the engine's work,
while on a board of one node it has the machine's core nearly to itself. The radio's state machines go along with it,
and the flash window it runs from, as a copy: a command to the die brings it home first. So does the MCU's access to a
memory bank the DSP holds, to the word that hands banks over, and to the DSP's own DMA. It goes out only once it has
been at work for twice 350 ms of the phone's time, with no rest of ten milliseconds in it, and has done five
instructions in four steps of the machine in either half, as in a call from its ringing on. A key's or a tap's sound is
shorter, the work of a text message or of keys pressed one upon the other is thinner, and a page over GPRS is seldom so
dense for so long; its way out would cost the machine's thread some milliseconds just when a person waits for the
picture.

The OMAP1 node's DSP, the engine's of the 9500 and the 7710, has a way of its own (`app-two-cores`, off unless a person
asks for it), up to a millisecond ahead, or to the next word of the voice bus while one is on its way. A second fabric
runs it, with copies of the mailboxes, the serial ports and the DSP's clock manager, and the pages of the memories it
has reached. It notes what the chip would see: the words it read and wrote, its accesses to blocks, its DMA's moves, the
lines it saw. The machine's node carries each note out where the DSP's own run would have come to it, and holds what was
read against what stands there. Where they differ, the DSP goes back to that place on its own side, or comes home. It
goes out once it has been at work for half a second, pauses of up to 40 milliseconds counted in, so that a short sound
costs the machine nothing, and once the second fabric's translator has made the blocks this work ran, the most used
first, from the pages of code that go there for it: the machine then waits for none of them. Beside a thread of the
desktop app both wait until the computer has time to spare: two and a half of its processors must have idled since it
was last asked, a second before. Where the system does not say, the DSP stays home. It comes home once it has slept for
three milliseconds, and for a time where the core is not free any more. The node keeps what the DSP went out with and
all it was told since. If the other side is lost, the DSP is made again from that at home, at the step the phone stood
at.

Whether the OMAP1 node's DSP goes out for as long as its work goes on is measured (`Cost` in `ngfxe-subsys-lead3`'s
`src/gain.rs`). For up to five seconds of the phone's time it is out and at home by turns, in slices of 0.2 seconds:
home, out, out, home. What the slices take by the host's clock is added up for either, but for the dearest one of each:
the host may have stood still in it. The DSP stays out where the work takes at least a twenty-fifth less time that way.
Else it is home until the work ends, and for twelve seconds at least, soon again for 24, then for 48. A tenth more or
less is enough after half of the slices, and half as much again after the first eight. Where the work takes a quarter
more later on than it did at home, in two pieces of 0.8 seconds one after the other, or half as much again in one, that
is measured again.

On a page such a phone's DSP goes out only while a processor core is free for it. A computer with fewer than eight
logical processors has none, unless a person asks for it by name (`?secondcore=`). With eight or more it is tried, not
counted: the second worker and the machine's compute for ten milliseconds, each alone and then both at once, and the
core is free where each keeps nearly its own pace, that of the time in which no other program had its core. The second
worker says that it runs only once it waits for its first order, for it hears no try before that. Where no core is free,
the next try comes a minute later at the soonest. A page in the background has none (`@ngfxe/core`'s
`src/second-cores.ts`). The desktop app goes by the count alone: a thread for the modem's DSP with six logical processors
or more. The app for Android gives such a phone none (`ngfxe-app-driver`'s `src/native/threads.rs`).

The engine's DSP runs on the main thread, whatever a person asks for: `?secondcore=engine` is as `modem` there, and `3`
as `2`, in the page's address as in `NGFXE_THREADS`. Since its DMA's transfers take their time it does not do the same
yet on a thread of its own (`ngfxe-emu-session`'s `src/open/start.rs`).

The node supplies the MCU's gate as a predicate (`StepNode::step_agent_runs`). A core asks its bus whether to yield or
cross through one trait (`StepCrossing`). `ngfxe-emu-machine`'s `tests/run_ahead.rs` holds a node of an MCU and two
DSPs to the rule.

### Where it lives

| Lever | Where |
|---|---|
| the DSP-only batch: many DSP steps in one node call while the MCU sleeps | `src/dsp_batch.rs` of `ngfxe-node-upp` and of `ngfxe-node-tiku`; `ngfxe-node-wd2`'s `src/node/dsp_batch.rs` |
| run-ahead: the core asks the bus at each step's edge whether to cross it | `Lead3::run_ahead`, `StepCrossing::cross_step` |
| the wait-loop skip: a DSP loop that only reads, fast-forwarded | `ngfxe-cpu-c55x`'s `src/spin.rs` |
| a repeated `NOP`, a loop on a steady port: passed as time | `ngfxe-cpu-c55x`'s `src/nopwait.rs`, `src/pollwait.rs`; the ports: the UPP node's codec interface, the TIKU node's timing counter (`src/dsps_apart/devices/waits.rs`) |
| a DSP's repeated copy or fill that no block runs: its iterations in one loop of the core, each with its bus calls | `ngfxe-cpu-c55x`'s `src/movepass.rs`; on the TIKU node |
| quiet ports and device phases: not events | `ngfxe-node-upp`'s `src/quiet.rs` (the DSP's; of the MCU's, its interrupt lock and its trace), `src/phases.rs`; `ngfxe-node-tiku`'s `src/quiet.rs`, the MCU's device accesses that touch nothing (`src/mcu_quiet.rs`), the blocks' dues kept between phases (`src/dues.rs`), its CTSI ticked at its acting edges alone (`ngfxe-ip-upp`'s `Ctsi::acting_due`, `Ctsi::settle`), its phases marking stale only what moved since the cores looked (`src/marks.rs`), and a grid point's phase light where nothing is due (`src/levers.rs`'s `GRID_WINDOW`); `ngfxe-node-wd2`'s `src/quiet.rs`, by the same rows (`ngfxe-ip-upp`'s `src/quiet.rs`), and the DSP's writes of what the API RAM holds already (`src/dsp_bus.rs`); its CTSI too ticked at its acting edges alone |
| a bank of the DSP's RAM the MCU holds: its plain memory, not a device's window | `ngfxe-node-upp`'s `src/fabric/held.rs`; the translator maps its pages (`src/mcu_xlat/source.rs`) |
| the MCU's idle loop, run virtually | `ngfxe-node-upp`'s `src/mcu_wait.rs`; in the TIKU node's stretch, its `src/mcu_wait.rs`, the poll of a busy flash chip with it |
| the MCU lead: the MCU first over its pure stretch, then the DSP | `ngfxe-node-upp`'s `src/mcu_lead.rs`; the TIKU node's `src/mcu_lead.rs`, its translated runs `src/mcu_xlat/lead.rs`, the quiet device accesses kept in it `src/lead_device.rs`; `ngfxe-node-wd2`'s `src/lead.rs`, over the device phases too, its translated runs (`mcu-lead.blocks`) `src/mcu_xlat/run.rs` |
| the two DSPs apart: a window of pure steps, the C-DSP through it first, then the A-DSP | the TIKU node's `src/dsps_apart.rs` |
| the A-DSP on a processor core of its own, ahead of the phone on copies, each access made and compared here in its step | the TIKU node's `src/beside.rs`, `src/second.rs`; a thread the host lends (`src/link.rs`), a page's second worker (`src/line.rs`, `@ngfxe/core`'s `src/second.ts`) |
| the WD2 node's DSP, and the UPP node's in a phone of two nodes, on a processor core of its own, the same way, the quiet accesses made together | `ngfxe-subsys-lead3`'s `src/ahead.rs` (the DSP that runs ahead, over any node), `src/beside.rs` (the machine's node with its DSP out), `src/link.rs` (a thread), `src/line.rs` (a page's second worker); `ngfxe-node-wd2`'s and `ngfxe-node-upp`'s `src/beside.rs`, `src/second.rs`, `src/wire.rs` |
| the OMAP1 node's DSP on a processor core of its own, ahead on a second fabric, its notes carried out here in their time | `ngfxe-node-omap1`'s `src/ahead.rs` (the fabric that runs ahead, its copies and ways back), `src/beside.rs` (the machine's side), `src/far.rs` (the line between them, a thread or a page's worker) |
| the WD2 node's MCU: its steps together while the DSP is gated and nothing is due, the DSP's inputs sampled once, a loop that only polls passed whole, an interrupt controller's empty `SOURCE` read kept quiet; its instructions through many steps in one run of the core | `ngfxe-node-wd2`'s `src/node/plain.rs`, `src/node/wait.rs`, `src/node/stretch.rs`, `src/levers.rs` |
| an MCU delay loop in closed form | `ngfxe-cpu-arm`'s `src/mgba/count.rs`, and `src/arch/count.rs` for the TI925T |
| translated blocks inside these runs | [the code translator](processors-and-dsp.md#the-code-translator) |

HLE mode does not run ahead. Its DSP is a model in the device phase, not a core.

### How it stays exact

- None of it is state, and a snapshot is taken only at a step's top, which every run ends before.
- Each lever can be turned off, so a trial can compare:
  - most by a speed switch (`speed`, in `ngfxe-node-upp`'s `src/surface.rs`), on as built and set by the host through
    `SessionInputs::speed`;
  - the WD2 node's, by the same switches, and the OMAP1510 node's two translators, by the switches `mpu-xlat` and
    `app-dsp-xlat`: off as built, on in the apps (`PhoneIo::app_speed_switches`), where a setting given explicitly
    wins. In Chromium `xlat-jumps`, set before them, lets their blocks go straight on into blocks of other generated
    functions (`ngfxe-xlat-wasm`'s `WasmOptions::through`): off in the apps for now, timed in Chromium on a computer
    only;
  - a DSP's own core, by a switch of the TIKU node's and one of the WD2 node's, on in the apps: used where the host
    lends a core: a computer with four logical processors at the least and, in a browser, a page that can share
    memory: in a computer's Chromium for every phone; in Firefox there for every phone; on Android for the 6230; in
    Safari on a Mac for the 6230, the 9500 and the 7710 (`@ngfxe/core`'s `src/families.ts` says why); in no other
    browser yet;
  - the repeated-`NOP` and poll waits by the trials' knob (`UppNode::nop_wait_knob`), the TIKU C-DSP's on its timing
    counter by the switch `dsp-waits`, its DSPs' repeated copies and fills by `dsp-moves`;
  - the DSP's translator by `SessionInputs::dsp_interpret`.
- The trials compare machines. `tests/tests/lle_batch.rs`, `tests/tests/lle_interleave.rs` and `ngfxe-node-upp`'s
  `tests/lle/` run the levers on and off from one state, and the snapshots must be byte-identical at every point.
  Audit mode compares each batch with as many general steps.
