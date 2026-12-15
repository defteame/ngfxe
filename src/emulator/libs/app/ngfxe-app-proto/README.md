<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-app-proto

The emulator apps' typed protocol between a page and its core: commands, events, the library's model, the phone's face
and status, and the TypeScript generated from them. Layer `app-lib`, host-free, with no UI toolkit; it is written over
`ngfxe-app-model`, and both hosts speak it: the web core in the browser's worker and the desktop's core
(`ngfxe-app-driver` over `ngfxe-app-shell`).

- `protocol`: commands in, events out (`Command`, `PhoneCommand`, `Event`), as JSON in versioned envelopes
  (`protocol::envelope`), and the sound's ring as every host keeps it (`protocol::sound_ring`).
- `library`, `face`, `status`, `lights`: the library's phones and images, the phone as the page draws it (its keys,
  displays and the skins that fit), the machine at a glance, and the phone's lights.
- `glass`: how a monochrome display's glass looks: its cells' shape, its colours by its light and what shows in it from
  near.
- `premade`, `support`: the pre-built images' offer and downloads; the firmware this ngfxe runs and builds.
- `typescript` (feature `ts`): the TypeScript declarations (with [ts-rs](https://crates.io/crates/ts-rs), MIT).

`cargo xtask gen ts` writes this crate's files in `@ngfxe/core`'s `src/generated/` (`protocol.ts`, `tap-cases.json`,
`options-cases.json`, `glass-cases.json`) and the flags' register (`docs/reference/flags.md`) through this crate's pair
of tests in `tests/typescript.rs` (`the_web_protocol_is_current`, and `write_the_web_protocol`, ignored);
`gen ts --check` holds them equal. Never edit the generated files by hand.

Design: [the app's crates](../../../../../docs/architecture/apps.md#the-apps-crates).
