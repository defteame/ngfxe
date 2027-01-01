<!-- SPDX-License-Identifier: MPL-2.0 -->

# Phones as data

This page covers where a phone's facts live and what reads them. It is for contributors.

A phone (a product such as the Nokia 6220) is data: typed Rust constants for its boards, the parts on them and the
firmware that may run on them. A family (the phones built around one main chip line) is crates: the models of that
line's chips and the code that wires them into a machine. A phone whose parts and blocks its family already models
adds data and no model code. One that needs a part model or a block revision adds it in that part's or block's
crate, and the node crate wires it in, chosen by data, never in its product
([data, not code](overview.md#data-not-code)).

Six crates in `src/emulator/libs/phones/` hold every board, silicon, companion and product fact the emulator runs on
([the list](../../src/emulator/libs/phones/README.md)). No model crate depends on these crates
([the descriptor rule](overview.md#descriptor-rule)). A node crate reads a resolved board and fills its models' plain
configurations. Product names stay in the code that may spell them
([the model-names rule](overview.md#model-names-rule)).

## Families

A family is a cargo feature of `ngfxe-catalogue` and `ngfxe-assembly` that selects its crates: its products crate,
its node crate and the chip models the node composes. A feature selects crates, never behaviour
([the family-feature rule](overview.md#family-feature-rule)).

Each family declares what its crates model as data, in its products crate's `CAPABILITIES`: SoC lines, die revisions,
cores, DSP megacells and DSP cores, the DSP slots a stand-in is compiled into, power chips, part models, radio bands,
lay procedures and the most nodes a machine of the family holds. The catalogue refuses in words a board that needs
something no enabled family models (`ngfxe_catalogue::modelled`).

| Family | Status |
|---|---|
| `upp` | built, on by default: the DCT-4 phones on the UPP8M chip line |
| `tiku` | built, in no default bundle but in both apps: the 6230 (`ngfxe-products-tiku`: three boards sharing one key set), run by `ngfxe-node-tiku` over the blocks of `ngfxe-ip-tiku` and `ngfxe-ip-wd2` and those it borrows from `ngfxe-ip-upp` and `ngfxe-ip-lead3` |
| `wd2` | built, in no default bundle but in both apps: the 7610 and the 6600 (`ngfxe-products-wd2`: a board each), run by `ngfxe-node-wd2` over the blocks of `ngfxe-ip-wd2` and those it borrows from `ngfxe-ip-upp`, `ngfxe-ip-tiku` and `ngfxe-ip-lead3`, their software on both cores to S60's idle screen |
| `upp-omap1` | built, in no default bundle but in both apps: the 9500 Communicator and the 7710 (`ngfxe-products-upp-omap1`: one board of two nodes each), the modem run by `ngfxe-node-upp` and the application engine, an OMAP1510, by `ngfxe-node-omap1` over the blocks of `ngfxe-ip-omap`, in one [joined machine](machine.md#several-nodes) |
| `rap` (BB5), `mad` (DCT-3) | not built: their boards exist only as [sketches](#the-sketches) |

A new family adds crates: a node crate, a products crate and models for the chips the project lacks. It also adds one
arm at a few dispatch points: a variant in the descriptor types, a line in the catalogue's family list, a line in its
caps index (`src/caps.rs`) and an arm in `ngfxe-assembly`'s node dispatch.

## The descriptor vocabulary

`ngfxe-desc` holds types, their accessors and readers by role, and the machine digest's encoding. It holds no data and
no machine behaviour (`cargo doc -p ngfxe-desc`). From the chip outward:

- cores: `CoreKind`, `DspKind`;
- SoC lines and die revisions: `SocKind`, `SiliconRev`;
- power chips: `CompanionPart`;
- other parts: `PartRef`;
- boards: `Board`, `Node`, `Part`;
- products: `Product`, `FirmwarePairing`;
- builds: `Build`, `BuildStatus`.

A board is one circuit-board revision, known by its HWID range. It has:

- one or more nodes (an SoC with its power chip and its attached parts) and the links between them;
- a clock graph;
- its radio bands, its key set, its battery and its connectors;
- the positions of a phone that opens and closes, or is held sideways, the one a person starts it in first: the switch
  that tells of each, how the phone is held in it, the displays seen and the keys reached. What is kept names a position
  by its id, never by its place in the list;
- its legality: the minimum MCU software a service bulletin requires, and the composition rules its parts must keep.

A part sits at a role (a flash chip select, the RAM interface, a display, the camera port). Its `Fitment` is one part,
interchangeable alternatives, or nothing. Which alternative a unit carries is that unit's state.

A connector (the Pop-Port, a charger jack, the SIM holder) and the accessories it takes follow
[MAME](https://www.mamedev.org)'s slot devices.

A key set names its keys. It says what the phone's user guide calls a key (`titles`), which sign is printed on it
(`marks`) and where it is on the phone (`places`) only where that is not the usual, which
[the page knows](apps.md#the-drawn-phone). The keys of a keyboard and
those beside a display have no usual place, so each has its own. It says whether the navigation key is one pad or one
stick (`nav`), which [a finger can rock](apps.md#the-navigation-key), and whether the power key switches the whole phone
or, on a phone of two processors, its telephone alone (`power`). Of a phone's keyboard it says which key types what, which
are held with another and how long they have to be, and which open a program (`typing`), so that no app knows such a key by
its name. Of a touch screen it says how the phone's software reads it (`PenPace`: the pause between two places, how far
apart they may be, how long a touch stands), which [an app keeps a finger to](apps.md#more-of-the-page). It says whether
the phone's software reads a key that is pressed while another is down (`second`), which
[fast typing](apps.md#the-computers-keyboard) depends on. None of the eight is part of the machine: they are in no board's
digest.

Readers ask by role (`Attach::role()`), and ask a companion chip what its setup and pins answer
(`CompanionSetup::light_routing`, `CompanionPin::is_accessory_line`), never by a family's types. A family's own facts
sit behind enum variants (`SocFacts::Upp`), so no shared struct carries one family's field
([the chip-names rule](overview.md#chip-names-rule)).

### Facts with evidence

Every hardware value is a `Fact<T>` or a field of a fact record, a struct or variant whose own `ev: Ev` covers all its
fields (such as `Link`, `Part` or `Key`). A `Fact<T>` is one of:

- `Fact::Known(value, ev)`, written `Fact::c` (measured), `Fact::d` (derived), `Fact::s` (chosen), `Fact::u` (a
  placeholder whose evidence says why) or `Fact::r` (from a facts-only source);
- `Fact::Candidates`: the sources disagree, each candidate keeps its evidence, and one is chosen;
- `Fact::Unknown(why)`: a machine that needs it refuses.

`Ev` is a tag and a citation. The tag is one of `C`, `D`, `S`, `U` and `R`
([evidence tags](../../CONTRIBUTING.md#evidence-tags)). It has no class and no `W`, because the citation says where
the fact was read, by its namespace (`Cite::names_source`):

- an id of the product catalog's `sources.yaml` (`doc:…`, or `web:…` for a public page);
- an id of ngfxe's own (`src/emulator/data/sources.yaml`: `survey:boards`);
- the catalog itself;
- ngfxe's own code and tests (`ngfxe:`).

`cargo xtask check-facts` refuses a bare hardware value in `ngfxe-desc`, `ngfxe-parts` and the products crates.
`ngfxe-catalogue`'s `tests/descriptors.rs` destructures every descriptor type, so a new field fails to compile until it
is classified. The test also checks that every fact cites a source or says why it is unknown.

## Part literals

`ngfxe-parts` holds the parts boards fit, never products:

- the UPP8M, UPP2M and TIKU die revisions;
- the UEM power chips;
- memories (NOR, RAM, combined chips, NAND);
- panels;
- cameras;
- the IR, FM, power, RF, sensor, wireless, USB and audio parts.

A literal shared between parts (two companions answered by one register model, one sector map for three NOR dies)
says why, with the measurement. A part names the model that answers for it by a `ModelKey`, which the node crate
resolves. The catalogue cannot see model crates.

A part's values are split between its literal and its model. A part literal holds what boards, the catalogue and the
tools read of the part, each a `Fact` except its identity:

- its identity, in plain labels (its `id`, `name` or `title`);
- its Nokia codes;
- its sizes;
- its `ModelKey`;
- the parameters of a generic model that other readers use too (a NOR die's geometry, timing and JEDEC ids).

What one model answers with, part by part, is that model's: a variant table in the model crate keyed by the
`ModelKey` (`ngfxe-part-display`'s panels in `src/panel.rs`, `ngfxe-part-camera`'s accelerators in `src/camhwa.rs`).
Each value in the table is tagged [C], [D], [S] or [U] in its comment. A model crate holds no `Fact` (the descriptor
rule), so `check-facts` does not read those tables.

## Products

A products crate holds one folder per product, `src/products/<slug>/`, named by the type designator's slug (`RH-20`
becomes `rh20`):

- `mod.rs`: the product;
- `content.rs`: what each build takes as content, where its runs measured it (transports, routes, folders, limits);
- `machine-digests.tsv`: each board's pinned [machine digest](#stable-ids-and-the-machine-digest);
- a table of the product's own that no other product takes, as a module named for what it holds (the 5140's
  `profile.rs`, the 6230's `keypad.rs`).

A product file states:

- its identity (designator, names, aliases, and a `parent` for a regional twin that shares its builds, after MAME's
  parent and clone sets);
- its boards, one per HWID range, in order of preference;
- its firmware pairing (the designator its images spell, the package rule, the landmark set, the DSP
  rule, the nodes its builds run without);
- its [builds](#builds-and-dies);
- its radio systems;
- its default skin in the assets.

No machine reads the content caps or the default skin. The apps do, and so does the session's network, for the form of
the operator's settings a build takes (`ngfxe-emu-session`'s `handset`).

What two or more of a family's products share is in the products crate's `src/shared/`; what one phone alone takes is in
its folder (`cargo xtask check-homes` holds both). Each shared literal names the boards that take it and the measurement
that justifies the sharing. An unmeasured board says so, with its tag and basis, and so does a stand-in nothing
measures. A rule there names its source.

| Product | Boards | Builds (status) | Lay procedure | Default skin |
|---|---|---|---|---|
| Nokia 6220, RH-20 | `rh20-0901`, `rh20-0910`, `rh20-0913` | MCU 04.08, 06.34 (Verified) | `dct4` | `rh-20/grey` |
| Nokia 6610i, RM-37 | `rm37` | MCU 03.10, 04.10, 04.20, 04.40 (Verified) | `dct4` | `rm-37/blue` |
| Nokia 3220, RH-37 | `rh37-6253` | MCU 06.22 (Verified); 04.94, 03.30 (Unverified) | `dct4-image` | `rh-37/blue` |
| Nokia 5140, NPL-5 | `npl5-r1` | MCU 03.17 (Verified) | `dct4-areas` | `npl-5/blue` |
| Nokia 7250i, NHL-4JX | `nhl4jx-1040`, `nhl4jx-1455`, `nhl4jx-1465` | MCU 05.41 (Verified) | `dct4` | `nhl-4jx/green` |
| Nokia 3100, RH-19 | `rh19-2701` | MCU 06.31, 03.10 (Verified) | `dct4-areas` | `rh-19/blue` |
| Nokia 8310, NHM-7 | `nhm7-0801` | MCU 06.20 (Verified) | `dct4-ppm` | `nhm-7/blue` |
| Nokia 6020, RM-30 | `rm30-r1` | MCU 05.22 (Verified); 03.52 (Bringup) | `dct4-image` | `rm-30/graphite` |
| Nokia 6230, RH-12 (`tiku`) | `rh12-0660`, `rh12-0700`, `rh12-0720` | eleven, MCU 03.14 to 05.50 (Bringup) | `dct4-tiku` | `rh-12/graphite` |
| Nokia 6600, NHL-10 (`wd2`) | `nhl10-8414` | MCU 5.53.0 (Bringup) | `dct4-wd2` | `nhl-10/champagne` |
| Nokia 7610, RH-51 (`wd2`) | `rh51-r1` | MCU 4.0421.4 (Bringup) | `dct4-wd2` | `rh-51/black-red` |
| Nokia 7710, RM-12 (`upp-omap1`) | `rm12-r1` | MCU 2.300 (Bringup) | `dct4-ape` | `rm-12/silver` |
| Nokia 9500 Communicator, RA-2 (`upp-omap1`) | `ra2-r1` | MCU 4.55.01 (Bringup) | `dct4-ape` | `ra-2/silver` |

A phone can be held back from the apps until it is verified at real time: its product is listed in
`ngfxe_catalogue::held`. The command line and the gate run it all the same.

A phone's folder registers the firmware versions that the tests run. Any other version is read from its own package by
the phone's package rule, built, and marked as an untested version (`ngfxe_emu_factory::unlisted`).

`cargo xtask gen products` writes the generated block of each products crate's `src/lib.rs` (the module list,
`PRODUCTS`, `MACHINE_DIGESTS`). `cargo xtask new-product <designator>` writes a product's folder from its catalog
folder: its identity and pairing, no board, no build. [Adding a phone](../guide/adding-a-phone.md) has the steps.

### The sketches

`ngfxe-products-sketches` holds six sketches of families not built yet, or of a die no node crate has a revision row
for: the 6600's earlier board (UPP_WD2 v3.2), the 3310, the 5110, the 5500, the N70 and the 5800. The N70 pairs a modem
node (`cmt`) with an OMAP1 application processor (`ape`).

Written from the product catalog with the same types, the sketches prove the vocabulary can describe those boards.
They are never registered. Only the catalogue's tests read them, and its `tests/sketches.rs` checks that every sketch
board is refused, with its reason.

## The catalogue

`ngfxe-catalogue` is the only door to the products crates ([the products rule](overview.md#products-rule)). Every
other reader asks its `CATALOGUE`, which holds the enabled families' products, boards, pairings and builds in a fixed
order, or, for a build's content caps alone, `ngfxe_catalogue::content_caps`. That function reads each family's flat
caps index, so a module that links only it (the PC module) carries no catalogue. `repo-policy.toml` lists one
exception to the products rule: until the tiku family joins the default bundle, `ngfxe-node-tiku`'s tests take their
board from `ngfxe-products-tiku`, a dev-dependency.

The resolver, `resolve(identity, board)`, takes an image's identity (its designator and version, read by
`ngfxe-fw-mcu`) and an optional `--board`. It finds the pairing, then the first board in the pairing's order that the
build is legal on. There is no other default board. A refusal says why, in words. A build that serves several products
is resolved by the product that owns the chosen board, else by a product-type hint, else refused as ambiguous.

The other readers (a board's face, its DSP slots, the table of what this ngfxe runs) read parts by role
(`cargo doc -p ngfxe-catalogue`).

## Builds and dies

A build is one software release of a product, named by the version its main (MCU) image carries. A `Build` lists:

- its variants (sales packages: a product code with its language and content packs);
- its content caps;
- its DSP programs;
- its pins, where measured: the package by name and SHA-256, the product file the same way where the reference die
  takes one, and the board its reference die is laid on.

| `BuildStatus` | Meaning |
|---|---|
| `Bringup` | being brought up; its recorded results are kept apart |
| `Unverified` | resolvable and laid by the factory; no trial runs it |
| `Verified` | has a reference die (by SHA-256), recorded scenario results under `tests/golden/scenarios/upp/`, and the DSP both were recorded on |

A build of a modelled product that no product file lists still resolves and runs, as an unverified build.
[Processors and the DSP](processors-and-dsp.md#which-runs-by-default) says which DSP a run uses.

### Dies

A die is a build and a variant laid on a board: the factory-fresh flash image a phone starts from, `final.nor`. Its id
is the build's id, with the variant's slug for a variant other than the reference one, and `-bare` for a die laid
without a product file (`ngfxe_catalogue::ids`). Where a build's reference die is itself laid without one (the 3220's
06.22, the 5140's 03.17, the 3100's 03.10, the 8310's 06.20, the 6020's 05.22 and 03.52, the 6230's 05.50), that die
keeps the build's id, with no `-bare`.

A phone with a second memory (the NAND of the 6230, the disk of the 9500 and the 7710) has it beside the die, in
`final.nand`. The digest of the die says nothing of it, so the build pins it too (`Build::reference_media`), and the
factory calls the image equal only where both are.

### The factory

`ngfxe-emu-factory` makes a die from a person's own firmware package. It derives a recipe from the catalogue and
unpacks the package through the firmware tools' facade `ngfxe-fw-facade` (the installer is opened, never run). Where a
version's package with the main image lacks a variant, the build's pins name a second one for it
(`BuildPins::variant_package`); the recipe then takes each file from whichever package holds it. A lay that writes a
medium with the maker's own flash loader takes that one file, by its digest, from another type's package where the
type's own hold none (`PackageRule::loader`). A person's files are told apart by what they hold: that other package is
known by the loader in it (`FileRole::LoaderPackage`), and a build without it says whose package is wanted, for what and
its name (`ngfxe_emu_factory::personal`), in the same words in both apps and on the command line.

A phone with an application engine (the 9500, the 7710) has its version from the engine: one modem's image goes with
several of them. Its registered builds keep the ids their modems' versions gave them, a version no product lists is
named by its engine's (`ra2-v5.22.1`), and an engine's version that is a registered build's is that build
(`ngfxe_catalogue::engine`). The packages a person gives are read together (`ngfxe_fw_facade::package::Pool`), for a
later one may hold variants whose core lies in an earlier one. Each product code names its edition's files, and the
version is read from them. An edition that lacks a file says which, and which package is known to hold it
(`LoaderPin::elsewhere`). The chip is divided as the core itself states, or else as the tested build's.

The factory runs the lay procedure the product's package rule names (`PackageRule::procedure`): where in the flash each
image goes, and which boots and factory commands the phone is run through, each stage an emulator session.

| Procedure | For |
|---|---|
| `dct4` | boots the phone once to unpack its content, lays the language pack, sets the factory state and switches off |
| `dct4-image` | packages whose image puts its content at an address of its own: lays everything where the image's layout says, then sets the factory state the same way |
| `dct4-areas` | `dct4` for packages whose containers place the flash areas elsewhere |
| `dct4-ppm` | packages of early phones, which hold a main image and language packs and no content (the 8310's): lays the image and one language pack where their containers say, the pack deciphered with the image's key. The phone formats its permanent memory in its first start, and the factory state is set the same way |
| `dct4-s30` | Series 30 packages (the 2300's): the lay of `dct4-ppm`, then the full factory set, as the package asks |
| `dct4-tiku` | a TIKU build (the 6230's): the package's own first boot, both DSPs on their own code. The phone formats its erased NAND, unpacks the content pack from the flash window over the FBUS cable's request, gets the language pack over the window, a full factory set and its hardware version, the board's HWID; `ngfxe factory build <build>` makes it with the feature `tiku` |
| `dct4-wd2` | a WD2 build (the 7610's and the 6600's), being brought up: lays the core and its variant, deciphered with the core's key and held to Nokia's two ROM digests. Over the FBUS cable the phone then takes a full factory set, the start-up reason its C: drive's first start reads (a stand-in) and the receive tuning its DSP asks for (made from the emulated board's receiver, as the 6220's is). In its first boot the phone formats the drive and restores its factory settings itself. In its first start keys pressed as a person would answer its two questions and switch *Auto time update* on (`PackageRule::first_start`); where the phone goes another way, the die is the first boot's and its phone asks. `ngfxe factory build <build>` makes it with the feature `wd2`, and `ngfxe factory publish` publishes it, its stamp naming what the lay leaves out |
| `dct4-ape` | a phone with an application engine beside its modem (the 9500's and the 7710's): lays the modem's image on its NOR, with the receive tuning its DSP asks for in the permanent memory behind it, and has the emulated engine write its own DiskOnChip with the chip maker's flash loader, which the 7710's own package or one of the 9300's holds. Then the phone is started and its start-up assistant answered, on a 7710 by touches, which calibrate its touch screen first; the 7710 is then switched off at its desk. Each press is held to the page it is meant for (`FirstKey::on`); on another one the start is left out, and the phone asks its person. Another version or variant has other texts on its pages: its presses (`FirstStartRule::others`) look for a box by its colour, answer with the phone's own keys, and need only change the display. So a phone made from the image opens at its desk. Its clock chip is new: a 9500 asks for the time and the date first, a 7710 takes them from the network. `ngfxe factory build <build>` makes it with the feature `upp-omap1` |

After the factory state is set, the factory writes ngfxe's own settings on the die (`BuildPins::settings`), each
record written as the phone writes it: the new copy at the free end of a page, any old one marked as replaced.
There is one so far, Auto-update of date and time On, where Nokia's phones left the factory with it Off. The 8310 also
gets a record a new phone has and its factory set does not write: which SIM card's names have voice tags, none yet.
The 6230 also gets one text in its connection sets, the `http://` its package's empty web settings hold: with none it
writes all its sets anew at every start.
A version no product lists gets them only where its phone's package rule states them (`PackageRule::settings`), as the
8310's does.

The die goes into `NGFXE_CACHE/dies/<die id>/r<N>/` as `final.nor`, beside `stamp.json`. The stamp holds the recipe,
the inputs' SHA-256s, the procedure's revision and the behaviour number, which key the cache. Where the factory booted
the die on anything but the stand-in, the key also names what ran the DSP (`lle`, `null`). A board's other media lie
beside the die, named by their slots (the 6230's NAND and the 9500's DiskOnChip as `final.nand`).

An image of a `dct4-wd2` or a `dct4-ape` die brings a
[translators' profile](../formats/registry.md#a-translators-profile). `ngfxe factory publish` makes it where the cache
has none, by one more session of the finished die. It does what the product's rule writes down of a person's first
minutes (`FirstStartRule::first_use`: on a 7710 the desk scrolled, a photo and a film taken, the film played), or goes
from power-on through a text, a call and the menu. The die is only read. The profile holds addresses, sizes, flags,
hashes of code and register values. One that shares 16 bytes in a row with a medium of the die, four or more of them
different, is refused. A session that goes another way costs the image its profile, not the image, unless
`--require-profile` asks for one.

The factory runs natively and in the browser (`ngfxe-web-factory`). `ngfxe factory verify` checks each cached die
against its reference die.

### The library index

The repository holds no firmware. Pins name files by digest. Where a computer keeps those files is in a data file
beside its firmware folders, never in the tree. `ngfxe library index` writes that file (`ngfxe-host`'s
`src/library.rs`). Without it, the factory asks for each file by its name.

## The product catalog

A product type's identity lives in the product catalog. What the emulator needs to run a phone lives in the catalogue.

`src/product-catalog/data/` is an inventory of Nokia's product types of three firmware generations (`dct4/`, `bb5/`,
`dct3/`). Each type has a folder (`dct4/6220-rh20/`):

- `facts.yaml` holds the type's identity, silicon, memory, parts and boards, each statement with an evidence tag and
  its source;
- `builds.yaml` holds the builds a census of firmware libraries found, as digests, names and numbers.

`hardware.yaml` lists every chip and part. The pictures are in the assets (`product-catalog/`). The catalog holds no
firmware bytes and no Nokia document. The records are MPL-2.0. Quoted passages stay their authors', facts only
otherwise.

The emulator's own data, `src/emulator/data/`, says of every family, node and item of the inventory how the emulator
stands with it: its status, the crate that models it or will, the code that implements it
([hardware coverage](hardware-coverage.md)).

No crate reads the catalog when it builds. `cargo xtask catalog check` holds it to its schema.
`cargo xtask catalog gen` writes the catalog's YAML in canonical form, its `index.yaml` and the tables of the catalog's
pages. From the catalog it also writes:

- the firmware tools' product table (`src/firmware-tools/libs/foundation/ngfxe-fw-kb/src/products/table.rs`);
- the inventory's families, for the knowledge base's test
  (`src/firmware-tools/libs/foundation/ngfxe-fw-kb/tests/catalog/families.rs`);
- the product-name vocabulary (`tools/xtask/src/checks/model_names/catalog.rs`);
- the lists `ngfxe-catalogue`'s `tests/product_catalog.rs` checks each registered product and sketch against, all but
  `product_catalog/product_file.rs`, which `cargo xtask gen emulation` writes.

`cargo xtask gen emulation` holds the emulator's data to the catalog, the workspace and the code.

## Stable ids and the machine digest

Every id comes from one slug function, `ngfxe_catalogue::ids::slug` (`ngfxe-catalogue`'s `tests/ids.rs`):

- a board id is `<slug>-<HWID>` (else `<slug>-<pwb>` or `<slug>-r1`);
- a build id is `<slug>-v<version>` (`rh37-v0622` is the 3220's MCU 06.22);
- a die id is its build's id with suffixes.

Ids are hashed into die names, recorded results, caches and the machine's configuration hash (FNV-1a-64 of
`<board>+<silicon>+<companion>`). Snapshots carry the configuration hash and check it on restore. So an id never
changes once given.

Four boards and six builds are frozen in the form they were first hashed in (`ngfxe_catalogue::REFERENCE_BOARDS`,
`ids::FROZEN_BUILDS`):

- the 6220's three boards;
- the 6610i's `rm37` (a bare slug);
- their six builds, named without the `v` (`rh20-0408` is MCU 04.08).

### The machine digest

A board's machine digest (`machine_digest`) is FNV-1a-64 over every value of the board that reaches the machine: its
nodes, links, clocks, bands, key set, battery and the like. No title, citation or Rust type, field or variant name
enters it (a part's `id` or `name` does), and an absent value writes nothing. So renaming a type or adding an optional
field moves no board. Changing a value does. A part that only takes what the phone sends and answers nothing, the
headset's amplifier of the 6220, the 6610i and the 7250i, writes nothing either (`Part::unseen`). It stands last among
its node's parts, since the digest holds the places of the others.

Each board's digest is pinned in its product's `machine-digests.tsv` (`ngfxe-catalogue`'s `tests/machine_digest.rs`).
For every board but the four above, the digest is folded into the configuration hash and the die cache's key. A
corrected hardware fact, once re-pinned (`cargo xtask new-product <designator> --pin --repin`), makes new dies and
refuses old snapshots. Where `ngfxe_catalogue::corrections` keeps what the boards had before, old snapshots still
restore: it keeps the UPP8M v3 dies' ids, corrected after 0.4.3, so snapshots saved by earlier versions keep restoring.

[Hash folds](../formats/hash-folds.md) has the encoding.
