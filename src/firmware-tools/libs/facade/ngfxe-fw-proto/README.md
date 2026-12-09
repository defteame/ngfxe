<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fw-proto

The firmware tools' serialised forms: the engine's requests and answers, the identify record, the die map and the
studio's protocol. A `fw-runtime` library of the tools track (`no_std`, serde only): the facade's dispatcher answers in
these forms, and the studio speaks them natively and in its web worker.

The studio's protocol (`studio`) has its TypeScript generated into `@ngfxe/fw-studio-client`'s
`src/generated/studio.ts` by `cargo xtask gen ts` (feature `ts`, which no shipped build turns on).

Bytes travel beside the JSON, never inside it, and whole: a phone's own data is labelled, not withheld. A key or a
password a person gives the tools never appears in these forms.
