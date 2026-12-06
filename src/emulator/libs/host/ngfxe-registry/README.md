<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-registry

A registry's index, `ngfxe.registry/1`: one JSON index at a URL listing what the apps may download, every entry in one
envelope whatever its kind ([the format](../../../../../docs/formats/registry.md); the schema
`schemas/ngfxe.registry-1.schema.json`). It reads indexes and their parts with every rule, skipping a broken entry,
gives an entry's identity, writes an index deterministically and checks its signature. A kind's own crate reads its
`data`. Layer `host-adapters`, host-free: nothing here fetches or writes files.

Design: [registries](../../../../../docs/architecture/registry.md).
