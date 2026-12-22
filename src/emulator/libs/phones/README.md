<!-- SPDX-License-Identifier: MPL-2.0 -->

# The phones as data

Eight crates hold every board, silicon, companion and product fact of the emulator
([phones as data](../../../../docs/architecture/phones-as-data.md)). To add a phone, a board or a part, see
[adding a phone](../../../../docs/guide/adding-a-phone.md).

| Crate | Holds | May name a product |
|---|---|---|
| [`ngfxe-desc`](ngfxe-desc/) | the descriptor types and the fact rule | no |
| [`ngfxe-parts`](ngfxe-parts/) | the part literals: dies, companions, memories, panels, cameras … | no |
| [`ngfxe-products-upp`](ngfxe-products-upp/) | the `upp` family's products: boards, builds and variants, legality, content caps | yes |
| [`ngfxe-products-tiku`](ngfxe-products-tiku/) | the `tiku` family's products (the 6230), behind the catalogue's feature `tiku` | yes |
| [`ngfxe-products-wd2`](ngfxe-products-wd2/) | the `wd2` family's products (the 7610), behind the catalogue's feature `wd2` | yes |
| [`ngfxe-products-upp-omap1`](ngfxe-products-upp-omap1/) | the `upp-omap1` family's products (the 9500 Communicator), behind the catalogue's feature `upp-omap1` | yes |
| [`ngfxe-products-sketches`](ngfxe-products-sketches/) | the sketches: boards of families no crate models, never registered | yes |
| [`ngfxe-catalogue`](ngfxe-catalogue/) | the catalogue of the enabled families, the only way to their products, and the resolver | yes |

No model crate depends on them ([the descriptor rule](../../../../docs/architecture/overview.md#descriptor-rule)): a node crate reads a resolved
board and fills its models' configuration. A family's products crate is reached only through the catalogue
([the products rule](../../../../docs/architecture/overview.md#products-rule)).

## Where a fact goes

Take the first row whose test holds:

| The fact … | Level | Where | Example |
|---|---|---|---|
| would change if the same peripherals sat beside another processor | L1 | `CoreKind`, `DspKind` (`ngfxe-desc`) and the core crate | ARM7TDMI BE-32 |
| is the same wherever an IP block is instantiated | L2 | code in `ngfxe-ip-*` | CTSI's registers |
| changes between die families | L3 | code in `ngfxe-node-*`; `SocKind` names it | UPP8M's block map |
| changes between revisions of one die | L4 | a `SiliconRev` in `ngfxe-parts` | the ASIC id, the TESTIF lines |
| is a power chip's own | L5 | a `CompanionPart` in `ngfxe-parts` | the UEM's loops, its ADC width |
| is a soldered part's own | L6 | a part literal in `ngfxe-parts` | a NOR's JEDEC triple and sector map |
| could change without changing an IC | L7 | the product module: a `Board`, its `Node`s, their `Part`s, `Link`s and companion setups | GenIO wiring, the RAM window, the keypad |
| is marketing identity | L8 | the `Product` | "Nokia 6220" |
| a different image set would change | L9 | parsed from the images; only the `FirmwarePairing` is a literal | the designator the image carries |
| differs between two units off one line | L10 | the phone folder, never a descriptor | the fitted panel, the IMEI |

Every hardware value is a `Fact` with its evidence ([facts with
evidence](../../../../docs/architecture/phones-as-data.md#facts-with-evidence)).

## What checks it

| Check | Catches |
|---|---|
| the compiler | a typo in a reference between levels: every reference is typed |
| `cargo xtask check-facts` | a hardware value without its `Fact` ([`ngfxe-desc`'s rule](ngfxe-desc/README.md#the-fact-rule)) |
| `ngfxe-catalogue`'s `tests/descriptors.rs` | a fact without evidence, a field left unclassified, a reference off its board |
| `cargo xtask gen products --check` | a product file not listed, a list not sorted |
| `cargo xtask check-no-model-names` | a product name in code outside the places [the model-names rule](../../../../docs/architecture/overview.md#model-names-rule) allows |
| `ngfxe-catalogue`'s `tests/profile.rs` | an inconsistent catalogue, an illegal pairing allowed |
| `ngfxe-catalogue`'s `tests/reference_boards.rs` | a reference board's fact lost on the way to its record |
