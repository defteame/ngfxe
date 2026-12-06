// SPDX-License-Identifier: MPL-2.0
// A product type's tabs, on its page and in the side panel (`?tab=`); Facts is the default.

export const PRODUCT_TABS = ["facts", "photos", "hardware", "builds", "relations", "questions", "sources"] as const;
export type ProductTab = (typeof PRODUCT_TABS)[number];

/** A tab's name from its address form; Facts for anything else. */
export const tabOf = (text: string | null | undefined): ProductTab => PRODUCT_TABS.find((t) => t === text) ?? "facts";
