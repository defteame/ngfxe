<!-- SPDX-License-Identifier: MPL-2.0 -->

# The product catalog

What is known about every Nokia product type of three firmware generations, as facts with their evidence. `data/`
holds the facts, a folder a product type ([its guide](data/README.md)); `libs/facts/`
([`ngfxe-catalog-facts`](libs/facts/ngfxe-catalog-facts/README.md)) reads them, holds them to their schema and writes
them back; `apps/` holds [the catalog browser](apps/ngfxe-catalog-browser/README.md), which shows them. Every crate's
place: [the layout](../../docs/architecture/repo-layout.md).
