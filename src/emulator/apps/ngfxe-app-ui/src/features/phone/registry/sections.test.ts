// SPDX-License-Identifier: MPL-2.0
// Where the sections stand by the layout (`./sections.ts`, `../../../shared/layout/shell.ts`): the phone's sheet has
// every section as a tab, except the key map under its ⋯ under a finger alone; the desktop's and the tablet's menus
// read `sectionsShown` whole.

import { describe, expect, it } from "vitest";

import { DESKTOP_LAYOUT, type Layout } from "@ngfxe/ui-kit/layout";

import { fingerOnly, shellLayout } from "../../../shared/layout/shell";
import { sectionsShown, sheetTabs, UNDER_MORE } from "./sections";

const PHONE: Layout = {
  density: "comfortable",
  pointer: { fine: false, coarse: true, hover: false },
  viewport: "phone",
  orientation: "portrait",
};
/** A phone with a mouse or a trackpad beside it: a fine pointer there, the primary one still a finger's. */
const PHONE_WITH_MOUSE: Layout = { ...PHONE, pointer: { ...PHONE.pointer, fine: true } };
/** A tablet with a trackpad: its pointer hovers. */
const TABLET_TRACKPAD: Layout = { ...PHONE, viewport: "large", pointer: { fine: true, coarse: false, hover: true } };
/** A desktop's narrow window (the phone's shell under a mouse). */
const NARROW_DESKTOP: Layout = { ...DESKTOP_LAYOUT, viewport: "phone", density: "comfortable" };

const ids = (l: Layout, developer = false) =>
  sheetTabs(sectionsShown(developer), shellLayout(l, { width: 390, height: 844 }, "web").fingerOnly).map((s) => s.id);

describe("a finger alone", () => {
  it("is the primary pointer coarse with none that hovers and no fine one", () => {
    expect(fingerOnly(PHONE.pointer)).toBe(true);
    expect(fingerOnly(PHONE_WITH_MOUSE.pointer)).toBe(false);
    expect(fingerOnly(TABLET_TRACKPAD.pointer)).toBe(false);
    expect(fingerOnly(DESKTOP_LAYOUT.pointer)).toBe(false);
    // a stylus or a hovering pen with a coarse primary: it hovers, a keyboard as likely as not
    expect(fingerOnly({ fine: false, coarse: true, hover: true })).toBe(false);
  });

  it("is the shell's layout's, in every shell", () => {
    expect(shellLayout(PHONE, { width: 390, height: 844 }, "web")).toMatchObject({ shell: "phone", fingerOnly: true });
    expect(shellLayout(NARROW_DESKTOP, { width: 390, height: 844 }, "web")).toMatchObject({
      shell: "phone",
      fingerOnly: false,
    });
    expect(shellLayout(DESKTOP_LAYOUT, { width: 1440, height: 900 }, "web").fingerOnly).toBe(false);
  });
});

describe("the phone's sheet's tabs", () => {
  it("are five under a finger alone, the key map under the ⋯", () => {
    expect(UNDER_MORE).toEqual(["keyboard"]);
    expect(ids(PHONE)).toEqual(["actions", "config", "snapshots", "status", "logs"]);
  });

  it("keep Keys where a fine pointer is there or the pointer hovers", () => {
    const all = ["actions", "config", "keyboard", "snapshots", "status", "logs"];
    expect(ids(PHONE_WITH_MOUSE)).toEqual(all);
    expect(ids(NARROW_DESKTOP)).toEqual(all);
    expect(ids(TABLET_TRACKPAD)).toEqual(all);
  });

  it("keep the developer's section last where its options are shown, the key map still under the ⋯", () => {
    expect(ids(PHONE, true)).toEqual(["actions", "config", "snapshots", "status", "logs", "developer"]);
  });

  it("leave the sections themselves whole: every other way in still opens the key map", () => {
    expect(sectionsShown(false).map((s) => s.id)).toContain("keyboard");
  });
});
