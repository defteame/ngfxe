// SPDX-License-Identifier: MPL-2.0
// The centre's views, in their strip's order: what the keys and the store know of them.

export const TABS = ["details", "contents", "preview", "hex", "die", "compare"] as const;
export type Tab = (typeof TABS)[number];
