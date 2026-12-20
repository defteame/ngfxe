<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-parts

The part catalogue: the dies, companions, memories, panels, cameras and the other parts boards fit, never products.
Layer `descriptors`, `no_std`. Each literal is an `ngfxe-desc` descriptor whose hardware facts carry their evidence;
the boards of the `ngfxe-products-*` crates fit them. One module per part kind; `rx_tuning` holds the receive tuning
the factory makes for a board by its RF die; the feature `sketches` adds the parts only the descriptor sketches
(`ngfxe-products-sketches`) fit.

No product name appears in the crate's code
([the model-names rule](../../../../../docs/architecture/overview.md#model-names-rule)).

Design: [part literals](../../../../../docs/architecture/phones-as-data.md#part-literals); which level a fact belongs
to: [where a fact goes](../README.md#where-a-fact-goes).
