// SPDX-License-Identifier: MPL-2.0
// The emulator's log lines sorted for their reader: which only someone working on the emulator needs (developer lines,
// behind the Logs section's *Developer lines*), and which are one kind of line repeated with another value (grouped:
// the first shown, the rest counted, their values listed on demand).
//
// The page gets the log as text (the `log` event), the core's structured diagnostics already printed
// (`ngfxe-emu-core`'s `diag.rs`: `INVARIANT …`, `[reg] …`, `[L1c] …`), so a line is told by its prefix (the core's own,
// printed byte for byte by every frontend), and the firmware's trace by its form. A line no family claims is shown: the
// links' frames among them, which come only to someone who switched on *Log their traffic*.

/** A family of lines only someone working on the emulator needs: its name and whether a line is one. */
interface DevFamily {
  id: string;
  words: string;
  is(line: string): boolean;
}

const starts =
  (...prefixes: string[]) =>
  (line: string) =>
    prefixes.some((p) => line.startsWith(p));

/** A message of the firmware's trace transport: an upper-case tag, its time stamp and port
 *  (`… ts=208524 port=0xEF ch=… text "…"`). */
const TRACE_MESSAGE = /^[A-Z]+ ts=\d+ port=0x[0-9A-Fa-f]+ /;
/** A DSP trace word: an upper-case tag, then `dsp trace` (`…  dsp trace 0x0040 [4] 0C00 …`). */
const DSP_TRACE = /^[A-Z]+\s+dsp trace[ :]/;
/** A message between the phone's own processors, by its way and its moment: one of the DSP's mailbox (`DSP d2m @…`),
 *  one across the firmware's message boundary (`ISA  up   @…`). */
const MESSAGE = /^(?:DSP (?:d2m|m2d)|ISA {2}(?:up|down)) +@\d+ /;

/** The developer families, in the order the switch's help names them. */
export const DEV_FAMILIES: readonly DevFamily[] = [
  // the core's checks of its hardware models against their declared contracts (a register written with bits the model
  // does not keep, a hole in the block map, a broken machine invariant): a model to correct, never a fault of the
  // phone's
  { id: "contract", words: "the hardware models' register checks", is: starts("[L1c] ") },
  { id: "block-map", words: "the block map's checks", is: starts("[reg] ") },
  { id: "invariant", words: "the machine's invariants", is: starts("INVARIANT ") },
  // the firmware's own debugging trace, told by form whatever the transport is called: a transport message (tag, time
  // stamp, port) or a DSP trace word (tag, then `dsp trace`)
  { id: "trace", words: "the firmware's trace", is: (l) => TRACE_MESSAGE.test(l) || DSP_TRACE.test(l) },
  // what the phone's processors say to each other, byte by byte: the WD2 phones print each message, dozens a second
  { id: "messages", words: "the messages between the phone's processors", is: (l) => MESSAGE.test(l) },
  // the poll detector's sites (a loop reading a register until it changes), and its summary
  { id: "poll", words: "the poll detector", is: (l) => l.startsWith("POLL ") || l.startsWith("poll: ") },
  // the DSP's own code checked against the stand-in's prediction (`--dsp shadow`)
  { id: "shadow", words: "the DSP's shadow comparison", is: starts("SHADOW ") },
  // the DSP translator's report and its warm start's
  { id: "xlat", words: "the DSP translator's report", is: starts("xlat ") },
  // the run's record, step by step (each key press and release, each change of the lights, the window's pauses): what a
  // replay is checked against
  { id: "record", words: "the run's record of keys, lights and pauses", is: starts("KEY ", "LIGHTS ", "WINDOW ") },
];

/** The developer family `line` belongs to, or null: a person's line. */
export function devFamilyOf(line: string): DevFamily | null {
  for (const f of DEV_FAMILIES) if (f.is(line)) return f;
  return null;
}

export function isDevLine(line: string): boolean {
  return devFamilyOf(line) !== null;
}

/** A line as one of a group of near-identical lines: the group's key (the line without its varying part) and that
 *  value. */
interface Grouped {
  key: string;
  value: string;
}

/** Hardware model lines that differ only in the value written (or the step an invariant broke at), with the same
 *  register, offset, contract and program counter: e.g. the firmware writing the whole wake-up time into a register
 *  whose model keeps four bits, once per wake-up. */
const GROUPS: readonly { re: RegExp; key(m: RegExpExecArray): string; value(m: RegExpExecArray): string }[] = [
  {
    // [L1c] ctsi.CTSIRETLR (+0x042): wrote 0x0000387E, bits 0x00003870 are outside the declared contract 0x0000000F  (pc=0x0001F491)
    re: /^\[L1c\] (\S+) \(\+0x([0-9A-F]+)\): wrote (0x[0-9A-F]+), bits 0x[0-9A-F]+ are outside the declared contract (0x[0-9A-F]+)\s+\(pc=(0x[0-9A-F]+)\)$/,
    key: (m) => `[L1c] ${m[1]} (+0x${m[2]}) contract ${m[4]} pc=${m[5]}`,
    value: (m) => m[3] ?? "",
  },
  {
    // [reg] dev +0x010: WROTE 0x00000001 into a hole the block map declares RESERVED (pc=0x…)
    re: /^\[reg\] (\S+) \+0x([0-9A-F]+): WROTE (0x[0-9A-F]+) into a hole the block map declares RESERVED \(pc=(0x[0-9A-F]+)\)$/,
    key: (m) => `[reg] ${m[1]} +0x${m[2]} hole pc=${m[4]}`,
    value: (m) => m[3] ?? "",
  },
  {
    // [reg] dev.REG (+0x010): wrote 0x00000001 to a read-only register (pc=0x…)
    re: /^\[reg\] (\S+) \(\+0x([0-9A-F]+)\): wrote (0x[0-9A-F]+) to a read-only register \(pc=(0x[0-9A-F]+)\)$/,
    key: (m) => `[reg] ${m[1]} (+0x${m[2]}) read-only pc=${m[4]}`,
    value: (m) => m[3] ?? "",
  },
  {
    // INVARIANT machine: what broke (step 42)
    re: /^INVARIANT (.+) \(step (\d+)\)$/,
    key: (m) => `INVARIANT ${m[1]}`,
    value: (m) => `step ${m[2]}`,
  },
];

/** `line` as one of a group of near-identical lines, or null (grouped with identical lines alone). */
export function groupOf(line: string): Grouped | null {
  // every group is a developer family's; the cheap test first, as most lines begin otherwise
  const c = line.charCodeAt(0);
  if (c !== 0x5b /* [ */ && c !== 0x49 /* I */) return null;
  for (const g of GROUPS) {
    const m = g.re.exec(line);
    if (m) return { key: g.key(m), value: g.value(m) };
  }
  return null;
}
