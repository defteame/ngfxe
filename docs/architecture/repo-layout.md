<!-- SPDX-License-Identifier: MPL-2.0 -->

# The repository's layout

This page is for contributors. It says what each folder and crate of the repository is for, and where new code goes.
[The architecture overview](overview.md) says why.

Most of this page is generated. `cargo xtask gen crates` writes the tables between the `@generated` markers from the
manifests, `repo-policy.toml`, `docs/architecture/repo-layout.toml` and the working tree. Its `--check` fails when the
tables fall behind. For the family index the command also reads the product catalog's facts,
`src/emulator/data/hardware.yaml` and the web build's table of modules. To change a folder's or a file's words, edit
`repo-layout.toml` and regenerate. A crate's purpose is its manifest's `description`.

On this page:

- [How the tree is organised](#how-the-tree-is-organised)
- [Where new code goes](#where-new-code-goes), with [the shared helpers](#shared-helpers) and
  [the public paths](#public-paths)
- [The top-level tree](#the-top-level-tree), then `docs/`, `tests/`, `src/`, `modules/`, `tools/`, `tools/xtask/src/`,
  `data/` and `deploy/`, and [what never goes in the tree](#what-never-goes-in-the-tree)
- [The layers](#the-layers), with [the kinds](#kinds-the-prefix-its-group-and-its-layer) and
  [the family index](#the-family-index)
- [The crates by group](#the-crates-by-group)
- [xtask's commands](#xtasks-commands)

## How the tree is organised

- By product, then by topic. Programs are in `src/<product>/apps/<crate>`, libraries in
  `src/<product>/libs/<group>/<crate>` ([the products](overview.md#the-products)). Layers are the dependency truth.
  Folders are for finding things.
- A crate of a kind carries the kind's prefix (`ngfxe-ip-upp`, `ngfxe-part-display`). The prefix fixes the crate's
  default group and layer ([the kinds' table](#kinds-the-prefix-its-group-and-its-layer)). A crate placed apart from
  its kind's defaults is listed there, with why.
- A crate of no kind (`ngfxe-desc`, `ngfxe-assembly`, `ngfxe-c55x-deltas`, `ngfxe-hostlink`) is named by its role. It
  has its own row in `repo-policy.toml`'s `[crates]`.
- A prefix split across groups (`ngfxe-emu-*`, `ngfxe-fw-*`) names its crates rule by rule, and its last rule is a
  catch-all. So a new crate of that prefix is placed on purpose. `check-layers` holds every crate to its kind.
- One Cargo and one npm workspace at the root. The npm packages:
  - the web app (`src/emulator/apps/ngfxe-app-ui`);
  - the core's TypeScript side (`src/emulator/libs/app/ngfxe-core`);
  - what both desktop programs' pages share (`src/shared/libs/host/ngfxe-host-web`);
  - the studio's page (`src/firmware-tools/apps/ngfxe-fw-studio-ui`);
  - the studio's client (`src/firmware-tools/libs/facade/ngfxe-fw-studio-client`);
  - the UI kit (`src/shared/libs/ui/ngfxe-ui-kit`);
  - the token contract and its compiler (`src/shared/libs/ui/ngfxe-ui-tokens`);
  - the theme (`src/shared/libs/ui/ngfxe-theme-default`);
  - the brand (`src/shared/libs/ui/ngfxe-brand`);
  - what a phone's file is, in words and pictures (`src/shared/libs/ui/ngfxe-preview`);
  - the landing site (`src/site/apps/ngfxe-site`, no crate);
  - the catalog browser (`src/product-catalog/apps/ngfxe-catalog-browser`, no crate).
- One submodule, under `modules/`, its folder named after its repository: the assets (`modules/ngfxe-assets`), which
  the builds read. It holds the skins, the built-in sounds, the archived device content and the product catalog's
  pictures.

## Where new code goes

| The code for … | Goes in |
|---|---|
| a phone of the `upp` family | `src/emulator/libs/phones/ngfxe-products-upp/src/products/<slug>/` and the rest of [adding a phone](../guide/adding-a-phone.md) |
| a descriptor type or field | `ngfxe-desc`; every hardware value a `Fact` with its evidence |
| a block of the UPP SoC | `ngfxe-ip-upp`, a module per block; its wiring in `ngfxe-node-upp`'s `wiring` |
| a phone of the `tiku` family | `src/emulator/libs/phones/ngfxe-products-tiku/src/products/<slug>/`, registered behind the feature `tiku` |
| a block of TIKU's die | by its origin: `ngfxe-ip-tiku` (TIKU's own), `ngfxe-ip-wd2` (the PDA generation's), `ngfxe-ip-lead3` (the Lead3 megacell's) or `ngfxe-ip-upp` (the 2G body's, TIKU's revision beside the UPP's block), a module a block; its composition in `ngfxe-node-tiku`, whose map places the borrowed blocks |
| a block of the Lead3 megacell, on any die | `ngfxe-ip-lead3`, a module a block |
| a SoC's revision of a block another crate models | beside that block, in its crate (`<block>::<soc>`: `ngfxe-ip-upp`'s `ctsi::tiku`, `ngfxe-ip-lead3`'s `rhea::tiku`), never inside the block |
| a power-management companion | `ngfxe-pmic-<lineage>` (`ngfxe-pmic-uem`: the UEM and its revisions) |
| a board part's model | `ngfxe-part-<kind>` by its role group |
| a part's literal: its identity, codes, sizes, the model that answers for it | `ngfxe-parts`; what the model answers with, in the model's variant table ([part literals](phones-as-data.md#part-literals)) |
| a model's saved state | its section, beside the model ([sections](machine.md#sections)) |
| an instruction-set core; a translator front end | `src/emulator/libs/cpu/`; `src/emulator/libs/translator/` ([adding a processor](../guide/adding-a-processor.md)) |
| the DSP at its mailbox | `ngfxe-dsp` (the boundary), `ngfxe-dsp-hle-mdi` (the stand-in) |
| the DSP subsystem: a DSP as an agent, the phone's own code (LLE) | `ngfxe-subsys-lead3` (the Lead3's) |
| the network a phone camps on | `src/emulator/libs/network/`: `ngfxe-gsm`, `ngfxe-um`, `ngfxe-bts`, `ngfxe-vnet`, `ngfxe-ipnet`, `ngfxe-transcode` |
| a command-line option or command | `ngfxe-args` (its flags), `ngfxe-cli` (the command) |
| the web app or the desktop app | `src/emulator/apps/ngfxe-app-ui` (the UI), the app libraries in `src/emulator/libs/app/` ([the apps](apps.md)) |
| the landing site | `src/site/apps/ngfxe-site` (its words in `src/words.ts`, its links per environment in `src/targets.ts`) |
| a firmware format, an image fact, a knowledge table | `src/firmware-tools/libs/`: `ngfxe-fmt-<format>`, `ngfxe-fw-mcu`, `ngfxe-fw-kb`; never the emulator |
| a product type's facts | the product catalog ([phones as data](phones-as-data.md#the-product-catalog)) |
| a trial across crates | `tests/tests/<area>.rs`, naming no build but where the id is the pin ([the builds a trial runs on](../../tests/README.md#the-builds-a-trial-runs-on)) |
| a check or a generator | `tools/xtask/src/`, or a crate's pair of tests (`<name>_is_current`, `write_<name>`) |
| a helper more than one crate needs: bytes, hexadecimal, a checksum, the calendar, a root, an atomic write, a test's report, skip or temporary folder | its one home ([below](#shared-helpers)), never a copy of its own; an item of another crate by its one path ([public paths](#public-paths)) |

### Shared helpers

A helper more than one crate needs has one home, and a new user takes it from there. A helper one crate alone uses
stays in that crate until a second needs it.

A test's oracle keeps its own copy on purpose, written from the specification and never from the code it checks:

- `ngfxe-testkit`'s `reference` (the naive checksums) and its fixtures' ZipCrypto step;
- `ngfxe-c55x-ref`, the Lead3's independent reference.

| Home | What it holds |
|---|---|
| `ngfxe-bytes` | the byte sources (`ReadAt`, `Source`), a source read whole, borrowed or copied (`read_whole`), and a byte stream read once, in order (`ByteStream`); big- and little-endian reads at an offset, in an order chosen at run time too (`endian::Order`, `Words`), and a cursor over a slice (`endian::Cursor`); hexadecimal read and written (`hex`: `digit`, `unhex`, `unhex_lower`, `unhex_vec`, `is_lower_hex`, `Hex`, `HexUpper`, `HexSpaced`, `HexSpacedUpper`); Base64 read and written (`base64`, `unbase64`); percent-encoding (`percent`: `encode`, `decode_strict`, `decode_lenient`, `decode_form`); the C runtime's number syntax (`cnum`, which `ngfxe-emu-spec` re-exports) |
| `ngfxe-digest` | CRC-32 and one step of its table (`crc32`, `Crc32`, `crc::crc32_step`), CRC-16/X.25 (`crc::crc16_x25`) and the phone's file CRC, which is the FileManager's (`crc::fman16`); Adler-32 (`sum::adler32`) and the MCU checksum's halfword sum (`sum::be16_sum`); FNV-1a (`fnv`) and the emulator's named folds (`fold`); MD5, SHA-1, SHA-256 and their HMAC (`md5`, `sha1`, `sha256`, `sha256_hex`, `hmac_sha1`, `hmac_sha256`); SplitMix64 (`mix`); a program's identity (`CodeId`); `ngfxe-bytes`' hexadecimal and Base64, re-exported |
| `ngfxe-jpeg` | what the baseline JPEG encoders share, from [ITU-T T.81](https://www.w3.org/Graphics/JPEG/itu-t81.pdf): the zig-zag order, Annex K's tables, Annex C's Huffman codes, a bit writer that stuffs `FF` bytes and a block's entropy coding (`put_block`); and the [IJG](https://ijg.org)'s quality scale |
| `ngfxe-media` | a file's kind from its bytes (`sniff`, `Kind`), whether it is whole (`whole`), picture and MIDI headers (`header`), a JAR's manifest and a JAD (`manifest`), names safe on every computer (`names::host_file_name`, `folder_name`, `zip_path`, `Taken`) and the one classification behind them (`names::class`, `reserved`, `only_data`), a decoder's limits (`Limits`) |
| `ngfxe-zip` | ZIP archives: one bounded reader on a caller's limits and name rule, one writer that stores or deflates when smaller, stamped with a caller's MS-DOS time |
| `ngfxe-net-vocab` | the network's words both the machine and its hosts keep: the `--net` options' choices and their names (`net_options`: `Internet`, `Content`, `FarSpeech`, `SpeechCodec`, `PdchCoding`, `SettingsFormat`), the relay's rules, limits and failures' words (`relay`: `refusal`, `Proto`, `LINKS_MAX`, `OCTETS_MAX`, `CHUNK_MAX`, `Failure`), a page's bound (`internet::PAGE_MAX`), the push-to-talk link's version, frame types and longest frame (`poc`), the hosted gateway's routes and wire versions (`gateway`); taken through `ngfxe-emu-core` or `ngfxe-emu-proto` ([public paths](#public-paths)) |
| `ngfxe-tcpip` | IPv4, ICMP echo and UDP packets (`wire`), a TCP whose state is plain data (`tcp`: `Tcp4`, `Conn`), a DNS query read and answered (`dns`) |
| `ngfxe-host` | the civil calendar (`clock`: `civil`, `unix_of`, `days_from_civil`, `civil_from_days`, `unix_now`, `Utc`); the roots, one reader a variable (`roots`: `ENV`, `read_env`, `Root`, `resolve`, `repository`, `cache`, `jobs`, `flag`, `require_inputs`); the files (`files`: `write_atomic`, `sibling`, `under`, `inside_git_tree`); a URL's authority (`url::Authority`); the exit codes (`exit`); the WAV writer and reader, the PNG writer and the picture decoder (`wav`, `png`, `image`); the built-in sounds' folder (`sounds`, a sound read and decoded behind the `sounds` feature) |
| `ngfxe-http` | an HTTPS client's setup: the platform's roots, the TLS configuration over them, an agent from a caller's timeouts, User-Agent, redirects and proxy rule, a retry over a caller's transient errors |
| `ngfxe-testkit` | a development program's report (`report::Report`); the loud skip and its rule (`trial`: `say`, `absent`, `require_inputs`, `Checks`); a temporary folder outside every git tree (`scratch::TempDir`, with `keep_if` and `in_or_fresh`); seeded randomness (`Rng`, with `from_env` and `salted`); `SHA256SUMS` and a golden's 16 digits (`sums`, `sums::sha16`); the data roots and the one die resolver (`corpus`, `corpus::die_or_why`); a golden's rows (`golden::table`); a generator kept by its crate's tests (`generated`); globs over `/`-separated paths (`glob::glob_match`); what a program run in process prints (`console::Buf`); an entry read whole (`fw::drain`); the SingleStepTests reader (`singlestep`); the synthetic fixtures (`synth`, an MCU image's in `synth::mcu`); the host's CPU clocks (`cpu`) |
| `ngfxe-device-bench` | a model's device tests: its accesses through the device bracket, the fabrics a test needs, the register tool's rows held to a table, the state round trip |
| `ngfxe-trial-builds` | the trials' build table, which the A/B, the bench and the radare2 comparator share |
| `ngfxe-emu-core` | the evidence tags (`evidence::Tag`), the fidelity ladder (`Fidelity`, `Rung`), `Breakpoints<N>`, a product when it fits 64 bits, without wasm's 128-bit multiply (`time::mul_fits`), a sensor's setting (`surface::sensor::SensorSetting`), the built-in sounds' store (`surface::SoundStore`), a region's kind (`effects::RegionKind`), an abort's stop line (`Abort::stop_line`) |
| `ngfxe-emu-bus` | which side of a dual view an access comes from (`words::Side`) |
| `ngfxe-regs` | the UPP8M's MMIO blocks, which its node and the tools both read |
| `ngfxe-mdi` | the DSP programs' message vocabulary (`msg`) and DSPMIF's control words (`dspmif`) |
| `ngfxe-isa-c55x` | the operand modifiers (`operand`), a row's field layout (`field`), the encoder (`encode`, `encode_bits`) |
| `ngfxe-c55x-deltas` | the status registers' MMR addresses (`ST_MMRS`, `ST_ALIAS_MMRS`) and their bits by name (`lead3_bit`, `rev2_bit`) |
| `ngfxe-cpu-c55x` | what a translator of the Lead3's code takes from the core (`xlat`) |
| `ngfxe-isa-arm` | the condition test (`cond::passes`), a branch's offset and an always-taken branch's target (`b_offset`, `b_always_target`), a PC-relative load's address (`arm_ldr_literal`) |
| `ngfxe-xlat` | the IR's definitions and uses (`ir::Inst`'s `for_each_def`, `for_each_use`), the bits a value fits in (`opt::value_bits`), what a block's native code and its executor agree on (`exec::abi`), the frame's head (`frame::Head`), the wire's envelope and lists (`wire`), the TLB's offsets (`mem`) |
| `ngfxe-subsys-lead3` | a Lead3 agent made and clocked as a node runs it (`run`) |
| `ngfxe-pmic-uem` | the UEM's power mode, its wake and a device's register (`Uem::power_mode`, `Uem::power_wake`, `Uem::device_reg`) |
| `ngfxe-part-sim` | the SIM holder and the card it makes (`Holder`) |
| `ngfxe-desc` | a build's content caps (`content::for_build`), a product's package for a build (`Product::package_of`), a key function's word (`KeyFunction::word`), an MCU image's version (`ImageVersion::mcu`), the citation namespaces (`Cite`) |
| `ngfxe-fw-core` | an entry drained (`entry::drain`), the entries' limit (`Limits::check_entries`), an exact read and a bad magic's error (`read::read_exact`, `read::bad_magic`), a producer's largest chunk (`entry::PRODUCE_MAX`), UTF-16 text (`entry::utf16_lossy`), the confidence a format opens at (`format::OPEN_THRESHOLD`), a count and its noun (`vocab::count`, `vocab::plural`) |
| `ngfxe-fw-codec` | the inflate producer (`deflate`), a gzip member's header (`gzip::member_header`), the RAR codecs (`rar`) |

### Public paths

An item has one public path. Where a crate stands between its users and the crates below it, its users take these
items by these paths:

| Crate | Its users take |
|---|---|
| `ngfxe-fw-facade` | the tools track's operations (a package's members and its census, dct4, the windows, the PM, the FileManager, the dies, identify), for the crates `[layers.users]` names. It re-exports nothing of `ngfxe-fw-core`: a program takes the tools' context and vocabulary types from `ngfxe-fw-core` itself |
| `ngfxe-cpu-c55x` | a translator takes the core's facts through `ngfxe_cpu_c55x::xlat`, beside the core's own types (`Lead3`, `C55xBus`, `regs`, `status`, `config`, `cost`) |
| `ngfxe-xlat` | the engine's items, from `ngfxe-xlat` itself: a front end or an executor (`ngfxe-xlat-c55x`, `ngfxe-xlat-arm`, `ngfxe-xlat-native`, `ngfxe-xlat-wasm`) re-exports none of them |
| `ngfxe-net-vocab` | the machine's side (`ngfxe-ipnet`) takes the network's words through `ngfxe-emu-core` (`net_options`, `relay`, `internet`, `poc`; the assembly and the network's models too), a host's side (`ngfxe-host-fetch`, `ngfxe-hostlink`, `ngfxe-gateway`, the apps' libraries, the command line) through `ngfxe-emu-proto` (`options`, `relay`, `internet`, `poc`, `gateway`); no other crate names it (`[layers.users]`) |
| `ngfxe-tcpip` | the machine's side takes the packets, TCP and the DNS messages through `ngfxe-ipnet` (`wire`, `tcp`, `dns`, which adds the operator's names); a PC's side (`ngfxe-pc`) from `ngfxe-tcpip` itself |
| `ngfxe-emu-session` | the runtime and the session's own types (`Session`, `SessionInputs`, `Status`, `RunStop`, `Finish`) from the session; the protocol's values — the options, the commands and events, the report, the replay log's header and records, the ids and payloads — from `ngfxe-emu-proto`, of which the session re-exports none |
| `ngfxe-assembly` | the knobs a host sets on a node and its parts, through `ngfxe_assembly::config`; the assembly re-exports nothing else of a node crate |
| `ngfxe-node-upp` | the node's insides — its fabric and models (read part by part: their fields are the crate's), the CPU lent with the fabric, LLE mode's build steps on a built node, a test's declared lie about a block — only through `ngfxe_node_upp::inspect`, a module hidden from the docs, for the trials, the lab and the bench; the assembly takes the image's check at reset and the panic landmarks from the node itself (`UppNode::mcu_space`, `UppNode::panic_at`) |
| `ngfxe-emu-core` | the evidence tag, `evidence::Tag`: `ngfxe_desc::Tag` and `ngfxe-dsp`'s `shadow::Tag` are it, re-exported for their own users, and no model crate keeps one of its own (the ISA side, which reaches none of the emulator's crates, keeps its copy in `ngfxe-c55x-deltas`) |

## The top-level tree

<!-- @generated begin top: `cargo xtask gen crates` -->
| Entry | What it is |
|---|---|
| [`.cargo/`](../../.cargo/) | Cargo's configuration: the `cargo xtask` alias alone |
| [`.config/`](../../.config/) | nextest's profiles (`nextest.toml`) |
| [`.gitattributes`](../../.gitattributes) | line endings (LF) and binaries |
| [`.githooks/`](../../.githooks/) | the pre-commit hook (the guard, SPDX, size and citations over the staged files, Prettier over the staged web files; fmt) and the pre-push hook (the guard over the commits pushed; for ngfxe's own main, their messages too); `cargo xtask hooks` installs them |
| [`.github/`](../../.github/) | the workflows: check; dev (each build of main to dev); desktop (the desktop programs built ahead of a release's tag); windows (what of the gate runs on Windows alone and needs no phone's image, started by hand); release (a `v*` tag to prod, with the GitHub Release); site (a `site-v*` tag: the landing page alone); images (the registry's images); bump (a submodule's push taken onto main); each action pinned by commit, every job off unless `vars.NGFXE_ACTIONS == 'on'` (a publishing one also `vars.NGFXE_PUBLISH`); their composite actions and scripts; `cargo xtask deploy check` holds them; the issue forms (`ISSUE_TEMPLATE/`: a problem report, a rule-breaking post, and the takedown request for the hosted site's registry of firmware images); the pull request's form (`pull_request_template.md`); the support and conduct notes (`SUPPORT.md`, `CODE_OF_CONDUCT.md`) |
| [`.gitignore`](../../.gitignore) | keeps firmware, device data, build outputs and secrets out of `git status` (the guard is the real defence) |
| [`.gitmodules`](../../.gitmodules) | the assets' submodule, under `modules/` |
| [`.node-version`](../../.node-version) | Node's pin: the workflows' setup reads it, and the local stack's image is held to it |
| [`.npmrc`](../../.npmrc) | npm's settings for the npm workspace |
| [`.prettierignore`](../../.prettierignore) | what Prettier leaves alone |
| [`.prettierrc.json`](../../.prettierrc.json) | Prettier's settings for the npm packages and the drivers |
| [`.taplo.toml`](../../.taplo.toml) | the TOML formatter's settings (`taplo fmt`) |
| [`AGENTS.md`](../../AGENTS.md) | what a coding tool adds to the contributor's rules |
| [`CHANGELOG.md`](../../CHANGELOG.md) | the release notes |
| [`CONTRIBUTING.md`](../../CONTRIBUTING.md) | how to contribute: the workflow, the gate, the rules |
| [`Cargo.lock`](../../Cargo.lock) | the workspace's resolved dependencies (`--locked` everywhere) |
| [`Cargo.toml`](../../Cargo.toml) | the Rust workspace: its members, shared dependencies and lints |
| [`LICENSE`](../../LICENSE) | the Mozilla Public License 2.0 |
| [`LICENSING.md`](../../LICENSING.md) | the licence (MPL-2.0), the SPDX rule, and how third-party sources are used |
| [`NOTICE`](../../NOTICE) | the copyright and licence notice |
| [`README.md`](../../README.md) | the front page: what ngfxe is, how to build, run and validate it |
| [`SECURITY.md`](../../SECURITY.md) | how to report a vulnerability, and how a rights holder asks for a file's removal |
| [`clippy.toml`](../../clippy.toml) | clippy's workspace settings (copies for the host-touching crates: `cargo xtask clippy-conf`) |
| [`data/`](../../data/) | the standard licence texts the third-party notices quote, and the counts the apps are laid out by (below) |
| [`deny.toml`](../../deny.toml) | `cargo deny`'s third-party rules: licences, bans of outside crates, advisories, sources |
| [`deploy/`](../../deploy/) | the ways to run ngfxe (the gateway's chart, the local stack, the app's environments) and ngfxe's own hosting and its workflows' steps (below) |
| [`docs/`](../../docs/) | the documentation (below) |
| [`eslint.config.js`](../../eslint.config.js) | the npm workspace's lint rules (`cargo xtask web-app static`) |
| [`modules/`](../../modules/) | the assets' submodule (below) |
| [`package-lock.json`](../../package-lock.json) | the npm workspace's resolved packages (licences checked by `cargo xtask npm licences`) |
| [`package.json`](../../package.json) | the npm workspace: the web app, the core's TypeScript side, the desktop pages' shared side, the studio's page and client, the UI kit with its tokens, themes and brand, the landing site, the catalog browser |
| [`preview.config.mjs`](../../preview.config.mjs) | `npm run preview`: `cargo xtask web`'s output on http://127.0.0.1:8431 as the hosted site serves it (`/app/`, `/studio/`, `/core/`, `/site/`, a published images folder at `/images/`) |
| [`repo-policy.toml`](../../repo-policy.toml) | the data behind the repository's own checks: layers, size zones, SPDX, product names, unsafe, the guard |
| [`rust-toolchain.toml`](../../rust-toolchain.toml) | the pinned toolchain (Rust 1.97.1 and its targets) |
| [`rustfmt.toml`](../../rustfmt.toml) | rustfmt's settings (`cargo xtask fmt`) |
| [`schemas/`](../../schemas/) | the JSON Schemas of what ngfxe publishes for others to read: a registry's index (`ngfxe.registry/1`), with an example, a skin package's manifest (`ngfxe.skin/5`), a phone's file as the command lines print it (`ngfxe.files.entry/1`), and the assets' records in YAML: the built-in sounds' manifest (`ngfxe.sounds/1`), the device content's records of a cover and of an application (`ngfxe.device-content.cover/1`, `ngfxe.device-content.app/1`), the built-in skins' fit list (`ngfxe.skins.fit-list/1`), the assets' attribution (`ngfxe.assets.attribution/1`) |
| [`src/`](../../src/) | the source code by product (below) |
| [`tests/`](../../tests/) | `ngfxe-tests`: the trials across crates or with firmware, the goldens, the scenarios (below) |
| [`tools/`](../../tools/) | the developer kits, never shipped, and `cargo xtask` (below) |
| [`typos.toml`](../../typos.toml) | the spelling checker's allow-list |
| [`vitest-run.mjs`](../../vitest-run.mjs) | each npm workspace's `npm run test`: Vitest started so a lower-case drive letter loads no second copy |
<!-- @generated end top -->

### `docs/`

<!-- @generated begin docs: `cargo xtask gen crates` -->
| Entry | What it is |
|---|---|
| [`README.md`](../../docs/README.md) | the documentation's index |
| [`architecture/`](../../docs/architecture/) | the architecture: the overview, the deep pages, this map |
| [`decisions.md`](../../docs/decisions.md) | the decisions in force, with the rules the checks name |
| [`formats/`](../../docs/formats/) | the file formats others read or write |
| [`guide/`](../../docs/guide/) | running ngfxe, a phone's files, hosting it, adding a phone, a processor or a skin, releasing it |
| [`images/`](../../docs/images/) | the pictures the pages show |
| [`reference/`](../../docs/reference/) | the phones, the known limitations, the generated flag references and the gate's environment |
<!-- @generated end docs -->

### `tests/`

<!-- @generated begin tests: `cargo xtask gen crates` -->
| Entry | What it is |
|---|---|
| [`Cargo.toml`](../../tests/Cargo.toml) | the trials' package and its test targets |
| [`README.md`](../../tests/README.md) | the trials' guide: their builds and machine, what they share, the loud skips, the trials and their tiers |
| [`clippy.toml`](../../tests/clippy.toml) | the trials' clippy copy (host access allowed) |
| [`golden/`](../../tests/golden/) | the goldens: hashes and verdicts only; the scenario goldens' shards; the golden moves' files (`moves/`) |
| [`media/`](../../tests/media/) | the media files a trial puts on a phone, made here for it (`README.md`: how each was made) |
| [`midlets/`](../../tests/midlets/) | the project's test MIDlet suites (`suite.toml` and Java sources each, built by `cargo xtask midlets`) and `stubs/`, CLDC 1.1, MIDP 2.0 and Mobile Media API declarations from the published specifications, never packaged |
| [`scenarios/`](../../tests/scenarios/) | the scenario tiers (`scenarios.toml`, `menus/`), the builds they walk (`builds.toml`), a family's own where it is in no default bundle (`tiku/`, `wd2/`), the internet's canned pages |
| [`src/`](../../tests/src/) | the trials' shared library (`ngfxe_tests`): the build table re-exported (`ngfxe-trial-builds`), a build's die, the loud skips, the shared support |
| [`tests/`](../../tests/tests/) | the trial binaries, one a file, a trial's modules in its folder |
<!-- @generated end tests -->

### `src/`: the products

<!-- @generated begin src: `cargo xtask gen crates` -->
| Entry | What it is |
|---|---|
| [`emulator/`](../../src/emulator/) | the emulator: programs (`apps/`), libraries by domain (`libs/`) and its data (`data/`: which crate implements each part of the catalog's hardware, and the crates designed) |
| [`firmware-tools/`](../../src/firmware-tools/) | the firmware tools: the command line, the studio and its page (`apps/`), libraries (`libs/`) |
| [`hosting/`](../../src/hosting/) | the gateway (`apps/ngfxe-gateway/`) |
| [`product-catalog/`](../../src/product-catalog/) | the product catalog: the facts of every product type of three generations (`data/`), their library (`libs/facts/`) and their browser (`apps/ngfxe-catalog-browser/`, npm `@ngfxe/catalog-browser`) |
| [`shared/`](../../src/shared/) | the layers both tracks use -- the leaf libraries (`base`), the instruction-set decoders (`isa`), the SoCs' register maps (`soc-leaf`), the host services (`host-services`) -- and the UI kit with its tokens, themes and brand; a library of one product that another reuses stays in that product's folder (the gateway reuses the emulator's `ngfxe-emu-proto` and `ngfxe-host-fetch`, the emulator's runtime and app libraries the tools' crates) |
| [`site/`](../../src/site/) | the landing site (`apps/ngfxe-site/`): one static page per environment |
<!-- @generated end src -->

### `modules/`: the submodule

<!-- @generated begin modules: `cargo xtask gen crates` -->
| Entry | What it is |
|---|---|
| [`ngfxe-assets/`](https://github.com/defteame/ngfxe-assets) | the assets (ngfxe-assets): the built-in skins, the built-in sounds (the set in Ogg Opus, its manifest -- whose records are the set's identity -- and its credits), the device content as archived, the product catalog's pictures (`product-catalog/`), each file not the project's own with an entry of its ATTRIBUTION.yaml |
<!-- @generated end modules -->

### `tools/`: the developer kits

<!-- @generated begin tools: `cargo xtask gen crates` -->
| Entry | What it is |
|---|---|
| [`browser/`](../../tools/browser/) | the browser drivers the web tiers and the bench use (Chrome over CDP, Firefox over WebDriver BiDi); a command run on a Windows desktop of its own (`own-desktop.ps1`) |
| [`c55x/`](../../tools/c55x/) | the Lead3 reference, its radare2 comparator, the core under the reference's drivers |
| [`diag/`](../../tools/diag/) | a development build's diagnostics reviewed by hand: the gateway's lines read from the cluster's Loki (a read-only token from the environment) and summed up -- sessions, unexpected ends, errors |
| [`fuzz/`](../../tools/fuzz/) | the fuzz harnesses and the cargo-fuzz targets |
| [`lab/`](../../tools/lab/) | the instruments run by hand, the translator's recorded worlds, the built-in sounds' tool |
| [`measure/`](../../tools/measure/) | the A/B, the bench, the metric checker |
| [`public-registry-trial.sh`](../../tools/public-registry-trial.sh) | a build of one's own against ngfxe's live public registry, by hand: a clean clone built, an image listed, fetched, checked and run |
| [`testkits/`](../../tools/testkits/) | the test support crates |
| [`xtask/`](../../tools/xtask/) | `cargo xtask`: the gate (`validate`), the checks, the generators, the builds |
<!-- @generated end tools -->

### `tools/xtask/src/`: xtask's code

The code has a folder per section of xtask's usage, and a module of one command at the top level. The command table,
`commands.rs`, holds every command ([xtask's README](../../tools/xtask/README.md)).

<!-- @generated begin tools-xtask-src: `cargo xtask gen crates` -->
| Entry | What it is |
|---|---|
| [`assets/`](../../tools/xtask/src/assets/) | `assets attribution`: the attribution files written from the records; `skins take`: a corrected skin package written over its built-in |
| [`assets.rs`](../../tools/xtask/src/assets.rs) | the high-resolution sources: `assets check`, the originals held outside the repository against their records |
| [`bench.rs`](../../tools/xtask/src/bench.rs) | the speed classes: `bench`, ngfxe-bench's command line with the builds it needs |
| [`catalog.rs`](../../tools/xtask/src/catalog.rs) | the product catalog's commands: `catalog gen`, `catalog check`, `catalog withdraw`, `catalog originals` |
| [`checks/`](../../tools/xtask/src/checks/) | the checks: a module per `check-*` command (`model_names/`: `check-no-model-names` and its vocabulary), `guard`, `skins/`, `sounds`, `clippy_conf`, `derived_allow/` |
| [`checks.rs`](../../tools/xtask/src/checks.rs) | the checks' modules declared |
| [`commands.rs`](../../tools/xtask/src/commands.rs) | the command table: every command's row -- how it runs, its entries in the usage; the dispatch, the help and the options refused |
| [`corpus.rs`](../../tools/xtask/src/corpus.rs) | the corpus's manifests: `corpus manifest`, `corpus verify` |
| [`dsp.rs`](../../tools/xtask/src/dsp.rs) | the Lead3 DSP: `dsp r2-compare`, ngfxe-c55x-radare's command line |
| [`gate/`](../../tools/xtask/src/gate/) | the gate: `validate/` (its table of steps, its runner, its record), the `slot` command, `fmt`, `prettier`, `check-scopes` |
| [`gate.rs`](../../tools/xtask/src/gate.rs) | the gate's modules declared |
| [`gen/`](../../tools/xtask/src/gen/) | the generators: the crates' pairs of tests (`pairs`), `gen crates`, `gen products`, `gen env`, and `gen emulation` with the tables written from the product catalog's facts (`emulation/`) |
| [`gen.rs`](../../tools/xtask/src/gen.rs) | the generators' modules declared |
| [`linux/`](../../tools/xtask/src/linux/) | Linux and fuzzing: the Linux leg (`docker`), the Docker engine as xtask drives it (`engine`), `fuzz` |
| [`linux.rs`](../../tools/xtask/src/linux.rs) | Linux and fuzzing's modules declared |
| [`main.rs`](../../tools/xtask/src/main.rs) | the program's entry: the submodules' check, then the command table |
| [`metrics.rs`](../../tools/xtask/src/metrics.rs) | `metrics`: ngfxe-metrics' command line, and its rows of the gate |
| [`midlets.rs`](../../tools/xtask/src/midlets.rs) | our test MIDlets: `midlets`, compiled against the stubs and preverified |
| [`new_product/`](../../tools/xtask/src/new_product/) | `new-product`'s parts: the catalog folder read, the skeleton and the builds written |
| [`new_product.rs`](../../tools/xtask/src/new_product.rs) | adding a phone: `new-product` |
| [`parity/`](../../tools/xtask/src/parity/) | Rust against Rust: `parity ab` and its cache of bases, `parity-path`, `gui-path`, the ranges and worktrees they judge |
| [`parity.rs`](../../tools/xtask/src/parity.rs) | parity's modules declared |
| [`phonetools.rs`](../../tools/xtask/src/phonetools.rs) | the real phone tools: `phonetools`, gnokii and Gammu against the emulator |
| [`reports/`](../../tools/xtask/src/reports/) | the reports by hand: `unused-pub`, `code-diff` |
| [`reports.rs`](../../tools/xtask/src/reports.rs) | the reports' modules declared |
| [`ship/`](../../tools/xtask/src/ship/) | the web build and what ships: `web/`, `web-app`, `desktop`, `counts`, `npm`, `notices`, `gateway`, `app`, `deploy/`, `release`, `affected`, `images`, `registry`, `xlat-web`, the HTTP trials |
| [`ship.rs`](../../tools/xtask/src/ship.rs) | what ships' modules declared |
| [`util/`](../../tools/xtask/src/util/) | what every section reads: the arguments, the reports, the tree, the roots, the processes, the environment's table, the slot, the policy, the workspace |
| [`util.rs`](../../tools/xtask/src/util.rs) | util's modules declared |
<!-- @generated end tools-xtask-src -->

### `data/`

<!-- @generated begin data: `cargo xtask gen crates` -->
| Entry | What it is |
|---|---|
| [`counts/`](../../data/counts/) | how often each part of the machine's code ran in trials of every phone (`cargo xtask counts make`): the desktop app is laid out by `machine.counts`, the Android app by `android.counts`; and the trials (`trials.toml`) |
| [`licences/`](../../data/licences/) | the standard licence texts the third-party notices quote, as their authors wrote them: xtask's notices (the programs' Rust half) and every page's build (`@ngfxe/ui-kit`'s) |
<!-- @generated end data -->

### `deploy/`

<!-- @generated begin deploy: `cargo xtask gen crates` -->
| Entry | What it is |
|---|---|
| [`README.md`](../../deploy/README.md) | the folder's index |
| [`android/`](../../deploy/android/) | the Android app's build tools (`tools.toml`: Google's, a JDK and the one library its Java half carries), each by its address, size and SHA-256; `cargo xtask android setup` fetches them |
| [`argocd/`](../../deploy/argocd/) | the wait on the gateway's deployment (`wait.mjs`): asks Argo CD until the run's version is synced and healthy, ten minutes at most |
| [`bump/`](../../deploy/bump/) | the bump's commit (`commit.mjs`): a submodule's pointer moved onto main, fast-forward, nothing else touched |
| [`charts/`](../../deploy/charts/) | the gateway's Helm chart (`ngfxe-gateway`), published to GHCR as an OCI chart, its image by digest and the hosted environments' values beside it; `ci/` its check's values |
| [`env/`](../../deploy/env/) | the app's environments (`local.json`, `dev.json`, `prod.json`; `ngfxe.env/1`): the relay, the host links, the access code, the registry's server; `cargo xtask app render` writes the served files from them |
| [`images/`](../../deploy/images/) | the registry's images' listings (`listings.toml`, held by `cargo xtask check-listings`) and their build server (`build-server.sh`, `server.sh`) |
| [`local/`](../../deploy/local/) | the local stack: the site on nginx and the gateway's image with Docker Compose (`compose.yaml`, `.env.example`) |
| [`publish/`](../../deploy/publish/) | the publish step: its guard (`guard.mjs`: a release only from its own tag's run, a build of main only from main's), the gateway's push (`gateway.sh`) and the pinned tools it runs (`tool.sh`, from `tools.toml`) |
| [`release/`](../../deploy/release/) | the release's app guard (`dev-build.mjs`): the run of dev's that built and deployed this commit's app, its build still kept, or the release stops at its plan and says the way through; and its desktop programs built ahead of the tag (`desktop-ahead.mjs`): the run that built them of this commit, or the release builds them; the release whole before it is published (`complete.mjs`): every file there, its size and SHA-256 as GitHub says them; the check that the landing page alone is deployed from a green commit of main (`main-green.mjs`); their tests over GitHub's answers in the API's shape |
| [`tools.toml`](../../deploy/tools.toml) | the tools `cargo xtask deploy check` runs (helm, kubeconform, actionlint, shellcheck) by SHA-256, each at least 7 days old; below them, the pins other files spell out (`[binaryen]`, the web build's; `[gate]`, the gate's own tools), each file held to its row by xtask's tests |
| [`workers/`](../../deploy/workers/) | the Cloudflare Workers that serve the app and the site: the pinned deploy tool (`wrangler`), each Worker's configuration (`app/`, `site/`), the app's script (`app/worker.mjs`: the registry's images at `/images/`, for a page from before both environments read them from files.ngfxe.com) and the site's headers |
<!-- @generated end deploy -->

### What never goes in the tree

No firmware, keys or per-unit identity, and no emulator output but the README's two screenshots of a Nokia 6220
([the rule](../../CONTRIBUTING.md#data-and-the-clean-room)).

Each file has a size cap by zone, and the repository has a budget (`repo-policy.toml`'s `[size]`, `check-size`).

## The layers

The table gives each layer, what it may depend on and its crates. Then come the peer edges, exceptions, forbidden
reaches, the crates whose direct users are named, grants and files compiled in across packages.

<!-- @generated begin layers: `cargo xtask gen crates` -->
| Layer | May depend on | Its crates |
|---|---|---|
| `base` | — | `ngfxe-bytes`, `ngfxe-card`, `ngfxe-digest`, `ngfxe-jpeg`, `ngfxe-media-image`, `ngfxe-media`, `ngfxe-net-vocab`, `ngfxe-signing`, `ngfxe-sounds`, `ngfxe-syncml`, `ngfxe-tcpip`, `ngfxe-yaml`, `ngfxe-zip` |
| `wire` | `base` | `ngfxe-bluetooth`, `ngfxe-mdi`, `ngfxe-pc`, `ngfxe-phonet`, `ngfxe-usb` |
| `isa` | `base` | `ngfxe-c55x-deltas`, `ngfxe-isa-arm`, `ngfxe-isa-c55x` |
| `soc-leaf` | `base` | `ngfxe-regs` |
| `catalog` | `base`, `host-services`; reached only from `dev` | `ngfxe-catalog-facts` |
| `fw-foundation` | `base`, `isa` | `ngfxe-fw-codec`, `ngfxe-fw-core`, `ngfxe-fw-crypt`, `ngfxe-fw-kb` |
| `fw-formats` | `base`, `fw-foundation` | `ngfxe-fmt-archive`, `ngfxe-fmt-cnt`, `ngfxe-fmt-dp`, `ngfxe-fmt-fat`, `ngfxe-fmt-installer`, `ngfxe-fmt-lffs`, `ngfxe-fmt-phoenix`, `ngfxe-fmt-pm`, `ngfxe-fmt-ppm`, `ngfxe-fmt-symbian` |
| `fw-domain` | `base`, `isa`, `fw-foundation` | `ngfxe-fw-mcu`, `ngfxe-fw-write` |
| `fw-runtime` | `base`, `isa`, `soc-leaf`, `fw-foundation`, `fw-domain` | `ngfxe-fw-analyze`, `ngfxe-fw-census`, `ngfxe-fw-proto`, `ngfxe-fw-vfs` |
| `fw-media` | `base`, `fw-formats`, `fw-domain` | `ngfxe-fw-media` |
| `fw-facade` | `base`, `fw-foundation`, `fw-formats`, `fw-domain`, `fw-media`, `fw-runtime` | `ngfxe-fw-facade` |
| `emu-framework` | `base` | `ngfxe-emu-bus`, `ngfxe-emu-core`, `ngfxe-emu-state-derive`, `ngfxe-emu-state` |
| `instruments` | `base`, `emu-framework` | `ngfxe-emu-instruments` |
| `proto` | `base` | `ngfxe-emu-proto` |
| `cores` | `base`, `isa`, `emu-framework` | `ngfxe-cpu-arm`, `ngfxe-cpu-c55x` |
| `translator` | `base`, `isa`, `emu-framework`, `cores` | `ngfxe-xlat-arm`, `ngfxe-xlat-c55x`, `ngfxe-xlat-native`, `ngfxe-xlat-wasm`, `ngfxe-xlat` |
| `radio` | `base`, `emu-framework` | `ngfxe-bts`, `ngfxe-gsm`, `ngfxe-um` |
| `models-ip` | `base`, `wire`, `emu-framework` | `ngfxe-ip-lead3`, `ngfxe-ip-omap`, `ngfxe-ip-tiku`, `ngfxe-ip-upp`, `ngfxe-ip-wd2` |
| `models-part` | `base`, `wire`, `emu-framework` | `ngfxe-part-audio`, `ngfxe-part-camera`, `ngfxe-part-display`, `ngfxe-part-input`, `ngfxe-part-mem`, `ngfxe-part-power`, `ngfxe-part-rf`, `ngfxe-part-sensor`, `ngfxe-part-sim`, `ngfxe-part-trace`, `ngfxe-part-usb`, `ngfxe-part-wireless`, `ngfxe-pmic-uem` |
| `dsp` | `base`, `wire`, `emu-framework`, `radio` | `ngfxe-dsp-hle-mdi`, `ngfxe-dsp` |
| `world` | `base`, `emu-framework`, `radio` | `ngfxe-ipnet`, `ngfxe-transcode`, `ngfxe-vnet` |
| `subsystems` | `base`, `isa`, `emu-framework`, `cores`, `radio`, `models-ip`, `models-part` | `ngfxe-subsys-accline`, `ngfxe-subsys-lead3`, `ngfxe-subsys-radio` |
| `descriptors` | `base`, `emu-framework` | `ngfxe-desc`, `ngfxe-parts` |
| `products` | `base`, `descriptors`; reached only from `catalogue` | `ngfxe-products-sketches`, `ngfxe-products-tiku`, `ngfxe-products-upp-omap1`, `ngfxe-products-upp`, `ngfxe-products-wd2` |
| `catalogue` | `base`, `descriptors`, `products` | `ngfxe-catalogue` |
| `spec` | `base`, `emu-framework`, `proto`, `descriptors` | `ngfxe-emu-spec` |
| `nodes` | `base`, `wire`, `isa`, `soc-leaf`, `emu-framework`, `instruments`, `cores`, `translator`, `models-ip`, `models-part`, `dsp`, `radio`, `subsystems`, `descriptors`, `catalogue` | `ngfxe-links`, `ngfxe-node-omap1`, `ngfxe-node-tiku`, `ngfxe-node-upp`, `ngfxe-node-wd2` |
| `machine` | `base`, `emu-framework` | `ngfxe-emu-machine` |
| `assembly` | `base`, `wire`, `emu-framework`, `instruments`, `cores`, `models-part`, `world`, `descriptors`, `catalogue`, `nodes`, `machine` | `ngfxe-assembly` |
| `runtime` | `base`, `wire`, `emu-framework`, `instruments`, `proto`, `spec`, `descriptors`, `catalogue`, `machine`, `assembly`, `fw-foundation`, `fw-domain`, `fw-facade` | `ngfxe-emu-factory`, `ngfxe-emu-script`, `ngfxe-emu-session` |
| `host-services` | `base` | `ngfxe-host`, `ngfxe-http`, `ngfxe-site-policy`, `ngfxe-update`, `ngfxe-ws` |
| `fw-host` | `base`, `host-services`, `fw-foundation`, `fw-runtime` | `ngfxe-fw-host` |
| `host-adapters` | `base`, `wire`, `proto`, `spec`, `descriptors`, `catalogue`, `host-services`, `runtime` | `ngfxe-args`, `ngfxe-host-fetch`, `ngfxe-hostlink`, `ngfxe-images-publish`, `ngfxe-images`, `ngfxe-pc-tcp`, `ngfxe-registry`, `ngfxe-scenarios` |
| `app-lib` | `base`, `wire`, `proto`, `descriptors`, `catalogue`, `runtime`, `host-services`, `host-adapters`, `fw-domain`, `fw-media` | `ngfxe-app-driver`, `ngfxe-app-factory`, `ngfxe-app-files`, `ngfxe-app-model`, `ngfxe-app-proto`, `ngfxe-app-shell`, `ngfxe-content`, `ngfxe-skin` |
| `apps` | `base`, `isa`, `instruments`, `proto`, `descriptors`, `catalogue`, `runtime`, `host-services`, `host-adapters`, `app-lib`, `fw-foundation`, `fw-domain`, `fw-runtime`, `fw-facade`, `fw-host`; leaves: reached from no crate | `ngfxe-android`, `ngfxe-cli`, `ngfxe-desktop`, `ngfxe-fw-cli`, `ngfxe-fw-studio`, `ngfxe-gateway`, `ngfxe-web-factory`, `ngfxe-web-files`, `ngfxe-web-pc`, `ngfxe-web-preview`, `ngfxe-web-sounds` |
| `dev` | `*` | `ngfxe-bench`, `ngfxe-c55x-kit`, `ngfxe-c55x-radare`, `ngfxe-c55x-ref`, `ngfxe-device-bench`, `ngfxe-emu-testkit`, `ngfxe-fuzz`, `ngfxe-lab`, `ngfxe-metrics`, `ngfxe-parity`, `ngfxe-sounds-tool`, `ngfxe-testkit`, `ngfxe-tests`, `ngfxe-trial-builds`, `ngfxe-xlat-testkit`, `ngfxe-xlat-web`, `xtask` |

The 62 peer edges — dependencies inside one layer, each listed in `[layers.peers]` with why: `ngfxe-subsys-radio -> ngfxe-subsys-lead3`, `ngfxe-digest -> ngfxe-bytes`, `ngfxe-signing -> ngfxe-digest`, `ngfxe-card -> ngfxe-bytes`, `ngfxe-card -> ngfxe-digest`, `ngfxe-zip -> ngfxe-bytes`, `ngfxe-zip -> ngfxe-digest`, `ngfxe-media -> ngfxe-bytes`, `ngfxe-media -> ngfxe-digest`, `ngfxe-media -> ngfxe-zip`, `ngfxe-media-image -> ngfxe-media`, `ngfxe-syncml -> ngfxe-media`, `ngfxe-images -> ngfxe-registry`, `ngfxe-images-publish -> ngfxe-images`, `ngfxe-images-publish -> ngfxe-registry`, `ngfxe-update -> ngfxe-http`, `ngfxe-update -> ngfxe-host`, `ngfxe-fw-codec -> ngfxe-fw-core`, `ngfxe-fw-kb -> ngfxe-fw-core`, `ngfxe-fw-crypt -> ngfxe-fw-core`, `ngfxe-fw-crypt -> ngfxe-fw-kb`, `ngfxe-fw-write -> ngfxe-fw-mcu`, `ngfxe-emu-bus -> ngfxe-emu-core`, `ngfxe-emu-bus -> ngfxe-emu-state`, `ngfxe-emu-state -> ngfxe-emu-core`, `ngfxe-emu-state -> ngfxe-emu-state-derive`, `ngfxe-dsp-hle-mdi -> ngfxe-dsp`, `ngfxe-mdi -> ngfxe-phonet`, `ngfxe-um -> ngfxe-gsm`, `ngfxe-bts -> ngfxe-gsm`, `ngfxe-bts -> ngfxe-um`, `ngfxe-pc -> ngfxe-bluetooth`, `ngfxe-pc -> ngfxe-phonet`, `ngfxe-pc -> ngfxe-usb`, `ngfxe-vnet -> ngfxe-ipnet`, `ngfxe-ipnet -> ngfxe-transcode`, `ngfxe-parts -> ngfxe-desc`, `ngfxe-emu-session -> ngfxe-emu-script`, `ngfxe-emu-factory -> ngfxe-emu-session`, `ngfxe-app-proto -> ngfxe-app-model`, `ngfxe-app-shell -> ngfxe-app-proto`, `ngfxe-app-shell -> ngfxe-app-model`, `ngfxe-app-shell -> ngfxe-skin`, `ngfxe-app-driver -> ngfxe-app-shell`, `ngfxe-app-driver -> ngfxe-app-proto`, `ngfxe-app-driver -> ngfxe-app-model`, `ngfxe-app-driver -> ngfxe-skin`, `ngfxe-app-driver -> ngfxe-content`, `ngfxe-app-model -> ngfxe-content`, `ngfxe-app-factory -> ngfxe-app-proto`, `ngfxe-app-driver -> ngfxe-app-factory`, `ngfxe-app-files -> ngfxe-app-proto`, `ngfxe-app-driver -> ngfxe-app-files`, `ngfxe-isa-c55x -> ngfxe-c55x-deltas`, `ngfxe-xlat-wasm -> ngfxe-xlat`, `ngfxe-xlat-native -> ngfxe-xlat`, `ngfxe-xlat-c55x -> ngfxe-xlat`, `ngfxe-xlat-arm -> ngfxe-xlat`, `ngfxe-xlat-arm -> ngfxe-xlat-native`, `ngfxe-xlat-c55x -> ngfxe-xlat-native`, `ngfxe-sounds -> ngfxe-digest`, `ngfxe-sounds -> ngfxe-yaml`.

The 4 listed exceptions — dependencies the layer table, the products rule, the leaves' rule or the tools-track rule refuses today, each until the change that removes it (`[layers.exceptions]`; `check-layers` fails on one with no dependency behind it or that no rule needs):

| Edge | Until | Why |
|---|---|---|
| `ngfxe-tests -> ngfxe-cli` | the step table hands a trial the built program, and the library's reader has a home below the programs | the trials run `ngfxe` in process (`ngfxe_cli::main_with`), and read the user's library as `ngfxe factory` does (`ngfxe_cli::library::this_computer`, the one adapter of the host's index to the factory's `Library`): until the gate's step table hands a trial the built program, and that adapter a home below the programs |
| `ngfxe-tests -> ngfxe-fw-cli` | the step table hands a trial the built program | the trials run `ngfxe-fw` in process: until the gate's step table hands a trial the built program |
| `ngfxe-node-tiku -> ngfxe-products-tiku` | the tiku family joins the default bundle | its tests' board, a dev-dependency |
| `ngfxe-app-shell -> ngfxe-fw-facade` | the image platforms as plug-ins | the shell's WD2 reader (its feature wd2 alone, in no default bundle): a die's ROM layout, its drive and the identity its `sw.txt` spells, as the session's WD2 opener reads them; the web's WD2 module links the facade through the session already |

The 5 forbidden reaches — what a crate must never reach, directly or through any chain of dependencies, whatever its layer may (`[layers.forbidden]`; `check-layers` follows the crate's own dependencies of every kind, then their normal and build ones):

| Crate | Never | Why |
|---|---|---|
| `ngfxe-c55x-ref` | `ngfxe-isa-c55x`, `ngfxe-cpu-c55x`, `ngfxe-xlat-c55x` | the Lead3 N-version reference is independent of the product's C55x decoder, core and translator |
| `ngfxe-app-shell` | `ngfxe-assembly`, `ngfxe-emu-machine`, `ngfxe-node-*` | the shell is the app without a machine |
| `ngfxe-catalogue` | `ngfxe-fw-kb` | the catalogue and what it reaches (the descriptors, the parts' literals, the products crates) read no knowledge table |
| `ngfxe-fw-mcu` | `ngfxe-fw-kb` | the image facts the session and the app shell read reach no knowledge table |
| `ngfxe-fw-write` | `ngfxe-fw-kb` | the image writer, over the image facts, reaches no knowledge table |

The 4 crates whose direct users are named — only the crates listed with one may depend on it, by a dependency of any kind, narrower than the layers that may reach it (`[layers.users]`; `check-layers` fails on a dependency from a crate not listed, and on a listed crate with no dependency behind it):

| Crate | Why | Direct user | What it takes |
|---|---|---|---|
| `ngfxe-fw-facade` | the facade: the tools track's operations for the tools' two programs and the emulator's readers of firmware (the factory, the WD2 opener and the shell's WD2 reader, the trials); of the runtime's and the apps' crates, which its layer allows, no other reaches it | `ngfxe-fw-cli` | the tools' command line: every operation (a package's members and its census, dct4, the windows, the PM, the FileManager, the dies, identify) |
|  |  | `ngfxe-fw-studio` | the firmware studio: the request dispatcher, the PM, the dies |
|  |  | `ngfxe-emu-factory` | the die factory: a build's image laid from its installers (the packages, the sets, the dies, the PM, dct4) |
|  |  | `ngfxe-app-shell` | the shell's WD2 reader (`image::wd2`, its feature wd2 alone, in no default bundle): a file headed by a WD2 core's boot block named by its ROM drive's version file, as the session's opener names it |
|  |  | `ngfxe-emu-session` | the WD2 opener (`open::wd2`, its feature wd2 alone, in no default bundle, so a default build's session reaches no tools facade): a WD2 core, an installer's pair or a die read and laid as the factory's bring-up lay lays them, through the tools' WD2 lay and the ROM drive its boot memory map gives |
|  |  | `ngfxe-tests` | the trials: the tools track's chain and the factory's inputs, through the facade (the packages, dct4, the dies, the sets) |
| `ngfxe-fw-media` | a phone's files out of its flash image: the one composition of its stores, so its direct users are the surfaces that list them, and none of them reads a store itself | `ngfxe-app-files` | the apps' policy over a phone's files: the browser's files worker, the desktop's files helper and the command line read them through it |
|  |  | `ngfxe-app-driver` | a trial of its desktop core (a dev-dependency alone): the drives of a die as the app lists and saves them, held to the image |
|  |  | `ngfxe-fw-facade` | the tools' facade: a die's files and stores for the studio and the tools' command line |
|  |  | `ngfxe-fuzz` | the fuzz harness reads hostile images through it |
|  |  | `ngfxe-tests` | the trials: a die's files held to its content pack and to the phone's own listing |
| `ngfxe-host` | the host services touch the host (the host boundary: files, clocks, the console, sound, the camera): their users are named, narrower than the layers that may reach them (the host adapters, the app libraries, the apps, the tools track, the development packages), and their layer's other crates (ngfxe-ws, ngfxe-update) have users of their own | `ngfxe-hostlink` | the host links: a flash image's load, the link's pacing, the RTC's backup cell, a WAV's read, the files' store and their placement |
|  |  | `ngfxe-cli` | the command line: the console, the exit codes, the sounds, the library and the roots, the files and the git-tree refusal, the placement, the clock |
|  |  | `ngfxe-tests` | the trials: the console, the library and the roots, the placement, the PNG encoder, the WAV header, the live camera |
|  |  | `ngfxe-fuzz` | the fuzz harnesses read and write the RTC file through it, and read a camera's picture and the microphone's WAV |
|  |  | `ngfxe-app-driver` | the session driver and its two cores (the web's worker, the desktop's threads): the Pacer, the PNG encoder, the backup cell's text, the live camera, the sounds, the files' store, the placement |
|  |  | `ngfxe-app-shell` | the shell's native layer (the desktop's folders): the backup cell's file, the roots, the portable home, the atomic write, a registry's host by the one authority splitter |
|  |  | `ngfxe-app-files` | the native layer (a batch on a person's disk, the files helper): their own clock, for a file's date and the day |
|  |  | `ngfxe-app-model` | the one civil calendar (`folder::civil` is the host services' clock's), the RTC file's words, a URL's origin by the one authority splitter, the loopback hosts |
|  |  | `ngfxe-bench` | its machine's threads placed as the frontends place theirs (the placement and its variable) |
|  |  | `ngfxe-lab` | the worlds' maker writes a recorded world through the one atomic write; `speed` takes its report's file from the process's environment by the roots' one reading |
|  |  | `ngfxe-images` | the die cache's files go through the one atomic write, with the git-tree refusal; the registry's variable, by the roots' table; a URL's host by the one authority splitter |
|  |  | `ngfxe-images-publish` | a published folder's files through the one atomic write, refused inside a git work tree; the object store's key by the roots' table; a signed request's date, a link's expiry and an index's sequence by the civil calendar |
|  |  | `ngfxe-scenarios` | the scenario tiers' runner: the console, the exit codes, the roots, the git-tree refusal, the calendar of a run's stamp, the microphone word's WAV header, the one atomic write (the last runs' durations) |
|  |  | `ngfxe-fw-host` | the tools' host services over the shared ones: the git-tree refusal, the atomic write, the roots, the portable setting, the exit codes |
|  |  | `ngfxe-testkit` | the trials' data roots and their rule, the dies' root, the library, the git-tree check, the switch that makes a skip a failure, the job quota and the seed: the host's |
|  |  | `xtask` | the environment's roots: the repository, the data roots' table and rule, the cache, the corpus; the portable marker, the built-in sounds' folder and manifest names (its test: a sound answered from beside a binary, with `sounds`), the civil calendar, the one atomic write (the registry's keys) |
|  |  | `ngfxe-gateway` | the hosted relay's log line: the one civil calendar; a loopback origin's hosts |
|  |  | `ngfxe-host-fetch` | the internet port's host side: a URL's authority by the one splitter (the hop's host and port, a site's host, a canned page's key, the address and the host the gateway counts and logs) |
|  |  | `ngfxe-update` | the desktop programs' updates: the portable copy's data folder and marker, the settings' atomic write, the writable folder's probe, a staged file's path, the log's clock |
|  |  | `ngfxe-catalog-facts` | the product catalog's library: its generated files through the one atomic write |
| `ngfxe-net-vocab` | the network's words both the machine and its hosts keep: the machine's side takes them through the framework, a host's through the protocol, each re-exporting them under its own path, so no crate of either side names the vocabulary's crate itself | `ngfxe-emu-core` | the machine's side: the --net options' choices the network takes as they are (`net_options`), the relay's rules and limits (`relay`), a page's bound (`internet`), the push-to-talk link's wire facts (`poc`), the alphabets and parts of a text (`sms`), what a service message holds (`push`), what a cell broadcast holds (`broadcast`) |
|  |  | `ngfxe-emu-proto` | a host's side: the --net options' choices with serde's derives, the saved options' (`options`), the relay's rules and limits and its failures' words (`relay`), a page's bound (`internet`), the push-to-talk link's wire facts (`poc`), the alphabets and parts of a text (`sms`), what a service message holds (`push`), what a cell broadcast holds (`broadcast`), the hosted gateway's routes and wire versions (`gateway`) |

The 0 grants held ahead of a dependency — every other grant of the table has a crate that uses it, the leaf layer `base`'s apart (`[layers.grants]`; `check-layers` fails on a grant nothing uses, and on a row here whose grant has become used; `cargo xtask check-layers --list-grants` prints every grant with its dependencies):

| Grant | Until | Why |
|---|---|---|

The 10 files a source compiles in from outside its own package — data, by `include_str!`, `include_bytes!` or `include!`: a dependency no manifest names (`[layers.includes]`; `check-layers` fails on one that is not listed, on a row nothing needs, and on any module by `#[path]` from another package, which no row can list):

| File | Compiled in by | Why |
|---|---|---|
| `src/firmware-tools/libs/image/ngfxe-fw-mcu/tests/golden/mcu-facts-ref.tsv` | `src/firmware-tools/apps/ngfxe-fw-cli/tests/cli.rs` | the MCU facts' golden, which the tools' command line is held to as the reader is: one file, the reader's |
| `src/firmware-tools/libs/image/ngfxe-fw-write/tests/golden/laid-dies-ref.tsv` | `src/firmware-tools/apps/ngfxe-fw-cli/tests/cli.rs`, `tests/tests/dct4_chain.rs`, `tests/tests/factory.rs` | the laid dies' golden (their digests), which the command line, the chain's trial and the factory's are held to: one file, the writer's |
| `tests/golden/dct4-chain.tsv` | `src/firmware-tools/apps/ngfxe-fw-cli/tests/cli.rs` | the chain's golden, which the tools' command line is held to: one file, the trials' |
| `tests/golden/dct3-nfp.tsv` | `src/firmware-tools/apps/ngfxe-fw-cli/tests/cli.rs` | the DCT-3 containers' golden, which the tools' command line is held to: one file, the trials' |
| `tests/golden/python-defects.md` | `src/firmware-tools/libs/formats/ngfxe-fmt-phoenix/tests/corpus.rs` | the register of the first tools' defects: the trials hold their documented differences to the register's rows |
| `tests/scenarios/builds.toml` | `tools/testkits/ngfxe-trial-builds/src/lib.rs` | each build's menu set, which the build table gives the trials: one file, the scenario tiers' (their runner reads it at run time) |
| `rust-toolchain.toml` | `tools/xtask/src/util/workspace.rs` | the toolchain's pin, read once when xtask is built |
| `src/hosting/apps/ngfxe-gateway/contract.json` | `src/emulator/libs/app/ngfxe-app-factory/src/support.rs`, `src/emulator/libs/app/ngfxe-app-model/src/gateway/health.rs` | the gateway's contract, whose counted models are held to the phones the apps offer, and the app's retry to its refusals' words and wait, in their tests: one file, the gateway's |
| `schemas/ngfxe.files.entry-1.schema.json` | `src/emulator/apps/ngfxe-cli/tests/files.rs`, `src/firmware-tools/libs/facade/ngfxe-fw-media/src/json.rs` | the published schema of a phone's file, which what the command lines print is held to: one file, the schema's |
| `schemas/examples/registry.json` | `src/emulator/libs/app/ngfxe-app-shell/src/native/premade.rs`, `src/emulator/libs/host/ngfxe-images/src/listing.rs`, `src/emulator/libs/host/ngfxe-images-publish/src/publish.rs`, `src/emulator/libs/host/ngfxe-registry/src/tests.rs` | the published example index, which the reader reads whole and the writer writes back byte for byte: one file, the schema's |
<!-- @generated end layers -->

### Kinds: the prefix, its group and its layer

<!-- @generated begin kinds: `cargo xtask gen crates` -->
| Kind | Crates | Group | Default layer | Today | Listed apart |
|---|---|---|---|---|---|
| ISA decoder | `ngfxe-isa-*` | `src/shared/libs/isa/` | `isa` | `isa-arm`, `isa-c55x` | — |
| register map | `ngfxe-regs` | `src/shared/libs/soc/` | `soc-leaf` | `regs` | — |
| core | `ngfxe-cpu-*` | `src/emulator/libs/cpu/` | `cores` | `cpu-arm`, `cpu-c55x` | — |
| translator | `ngfxe-xlat\|ngfxe-xlat-*` | `src/emulator/libs/translator/` | `translator` | `xlat-arm`, `xlat-c55x`, `xlat-native`, `xlat-testkit`, `xlat-wasm`, `xlat-web`, `xlat` | `xlat-web` (group `tools/lab`, layer `dev`): the translator's browser executor run over the recorded worlds in an engine: a harness, never shipped; `xlat-testkit` (group `tools/testkits`, layer `dev`): the translator's test support: the toy guest and its run loop, the compile schedules, the C55x's recorded worlds and their lockstep driver; never shipped |
| IP blocks | `ngfxe-ip-*` | `src/emulator/libs/hardware/` | `models-ip` | `ip-lead3`, `ip-omap`, `ip-tiku`, `ip-upp`, `ip-wd2` | — |
| PMIC | `ngfxe-pmic-*` | `src/emulator/libs/hardware/` | `models-part` | `pmic-uem` | — |
| part model | `ngfxe-part-*` | `src/emulator/libs/hardware/` | `models-part` | `part-audio`, `part-camera`, `part-display`, `part-input`, `part-mem`, `part-power`, `part-rf`, `part-sensor`, `part-sim`, `part-trace`, `part-usb`, `part-wireless` | — |
| DSP boundary, HLE | `ngfxe-dsp\|ngfxe-dsp-*` | `src/emulator/libs/dsp/` | `dsp` | `dsp-hle-mdi`, `dsp` | — |
| node | `ngfxe-node-*` | `src/emulator/libs/nodes/` | `nodes` | `node-omap1`, `node-tiku`, `node-upp`, `node-wd2` | — |
| DSP subsystem | `ngfxe-subsys-*` | `src/emulator/libs/nodes/` | `subsystems` | `subsys-accline`, `subsys-lead3`, `subsys-radio` | — |
| products | `ngfxe-products-*` | `src/emulator/libs/phones/` | `products` | `products-sketches`, `products-tiku`, `products-upp-omap1`, `products-upp`, `products-wd2` | — |
| framework | `ngfxe-emu-core\|ngfxe-emu-bus\|ngfxe-emu-state\|ngfxe-emu-state-derive\|ngfxe-emu-machine\|ngfxe-emu-instruments` | `src/emulator/libs/core/` | — | `emu-bus`, `emu-core`, `emu-instruments`, `emu-machine`, `emu-state-derive`, `emu-state` | — |
| runtime | `ngfxe-emu-*` | `src/emulator/libs/runtime/` | — | `emu-factory`, `emu-proto`, `emu-script`, `emu-session`, `emu-spec`, `emu-testkit` | `emu-testkit` (group `tools/testkits`): the emulator's test support, never shipped |
| tools format | `ngfxe-fmt-*` | `src/firmware-tools/libs/formats/` | `fw-formats` | `fmt-archive`, `fmt-cnt`, `fmt-dp`, `fmt-fat`, `fmt-installer`, `fmt-lffs`, `fmt-phoenix`, `fmt-pm`, `fmt-ppm`, `fmt-symbian` | — |
| tools foundation | `ngfxe-fw-core\|ngfxe-fw-codec\|ngfxe-fw-kb\|ngfxe-fw-crypt` | `src/firmware-tools/libs/foundation/` | `fw-foundation` | `fw-codec`, `fw-core`, `fw-crypt`, `fw-kb` | — |
| tools image | `ngfxe-fw-mcu\|ngfxe-fw-write\|ngfxe-fw-analyze\|ngfxe-fw-census` | `src/firmware-tools/libs/image/` | `fw-*` | `fw-analyze`, `fw-census`, `fw-mcu`, `fw-write` | — |
| tools facade | `ngfxe-fw-facade\|ngfxe-fw-*` | `src/firmware-tools/libs/facade/` | `fw-*` | `fw-cli`, `fw-facade`, `fw-host`, `fw-media`, `fw-proto`, `fw-studio`, `fw-vfs` | `fw-cli` (group `src/firmware-tools/apps`, layer `apps`): the tools' command line: a binary; `fw-studio` (group `src/firmware-tools/apps`, layer `apps`): the firmware studio: its core, its desktop program and its web modules |
| app library | `ngfxe-app-*` | `src/emulator/libs/app/` | `app-lib` | `app-driver`, `app-factory`, `app-files`, `app-model`, `app-proto`, `app-shell` | — |
| web module | `ngfxe-web-*` | `src/emulator/apps/` | `apps` | `web-factory`, `web-files`, `web-pc`, `web-preview`, `web-sounds` | `web-preview` (group `src/shared/apps`): the previews' decoders, for the pages of both products |
<!-- @generated end kinds -->

### The family index

Every family of the product catalog is in the index. Its status is one of these:

- built: its products crate exists;
- designed: its crates are named, written or not, and its products crate does not exist;
- listed: no crate.

<!-- @generated begin families: `cargo xtask gen crates` -->
| Family | Generation | Product types · in scope | Status | Products crate · products | Feature | Node crates | IP · PMIC · part crates | DSP crates | Factory | Web modules | Docs |
|---|---|---|---|---|---|---|---|---|---|---|---|
| `mad` | `dct3` | 40 · 30 | designed | `products-mad` (designed) | — | `node-mad` (designed) | `ip-mad` (designed) | — | — | — | [`src/product-catalog/data/dct3/`](../../src/product-catalog/data/dct3/README.md) |
| `upp` | `dct4` | 180 · 134 | built | `products-upp` · 11 products | `catalogue/upp`, `assembly/upp` | `node-upp` | `ip-lead3`, `ip-upp`, `part-audio`, `part-camera`, `part-display`, `part-input`, `part-mem`, `part-power`, `part-rf`, `part-sensor`, `part-sim`, `part-trace`, `part-wireless`, `pmic-uem` | `dsp`, `dsp-hle-mdi` | `emu-factory` | `ngfxe_web_core`, `ngfxe_web_core_lle` (`dsp-lle`), `ngfxe_web_factory`, `ngfxe_web_factory_lle` (`dsp-lle`), `ngfxe_web_machine_tiku` (`tiku,dsp-lle`), `ngfxe_web_factory_tiku` (`tiku,dsp-lle`), `ngfxe_web_machine_wd2` (`wd2,dsp-lle`), `ngfxe_web_factory_wd2` (`wd2,dsp-lle`), `ngfxe_web_machine_upp_omap1` (`upp-omap1,dsp-lle`), `ngfxe_web_factory_upp_omap1` (`upp-omap1,dsp-lle`) | [`docs/architecture/families/upp.md`](../../docs/architecture/families/upp.md), [`src/product-catalog/data/dct4/family-upp.md`](../../src/product-catalog/data/dct4/family-upp.md) |
| `wd2` | `dct4` | 14 · 13 | built | `products-wd2` · 2 products | `catalogue/hosted-images`, `catalogue/wd2`, `assembly/wd2` | `node-wd2` | `ip-lead3`, `ip-tiku`, `ip-upp`, `ip-wd2`, `part-audio`, `part-camera`, `part-display`, `part-mem`, `part-power`, `part-rf`, `part-sim`, `part-trace`, `part-usb`, `part-wireless`, `pmic-uem` | — | `emu-factory` | `ngfxe_web_core`, `ngfxe_web_core_lle` (`dsp-lle`), `ngfxe_web_factory`, `ngfxe_web_factory_lle` (`dsp-lle`), `ngfxe_web_machine_tiku` (`tiku,dsp-lle`), `ngfxe_web_factory_tiku` (`tiku,dsp-lle`), `ngfxe_web_machine_wd2` (`wd2,dsp-lle`), `ngfxe_web_factory_wd2` (`wd2,dsp-lle`), `ngfxe_web_machine_upp_omap1` (`upp-omap1,dsp-lle`), `ngfxe_web_factory_upp_omap1` (`upp-omap1,dsp-lle`) | [`docs/architecture/families/wd2.md`](../../docs/architecture/families/wd2.md), [`src/product-catalog/data/dct4/`](../../src/product-catalog/data/dct4/README.md) |
| `tiku` | `dct4` | 28 · 19 | built | `products-tiku` · 1 product | `catalogue/hosted-images`, `catalogue/tiku`, `assembly/tiku` | `node-tiku` | `ip-lead3`, `ip-omap`, `ip-tiku`, `ip-upp`, `ip-wd2`, `part-audio`, `part-camera`, `part-display`, `part-mem`, `part-power`, `part-rf`, `part-sim`, `part-trace`, `part-usb`, `part-wireless`, `pmic-uem` | — | `emu-factory` | `ngfxe_web_core`, `ngfxe_web_core_lle` (`dsp-lle`), `ngfxe_web_factory`, `ngfxe_web_factory_lle` (`dsp-lle`), `ngfxe_web_machine_tiku` (`tiku,dsp-lle`), `ngfxe_web_factory_tiku` (`tiku,dsp-lle`), `ngfxe_web_machine_wd2` (`wd2,dsp-lle`), `ngfxe_web_factory_wd2` (`wd2,dsp-lle`), `ngfxe_web_machine_upp_omap1` (`upp-omap1,dsp-lle`), `ngfxe_web_factory_upp_omap1` (`upp-omap1,dsp-lle`) | [`docs/architecture/families/tiku.md`](../../docs/architecture/families/tiku.md), [`src/product-catalog/data/dct4/family-tiku.md`](../../src/product-catalog/data/dct4/family-tiku.md) |
| `rap` | `bb5` | 199 · 199 | designed | `products-rap` (designed) | — | `node-rap` (designed) | `ip-rap` (designed), `ip-primecell` (designed) | — | — | — | [`src/product-catalog/data/bb5/`](../../src/product-catalog/data/bb5/README.md) |
| `juno` | `bb5` | 5 · 0 | listed: no crate | — | — | — | — | — | — | — | [`src/product-catalog/data/bb5/`](../../src/product-catalog/data/bb5/README.md) |
| `sketches` | — | — | not a family of the catalog | `products-sketches` · 6 products | — | — | — | — | — | — | — |
| `upp-omap1` | — | — | not a family of the catalog | `products-upp-omap1` · 2 products | `catalogue/hosted-images`, `catalogue/upp-omap1`, `assembly/upp-omap1` | `links`, `node-omap1`, `node-upp` | `ip-lead3`, `ip-omap`, `ip-tiku`, `ip-upp`, `part-audio`, `part-camera`, `part-display`, `part-input`, `part-mem`, `part-power`, `part-rf`, `part-sensor`, `part-sim`, `part-trace`, `part-usb`, `part-wireless`, `pmic-uem` | `dsp`, `dsp-hle-mdi` | `emu-factory` | `ngfxe_web_core`, `ngfxe_web_core_lle` (`dsp-lle`), `ngfxe_web_factory`, `ngfxe_web_factory_lle` (`dsp-lle`), `ngfxe_web_machine_tiku` (`tiku,dsp-lle`), `ngfxe_web_factory_tiku` (`tiku,dsp-lle`), `ngfxe_web_machine_wd2` (`wd2,dsp-lle`), `ngfxe_web_factory_wd2` (`wd2,dsp-lle`), `ngfxe_web_machine_upp_omap1` (`upp-omap1,dsp-lle`), `ngfxe_web_factory_upp_omap1` (`upp-omap1,dsp-lle`) | — |
<!-- @generated end families -->

## The crates by group

Every crate, with its layer and class, its lines of Rust, its purpose, what it depends on and, for a large crate, its
main modules.

The classes:

- `ns`: `no_std`;
- `std-h`: std, no host access;
- `host`;
- `app`: a binary;
- `pm`: a proc-macro;
- `dev`: never shipped.

<!-- @generated begin crates: `cargo xtask gen crates` -->
### `src/emulator/apps/` — 7 crates, layer `apps`

The emulator's programs: the command line (`ngfxe`), the desktop app, the browser's modules for the virtual PC, the firmware builds and the sounds; beside them the web app (`ngfxe-app-ui/`, npm `@ngfxe/app-ui`).

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-android`](../../src/emulator/apps/ngfxe-android/) | `apps` · app | 1.6k | The Android app's library: the core compiled natively, in the process of the app, for the page the app shows | app-driver, update; (dev) app-proto, testkit | — |
| [`ngfxe-cli`](../../src/emulator/apps/ngfxe-cli/) | `apps` · app | 11.9k | The ngfxe command line: run, identify, files, board, factory, library, images, scenario, snapshot, trace, fbus, irda, skin, bridge | app-files, app-model, app-proto, app-shell, args, bytes, catalogue, desc, digest, emu-factory, emu-instruments, emu-proto, emu-session, fw-write, host, host-fetch, hostlink, images, images-publish, media, pc-tcp, scenarios, signing, site-policy, skin; (dev) testkit | `run` 4.5k, `factory` 3.0k |
| [`ngfxe-desktop`](../../src/emulator/apps/ngfxe-desktop/) | `apps` · app | 2.0k | The desktop app: the web app's React UI in the system's web view (Tauri 2) over the core compiled natively | app-driver, bytes, digest, update; (dev) app-proto, testkit; (build) skin | — |
| [`ngfxe-web-factory`](../../src/emulator/apps/ngfxe-web-factory/) | `apps` · app | 282 | The browser's factory: a person's firmware files identified and built into a flash image, in a separate wasm module | app-factory, emu-factory, emu-session; (dev) testkit | — |
| [`ngfxe-web-files`](../../src/emulator/apps/ngfxe-web-files/) | `apps` · app | 273 | The browser's files module: a phone's own files listed, read and zipped in a wasm module and worker of its own | app-files, app-proto | — |
| [`ngfxe-web-pc`](../../src/emulator/apps/ngfxe-web-pc/) | `apps` · app | 445 | The browser's virtual PC: the install flow and the PC's engines as a wasm module of its own, beside the web core's | app-model | — |
| [`ngfxe-web-sounds`](../../src/emulator/apps/ngfxe-web-sounds/) | `apps` · app | 75 | The browser's sounds module: the built-in sounds' Opus decoder in a separate wasm module, loaded on a phone's first sound | sounds | — |

### `src/emulator/libs/app/` — 8 crates, layer `app-lib`

The apps' libraries: the protocol, the host-free model, the shell, the session driver, the factory's answers, the skins and the install plans; beside them the core's TypeScript side (`ngfxe-core/`, npm `@ngfxe/core`).

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-app-driver`](../../src/emulator/libs/app/ngfxe-app-driver/) | `app-lib` · app | 37.9k | The emulator app with its machine: the session driver, and the web worker's and the desktop's cores over the shell | app-factory (opt.), app-files (opt.), app-model, app-proto, app-shell, card, content (opt.), digest, emu-factory (opt.), emu-proto, emu-session, host, host-fetch (opt.), hostlink, skin, sounds; (dev) bytes, emu-testkit, fw-media, media, testkit | `native` 11.9k, `web` 11.0k, `driver` 9.4k |
| [`ngfxe-app-factory`](../../src/emulator/libs/app/ngfxe-app-factory/) | `app-lib` · std-h | 249 | The factory's answers in the app's protocol for both hosts: a file identified, the variants offered, the factory's table | app-proto, emu-factory; (dev) catalogue | — |
| [`ngfxe-app-files`](../../src/emulator/libs/app/ngfxe-app-files/) | `app-lib` · std-h | 5.3k | A phone's own files for the apps: their kinds, when a running phone's file can be taken, saves and Export all content | app-proto, card, digest, fw-media, host (opt.), media, media-image (opt.), phonet, zip; (dev) testkit | `native` 1.3k, `reader` 1.1k, `batch` 754, `card` 565 |
| [`ngfxe-app-model`](../../src/emulator/libs/app/ngfxe-app-model/) | `app-lib` · std-h | 21.1k | The emulator apps' host-free model: options, configuration, store layout, key map, commands, install flow and flags | bytes, catalogue (opt.), content (opt.), desc (opt.), digest, emu-proto, host, media, pc (opt.), phonet (opt.), signing, site-policy, syncml (opt.), zip (opt.) | `content` 5.7k |
| [`ngfxe-app-proto`](../../src/emulator/libs/app/ngfxe-app-proto/) | `app-lib` · std-h | 13.4k | The emulator apps' page-to-core protocol: commands, events, the library, the phone's face, and its TypeScript | app-model, emu-proto, media; (dev) testkit | `protocol` 8.9k, `typescript` 1.6k |
| [`ngfxe-app-shell`](../../src/emulator/libs/app/ngfxe-app-shell/) | `app-lib` · std-h | 20.9k | The emulator app without a machine: kept phones and images, identification, library cards, launch plans, skins, storage | app-model, app-proto, bytes, card, catalogue, desc, digest, emu-proto, fw-facade (opt.), fw-mcu, fw-write, host (opt.), images (opt.), signing (opt.), skin, zip; (dev) testkit | `native` 4.7k, `web` 2.9k, `skinedit` 2.5k |
| [`ngfxe-content`](../../src/emulator/libs/app/ngfxe-content/) | `app-lib` · ns | 5.0k | Content for the phone: kinds sniffed from bytes, bounded parsers, the match with a build's content caps, install plans | bytes, desc, digest (opt.), media, pc, phonet, zip | `install` 1.2k, `plan` 1.1k, `fixture` 938, `drive` 546 |
| [`ngfxe-skin`](../../src/emulator/libs/app/ngfxe-skin/) | `app-lib` · std-h | 19.4k | Phone skins: the ngfxe.skin/5 format and checks, outlines, hit-testing, the .ngfxe-skin zip, and the package-making tools | bytes, digest, zip; (dev) testkit | `v5` 8.6k, `fit` 3.9k, `ring` 2.0k, `convert` 2.0k |

### `src/emulator/libs/core/` — 6 crates, layers `emu-framework`, `instruments`, `machine`

The emulation framework (time, the bus, state, the node and processor traits), the machine and the instruments.

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-emu-bus`](../../src/emulator/libs/core/ngfxe-emu-bus/) | `emu-framework` · ns | 3.5k | Stores, per-master views in each master's byte order, page tables, the Device trait, register tables, faults, write watches | emu-core; (dev) device-bench, emu-state | — |
| [`ngfxe-emu-core`](../../src/emulator/libs/core/ngfxe-emu-core/) | `emu-framework` · ns | 8.5k | Emulation core types: master time, clocks, the event queue, effects, agents, node and processor traits, seams, the pin kit | bytes, card, digest, net-vocab | `surface` 1.6k, `pins` 863 |
| [`ngfxe-emu-instruments`](../../src/emulator/libs/core/ngfxe-emu-instruments/) | `instruments` · ns | 5.3k | Observers: the poll detector, landmarks, probes, boot-guard folds, DR4T traces, the coverage table | bytes, digest, emu-bus, emu-core; (dev) emu-state | `probe` 1.1k, `polldet` 854, `trace` 730, `coverage` 567, `panic` 560 |
| [`ngfxe-emu-machine`](../../src/emulator/libs/core/ngfxe-emu-machine/) | `machine` · ns | 3.5k | The generic machine: its nodes, the step that runs a phone, the horizon, sync points and snapshots | emu-core, emu-state; (dev) digest, emu-testkit | — |
| [`ngfxe-emu-state`](../../src/emulator/libs/core/ngfxe-emu-state/) | `emu-framework` · ns | 3.2k | Machine state: the visitors, the section registry, the D4SN snapshot file, the rewind ring, and #[derive(Visit)] | bytes, digest, emu-core, emu-state-derive; (dev) device-bench | — |
| [`ngfxe-emu-state-derive`](../../src/emulator/libs/core/ngfxe-emu-state-derive/) | `emu-framework` · pm | 341 | #[derive(Visit)] with a mandatory classification attribute on every field | — | — |

### `src/emulator/libs/cpu/` — 2 crates, layer `cores`

The instruction-set cores: the ARM cores (mGBA's ARM7TDMI, the ARMv4T core of the TI925T) and the Lead3.

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-cpu-arm`](../../src/emulator/libs/cpu/ngfxe-cpu-arm/) | `cores` · ns | 17.2k | ARM interpreters: mGBA's ARM7TDMI, its quirks and trace hooks; the ARMv4T architecture core, the TI925T's MMU and CP15 | bytes, digest, emu-core, emu-state, isa-arm; (dev) testkit | `mgba` 7.9k, `arch` 3.6k, `mmu` 2.9k |
| [`ngfxe-cpu-c55x`](../../src/emulator/libs/cpu/ngfxe-cpu-c55x/) | `cores` · ns | 23.9k | The Lead3 (TI C55x) core: the three units, the address engine in both page models, interrupts, repeats, cost and cache models | bytes, c55x-deltas, emu-core, emu-state, isa-c55x; (dev) c55x-kit, c55x-ref, testkit | `unit` 13.0k, `exec` 2.7k |

### `src/emulator/libs/dsp/` — 3 crates, layers `dsp`, `wire`

The DSP behind the MCU↔DSP mailbox: the MDI boundary, the mailbox's codec, the HLE stand-in.

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-dsp`](../../src/emulator/libs/dsp/ngfxe-dsp/) | `dsp` · ns | 1.8k | The MDI boundary of the UPP's MCU-DSP mailbox: the mailbox model's contract and ports, Null, Replay and Shadow's comparator | bytes, emu-core, emu-state, mdi, um; (dev) device-bench | — |
| [`ngfxe-dsp-hle-mdi`](../../src/emulator/libs/dsp/ngfxe-dsp-hle-mdi/) | `dsp` · ns | 12.5k | The HLE: a fast stand-in for the DSP at the MDI mailbox, with GSM layer 1, tones, MIDI, speech and the audio chain | digest, dsp, emu-core, emu-state, gsm, mdi, um; (dev) device-bench | `synth` 4.1k, `hle` 3.0k, `audio` 1.8k, `speech` 1.3k, `evidence` 1.3k |
| [`ngfxe-mdi`](../../src/emulator/libs/dsp/ngfxe-mdi/) | `wire` · ns | 1.6k | The MDI mailbox's codec and the DSP programs' message vocabulary: geometry, rings and records, the transcript and its tap | bytes, phonet | — |

### `src/emulator/libs/hardware/` — 18 crates, layers `models-ip`, `models-part`

Hardware models: the UPP's IP blocks, the Lead3 megacell's peripherals, the PDA generation's and TIKU's blocks, the UEM power chip and the board's parts.

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-ip-lead3`](../../src/emulator/libs/hardware/ngfxe-ip-lead3/) | `models-ip` · ns | 1.5k | The Lead3 megacell's own peripherals: the RHEA bridge, private I/O pages, DMA, API control words, timer and serial port | emu-bus, emu-core, emu-state; (dev) device-bench | — |
| [`ngfxe-ip-omap`](../../src/emulator/libs/hardware/ngfxe-ip-omap/) | `models-ip` · ns | 12.1k | TI's OMAP blocks on the phones' dies, a module per block under the line that introduced it | digest, emu-bus, emu-core, emu-state, usb; (dev) device-bench | `omap1` 10.4k, `w2fc` 1.6k |
| [`ngfxe-ip-tiku`](../../src/emulator/libs/hardware/ngfxe-ip-tiku/) | `models-ip` · ns | 1.9k | TIKU's own blocks: the memory controller, the pad functions, the GPRS cipher, the block beside the 2G body, the A-DSP's transfer block and its hardware extensions for image and video | emu-bus, emu-core, emu-state; (dev) device-bench | — |
| [`ngfxe-ip-upp`](../../src/emulator/libs/hardware/ngfxe-ip-upp/) | `models-ip` · ns | 18.9k | The UPP's IP blocks and TIKU's revisions of them, one module per block, with their shared LLE and clock helpers | emu-bus, emu-core, emu-state, mdi; (dev) device-bench, digest | `ctsi` 4.3k, `uif` 2.5k |
| [`ngfxe-ip-wd2`](../../src/emulator/libs/hardware/ngfxe-ip-wd2/) | `models-ip` · ns | 3.5k | Nokia's PDA-generation blocks, first met on WD2 and on TIKU's die: a module per block it models | emu-bus, emu-core, emu-state; (dev) device-bench | — |
| [`ngfxe-part-audio`](../../src/emulator/libs/hardware/ngfxe-part-audio/) | `models-part` · ns | 2.8k | The guest-time audio mixer and the PCM source and microphone ports | emu-core, emu-state; (dev) device-bench | — |
| [`ngfxe-part-camera`](../../src/emulator/libs/hardware/ngfxe-part-camera/) | `models-part` · ns | 2.8k | The camera accelerator at its host protocol, sensors and scenes, the byte-exact JPEG encoder | emu-core, emu-state, jpeg; (dev) device-bench, digest | — |
| [`ngfxe-part-display`](../../src/emulator/libs/hardware/ngfxe-part-display/) | `models-part` · ns | 3.8k | LCD controllers and panels: command sets, panel RAM, the glass and its RGB888 rendering | digest, emu-core, emu-state; (dev) device-bench | — |
| [`ngfxe-part-input`](../../src/emulator/libs/hardware/ngfxe-part-input/) | `models-part` · ns | 2.9k | Input parts: a functional cover as a peer on its contacts' bus; an identified accessory on the Pop-Port's accessory line; a keyboard behind a controller of its own; the controller of a touch screen | digest, emu-core, emu-state, phonet | — |
| [`ngfxe-part-mem`](../../src/emulator/libs/hardware/ngfxe-part-mem/) | `models-part` · ns | 5.6k | Memories: the NOR flash die on the bus (CFI, AMD and Intel command sets, timing, banks), the SDRAM, NAND behind an adapter or a DiskOnChip's controller, a memory card | bytes, card, digest, emu-bus, emu-core, emu-state; (dev) device-bench | `nor` 2.9k, `docg3` 1.4k, `mmc` 647, `nand` 565 |
| [`ngfxe-part-power`](../../src/emulator/libs/hardware/ngfxe-part-power/) | `models-part` · ns | 1.2k | The battery cell and the charger scenario; the battery-current gauge | emu-core, emu-state; (dev) device-bench | — |
| [`ngfxe-part-rf`](../../src/emulator/libs/hardware/ngfxe-part-rf/) | `models-part` · ns | 1.9k | The RF die on the UPP's RF control bus: the transceiver's registers as the DSP's own code programs them through the SCU | emu-core, emu-state | — |
| [`ngfxe-part-sensor`](../../src/emulator/libs/hardware/ngfxe-part-sensor/) | `models-part` · ns | 533 | Sensor parts: a compass's converter on the power chip's control bus, a thermometer on its converter | emu-core, emu-state | — |
| [`ngfxe-part-sim`](../../src/emulator/libs/hardware/ngfxe-part-sim/) | `models-part` · ns | 2.3k | The ISO 7816 card seam and the built-in GSM 11.11 test card | card, emu-core, emu-state; (dev) device-bench | — |
| [`ngfxe-part-trace`](../../src/emulator/libs/hardware/ngfxe-part-trace/) | `models-part` · ns | 742 | The firmware's trace window on a board chip select: the OSMO sink, its geometry and tick from the node's wiring | bytes, emu-bus, emu-core, emu-state; (dev) device-bench | — |
| [`ngfxe-part-usb`](../../src/emulator/libs/hardware/ngfxe-part-usb/) | `models-part` · ns | 1.7k | USB parts: a device controller on a phone's flash bus, and the PC's port at the cable's other end | emu-core, emu-state, usb | — |
| [`ngfxe-part-wireless`](../../src/emulator/libs/hardware/ngfxe-part-wireless/) | `models-part` · ns | 5.3k | The radios beside the cellular one: an FM tuner on pins and the stations it hears, an IrDA transceiver, three Bluetooth modules and the controller behind them, and a wireless network's controller | bluetooth, digest, emu-bus, emu-core, emu-state, sounds; (dev) device-bench, pc | `controller` 1.7k, `tnetw` 1.1k, `bluecore2` 831 |
| [`ngfxe-pmic-uem`](../../src/emulator/libs/hardware/ngfxe-pmic-uem/) | `models-part` · ns | 4.4k | The UEM companion (UEMK_EDGE, UEMEK, UEMCLite): interrupts, RTC, power key and sequence, watchdog, charger, ADC, SIM supply, audio out | emu-bus, emu-core, emu-state; (dev) device-bench | `uem` 2.1k, `level` 522 |

### `src/emulator/libs/host/` — 8 crates, layer `host-adapters`

Host adapters: options as arguments, host links, the PC on a socket, the registry's images, the internet port's fetches, the scenario runner.

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-args`](../../src/emulator/libs/host/ngfxe-args/) | `host-adapters` · host | 1.9k | The session options as command-line arguments: ngfxe run's | bytes, emu-proto, emu-spec; (dev) testkit | — |
| [`ngfxe-host-fetch`](../../src/emulator/libs/host/ngfxe-host-fetch/) | `host-adapters` · host | 3.0k | The internet port's host side: pages fetched over modern TLS for the emulated gateway, the hosted policy, and the relay | emu-proto, host, http; (dev) testkit | — |
| [`ngfxe-hostlink`](../../src/emulator/libs/host/ngfxe-hostlink/) | `host-adapters` · host | 6.3k | The phone's cable and air to host tools: TCP and WebSocket endpoints, the bridge, link logs, the virtual PC, a frontend loop | bluetooth, digest, emu-proto, emu-session, host, pc (opt.), phonet, site-policy, ws | `far` 798, `bridge` 752 |
| [`ngfxe-images`](../../src/emulator/libs/host/ngfxe-images/) | `host-adapters` · host | 4.9k | Pre-built dies: the ngfxe.images/1 manifest, gzip and SHA-256 checks, the offer's model, fetching into the die cache | bytes, digest, emu-proto, host, http, registry, signing; (dev) testkit | `manifest` 1.1k, `store` 886, `listing` 877, `offer` 576 |
| [`ngfxe-images-publish`](../../src/emulator/libs/host/ngfxe-images-publish/) | `host-adapters` · host | 2.2k | Pre-built dies published: a folder ready to upload, and an S3 object store with presigned links; ngfxe-images' publisher side | bytes, digest, host, images, registry; (dev) signing, testkit | — |
| [`ngfxe-pc-tcp`](../../src/emulator/libs/host/ngfxe-pc-tcp/) | `host-adapters` · host | 682 | A socket shell over ngfxe-pc's engines: the PC on a TCP connection with the wall clock, for --fbus-tcp and --ir-tcp | pc | — |
| [`ngfxe-registry`](../../src/emulator/libs/host/ngfxe-registry/) | `host-adapters` · std-h | 1.5k | A registry's index (ngfxe.registry/1): entries read strictly, parts checked by SHA-256, deterministic writes, signatures | digest, signing | — |
| [`ngfxe-scenarios`](../../src/emulator/libs/host/ngfxe-scenarios/) | `host-adapters` · host | 7.3k | The scenario tiers: a build, a scripted user and checkpoints, each run judged against its golden screen hashes | catalogue, desc, digest, emu-proto, emu-spec, host | `defs` 1.2k, `job` 1.1k, `shards` 743 |

### `src/emulator/libs/network/` — 8 crates, layers `base`, `radio`, `world`

The network a phone camps on: GSM's codecs, the radio boundary (Um), the virtual operator and its IP network, and the network's words its hosts keep too.

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-bts`](../../src/emulator/libs/network/ngfxe-bts/) | `radio` · ns | 2.6k | LLE mode's burst front end: a BTS scheduler coding every channel onto bursts and decoding the phone's, over a seeded air | digest, emu-core, emu-state, gsm, sounds, um; (dev) testkit | — |
| [`ngfxe-gsm`](../../src/emulator/libs/network/ngfxe-gsm/) | `radio` · ns | 6.6k | Pure 3GPP codecs: IEs, CSN.1, LAPDm, RR/MM/CC/SMS/GMM/SM, LLC, SNDCP, RLC/MAC, TDMA, 45.003 channel coding, 45.002 bursts | emu-core, emu-state; (dev) testkit | `coding` 3.0k, `lapdm` 660 |
| [`ngfxe-ipnet`](../../src/emulator/libs/network/ngfxe-ipnet/) | `world` · ns | 18.4k | The operator's IP network behind the GGSN: IPv4, UDP, TCP, DNS, the WAP and HTTP gateway, the MMSC, push-to-talk, the relay | emu-core, emu-state, media, syncml, tcpip, transcode | `mail` 3.1k, `poc` 2.1k |
| [`ngfxe-net-vocab`](../../src/emulator/libs/network/ngfxe-net-vocab/) | `base` · ns | 1.9k | Network words the machine and its hosts share: --net choices, relay rules, internet and push-to-talk limits, routes, bands, the parts of a text, what a service message, a cell broadcast and a special text hold | — | — |
| [`ngfxe-tcpip`](../../src/emulator/libs/network/ngfxe-tcpip/) | `base` · ns | 1.8k | IPv4, ICMP echo, UDP, a TCP whose state is plain data, and DNS messages | — | — |
| [`ngfxe-transcode`](../../src/emulator/libs/network/ngfxe-transcode/) | `world` · ns | 6.0k | The operator's gateway's content rules: what a 2003 phone's browser gets from today's web | bytes, digest, jpeg, media-image | `image` 1.8k, `build` 972 |
| [`ngfxe-um`](../../src/emulator/libs/network/ngfxe-um/) | `radio` · ns | 1.9k | The radio boundary: AirL2; below it AirBurst, the samples' format (IqFormat, Iq), the GMSK burst modem and the level model | digest, emu-core, gsm; (dev) testkit | — |
| [`ngfxe-vnet`](../../src/emulator/libs/network/ngfxe-vnet/) | `world` · ns | 13.0k | The virtual GSM network: cell, BSC/MSC, SMSC, call control, GPRS, the host script API | bts, bytes, digest, emu-core, emu-state, gsm, ipnet, media, sounds, um; (dev) device-bench, testkit | `gprs` 2.7k, `ota` 2.5k, `bss` 1.5k |

### `src/emulator/libs/nodes/` — 9 crates, layers `assembly`, `nodes`, `subsystems`

The SoC compositions (one node crate per SoC), the Lead3 DSP subsystem they compose and the assembly that turns a board into a machine.

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-assembly`](../../src/emulator/libs/nodes/ngfxe-assembly/) | `assembly` · ns | 4.2k | Builds a machine from a resolved board: node instances, parts at their attachment points, links | bytes, card, catalogue, cpu-arm, desc, digest, emu-bus, emu-core, emu-instruments, emu-machine, emu-state, links (opt.), mdi, node-omap1 (opt.), node-tiku (opt.), node-upp (opt.), node-wd2 (opt.), part-camera, part-display, part-mem, part-sim (opt.), pmic-uem (opt.), vnet; (dev) cpu-c55x, emu-testkit | `build` 935, `assemble` 732, `surface` 457 |
| [`ngfxe-links`](../../src/emulator/libs/nodes/ngfxe-links/) | `nodes` · ns | 722 | The links between the nodes of a machine, by mechanism: a UART's characters and flow-control lines, a net's levels, a PCM link's words, what an analogue line carries | emu-core; (dev) emu-state | — |
| [`ngfxe-node-omap1`](../../src/emulator/libs/nodes/ngfxe-node-omap1/) | `nodes` · ns | 19.5k | The OMAP1 node: the composition of TI's application processors, being brought up | bytes, card, cpu-arm, cpu-c55x, desc, digest, emu-bus, emu-core, emu-instruments, emu-state, ip-omap, ip-tiku, isa-c55x, part-audio, part-camera, part-display, part-input, part-mem, part-usb, part-wireless, subsys-lead3, xlat (opt.), xlat-arm (opt.), xlat-c55x (opt.), xlat-native (opt.), xlat-wasm (opt.); (dev) parts, usb | `mpu_xlat` 2.5k |
| [`ngfxe-node-tiku`](../../src/emulator/libs/nodes/ngfxe-node-tiku/) | `nodes` · ns | 25.5k | The TIKU node: the TIKU line's SoC composition | bts, card, cpu-arm, cpu-c55x, desc, emu-bus, emu-core, emu-instruments, emu-state, gsm, ip-lead3, ip-omap, ip-tiku, ip-upp, ip-wd2, part-audio, part-camera, part-display, part-mem, part-power, part-rf, part-sim, part-trace, part-usb, part-wireless, pmic-uem, sounds, subsys-accline, subsys-lead3, subsys-radio, um, usb, xlat (opt.), xlat-arm (opt.), xlat-c55x (opt.), xlat-native (opt.), xlat-wasm (opt.); (dev) bluetooth, isa-c55x, products-tiku | — |
| [`ngfxe-node-upp`](../../src/emulator/libs/nodes/ngfxe-node-upp/) | `nodes` · ns | 25.3k | The UPP node: SoC blocks, companion and attached parts composed statically; nets, power, reset, boot ROM | bts, cpu-arm, cpu-c55x, desc, digest, dsp, dsp-hle-mdi, emu-bus, emu-core, emu-instruments, emu-state, gsm, ip-lead3, ip-upp, isa-arm, mdi, part-audio, part-camera, part-display, part-input, part-mem, part-power, part-rf, part-sensor, part-sim, part-trace, part-wireless, pmic-uem, regs, sounds, subsys-accline, subsys-lead3, subsys-radio, um, xlat (opt.), xlat-arm (opt.), xlat-c55x (opt.), xlat-native (opt.), xlat-wasm (opt.); (dev) catalogue, device-bench, isa-c55x | `lle` 2.8k |
| [`ngfxe-node-wd2`](../../src/emulator/libs/nodes/ngfxe-node-wd2/) | `nodes` · ns | 23.8k | The WD2 node: the UPP_WD2 line's SoC composition | bts, card, cpu-arm, cpu-c55x, desc, emu-bus, emu-core, emu-instruments, emu-state, ip-lead3, ip-tiku, ip-upp, ip-wd2, mdi, part-audio, part-camera, part-display, part-mem, part-power, part-rf, part-sim, part-trace, part-usb, part-wireless, parts, pmic-uem, sounds, subsys-lead3, subsys-radio, xlat (opt.), xlat-arm (opt.), xlat-c55x (opt.), xlat-native (opt.), xlat-wasm (opt.); (dev) bluetooth, gsm, isa-c55x, regs, um | `node` 3.2k |
| [`ngfxe-subsys-accline`](../../src/emulator/libs/nodes/ngfxe-subsys-accline/) | `subsystems` · ns | 443 | The Pop-Port's accessory line as nodes compose it: the engine behind it, the accessory on it and its supply's switch | emu-core, emu-state, ip-upp, part-input, pmic-uem | — |
| [`ngfxe-subsys-lead3`](../../src/emulator/libs/nodes/ngfxe-subsys-lead3/) | `subsystems` · ns | 8.9k | The Lead3 DSP subsystem as nodes compose it: each DSP an agent on the node's fabric, its shared stores and bank windows | bts, cpu-c55x, emu-bus, emu-core, emu-state, ip-lead3, part-audio, um; (dev) isa-c55x | `beside` 2.0k, `instance` 1.2k |
| [`ngfxe-subsys-radio`](../../src/emulator/libs/nodes/ngfxe-subsys-radio/) | `subsystems` · ns | 547 | The radio's join as nodes compose it: the modem front end's windows and sequencers to the board's RF die, the noise floor and the cell's air | bts, emu-core, emu-state, gsm, ip-upp, part-rf, subsys-lead3, um | — |

### `src/emulator/libs/phones/` — 8 crates, layers `catalogue`, `descriptors`, `products`

The phones as data: the descriptor vocabulary, the parts, the `upp`, `tiku`, `wd2` and `upp-omap1` families' products (all but `upp` behind their features), the sketches, the catalogue and the resolver.

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-catalogue`](../../src/emulator/libs/phones/ngfxe-catalogue/) | `catalogue` · ns | 6.7k | The catalogue of the enabled families, the only way to their products, and the resolver from an image to a legal board | desc, digest, products-tiku (opt.), products-upp (opt.), products-upp-omap1 (opt.), products-wd2 (opt.); (dev) parts, products-sketches, testkit | `support` 1.3k, `face` 862 |
| [`ngfxe-desc`](../../src/emulator/libs/phones/ngfxe-desc/) | `descriptors` · ns | 9.4k | Descriptor types: facts with evidence, silicon, parts, nodes, links, boards, products, pairings, builds, variants, legality | digest, emu-core | `soc` 1.3k, `part` 1.2k, `silicon` 1.1k |
| [`ngfxe-parts`](../../src/emulator/libs/phones/ngfxe-parts/) | `descriptors` · ns | 6.3k | The part catalogue: dies, companions, memories, panels, cameras and the other parts boards fit — never products | desc | `sketches` 1.8k, `upp` 885, `nor` 784 |
| [`ngfxe-products-sketches`](../../src/emulator/libs/phones/ngfxe-products-sketches/) | `products` · ns | 2.6k | The sketches: boards of families no crate models, written from the product catalog to test the descriptors, never registered | desc, parts | — |
| [`ngfxe-products-tiku`](../../src/emulator/libs/phones/ngfxe-products-tiku/) | `products` · ns | 2.1k | The tiku family's products, one folder each, with their boards, builds and the family's capabilities | desc, parts | — |
| [`ngfxe-products-upp`](../../src/emulator/libs/phones/ngfxe-products-upp/) | `products` · ns | 9.8k | The upp family's products, one module each, with their boards, firmware pairings, builds and variants, and legality | desc, parts | `products` 7.3k, `shared` 2.3k |
| [`ngfxe-products-upp-omap1`](../../src/emulator/libs/phones/ngfxe-products-upp-omap1/) | `products` · ns | 5.2k | The upp-omap1 family's products, one folder each, with their two-node boards and the family's capabilities | desc, parts | `products` 4.5k |
| [`ngfxe-products-wd2`](../../src/emulator/libs/phones/ngfxe-products-wd2/) | `products` · ns | 3.7k | The wd2 family's products, one folder each, with their boards, builds and the family's capabilities | desc, parts | — |

### `src/emulator/libs/runtime/` — 5 crates, layers `proto`, `runtime`, `spec`

The runtime: the session protocol, options, scripts, the session and the factory.

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-emu-factory`](../../src/emulator/libs/runtime/ngfxe-emu-factory/) | `runtime` · std-h | 17.4k | The die factory: recipes from the catalogue, the build procedures, content extraction, the factory set, stamps, the die cache | bytes, catalogue, desc, digest, emu-core, emu-proto, emu-session, fw-core, fw-facade; (dev) testkit | `procedure` 5.6k, `personal` 3.5k |
| [`ngfxe-emu-proto`](../../src/emulator/libs/runtime/ngfxe-emu-proto/) | `proto` · ns | 5.1k | The session protocol, readable without a machine: commands, events, options, saved formats, the PCM data plane, stamp ids | bytes, digest (opt.), net-vocab | — |
| [`ngfxe-emu-script`](../../src/emulator/libs/runtime/ngfxe-emu-script/) | `runtime` · ns | 1.9k | The scripted inputs: the scenario engine and language, key scripts, the FBUS and network host scripts | bytes, desc, digest, emu-core, emu-machine, emu-proto, emu-spec, emu-state, phonet; (dev) catalogue | — |
| [`ngfxe-emu-session`](../../src/emulator/libs/runtime/ngfxe-emu-session/) | `runtime` · std-h | 12.5k | Every frontend's way into the machine: the runtime that opens, runs and commands a phone, in the protocol's values | assembly, bytes, card, catalogue, desc, digest, emu-core, emu-instruments, emu-machine, emu-proto, emu-script, emu-spec, emu-state, fw-core, fw-facade (opt.), fw-mcu, fw-write, parts, sounds; (dev) emu-testkit, testkit | `open` 4.8k, `drivers` 1.3k |
| [`ngfxe-emu-spec`](../../src/emulator/libs/runtime/ngfxe-emu-spec/) | `spec` · ns | 1.3k | The session options' parsers: options judged from their spellings, the C number syntax, step counts, the --dsp request | bytes, desc, emu-core, emu-proto | — |

### `src/emulator/libs/sound/` — 1 crate, layer `base`

The built-in sounds: their identities, the Ogg Opus reader, the decoder.

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-sounds`](../../src/emulator/libs/sound/ngfxe-sounds/) | `base` · ns | 1.6k | The built-in sounds' identities (from sounds.yaml), the Ogg Opus reader, and behind features the decoder and the manifest | yaml (opt.); (dev) digest, testkit | — |

### `src/emulator/libs/translator/` — 5 crates, layer `translator`

The code translator: the engine, generic over its guests, its two executors (Cranelift native, wasm in the browser) and a front end per instruction set.

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-xlat`](../../src/emulator/libs/translator/ngfxe-xlat/) | `translator` · ns | 6.3k | The translator's engine: the IR, its builder and clean-up, the guest ABI, the safe executor, the block table and the wire | — | `exec` 1.4k, `build` 1.1k, `wire` 929, `ir` 753 |
| [`ngfxe-xlat-arm`](../../src/emulator/libs/translator/ngfxe-xlat-arm/) | `translator` · ns | 11.9k | The translator's ARM front ends: the ARM7TDMI's code as engine IR exactly as mGBA's handlers run it, the TI925T's as the architecture core does | digest, isa-arm, xlat; (dev) cpu-arm, emu-core, emu-state, testkit, xlat-native | `dispatch` 3.7k, `ti925t` 3.5k, `front` 2.8k |
| [`ngfxe-xlat-c55x`](../../src/emulator/libs/translator/ngfxe-xlat-c55x/) | `translator` · ns | 18.2k | The translator's C55x front end: Lead3 bundles to the engine's IR, the guest ABI, and the dispatcher with its block cache | bytes, cpu-c55x, digest, emu-core, isa-c55x, xlat; (dev) xlat-native | `front` 9.0k, `dispatch` 3.6k |
| [`ngfxe-xlat-native`](../../src/emulator/libs/translator/ngfxe-xlat-native/) | `translator` · std-h | 2.2k | The translator's desktop executor: the engine's IR compiled with Cranelift into the process at run time | xlat; (dev) xlat-testkit | — |
| [`ngfxe-xlat-wasm`](../../src/emulator/libs/translator/ngfxe-xlat-wasm/) | `translator` · ns | 5.3k | The translator's browser executor: the engine's IR as wasm modules generated at run time, over the core's memory and table | xlat; (dev) xlat-testkit | `lower` 2.4k, `exec` 2.1k |

### `src/emulator/libs/wire/` — 4 crates, layer `wire`

The wire, sans-IO: Phonet's framing and the PC at the far end of the cable and the air (FBUS, IrDA/IrOBEX).

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-bluetooth`](../../src/emulator/libs/wire/ngfxe-bluetooth/) | `wire` · ns | 652 | Bluetooth's numbers and the air between two controllers: the host interface's commands, events and errors, and the frames a phone's controller and the other device exchange | — | — |
| [`ngfxe-pc`](../../src/emulator/libs/wire/ngfxe-pc/) | `wire` · ns | 16.4k | The PC's sans-IO protocol engines: FBUS v2 and Phonet, the IrDA and Bluetooth stacks with OBEX, PC operations as jobs | bluetooth, bytes, digest, media, phonet, syncml, tcpip, usb | `bluetooth` 3.4k, `fbus` 2.9k, `irda` 2.8k, `mrouter` 2.2k |
| [`ngfxe-phonet`](../../src/emulator/libs/wire/ngfxe-phonet/) | `wire` · ns | 4.2k | FBUS v2 framing (the codec under the PC's engines), the ISI header, and the messages of the phone's services a PC asks: the file system's, the phonebook's, the text messages', the calendar's and the security service's | bytes, digest, media | `fs` 794, `cal` 707, `fbus` 605, `sms` 557, `pbk` 462 |
| [`ngfxe-usb`](../../src/emulator/libs/wire/ngfxe-usb/) | `wire` · ns | 453 | USB between a phone and a PC: the bus as a device controller meets it, and the frames a PC's requests and their results cross the cable in | — | — |

### `src/firmware-tools/apps/` — 2 crates, layer `apps`

The firmware tools' programs: the command line (`ngfxe-fw`) and the studio; beside them the studio's page (`ngfxe-fw-studio-ui/`, npm `@ngfxe/fw-studio-ui`).

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-fw-cli`](../../src/firmware-tools/apps/ngfxe-fw-cli/) | `apps` · app | 3.9k | The firmware-tools command line (identify, extract, decrypt, mcu, pm, fs, die, census) | digest, fw-analyze, fw-census, fw-core, fw-crypt, fw-facade, fw-host, fw-kb, fw-mcu, fw-proto, isa-c55x; (dev) testkit | — |
| [`ngfxe-fw-studio`](../../src/firmware-tools/apps/ngfxe-fw-studio/) | `apps` · app | 5.1k | The firmware studio: its core, its desktop program (Tauri) and its web modules | bytes (opt.), digest (opt.), fw-core (opt.), fw-facade (opt.), fw-host (opt.), fw-proto, update (opt.); (dev) testkit | `model` 2.0k, `backend` 683, `core` 664, `native` 664, `web` 526 |

### `src/firmware-tools/libs/facade/` — 5 crates, layers `fw-facade`, `fw-host`, `fw-media`, `fw-runtime`

The tools' facade, the sessions over firmware inputs (the VFS), the studio's protocol and the tools' host services; beside them the studio's client (`ngfxe-fw-studio-client/`, npm `@ngfxe/fw-studio-client`).

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-fw-facade`](../../src/firmware-tools/libs/facade/ngfxe-fw-facade/) | `fw-facade` · std-h | 10.7k | The firmware-tools facade: the default registry, the operations on packages, flash files, PM and dies, and the dispatcher | bytes, digest, fmt-archive, fmt-cnt, fmt-dp, fmt-fat (opt.), fmt-installer, fmt-phoenix, fmt-pm, fmt-ppm, fmt-symbian, fw-census, fw-core, fw-crypt, fw-kb, fw-mcu, fw-media, fw-proto, fw-vfs, fw-write, media (opt.), zip (opt.); (dev) testkit | `census` 2.3k, `phone` 1.6k, `wd2` 1.4k |
| [`ngfxe-fw-host`](../../src/firmware-tools/libs/facade/ngfxe-fw-host/) | `fw-host` · host | 892 | The tools' host services over ngfxe-host: files, spill, sinks with the git-tree refusal, the export write, the roots | bytes, fw-core, fw-vfs, host | — |
| [`ngfxe-fw-media`](../../src/firmware-tools/libs/facade/ngfxe-fw-media/) | `fw-media` · ns | 4.8k | The files of a phone's flash image: its stores found and composed once, for the apps, the studio and the command lines | card, digest, fmt-cnt, fmt-fat, fmt-lffs, fmt-pm, fmt-ppm, fmt-symbian, fw-mcu, media; (dev) testkit | `series60` 2.0k, `entry` 520 |
| [`ngfxe-fw-proto`](../../src/firmware-tools/libs/facade/ngfxe-fw-proto/) | `fw-runtime` · ns | 2.3k | The tools' serialised forms: DTOs, schemas and events for engine requests and answers, the identify record and the studio | media; (dev) testkit | — |
| [`ngfxe-fw-vfs`](../../src/firmware-tools/libs/facade/ngfxe-fw-vfs/) | `fw-runtime` · std-h | 4.6k | Sessions over firmware inputs: node arena, path grammar, views, registry execution, caches, layouts | bytes, digest, fw-codec, fw-core, media; (dev) testkit | `session` 2.2k, `materialize` 627, `path` 473 |

### `src/firmware-tools/libs/formats/` — 10 crates, layer `fw-formats`

The firmware's container formats, one crate per format family, independent of each other.

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-fmt-archive`](../../src/firmware-tools/libs/formats/ngfxe-fmt-archive/) | `fw-formats` · ns | 4.4k | General archives: zip, CDMA NFP packages (ZipCrypto), 7z, gzip, RAR, the Internet Archive's upload database | bytes, digest, fw-codec, fw-core, fw-kb; (dev) testkit | `rar` 1.1k, `sevenz` 813, `nfp` 761, `ia_meta` 620, `zip` 518 |
| [`ngfxe-fmt-cnt`](../../src/firmware-tools/libs/formats/ngfxe-fmt-cnt/) | `fw-formats` · ns | 257 | The sector stores a phone lays a FAT volume in: 512-byte sectors numbered and rewritten by appending, in NOR blocks or a NAND | bytes; (dev) testkit | — |
| [`ngfxe-fmt-dp`](../../src/firmware-tools/libs/formats/ngfxe-fmt-dp/) | `fw-formats` · ns | 4.2k | Data packages: .dpc archives, product INIs and variants, Care XML manifests, DCT-3 flash files, profiles, NFP manifests | bytes, digest, fw-codec, fw-core; (dev) testkit | `care` 609, `dpc` 608, `resolve` 574, `xml` 424 |
| [`ngfxe-fmt-fat`](../../src/firmware-tools/libs/formats/ngfxe-fmt-fat/) | `fw-formats` · ns | 1.8k | FAT12 and FAT16 volumes as the phones keep them: the files with their long names, times and places, a new one made, and files added and deleted in place | bytes; (dev) testkit | — |
| [`ngfxe-fmt-installer`](../../src/firmware-tools/libs/formats/ngfxe-fmt-installer/) | `fw-formats` · ns | 6.3k | Installer formats: PE and NE overlays, Freeman, zip self-extractors, Wise, InstallShield launchers and cabinets, MS-CAB | bytes, fw-codec, fw-core; (dev) digest, testkit | `isc` 1.6k, `mscf` 1.1k, `freeman` 918 |
| [`ngfxe-fmt-lffs`](../../src/firmware-tools/libs/formats/ngfxe-fmt-lffs/) | `fw-formats` · ns | 815 | The log-structured drive a Series 60 phone keeps its C: on: its blocks checked, its files read, nothing guessed | bytes, digest; (dev) testkit | — |
| [`ngfxe-fmt-phoenix`](../../src/firmware-tools/libs/formats/ngfxe-fmt-phoenix/) | `fw-formats` · ns | 4.8k | Nokia flash files: Phoenix TLV containers (.fls/.fia) with records, sums and address spaces, BB5 partitions, DCT-3 FIASCO | bytes, digest, fw-codec, fw-core, fw-kb; (dev) testkit | `bb5` 1.3k, `record` 599, `fiasco` 589, `model` 546, `space` 527, `format` 502 |
| [`ngfxe-fmt-pm`](../../src/firmware-tools/libs/formats/ngfxe-fmt-pm/) | `fw-formats` · ns | 2.6k | Permanent memory, the privacy boundary: the .pm text, the PMM reader and the FileManager reader | bytes, fw-core; (dev) testkit | — |
| [`ngfxe-fmt-ppm`](../../src/firmware-tools/libs/formats/ngfxe-fmt-ppm/) | `fw-formats` · ns | 1.3k | PPM/UCP packages over their placements, and their chunks | bytes, digest, fw-core; (dev) testkit | — |
| [`ngfxe-fmt-symbian`](../../src/firmware-tools/libs/formats/ngfxe-fmt-symbian/) | `fw-formats` · ns | 2.7k | Symbian images: EKA1/EKA2 ROM and extension-ROM headers, ROM directories, ROFS/ROFx listings; permanent file stores and their databases | bytes, digest, fw-codec, fw-core; (dev) testkit | — |

### `src/firmware-tools/libs/foundation/` — 4 crates, layer `fw-foundation`

The tools' vocabulary, codecs, knowledge base and crypto.

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-fw-codec`](../../src/firmware-tools/libs/foundation/ngfxe-fw-codec/) | `fw-foundation` · ns | 4.8k | Bounded decompressors: MSZIP, InstallShield chunks, deflate, LZMA with the exact size, LZX, RAR | bytes, digest, fw-core; (dev) testkit | `rar` 3.2k, `deflate` 495 |
| [`ngfxe-fw-core`](../../src/firmware-tools/libs/foundation/ngfxe-fw-core/) | `fw-foundation` · ns | 5.2k | Firmware-tools vocabulary: formats, containers, probes, outcomes, diagnostics, privacy classes | bytes, digest | `entry` 615 |
| [`ngfxe-fw-crypt`](../../src/firmware-tools/libs/foundation/ngfxe-fw-crypt/) | `fw-foundation` · ns | 2.1k | Cipher profiles, DCT4Crypt and the TIKU/WD2 cipher: dispatch, key recovery and verification ladders, the plaintext guard | bytes, fw-core, fw-kb, isa-arm; (dev) testkit | — |
| [`ngfxe-fw-kb`](../../src/firmware-tools/libs/foundation/ngfxe-fw-kb/) | `fw-foundation` · ns | 5.2k | Knowledge tables in Rust: type designators and their products, platform tokens, cipher profiles, the library census | digest, fw-core; (dev) testkit | `census` 3.1k, `products` 612 |

### `src/firmware-tools/libs/image/` — 4 crates, layers `fw-domain`, `fw-runtime`

An image's facts and writers, their analysis and the library census.

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-fw-analyze`](../../src/firmware-tools/libs/image/ngfxe-fw-analyze/) | `fw-runtime` · std-h | 2.0k | The Lead3 DSP image analysed: descent, coverage, port and MMR census, call graph, jump and function tables, TIKU's programs | fw-mcu, isa-c55x, regs | — |
| [`ngfxe-fw-census`](../../src/firmware-tools/libs/image/ngfxe-fw-census/) | `fw-runtime` · std-h | 8.7k | The library census: a fact record per DCT-4, BB5 and DCT-3 image and package, read from the firmware, and its roll-up | bytes, digest, fw-core, fw-kb, fw-mcu, isa-arm; (dev) testkit | `probe` 3.6k, `rollup` 2.0k, `record` 1.1k |
| [`ngfxe-fw-mcu`](../../src/firmware-tools/libs/image/ngfxe-fw-mcu/) | `fw-domain` · ns | 11.9k | MCU image facts for the tools and the emulator: header, identity, entry, checksum, landmarks, the PM directory, the DSP image | bytes, digest, fw-core, isa-arm, isa-c55x; (dev) testkit | `tiku` 3.2k, `dsp` 2.5k, `sig` 1.9k |
| [`ngfxe-fw-write`](../../src/firmware-tools/libs/image/ngfxe-fw-write/) | `fw-domain` · ns | 3.8k | Writers: the die layout, the laid die with its recorded lines and refusals, the PMM writer, the static die builder | bytes, digest, fw-core, fw-mcu; (dev) testkit | — |

### `src/hosting/apps/` — 1 crate, layer `apps`

The gateway (`ngfxe-gateway`), the relay the web phone's internet goes through.

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-gateway`](../../src/hosting/apps/ngfxe-gateway/) | `apps` · app | 8.5k | The hosted gateway: the web phone's fetches under the hosted policy, cross-origin, gated and limited | digest, emu-proto, host, host-fetch, http, ws; (dev) testkit | `limits` 1.2k, `relay` 1.1k, `config` 1.0k, `gateway` 887 |

### `src/product-catalog/libs/facts/` — 1 crate, layer `catalog`

The product catalog's library: its facts read, held to their schema and written back, with the pages' tables.

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-catalog-facts`](../../src/product-catalog/libs/facts/ngfxe-catalog-facts/) | `catalog` · host | 7.2k | The product catalog's facts: read, checked against schema 7 and written canonically, with page blocks and picture records | digest, host, yaml; (dev) testkit | `schema` 1.3k, `render` 891, `photos` 880, `overview` 809 |

### `src/shared/apps/` — 1 crate, layer `apps`

What both products' pages run: the preview module, the decoders of the pictures a browser has none for.

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-web-preview`](../../src/shared/apps/ngfxe-web-preview/) | `apps` · app | 171 | The pages' preview module: the decoders of the pictures a browser has none for, in a wasm module and worker of their own | media, media-image | — |

### `src/shared/libs/base/` — 10 crates, layer `base`

Leaf libraries every product uses: bytes, digests, signatures, ZIP archives and the JPEG encoders' tables (layer `base`, which every layer may reach).

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-bytes`](../../src/shared/libs/base/ngfxe-bytes/) | `base` · ns | 2.6k | Byte sources and readers: ReadAt sources, endian reads, hex, Base64, percent-encoding and C number syntax | — | — |
| [`ngfxe-card`](../../src/shared/libs/base/ngfxe-card/) | `base` · ns | 1.1k | A memory card's image: its sectors in pieces, the empty ones not held, its file, and a raw image in and out; the file a SIM card is kept in; and a DiskOnChip's contents, their file, the volumes on it and the images in one of them | bytes, digest | — |
| [`ngfxe-digest`](../../src/shared/libs/base/ngfxe-digest/) | `base` · ns | 929 | Checksums and hashes both tracks share: FNV-1a and named folds, sums, CRCs, MD5, SHA-1, SHA-256, HMAC, SplitMix64, CodeId | bytes | — |
| [`ngfxe-jpeg`](../../src/shared/libs/base/ngfxe-jpeg/) | `base` · ns | 511 | What baseline JPEG encoders share: T.81 Annex K's tables, IJG quality scaling, Huffman codes and an FF-stuffing bit writer | — | — |
| [`ngfxe-media`](../../src/shared/libs/base/ngfxe-media/) | `base` · ns | 8.1k | What phones' files are and how they are named: kinds from bytes, whether a file is whole, safe names, decoders' limits | bytes, digest, zip | `personal` 2.8k, `mail` 1.1k, `mms` 937 |
| [`ngfxe-media-image`](../../src/shared/libs/base/ngfxe-media-image/) | `base` · ns | 780 | The pictures of old phones that a browser does not decode, or not whole: GIF's frames, WBMP and the pictures of picture messages | media | — |
| [`ngfxe-signing`](../../src/shared/libs/base/ngfxe-signing/) | `base` · std-h | 405 | ngfxe's detached Ed25519 signatures (ngfxe.sig/1), made from a seed and checked against trusted keys, and its public keys | digest | — |
| [`ngfxe-syncml`](../../src/shared/libs/base/ngfxe-syncml/) | `base` · ns | 3.2k | SyncML 1.1, the service's side: what a phone's Sync program talks to | media | — |
| [`ngfxe-yaml`](../../src/shared/libs/base/ngfxe-yaml/) | `base` · ns | 598 | The YAML subset ngfxe's data is written in: read and written canonically, without a YAML library | — | — |
| [`ngfxe-zip`](../../src/shared/libs/base/ngfxe-zip/) | `base` · ns | 770 | ZIP archives: a reader bounded by the caller's limits, and a writer that gives the same bytes for the same files | bytes, digest | — |

### `src/shared/libs/host/` — 5 crates, layer `host-services`

Host services for both tracks (layer `host-services`), the WebSocket protocol, the HTTPS clients' common setup and the desktop programs' own updates; beside them what both desktop programs' pages share (`ngfxe-host-web/`, npm `@ngfxe/host-web`).

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-host`](../../src/shared/libs/host/ngfxe-host/) | `host-services` · host | 9.4k | Host services: files, roots, the portable home, clocks and pacing, thread placement, media codecs, sounds and the camera | bytes, digest, sounds (opt.) | `placement` 1.9k, `capture` 1.1k, `image` 989 |
| [`ngfxe-http`](../../src/shared/libs/host/ngfxe-http/) | `host-services` · host | 175 | The HTTPS clients' common setup: the platform's roots, rustls on ring, an agent of the caller's settings and a retry | — | — |
| [`ngfxe-site-policy`](../../src/shared/libs/host/ngfxe-site-policy/) | `host-services` · std-h | 177 | The site's header policy as strings (CSP, cross-origin isolation, per-path headers) for every server, and the local ports | (dev) testkit | — |
| [`ngfxe-update`](../../src/shared/libs/host/ngfxe-update/) | `host-services` · host | 3.5k | The desktop programs' own updates: a signed GitHub release downloaded, checked and swapped in at a restart | digest, host, http, signing; (dev) testkit, zip | — |
| [`ngfxe-ws`](../../src/shared/libs/host/ngfxe-ws/) | `host-services` · std-h | 207 | The server side of WebSocket (RFC 6455): the handshake key, client frames checked and joined, and a blocking reader | digest | — |

### `src/shared/libs/isa/` — 3 crates, layer `isa`

The instruction sets' decoders (the ARM's with its disassembler, the C55x's with its encoder and disassembler) and the Lead3's delta register, for the cores and the tools.

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-c55x-deltas`](../../src/shared/libs/isa/ngfxe-c55x-deltas/) | `isa` · ns | 4.6k | The Lead3 delta register: where the Lead3 departs from TI's revision-2 C55x documents, with evidence, tests and knobs | — | `entries` 3.1k, `status` 888 |
| [`ngfxe-isa-arm`](../../src/shared/libs/isa/ngfxe-isa-arm/) | `isa` · ns | 2.7k | ARM and Thumb decode tables and disassembler, with no emulator dependency | (dev) digest, testkit | — |
| [`ngfxe-isa-c55x`](../../src/shared/libs/isa/ngfxe-isa-c55x/) | `isa` · ns | 3.4k | The Lead3 (TI C55x) encoding table, length engine, encoder and disassembler, with no emulator dependency | c55x-deltas; (dev) digest, testkit | — |

### `src/shared/libs/soc/` — 1 crate, layer `soc-leaf`

The SoCs' register maps both tracks read (layer `soc-leaf`): the UPP8M's MMIO blocks, for its node and the tools.

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-regs`](../../src/shared/libs/soc/ngfxe-regs/) | `soc-leaf` · ns | 67 | The SoCs' register maps both tracks read: the UPP8M's 22 MMIO blocks as the firmware's own access-control table states them | — | — |

### `tools/c55x/` — 3 crates, layer `dev`

The Lead3 reference written from the manuals alone, its radare2 comparator, the core under its drivers.

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-c55x-kit`](../../tools/c55x/ngfxe-c55x-kit/) | `dev` · dev | 826 | The Lead3 core under test: its adapter for the N-version reference's drivers, and the DCT-4 die's DSP side on a bare bus | c55x-deltas, c55x-ref, cpu-c55x, emu-core, isa-c55x | — |
| [`ngfxe-c55x-radare`](../../tools/c55x/ngfxe-c55x-radare/) | `dev` · dev | 2.1k | The Lead3 decoder against a stock radare2 run out of process, every instruction start put in a category | bytes, fw-analyze, fw-mcu, isa-c55x, testkit, trial-builds | — |
| [`ngfxe-c55x-ref`](../../tools/c55x/ngfxe-c55x-ref/) | `dev` · dev | 12.3k | The N-version reference of the Lead3 core: its own decoder from SPRU375G, an executable specification, differential drivers | c55x-deltas; (dev) testkit | `model` 7.6k, `diff` 2.4k |

### `tools/fuzz/` — 1 crate, layer `dev`

The fuzz harnesses; beside them the cargo-fuzz targets, a workspace of their own (`cargo xtask fuzz`).

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-fuzz`](../../tools/fuzz/ngfxe-fuzz/) | `dev` · dev | 4.3k | The fuzz harnesses: one per parser family, their synthetic seeds, and the stable fuzz smoke that runs them | app-files, app-model, app-proto, args, bytes, card, catalogue, content, cpu-arm, desc, digest, emu-core, emu-instruments, emu-proto, emu-script, emu-session, emu-spec, emu-state, fmt-archive, fmt-cnt, fmt-dp, fmt-fat, fmt-installer, fmt-lffs, fmt-phoenix, fmt-pm, fmt-ppm, fmt-symbian, fw-codec, fw-core, fw-crypt, fw-kb, fw-mcu, fw-media, fw-vfs, gsm, host, hostlink, images, ipnet, media, media-image, pc, phonet, registry, skin, syncml, tcpip, testkit, transcode, ws, xlat, xlat-c55x, zip | `seeds` 1.7k, `net` 521 |

### `tools/lab/` — 3 crates, layer `dev`

The instruments run by hand, the translator's recorded worlds and their browser harness.

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-lab`](../../tools/lab/ngfxe-lab/) | `dev` · dev | 5.8k | The lab: instruments run by hand for the DSP's speed, LLE, GPRS, soak and sound measurements, coverage and translator replays | assembly, bts, bytes, c55x-kit, c55x-ref, cpu-c55x, emu-core, emu-instruments, emu-machine, emu-state, fw-analyze, fw-mcu, host, ip-upp, isa-c55x, mdi, node-upp, testkit, tests, um, vnet, xlat, xlat-c55x, xlat-native, xlat-testkit, xlat-wasm | `xlat` 1.0k, `speed` 608 |
| [`ngfxe-sounds-tool`](../../tools/lab/ngfxe-sounds-tool/) | `dev` · dev | 1.4k | The built-in sounds' tool: each stored file remade from its source by the manifest's recipe, with decodings and frames | digest, gsm, sounds, testkit | — |
| [`ngfxe-xlat-web`](../../tools/lab/ngfxe-xlat-web/) | `dev` · dev | 2.3k | The translator's browser executor on recorded worlds in JS engines: the lockstep test and measurements in V8 and WebKit | cpu-c55x, emu-core, ip-tiku, isa-c55x, xlat, xlat-c55x, xlat-testkit, xlat-wasm | — |

### `tools/measure/` — 3 crates, layer `dev`

The A/B, the bench, the metric checker.

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-bench`](../../tools/measure/ngfxe-bench/) | `dev` · dev | 7.4k | The speed bench: classes in interleaved A/B against a base commit, A/A floors, wasm and browser builds, CPU time per class | args (opt.), assembly, bts, catalogue (opt.), cpu-arm (opt.), cpu-c55x, desc, digest, emu-core, emu-machine, emu-proto, emu-script, emu-session, emu-spec, emu-state, host, node-omap1 (opt.), node-tiku (opt.), node-upp, part-camera, testkit, trial-builds, vnet, xlat, xlat-c55x, xlat-native, xlat-testkit, xlat-wasm (opt.) | `machine` 2.2k, `classes` 902 |
| [`ngfxe-metrics`](../../tools/measure/ngfxe-metrics/) | `dev` · dev | 2.4k | The metric checker: every published number with its rule, the rule proved able to fail, the number measured and judged | bytes, digest, fw-mcu, testkit | — |
| [`ngfxe-parity`](../../tools/measure/ngfxe-parity/) | `dev` · dev | 4.6k | Rust against Rust: ngfxe-ab, a branch's A/B of two ngfxe binaries on the same dies, every file compared, golden moves named | bytes, digest, emu-instruments, emu-spec, emu-state, node-upp, regs, scenarios, testkit, trial-builds | `ab` 3.8k |

### `tools/testkits/` — 5 crates, layer `dev`

Test support: `ngfxe-testkit` for both tracks, `ngfxe-emu-testkit` for the emulator's tests alone (the tools-track rule), `ngfxe-device-bench` for the models' device tests, `ngfxe-xlat-testkit` for the translator's, `ngfxe-trial-builds` the trials' build table, which the A/B, the bench and the radare2 comparator share.

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-device-bench`](../../tools/testkits/ngfxe-device-bench/) | `dev` · dev | 433 | The device-test bench: a model's accesses through the device bracket, test fabrics, register rows, state round trips | emu-bus, emu-core, emu-state | — |
| [`ngfxe-emu-testkit`](../../tools/testkits/ngfxe-emu-testkit/) | `dev` · dev | 4.8k | The emulator's test support: the toy phone node (a node crate template), the run-ahead node, the 9500-shaped toy pair, and trial programs made in code | cpu-arm, cpu-c55x, desc, emu-bus, emu-core, emu-state, ip-lead3, ip-upp, isa-arm, isa-c55x, links, part-display, subsys-lead3; (dev) catalogue | `phone` 1.6k, `run_ahead` 1.6k, `pair` 1.5k |
| [`ngfxe-testkit`](../../tools/testkits/ngfxe-testkit/) | `dev` · dev | 12.2k | Test support: corpus roots, loud-skip trials, synthetic builders, golden plumbing | bytes, digest, fw-core, host | `synth` 7.4k |
| [`ngfxe-trial-builds`](../../tools/testkits/ngfxe-trial-builds/) | `dev` · dev | 2.6k | The trials' build table: every registered build with its status, capability filters, measured facts, knobs and held states | catalogue, desc, digest, emu-spec, emu-state (opt.), mdi, testkit; (dev) scenarios | — |
| [`ngfxe-xlat-testkit`](../../tools/testkits/ngfxe-xlat-testkit/) | `dev` · dev | 3.4k | The translator's test support: an ARM-shaped toy guest and run loop, test compile schedules, C55x worlds and their lockstep | cpu-c55x (opt.), digest, emu-core (opt.), emu-state (opt.), isa-c55x (opt.), xlat, xlat-c55x (opt.) | — |

### Apart: the trials and xtask

| Crate | Layer · class | Lines | Purpose | Depends on | Main modules |
|---|---|---|---|---|---|
| [`ngfxe-tests`](../../tests/) | `dev` · dev | 12.1k | Trials across crates or with firmware, and their shared library: the build table, a die or its loud skip, the rigs | app-driver, app-factory, app-model, app-proto, args, assembly, bts, bytes, c55x-kit, card, catalogue, cli, content, cpu-c55x, desc, digest, dsp, dsp-hle-mdi, emu-bus, emu-core, emu-factory, emu-instruments, emu-machine, emu-proto, emu-script, emu-session, emu-state, fw-core, fw-facade, fw-host, fw-mcu, fw-media, gsm, host, host-fetch, hostlink, images, images-publish, ip-lead3, ip-upp, ipnet, isa-c55x, mdi, media, node-upp, node-wd2 (opt.), part-audio, part-display, pc, pc-tcp, scenarios, site-policy, skin, sounds, syncml, testkit, trial-builds, vnet; (dev) app-files, app-shell, c55x-ref, cpu-arm, device-bench, emu-spec, emu-testkit, fmt-archive, fmt-dp, fmt-installer, fmt-phoenix, fmt-pm, fmt-ppm, fmt-symbian, fw-analyze, fw-cli, fw-codec, fw-crypt, fw-kb, fw-write, ip-tiku, ip-wd2, node-tiku, parity, part-input, part-mem, part-rf, part-trace, part-wireless, parts, phonet, pmic-uem, signing, subsys-lead3, um, xlat, xlat-c55x, xlat-native, xlat-testkit, xlat-wasm | `wd2` 2.6k |
| [`xtask`](../../tools/xtask/) | `dev` · dev | 90.3k | The gate and the developer commands of the ngfxe workspace | app-model, bytes, catalog-facts, catalogue, desc, digest, emu-proto, fw-core, fw-kb, host, images, images-publish, registry, signing, site-policy, skin, sounds, testkit, update, ws, yaml, zip | `checks` 18.2k, `gen` 12.8k, `ship` 11.4k, `gate` 7.3k |
<!-- @generated end crates -->

## xtask's commands

`cargo xtask` runs the gate and every developer command. `cargo xtask help` lists them, grouped by purpose.
