// SPDX-License-Identifier: MPL-2.0
// The page as an installable app on screen: the install offer (a phone's or tablet's browser) and the newer build's
// notice. Nothing in the desktop app (the store never starts it there: `../../store/install.ts`).

import { InstallOffer } from "./InstallOffer";
import { UpdateNotice } from "./UpdateNotice";

export function Installable() {
  return (
    <>
      <InstallOffer />
      <UpdateNotice />
    </>
  );
}
