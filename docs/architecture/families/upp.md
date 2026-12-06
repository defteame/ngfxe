<!-- SPDX-License-Identifier: MPL-2.0 -->

# The `upp` family

The DCT-4 phones on Nokia's UPP line of main ASICs: what ngfxe builds of the family and the phones it registers. The
family's facts (its dies, companions, radios and panels) are
[the product catalog's page](../../../src/product-catalog/data/dct4/family-upp.md); what each of its phones costs to
emulate is [hardware coverage](../hardware-coverage.md).

The family is built and on by default: its products crate `ngfxe-products-upp`, its node crate `ngfxe-node-upp`, the
assembly's feature `upp`. A phone of the family whose parts are all modelled is data: a folder of the products crate,
which `cargo xtask new-product` starts from its catalog folder ([adding a phone](../../guide/adding-a-phone.md)).

## What ngfxe builds of it

The node crate `ngfxe-node-upp` composes the ARM7TDMI core (`ngfxe-cpu-arm`), the UPP's blocks (`ngfxe-ip-upp`), the
UEM (`ngfxe-pmic-uem`), the board's part models (the `ngfxe-part-*` crates) and the DSP behind the MDI window. The DSP
runs its own code on the Lead3 (LLE: `ngfxe-subsys-lead3`, with the megacell's blocks of `ngfxe-ip-lead3` and the C55x
core of `ngfxe-cpu-c55x`, its program translated by `ngfxe-xlat-c55x`), or the stand-in (`ngfxe-dsp-hle-mdi`) runs for
the programs it admits. The factory (`ngfxe-emu-factory`) lays each build's die by its pairing's procedure. What the
family's crates model is its `Capabilities` (`ngfxe_products_upp::CAPABILITIES`: the UPP line, the UPP8M dies, the
ARM7TDMI, the Lead3, the UEM lineage, the model keys, Helgo's bands, the lay procedures, one node), against which the
catalogue judges every board.

## The phones registered

| Product | Its catalog folder |
|---|---|
| the 6220 `RH-20` | [6220-rh20](../../../src/product-catalog/data/dct4/6220-rh20/facts.yaml) |
| the 6610i `RM-37` | [6610i-rm37](../../../src/product-catalog/data/dct4/6610i-rm37/facts.yaml) |
| the 7250i `NHL-4JX` | [7250i-nhl4jx](../../../src/product-catalog/data/dct4/7250i-nhl4jx/facts.yaml) |
| the 3220 `RH-37` | [3220-rh37](../../../src/product-catalog/data/dct4/3220-rh37/facts.yaml) |
| the 5140 `NPL-5` | [5140-npl5](../../../src/product-catalog/data/dct4/5140-npl5/facts.yaml) |

Their boards, builds and each build's state are the products crate's; the catalogue's tests hold each to its catalog
folder through the lists `cargo xtask catalog gen` writes (`ngfxe-catalogue`'s `tests/product_catalog/`).

## What the next phones need

What a phone of the family still needs is in [hardware coverage](../hardware-coverage.md): its cost class, and what
each model still to write unlocks. The architecture designs each for the first phone that needs it: the UPP line's RF
ICs (`design:upp-rf`) and companion chips (`design:upp-companions`), the factory's lay procedures (`design:factory`),
the display models (`design:displays`), part substitution (`design:part-substitution`), the block revisions and the SoC
as data (`design:soc-as-data`), and a board's bands as the board's data (`design:architecture`).
