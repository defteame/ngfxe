<!-- SPDX-License-Identifier: MPL-2.0 -->

# Contributing

How to change ngfxe: the setup, the checks and the rules a change follows. This page is for contributors.

Work in short branches off `main`. One command, [the gate](#the-gate), runs every check on your computer. The git
hooks run its quick parts on each commit and push.

To learn the code, read [the architecture overview](docs/architecture/overview.md), then
[adding a phone](docs/guide/adding-a-phone.md) or [adding a processor](docs/guide/adding-a-processor.md). A skin needs
no code ([adding a skin](docs/guide/adding-a-skin.md)). Coding tools also read [AGENTS.md](AGENTS.md).

On this page:

- [Setup](#setup)
- [The gate](#the-gate), which runs every check
- [Every change](#every-change), and [golden moves](#golden-moves) for a change of behaviour
- [Evidence tags](#evidence-tags): how a fact is known
- [Data and the clean room](#data-and-the-clean-room): what never enters git, and how each source may be used
- [Code rules](#code-rules) and [before you write a helper](#before-you-write-a-helper)
- [Words people see](#words-people-see)
- [Commits and issues](#commits-and-issues), and [pull requests](#pull-requests)
- [Reporting a problem](#reporting-a-problem)

## Setup

1. Rust through `rustup`: the pinned toolchain (`rust-toolchain.toml`, with its two WebAssembly targets) installs
   itself. On Windows, keep `CARGO_TARGET_DIR` short. The linker fails on long paths.
2. The gate's tools, at the versions `deploy/tools.toml` pins:
   `cargo install --locked cargo-nextest@0.9.146 cargo-deny@0.20.2 typos-cli@1.50.2 taplo-cli@0.10.0`. Without nextest
   the gate uses `cargo test`. Any other tool missing, or at another version, is a loud skip, never a pass. The two
   Android steps run on a Mac or Linux once `cargo xtask android setup` has fetched Google's tools (about 4 GB).
   Anywhere else they are skipped and say why; that never fails the gate.
3. Node 22.18 or later with npm. `cargo xtask npm ci` installs the web packages (no package runs a script).
4. The hooks: `cargo xtask hooks`. Never bypass them (`--no-verify`).
   - Before a commit, they run the guard, the citation, SPDX and size checks, Prettier over the staged web files and
     `cargo fmt`. The guard keeps firmware, keys and per-unit identity out
     ([data and the clean room](#data-and-the-clean-room)).
   - Before a push, they run the guard over every commit. A push to ngfxe's own `main` is refused where a commit
     message breaks [the rules](#commits-and-issues). A push to your fork isn't.
5. Your data folders, for the firmware tiers only: the `NGFXE_*` folders of
   [where things are kept](docs/guide/running-ngfxe.md#where-things-are-kept), and `NGFXE_SINGLESTEP`, the
   SingleStepTests vectors for the ARM core. Nothing in them ever enters the repository.

## The gate

`cargo xtask validate` runs the fast tier. `--tier default`, `long`, `archive` or `parity` runs another. Read its last
line:

```text
validate: N passed, M failed, K skipped in T s (slowest step S s)
```

A step that cannot run (a missing tool, no firmware) is a skip that says why. With `NGFXE_REQUIRE_CORPUS` set, it fails
instead. Each step's log is in `target/validate/`.

The first step reads the messages of the commits your branch adds ([commits and issues](#commits-and-issues)). It only
warns, so it never fails a run.

Other options:

- `--list` prints a tier's steps with their keys.
- `--from KEY` or `--only KEY,…` runs part of a tier.
- `--resume` keeps the passes the last run recorded (`target/validate/steps.json`) for the same commit, changes, base,
  options, environment and build of xtask, and runs the rest. The base is `NGFXE_PARITY_BASE`, else the merge base
  with `main`. If that run was cut, a pass that ended within 180 s of the record's last write runs again.

| Tier | Runs | When |
|---|---|---|
| `fast` (the default) | formatting, clippy, the tests that need no firmware, rustdoc, the wasm and `no_std` builds, the feature bundles, every repository check and every generator's `--check` | before every push |
| `default` | `fast`, plus the firmware and golden trials, the default scenarios, the A/B when the change touches the machine, the Linux build, the web build and the end-to-end suites the change touches | before a change lands |
| `long` | `default`, plus the long scenarios, the snapshot plans, the SingleStepTests, the bench, the DSP's long trials, the fuzz smoke and the guard over the history | before a release |
| `archive` | the firmware tools over whole firmware collections | when the collections change |
| `parity` | the A/B with its long legs, whether or not the change touches the machine | for a golden move |

Only `fast` runs without firmware. The steps are listed in `tools/xtask/src/gate/validate/steps.rs`.

The table's terms:

- A trial is an integration test across crates or over real inputs, most in `tests/` (`ngfxe-tests`). One that
  needs a flash image built from your firmware skips loudly without it.
- A scenario is a scripted session whose screens are compared with recorded ones, its goldens.
- The A/B (`cargo xtask parity ab --base <commit>`) decides whether the machine moved. It builds `ngfxe` at the base
  and at your head, and runs both the same way (a long boot's snapshots, the early trace, the DSP's log, every default
  scenario). Then it compares every file byte for byte. `cargo xtask parity-path --base <commit>` says whether a
  change can touch the machine at all.
- The web build (`cargo xtask web`) holds each WebAssembly module to a size budget, and `cargo xtask web-app size`
  holds the app's script to one. A feature that needs more raises its budget in the same change, and says why.

## Every change

- Rebased onto `main`, with `cargo xtask validate` run on the rebased branch.
- Tests:
  - A fix comes with the test that fails without it.
  - Fixtures are made in code. Goldens are hashes and verdicts, never firmware output.
  - A crate's test helpers live in its `tests/support/`, a module a concern. Helpers several crates share live in a
    test kit (`ngfxe-testkit`, `ngfxe-emu-testkit`, `ngfxe-device-bench`, `ngfxe-xlat-testkit`, `ngfxe-trial-builds`).
  - A product crate carries test code only behind a test-only feature (`fixture`, `harness`).
- Generated files are regenerated, never edited by hand, by these generators (`cargo xtask help` lists them), each
  with a `--check` the fast tier runs:
  - `cargo xtask gen crates`, `gen products`, `catalog gen` (its check is `catalog check`), `gen emulation`, `gen ts`,
    `gen flag-map`, `gen env`, `gen thanks`, `gen sounds` and `assets attribution`;
  - `gen signatures` and `gen census`, where the firmware collection is.
- A generator that needs a crate's code is that crate's pair of tests (`<name>_is_current`, and `write_<name>`,
  ignored), registered in `tools/xtask/src/gen/pairs.rs`.
- Documentation changes with the code it describes. `check-docs` checks links, anchors, paths and crate names. `typos`
  checks the spelling (the pages are in British English). `check-citations` checks that comments and pages cite none of
  ngfxe's own documents kept outside the repositories, such as a note or a plan. Other sources, such as a published
  standard or a service manual, are cited with their [evidence tags](#evidence-tags).
- Shared surfaces change in a change of their own, which says why. They are the traits of `ngfxe-emu-core`,
  `ngfxe-emu-bus` and `ngfxe-emu-state`; `ngfxe-desc`; and the session's API and protocol.

## Golden moves

A refactor changes no behaviour: the A/B says *same*, every golden holds, and the saved formats read and write as
before. A behaviour change is a golden move, made on purpose and proven:

1. The evidence that the new behaviour is the hardware's, in the commit message, with its
   [evidence tags](#evidence-tags).
2. A test that fails without the change.
3. Every moved golden listed, old → new.
4. The behaviour number raised when the machine's behaviour changes: the node crate's `BEHAVIOUR`. Its row (what
   changed, its moves file) goes in its node kind's table of
   [the behaviour number](docs/architecture/machine.md#versions-and-the-behaviour-number).
5. A moves file, `tests/golden/moves/<yyyy-mm-dd>-<slug>.moves`, committed with the move. One line each:
   `expect PATTERN`, which must move, or `allow PATTERN`, which may move. `#` starts a comment.
   A pattern is one of these:
   - a path glob under the A/B's run folder (`boot/*/s-*.snap`, `scenarios/**/run.out`);
   - a glob with snapshot sections (`boot/*/s-*.snap#upp.ctsi`);
   - `checkpoint:SCENARIO[/BUILD]:NAME`.

The gate's A/B step takes every moves file added since its base. By hand, `cargo xtask parity ab` takes each with
`--moves FILE`. Every difference must fall inside a named move, every `expect` must be met, and nothing else may move.

[Adding a phone](docs/guide/adding-a-phone.md#add-a-build-and-verify-it) says how goldens are recorded (steps 6 and 8).

A golden move travels alone. A golden pinned from the firmware's own statement or a measurement on a real phone moves
only on such evidence.

## Evidence tags

Every non-obvious fact, in a comment, a page or a descriptor, carries a tag saying how it is known:

| Tag | Means |
|---|---|
| [C] | confirmed: read or measured directly. Where it matters, its class says where: [C:hw] on a real phone (a register read, a trace, a measured clock); [C:fw] in the firmware or one of Nokia's documents or tools; [C:doc] in a chip maker's published manual or a published standard (TI's C55x guides, a 3GPP specification, JEDEC's JEP106); [C:run] in a run of ngfxe or its tools |
| [D] | derived: the reasoning is stated beside it |
| [S] | supposed: a plausible value chosen, to be revisited on evidence |
| [U] | unknown: a machine that needs it refuses rather than guess |
| [R] | read in a source that gives facts only: one whose licence allows no more (GPL, LGPL, code with no licence, a third party's capture), proprietary documents (data sheets, patents, service manuals), or a simulator's word kept as commentary (ESIM's); nothing copied |
| [W] | read on the public web (a data sheet, a manufacturer's page), with the source and the date read |

A [C:run] fact proves what ngfxe does, not what the hardware does. A claim about the hardware needs [C:fw] or [C:hw].
For a claim about what the software does, the firmware wins over a document.

In descriptors, a value is a `Fact` with its evidence
([facts](docs/architecture/phones-as-data.md#facts-with-evidence)). Its tag is one of [C], [D], [S], [U] and [R]. Its
citation names the source, which says what a class or [W] would.

A name the firmware or Nokia's documents supply wins. An inferred name says so where it is defined.

## Data and the clean room

Never in git, in any file or commit message:

- firmware, installers and packages;
- content extracted from firmware;
- keys, passwords, IMEIs and other per-unit identity;
- screen captures of firmware and any other emulator output (snapshots, traces, recordings, screenshots, replay logs,
  phone folders). The exceptions are the README's two screenshots of a Nokia 6220
  ([LICENSING.md](LICENSING.md#firmware)).

`cargo xtask guard` keeps firmware, packages, keys, per-unit identity and passwords out of the files, by name and
content, in both hooks and the gate. `cargo xtask check-commits` looks for keys, passwords and IMEIs in commit
messages. The tools refuse to write their outputs inside a git work tree.

How each source may be used:

| Source | Use |
|---|---|
| permissive (MIT, BSD, Apache) | may be used, with attribution |
| the firmware you bring | read and measured: that is where most facts come from ([C:fw]); never copied into the repository |
| GPL, LGPL, code with no licence | read for facts only ([R]); a GPL program runs only as a separate process ([LICENSING.md](LICENSING.md#dependencies)) |
| decompiled code | never copied or used |
| Nokia's service software (Phoenix and its tools, including builds made for Nokia's own use) | read for facts only ([C:fw]), never copied or redistributed; its installers serve as test inputs from a private corpus and never enter the repository |
| the emulators of Nokia's device SDKs, with their ASIC simulator (ESIM) | read for facts only, never copied or redistributed: the registers' names and offsets ([C:fw]); the rest of what the simulator says is commentary ([R]) |
| proprietary documents (data sheets, patents, service manuals) | facts only ([R]), never redistributed; where the product catalog quotes one briefly, the records are MPL-2.0; quoted passages stay their authors', facts only otherwise |

The few third-party files shipped are the phones' pictures, the built-in sounds, and the device content: the software
Nokia's covers and shells brought into the phones, archived as Nokia distributed it. Each is checked against its
record of source and terms.

Dependencies pass `cargo deny` and `cargo xtask npm licences` ([LICENSING.md](LICENSING.md)).

## Code rules

- [The layering rules](docs/architecture/overview.md#the-layering-rules) and the repository's own
  ([no globals, `unsafe` only where listed](docs/architecture/overview.md#repository-rules)). No behaviour keys on a
  product or a family. A quirk is data.
- Errors are typed values where a caller branches on them, and nothing a firmware or a file does may panic the host
  ([errors, layer by layer](docs/architecture/overview.md#errors)). A refusal's words are part of the behaviour, so
  new words are a golden move. A type with words implements `core::error::Error`. A refusal carried by its `code()`
  (a `ResultCode`) is a code, not an `Error`. No code matches an error's text.
- A new library of the tools track, or a new `no_std` base crate, starts with its
  [lint sets](docs/decisions.md#lint-sets) at its root. A crate that reads a person's files, a firmware or the network
  is a row of `repo-policy.toml` `[fuzz_or_lint]`. It carries the parser set or a harness in `ngfxe-fuzz`
  (`cargo xtask check-fuzz-or-lint`).
- A new name uses [the words](docs/architecture/overview.md#words). A crate of a kind carries the kind's prefix, which
  fixes its group and default layer
  ([the kinds](docs/architecture/repo-layout.md#kinds-the-prefix-its-group-and-its-layer)). A crate of no kind is
  named by its role.
- The configuration a node hands a model is `<Block>Config`. A user's or a session's choices are `…Options`. A
  model's section is its module's `SECTION` with its `STATE_VERSION`, unless a qualifier says better which state it
  holds (`LEAD3_SECTION`). A module's second leaf or version takes one (`TE_SECTION`, `DIE_STATE_VERSION`).
- No `#[non_exhaustive]`. No crate is published, so a `match` names every variant, and a new variant fails to build
  wherever it must be handled.
- Every crate has a `README.md` beside its manifest. The first sentence of its `src/lib.rs` header is its manifest's
  `description`. The header is the `//!` comment at the file's top, in `src/main.rs` for a program.
  `cargo xtask gen crates` checks both.

## Before you write a helper

A helper more than one crate needs has one home ([the shared helpers](docs/architecture/repo-layout.md#shared-helpers)).
An item of another crate is taken by its one path ([public paths](docs/architecture/repo-layout.md#public-paths)).
`cargo xtask check-homes` counts the hand-written forms of a home's helpers elsewhere, and the counts only fall. It
also refuses an item of a products crate's `src/shared/` that fewer than two phones take.

- Errors: `Display` derived with `thiserror` or written by hand, without `#[from]`, `#[source]` or `transparent`. A
  refusal's words stay byte for byte, and pages branch on a typed kind, never on the words.
- Command lines: clap in `ngfxe` and `ngfxe-fw`. A program with a few options of its own (the desktop app, the
  gateway) may read them by hand, refusing one it does not know. Node scripts use `node:util`'s `parseArgs`
  (strict). A development tool refuses an option it does not know.
- Seeded randomness: the test kit's `Rng` in tests (`NGFXE_TEST_SEED`, decimal or `0x` hex, replays a run),
  `ngfxe_digest::mix` elsewhere.
- Environment switches: `ngfxe_host::roots` (`flag`, `read_env`); a trial's knobs through `ngfxe-trial-builds`'
  `knob`.
- Scratch folders: `ngfxe_testkit::scratch::TempDir`.
- Kept files: `ngfxe_host::files::write_atomic`; TOML for what a person edits, JSON for machine state.
- Deterministic maths: `libm`, or `sqrt` rather than `hypot`, where every build must give the same bytes.
- Words on pages: sizes and percentages from the UI kit's `format.ts`; days counted in local time, and a time in
  UTC followed by " UTC". In the tools track's Rust, a count and its noun from `ngfxe_fw_core::vocab` (`count`,
  `plural`).
- Hexadecimal and Base64: `ngfxe_bytes`' `hex` and `base64`, or `ngfxe_digest`'s re-export in a crate that hashes.
- Copies: a value two layers must both keep is a row of `repo-policy.toml` `[copies]` naming the test that holds
  the two equal ([the copy rule](docs/architecture/overview.md#copy-rule); `cargo xtask check-copies`).
- A new dependency: its row in the root `Cargo.toml` says why its home or our own code does not do the job, and
  what it adds to the web module.

## Words people see

The apps, the command line and the guides use one word per thing. Interface names (flags and their values, JSON keys,
environment variables, folder and command names) stay as they are.

| Use | For |
|---|---|
| Import | bringing a file into the app: a skin, a phone instance, a flash image |
| Install | putting content on a running phone |
| Delete / Remove | gone for good / off a list or out of a slot |
| Start, Stop / Switch on, Switch off | a phone instance / the phone's power key |
| Export / Save | a file the app can import again, or a phone's contents in open formats for other programs (Export all content) / kept in the app, the phone's output (a snapshot, a sound, a log), or a phone's own files |
| Settings / Configuration | the app's menu / one phone instance's options |
| phone, phone instance, model | the emulated Nokia; a saved phone with its memory, configuration and snapshots; the 6220, by name |
| this computer, this browser, this device | the desktop app's storage; the web app's storage; the person's hardware on the web |
| flash image | a phone's whole flash memory, which a phone instance runs |
| firmware, firmware files, data package installer | Nokia's software; what a person brings; Nokia's `.exe` |
| registry, pre-built | a server of flash images; a flash image from one, or a file that came with the phone |
| catalog / catalogue | the product facts (`src/product-catalog`) / the crate `ngfxe-catalogue`, in code docs only |
| type designator / product code | RH-20 / Nokia's seven-digit sales code |
| skin, look | what a person imports, edits and exports; one way a skin shows the phone |
| picture, photo, drawing | any picture of a view; a raster photo; an SVG drawing |
| tested, untested variant, untested version | the image the tests run; another variant of a tested version; a version no build lists |
| LLE / HLE | the DSP's own code, exact and slower / a stand-in, fast |
| text message, multimedia message, Java app | not "SMS", "MMS" or "MIDlet suite" in prose |

A menu path joins names with " › " and is set in italics (*Settings › Registries…*). An item ends in "…" only when a
dialog or file picker follows. Text that sends a person to the phone's own menus quotes Nokia's words exactly. Spelling
is British (colour, licence).

## Commits and issues

- A subject `area: what changed`, at most 72 characters, with no full stop. The area has three words at most: a
  phone (`7610`), a crate without its `ngfxe-` (`uem`) or a plain word (`web`, `docs`), as `git log` shows it for the
  files you change. It isn't a type such as `fix`.
- A body that says why, unless it is obvious. The message makes sense without the issue's page.
- Work on an issue ends with the line `Issue: #114`, one line for each issue.
- Not "fixes #114" or "closes #114" in a commit message: GitHub would close the issue before a release has the change.
- One concern a commit. Every commit builds and passes on its own.

`cargo xtask check-commits` checks the form. It names each message that breaks a rule, and says how to change it.

## Pull requests

Fork, branch from `main`, and open a pull request with one concern. Say what it changes, why, what you measured and
the gate's last line, and name the issue ("Fixes #114" is fine here). A golden move is a pull request of its own.

You needn't polish your commits. They land as one, in your name, and a maintainer writes its message. The issue closes
when a release has the change.

## Reporting a problem

To report a problem, use the issue form (*Issues › New issue › Report a problem*). It asks for the phone, the firmware
version and how you ran it. For anything else, see [getting help](.github/SUPPORT.md). Security issues go by
[SECURITY.md](SECURITY.md).

Never attach:

- firmware or a flash image;
- an exported phone instance;
- an export of a phone's files, contacts or messages;
- a snapshot or a replay log.

They hold Nokia's code, your own data or other people's.
