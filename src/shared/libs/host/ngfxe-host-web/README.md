<!-- SPDX-License-Identifier: MPL-2.0 -->

# @ngfxe/host-web

What a page shares with both desktop programs' shells (the emulator's desktop app and the firmware studio), whatever
its protocol: the way to a core, the page in a desktop window, the programs' own updates. An npm package of the shared
host services, used by both tracks' clients (`@ngfxe/core`, `@ngfxe/fw-studio-client`) and pages; it knows neither
protocol.

| Part (`@ngfxe/host-web/<part>`) | What |
|---|---|
| `transport` | a way to a core (`Endpoint`, `Transport`, `LazyTransport`), where the page runs (`host()`) and whether its core is the host's own (`nativeCore()`) |
| `envelope` | what a transport to a native core carries: a client's envelope, an event with its bytes beside |
| `tauri` | the Tauri transport: a protocol's envelopes over the shell's IPC (`core_start`, `core_post`) |
| `android` | the Android app's transport: a protocol's envelopes over the port its shell gives the page |
| `desktop` | the page in a desktop window: its theme told to the shell, the web view's own menu and keys kept from it |
| `update` | a desktop program's updates as its page sees them (`ngfxe-update`'s types) |
| `early` | a worker's first messages kept while its module loads (`holdEarly`) |
| `text` | a thrown value as text (`errorText`, `notJson`) |
| `download` | a file handed to the browser as a download (`saveDownload`) |

The update's types are generated from `ngfxe-update` by `cargo xtask gen ts` (`src/generated/update.ts`).
`npm run check` runs the package's type check, lints and unit tests; the gate's fast tier runs them with the other web
packages.
