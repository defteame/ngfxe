<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-app-factory

The factory's answers as the app's protocol carries them: a person's file identified, the variants offered, and the
factory's table, one mapping for both hosts. Layer `app-lib`; the desktop's core (`ngfxe-app-driver`) and the browser's
factory module (`ngfxe-web-factory`) both call it, so a page reads one mapping, checked by the compiler field for field.

- The root: `firmware_file`, a file identified (`ngfxe_emu_factory::personal::identify`) as the protocol's
  `FirmwareFile`; `offer`, a variant a build of the files offers, as a `VariantOffer`.
- `support`: the factory's table (the catalogue's support table) as the protocol's `Support`, a file's role, an image's
  tested mark.

The protocol (`ngfxe-app-proto`) and the factory (`ngfxe-emu-factory`) keep their own types and never reach each other;
this crate reaches both.

Design: [the app's crates](../../../../../docs/architecture/apps.md#the-apps-crates).
