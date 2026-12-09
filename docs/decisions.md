<!-- SPDX-License-Identifier: MPL-2.0 -->

# Decisions

The standing decisions behind ngfxe's design, each with its reason in brief; the linked pages say more. Code and
pages cite a decision by its anchor. A decision changes only by a change that rewrites its entry and says why.

## The project

<a id="licence"></a>Licence and clean room. Everything first-party is MPL-2.0 (the generated sounds and the demo
core's skin packages CC0-1.0). GPL and LGPL code, code with no licence, proprietary documents, and Nokia's service
software and SDK emulators give facts only; decompiled code is never used; GPL programs run only out of process;
reading the firmware is how its facts are measured; code from other projects is carried only where its licence allows,
with its notice ([the clean room](../CONTRIBUTING.md#data-and-the-clean-room), [LICENSING.md](../LICENSING.md)).

<a id="no-firmware-in-git"></a>No firmware in git. No firmware bytes, packages, keys, passwords or per-unit
identity, no content extracted from firmware and no emulator output, anywhere in the repository or its history, but
the README's two screenshots of a phone running, in the desktop app and in a phone's browser
(`docs/images/desktop-6220.png`, `docs/images/phone-6220.png`, [LICENSING.md](../LICENSING.md#firmware)); its third,
the desktop app's Home (`docs/images/desktop-home.png`), shows the phones' pictures alone. Each person brings their own
firmware; the guard checks every file in both git hooks and in the gate.

<a id="the-hardware-is-the-target"></a>The hardware is the target. A model is right when it behaves as the real
phone does, shown by evidence ([evidence tags](../CONTRIBUTING.md#evidence-tags)), so the firmware runs unmodified. A
refactor changes nothing a run can observe; a behaviour change is a [golden move](../CONTRIBUTING.md#golden-moves).

<a id="local-validation"></a>The gate is local. `cargo xtask validate` is the gate, the same wherever it runs, so
anyone can prove a change on their own computer; the git hooks are never bypassed.

<a id="versioning"></a>One version. The workspace's crates share one version number, `0.x`, raised together;
nothing is published to crates.io, so no crate's API is held stable for outside users.

<a id="toolchain"></a>A pinned toolchain. `rust-toolchain.toml` pins one exact stable Rust with its two WebAssembly
targets, so every computer builds the same; the pin moves only in a change of its own, through the gate.

<a id="naming"></a>Measured names first. A name the firmware or Nokia's documents supply wins; an inferred name
says so where it is defined, so a reader knows which names to trust. One meaning per word
([words](architecture/overview.md#words)).

<a id="size"></a>Size budgets. Each file has a size cap by zone, and the repository and each submodule a budget for
its object store (`check-size`); each web module has a size budget, raised with its reason by the change that needs
it. Growth is then always a choice.

## The architecture

<a id="one-workspace"></a>One workspace, layered. One Cargo and one npm workspace, folders by product and topic,
every crate in one layer ([the layers](architecture/overview.md#the-layers)), so a dependency's direction is checked,
never remembered.

<a id="the-machine-is-a-library"></a>The machine is a library; apps are clients of the session, never of a node,
model or core ([the generic-machine rule](architecture/overview.md#generic-machine-rule)), so every frontend runs the same machine.

<a id="host-services"></a>Host services only in host crates and apps; the session's inputs are data, and machine
crates are `Send` ([the host boundary](architecture/overview.md#host-boundary), [the Send rule](architecture/overview.md#send-rule)). The machine then
runs the same natively, in a browser and in a replay.

<a id="one-ui"></a>One UI. One React app over the Rust core: WebAssembly in the browser, native under the system's
web view on the desktop ([the apps](architecture/apps.md)). A feature is built once for both.

<a id="one-look"></a>One theme. Every build people use offers Monolith (`@ngfxe/theme-default`) alone; other
themes stay in the code and are built only with `--themes all` ([the themes](architecture/ui.md#the-themes)), so the
theme people get is the one the size budgets, the notices and every shot cover.

<a id="time"></a>Time is a `u64` count of master ticks, every clock of the board a whole number or an exact ratio
of them, so no time error accumulates; the public step is one tick of the ungated system clock
([time](architecture/machine.md#time)).

<a id="one-timing-mechanism"></a>One timing mechanism: timed models say when they are next due, one deterministic
queue orders events, and the step's order is fixed ([the step](architecture/machine.md#the-step)), so a run is the
same on every host.

<a id="effects-and-ports"></a>Effects and ports. A device access defers work only as effects; what must happen at
once is a port ([effects](architecture/machine.md#effects)). The borrow checker then proves no device re-enters the
machine.

<a id="state"></a>State is sections, one versioned section a model; a snapshot restores the machine exactly; a
saved format a build cannot read is refused in words, never migrated silently
([state and saves](architecture/machine.md#state-and-saves)).

<a id="chips-socs-boards"></a>Chips as IP blocks, SoCs as nodes, boards as nodes and links, a block configured by
its node ([nodes, agents and links](architecture/machine.md#nodes-agents-and-links)), so a block serves every SoC that
carries it.

<a id="a-phone-is-data"></a>A phone is data, a family is crates; no behaviour keys on a product
([phones as data](architecture/phones-as-data.md), [the products rule](architecture/overview.md#products-rule)). A phone of a modelled
family is added without model code.

<a id="the-framework-names-no-chip"></a>The framework names no chip ([the chip-names rule](architecture/overview.md#chip-names-rule)), so
a new family plugs in without changing it.

<a id="lle-is-the-truth"></a>LLE is the truth; HLE is an optional accelerator, chosen per DSP slot and offered only
where checked ([LLE and HLE](architecture/processors-and-dsp.md#lle-and-hle)): the phone's own DSP code needs no
knowledge of the program and carries speech.

<a id="designed-not-built"></a>Families are designed before they are built: their sketches compile and are
checked, never registered ([the sketches](architecture/phones-as-data.md#the-sketches)), which proves the vocabulary
holds them before any model is written.

<a id="per-family-builds"></a>Per-family builds: a feature selects a family's crates, never behaviour
([the family-feature rule](architecture/overview.md#family-feature-rule)).

<a id="one-image-facts"></a>One implementation of image facts (`ngfxe-fw-mcu`), shared by the tools and the
emulator, so both read an image alike; the library census (`ngfxe-fw-census`) maps its plain facts to its records.
One reading is kept twice on purpose, as a cross-check: the PMM geometry, which `ngfxe-fw-mcu` reads from the type
directory and `ngfxe-fmt-pm` from its page table, held equal by the trials (`tests/tests/pm_readings.rs`).

<a id="the-factory"></a>The factory is emulator-side: a die is built by running the phone through its boots and
factory commands ([the factory](architecture/phones-as-data.md#the-factory)), so the phone's own software lays out
what it writes.

<a id="landmarks-without-nokia-bytes"></a>Landmarks without Nokia's bytes: routines are found by masked hashes,
never by stored code ([landmark signatures](formats/signatures.md)), so the repository holds no firmware.

<a id="unsafe"></a>`unsafe` is denied but in the modules `repo-policy.toml` lists, each block with its safety proof,
so every unsafe line is in a place that says why. A listed module holds the unsafe code and the safe code its soundness
depends on, and nothing else. An operating-system call the standard library does not make belongs to a host crate
(`ngfxe-host`; a window's to its app), the desktop executor's executable memory apart (`ngfxe-xlat-native`), and a
development tool makes its own (the test kit's CPU clocks, the gate's clocks and its reading of a drive's free space);
its declarations come from `windows-sys`, `windows` or `libc` (or a crate over them, as `region`), and only an
interface none of them publishes is declared by hand, naming its header (DirectShow's Sample Grabber, `qedit.h`).

<a id="errors"></a>Typed errors, [layer by layer](architecture/overview.md#errors), and nothing a firmware or a
file does may panic the host. The parsers deny what panics by lint ([lint sets](#lint-sets)), and the fuzz harnesses
(`ngfxe-fuzz`, one per parser family, run in every fast tier with overflow checks on) hold the readers they cover to
it on both tracks ([the harnesses' table](../tools/fuzz/ngfxe-fuzz/README.md#the-harnesses)).

<a id="lint-sets"></a>Lint sets at the crate roots, since the workspace's lints cannot vary by crate:

- *The parser set*, `#![deny(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used, clippy::panic)]`, on
  every library of the tools track, whose input is a firmware or a package someone brings, but `ngfxe-fw-proto`
  (serialised forms, which serde reads); on the four `no_std` crates of `src/shared/libs/base/` (`ngfxe-bytes`,
  `-digest`, `-zip`, `-jpeg`); and on `ngfxe-net-vocab`. An index, an unwrap, an expect or a `panic!` panics in every
  build. An overflow panics only where overflow checks are on, so a crate adds `clippy::arithmetic_side_effects` once
  its arithmetic on input is all checked, and keeps it. A division by zero panics in every build and no lint of the set
  names it: a crate without `arithmetic_side_effects` checks a divisor that comes from input by hand.
- *The core/alloc trio*, `#![warn(clippy::std_instead_of_core, clippy::std_instead_of_alloc,
  clippy::alloc_instead_of_core)]`, on the tools track's `no_std` crates and the four base crates: a path names the
  smallest crate that has the item, and a crate that links `std` behind a feature (`ngfxe-fmt-archive`,
  `ngfxe-fw-codec`) reaches into it only for what `core` and `alloc` lack.

The emulator's other crates, the ISA and register crates (`ngfxe-isa-arm`, `-isa-c55x`, `-c55x-deltas`,
`ngfxe-regs`), the host's crates, `ngfxe-signing` and the gateway carry neither: rewriting the machine's indexing and
arithmetic would put its behaviour at risk, and the fuzz harnesses hold the readers they cover.

## Rules the checks name

Some files are allowed in the repository by a record that names the rule they are allowed under: the guard and the
size check pass them by `repo-policy.toml`'s `[derived]`, and the sounds' check reads the rules the sounds' manifest
names. These headings are the rules' names.

## `skin-photographs`

Pictures made from Nokia's press photographs of the phones are part of the skin packages, under the press terms as
recorded. Nokia's renderings from its press kits ship as its press photographs do; where a kit was archived without its
terms, the manifest records them as not known (`terms`: "Not known: …"). Each picture is named by its package's manifest
(`skin.json`) with its credit, its terms, its source and its archive copy, its digest computed from the file; the guard
passes a skin's file only as its manifest names it. Widened by [`skin-licensed-pictures`](#skin-licensed-pictures).

## `skin-licensed-pictures`

A skin's picture that is not a press photograph is part of a skin package when its licence allows redistribution: CC
BY, CC BY-SA or CC0, by the SPDX identifiers `CC-BY-4.0`, `CC-BY-SA-4.0` and `CC0-1.0`, or `CC-BY-3.0` and
`CC-BY-SA-3.0` for an older picture; a contributor's own photograph counts, under the licence they name. Its manifest
records its credit, its licence and its sources; a CC BY-SA picture stays under CC BY-SA wherever it ships. A package
with a picture missing any of these is neither shipped nor exported, and any other licence is refused with its reason
(`ngfxe-skin`'s `v5::Package::check_to_ship`, to which `cargo xtask skins check` holds the built-in packages, and
`v5::Folder::check_to_export`, to which both hosts' *Export* holds a package). A package that is opened, imported or
run is not held to it. A press photograph is a picture with terms and no licence: it ships in a built-in package
alone, and on export it is told by its bytes besides (a built-in package's picture, by its computed SHA-256). Terms
typed on a person's own picture do not make it a press photograph.

## `skin-cutouts`

A built-in skin's photographed picture is the cutout the apps draw: a lossless WebP with an alpha channel, its ground
transparent and its screen's glass cut through, at most 4,096 pixels long, made from the photograph by a recorded,
repeatable recipe (`ngfxe skin cutout`). The full-size photograph is not stored in the repository.

## `catalog-pictures`

A product type in the product catalog may have display copies of Nokia's published pictures: WebP files in the
assets' `product-catalog/<generation>/<folder>/`, each recorded in its folder's `facts.yaml` with its digest, size,
source and archive copy, within the zone's size cap, and each a row of the assets' `ATTRIBUTION.tsv`, published with
their notice.

## `catalog-originals-kept-out`

The full-size originals of the product catalog's pictures are not committed: a picture's record keeps the original's
digest, size and format and says it is held outside the repository, and the guard refuses an original.

## `sound-set`

The emulator ships its own sounds so that the FM radio, a call's far end and a microphone with no input are never
silent: radio stations, hold music, tunes for test numbers, an echo test, a microphone sound. Each file is recorded in
`modules/ngfxe-assets/sounds/sounds.json` with its digest; the guard refuses a file there it does not name.

## `sound-licences`

A built-in sound is public domain, CC0 or CC BY, valid worldwide: never a work free in one country only, never
share-alike, non-commercial or no-derivatives. A CC BY piece is credited as its author asks, in
`modules/ngfxe-assets/sounds/CREDITS.md` and in the app; every build that carries the sounds carries the credits. A
sound the project generates itself is its own (the manifest records it, CC0, with how it was made) and is not listed
among the credits.

## `music-set`

The built-in sounds' music is three pieces by Kevin MacLeod under CC BY 4.0, "Sneaky Snitch", "Monkeys Spinning Monkeys"
and "Scheming Weasel (faster version)", and no other recorded music or speech is shipped. They play on three of the
radio's five stations, as the hold music and as one of the tunes a call's far end plays. Every other sound is a test
pattern the project makes (tones, sweeps, the keypad's tones, the echo test's cue). Changing the set is a change of this
entry.

## `archived-device-content`

The device content (what ngfxe provides to the phones that comes neither from their firmware nor from its code: first
the software that Nokia's accessories brought into the phones, the covers' and shells' applications) is kept as
archived, byte for byte, in the assets repository (`modules/ngfxe-assets/device-content/`, a folder for each kind).
Each file is a row of its `catalogue.tsv`, with its kind's folder, its size and SHA-256, and a row of the assets'
`ATTRIBUTION.tsv`, published with the notice; the guard passes such a file only as its catalogue records it, in its
kind's folder.
