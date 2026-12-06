// SPDX-License-Identifier: MPL-2.0
// The line under *Enable internet*: where the phone's internet goes (ngfxe's gateway in a browser, this computer's
// connection in the desktop app).

import { THROUGH_COMPUTER, THROUGH_GATEWAY } from "../../model/options/internet";

/** The line (`server`: the page's environment names ngfxe's gateway). */
export function InternetWay({ server }: { server: boolean }) {
  return <>{server ? THROUGH_GATEWAY : THROUGH_COMPUTER}</>;
}
