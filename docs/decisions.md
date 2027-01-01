<!-- SPDX-License-Identifier: MPL-2.0 -->

# Decisions

This page holds the standing decisions behind ngfxe's design, each with its reason in brief. It is for contributors,
and for anyone who wants to know why something is so. The linked pages say more.

Code and pages cite a decision by its anchor. A decision changes only by a change that rewrites its entry and says why.

On this page:

- [The project](#the-project)
- [The architecture](#the-architecture): [the workspace and the apps](#the-workspace-and-the-apps),
  [the machine](#the-machine), [phones and families](#phones-and-families),
  [firmware and flash images](#firmware-and-flash-images),
  [unsafe code, errors and lints](#unsafe-code-errors-and-lints)
- [Rules the checks name](#rules-the-checks-name)

## The project

<a id="licence"></a>Licence and clean room ([the clean room](../CONTRIBUTING.md#data-and-the-clean-room),
[LICENSING.md](../LICENSING.md)):

- Everything first-party is MPL-2.0 (the generated sounds and the demo core's skin packages CC0-1.0).
- GPL and LGPL code, code with no licence, proprietary documents, and Nokia's service software and SDK emulators give
  facts only.
- Decompiled code is never used.
- GPL programs run only out of process.
- Reading the firmware is how its facts are measured.
- Code from other projects is carried only where its licence allows, with its notice.

<a id="no-firmware-in-git"></a>No firmware in git. None of these is anywhere in the repository or its history:

- firmware bytes, packages, keys, passwords or per-unit identity;
- content extracted from firmware;
- emulator output.

The exceptions are the README's two screenshots of a phone running, in the desktop app and in a phone's browser
(`docs/images/desktop-6220.png`, `docs/images/phone-6220.png`, [LICENSING.md](../LICENSING.md#firmware)). The README's
third screenshot, the desktop app's *All phones* (`docs/images/desktop-home.png`), shows the phones' pictures alone.

Each person brings their own firmware. In both git hooks the guard checks every file a commit adds or changes. In the
gate it checks every file.

<a id="the-hardware-is-the-target"></a>The hardware is the target. A model is right when it behaves as the real
phone does, shown by evidence ([evidence tags](../CONTRIBUTING.md#evidence-tags)), so the firmware runs unmodified. A
refactor changes nothing a run can observe. A behaviour change is a [golden move](../CONTRIBUTING.md#golden-moves).

<a id="local-validation"></a>The gate is local. `cargo xtask validate` is the gate, the same wherever it runs, so
anyone can prove a change on their own computer. The git hooks are never bypassed.

<a id="versioning"></a>One version. The workspace's crates share one version number, `0.x`, raised together.
Nothing is published to crates.io, so no crate's API is held stable for outside users.

<a id="toolchain"></a>A pinned toolchain. `rust-toolchain.toml` pins one exact stable Rust with its two WebAssembly
targets, so every computer builds the same. The pin moves only in a change of its own, through the gate.

<a id="counts"></a>The desktop app and the Android app are laid out by counts. The compiler lays a program's busy parts
together where it is told how often each part ran. `cargo xtask counts make` counts that in trials of every family of
phones (`data/counts/trials.toml`) and writes the result beside them. A program does the same with and without the
counts, only its speed differs. The compiler gives the same source another shape on each system, so each has a file of
its own: `machine.counts`, made on Windows, for the desktop programs, and `android.counts`, made on an Android device
(`--android`), for the app's library. A build for any other system goes without and says so. The web modules are built
without: a browser compiles and lays out their code itself, and measured they gain nothing. A file holds the functions'
names, as the compiler writes them, and numbers, nothing of a phone and no path. It belongs to the pinned toolchain: a
pin that moves needs new counts. A function changed since the trials is built as if there were no counts, and every
build says how much still fits. The release's workflow builds with `--counts-required`: a program without the counts, or
whose busy function has lost its own, fails there. The gate's long tier fails before that for a file that no longer fits
(the desktop's on Windows, Android's where the Android app's tools are), and no other build fails for the counts.

<a id="naming"></a>Measured names first. A name the firmware or Nokia's documents supply wins. An inferred name says
so where it is defined, so a reader knows which names to trust. One meaning per word
([words](architecture/overview.md#words)).

<a id="size"></a>Size budgets. Each file has a size cap by zone, and the repository and each submodule a budget for
its object store (`check-size`). Each web module has a size budget, raised with its reason by the change that needs
it. Growth is then always a choice.

## The architecture

### The workspace and the apps

<a id="one-workspace"></a>One workspace, layered. All but two packages are in one Cargo workspace and one npm
workspace, with folders by product and topic and every crate in one layer
([the layers](architecture/overview.md#the-layers)), so a dependency's direction is checked, never remembered. The fuzz
targets (`tools/fuzz/ngfxe-fuzz-targets`) are a Cargo workspace of their own, which the main workspace never builds:
they need a nightly, and libFuzzer's licence is outside `deny.toml`'s list. The Workers' deploy tool (`deploy/workers`)
is an npm package with its own lockfile.

<a id="the-machine-is-a-library"></a>The machine is a library. Apps are clients of the session, never of a node,
model or core ([the generic-machine rule](architecture/overview.md#generic-machine-rule)), so every frontend runs the
same machine.

<a id="host-services"></a>Host services are only in the host crates, the app libraries' native layers, the apps and
the development packages. The session's inputs are data, and machine crates are `Send`
([the host boundary](architecture/overview.md#host-boundary), [the Send rule](architecture/overview.md#send-rule)). The
machine then runs the same natively, in a browser and in a replay.

<a id="one-ui"></a>One UI. One React app over the Rust core: WebAssembly in the browser, native under the system's
web view on the desktop ([the apps](architecture/apps.md)). A feature is built once for both.

<a id="one-look"></a>One theme. Every build people use offers Monolith (`@ngfxe/theme-default`) alone. The code
holds no other theme, and another would be built only with `--themes all` ([the themes](architecture/ui.md#the-themes)).
The theme people get is then the one the size budgets, the notices and every shot cover.

### The machine

<a id="time"></a>Time is a `u64` count of master ticks, and every clock of the board is a whole number or an exact
ratio of them, so no time error accumulates. The public step is one tick of the ungated system clock
([time](architecture/machine.md#time)).

<a id="one-timing-mechanism"></a>One timing mechanism. Timed models say when they are next due, one deterministic
queue orders events, and the step's order is fixed ([the step](architecture/machine.md#the-step)). A run is then the
same on every host.

<a id="effects-and-ports"></a>Effects and ports. A device access defers work only as effects. What must happen at
once is a port ([effects](architecture/machine.md#effects)). The borrow checker then proves no device re-enters the
machine.

<a id="state"></a>State is sections, one versioned section a model. A snapshot restores the machine exactly. A saved
format a build cannot read is refused in words, never migrated silently
([state and saves](architecture/machine.md#state-and-saves)).

<a id="chips-socs-boards"></a>Chips, SoCs and boards
([nodes, agents and links](architecture/machine.md#nodes-agents-and-links)):

- chips as IP blocks;
- SoCs as nodes;
- boards as nodes and links;
- a block configured by its node.

A block then serves every SoC that carries it.

<a id="lle-is-the-truth"></a>LLE is the truth. HLE is an optional accelerator, chosen per DSP slot and offered only
where checked ([LLE and HLE](architecture/processors-and-dsp.md#lle-and-hle)). The phone's own DSP code needs no
knowledge of the program and carries speech.

### Phones and families

<a id="a-phone-is-data"></a>A phone is data, a family is crates. No behaviour keys on a product
([phones as data](architecture/phones-as-data.md), [the products rule](architecture/overview.md#products-rule)). A
phone whose parts and blocks its family already models is added without model code. One that needs a part model or a
block revision adds it in that part's or block's crate, and the node crate wires it in, never in its product.

<a id="the-framework-names-no-chip"></a>The framework names no chip
([the chip-names rule](architecture/overview.md#chip-names-rule)), so a new family plugs in without changing it.

<a id="designed-not-built"></a>Families are designed before they are built. Their sketches compile and are checked,
never registered ([the sketches](architecture/phones-as-data.md#the-sketches)). This proves the vocabulary holds them
before any model is written.

<a id="per-family-builds"></a>Per-family builds. A feature selects a family's crates, never behaviour
([the family-feature rule](architecture/overview.md#family-feature-rule)).

### Firmware and flash images

<a id="one-image-facts"></a>One implementation of image facts (`ngfxe-fw-mcu`), shared by the tools and the
emulator, so both read an image alike. The library census (`ngfxe-fw-census`) maps its plain facts to its records.

One reading is kept twice on purpose, as a cross-check: the PMM geometry. `ngfxe-fw-mcu` reads it from the type
directory and `ngfxe-fmt-pm` from its page table. The trials hold the two equal (`tests/tests/pm_readings.rs`).

<a id="the-factory"></a>The factory is emulator-side. A die is built by running the phone through its boots and
factory commands ([the factory](architecture/phones-as-data.md#the-factory)), so the phone's own software lays out
what it writes.

<a id="landmarks-without-nokia-bytes"></a>Landmarks without Nokia's bytes. Routines are found by masked hashes, never
by stored code ([landmark signatures](formats/signatures.md)), so the repository holds no firmware.

### Unsafe code, errors and lints

<a id="unsafe"></a>`unsafe` is denied but in the modules `repo-policy.toml` lists, each block with its safety proof,
so every unsafe line is in a place that says why. A listed module holds the unsafe code and the safe code its soundness
depends on, and nothing else.

An operating-system call the standard library does not make belongs to a host crate (`ngfxe-host`; a window's to its
app). The desktop executor's executable memory is an exception (`ngfxe-xlat-native`). A development tool makes its own
calls (the test kit's CPU clocks, the gate's clocks and its reading of a drive's free space).

Such a call's declarations come from `windows-sys`, `windows` or `libc` (or a crate over them, as `region`). Only an
interface none of them publishes is declared by hand, naming its header (DirectShow's Sample Grabber, `qedit.h`).

<a id="errors"></a>Typed errors, [layer by layer](architecture/overview.md#errors), and nothing a firmware or a
file does may panic the host. The parsers deny what panics by lint ([lint sets](#lint-sets)), and the fuzz harnesses
hold the readers they cover to it on both tracks
([the harnesses' table](../tools/fuzz/ngfxe-fuzz/README.md#the-harnesses)). The harnesses (`ngfxe-fuzz`) are one per
parser family, run in every fast tier with overflow checks on.

<a id="lint-sets"></a>Lint sets at the crate roots, since the workspace's lints cannot vary by crate.

*The parser set* is `#![deny(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used, clippy::panic)]`.
It is on:

- every library of the tools track, whose input is a firmware or a package someone brings, but `ngfxe-fw-proto`
  (serialised forms, which serde reads);
- the six `no_std` crates of `src/shared/libs/base/` (`ngfxe-bytes`, `-digest`, `-zip`, `-jpeg`, `-media`,
  `-media-image`);
- `ngfxe-net-vocab`.

An index, an unwrap, an expect or a `panic!` panics in every build. An overflow panics only where overflow checks are
on, so a crate adds `clippy::arithmetic_side_effects` once its arithmetic on input is all checked, and keeps it. A
division by zero panics in every build and no lint of the set names it. A crate without `arithmetic_side_effects`
checks a divisor that comes from input by hand.

*The core/alloc trio* is `#![warn(clippy::std_instead_of_core, clippy::std_instead_of_alloc,
clippy::alloc_instead_of_core)]`, on the tools track's `no_std` crates and the six `no_std` base crates. A path names
the smallest crate that has the item. A crate that links `std` behind a feature (`ngfxe-fmt-archive`, `ngfxe-fw-codec`)
reaches into it only for what `core` and `alloc` lack.

These crates carry neither set:

- the emulator's other crates;
- the ISA and register crates (`ngfxe-isa-arm`, `-isa-c55x`, `-c55x-deltas`, `ngfxe-regs`);
- the host's crates;
- `ngfxe-signing`;
- the gateway;
- `ngfxe-tcpip`, the base crate that holds the machine's packets and TCP.

Rewriting the machine's indexing and arithmetic would put its behaviour at risk, and the fuzz harnesses hold the
readers they cover.

## Rules the checks name

Some files are allowed in the repository by a record that names the rule they are allowed under. The guard and the
size check pass them by `repo-policy.toml`'s `[derived]`, and the sounds' check reads the rules the sounds' manifest
names. The headings below are the rules' names.

## `skin-photographs`

Pictures made from Nokia's press photographs of the phones are part of the skin packages, under the press terms as
recorded. Nokia's renderings from its press kits ship as its press photographs do. Where a kit was archived without
its terms, the manifest records them as not known (`terms`: "Not known: …").

A picture is the phone cut out of its photograph ([`skin-cutouts`](#skin-cutouts)). It is changed further only where
the phone's own look needs it, for example to show the keypad with its light off, or its frame's shade on the screen.
Its credit then says what was changed and from which picture.

Each picture is named by its package's manifest (`skin.json`) with its credit, its terms, its source and its archive
copy. Its digest is computed from the file. The guard passes a skin's picture as its entry of the assets'
`ATTRIBUTION.yaml` records it, an entry made from the manifest. `cargo xtask skins check` refuses a file in a package's
folder that its manifest does not name, `skin.json` and `README.md` apart.

[`skin-licensed-pictures`](#skin-licensed-pictures) widens this rule.

## `skin-licensed-pictures`

A skin's picture that is not a press photograph is part of a skin package when its licence allows redistribution: CC
BY, CC BY-SA or CC0. By their SPDX identifiers, these are `CC-BY-4.0`, `CC-BY-SA-4.0` and `CC0-1.0`, or `CC-BY-3.0`
and `CC-BY-SA-3.0` for an older picture. A contributor's own photograph counts, under the licence they name.

The picture's manifest records its credit, its licence and its sources. A CC BY-SA picture stays under CC BY-SA
wherever it ships.

A package with a picture missing any of these is neither shipped nor exported, and any other licence is refused with
its reason. `cargo xtask skins check` holds the built-in packages to `ngfxe-skin`'s `v5::Package::check_to_ship`, and
both hosts' export holds a package to `v5::Folder::check_to_export`. A package that is opened, imported or run is not
held to it.

A press photograph is a picture with terms and no licence. It ships in a built-in package alone, and on export it is
told by its bytes in place of its terms (a built-in package's picture, by its computed SHA-256). Terms typed on a
person's own picture do not make it a press photograph.

## `skin-cutouts`

A built-in skin's photographed picture is the cutout the apps draw:

- a lossless WebP with an alpha channel;
- its ground transparent and its screen's glass cut through;
- at most 4,096 pixels long;
- made from the photograph by a recorded, repeatable recipe (`ngfxe skin cutout`).

Some photographs need work before they are cut. Of the 8310's two, Nokia's was enlarged and the keypad's light taken out
of it, and the museum's was straightened. That is done in a copy. The package's README names each step, and the recipe
starts from the copy, which the manifest names as the view's `original`.

Neither the full-size photograph nor such a copy is stored in the repository.

## `catalog-pictures`

A product type in the product catalog may have display copies of Nokia's published pictures. They are WebP files in
the assets' `product-catalog/<generation>/<folder>/`, each:

- recorded in its folder's `facts.yaml` with its digest, size, source and archive copy;
- within the zone's size cap;
- an entry of the assets' `ATTRIBUTION.yaml`, published with their notice.

## `catalog-originals-kept-out`

The full-size originals of the product catalog's pictures are not committed. A picture's record keeps the original's
digest, size and format and says it is held outside the repository. The guard refuses an original.

## `sound-set`

The emulator ships its own sounds so that the FM radio, a call's far end and a microphone with no input are never
silent:

- radio stations;
- hold music;
- tunes chosen by a number's last digit;
- an echo test;
- a microphone sound.

The manifest `modules/ngfxe-assets/sounds/sounds.yaml` records each sound file and its digest. The guard allows
the listed files, the manifest, `CREDITS.md`, `README.md` and earlier sets under `sounds/history/`. Each earlier
set is kept as its identity's JSON, named by its SHA-256. A set that only adds files can play replay logs naming the
earlier set. Changing or dropping a file breaks that compatibility. The reader names the old set when refusing its log.

## `sound-licences`

A built-in sound is public domain, CC0 or CC BY, valid worldwide. It is never a work free in one country only, and
never share-alike, non-commercial or no-derivatives.

A CC BY piece is credited as its author asks, in `modules/ngfxe-assets/sounds/CREDITS.md` and in the app. Every build
that carries the sounds carries the credits.

A sound the project generates itself is its own (the manifest records it, CC0, with how it was made) and is not listed
among the credits.

## `music-set`

The built-in sounds' music is three pieces by Kevin MacLeod under CC BY 4.0:

- "Sneaky Snitch";
- "Monkeys Spinning Monkeys";
- "Scheming Weasel (faster version)".

No other recorded music or speech is shipped. The pieces play on three of the radio's five stations, as the hold music
and as one of the tunes a call's far end plays. Every other sound is a test pattern the project makes (tones, sweeps,
the keypad's tones, the echo test's cue). Changing the set is a change of this entry.

## `archived-device-content`

The device content is what ngfxe provides to the phones that comes neither from their firmware nor from its code. It
is first the software that Nokia's accessories brought into the phones, the covers' and shells' applications.

The device content is kept as archived, byte for byte, in the assets repository
(`modules/ngfxe-assets/device-content/`, a folder for each kind). Each file is named by the record of its folder (an
application's `app.yaml`, a cover's `cover.yaml`) with its size and SHA-256, and is an entry of the assets'
`ATTRIBUTION.yaml`, published with the notice. The guard passes such a file only as the record of its folder names it.

## `synthetic-test-media`

The real-time suite's pictures, sounds and clips in `modules/ngfxe-assets/test-media/` come from synthetic
sources. The project's Mozilla Public License 2.0 covers them. Each entry of `test-media.yaml` gives the file's
size, SHA-256, licence and the line of the folder's README that reproduces it. The guard checks the files against
those entries. They have no entries in the assets' `ATTRIBUTION.yaml`.
