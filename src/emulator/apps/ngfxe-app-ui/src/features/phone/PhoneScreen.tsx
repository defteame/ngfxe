// SPDX-License-Identifier: MPL-2.0
// The running phone's screen of the app: the phone's view while one is open, else nothing (Home's).

import { useApp } from "../../store/context";
import { PhoneView } from "./PhoneView";

/** The phone view while a phone runs. */
export function PhoneScreen() {
  const phone = useApp((s) => s.phone);
  return phone ? <PhoneView key={phone.session} phone={phone} /> : null;
}
