<!-- SPDX-License-Identifier: MPL-2.0 -->

# Adding a phone

How to add a new phone, a board revision or user hardware to a family the emulator models, and what each change
touches. This page is for contributors.

The family is `upp`, Nokia's DCT-4 phones on the UPP8M chip, with its products in `ngfxe-products-upp`. The families
`tiku` (the 6230), `wd2` (the 6600 and the 7610) and `upp-omap1` (the 7710 and the 9500) are each behind a feature of
that name.

A phone whose chips the family does not all model needs a part model, a SoC revision or a family first
([data, not code](../architecture/overview.md#data-not-code)). A new core has [its own guide](adding-a-processor.md).
The words used here are [the overview's](../architecture/overview.md#words).
[The command line](running-ngfxe.md#the-command-line) says how to get `ngfxe` and run a phone with it.
[Where things are kept](running-ngfxe.md#where-things-are-kept) says which folders hold your firmware and the cache.

On this page:

- [The rules throughout](#the-rules-throughout)
- [A new phone](#a-new-phone): its catalog folder, skeleton, boards, builds, skin, limitations and checks
- [A board revision](#a-board-revision), and
  [a SoC revision the node has no row for](#a-soc-revision-the-node-has-no-row-for)
- [User hardware](#user-hardware): connectors, accessories and battery packs
- [What a change touches](#what-a-change-touches)

## The rules throughout

- A phone is data: its product folder, part literals in `ngfxe-parts`, a skin in the assets, its builds' test facts
  and goldens. No code of the catalogue, the machine, the session, the apps, the factory, xtask or a trial changes.
- Every hardware value is a `Fact` with its evidence
  ([facts with evidence](../architecture/phones-as-data.md#facts-with-evidence),
  [evidence tags](../../CONTRIBUTING.md#evidence-tags)).
  - `Fact::c` is confirmed: read in a document or the firmware, or seen in a run.
  - A literal shared with another phone cites the measurement that shows the two are the same. A reuse nobody
    measured is `[D]`.
  - Sources that disagree make a `Fact::Candidates`, never a guess.
- No firmware bytes in the repository:
  - a product folder holds names, sizes and SHA-256 digests;
  - the dies stay in your cache;
  - goldens are hashes.

## A new phone

### Its catalog folder first

`new-product` reads the product's folder in
[the product catalog](../architecture/phones-as-data.md#the-product-catalog): its `facts.yaml`, written by hand, and
its `builds.yaml`, from the firmware census (`ngfxe-fw census`). The folder is
`src/product-catalog/data/<generation>/<model>-<slug>/`, and the 5140's is `dct4/5140-npl5`.

1. Fix a missing fact in the folder first.
2. Run `cargo xtask catalog gen`.

A product type out of the implementation scope is refused: a CDMA or TDMA radio, the `juno` family, a car phone or a
terminal.

### Ask the tool, then write the skeleton

```sh
cargo xtask new-product <designator> --dry-run
cargo xtask new-product <designator>
```

1. Run the dry run. It prints the files it would write and what the folder names that ngfxe does not model (a node
   line, the main SoC, the power chip).
2. Add those first, as a part model or a [SoC revision](#a-soc-revision-the-node-has-no-row-for).
3. Run the second command. It writes `src/emulator/libs/phones/ngfxe-products-upp/src/products/<slug>/` and runs
   `gen products`, `gen crates` and `gen ts`.
4. Add the `aliases` the folder lists.

The files the second command writes:

| File | The skeleton |
|---|---|
| `mod.rs` | `pub static PRODUCT`: the identity and radio systems, what the phone can do (not read yet), and the firmware pairing (the designator the MCU image spells, the landmark set `SetKey("dct4")`, the DSP rule `DspDefaults::All(DspImpl::Lle)`, no package rule); no board, no build |
| `content.rs` | empty until a build is verified |
| `machine-digests.tsv` | a header, no rows |

The 7250i's
[`products/nhl4jx/mod.rs`](../../src/emulator/libs/phones/ngfxe-products-upp/src/products/nhl4jx/mod.rs) is the
example to follow.

`--parent P` writes a regional twin that shares its parent's builds. `--synthetic --family F` writes a product no
folder holds, for a test.

### Boards, parts and the pairing

Write one `Board` per HWID range, from the parts list and the service bulletins. Its `id` is `<slug>-<HWID>`, or
`<slug>-r1` where no HWID is printed. It has one node, id `upp`:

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
    poses: &[],                                   // a phone that opens and closes, or is held sideways
};
```

Parts sit at their points (`Attach::Upp(UppPoint::…)`).

- A part the family lacks is a literal in `ngfxe-parts`, never in a product.
- A part the family models under another number names that model by key, with the measurement:
  `model: Fact::c(ModelKey("uemk-edge"), "…")`. One the firmware sees behave differently is a model of its own.
- A literal two products share moves to the products crate's `src/shared/`, with the measurement that proves it.
- A monochrome display's module says how its glass looks ([below](#a-monochrome-displays-glass)).

The firmware pairing ([products](../architecture/phones-as-data.md#products)) has:

- the designator as the image spells it;
- its `PackageRule`, how a firmware package (the installer Nokia shipped for a release) is read and laid into flash by
  one of [the factory's lay procedures](../architecture/phones-as-data.md#the-factory);
- its landmark set, by key in `ngfxe_fw_mcu::sig::BUILTIN`;
- its DSP rule, `All(Lle)` for a new product, so a build nobody verified runs the DSP's own code.

Beside it is the product's reference variant: the product code (a sales package, with its language and content packs)
the reference die is built with.

The product also says whether its phone has multimedia messages, Java, a browser and files, whether its browser reads
HTML and whether some pages close it by themselves, where its menus take cell broadcasts, which special texts it takes
and whether it shows a flash text as it comes, the last two each tried on it, and which of its contacts, messages,
calendar and calls it gives a computer over the cable (`abilities`), each a fact with its basis. The apps leave out what
a phone can never use, and a new phone whose browser reads only WAP pages, or closes by itself on some, starts with page
conversion on. The network's operator sends a phone without a browser no settings. What is not read yet counts as able;
a menu's place, special texts and flash texts that are not known are not offered.

Before a value is `Fact::c`, read it in the firmware or run it:

- the tables a shared literal rests on;
- the GenIO lines;
- the external RAM window;
- the panel driver;
- the DSP program and mailbox layout;
- the reference variant's packs.

List the boards in `PRODUCT.boards` and the pairing's `boards` in order of preference. Without `--board`, a build runs
on the first board of its pairing it is legal on. There is no other default.

#### A monochrome display's glass

Both apps paint a monochrome display as its real glass looks, from values that belong to the display's part (`glass` of
its `PanelPart`, in `ngfxe-parts/src/panels.rs`). A colour display has none.

| Value | What it says |
|---|---|
| `pitch_um` | the size of a cell, across and down, in micrometres. Cells may be taller than wide |
| `round_um` | how much glass the window shows round the cells: left, top, right and bottom, in micrometres |
| `unlit`, `lit` | the colours of the empty glass and of a dark cell, with the phone's light off and on |
| `line_um` | the clear line between two cells |
| `shadow` | the dark cells' shadow on the glass behind them: how far right and down it lies, how soft it is, how much light it takes |
| `grain` | how uneven the empty glass is |
| `own_light_pct` | how much of the phone's own light shows the shadow and the grain |
| `clear_permille` | how much darker an empty cell is than the glass round the cells while the phone is on, so that the field of cells just shows |

The last five are the part's `detail`, which the *Realistic LCD* switch turns off and its *Strength* scales. At 100 %
they are drawn as given. At another strength the lines, the darker field of cells and the light the shadow takes are
that much weaker or stronger, though the shadow never takes more than the part's own deepest. The grain follows up to
150 %. `..DETAIL_ORDINARY` fills in an ordinary glass for what nobody has measured. A part names only what is known of
its own, each value with its source.

They are read off photos of real phones, with the light counted linearly (undo the sRGB curve first) and as a share of
the empty glass's light beside the place:

- The line: take a close, sharp photo of a dark bar or a thick letter, lay its cells over one another and average them.
  The line is the light that comes through in a cell's last column and row.
- The shadow: see how the light rises again beside and below a thick letter. A photo's shadow depends on its lamp and
  is often wider than the gaps in small text. Start from the ordinary values, and go towards the photo only while
  small text stays clear.
- The grain: measure how much the light varies over an empty, evenly lit piece of the glass. Take off the camera's own
  noise, measured on a smooth piece of the case.
- The empty cells: at many places along the edge of the field, fit a straight line to the light on each side and take
  the step between the two. Use the middle one.

Then look at the result on one sheet, at 100 %. It shows the phone's picture at two to eight screen pixels a cell, each
unlit, half lit and lit, with the detail and without:

```sh
ngfxe run IMAGE --steps 400M --screenshot ../frame.png --shot-scale 1
cargo run --release -p ngfxe-app-driver --example glass_sheet -- ../frame.png nhm7-0801 ../sheet.png
```

The sheet shows the firmware's screen, so it is written only outside the checkout. `blur=80` or `shadow=60,120` after
its name tries another value without a change to the part. If you notice the detail before the text, it is too strong.
A test refuses values that cannot look right (`ngfxe-catalogue/src/face.rs`).

### Pin the boards

```sh
cargo xtask new-product <designator> --pin
```

This builds xtask with your boards and writes each new board's
[machine digest](../architecture/phones-as-data.md#stable-ids-and-the-machine-digest) to `machine-digests.tsv`.

A row that differs is refused. `--pin --repin` moves it, and the commit names the value that moved.

### Add a build and verify it

```sh
cargo xtask new-product <designator> --build <version>
```

This adds an `Unverified` build, its identity and DSP program from `builds.yaml` (the 5140's 3.17 is `npl5-v0317`).

Any build runs without a row. A row is for a build this project verifies
([builds and dies](../architecture/phones-as-data.md#builds-and-dies)), written as its columns in
`shared::builds::Verified`.

A build is `Verified` when its dies and goldens are pinned and, on the DSP's own code, it:

- boots to idle;
- takes keys;
- makes and takes calls;
- plays tones;
- sends and takes texts;
- opens a GPRS session. On a phone without GPRS, such as the 2300, this point reads *not offered*: the apps leave out
  its internet row, and [its page](../reference/phones.md) says it has no packet data.

To verify a build:

1. Its files: `ngfxe library index` hashes your firmware files. Where a computer keeps them is its own index, never
   the product file.
2. Its dies: `ngfxe factory build <build>` builds the reference die from the package and the product file (`.pm`, the
   phone's factory data), and `ngfxe factory build <build>-bare` from the package alone. Where the build's pins name no
   product file (the 3220's 06.22, the 5140's 3.17, the 3100's 3.10, the 8310's 6.20 and the 6020's 5.22 and 3.52), its
   reference die is laid from the package alone, and `<build>-bare` names that same die.
   [The firmware you bring](running-ngfxe.md#the-firmware-you-bring) says where a product file comes from.
3. Its pins, `BuildPins`:
   - the package and the product file, if any, by name, size and SHA-256, and the decrypted MCU image by size and
     SHA-256 (as the factory's `stamp.json` records them);
   - the variant's own package, where the one with the main image lacks it (a version's later packages may hold
     variants alone);
   - the members the reference variant takes;
   - the board.
4. Its content caps in `content.rs`, measured on the die:
   - its folders (`ngfxe-fw fs list`);
   - each content kind installed by cable (`ngfxe run --install`) and by infrared, and read back;
   - its size limits, read in the firmware.
5. Its status, `BuildStatus::Verified`:
   - the dies' SHA-256s (`ngfxe factory build --json`);
   - the DSP they were recorded on;
   - the golden shard of its menu set (the screen hashes of every build that walks those menus), named in the
     phone's own module. Only a set that two phones walk is named in `shared/builds.rs`: the 7250i walks the
     6610i's menus, `rm37`.
6. Its scenario goldens:
   1. Run `ngfxe scenario record`. It runs the menu set's scripts (`tests/scenarios/menus/`) and writes the frames
      and an `index.html` outside the tree.
   2. Look at them.
   3. Run `ngfxe scenario accept`. It writes the shard under `tests/golden/scenarios/upp/`.

   Its table in `tests/scenarios/builds.toml` names its `menus`.

   The menu set also walks the internet row (`tests/tests/internet_row.rs`, which takes every build):

   - `inet-deck`, a page typed into *Go to address*;
   - with Java, `ota-hello` and `app-hello`, an app taken over the air from the operator and from a site;
   - with Java, `app-jnet`, Net test taken from a site and let on the network as often as it asks.

   The row's trial gives the phone the packet data the apps give it, and holds each cell to the step it was measured
   to end at (`ngfxe-trial-builds`' `src/upp.rs`).
7. Its test facts: a row in the trials' build table, `tools/testkits/ngfxe-trial-builds/src/upp.rs`, each fact with
   where it was measured. A trial that needs a fact nobody measured skips the build.
8. The recordable goldens (such as `tests/golden/build-table.tsv`):
   1. Run the trials with `NGFXE_TRIAL_RECORD` set to a folder outside the repository.
   2. Read the rows.
   3. Commit them.
   4. Run `cargo xtask gen ts`.

A change to what a verified build shows is a [golden move](../../CONTRIBUTING.md#golden-moves).

### Skin, limitations, checks

#### Skin

Without a skin, the phone is [drawn from its board](../architecture/apps.md#the-drawn-phone). Compare the drawn front
with the picture of the phone in its user guide: every key is there, about where the guide has it.

- A key that is not at its usual place gets one in the board's key set (`Keypad.places`), with its evidence. So does each
  key beside a wide display and each key of a keyboard, which is given by rows and by eighths of a letter's key.
- `Keypad.nav` says how the navigation key moves: one pad for the four directions, a stick, or neither. On a pad and a
  stick one finger can go from a direction to the next [without lifting](../architecture/apps.md#the-navigation-key).
- `Keypad.power` says what the power key switches: the whole phone, as on nearly every one, or its telephone alone. Where
  the phone's software takes no notice of a key in one of its positions, that position names it (`Pose::unanswered`).
  The apps then move the phone into the first position that answers the power key when a person switches its telephone
  on, and back again.
- `Keypad.second` says whether the phone's software reads a key that is pressed while another is down, and if it doesn't,
  how long a press is a short one there. Type nine digits on the idle screen with `ngfxe run --keys`, each pressed before
  the last is up, and count them; then hold `0` for longer and longer, until it does something else.
- `Keypad.typing` says what a keyboard types: each key's sign alone, with Shift and with the key for the third signs, in
  the software's language. With it the computer's keyboard types by the character
  ([the computer's keyboard](../architecture/apps.md#the-computers-keyboard)).
- A key no phone had before gets a row in the page's list of keys (`src/model/skin/keys.ts`: its name, its usual place,
  its sign or its label) and a line in `keymap.ini`: under `[keys.keyboard]` for a keyboard's, which count while the
  phone's position gives a person the key (`Pose::keys`), else under `[keys]`. A keyboard's key needs none where the
  computer has one of the same name (`kb-a`, `kb-tab`).

A skin is a package in the assets ([adding a skin](adding-a-skin.md)). The product's `default_skin` names it
(`nhl-4jx/green`: the package, then the look).

#### Known limitations

- A fact the documents leave open is `Fact::Unknown`, with its reason.
- A part recorded and not modelled is said in the product module's docs.
- A model below its target fidelity has a row in [the known limitations](../reference/known-limitations.md), held to
  the code by `cargo xtask check-debt`.

#### What nothing models yet

`ngfxe run --coverage` ends with a table to steer a bring-up by:

- each register no model answers, each read a default answered and each address no block decodes, most-read first,
  with the pc that first reached it;
- then a row per block.

`--coverage-out FILE` writes every row, sorted, so two runs compare line by line.

#### The checks

These checks are all in [the gate](../../CONTRIBUTING.md#the-gate) (`cargo xtask validate`):

| Check | Catches |
|---|---|
| `gen products --check`, `gen crates --check`, `gen ts --check` | a generated file not regenerated |
| `check-facts`, `check-no-model-names` | a bare hardware value; a product name or HWID outside the products crates, in Rust or TypeScript |
| `ngfxe-catalogue`'s tests (`tests/product_catalog.rs`, `tests/machine_digest.rs` …) | ids, citations, the product against its catalog folder, every board pinned |
| `ngfxe-assembly`'s `tests/boards_assemble.rs`, `tests/capabilities.rs` | every board builds its machine from what its family declares |
| the trials (`tests/tests/build_table.rs`, the scenario tiers) | the build table and the screens against their goldens |

## A board revision

A board revision is a new HWID range of a product already written, where a service bulletin replaced a part with
another the family models.

Write:

- a new `Board`, id `<slug>-<HWID>`, frozen once registered. It is hashed into the configuration id of every phone a
  person keeps.
- its HWID: `hwid: Fact::c(HwidRange::one("1465"), "…")`, or `HwidRange { first, last }`. Write it first in the
  catalog folder's `boards.hwid` cell, which the lints read, then run `catalog gen`.
- its parts: the previous board's literals by reference, the changed position a literal of its own, in a node of its
  own.
- its bulletins: each an `Ev` saying old → new by position, code and marking, cumulative.
- a minimum build, where the bulletin sets one:
  `Legality::min_sw(ImageRole::Mcu, Some(PartRef::Mem(&combo::COMBO_4347029)), "4.63", ev)`. An older build runs on
  the first board it is legal on.
- its place, appended to `PRODUCT.boards` and the pairing's `boards`.

The resolver never picks a board by HWID. The HWID appears in refusals and in the board's name.

Interchangeable parts at one position are `Fitment::Alternatives { parts, default, ev }`, such as the RH-20's panels
(`--lcd` picks one). A die missing from a package is `Fitment::NotFitted`.

A part the firmware cannot tell from a modelled one is recorded in `bulletins` and runs as the part it replaces (the
7250i's UEMK 4376001 as UEMK 4370825).

Then:

1. Write what a changed part changes in the machine as a value of the board. The 7250i's HWID 1465 memory has a
   2 MiB RAM window, the earlier boards' 1 MiB.
2. Run a build on the new board.
3. Pin it.

HWIDs, legality and bulletins do not reach the machine digest. A changed part does, and a changed part literal moves
every board that fits it (each re-pinned with `--repin`).

A new board also joins the section shapes' golden, `tests/golden/schema/shapes.tsv`, recorded again with
`NGFXE_TRIAL_RECORD`.

### A SoC revision the node has no row for

A SoC revision runs only when three agree:

- its `SiliconRev` in `ngfxe-parts`' `upp` module (its id, marking, code, process, package and `UppRevFacts`);
- a row in the node crate's `REVISIONS` (`src/emulator/libs/nodes/ngfxe-node-upp/src/capabilities.rs`), with the
  evidence that the line's blocks serve it;
- the family's `CAPABILITIES.silicon` (`src/emulator/libs/phones/ngfxe-products-upp/src/lib.rs`).

`ngfxe-assembly`'s `tests/capabilities.rs` holds them equal. A revision without them is refused in words, never built
as another die of its line.

A second package of one chip marking adds the package to the id (`upp8m-v3.5-pbga173`). A difference the
firmware can see is a value of the die's facts that its block reads (`UppRevFacts`, `Lead3MegacellFacts`,
`TikuRevFacts`), never a branch on the die's id. A contested value is a candidate, as the 6220's A-die NOR's
identity is (`ngfxe-parts`' `nor` module):

```rust
jedec: Fact::Candidates {
    values: &[
        (JedecId { mfr: 0x00EC, dev: 0x22F8, ext: 0x701D }, Ev::s("survey:boards (chosen)")),
        (JedecId { mfr: 0x00EC, dev: 0x22F8, ext: 0x7011 }, Ev::s("survey:boards (the 04.07 pair)")),
    ],
    chosen: 0,
},
```

## User hardware

### Connectors

A `Connector { id, kind, points, options, default, ev }` (`src/emulator/libs/phones/ngfxe-desc/src/connector.rs`)
says where each line of a socket lands: a power-chip pin, a host port (`fbus`) or a GenIO pin.

- The family's connectors (`charger-jack`, `pop-port`, `sim`) are in
  `src/emulator/libs/phones/ngfxe-products-upp/src/shared/connectors.rs`. One that a single phone has is in its
  folder's `connectors.rs`: the 3220's and the 5140's `cover`.
- Their ids are final. Replay logs, scenarios and the apps name them.
- `new-product` names a board's connectors from its folder's `parts.connector` cell.

### Accessories

| Kind | Today | Model | Attached |
|---|---|---|---|
| `AccessoryKind::Pin(KeyFunction)` | charger, basic headset, SIM card | none: the board's plug key on a power-chip input | while running: `--keys`, `--plug`/`--unplug`, a scenario's `plug`, the app |
| `AccessoryKind::Model` | the 3220's Fun Shell, the 5140's GPS shell, at `cover` | `ngfxe-part-input`'s `cover` | when the phone is made: `--fit cover=fun-shell` |
| `AccessoryKind::Identified { class, ty, version }` | identified headset, loopset, handsfree, car kit, music stand, at `pop-port` | `ngfxe-part-input`'s `aci` | while running on a phone with the Pop-Port's line (`--fit pop-port=empty`, as the apps make every phone), or when made (`--fit pop-port=car-kit`) |

An identified accessory is offered only on a build whose own table holds its identity (`Build::accessory_ids`). In the
app, whatever a person plugs in is a Live row of the phone's configuration, kept with the phone
(`PhoneOptions::kept_plug`).

To add an accessory of an existing kind:

1. Write a literal in `src/emulator/libs/phones/ngfxe-products-upp/src/shared/accessories.rs`, with its evidence.
   One that a single phone takes goes into that phone's folder: the 3220's Fun Shell is in
   `products/rh37/accessories.rs`.
2. List it in its connector's `options`.
3. Add its id to the list in the shared module's test, which collects the accessories from the boards.

A pin accessory needs a plug key of its function on a power-chip input among its connector's lines, at one connector
only.

A new kind is a variant in `ngfxe-desc` (`ConnectorKind`, `AccessoryKind`, `KeyFunction`, `CompanionPin`). It has its
model in its kind's part crate, and a saved section of its own
([state and saves](../architecture/machine.md#state-and-saves)). On the firmware, measure what the phone reads: the
line's level, an identity in the build's table.

Notes:

- The catalogue's `tests/connectors.rs` holds every board to the rules.
- A PC on the cable or infrared is a [host link](../architecture/apps.md#host-links), not an accessory.

### Battery packs

A `BatteryPack { name, capacity_mah, r_int_mohm }` is a literal in `ngfxe-parts`' `power` module:

- its capacity from its manual;
- its internal resistance chosen `[S]`;
- its item in the catalog's `hardware.yaml`.

A board's `battery` reaches the machine digest, so a change re-pins the board.

## What a change touches

The highest level that is new decides the cost. A phone of a modelled family is data, and a family is crates
([data, not code](../architecture/overview.md#data-not-code)).
[The catalogue's table](../../src/emulator/libs/phones/README.md#where-a-fact-goes) says where each fact goes.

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

A model key runs only where its family's `Capabilities::models` lists it. `CATALOGUE.model_keys()` lists every key the
catalogue uses.

The catalogue cannot see model crates ([the descriptor rule](../architecture/overview.md#descriptor-rule)). So the
node crate resolves each key it attaches through its own table, `ngfxe-node-upp`'s `capabilities::model_keys`. The
assembly's `tests/capabilities.rs` holds that table to the family's list.
