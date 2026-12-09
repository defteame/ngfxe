<!-- SPDX-License-Identifier: MPL-2.0 -->

# Phones as data

Where a phone's facts live and what reads them. A phone (a product such as the Nokia 6220) is data: typed Rust
constants for its boards, the parts on them and the firmware that may run on them. A family (the phones built
around one main chip line) is crates: the models of that line's chips and the code that wires them into a machine.
Adding a phone of a modelled family adds data and no model code ([data, not code](overview.md#data-not-code)).

Six crates in `src/emulator/libs/phones/` hold every hardware fact the emulator runs on
([the list](../../src/emulator/libs/phones/README.md)).

Product names stay in the code that may spell them ([the model-names rule](overview.md#model-names-rule)). No model crate depends on these
([the descriptor rule](overview.md#descriptor-rule)): a node crate reads a resolved board and fills its models' plain configurations.

## Families

A family is a cargo feature of `ngfxe-catalogue` and `ngfxe-assembly` that selects its crates: its products crate,
its node crate and the chip models the node composes. A feature selects crates, never behaviour
([the family-feature rule](overview.md#family-feature-rule)). Each family declares what its crates model as data (its products crate's
`CAPABILITIES`: SoC lines, die revisions, cores, DSPs, power chips, part models, radio bands, lay procedures), and the
catalogue refuses in words a board that needs something no enabled family models (`ngfxe_catalogue::modelled`).

| Family | Status |
|---|---|
| `upp` | built, on by default: the DCT-4 phones on the UPP8M chip line |
| `tiku` | built, in no default bundle, being brought up: the 6230 (`ngfxe-products-tiku`: three boards sharing one key set), run by `ngfxe-node-tiku` over the blocks of `ngfxe-ip-tiku` and `ngfxe-ip-wd2` and those it borrows from `ngfxe-ip-upp` and `ngfxe-ip-lead3` |
| `wd2` (DCT-4), `rap` (BB5), `mad` (DCT-3) | not built: their boards exist only as [sketches](#the-sketches) |

A new family adds crates (a node crate, a products crate, models for the chips the project lacks) and one arm at a few
dispatch points: a variant in the descriptor types, a line in the catalogue's family list, an arm in
`ngfxe-assembly`'s node dispatch.

## The descriptor vocabulary

`ngfxe-desc` holds types, their accessors and readers by role, and the machine digest's encoding; no data and no
machine behaviour (`cargo doc -p ngfxe-desc`). From the chip outward: cores (`CoreKind`, `DspKind`), SoC lines and die
revisions (`SocKind`, `SiliconRev`), power chips (`CompanionPart`), other parts (`PartRef`), boards (`Board`, `Node`,
`Part`), products (`Product`, `FirmwarePairing`), builds (`Build`, `BuildStatus`).

A board is one circuit-board revision, known by its HWID range. It has one or more nodes (an SoC with its power
chip and its attached parts), the links between them, a clock graph, its radio bands, its key set, its battery and its
connectors, and its legality: the minimum MCU software a service bulletin requires. A part sits at a role (a
flash chip select, the RAM interface, a display, the camera port); its `Fitment` is one part, interchangeable
alternatives (which one a unit carries is that unit's state), or nothing. A connector (the Pop-Port, a charger jack,
the SIM holder) and the accessories it takes follow [MAME](https://www.mamedev.org)'s slot devices.

Readers ask by role (`Attach::role()`), and ask a companion chip what its setup and pins answer
(`CompanionSetup::light_routing`, `CompanionPin::is_accessory_line`), never by a family's types. A family's own facts
sit behind enum variants (`SocFacts::Upp`), so no shared struct carries one family's field
([the chip-names rule](overview.md#chip-names-rule)).

### Facts with evidence

Every hardware value is a `Fact<T>`:

- `Fact::Known(value, ev)`, written `Fact::c` (measured), `Fact::d` (derived), `Fact::s` (chosen), `Fact::u` (a
  placeholder whose evidence says why) or `Fact::r` (from a facts-only source);
- `Fact::Candidates`: the sources disagree, each candidate keeps its evidence, and one is chosen;
- `Fact::Unknown(why)`: a machine that needs it refuses.

`Ev` is a tag and a citation. The tag is one of `C`, `D`, `S`, `U` and `R`
([evidence tags](../../CONTRIBUTING.md#evidence-tags)), with no class and no `W`, because the citation says where the
fact was read by its namespace (`Cite::names_source`): an id of the product catalog's `sources.yaml` (`doc:…`, or
`web:…` for a public page) or of ngfxe's own (`src/emulator/data/sources.yaml`: `survey:boards`), the catalog itself, or
ngfxe's own code and tests (`ngfxe:`). `cargo xtask check-facts` refuses a bare hardware value in `ngfxe-desc`,
`ngfxe-parts` and the products crates. `ngfxe-catalogue`'s `tests/descriptors.rs` destructures every descriptor type, so
a new field fails to compile until it is classified, and checks that every fact cites a source or says why it is
unknown.

## Part literals

`ngfxe-parts` holds the parts boards fit, never products: the UPP8M and TIKU die revisions, the UEM power chips,
memories (NOR, RAM, combined chips, NAND), panels, cameras, and the IR, FM, power, RF, sensor, wireless, USB and audio
parts. A literal two boards share says why, with the measurement. A part names the model that answers for it by a
`ModelKey`, which the node crate resolves: the catalogue cannot see model crates.

A part's values are split between its literal and its model. A part literal holds what boards, the catalogue and the
tools read of the part: its identity, its Nokia codes, its sizes, its `ModelKey`, and the parameters of a generic model
that other readers use too (a NOR die's geometry, timing and JEDEC ids), each a `Fact`. What one model answers with,
part by part, is that model's: a variant table in the model crate keyed by the `ModelKey` (`ngfxe-part-display`'s panels
in `src/panel.rs`, `ngfxe-part-camera`'s accelerators in `src/camhwa.rs`), each value tagged [C], [D] or [S] in its
comment. A model crate holds no `Fact` (the descriptor rule), so `check-facts` does not read those tables.

## Products

A products crate holds one folder per product, `src/products/<slug>/`, named by the type designator's slug (`RH-20`
becomes `rh20`):

- `mod.rs`: the product;
- `content.rs`: what each verified build takes as content (transports, routes, folders, limits);
- `machine-digests.tsv`: each board's pinned [machine digest](#stable-ids-and-the-machine-digest);
- a table of the product's own that no other product takes, as a module named for what it holds (the 5140's
  `profile.rs`, the 6230's `keypad.rs`).

A product file states its identity (designator, names, aliases, and a `parent` for a regional twin that shares its
builds, after MAME's parent and clone sets); its boards, one per HWID range, in order of preference; its firmware
pairing (the designator its images spell, the package rule, the landmark set, the DSP rule); its
[builds](#builds-and-dies); its radio systems; and its default skin in the assets. No machine reads the content
caps or the default skin; the apps do. What a family's products share is in the products crate's `src/shared/`, each
literal naming the boards that take it and the measurement that justifies the sharing.

| Product | Boards | Builds (status) | Lay procedure | Default skin |
|---|---|---|---|---|
| Nokia 6220, RH-20 | `rh20-0901`, `rh20-0910`, `rh20-0913` | MCU 04.08, 06.34 (Verified) | `dct4` | `rh-20/grey` |
| Nokia 6610i, RM-37 | `rm37` | MCU 03.10, 04.10, 04.20, 04.40 (Verified) | `dct4` | `rm-37/blue` |
| Nokia 3220, RH-37 | `rh37-6253` | MCU 06.22 (Verified); 04.94, 03.30 (Unverified) | `dct4-image` | `rh-37/blue` |
| Nokia 5140, NPL-5 | `npl5-r1` | MCU 03.17 (Verified) | `dct4-areas` | `npl-5/blue` |
| Nokia 7250i, NHL-4JX | `nhl4jx-1040`, `nhl4jx-1455`, `nhl4jx-1465` | MCU 05.41 (Verified) | `dct4` | `nhl-4jx/green` |
| Nokia 6230, RH-12 (`tiku`) | `rh12-0660`, `rh12-0700`, `rh12-0720` | eleven, MCU 03.14 to 05.50 (Bringup) | `dct4-tiku` | `rh-12/graphite` |

`cargo xtask gen products` writes the generated block of each products crate's `src/lib.rs` (the module list,
`PRODUCTS`, `MACHINE_DIGESTS`). `cargo xtask new-product <designator>` writes a product's folder from its catalog
folder: its identity and pairing, no board, no build. The steps: [adding a phone](../guide/adding-a-phone.md).

### The sketches

`ngfxe-products-sketches` holds seven sketches of families not built yet: the 6600, the 9500 Communicator, the 3310,
the 5110, the 5500, the N70 and the 5800. The 9500 and the N70 each pair a modem node (`cmt`) with an OMAP1
application processor (`ape`). Written from the product catalog with the same types, they prove the vocabulary can
describe those boards. They are never registered: only the catalogue's tests read them, and its `tests/sketches.rs`
checks that every sketch board is refused, with its reason.

## The catalogue

`ngfxe-catalogue` is the only door to the products crates ([the products rule](overview.md#products-rule)): every other reader asks its
`CATALOGUE`, which holds the enabled families' products, boards, pairings and builds in a fixed order.

The resolver, `resolve(identity, board)`, takes an image's identity (its designator and version, read by
`ngfxe-fw-mcu`) and an optional `--board`. It finds the pairing, then the first board in the pairing's order that the
build is legal on; there is no other default board. A refusal says why, in words. A build that serves several products
is resolved by the product that owns the chosen board, else by a product-type hint, else refused as ambiguous. The
other readers (a board's face, its DSP slots, the table of what this ngfxe runs) read parts by role
(`cargo doc -p ngfxe-catalogue`).

## Builds and dies

A build is one software release of a product, named by the version its main (MCU) image carries. A `Build` lists
its variants (sales packages: a product code with its language and content packs), its content caps, its DSP
programs, and its pins: the package and the product file by name and SHA-256, and the board its reference die is
laid on.

| `BuildStatus` | Meaning |
|---|---|
| `Bringup` | being brought up; its recorded results are kept apart |
| `Unverified` | resolvable and laid by the factory; no trial runs it |
| `Verified` | has a reference die (by SHA-256), recorded scenario results under `tests/golden/scenarios/upp/`, and the DSP both were recorded on |

A build of a modelled product that no product file lists still resolves and runs, as an unverified build. Which DSP a
run uses: [processors and the DSP](processors-and-dsp.md#which-runs-by-default).

A die is a build and a variant laid on a board: the factory-fresh flash image a phone starts from, `final.nor`. Its
id is the build's id, with the variant's slug for a variant other than the reference one, and `-bare` for a die laid
without a product file (`ngfxe_catalogue::ids`).

### The factory

`ngfxe-emu-factory` makes a die from a person's own firmware package. It derives a recipe from the catalogue, unpacks
the package through the firmware tools' facade `ngfxe-fw-facade` (the installer is opened, never run) and runs the
lay procedure the product's package rule names (`PackageRule::procedure`): where in the flash each image goes, and
which boots and factory commands the phone is run through, each stage an emulator session.

| Procedure | For |
|---|---|
| `dct4` | boots the phone once to unpack its content, lays the language pack, sets the factory state and switches off |
| `dct4-image` | packages whose image puts its content at an address of its own: lays everything where the image's layout says, then sets the factory state the same way |
| `dct4-areas` | `dct4` for packages whose containers place the flash areas elsewhere |
| `dct4-tiku` | a TIKU build (the 6230's): the package's own first boot, both DSPs on their own code. The phone formats its erased NAND, unpacks the content pack from the flash window over the FBUS cable's request, gets the language pack over the window and a full factory set; `ngfxe factory build <build>` makes it with the feature `tiku` |

The die goes into `NGFXE_CACHE/dies/<die id>/r<N>/` as `final.nor`, beside `stamp.json`: the recipe, the inputs'
SHA-256s, the procedure's revision and the behaviour number, which key the cache. A board's other media lie beside it,
named by their slots (the 6230's NAND as `final.nand`). The factory runs natively and in the
browser (`ngfxe-web-factory`); `ngfxe factory verify` checks each cached die against its reference die.

### The library index

The repository holds no firmware. Pins name files by digest; where a computer keeps them is a data file beside its
firmware folders, never in the tree, written by `ngfxe library index` (`ngfxe-host`'s `src/library.rs`). Without it,
the factory asks for each file by its name.

## The product catalog

`src/product-catalog/data/` is an inventory of Nokia's product types of three firmware generations (`dct4/`, `bb5/`,
`dct3/`), a folder each (`dct4/6220-rh20/`): `facts.yaml` holds the type's identity, silicon, memory, parts and boards,
each statement with an evidence tag and its source; `builds.yaml` the builds a census of firmware libraries found, as
digests, names and numbers. `hardware.yaml` lists every chip and part. The pictures are in the assets
(`product-catalog/`). The catalog holds no firmware bytes and no Nokia document: the records are MPL-2.0; quoted
passages stay their authors', facts only otherwise.

The emulator's own data, `src/emulator/data/`, says of every family, node and item of the inventory how the emulator
stands with it: its status, the crate that models it or will, the code that implements it
([hardware coverage](hardware-coverage.md)).

No crate reads the catalog when it builds. `cargo xtask catalog check` holds it to its schema; `cargo xtask catalog gen`
writes its pages' tables and, from it, the firmware tools' product table
(`src/firmware-tools/libs/foundation/ngfxe-fw-kb/src/products/table.rs`), the product-name vocabulary
(`tools/xtask/src/checks/model_names/catalog.rs`), and the lists `ngfxe-catalogue`'s `tests/product_catalog.rs` checks
each registered product and sketch against. `cargo xtask gen emulation` holds the emulator's data to the catalog, the
workspace and the code. A product type's identity lives in the product catalog; what the emulator needs to run a phone
lives in the catalogue.

## Stable ids and the machine digest

Every id comes from one slug function, `ngfxe_catalogue::ids::slug`: a board id is `<slug>-<HWID>` (else
`<slug>-<pwb>` or `<slug>-r1`), a build id `<slug>-v<version>` (`rh37-v0622` is the 3220's MCU 06.22), a die id its
build's id with suffixes (`ngfxe-catalogue`'s `tests/ids.rs`).

Ids are hashed into die names, recorded results, caches and the machine's configuration hash (FNV-1a-64 of
`<board>+<silicon>+<companion>`), which snapshots carry and check on restore, so an id never changes once given. Four
boards and six builds are frozen in the form they were first hashed in (`ngfxe_catalogue::REFERENCE_BOARDS`,
`ids::FROZEN_BUILDS`): the 6220's three boards, the 6610i's `rm37` (a bare slug), and their six builds, named without
the `v` (`rh20-0408` is MCU 04.08).

A board's machine digest (`machine_digest`) is FNV-1a-64 over every value of the board that reaches the machine: its
nodes, links, clocks, bands, key set, battery and the like. No title, name or citation enters it, and an absent value
writes nothing, so renaming a type or adding an optional field moves no board; changing a value does. Each board's
digest is pinned in its product's `machine-digests.tsv` (`ngfxe-catalogue`'s `tests/machine_digest.rs`). For every board
but the four above, the digest is folded into the configuration hash and the die cache's key: a corrected hardware fact,
once re-pinned (`cargo xtask new-product <designator> --pin --repin`), makes new dies and refuses old snapshots. The
encoding: [hash folds](../formats/hash-folds.md).
