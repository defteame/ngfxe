// SPDX-License-Identifier: MPL-2.0
// A memory card's icon, in lucide's own drawing (its 24 px grid, its stroke and its round ends): a card with a corner cut
// off and its contacts, as a memory card is. The lucide set in use has none.

import { createLucideIcon } from "lucide-react";

export const MemoryCardIcon = createLucideIcon("memory-card", [
  ["path", { d: "M10 3h7a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V8z", key: "card" }],
  ["path", { d: "M10 7v2", key: "pin-1" }],
  ["path", { d: "M13 7v2", key: "pin-2" }],
  ["path", { d: "M16 7v2", key: "pin-3" }],
]);
