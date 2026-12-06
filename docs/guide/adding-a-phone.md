<!-- SPDX-License-Identifier: MPL-2.0 -->

# Adding a phone

How to add [a new phone](#a-new-phone), [a board revision](#a-board-revision) or [user hardware](#user-hardware) to a
family the emulator models, and [what each change touches](#what-a-change-touches). The family is `upp`, Nokia's DCT-4
phones on the UPP8M chip, with its products in `ngfxe-products-upp`; the `tiku` family (the 6230) is being brought up
behind its feature. A phone whose chips the family does not all model needs a part model, a SoC revision or a family
first ([data, not code](../architecture/overview.md#data-not-code)); a new core has
[its own guide](adding-a-processor.md). The words are [the overview's](../architecture/overview.md#words).

## The rules throughout

- A phone is data: its product folder, part literals in `ngfxe-parts`, a skin in the assets, its builds' test facts
  and goldens. No code of the catalogue, the machine, the session, the apps, the factory, xtask or a trial changes.
- Every hardware value is a `Fact` with its evidence
  ([facts with evidence](../architecture/phones-as-data.md#facts-with-evidence),
  [evidence tags](../../CONTRIBUTING.md#evidence-tags)). `Fact::c` is confirmed: read in a document or the firmware,
  or seen in a run. A literal shared with another phone cites the measurement that shows the two are the same (a reuse
  nobody measured is `[D]`). Sources that disagree make a `Fact::Candidates`, never a guess.
- No firmware bytes in the repository: a product folder holds names, sizes and SHA-256 digests; the dies stay in
  your cache; goldens are hashes.

## A new phone

### Its catalog folder first

`new-product` reads the product's folder in
[the product catalog](../architecture/phones-as-data.md#the-product-catalog),
`src/product-catalog/data/<generation>/<model>-<slug>/` (the 5140's is `dct4/5140-npl5`): `facts.yaml`, written by
hand, and `builds.yaml`, from the firmware census (`ngfxe-fw census`). Fix a missing fact there first, then run
`cargo xtask catalog gen`. A product type out of the implementation scope (a CDMA or TDMA radio, the `juno` family, a
car phone or a terminal) is refused.

### Ask the tool, then write the skeleton

```sh
cargo xtask new-product <designator> --dry-run
cargo xtask new-product <designator>
```

The dry run prints the files it would write and what the folder names that ngfxe does not model (a node line, the main
SoC, the power chip): add those first, as a part model or a [SoC revision](#a-soc-revision-the-node-has-no-row-for).
The second command writes `src/emulator/libs/phones/ngfxe-products-upp/src/products/<slug>/` and runs `gen products`,
`gen crates` and `gen ts`:

| File | The skeleton |
|---|---|
| `mod.rs` | `pub static PRODUCT`: the identity and radio systems, and the firmware pairing (the designator the MCU image spells, the landmark set `SetKey("dct4")`, the DSP rule `DspDefaults::All(DspImpl::Lle)`, no package rule); no board, no build |
| `content.rs` | empty until a build is verified |
| `machine-digests.tsv` | a header, no rows |

Add the `aliases` the folder lists. `--parent P` writes a regional twin that shares its parent's builds;
`--synthetic --family F` writes a product no folder holds, for a test. The 7250i's
[`products/nhl4jx/mod.rs`](../../src/emulator/libs/phones/ngfxe-products-upp/src/products/nhl4jx/mod.rs) is the
example to follow.

### Boards, parts and the pairing

Write one `Board` per HWID range, from the parts list and the service bulletins, its `id` `<slug>-<HWID>` (or
`<slug>-r1` where no HWID is printed), with one node, id `upp`:

```rust
static NODE_0913: Node = Node {
    id: "upp",
    silicon: &upp::UPP8M_V3_5,                    // the die: its SoC line picks the node crate
    companions: &[UEMK_EDGE],                     // the power chip and this board's setup of it
    parts: &[&COMBO_A_DIE, &PANELS, &CAMERA_HWA, &CAMERA_MODULE, &IRDA, &FM, &RF],
    links: &shared::selftest::SELFTEST_NETS,
    lights: &[],
};
pub static RH20_0913: Board = Board {
    id: "rh20-0913",                              // what --board takes
    title: "Nokia 6220 (RH-20), HWID 0913 (the bench unit)",
    hwid: Fact::c(HwidRange::one("0913"), "survey:boards"),
    nodes: &[&NODE_0913],
    links: &[],
    clocks: &shared::clocks::GSM_26MHZ,
    bands: BANDS,                                 // the bands its radio tunes, a Fact
    step_node: &NODE_0913,                        // the node that carries the board's step clock
    ui_node: &NODE_0913,
    keys: KEYS,                                   // each key's functions and wires per node
    battery: BATTERY,                             // its pack (`BatteryPack`)
    draw_ma: shared::uem::DRAW_MA,
    legality: &[],                                // a bulletin's minimum MCU software: Legality::min_sw(…)
    bulletins: &[SB_012, SB_017],
    connectors: &shared::connectors::CONNECTORS,
};
```

- Parts sit at their points (`Attach::Upp(UppPoint::…)`). A part the family lacks is a literal in `ngfxe-parts`,
  never in a product. A part the family models under another number names that model by key, with the measurement:
  `model: Fact::c(ModelKey("uemk-edge"), "…")`; one the firmware sees behave differently is a model of its own. A
  literal two products share moves to the products crate's `src/shared/`, with the measurement that proves it.
- The firmware pairing ([products](../architecture/phones-as-data.md#products)): the designator as the image
  spells it; its `PackageRule`, how a firmware package (the installer Nokia shipped for a release) is read and laid
  into flash; its landmark set, by key in `ngfxe_fw_mcu::sig::BUILTIN`; its DSP rule, `All(Lle)` for a new product, so
  a build nobody verified runs the DSP's own code. Beside it, the product's reference variant: the product code (a
  sales package, with its language and content packs) the reference die is built with.
- Before a value is `Fact::c`, read it in the firmware or run it: the tables a shared literal rests on, the GenIO
  lines, the external RAM window, the panel driver, the DSP program and mailbox layout, the reference variant's packs.
- List the boards in `PRODUCT.boards` and the pairing's `boards` in order of preference: without `--board`, a
  build runs on the first board of its pairing it is legal on. There is no other default.

### Pin the boards

```sh
cargo xtask new-product <designator> --pin
```

This builds xtask with your boards and writes each new board's
[machine digest](../architecture/phones-as-data.md#stable-ids-and-the-machine-digest) to `machine-digests.tsv`. A row
that differs is refused; `--pin --repin` moves it, and the commit names the value that moved.

### Add a build and verify it

```sh
cargo xtask new-product <designator> --build <version>
```

This adds an `Unverified` build, its identity and DSP program from `builds.yaml` (the 5140's 3.17 is `npl5-v0317`).
Any build runs without a row; a row is for a build this project verifies
([builds and dies](../architecture/phones-as-data.md#builds-and-dies)), written as its columns in
`shared::builds::Verified`. It is `Verified` when, on the DSP's own code, it boots to idle, takes keys, makes and
takes calls, plays tones, sends and takes texts and opens a GPRS session, and its dies and goldens are pinned:

1. Its files: `ngfxe library index` hashes your firmware files; where a computer keeps them is its own index,
   never the product file.
2. Its dies: `ngfxe factory build <build>` builds the reference die from the package and the product file (`.pm`,
   the phone's factory data); `ngfxe factory build <build>-bare` from the package alone.
3. Its pins, `BuildPins`: the package, the product file and the MCU image by name, size and SHA-256 (as the
   factory's `stamp.json` records them), the members the reference variant takes, and the board.
4. Its content caps in `content.rs`, measured on the die: its folders (`ngfxe-fw fs list`), each content kind
   installed by cable (`ngfxe run --install`) and by infrared and read back, its size limits read in the firmware.
5. Its status, `BuildStatus::Verified`: the dies' SHA-256s (`ngfxe factory build --json`), the DSP they were
   recorded on, and the golden shard of its menu set (the screen hashes of every build that walks those menus: the
   7250i walks the 6610i's, `rm37`), named in `shared/builds.rs`.
6. Its scenario goldens: `ngfxe scenario record` runs the menu set's scripts (`tests/scenarios/menus/`) and writes
   the frames and an `index.html` outside the tree; look, then `ngfxe scenario accept` writes the shard under
   `tests/golden/scenarios/upp/`. Its table in `tests/scenarios/builds.toml` names its `menus`. The menu set also
   walks the internet row (`tests/tests/internet_row.rs`, which takes every build): `inet-deck`, a page typed into Go
   to address, and with Java `ota-hello` and `app-hello`, an app taken over the air from the operator and from a site,
   and `app-jnet`, Net test taken from a site and let on the network as often as it asks.
   The row's trial holds each cell to the step it was measured to end at (`ngfxe-trial-builds`' `src/upp.rs`).
7. Its test facts: a row in the trials' build table, `tools/testkits/ngfxe-trial-builds/src/upp.rs`, each fact with
   where it was measured; a trial that needs a fact nobody measured skips the build.
8. The recordable goldens (such as `tests/golden/build-table.tsv`): run the trials with `NGFXE_TRIAL_RECORD` set to
   a folder outside the repository, read the rows and commit them; then `cargo xtask gen ts`.

A change to what a verified build shows is a [golden move](../../CONTRIBUTING.md#golden-moves).

### Skin, limitations, checks

Skin. Without one, the phone is drawn generically from its board. A skin is a package in the assets
([adding a skin](adding-a-skin.md)); the product's `default_skin` names it (`nhl-4jx/green`: the package, then the
look).

Known limitations. A fact the documents leave open is `Fact::Unknown`, with its reason; a part recorded and not
modelled is said in the product module's docs; a model below its target fidelity has a row in
[the known limitations](../reference/known-limitations.md), held to the code by `cargo xtask check-debt`.

What nothing models yet. `ngfxe run --coverage` ends with a table to steer a bring-up by: each register no model
answers, each read a default answered and each address no block decodes, most-read first, with the pc that first
reached it, then a row per block. `--coverage-out FILE` writes every row, sorted, so two runs compare line by line.

The checks, all in [the gate](../../CONTRIBUTING.md#the-gate) (`cargo xtask validate`):

| Check | Catches |
|---|---|
| `gen products --check`, `gen crates --check`, `gen ts --check` | a generated file not regenerated |
| `check-facts`, `check-no-model-names` | a bare hardware value; a product name or HWID outside the catalogue |
| `ngfxe-catalogue`'s tests (`tests/product_catalog.rs`, `tests/machine_digest.rs` …) | ids, citations, the product against its catalog folder, every board pinned |
| `ngfxe-assembly`'s `tests/boards_assemble.rs`, `tests/capabilities.rs` | every board builds its machine from what its family declares |
| the trials (`tests/tests/build_table.rs`, the scenario tiers) | the build table and the screens against their goldens |

## A board revision

A board revision is a new HWID range of a product already written: a service bulletin replaced a part with another the
family models. Write:

- a new `Board`, id `<slug>-<HWID>`, frozen once registered: it is hashed into the configuration id of every phone
  a person keeps;
- its HWID: `hwid: Fact::c(HwidRange::one("1465"), "…")`, or `HwidRange { first, last }`; first in the catalog
  folder's `boards.hwid` cell (then `catalog gen`), which the lints read. The resolver never picks a board by
  HWID: the HWID appears in refusals and in the board's name;
- its parts: the previous board's literals by reference, the changed position a literal of its own, in a node of
  its own;
- its bulletins: each an `Ev` saying old → new by position, code and marking, cumulative;
- a minimum build, where the bulletin sets one:
  `Legality::min_sw(ImageRole::Mcu, Some(PartRef::Mem(&combo::COMBO_4347029)), "4.63", ev)`; an older build runs on
  the first board it is legal on;
- its place, appended to `PRODUCT.boards` and the pairing's `boards`.

Interchangeable parts at one position are `Fitment::Alternatives { parts, default, ev }` (the RH-20's panels: `--lcd`
picks one); a die missing from a package is `Fitment::NotFitted`. A part the firmware cannot tell from a modelled one
is recorded in `bulletins` and runs as the part it replaces (the 7250i's UEMK 4376001 as UEMK 4370825).

Write what a changed part changes in the machine as a value of the board (the 7250i's HWID 1465 memory has a 2 MiB RAM
window, the earlier boards' 1 MiB), run a build on the new board, and pin it. HWIDs, legality and bulletins do not reach
the machine digest; a changed part does, and a changed part literal moves every board that fits it (each re-pinned with
`--repin`). A new board also joins the section shapes' golden, `tests/golden/schema/shapes.tsv`, recorded again with
`NGFXE_TRIAL_RECORD`.

### A SoC revision the node has no row for

A SoC revision runs only when three agree: its `SiliconRev` in `ngfxe-parts`' `upp` module (its id, marking, code,
process, package and `UppRevFacts`); a row in the node crate's `REVISIONS`
(`src/emulator/libs/nodes/ngfxe-node-upp/src/capabilities.rs`), with the evidence that the line's blocks serve it; and
the family's `CAPABILITIES.silicon` (`src/emulator/libs/phones/ngfxe-products-upp/src/lib.rs`). `ngfxe-assembly`'s
`tests/capabilities.rs` holds them equal; a revision without them is refused in words, never built as another die of
its line. A second package of one chip marking adds the package to the id (`upp8m-v3.5-pbga173`). A difference the
firmware can see is a value of the die's facts that its block reads (`UppRevFacts`, `Lead3MegacellFacts`,
`TikuRevFacts`), never a branch on the die's id. A contested value is a candidate:

```rust
asic_id: Fact::Candidates {
    values: &[(0x1131, Ev::s("survey:boards")), (0x1135, Ev::u("survey:boards"))],
    chosen: 0,
},
```

## User hardware

Connectors. A `Connector { id, kind, points, options, default, ev }`
(`src/emulator/libs/phones/ngfxe-desc/src/connector.rs`) says where each line of a socket lands: a power-chip pin, a
host port (`fbus`) or a GenIO pin. The family's (`charger-jack`, `pop-port`, `sim`, `cover`) are in
`src/emulator/libs/phones/ngfxe-products-upp/src/shared/connectors.rs`. Their ids are final: replay logs, scenarios,
skins and the apps name them. `new-product` names a board's connectors from its folder's `parts.connector` cell.

Accessories:

| Kind | Today | Model | Attached |
|---|---|---|---|
| `AccessoryKind::Pin(KeyFunction)` | charger, basic headset, SIM card | none: the board's plug key on a power-chip input | while running: `--keys`, `--plug`/`--unplug`, a scenario's `plug`, the app |
| `AccessoryKind::Model` | the 3220's Fun Shell, the 5140's GPS shell, at `cover` | `ngfxe-part-input`'s `cover` | when the phone is made: `--fit cover=fun-shell` |
| `AccessoryKind::Identified { class, ty, version }` | identified headset, loopset, handsfree, car kit, music stand, at `pop-port` | `ngfxe-part-input`'s `aci` | while running on a phone with the Pop-Port's line (`--fit pop-port=empty`, as the apps make every phone), or when made (`--fit pop-port=car-kit`) |

An identified accessory is offered only on a build whose own table holds its identity (`Build::accessory_ids`). In the
app, whatever a person plugs in is a *Live* row of the phone's configuration, kept with the phone
(`PhoneOptions::kept_plug`).

To add an accessory of an existing kind, write a literal in
`src/emulator/libs/phones/ngfxe-products-upp/src/shared/accessories.rs` with its evidence, and list it in its
connector's `options` and in the module's tests' `ALL`. A pin accessory needs a plug key of its function on a
power-chip input among its connector's lines, at one connector only. A new kind is a variant in `ngfxe-desc`
(`ConnectorKind`, `AccessoryKind`, `KeyFunction`, `CompanionPin`), with its model in its kind's part crate and a saved
section of its own ([state and saves](../architecture/machine.md#state-and-saves)). On the firmware, measure what the
phone reads: the line's level, an identity in the build's table. The catalogue's `tests/connectors.rs` holds every
board to the rules. A PC on the cable or infrared is a [host link](../architecture/apps.md#host-links), not an
accessory.

Battery packs. A `BatteryPack { name, capacity_mah, r_int_mohm }` is a literal in `ngfxe-parts`' `power` module:
its capacity from its manual, its internal resistance chosen `[S]`, its item in the catalog's `hardware.yaml`. A
board's `battery` reaches the machine digest, so a change re-pins the board.

## What a change touches

The highest level that is new decides the cost: a phone of a modelled family is data, a family is crates
([data, not code](../architecture/overview.md#data-not-code)). Where each fact goes:
[the catalogue's table](../../src/emulator/libs/phones/README.md#where-a-fact-goes).

| Change | Touches |
|---|---|
| a new board of a known product | `ngfxe-products-<family>` only ([a board revision](#a-board-revision)) |
| a new product | `ngfxe-products-<family>` and `cargo xtask gen products` ([a new phone](#a-new-phone)) |
| a silicon revision of a known SoC | `ngfxe-parts`, the node crate's `REVISIONS`, the family's `Capabilities::silicon`; the `ngfxe-ip-*` crate of a block that reads a new value ([a SoC revision](#a-soc-revision-the-node-has-no-row-for)) |
| a part with a known register map | `ngfxe-parts`: a literal naming the existing model by key, with the measurement that justifies it (`UEMK_4_4` names `uemk-edge`: the 03.10 build's `uem_bits[]` table is byte-identical to the model's) |
| a new kind of part | `ngfxe-desc`, shared by every family (a `PartRef` variant, its type in `src/part/`, an attachment point such as `upp::UppPoint`); its literals in `ngfxe-parts`; its attachment in each node crate that can take it |
| a part whose behaviour the firmware can see differ | its `ngfxe-part-*` or `ngfxe-pmic-*` crate, the node crate's attachment point, the literal's `ModelKey` |
| a new SoC reusing known IP | a new `ngfxe-node-<soc>` crate ([its layout](adding-a-processor.md#a-node-crates-layout)); `ngfxe-desc` (`SocKind` and `SocFacts` variants, the attachment points); `ngfxe-assembly` (its feature `node-<slug>` and an arm in `AnyNode`, `NodeKnobs` and each dispatch on `SocKind`); the family's `Capabilities`; new `ngfxe-ip-*` modules for new blocks |
| a new ISA | a decoder crate and a core crate ([adding a processor](adding-a-processor.md)) |
| a new family ([families](../architecture/phones-as-data.md#families)) | a feature in `ngfxe-catalogue` selecting its products crate (crates, never behaviour: [the family-feature rule](../architecture/overview.md#family-feature-rule)) and one of the same name in `ngfxe-assembly` bundling its node crates; the products crate with its `Capabilities`; its pairings' package rule (a lay procedure, in `Capabilities::procedures`) and an identifier for its images |

A model key runs only where its family's `Capabilities::models` lists it, and `CATALOGUE.model_keys()` lists every key
the catalogue uses. The node crate resolves each key it attaches through its own table (`ngfxe-node-upp`'s
`capabilities::model_keys`), as the catalogue cannot see model crates ([the descriptor rule](../architecture/overview.md#descriptor-rule)); the
assembly's `tests/capabilities.rs` holds that table to the family's list.
