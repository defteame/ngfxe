// SPDX-License-Identifier: MPL-2.0
// Where the sections stand by the layout (`./sections.ts`, `../../../shared/layout/shell.ts`): the phone's sheet has five
// tabs at most, whatever the pointer, and the rest under its ⋯; the desktop's and the tablet's menus read
// `sectionsShown` whole.

import { describe, expect, it } from "vitest";

import { DESKTOP_LAYOUT, type Layout } from "@ngfxe/ui-kit/layout";

import { fingerOnly, shellLayout } from "../../../shared/layout/shell";
import { sectionsShown, sheetPages, sheetTabs, TABS_MAX } from "./sections";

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
  const ids = (sections: ReturnType<typeof sectionsShown>) => sections.map((s) => s.id);

  it("are the same five under a finger, a mouse and a stylus: the layout decides the shell, never the strip", () => {
    for (const l of [PHONE, PHONE_WITH_MOUSE, NARROW_DESKTOP])
      expect(shellLayout(l, { width: 390, height: 844 }, "web").shell).toBe("phone");
    expect(TABS_MAX).toBe(5);
    expect(ids(sheetTabs(sectionsShown(false, true)))).toEqual(["actions", "files", "config", "snapshots", "status"]);
  });

  it("keep the rest under the ⋯: the key map and the logs, and the developer's where its options are shown", () => {
    expect(ids(sheetPages(sectionsShown(false, true)))).toEqual(["keyboard", "logs"]);
    expect(ids(sheetPages(sectionsShown(true, true)))).toEqual(["keyboard", "logs", "developer"]);
    expect(ids(sheetTabs(sectionsShown(true, true)))).toEqual(["actions", "files", "config", "snapshots", "status"]);
  });

  it("have Logs in the room a phone without files leaves", () => {
    expect(ids(sheetTabs(sectionsShown(false, false)))).toEqual(["actions", "config", "snapshots", "status", "logs"]);
    expect(ids(sheetPages(sectionsShown(false, false)))).toEqual(["keyboard"]);
    expect(ids(sheetPages(sectionsShown(true, false)))).toEqual(["keyboard", "developer"]);
  });

  it("leave the sections themselves whole: every one is a tab or under the ⋯, in menu order", () => {
    for (const developer of [false, true])
      for (const files of [false, true]) {
        const all = sectionsShown(developer, files);
        expect(all.filter((s) => sheetTabs(all).includes(s) || sheetPages(all).includes(s))).toEqual(all);
      }
  });
});
