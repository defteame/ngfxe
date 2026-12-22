// SPDX-License-Identifier: MPL-2.0
// The emulator's transport in the Android app (`docs/architecture/apps.md#the-android-app`): `@ngfxe/host-web`'s
// Android transport carrying this protocol's envelopes to the core compiled natively (`ngfxe-app-driver`'s `native`, in
// the `ngfxe-android` library), the LCD's pictures drawn by the page's own painter (./lcd-painter.ts).

import { AndroidTransport, type AndroidPort } from "@ngfxe/host-web/android";

import { BLOB_HEADER, BLOB_TAG, PROTOCOL } from "./generated/protocol.ts";
import { LcdPainter } from "./lcd-painter.ts";

/** The way to the core in the Android app (module head). `port`: the shell's (tests give their own). */
export function androidTransport(port?: AndroidPort): AndroidTransport {
  const lcd = new LcdPainter();
  return new AndroidTransport(
    {
      protocol: PROTOCOL,
      blob: { tag: BLOB_TAG, header: BLOB_HEADER },
      bytes: (b) => lcd.frame(b),
      beside: (env) => {
        lcd.beside(env);
      },
    },
    port,
  );
}
