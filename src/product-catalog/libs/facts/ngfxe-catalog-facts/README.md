<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-catalog-facts

The product catalog's facts (`src/product-catalog/data/`): read, held to schema 7, and written back in their canonical
form with `index.yaml` and the pages' generated blocks. The pictures are in the assets (`product-catalog/`), each at
its record's `file`. `cargo xtask catalog gen` writes; `cargo xtask catalog check` writes nothing and fails on any
finding or stale file. `cargo xtask catalog withdraw <picture>` takes a picture down (the file and its record);
`cargo xtask catalog originals --at <dir>` holds a folder of the pictures' originals to their records.

| Module | What |
|---|---|
| `yaml` | the YAML subset the facts are written in |
| `schema` | schema 7: every key, its type and whether it is required; `SCHEMA.md`'s tables |
| `account`, `dates`, `sources` | the summary derived from the cells, the dates' forms, the sources every statement cites |
| `photos` | the pictures' records and their display copies in the assets |
| `withdraw` | a picture taken down: its file, its record, the next picture the lead |
| `hardware`, `render`, `overview` | the inventory, `index.yaml` and the pages' tables |
| `originals` | the originals kept outside the repository, held to their records |

Tests: the schema's and the generators' unit tests, a takedown on a copy of the facts and the pictures
(`tests/withdraw.rs`), and `grammar.tsv`'s cases (a source id, a designator's slug, a
product folder), which the emulator's id grammar is held to as well.
