// SPDX-License-Identifier: MPL-2.0
// The sign of a phone's lid, open or closed, for every control that moves it: the lid over the edge of the phone's lower
// half. Drawn here in lucide's own drawing (its 24 px grid, its stroke and its round ends), whose folding signs are arrows
// alone, which over a wide phone say larger and smaller. What a press does is in the words beside it.

import { createLucideIcon } from "lucide-react";

export const LidIcon = createLucideIcon("lid", [
  ["rect", { x: "3.75", y: "3.75", width: "16.5", height: "10.5", rx: "1.5", key: "lid" }],
  ["path", { d: "M2.25 18.75h19.5", key: "phone" }],
]);
