<!-- SPDX-License-Identifier: MPL-2.0 -->

# Architecture overview

This page is the map of ngfxe: what it is made of, its layers and their rules, how one phone runs, and the words the
code uses. It is for contributors, and for anyone who wants to understand the design.

The deep pages are [the machine](machine.md), [processors and the DSP](processors-and-dsp.md), [the sound](sound.md),
[phones as data](phones-as-data.md), [the apps](apps.md), [the UI](ui.md) and [registries](registry.md).
[The layout](repo-layout.md) has every folder and crate.

## What ngfxe is

ngfxe is an open-source emulator of Nokia DCT-4 (and beyond) phones, Symbian included. It runs their original,
unmodified firmware on models of their hardware. Most DCT-4 phones are built around Nokia's system chip, the UPP, which
holds two processors:

- the MCU, an ARM7TDMI that runs the phone's software;
- the DSP, a Texas Instruments C55x-family core called the Lead3, which runs the radio's signal processing, the
  speech codecs and the audio.

The 6230 is built around Nokia's TIKU instead, which holds a TI925T and two Lead3 DSPs, and the 6600 and the 7610
around UPP_WD2, which holds an ARM9 and one Lead3 DSP. The 7710 and the 9500 have a UPP for the telephone and, beside it,
TI's OMAP1510 for everything else: an ARM9 that runs Symbian and a C55x DSP of its own.

Beside the UPP sit its companion chip, the UEM (power, the audio codec, the converters), and the board's parts:
memory, display, keys, battery, SIM. ngfxe models each of them so that the firmware sees the hardware it expects.
The hardware is the target. A model is right when it behaves as the real phone does, shown by evidence
([evidence tags](../../CONTRIBUTING.md#evidence-tags)).

One Rust core runs natively (the command line, the desktop app) and in a browser, as WebAssembly in a Web Worker. The
firmware tools read Nokia's firmware packages (DCT-4, BB5 and DCT-3) and build the flash image a phone starts from.
No firmware is included in the repository. Each person provides their own.

The approach is a phone's own firmware on modelled hardware, with no patches, and a stand-in for the DSP at its
mailbox with a synthetic GSM network behind it. It follows
[nokia-dct3-emulator](https://github.com/djr-747/nokia-dct3-emulator), which does the same for Nokia's DCT-3 phones.
In ngfxe the stand-in is an option, and the DSP's own code is the default. The code ngfxe ports from other projects
keeps its notice. [LICENSING.md](../../LICENSING.md#code-from-other-projects) lists it.

## The products

The code is grouped by product under `src/`. Each product has `apps/` for its programs and, if it has libraries,
`libs/<group>/` for them, by topic.

| Folder | What it holds |
|---|---|
| `src/emulator/` | the emulator: the command line (`ngfxe`), the desktop app, the web app and their libraries |
| `src/firmware-tools/` | the firmware tools: the command line (`ngfxe-fw`), the firmware studio and their libraries |
| `src/hosting/` | the gateway: the hosted site's relay to the internet |
| `src/product-catalog/` | the product catalog: the facts of every product type of three generations |
| `src/site/` | the landing site |
| `src/shared/` | what both tracks use: leaf libraries, instruction-set decoders, register maps, host services, the UI kit |
| `tools/` | the developer kits (test kits, the A/B, the bench, fuzzing) and `cargo xtask` |
| `tests/` | the trials across crates (`ngfxe-tests`) |
| `deploy/` | the ways to run a site, and ngfxe's own hosting |
| `modules/` | the assets' git submodule: skins, sounds, the accessories' software, the product catalog's pictures |
| `data/` | the standard licence texts the third-party notices quote |

The gateway builds on two emulator libraries: the session protocol (`ngfxe-emu-proto`) and the internet port's host
side (`ngfxe-host-fetch`).

## The two tracks

The emulator and the firmware tools are two tracks, and the dependency goes one way. A tools crate never depends on
an emulator crate, not even in a test ([the tools-track rule](#tools-track-rule)). On the web side, the studio's page
and client take the packages both tracks share (`@ngfxe/host-web`, the UI kit), never the emulator's `@ngfxe/core`.

The emulator uses the tools in three places:

- the image facts the session and the app shell read (`ngfxe-fw-mcu`) and the image writer they and the command line
  use (`ngfxe-fw-write`), both stated in the tools' vocabulary (`ngfxe-fw-core`);
- a phone's files out of its flash image (`ngfxe-fw-media`), which the browser's files worker, the desktop's files
  helper and the command line read through `ngfxe-app-files`;
- the facade (`ngfxe-fw-facade`), through which the factory reads Nokia's installers.

What both tracks name lives below both. A DSP program's identity, for one, is `ngfxe-digest`'s `CodeId`.

Both tracks use the shared host services (`ngfxe-host`). An emulator-only service there that brings a dependency of
its own sits behind a feature (`sounds`, the built-in sounds' Opus decoder; `capture`, the camera), so a tools program
builds without it.

## The layers

Every crate is in one layer (`repo-policy.toml`'s `[crates]`). Each layer lists the layers its crates may depend on
(`[layers]`). [The layout's layer table](repo-layout.md#the-layers) names each layer's crates. From the top:

```text
dev                                      tests, the A/B, the bench, fuzzing, xtask: may reach any layer, never shipped
apps                                     the programs
app-lib, host-adapters                   the apps' libraries; the host adapters
runtime, assembly, machine, nodes        the session; a board built into a machine; the SoCs
spec, catalogue, products, descriptors   the options' parsers; the phones as data
subsystems, world, dsp                   the Lead3 subsystem; the operator's network; the DSP's mailbox and its HLE
models-part, models-ip, radio            the board's parts and the power chip; the SoCs' blocks; GSM's codecs, the air
translator, cores                        the code translator; the processor cores
proto, instruments, emu-framework, wire  the session protocol; observers; time, bus and state; the wire's codecs
fw-host, fw-facade … fw-foundation       the firmware tools: their host services, the facade … the foundation
catalog                                  the product catalog's library (ngfxe-catalog-facts), reached only from dev
soc-leaf, isa, host-services, base       shared by both tracks: register maps, decoders, host services, leaves
```

Some of what the table says:

- an IP block never reaches a part, the radio, the network or a descriptor;
- a part never reaches an IP block;
- the `dsp` layer reaches the radio but no model;
- the DSP subsystem reaches the cores and the radio, never a descriptor or the world;
- the node crates compose all of them.

A crate's kind prefix, such as `ngfxe-ip-*` or `ngfxe-node-*`, fixes its folder and its default layer
(`[layers.kinds]`).

## The layering rules

Each rule has a stable name, which code comments cite. The gate checks every rule but the family-feature rule. In
`ngfxe-desc`, it does not check the chip-names rule either. What a rule refuses today (a dependency, a re-export, a
chip's name, the UPP's second composition) is listed in `repo-policy.toml`, each until the change that removes it, and
such lists only shrink. A few chips' names stay for good, as names of record (a saved field's label, the phone folder's
`media/upp.nor`): their rows say `kept`.

| Rule | What it says | Held by |
|---|---|---|
| <a id="layer-rule"></a>The layer rule | A crate depends only on the layers its layer lists; within a layer, only along a `[layers.peers]` edge. Dev-dependencies may also reach `dev`. | `check-layers` |
| <a id="model-names-rule"></a>The model-names rule | Product names, type designators and HWIDs appear in code, Rust and TypeScript, only in the products crates, the tools' knowledge base, the landmark sets, the other crates and files `[model_names]` names, each file with why, and tests. Comments may name them. | `check-no-model-names` |
| <a id="descriptor-rule"></a>The descriptor rule | No model crate (a core, an IP block, a part, the power chip, the DSP, the radio) reads a descriptor, a part's literal, a product or the catalogue: its node hands it a plain configuration. | the layer table |
| <a id="host-boundary"></a>The host boundary | Only the host crates, the app libraries' native layers, the apps and the development packages touch the host (files, sockets, clocks, environment, threads, processes, output), each through the API groups `[clippy.lift]` gives it (an app library's native layer allows itself the host in its own module). | `clippy.toml`; `cargo xtask clippy-conf` |
| <a id="wasm-rule"></a>The wasm rule | Everything but the native-only packages (`[wasm]`) builds for `wasm32-unknown-unknown`; the `no_std` crates also for `wasm32v1-none`. | the fast tier's wasm builds |
| <a id="tools-track-rule"></a>The tools-track rule | A tools crate (`ngfxe-fw*`, `ngfxe-fmt-*`) depends, in its tests too, only on tools crates, the `base`, `isa`, `soc-leaf` and `host-services` layers and `ngfxe-testkit`. | `check-layers` (`[layers.tracks]`) |
| <a id="tools-layering-rule"></a>The tools-layering rule | In the tools track the format crates never depend on each other; the image facts, the runtime and the facade sit above the foundation, and the image facts reach none of its knowledge tables. | the layer table; `[layers.forbidden]` |
| <a id="products-rule"></a>The products rule | A family's products crate is reached only from the catalogue; everything else, tests included, asks the catalogue. | `only_from = ["catalogue"]` |
| <a id="generic-machine-rule"></a>The generic-machine rule | The generic machine and its runtime (`ngfxe-emu-machine`, `ngfxe-emu-instruments`, `ngfxe-emu-session`, `ngfxe-emu-script`) depend on no model or node crate. The session reaches a machine only through `ngfxe-assembly`, which re-exports none of their items but in one listed module: `config`, the UPP node's knobs, until per-node knob tables replace it (`[reexports]`). | `check-layers`, `check-reexports` |
| <a id="family-feature-rule"></a>The family-feature rule | No `cfg(feature = "<family>")` in a model crate: a family's feature selects crates, never behaviour. | review; `check-features` builds the bundles |
| <a id="chip-names-rule"></a>The chip-names rule | The framework names no chip: the shared types (`ngfxe-desc`, `ngfxe-emu-core`, `-bus`, `-state`) carry no family's field, and the framework, runtime and apps take the time base and every chip's name from the board. | `check-no-chip-names`; review (`ngfxe-desc`) |
| <a id="headless-rule"></a>The headless rule | Nothing below the app libraries, and neither command line, reaches a window, web view or audio-device crate. | `check-headless` |
| <a id="send-rule"></a>The Send rule | Machine crates hold no `Rc` or `RefCell` and no owned trait object without `Send`; natively a session is `Send` (on wasm32 it never leaves its worker's thread). | `check-send` |
| <a id="leaves-rule"></a>The leaves' rule | Apps are leaves: no crate depends on a program's crate. | `only_from = []` |

<a id="repository-rules"></a>The repository's own rules:

- no global mutable state outside the files `repo-policy.toml` lists, each with its reason (`check-no-globals`);
- no `unsafe` outside the modules `repo-policy.toml` lists, each with its reason (`check-unsafe`);
- one machine composition per family (`check-compositions`);
- a block's wiring and placement (its nets, its callback id, its base on a die its crate does not model) is its node's
  configuration, never the block's constant;
- no firmware, content extracted from firmware, keys or per-unit identity in git (the guard, in both git hooks;
  [LICENSING.md](../../LICENSING.md#firmware)).

<a id="copy-rule"></a>The copy rule. Sometimes two layers that may not depend on each other both need a value. If
a lower leaf both may reach can hold it, it moves there and each side re-exports it (the network's words:
`ngfxe-net-vocab`, re-exported by `ngfxe-emu-core` and `ngfxe-emu-proto`).

Otherwise each side keeps a copy, and a named test holds the two equal:

- the accessory line's identity word (`ngfxe-desc`'s `AccessoryIdentity::word`, `ngfxe-part-input`'s `aci::word`);
- the DSP implementations' names (`ngfxe-emu-core`'s `DspImpl`, the protocol's `DspChoice`);
- the relay's limits in each side's clock (the session's `relay.rs`).

A copy with no test is a defect.

### Errors and panics

<a id="errors"></a>Errors, layer by layer. A refusal's words (its `Display`) are part of the behaviour. The A/B and
the tests compare them byte for byte, so new words are a [golden move](../../CONTRIBUTING.md#golden-moves).

A caller that branches on why gets a typed error, a variant to match. A `String` carries words that are only shown.
No code matches an error's text.

A type with words of its own implements `core::error::Error`. A typed refusal that each caller words its own way
(`ngfxe-host`'s `ReadError`) has no `Display`.

| Where | A refusal is |
|---|---|
| models and framework | a code its caller turns into a `ResultCode` (the scheduler's `SchedError`, the bus's `AddError`, the NOR's `NorError`); why a run stopped (the machine's `RunStop`, the C55x core's `Stop`) is data, not an error |
| runtime | data a frontend reproduces: `ngfxe-emu-spec`'s `OpenError` carries the stage, the `ExitKind` and the lines printed; what a protocol reports (`ngfxe-emu-proto`'s `RelayFailure`) is a payload |
| tools track | one `ngfxe_fw_core::Error`, whose status class (`Error::status`) says how a call failed, beside each module's own refusals |
| `ngfxe` and `ngfxe-fw` | an exit status from one table, `ngfxe_host::exit`: `ngfxe` maps an `ExitKind` onto it, `ngfxe-fw` a status class; other programs keep their own codes |

Panics: nothing a firmware or a file does may panic the host. In the tools track and the `base` layer, the libraries
that parse what a person brings deny what panics by lint ([lint sets](../decisions.md#lint-sets)). The fuzz harnesses
hold the readers they cover on both tracks to it. They cover every other reader `repo-policy.toml` lists
(`[fuzz_or_lint]`). A panic anywhere is a broken invariant of the code, documented under `# Panics` where a caller can
cause it.

## One phone run, end to end

The same path serves `ngfxe run`, the apps' *Start* and the factory:

```text
 products, parts, ngfxe-desc       boards, the parts at their roles, builds: data
          │ resolve: the board, its silicon, the build
          ▼
 catalogue ── Resolved ──► assembly ── builds ──► the node (cores, blocks, power chip, display, flash, DSP slot)
                              ▼
                  machine: steps the nodes, saves and restores them
                              ▼
                  session: options, the image opened and laid, inputs, events, reports
                  ├─ ngfxe-cli: `ngfxe run`, scenarios, replays, host links
                  ├─ ngfxe-app-driver over ngfxe-app-shell: the web worker, the desktop's threads
                  │     └─ @ngfxe/core (TypeScript) ── the web app's UI (React)
                  └─ ngfxe-emu-factory: a build's die laid from its installers (read through ngfxe-fw-facade)
```

The session's opener reads the image's identity, asks the catalogue for its board and build, and lays the flash. There
is one opener module per image platform, chosen by reading the image. `ngfxe-assembly` builds the nodes and the machine
steps them ([the machine](machine.md)). A frontend drives the session and reaches the assembly, the machine and the
nodes only through it. Of the phone's data, it reads the catalogue and the descriptors, which every layer above the
runtime may depend on (`[layers]`). The command line also reads the instruments, for `ngfxe trace diff`.

## Where the processors sit

The MCU (`ngfxe-cpu-arm`) and the DSP are agents the machine schedules. The DSP's slot runs LLE, HLE or nothing
(`null`, the core held in reset). A replay and the shadow comparison run there too, as instruments. LLE, the phone's
own DSP program on the Lead3 core (`ngfxe-cpu-c55x`), is every build's default. HLE is a faster stand-in that answers
at the mailbox (`ngfxe-dsp-hle-mdi`), offered only for the programs it is checked against.

On the UPP node, in LLE mode both cores' code is translated as it runs (`ngfxe-xlat`), exactly. See
[processors and the DSP](processors-and-dsp.md).

## Data, not code

A phone whose parts and blocks its family already models is data: a product file, part literals, a skin, trial facts.
A phone that needs a part model or a block revision adds it in that part's or block's crate, and the node crate wires
it in, never in its product (the classes D, P and R of
[hardware coverage](hardware-coverage.md#statuses-and-cost-classes)). A family is crates:
a node crate, a products crate, models. No behaviour keys on a product. A quirk is a block's revision or a part's
variant, chosen by data. See [phones as data](phones-as-data.md) and [adding a phone](../guide/adding-a-phone.md).

## The checks that hold it together

Beside the rules' checks:

- `check-layers` also refuses the reaches `[layers.forbidden]` lists, and a dependency on a crate whose direct users
  `[layers.users]` names (the facade, `ngfxe-fw-media`, the host services, `ngfxe-net-vocab`) from a crate it does not
  name;
- `check-unused-deps` refuses a dependency its package never uses, so an edge, and the grant behind it, lasts only while
  something needs it;
- `check-facts` refuses a hardware value without its evidence in the descriptor crates (`ngfxe-desc`, `ngfxe-parts`,
  the products crates);
- `check-debt` holds every model below its target fidelity to a row of
  [the known limitations](../reference/known-limitations.md);
- `gen crates --check` holds [the layout](repo-layout.md) to the crates, each crate's description to its header's first
  sentence, and every crate to having a README;
- `check-scopes` makes sure no scoped check silently covers nothing.

## Words

| Word | Means |
|---|---|
| DCT-3, DCT-4, BB5 | Nokia's phone platforms (generations), oldest first |
| UPP | the system chip of most DCT-4 phones: the MCU, the DSP and their blocks (`ngfxe-ip-upp`) |
| UEM | the UPP's companion chip: power, the audio codec, the converters, the clock (`ngfxe-pmic-uem`) |
| MCU, DSP, Lead3 | the main processor (an ARM7TDMI on the UPP); the signal processor, a TI C55x-family core called the Lead3 |
| MDI | the mailbox between the MCU and the DSP: two rings in shared memory |
| HWID | the hardware id Nokia's service documents name a board revision by |
| FBUS, Phonet, IrDA | Nokia's serial framing on the phone's cable; its message transport; the infrared link to a PC |
| track | the emulator, or the firmware tools: the two sides of the code ([above](#the-two-tracks)) |
| family | the main chip line a group of products shares (`upp`, `tiku`): it names a products crate and a feature bundle, never behaviour |
| SoC line | what one node crate models: the chips of one design that share a block table |
| product | one product type, by its type designator (RH-20 is the 6220) |
| board | one circuit-board revision of a product, by its HWID range (`Board`; id `<slug>-<hwid>`) |
| part | a component outside the SoC and its companion: soldered, fitted (the battery, the SIM, a cover, an accessory) or at the phone's sound edges; its literal in `ngfxe-parts`, its model in `ngfxe-part-<kind>` |
| role | what a part's attachment point does (`Role`: flash, RAM, display …); readers ask by role, never by a family's types |
| build | one software release of a product, keyed by its main image (`Build`); a variant is a sales package of it |
| die | a build's flash image as the factory lays it for a board, the file a phone starts from (`final.nor`); in silicon, a die revision (`SiliconRev`) |
| flash image | the apps' word for a die: the phone's whole flash memory in one file |
| phone instance | a saved, emulated phone, made from a flash image, with its memory, configuration and snapshots; in the code a kept phone, kept in its phone folder |
| pre-built image | a flash image a registry offers, fetched rather than built here; `premade` in code and on the wire |
| registry | a source of downloads the apps read: flash images ([registries](registry.md)); not the product catalog |
| publish, fetch | a die's way into a registry (`ngfxe factory publish`, `ngfxe-images-publish`) and back out into a frontend's die cache (`ngfxe-images`) |
| factory | the builder that lays a build's die by running the phone (`ngfxe-emu-factory`) |
| catalogue | the code's table of the products, boards and builds the emulator runs (`ngfxe-catalogue`'s `CATALOGUE`); not the product catalog |
| the product catalog | the facts and builds of every product type of three generations, and their pictures (`src/product-catalog/`: [phones as data](phones-as-data.md#the-product-catalog)); not the catalogue |
| the images' offer | the pre-built images a server or registry lists, as every frontend shows them: per model and hardware revision, what the die cache holds, the fit, the action (`ngfxe_images::offer`, the protocol's `ImageOffer`) |
| node, agent, link | one SoC's fabric and its processors; a processor the machine schedules (`mcu`, `dsp`); what joins two nodes |
| machine | a board's nodes and the step that runs a phone on them (`ngfxe-emu-machine`) |
| session | the one door for frontends: options, commands, events, replays (`ngfxe-emu-session`) |
| the core | the program behind an app's page: the emulator's (`ngfxe-app-driver` over the app's other crates) as WebAssembly in a web worker (the web core) or natively on the desktop's threads; the studio's (`ngfxe-fw-studio`'s `core`). Not `ngfxe-emu-core`, `ngfxe-fw-core` or a processor's core |
| @ngfxe/core | the core's TypeScript client, which the web app calls (`src/emulator/libs/app/ngfxe-core`) |
| LLE, HLE | the DSP's own code on the emulated core; a stand-in at the mailbox |
| DSP subsystem, mailbox model | the DSP megacell and what serves it on the die, as a node composes it (`ngfxe-subsys-lead3`); a timed model in the DSP's place behind the MDI: nothing, the HLE or a replay (`ngfxe_dsp::MailboxModel`) |
| landmark set | signatures that find a build's routines without storing Nokia's bytes ([the format](../formats/signatures.md)) |
| snapshot | the whole machine's saved state, restored exactly ([state and saves](machine.md#state-and-saves)) |
| golden, golden move | a recorded result a test holds the code to; a change of one on purpose ([golden moves](../../CONTRIBUTING.md#golden-moves)) |
| <a id="the-reference-implementation"></a>the reference implementation | the earlier emulator ngfxe was ported from, not published: ngfxe's first machine was held to it until the two agreed (2026-09-24), and what was recorded on it then (counts, hashes, files) stays in the tests as their goldens |
| skin | a package of looks of a phone: its pictures with the screens, keys and lights placed on them, or colours for the generic phone ([phone skins](apps.md#phone-skins)) |
| D4SN, LST1 | the snapshot file's format; the ARM core's step trace |
| the guard | the check, in both git hooks and the gate, that keeps firmware, keys and personal data out of git |
| the A/B | the gate's comparison of a branch with its base: both built and run, every output compared byte for byte |
| trial | an integration test across crates or over real inputs (a die, the corpus, a data root): most in `tests/` (`ngfxe-tests`), the rest beside the crate they test; one whose input is absent skips loudly |
