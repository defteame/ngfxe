// SPDX-License-Identifier: MPL-2.0
// The phone's status in words (`./status.ts`): the status card's rows, the connectors' states, the screen's dimming.

import { describe, expect, it } from "vitest";

import {
  barsOf,
  clockText,
  dimFactor,
  emptyStatus,
  failed,
  failureText,
  keyDown,
  notStarted,
  plugState,
  stateName,
  statusRows,
} from "./status";
import { statusLine } from "../options/internet";

describe("the internet's status", () => {
  it("says what the host fetched, as the desktop says it (ngfxe_app_model::internet's cases)", () => {
    const v = { through: "this computer", as_served: false, requests: 1, answered: 1, octets: 593, last_error: null };
    expect(statusLine(v)).toBe("1 request, 593 B through this computer");
    // how the pages came and what still waits are left out: the line says what went through, and the last error
    expect(statusLine({ ...v, as_served: true, requests: 2 })).toBe("2 requests, 593 B through this computer");
    const w = { ...v, requests: 3, octets: 11_234, last_error: "no such site: nowhere.test" };
    expect(statusLine(w)).toBe("3 requests, 11.2 KB through this computer; error: no such site: nowhere.test");
    const rows = statusRows({ ...emptyStatus(), internet: w });
    expect(rows.at(-1)).toEqual({ label: "Internet", value: statusLine(w), tone: "warn" });
    expect(statusRows(emptyStatus()).some((r) => r.label === "Internet")).toBe(false);
    // the site's gateway while it fails: said beside the line, gone once it works
    const ok = { ...v, requests: 1, answered: 1 };
    const down = statusRows({ ...emptyStatus(), internet: ok }, { state: "unavailable", seconds: 20 });
    expect(down.at(-1)).toEqual({
      label: "Internet",
      value: `${statusLine(ok)}; No gateway`,
      tone: "warn",
    });
    const back = statusRows({ ...emptyStatus(), internet: ok }, { state: "working" });
    expect(back.at(-1)).toEqual({ label: "Internet", value: statusLine(ok), tone: "text" });
  });

  it("says ngfxe's gateway in a browser, as the web core says it (ngfxe_app_model::internet::THROUGH_RELAY)", () => {
    const v = { through: "ngfxe's gateway", as_served: true, requests: 1, answered: 1, octets: 593, last_error: null };
    expect(statusLine(v)).toBe("1 request, 593 B through ngfxe's gateway");
    expect(statusLine(v)).not.toContain("this computer");
  });
});

describe("the status card", () => {
  it("reads as the core's", () => {
    const s = {
      ...emptyStatus(),
      powered: true,
      drawn: true,
      display_light: 100,
      vbat_mv: 3950,
      net: "registered" as const,
      net_dbm: -62,
      net_name: "Test cell",
      guest_ms: 61_000,
      steps: 1_234_567,
    };
    const rows = statusRows(s);
    expect(rows.map((r) => [r.label, r.value])).toEqual([
      ["Power", "On"],
      ["Screen light", "100 %"],
      ["Keypad light", "Off"],
      ["Vibra", "Off"],
      ["Sound", "Silent"],
      ["Battery", "Full, never drains"],
      ["Network", "Test cell"],
      ["Call", "None"],
      ["Speed", "Realtime"],
      ["Machine time", "00:01:01"],
      ["Steps", "1,234,567"],
    ]);
    expect(rows[6]?.bars).toBe(4);
    expect(statusRows({ ...s, speed_pct: 73 })[8]).toMatchObject({ value: "73 % of real time", tone: "warn" });
    // the last second's own figure, also over 100
    expect(statusRows({ ...s, speed_pct: 111 })[8]).toMatchObject({ value: "Realtime (111 %)", tone: "text" });
    expect(statusRows({ ...s, speed_pct: 73, fast: true })[8]?.value).toBe("Unlimited (73 %)");
    // a failed phone has none: the last one measured would look as if it ran on
    expect(statusRows({ ...s, speed_pct: 73 }, null, false, false, true)[8]).toMatchObject({ value: "—", tone: "dim" });
    expect(statusRows({ ...s, paused: true })[8]?.value).toBe("Paused");
    // this system refused the code translator: said under the speed it explains
    expect(statusRows({ ...s, xlat_refused: "this system refused the translator its code" })[9]).toEqual({
      label: "Translator",
      value: "Off: this system refused the translator its code",
      tone: "warn",
    });
    expect(statusRows({ ...s, battery_cell: true, battery_permille: 805, charger: true })[5]?.value).toBe(
      "80.5 %, charger in",
    );
    expect(statusRows({ ...s, vbat_mv: 4584, charging: true })[5]).toMatchObject({
      value: "Full, never drains, charging",
      tone: "on",
    });
    // charging a battery too empty to start: off, as the head says, whatever its power says
    expect(statusRows(s, null, false, true)[0]).toMatchObject({ label: "Power", value: "Off", tone: "dim" });
    expect(statusRows({ ...s, net: "off" })[6]).toMatchObject({ value: "Off", tone: "dim" });
    expect(statusRows({ ...s, net: "searching" })[6]).toMatchObject({ value: "Searching…", bars: 0 });
    expect(statusRows({ ...s, net: "searching", drawn: false })[6]).toMatchObject({ value: "—", bars: 0 });
    expect(statusRows({ ...s, call: "ringing", call_peer: "+1555" })[7]?.value).toBe("Ringing: +1555");
    expect(
      statusRows({ ...s, call: "active", call_peer: "+1555", other_call: "ringing", other_call_peer: "+1666" }).slice(
        7,
        9,
      ),
    ).toEqual([
      { label: "Call", value: "In a call with +1555", tone: "on" },
      { label: "Second call", value: "Waiting: +1666", tone: "warn" },
    ]);
    expect(statusRows({ ...s, vibra: true, vibra_level: 9 })[3]).toMatchObject({
      value: "Running (level 9)",
      tone: "warn",
    });
    expect(statusRows({ ...s, sound: true, sound_hz: 1000 })[4]?.value).toBe("Tone 1000 Hz");
  });

  it("says whether the telephone is on, on a phone that switches it alone", () => {
    const s = { ...emptyStatus(), powered: true, drawn: true, net: "registered" as const, net_dbm: -62, net_name: "A" };
    const said = (telephone?: boolean) =>
      statusRows(telephone === undefined ? s : { ...s, telephone })
        .filter((r) => ["Power", "Telephone", "Network"].includes(r.label))
        .map((r) => [r.label, r.value]);
    expect(said()).toEqual([
      ["Power", "On"],
      ["Network", "A"],
    ]);
    expect(said(true)).toEqual([
      ["Power", "On"],
      ["Telephone", "On"],
      ["Network", "A"],
    ]);
    // off: it does not search
    expect(said(false)).toEqual([
      ["Power", "On"],
      ["Telephone", "Off"],
      ["Network", "—"],
    ]);
  });

  it("says that sounds and films may play wrong once the sound processor has left something out", () => {
    const s = { ...emptyStatus(), powered: true };
    const labels = (rows: ReturnType<typeof statusRows>) => rows.map((r) => r.label);
    expect(labels(statusRows(s))).not.toContain("Sounds and films");
    const rows = statusRows({ ...s, dsp_left_out: 3 });
    // under the sound's own row
    expect(rows[labels(rows).indexOf("Sound") + 1]).toEqual({
      label: "Sounds and films",
      value: "May play wrong",
      tone: "warn",
    });
  });

  it("says how long the phone ran on a second core, where one was asked for", () => {
    const s = { ...emptyStatus(), guest_ms: 61_000, second_core_ms: 42_900 };
    const row = (rows: ReturnType<typeof statusRows>) => rows.find((r) => r.label === "Second core");
    expect(row(statusRows(s))).toBeUndefined();
    expect(row(statusRows(s, null, true))).toEqual({
      label: "Second core",
      value: "Worked for 00:00:42",
      tone: "text",
    });
    expect(row(statusRows(emptyStatus(), null, true))).toEqual({
      label: "Second core",
      value: "Not used yet",
      tone: "dim",
    });
    // beside the machine's time, which it is read against
    expect(statusRows(s, null, true).map((r) => r.label)).toEqual(
      statusRows(s).flatMap((r) => (r.label === "Machine time" ? [r.label, "Second core"] : [r.label])),
    );
  });

  it("counts bars as the core does", () => {
    expect([-60, -70, -71, -85, -95, -100, -101].map(barsOf)).toEqual([4, 4, 3, 2, 1, 1, 0]);
  });

  it("writes the machine's time", () => {
    expect(clockText(0)).toBe("00:00:00");
    expect(clockText(3_723_999)).toBe("01:02:03");
  });
});

describe("the connectors", () => {
  it("say their state in the configuration's words, in sentence case", () => {
    const s = { ...emptyStatus(), powered: true, charger: true, charging: true, sim: "in" as const };
    expect(plugState(s, "charger")).toEqual({ on: true, words: "Charging" });
    expect(plugState({ ...s, charging: false }, "charger")?.words).toBe("Plugged in");
    expect(plugState({ ...s, charger: false, charging: false }, "charger")).toEqual({ on: false, words: "Unplugged" });
    expect(plugState(s, "headset")).toEqual({ on: false, words: "Unplugged" });
    expect(plugState(s, "hook")).toEqual({ on: false, words: "No headset" });
    expect(plugState({ ...s, headset: true, hook: true }, "hook")).toEqual({ on: true, words: "Held down" });
    expect(plugState({ ...s, headset: true }, "hook")).toEqual({ on: false, words: "Up" });
    // the button of an identified accessory, no basic headset in
    expect(plugState(s, "hook", true)).toEqual({ on: false, words: "Up" });
    expect(plugState({ ...s, hook: true }, "hook", true)).toEqual({ on: true, words: "Held down" });
    expect(plugState(s, "usb")).toEqual({ on: false, words: "Unplugged" });
    expect(plugState({ ...s, usb_cable: true }, "usb")).toEqual({ on: true, words: "Plugged in" });
    expect(plugState(s, "simout")).toEqual({ on: true, words: "Inserted" });
    expect(plugState({ ...s, sim: "out" }, "simout")?.words).toBe("Removed");
    expect(plugState({ ...s, sim: "none" }, "simout")?.words).toBe("None");
    expect(plugState(s, "5")).toBeUndefined();
  });

  it("dims the screen as the core's rendering does", () => {
    expect(dimFactor(true, 100)).toBe(100);
    expect(dimFactor(true, 0)).toBe(40);
    expect(dimFactor(false, 100)).toBe(40);
    expect(dimFactor(true, 50)).toBe(70);
  });

  it("reads the keys down, by their index", () => {
    const s = { ...emptyStatus(), keys_down: [0, 10, 101] };
    expect(keyDown(s, 0)).toBe(true);
    expect(keyDown(s, 10)).toBe(true);
    expect(keyDown(s, 9)).toBe(false);
    expect(keyDown(s, 101)).toBe(true);
    expect(keyDown(s, 100)).toBe(false);
    // a name the face has no key of
    expect(keyDown(s, -1)).toBe(false);
  });
});

describe("a failed session", () => {
  it("has a title and its words", () => {
    expect(failureText("running")).toBeUndefined();
    expect(failureText({ refused: ["a", "b"] })).toEqual({ title: "The phone did not start", why: "a\nb" });
    // the camera's picture refused: by its kind, whatever its line; another reason with the same line keeps it
    const line = "ngfxe: board demo has no camera for --camera";
    expect(failureText({ camera_refused: [line] })).toEqual({
      title: "The phone did not start",
      why: "This phone can't start with the chosen camera. Set the camera to the test card and start it again.",
    });
    expect(failureText({ refused: [line] })?.why).toBe(line);
    expect([notStarted({ camera_refused: [line] }), notStarted({ refused: [line] })]).toEqual([true, true]);
    const old = {
      key: "phone:a",
      file: "a.snap",
      later: false,
      without_card: false,
      with_sim: false,
      lines: ["inner words"],
    };
    expect(failureText({ old_snapshot: old })).toEqual({
      title: "This snapshot can't be continued",
      why: "It was made with an older version of ngfxe. You can make a new phone from it: its memory is as it was that day.",
    });
    expect(failureText({ old_snapshot: { ...old, later: true, without_card: true } })?.why).toBe(
      "It was made with a newer version of ngfxe. You can make a new phone from it: its memory is as it was that day. The memory card isn't in the snapshot, so the new phone has none.",
    );
    expect(failureText({ old_snapshot: { ...old, with_sim: true } })?.why).toBe(
      "It was made with an older version of ngfxe. You can make a new phone from it: its memory is as it was that day. The SIM card is as it is now.",
    );
    expect(failureText({ old_snapshot: { ...old, without_card: true, with_sim: true } })?.why).toMatch(
      / as it was that day\. The SIM card is as it is now\. The memory card isn't in the snapshot, so the new phone has none\.$/,
    );
    // the phone's other DSP: back to it where the phone has it, else the new phone alone
    expect(failureText({ old_snapshot: { ...old, lle: false } }, true)?.why).toBe(
      "It was made with the HLE DSP, and this phone has the LLE DSP now. To load it, set DSP to HLE in the phone's configuration, then start the phone from this snapshot. Or make a new phone from it: its memory is as it was that day.",
    );
    expect(failureText({ old_snapshot: { ...old, lle: true } }, true)?.why).toMatch(
      /^It was made with the LLE DSP, and this phone has the HLE DSP now\. To load it, set DSP to LLE /,
    );
    expect(failureText({ old_snapshot: { ...old, lle: false } }, false)?.why).toBe(
      "It was made with the HLE DSP, and this phone has the LLE DSP now. You can make a new phone from it: its memory is as it was that day.",
    );
    // the phone's settings were others: by their names where the snapshot tells them, back to them or a phone of its own
    const had = (settings: string[]) => failureText({ old_snapshot: { ...old, settings, with_sim: true } })?.why;
    expect(had(["network", "sim"])).toBe(
      "This phone had other settings when it was taken: Network, SIM card. To go on from it, set them back in the phone's configuration, then start the phone from this snapshot. Or make a phone from it: its memory is as it was that day. The SIM card is as it is now.",
    );
    expect(had([])).toMatch(
      /^This phone had other settings when it was taken: its network, SIM card, battery or camera\. To go on from it, set /,
    );
    expect(failureText({ panicked: "x" })?.title).toBe("The emulator failed");
    expect(failureText({ broken: "y" })?.title).toBe("The phone stopped working");
    expect(failureText({ ended: "z" })?.title).toBe("Run ended");
    expect(stateName("running")).toBe("running");
    expect(stateName({ ended: "z" })).toBe("failed: Run ended: z");
    // the model's report is for the log: the words name the part, and no address
    const sound = failureText({ sound_stopped: "stop at 006103h" });
    expect(sound?.title).toBe("The phone has stopped");
    expect(sound?.why).toMatch(/^Its sound processor stopped /);
    expect(sound?.why).not.toContain("006103h");
    expect(failed({ sound_stopped: "" })).toBe(true);
  });
});
