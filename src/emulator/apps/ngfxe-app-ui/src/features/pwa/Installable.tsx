// SPDX-License-Identifier: MPL-2.0
// The page as an installable app, whichever page of it is shown: the newer build's notice, and that a phone has run here,
// which the offer to install it waits for (`./InstallOffer.tsx`, among Home's notes). Nothing in an app of its own (the
// store never starts it there: `../../store/install.ts`).

import { useEffect } from "react";

import { useApp } from "../../store/context";
import { notePhoneRan } from "../../store/install";
import { UpdateNotice } from "./UpdateNotice";

export function Installable() {
  const running = useApp((s) => s.phone !== null);
  useEffect(() => {
    if (running) notePhoneRan();
  }, [running]);
  return <UpdateNotice />;
}
