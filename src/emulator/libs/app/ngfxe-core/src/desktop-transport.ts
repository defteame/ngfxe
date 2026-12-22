// SPDX-License-Identifier: MPL-2.0
// The emulator's desktop transport (`docs/architecture/apps.md#the-desktop-app`): `@ngfxe/host-web`'s Tauri transport
// carrying this protocol's envelopes to the core compiled natively (`ngfxe-app-driver`'s `native`, in the
// `ngfxe-desktop` shell), with what is the emulator's own:
//
// - **The blob messages' framing** (an event with its bytes alongside: an imported skin's picture, `skin_file`).
// - **The displays' pictures**, and what travels with a command on the web: the page's own painter (./lcd-painter.ts).
// - **A message lost on the channel** (host-web's `Inbox`): mostly the LCD's pictures (64 KB each at 1×; the next
//   covers it), a skin's picture (the app asks again, then shows the Generic look: `SKIN_FILE_MS`), or a large event (the
//   library's listing, the opened phone's face, the firmware table, the core's stats; and as they grow, the images'
//   offer, the firmware's files and variants, a phone's snapshots, an import's report). The library is asked for again
//   at once (`refresh`); the stats come with the next; a lost face leaves the phone unshown until it is started again
//   (no command asks for the face); a lost answer leaves its request waiting until the page asks again (a skin's
//   picture alone has its own deadline; the store waits 30 s for a removal's answer). The small events (the status,
//   sent again within 250 ms anyway, the state, notices, log lines, keys, lights, a key map's check) are not at risk.

import { TauriTransport } from "@ngfxe/host-web/tauri";

import { BLOB_HEADER, BLOB_TAG, PROTOCOL } from "./generated/protocol.ts";
import { LcdPainter } from "./lcd-painter.ts";

/** The emulator's desktop transport (module head). */
export class DesktopTransport extends TauriTransport {
  /** The displays' pictures, painted. */
  readonly lcd: LcdPainter;

  constructor() {
    const lcd = new LcdPainter();
    super({
      protocol: PROTOCOL,
      blob: { tag: BLOB_TAG, header: BLOB_HEADER },
      bytes: (b) => lcd.frame(b),
      beside: (env) => {
        lcd.beside(env);
      },
      // a message lost: the library is asked for again, so no listing lost with it stays stale (module head)
      lost: () => ({ ask: [{ protocol: PROTOCOL, command: { type: "refresh" } }] }),
    });
    this.lcd = lcd;
  }

  /** The newest picture's size of the display `n` (tests). */
  pictureSize(n = 0): [number, number] | null {
    return this.lcd.pictureSize(n);
  }
}
