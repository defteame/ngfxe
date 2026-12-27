// SPDX-License-Identifier: MPL-2.0
// Stop's choices: for each state of a phone, the rows the dialog shows — in the order the keyboard walks them: the
// recommended one first, the one that keeps nothing last — and what each says is kept.

import { describe, expect, it } from "vitest";

import { STOP_ARM_MS, stopRows, type StopFacts } from "./stopChoices";

const RUNNING: StopFacts = {
  keeps: true,
  unsaved: false,
  downloads: true,
  powered: true,
  powerKey: true,
  instance: true,
};

/** A table of the rows: each choice, whether it is the default. */
function order(f: StopFacts): [string, boolean][] {
  return stopRows(f).map((r) => [r.choice, r.recommended]);
}

describe("Stop's choices", () => {
  it("offers four for a running instance: its own switching off first and recommended, the deleting last", () => {
    expect(order(RUNNING)).toEqual([
      ["off", true],
      ["now", false],
      ["snapshot", false],
      ["delete", false],
    ]);
    const rows = stopRows(RUNNING);
    expect(rows.map((r) => r.title)).toEqual([
      "Switch off and stop",
      "Stop now",
      "Save snapshot and stop",
      "Stop and delete this phone instance",
    ]);
    // each says what is kept
    expect(rows[0]?.words).toBe("Shuts down first; everything saved is kept.");
    expect(rows[1]?.words).toBe("What it saved stays; anything open is lost.");
    expect(rows[2]?.words).toBe("Saves this moment, then stops.");
    expect(rows[3]?.words).toBe("Deletes it and everything in it; can't be undone. Its flash image stays.");
  });

  it("has one default, never the destructive one; only the deleting is destructive, and it is last", () => {
    const states: StopFacts[] = [];
    for (const keeps of [true, false]) {
      for (const powered of [true, false]) {
        for (const powerKey of [true, false]) {
          for (const instance of [true, false]) {
            for (const unsaved of [false, "refused"] as const) {
              states.push({ keeps, unsaved, downloads: true, powered, powerKey, instance });
            }
          }
        }
      }
    }
    for (const f of states) {
      const rows = stopRows(f);
      expect(rows.filter((r) => r.recommended)).toHaveLength(1);
      expect(rows[0]?.recommended).toBe(true);
      expect(rows[0]?.destructive).toBe(false);
      const gone = rows.filter((r) => r.destructive);
      expect(gone.map((r) => r.choice)).toEqual(f.instance ? ["delete"] : []);
      if (f.instance) expect(rows[rows.length - 1]?.choice).toBe("delete");
      // stopping at once and a snapshot are always there
      expect(rows.some((r) => r.choice === "now")).toBe(true);
      expect(rows.some((r) => r.choice === "snapshot")).toBe(true);
      // the firmware's own switching off: where it is on, has the key, and keeps what it writes
      expect(rows.some((r) => r.choice === "off")).toBe(f.keeps && f.unsaved === false && f.powered && f.powerKey);
    }
  });

  it("reads for a phone already switched off: stopping now loses nothing, and is the default", () => {
    const rows = stopRows({ ...RUNNING, powered: false });
    expect(rows.map((r) => [r.choice, r.recommended])).toEqual([
      ["now", true],
      ["snapshot", false],
      ["delete", false],
    ]);
    expect(rows[0]?.words).toBe("Nothing is lost.");
    expect(rows[1]?.words).toBe("Saves a snapshot, then stops.");
  });

  it("says of a phone that keeps no memory that everything since it started goes, and offers no switching off", () => {
    const rows = stopRows({ ...RUNNING, keeps: false });
    expect(rows.map((r) => r.choice)).toEqual(["now", "snapshot", "delete"]);
    expect(rows[0]?.words).toBe("Everything since it started is lost; snapshots stay.");
  });

  it("puts a snapshot first for a phone that isn't being saved, promises nothing kept, and always has a way to stop", () => {
    for (const powered of [true, false]) {
      const rows = stopRows({ ...RUNNING, unsaved: "refused", powered });
      expect(rows.map((r) => [r.choice, r.title, r.words, r.recommended])).toEqual([
        ["snapshot", "Save snapshot and stop", "Downloads a snapshot of this moment, then stops.", true],
        ["now", "Stop without saving", "Everything that isn't saved is lost.", false],
        ["delete", "Stop and delete this phone instance", rows[2]?.words, false],
      ]);
    }
    // on a computer a snapshot goes where the phone isn't being saved: it is tried, not promised
    expect(stopRows({ ...RUNNING, unsaved: "refused", downloads: false })[0]?.words).toBe(
      "Saves a snapshot of this moment if it can, then stops.",
    );
    // one that keeps no memory by its configuration has nothing to be saved
    expect(stopRows({ ...RUNNING, keeps: false, unsaved: "refused" })).toEqual(stopRows({ ...RUNNING, keeps: false }));
  });

  it("offers the export first for a phone whose files are gone, then stopping without it, and no snapshot", () => {
    for (const powered of [true, false]) {
      expect(stopRows({ ...RUNNING, unsaved: "gone", powered })).toEqual([
        {
          choice: "export",
          title: "Export phone instance…",
          words: "Downloads the phone as it is now, to import later.",
          recommended: true,
          destructive: false,
        },
        {
          choice: "now",
          title: "Stop without saving",
          words: "What isn't exported is lost.",
          recommended: false,
          destructive: false,
        },
      ]);
    }
  });

  it("offers no deleting for a flash image run as it is, and no switching off without a power key", () => {
    expect(order({ ...RUNNING, instance: false })).toEqual([
      ["off", true],
      ["now", false],
      ["snapshot", false],
    ]);
    expect(order({ ...RUNNING, powerKey: false })).toEqual([
      ["now", true],
      ["snapshot", false],
      ["delete", false],
    ]);
  });

  it("says the deleting cannot be undone and the flash image stays, counting nothing: everything in it goes", () => {
    const words = stopRows(RUNNING)[3]?.words ?? "";
    expect(words).toContain("can't be undone");
    expect(words).toContain("Its flash image stays.");
    expect(words).not.toMatch(/\d+ snapshots?/);
  });

  it("leaves the destructive row unarmed for the dialog's first moments", () => {
    expect(STOP_ARM_MS).toBeGreaterThanOrEqual(400);
    expect(STOP_ARM_MS).toBeLessThanOrEqual(1000);
  });
});
