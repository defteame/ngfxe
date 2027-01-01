// SPDX-License-Identifier: MPL-2.0
// About's facts: the core's text read as sections of pairs, with the page's dash for the core's "--" and names in
// sentence case; and a phone's folder as a path line says it.

import { describe, expect, it } from "vitest";

import { aboutFacts, folderPlace } from "./aboutFacts";

describe("About's facts", () => {
  it("read sections of pairs, a value going on over a deeper line, each name in sentence case", () => {
    const text = [
      "Machine",
      "  model          Demo phone (AB-12)",
      "  firmware       V 01.00 -- demo board",
      "  DSP            a stand-in",
      "",
      "Window",
      "  isolation      cross-origin isolated:",
      "                 workers share memory",
      "  a line with no pair",
    ].join("\n");
    expect(aboutFacts(text)).toEqual([
      {
        title: "Machine",
        rows: [
          ["Model", "Demo phone (AB-12)"],
          ["Firmware", "V 01.00 — demo board"],
          ["DSP", "a stand-in"],
        ],
      },
      {
        title: "Window",
        rows: [["Isolation", "cross-origin isolated: workers share memory a line with no pair"]],
      },
    ]);
  });

  it("keep a section's first line with no pair as a row of its own", () => {
    expect(aboutFacts("Notes\n  just words")).toEqual([{ title: "Notes", rows: [["", "just words"]] }]);
  });
});

describe("a phone's folder", () => {
  it("is in this browser on the web, and its own path on the desktop", () => {
    expect(folderPlace("this browser's phones/demo-phone")).toEqual({
      lead: "In this browser:",
      path: "phones/demo-phone",
    });
    expect(folderPlace("C:\\Users\\a\\ngfxe\\phones\\my-6220")).toEqual({
      path: "C:\\Users\\a\\ngfxe\\phones\\my-6220",
    });
  });

  it("is under ngfxe in the Files app on Android, never the app's own path", () => {
    for (const files of ["/data/user/0/com.ngfxe.app/files", "/data/data/com.ngfxe.dev/files"])
      expect(folderPlace(`${files}/data/phones/my-6220/snapshots/a.snap`)).toEqual({
        lead: "In the Files app, under ngfxe:",
        path: "my-6220/snapshots/a.snap",
      });
  });
});
