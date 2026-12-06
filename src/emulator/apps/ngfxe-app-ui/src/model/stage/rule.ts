// SPDX-License-Identifier: MPL-2.0
// A phone's stage where the person chose none, by the running theme's rule (`@ngfxe/ui-tokens`'s `ThemeStage`): the
// theme's default, except the products it names for Phone lights, which get Phone lights where the face has signalling
// lights and Minimal where not. A default is never a stage that phone is not offered (`offeredStages`). A release has
// the default theme alone, whose facts carry its rule (`RELEASE_STAGE`); a development build reads the running theme's
// entry (`../../app/stageRule.ts`).

import { STAGE } from "@ngfxe/theme-default/meta";
import type { ThemeStage } from "@ngfxe/ui-tokens/theme";

/** The release's rule: the default theme's (its generated facts). */
export const RELEASE_STAGE: ThemeStage = STAGE;

/** The stage a phone of `product` shows by `rule` where the person chose none (`lights`: its face has a signalling
 *  light); with no phone (`product` null), the theme's default. */
export function stageByDefault(
  rule: ThemeStage,
  product: string | null,
  lights: boolean,
): "minimal" | "dynamic" | "lights" {
  if (product !== null && rule.lights.includes(product)) return lights ? "lights" : "minimal";
  return rule.default;
}
