// SPDX-License-Identifier: MPL-2.0
// The log's lines sorted (`./lines.ts`): developer's families told by how they begin, a person's lines left alone, and
// the hardware model's near-identical lines grouped by register, contract and program counter.

import { describe, expect, it } from "vitest";

import { DEV_FAMILIES, devFamilyOf, groupOf, isDevLine } from "./lines";

// the core's lines of record, as `ngfxe-emu-core`'s `diag.rs` prints them
const L1C = (v: string, bits: string) =>
  `[L1c] fake.FAKEWAKE (+0x042): wrote 0x${v}, bits 0x${bits} are outside the declared contract 0x0000000F  (pc=0x0001F491)`;
const HOLE = "[reg] fake +0x0F0: WROTE 0x00000001 into a hole the block map declares RESERVED (pc=0x0134C1AE)";
const HOLE_READ = "[reg] fake +0x0F0: READ a hole the block map declares RESERVED (pc=0x0134C1AE)";
const RO = "[reg] fake.FAKESTATUS (+0x010): wrote 0x00000002 to a read-only register (pc=0x01447788)";
const WO = "[reg] fake.FAKEDLR (+0x020): read of a write-only register (pc=0x01447788)";
const INV = "INVARIANT regfile: nested device read -- a model re-entered the bus (step 42)";

describe("which lines are a developer's", () => {
  it("are the core's checks of its hardware models", () => {
    for (const l of [L1C("0000387E", "00003870"), HOLE, HOLE_READ, RO, WO, INV]) expect(isDevLine(l)).toBe(true);
    expect(devFamilyOf(L1C("0000387E", "00003870"))?.id).toBe("contract");
    expect(devFamilyOf(HOLE)?.id).toBe("block-map");
    expect(devFamilyOf(INV)?.id).toBe("invariant");
  });

  it("are the firmware's trace (by its form), the processors' messages, the poll detector, the DSP's comparison and translator, the record", () => {
    const dev = [
      'TRC ts=208524 port=0xEF ch=(unbound)(0) text "HW init done, entering main()."',
      "DTR  dsp trace 0x0040 [4] 0C00 4A34 2E36 3020",
      "DSP d2m @10475455 DA/01 len=4 obj=00<-00: 00 00 00 00",
      "DSP m2d @1372312419 F0/1B len=32 obj=08<-03: 00 80 00 00",
      "ISA  down @1375545405 res 0x09 len 6 dev 0x00<-0x00 obj 0x00<-0x45 tid 0x00 msg 0x1D: 00 00",
      "ISA  up   @1375548292 res 0x09 len 18 dev 0x00<-0x00 obj 0x45<-0x2B tid 0x00 msg 0x1E: 00 00",
      "POLL pc=0134c1ae addr=06010112 mask=???????? want=00000018 after=1000 reads  [D1, 4 distinct value(s)]",
      "poll: 64 site(s), 5 D1, 0 D2, threshold K=1000",
      "SHADOW mismatch tone 3: level",
      "xlat      the warm start: a profile of 120 entries hot from the start, 80 of them made",
      "KEY       step 502038514 (1,1) down",
      "LIGHTS   step 7932108  display 100%  keypad 100%  (DLIGHT 100%, KLIGHT 100%)",
      "WINDOW    step 528039306 running again",
    ];
    for (const l of dev) expect(devFamilyOf(l), l).not.toBeNull();
    expect(new Set(dev.map((l) => devFamilyOf(l)?.id))).toEqual(
      new Set(["trace", "messages", "poll", "shadow", "xlat", "record"]),
    );
  });

  it("leave the person's lines alone: the phone starting, the network, the links, the person's files, warnings", () => {
    const person = [
      "firmware  RH-20  V 6.34  31-01-05  (identity block 0x01718130)",
      "NET  the phone rings (call from +15550100)",
      "NET  the phone is not registered: call failed",
      "FBUS client 127.0.0.1:5555 connected at step 7",
      "IR client gone at step 9",
      "FBUS client refused at step 9: not a PC tool (a browser's connection)",
      // the links' frames, which only *Log their traffic* prints
      "FBUS >> @123456789 4.748338s 1B from 0C ftg 01 seq 60: 00 01 00 07 01 00",
      "FBUS << @123460000 4.748461s ack 1B seq 00",
      "IR   << @234567890 9.021842s SNRM a=FF c=93 len 4: 34 7D C0 56",
      "snapshot  step 120 -> phones/a/snapshots/snap-1.snap (the window)",
      "restored  phones/a/snapshots/snap-1.snap at step 120 (the window)",
      "SOUND     phones/a/sounds/sound-lle-1.wav (7.16 s of machine time, whole)",
      "ngfxe: a built-in sound is silent: no sounds folder beside the program",
      "HEADSET   step 120 in",
      "sim       built-in test card, PIN disabled",
      // a word that begins like the record's
      "KEYMAP the built-in map",
      "demo: the machine is a test pattern; the keys are echoed on the screen",
      // a line like the trace's, but not of its form
      "TRC a word, no time stamp nor port",
      "the dsp trace said nothing",
      "[L1] nothing of the core's",
      "DSP       the phone's own code (LLE)",
      "ISA  the boundary was not found",
    ];
    for (const l of person) expect(isDevLine(l), l).toBe(false);
  });

  it("each family names itself in words", () => {
    for (const f of DEV_FAMILIES) expect(f.words.length).toBeGreaterThan(5);
    expect(new Set(DEV_FAMILIES.map((f) => f.id)).size).toBe(DEV_FAMILIES.length);
  });
});

describe("near-identical lines", () => {
  it("group the same register at the same pc, whatever value is written", () => {
    const a = groupOf(L1C("0000387E", "00003870"));
    const b = groupOf(L1C("0000FFFF", "0000FFF0"));
    expect(a).not.toBeNull();
    expect(a?.key).toBe(b?.key);
    expect([a?.value, b?.value]).toEqual(["0x0000387E", "0x0000FFFF"]);
  });

  it("keep another register, offset, contract or pc a group of its own", () => {
    const base = groupOf(L1C("0000387E", "00003870"))?.key;
    const others = [
      "[L1c] fake.FAKEWAKE (+0x042): wrote 0x0000387E, bits 0x00003870 are outside the declared contract 0x0000000F  (pc=0x0001F492)",
      "[L1c] fake.FAKEWAKEHI (+0x042): wrote 0x0000387E, bits 0x00003870 are outside the declared contract 0x0000000F  (pc=0x0001F491)",
      "[L1c] fake.FAKEWAKE (+0x044): wrote 0x0000387E, bits 0x00003870 are outside the declared contract 0x0000000F  (pc=0x0001F491)",
      "[L1c] fake.FAKEWAKE (+0x042): wrote 0x0000387E, bits 0x00003800 are outside the declared contract 0x000000FF  (pc=0x0001F491)",
    ];
    const keys = others.map((l) => groupOf(l)?.key);
    for (const k of keys) {
      expect(k).toBeDefined();
      expect(k).not.toBe(base);
    }
    expect(new Set(keys).size).toBe(others.length);
  });

  it("group the block map's written holes and read-only registers by their value, a broken invariant by its step", () => {
    expect(groupOf(HOLE)).toEqual({ key: "[reg] fake +0x0F0 hole pc=0x0134C1AE", value: "0x00000001" });
    expect(groupOf(RO)).toEqual({ key: "[reg] fake.FAKESTATUS (+0x010) read-only pc=0x01447788", value: "0x00000002" });
    expect(groupOf(INV)).toEqual({
      key: "INVARIANT regfile: nested device read -- a model re-entered the bus",
      value: "step 42",
    });
  });

  it("are none for a read (its line is the same every time) or a person's line", () => {
    for (const l of [HOLE_READ, WO, "firmware  RH-20  V 6.34", "IR client gone", "[L1c] a line of another shape"])
      expect(groupOf(l), l).toBeNull();
  });
});
