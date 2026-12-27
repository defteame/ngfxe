// SPDX-License-Identifier: MPL-2.0
// The demo core's stand-in phone that takes files (`./mockSend.ts`): a file given to it goes into its menu, and one put
// into a folder is only saved there, sent again too.

import { describe, expect, it } from "vitest";

import type { ContentView, PhoneFolder } from "@ngfxe/core";

import { says } from "../model/content/says";
import { sendQueue } from "./mockSend";

const CARD: PhoneFolder = { folder: ["Memory card"], held: { path: [], words: "Memory card", card: true } };

describe("the demo phone's queue", () => {
  it("installs a program given to it, and saves one put into a folder", () => {
    let view: ContentView | null = null;
    const queue = sendQueue("installed", true, (v) => {
      view = v;
    });
    const lines = () => (view?.items ?? []).map((i) => says(i).line);
    const game = () => new File(["x"], "Game.jar");
    queue.install([game()]);
    queue.install([game()], CARD);
    expect(lines()).toEqual(["Installed in the phone's menu", "Saved in Memory card"]);
    queue.command({ op: "retry", item: 2 });
    expect(lines()[1]).toBe("Saved in Memory card");
  });
});
