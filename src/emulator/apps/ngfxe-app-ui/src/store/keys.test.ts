// SPDX-License-Identifier: MPL-2.0
// The keys the page keeps its settings under, each from its home, pinned: a kept setting is read back only under the
// key it was written with, so a renamed key forgets it.

import { describe, expect, it } from "vitest";

import { FLAGS_STORED } from "@ngfxe/core";
import { DENSITY_KEY, HUE_KEY, LEGACY_HUE_KEY, LEGACY_MODE_KEY, MODE_KEY, UI_THEME_KEY } from "@ngfxe/ui-kit/theme";

import { DSP_KEY } from "../core/dsp";
import { FAMILY_KEY } from "../core/family";
import { rememberedKey } from "../model/library/tryPhones";
import { SATURATION_KEY, STRENGTH_KEY } from "../model/lights/stageLight";
import { HOME_BEFORE, seenKey } from "../model/privacy/seen";
import { ANDROID_DISMISSED_KEY, DISMISSED_KEY, RAN_KEY } from "../model/pwa/offer";
import { sizeKey } from "../model/skin/size";
import { AUDIO_QUEUE_KEY } from "./audioQueue";
import { COUNTS_KEY } from "./counts";
import { BUZZ_KEY, BUZZ_LEVEL_KEY, HAPTICS_KEY, VIBRA_LOOK_KEY, VIBRATE_KEY } from "./feel";
import { DEV_DETAILS_KEY } from "./log";
import { STAGE_KEY, stageKey } from "./store";
import {
  BAR_KEY,
  COMMAND_WORDS_KEY,
  DEVELOPER_KEY,
  DITHER_AMOUNT_KEY,
  DITHER_KIND_KEY,
  FAST_START_KEY,
  IMMERSIVE_KEY,
  KEYS_AT_KEY,
  INSPECTOR_KEY,
  MENU_KEY,
  NAV_SLIDE_KEY,
  PAGE_TURN_KEY,
  pageTurnOf,
  PRECISE_PEN_KEY,
  precisePensOf,
  saidOf,
  SHOWN_AS_KEY,
  shownAsOf,
  SKIN_PANEL_KEYS,
  SKIN_PANEL_SIZE_KEYS,
  UPRIGHT_KEY,
  USED_KEY,
} from "./ui";

describe("the kept settings' keys", () => {
  it("stay as every earlier build wrote them", () => {
    expect({
      ANDROID_DISMISSED_KEY,
      AUDIO_QUEUE_KEY,
      BAR_KEY,
      BUZZ_KEY,
      BUZZ_LEVEL_KEY,
      COMMAND_WORDS_KEY,
      COUNTS_KEY,
      DENSITY_KEY,
      DEV_DETAILS_KEY,
      DEVELOPER_KEY,
      DISMISSED_KEY,
      DITHER_AMOUNT_KEY,
      DITHER_KIND_KEY,
      DSP_KEY,
      FAMILY_KEY,
      FAST_START_KEY,
      FLAGS_STORED,
      HAPTICS_KEY,
      HOME_BEFORE,
      HUE_KEY,
      KEYS_AT_KEY,
      IMMERSIVE_KEY,
      INSPECTOR_KEY,
      LEGACY_HUE_KEY,
      LEGACY_MODE_KEY,
      MENU_KEY,
      MODE_KEY,
      NAV_SLIDE_KEY,
      PAGE_TURN_KEY,
      PRECISE_PEN_KEY,
      RAN_KEY,
      SATURATION_KEY,
      SHOWN_AS_KEY,
      STAGE_KEY,
      STRENGTH_KEY,
      UI_THEME_KEY,
      UPRIGHT_KEY,
      USED_KEY,
      VIBRA_LOOK_KEY,
      VIBRATE_KEY,
    }).toEqual({
      ANDROID_DISMISSED_KEY: "ngfxe.install.dismissed.android",
      AUDIO_QUEUE_KEY: "ngfxe.audioQueue",
      BAR_KEY: "ngfxe.bar",
      BUZZ_KEY: "ngfxe.vibra.buzz",
      BUZZ_LEVEL_KEY: "ngfxe.vibra.buzz.level",
      COMMAND_WORDS_KEY: "ngfxe.command-words",
      COUNTS_KEY: "ngfxe.counts",
      DENSITY_KEY: "ngfxe.density",
      DEV_DETAILS_KEY: "ngfxe.log.developer",
      DEVELOPER_KEY: "ngfxe.developer",
      DISMISSED_KEY: "ngfxe.install.dismissed",
      DITHER_AMOUNT_KEY: "ngfxe.dither.amount",
      DITHER_KIND_KEY: "ngfxe.dither.kind",
      DSP_KEY: "ngfxe.dsp",
      FAMILY_KEY: "ngfxe.family",
      FAST_START_KEY: "ngfxe.start.fast",
      FLAGS_STORED: "ngfxe.flags",
      HAPTICS_KEY: "ngfxe.haptics",
      HOME_BEFORE: "ngfxe.home.models",
      HUE_KEY: "ngfxe.hue",
      IMMERSIVE_KEY: "ngfxe.immersive",
      INSPECTOR_KEY: "ngfxe.inspector",
      KEYS_AT_KEY: "ngfxe.keys-at",
      LEGACY_HUE_KEY: "ngfxe.accent",
      LEGACY_MODE_KEY: "ngfxe.theme",
      MENU_KEY: "ngfxe.menu",
      MODE_KEY: "ngfxe.mode",
      NAV_SLIDE_KEY: "ngfxe.nav.slide",
      PAGE_TURN_KEY: "ngfxe.page-turn",
      PRECISE_PEN_KEY: "ngfxe.pen.precise",
      RAN_KEY: "ngfxe.install.ran",
      SATURATION_KEY: "ngfxe.stage.saturation",
      SHOWN_AS_KEY: "ngfxe.shown-as",
      STAGE_KEY: "ngfxe.stage",
      STRENGTH_KEY: "ngfxe.stage.strength",
      UI_THEME_KEY: "ngfxe.ui-theme",
      UPRIGHT_KEY: "ngfxe.upright",
      USED_KEY: "ngfxe.used",
      VIBRA_LOOK_KEY: "ngfxe.vibra.shake",
      VIBRATE_KEY: "ngfxe.vibra.vibrate",
    });
    expect(SKIN_PANEL_KEYS).toEqual({ left: "ngfxe.skin-editor.checklist", right: "ngfxe.skin-editor.properties" });
    expect(SKIN_PANEL_SIZE_KEYS).toEqual({
      left: "ngfxe.skin-editor.structure-width",
      right: "ngfxe.skin-editor.properties-width",
      skin: "ngfxe.skin-editor.skin-part-height",
    });
  });

  it("stay as every earlier build wrote them, where a key names its phone, id or notice", () => {
    expect(sizeKey("p1", true)).toBe("ngfxe.size.p1.tall");
    expect(sizeKey("p1", false)).toBe("ngfxe.size.p1.wide");
    expect(rememberedKey("6220")).toBe("ngfxe.try.6220");
    expect(stageKey("RH-20")).toBe("ngfxe.stage.model.RH-20");
    expect(seenKey("home", 2)).toBe("ngfxe.privacy.v2.home");
  });

  it("are read back as they can be: a phone's choices that are known, nothing of a text that is none", () => {
    const kept = '{"a":{"open":"large","closed":"sideways"},"b":{"open":3},"c":"whole","d":{"":"whole"},"e":null}';
    expect(shownAsOf(kept)).toEqual({ a: { open: "large" }, d: { "": "whole" } });
    expect(shownAsOf('{"a":{"open":"toString"}}')).toEqual({});
    // a way there is no more is none chosen
    expect(shownAsOf('{"a":{"open":"keyboard","closed":"whole"},"b":{"open":"keyboard"}}')).toEqual({
      a: { closed: "whole" },
    });
    expect(saidOf('{"a":true,"b":false,"c":"true"}')).toEqual({ a: true });
    expect(pageTurnOf('{"side":-90,"sensor":false}')).toEqual({ side: -90, sensor: false, times: 0 });
    expect(pageTurnOf('{"side":45,"sensor":"yes"}')).toEqual({ side: 90, sensor: null, times: 0 });
    for (const none of [null, undefined, "", "[", "null", "7"])
      expect([shownAsOf(none), saidOf(none), pageTurnOf(none)]).toEqual([{}, {}, { side: 90, sensor: null, times: 0 }]);
    expect([...precisePensOf('["a",3,"b"]')]).toEqual(["a", "b"]);
    for (const none of [null, undefined, "", "[", "null", "{}"]) expect(precisePensOf(none).size).toBe(0);
  });
});
