// SPDX-License-Identifier: MPL-2.0
// The sound's shared memory (src/sound-share.ts) with the core's side as the tests have it (./core-sound.ts): whatever the
// core sends, sound in memory and messages on the port, is taken once and in the order it was sent, however long a message
// is on its way, and the sound stays off the port while the worklet reads.

import { describe, expect, it } from "vitest";

import { PCM_HEADER, pcmMessage } from "../src/pcm.ts";
import { soundMemory, soundReader, type SoundReader } from "../src/sound-share.ts";
import { CoreSound } from "./core-sound.ts";

function reader(memory: SharedArrayBuffer): SoundReader {
  const r = soundReader(memory);
  if (r === null) throw new Error("no reader");
  return r;
}

describe("the sound's shared memory", () => {
  for (const [late, stands] of [
    [0, 0],
    [1, 0],
    [40, 0],
    [3, 200],
  ] as const) {
    it(`hands over all in the order it was sent: messages ${late} turns late, no quantum for ${stands} turns`, () => {
      const memory = soundMemory();
      const worklet = reader(memory);
      const way: { turn: number; data: unknown }[] = [];
      const got: number[] = [];
      let turn = 0;
      const store = (pcm: Int16Array, from: number, to: number, two: boolean) => {
        expect([to - from, two]).toEqual([3, false]);
        got.push(pcm[from] ?? -1);
      };
      const core = new CoreSound(memory, (data) => way.push({ turn: turn + late, data }));
      let sent = 0;
      let sound = 0;
      const step = (quantum: boolean) => {
        while (way[0] !== undefined && way[0].turn <= turn) {
          const data = way.shift()?.data;
          worklet.drain(store);
          if (data instanceof ArrayBuffer) store(new Int16Array(data), PCM_HEADER / 2, data.byteLength / 2, false);
          else got.push(data as number);
          worklet.took();
        }
        if (quantum) worklet.drain(store);
        turn++;
      };
      for (let i = 0; i < 3000; i++) {
        for (let k = (i * 7) % 3; k > 0; k--) {
          core.sound(pcmMessage(Int16Array.of(sent++, 1, 2), 0));
          sound++;
        }
        if ((i * 31) % 17 === 0) core.say(sent++);
        step(i % 900 >= stands);
      }
      for (let i = 0; i <= late; i++) step(true);
      expect(got).toEqual(Array.from({ length: sent }, (_, i) => i));
      // on the port only while no slot was free
      if (stands === 0) expect(core.written).toBe(sound);
      else expect(core.written).toBeGreaterThan(0.9 * sound);
    });
  }

  it("takes a message as long as a slot, a longer one on the port, two channels told apart", () => {
    const memory = soundMemory();
    const worklet = reader(memory);
    const posted: unknown[] = [];
    const core = new CoreSound(memory, (data) => posted.push(data));
    core.sound(pcmMessage(new Int16Array(1012).fill(5), 0, 16000, 2));
    core.sound(pcmMessage(new Int16Array(1013).fill(5), 0));
    expect(posted).toHaveLength(1);
    const got: unknown[] = [];
    worklet.drain((pcm, from, to, two) => got.push([pcm.slice(from, to).every((v) => v === 5), to - from, two]));
    expect(got).toEqual([[true, 1012, true]]);
  });

  it("has no reader where the page gave none, or something else", () => {
    for (const given of [undefined, null, {}, new ArrayBuffer(8), new SharedArrayBuffer(8)]) {
      expect(soundReader(given)).toBeNull();
    }
  });
});
