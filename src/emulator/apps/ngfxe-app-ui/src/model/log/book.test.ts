// SPDX-License-Identifier: MPL-2.0
// The Logs section's book (`./book.ts`): identical lines once with their count and latest time, the hardware model's
// near-identical lines grouped, developer's lines marked, the memory capped, and the lines as they came for Copy and
// Save.

import { describe, expect, it, vi } from "vitest";

import { ENTRIES_KEPT, LogBook, RAW_KEPT, VALUES_KEPT, varies, type LogEntry } from "./book";

/** An entry that is there (a test's: it throws where an assertion would hide a miss). */
function must(e: LogEntry | undefined): LogEntry {
  if (!e) throw new Error("no such entry");
  return e;
}

const L1C = (v: number) => {
  const hex = (n: number) => `0x${n.toString(16).toUpperCase().padStart(8, "0")}`;
  return `[L1c] fake.FAKEWAKE (+0x042): wrote ${hex(v)}, bits ${hex(v & ~0xf)} are outside the declared contract 0x0000000F  (pc=0x0001F491)`;
};

describe("the log's book", () => {
  it("keeps an identical line once, with how often it came and when last", () => {
    const b = new LogBook();
    b.add("firmware  RH-20  V 6.34", 1000);
    b.add("NET  the phone rings", 2000);
    b.add("firmware  RH-20  V 6.34", 3000);
    b.add("firmware  RH-20  V 6.34", 4000);
    const [first, second] = b.entries();
    expect(b.entries()).toHaveLength(2);
    expect(first).toMatchObject({ text: "firmware  RH-20  V 6.34", count: 3, last: 4000, dev: false, values: null });
    expect(second).toMatchObject({ text: "NET  the phone rings", count: 1, last: 2000 });
    expect(varies(must(first))).toBe(false);
    // at its first place: the order lines first came in
    expect(b.entries().map((e) => e.id)).toEqual([0, 1]);
    expect(b.lines).toBe(4);
  });

  it("keeps the hardware model's lines of one register and pc under the first, their values counted", () => {
    const b = new LogBook();
    for (let i = 0; i < 1284; i++) b.add(L1C([0x387e, 0xffff, 0x03c2][i % 3] ?? 0), i);
    expect(b.entries()).toHaveLength(1);
    const e = must(b.entries()[0]);
    expect(e.text).toBe(L1C(0x387e));
    expect(e.count).toBe(1284);
    expect(e.dev).toBe(true);
    expect(varies(e)).toBe(true);
    expect([...(e.values ?? [])]).toEqual([
      ["0x0000387E", 428],
      ["0x0000FFFF", 428],
      ["0x000003C2", 428],
    ]);
    expect(b.devLines).toBe(1284);
  });

  it("keeps a group of one value as an identical line, and counts the values past its list", () => {
    const one = new LogBook();
    for (let i = 0; i < 5; i++) one.add(L1C(0x387e), i);
    expect(varies(must(one.entries()[0]))).toBe(false);
    expect(one.entries()[0]?.count).toBe(5);
    const many = new LogBook();
    for (let i = 0; i < VALUES_KEPT + 10; i++) many.add(L1C(0x1000 + i), i);
    const e = must(many.entries()[0]);
    expect(e.values?.size).toBe(VALUES_KEPT);
    expect(e.otherValues).toBe(10);
    expect(e.count).toBe(VALUES_KEPT + 10);
  });

  it("marks and counts the developer's lines, a person's apart", () => {
    const b = new LogBook();
    b.add('TRC ts=1 port=0xEF ch=(unbound)(0) text "HW init done"', 0);
    b.add("NET  the phone answers: call active", 0);
    b.add("INVARIANT regfile: nested device read (step 4)", 0);
    b.add("INVARIANT regfile: nested device read (step 9)", 0);
    expect(b.entries().map((e) => e.dev)).toEqual([true, false, true]);
    expect(b.devLines).toBe(3);
    expect(b.lines).toBe(4);
  });

  it("tells its view at a flush, once, and only when something came", () => {
    const b = new LogBook();
    const told = vi.fn();
    const off = b.subscribe(told);
    const v0 = b.version();
    for (let i = 0; i < 5000; i++) b.add(L1C(i), i);
    expect(told).not.toHaveBeenCalled();
    b.flush();
    b.flush();
    expect(told).toHaveBeenCalledTimes(1);
    expect(b.version()).toBe(v0 + 1);
    // a line again: its entry's changes move (its row drawn again), the others' do not
    const rev = must(b.entries()[0]).rev;
    b.add(L1C(1), 0);
    b.flush();
    expect(told).toHaveBeenCalledTimes(2);
    expect(must(b.entries()[0]).rev).toBe(rev + 1);
    off();
    b.add("x", 0);
    b.flush();
    expect(told).toHaveBeenCalledTimes(2);
  });

  it("keeps at most its cap of different lines, the least recently seen let go and counted", () => {
    const b = new LogBook();
    // a line that keeps coming, among a flood of lines each once
    for (let i = 0; i < 3 * ENTRIES_KEPT; i++) {
      b.add(`demo: line ${i}`, i);
      if (i % 10 === 0) b.add(L1C(i), i);
    }
    expect(b.entries().length).toBeLessThanOrEqual(ENTRIES_KEPT);
    // the repeated line, seen lately, is kept at its first place with every one of its lines counted
    const first = must(b.entries()[0]);
    expect(first.text).toBe(L1C(0));
    expect(first.count).toBe((3 * ENTRIES_KEPT) / 10);
    // the earliest of the flood let go, the latest kept, in order
    expect(b.entries().at(-1)?.text).toBe(`demo: line ${3 * ENTRIES_KEPT - 1}`);
    expect(b.entries().some((e) => e.text === "demo: line 0")).toBe(false);
    const kept = b.entries().reduce((n, e) => n + e.count, 0);
    expect(b.dropped + kept).toBe(b.lines);
    expect(b.droppedDev).toBe(0);
  });

  it("keeps a person's lines through a flood of a developer's, whose oldest go", () => {
    const b = new LogBook();
    const person = ["firmware  NHL-10  V 5.53.0", "NET  the phone rings (call from +15550100)"];
    for (const l of person) b.add(l, 0);
    const message = (i: number) => `DSP d2m @${i} 3C/86 len=6 obj=03<-08: 80 00`;
    for (let i = 0; i < 3 * ENTRIES_KEPT; i++) b.add(message(i), i);
    expect(b.entries().length).toBeLessThanOrEqual(ENTRIES_KEPT);
    expect(
      b
        .entries()
        .filter((e) => !e.dev)
        .map((e) => e.text),
    ).toEqual(person);
    expect(b.entries().at(-1)?.text).toBe(message(3 * ENTRIES_KEPT - 1));
    expect(b.dropped).toBeGreaterThan(0);
    expect(b.droppedDev).toBe(b.dropped);
  });

  it("keeps every line as it came for Copy and Save, up to its cap, the oldest let go and counted", () => {
    const b = new LogBook();
    b.add("a", 0);
    b.add("a", 0);
    b.add(L1C(1), 0);
    expect(b.rawLines()).toEqual(["a", "a", L1C(1)]);
    expect(b.rawLost()).toBe(0);
    const full = new LogBook();
    for (let i = 0; i < RAW_KEPT + 7; i++) full.add(`l${i}`, 0);
    const raw = full.rawLines();
    expect(raw).toHaveLength(RAW_KEPT);
    expect(full.rawKept()).toBe(RAW_KEPT);
    expect(raw[0]).toBe("l7");
    expect(raw.at(-1)).toBe(`l${RAW_KEPT + 6}`);
    expect(full.rawLost()).toBe(7);
  });

  it("forgets everything for a new session, and says so to its view", () => {
    const b = new LogBook();
    const told = vi.fn();
    b.subscribe(told);
    b.add(L1C(1), 0);
    b.add("x", 0);
    b.clear();
    expect(told).toHaveBeenCalledTimes(1);
    expect([b.entries().length, b.lines, b.devLines, b.rawLines().length, b.dropped]).toEqual([0, 0, 0, 0, 0]);
    b.add(L1C(1), 0);
    expect(b.entries()[0]?.count).toBe(1);
  });
});
