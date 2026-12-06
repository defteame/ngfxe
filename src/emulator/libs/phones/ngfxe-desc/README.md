<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-desc

Descriptor types: facts with evidence, silicon, parts, nodes, links, boards, products, pairings, builds and variants,
legality. Layer `descriptors`, `no_std`; every board, silicon, companion and product fact of the emulator is a value of
one of these types. The literals are in `ngfxe-parts` and the `ngfxe-products-*` crates, and the resolver is
`ngfxe-catalogue`. No model crate depends on this one
([the descriptor rule](../../../../../docs/architecture/overview.md#descriptor-rule)): a node crate turns descriptors
into its models' configuration.

The types follow [the descriptor
vocabulary](../../../../../docs/architecture/phones-as-data.md#the-descriptor-vocabulary), from the family through the
core, SoC line, silicon revision, companion and other parts, board and product to the build and its variants; the crate
docs list them by level. Which level a fact belongs to: [where a fact goes](../README.md#where-a-fact-goes).

- References between levels are typed (`&'static SiliconRev`, never a string), so a typo does not compile.
- A family's specifics live in its own module (`soc::upp`, `companion::uem`), reached only through enum variants
  ([the chip-names rule](../../../../../docs/architecture/overview.md#chip-names-rule)).
- `digest` encodes a board's machine-reaching values, which the catalogue hashes into the machine digest
  ([the format](../../../../../docs/formats/hash-folds.md#the-machine-digest)).
- `content` says what each build takes as content (transports, routes, folders, limits) for `ngfxe-content`; no machine
  reads it. The feature `serde` makes it serialisable.

The other families' types (WD2, TIKU, OMAP1, DCT-3's MAD, BB5's RAP, their companions and parts) are here
unconditionally, since a feature may only add. `ngfxe-node-tiku` models TIKU (the catalogue's feature `tiku`); the
catalogue refuses a board no crate models
([the sketches](../../../../../docs/architecture/phones-as-data.md#the-sketches)).

## The fact rule

`cargo xtask check-facts` fails on a hardware value that sits bare in a descriptor type.

- Scope: every `struct` and `enum` in `src/` of `ngfxe-desc`, `ngfxe-parts` and every `ngfxe-products-*` crate,
  except the fact machinery (`src/fact.rs`), the digest's writer (`src/digest.rs`) and what is under `#[cfg(test)]`.
- Value types are what a `Fact` may hold: the primitives and every type with an `impl FactValue` (`JedecId`,
  `SwVersion`, `ModelKey` …). A value type's own fields are plain values; type aliases are seen through.
- Every other type is a descriptor type, and each of its fields (named, tuple or an enum variant's) must be:
  1. a fact: `Fact<…>` or `Option<Fact<…>>`;
  2. evidence: `Ev`, or a slice or array of `Ev`;
  3. a label: a field named `id`, `title`, `name`, `names`, `designator` or `default_skin` of type `&'static str`, an
     `Option` of one or a slice of them;
  4. structure: after peeling references, slices, arrays, tuples and `Option`, neither a primitive nor a value type;
  5. any field of a fact record: a struct or variant with a field `ev: Ev`, whose evidence covers all its fields
     (`Link`, `Part`, `Key` …).
- Anything else is a bare hardware value: make it a `Fact<…>`, or give its record an `ev: Ev`.

A `Fact` is `Known` with its evidence (`Ev`: a tag of [the evidence tags](../../../../../CONTRIBUTING.md#evidence-tags)
and a citation), `Candidates` when sources disagree, or `Unknown` with the reason
([facts with evidence](../../../../../docs/architecture/phones-as-data.md#facts-with-evidence)). The same command checks
the machine digest's impls: each destructures its type exhaustively, with no `..` and no skipped field other than a
label or evidence. The data side is `ngfxe-catalogue`'s `tests/descriptors.rs`, which checks every fact the catalogue
reaches.

## Credits

Two shapes come from [MAME](https://www.mamedev.org) (GPL-2.0-or-later), as ideas only: a board's connector is MAME's
slot device, and a product's `parent` (whose builds are its builds too) is MAME's parent and clone sets.
