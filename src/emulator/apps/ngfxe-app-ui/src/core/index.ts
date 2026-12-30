// SPDX-License-Identifier: MPL-2.0
// Which core the page runs: the machine's (`@ngfxe/core`'s client over the wasm core in its worker) unless the address
// asks for `?core=mock` (`@ngfxe/core`'s fake phone) or `?core=demo` (this package's demo core, a chunk of its own; its
// options are `MockOptions` in `./mock.ts`).

import type { EnvFile } from "@ngfxe/core";

import { flagText, resolveFlags, type Flags } from "./flags";
import { stillAsked } from "./still";
import type { Core } from "./types";

type CoreKind = "wasm" | "mock" | "demo";

/** The core the flags name (`debug.core`: `?core=`), else the machine's. */
export function coreKindOfFlags(flags: Flags): CoreKind {
  const c = flagText(flags, "debug.core");
  return c === "mock" || c === "demo" ? c : "wasm";
}

/** The core the page's query names, else the machine's. */
export function coreKindOf(search: string): CoreKind {
  return coreKindOfFlags(resolveFlags(search, null, null));
}

/** Starts a core of that kind (`search`: the page's query, for the demo's options; `given`: the page's environment
 *  and flags, for the machine's). */
export async function createCore(
  kind: CoreKind,
  search = "",
  given?: { env: EnvFile | null; flags: Flags },
): Promise<Core> {
  if (kind === "demo") {
    const { createMockCore, isFail, isQueuedDemo } = await import("./mock");
    const { isCardDemo, isFilesDemo } = await import("./mockFiles");
    const { isLightScript } = await import("./mockLights");
    const { isPersonalDemo } = await import("./mockPersonal");
    const { isReceivedDemo } = await import("./mockReceived");
    const { isSendDemo } = await import("./mockSend");
    const q = new URLSearchParams(search);
    const ready = q.get("ready");
    const fail = q.get("fail");
    const fetching = q.get("fetch");
    const lights = q.get("lights");
    const skins = q.get("skins");
    const compass = q.get("compass");
    const uses = q.get("uses");
    const storage = q.get("storage");
    const phoneFiles = q.get("phonefiles");
    const card = q.get("card");
    const queue = q.get("queue");
    const came = q.get("came");
    const headset = q.get("headset");
    const personal = q.get("personal");
    const nav = q.get("nav");
    return createMockCore({
      noPhones: q.get("phones") === "none",
      logBurst: Number(q.get("logs") ?? "0") || 0,
      // The hardware models' checks a phone's wake-ups raise, in its log (the Logs section's developer's lines)
      checks: q.get("checks") === "1",
      // A model's pre-built list and Stop's dialog in their states
      ...(ready === "none" || ready === "older" || ready === "own" ? { ready } : {}),
      noFiles: q.get("files") === "none",
      // A die no phone the demo runs takes (Home's Files no phone can run)
      unrunnable: q.get("unrunnable") === "1",
      ...(isFail(fail) ? { fail } : {}),
      // The core's start never answered (the starting page)
      ...(q.get("start") === "held" ? { start: "held" as const } : {}),
      // A pre-built image's download slow, or failing part way
      ...(fetching === "slow" || fetching === "fail" ? { fetch: fetching } : {}),
      // The install queue's corner beside the size control, with files in it as the phone starts
      queue: queue === "1" || isQueuedDemo(queue),
      ...(isQueuedDemo(queue) ? { queued: queue } : {}),
      // A program on its way to the phone, up to a state
      ...(isSendDemo(queue) ? { send: queue } : {}),
      // Files the phone sent to the PC
      ...(isReceivedDemo(came) ? { came } : {}),
      // A phone with Bluetooth, a headset near it: not taken up by the phone, taken up, or with a call on it
      ...(headset === "near" || headset === "connected" || headset === "call" ? { headset } : {}),
      // The way to the site's gateway down while the phone uses it
      ...(q.get("relay") === "down" ? { relay: "down" as const } : {}),
      // Its state not kept
      ...(q.get("saved") === "not" ? { saved: "not" as const } : {}),
      // The demo board's lights of its own and the script its grips play
      ...(isLightScript(lights) ? { lights } : {}),
      // The vibra's motor held on from the phone's start
      ...(q.get("vibra") === "on" ? { vibra: "on" as const } : {}),
      // The browser's count for the site wrong, which *Storage…* never shows; its database silent
      ...(storage === "wrong" || storage === "silent" || storage === "gone" ? { storage } : {}),
      // The Skins page empty, with a draft listed, titled a sentence long as the built-in packages are, with the
      // curved package beside the built-in one, the Demo Phone drawn as an SVG picture or on its side (its screen
      // turned), the two-pose phone, the communicator, the phone of one wide display, or the
      // Skins page as a person's may be
      ...(skins === "none" ||
      skins === "draft" ||
      skins === "long" ||
      skins === "curves" ||
      skins === "svg" ||
      skins === "turned" ||
      skins === "poses" ||
      skins === "communicator" ||
      skins === "wide" ||
      skins === "library"
        ? { skins }
        : {}),
      // The Demo phone with a compass and a thermometer, its compass measuring or calibrating from power-on
      ...(compass === "measuring" || compass === "calibrating" ? { compass } : {}),
      // The camera and the microphone in use from a phone's start
      ...(uses === "camera" || uses === "mic" || uses === "both" ? { uses } : {}),
      // Sounds kept whole the Demo phone made before, offered as it starts in LLE mode
      ...(Number(q.get("sounds") ?? "0") > 0 ? { sounds: Math.min(100, Number(q.get("sounds"))) } : {}),
      // The demo phones' own files in another state, a save of them held half way, a host that asks where a save goes
      ...(isFilesDemo(phoneFiles) ? { phoneFiles } : {}),
      // The kept phone last run by an older ngfxe (what Start asks then)
      olderKept: q.get("kept") === "older",
      // The demo phones with a slot for a memory card, and what is in it; a change of the card taking its time
      ...(isCardDemo(card) ? { card } : {}),
      ...(Number(q.get("cardwait") ?? "0") > 0 ? { cardWait: Math.min(120_000, Number(q.get("cardwait"))) } : {}),
      // Their files going on that card alone, or while they run over a link that shows their drives
      cardOnly: q.get("cardonly") === "1",
      cardApps: q.get("cardapps") === "1",
      // The demo phones' battery empty: they stay dark
      ...(q.get("battery") === "empty" ? { battery: "empty" as const } : {}),
      // The Demo phone's navigation key with a middle key, or a small stick with one (`nav=middle|stick`)
      ...(nav === "middle" || nav === "stick" ? { keys: ["select"] } : {}),
      ...(nav === "stick" ? { nav } : {}),
      drives: q.get("drives") === "1",
      // Its contacts and messages read in another state
      ...(isPersonalDemo(personal) ? { personal } : {}),
      saveHeld: q.get("save") === "held",
      saveLarge: q.get("save") === "large",
      desktop: q.get("host") === "desktop",
      // Held still for screenshots
      still: stillAsked(search),
    });
  }
  const { createNgMockCore, createWasmCore } = await import("./wasm");
  return kind === "mock" ? createNgMockCore() : createWasmCore(undefined, given);
}
