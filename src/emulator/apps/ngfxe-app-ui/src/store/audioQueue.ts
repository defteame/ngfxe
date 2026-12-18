// SPDX-License-Identifier: MPL-2.0
// The sound queued before it plays. A tune, a ring or a melody starting after a silence plays once this much of it is
// queued: it starts that much after its screen (longer while the emulator runs slow), and the queue then rides out the
// emulator's slow stretches, where the sound would otherwise break up. Adaptive: the sound at once, in step with the
// picture, while the emulator keeps up; its first slowdown is heard once, as a short gap, and arms a cushion
// (`ADAPTIVE_ARMED_MS`, 1.5 s) that rides out the rest, let go again once it keeps up. Once the emulator has kept up for 10 s, the
// cushion goes in the next silence longer than a second, so the sound is back in step with the picture, and later
// sounds play at once until the emulator falls behind again. The vibra's start is part of the sound: after a
// silence it, and what follows the motor (the buzz, the device's vibration), wait for the queue too, even with no sound
// after it. A key's own sounds are never delayed: the sound's output hears of every key, and a key cuts the queue
// short. Off, 0.4, 0.8, 1.5 or 2 s, one setting in the browser and the desktop app: the browser's kept per browser
// (`ngfxe.audioQueue`), 1.5 s unless chosen; the desktop's kept by its host (`audio.toml`, said in its `ready`), off
// unless chosen.

import { ADAPTIVE_ARMED_MS, AUDIO_QUEUES } from "@ngfxe/core";

/** The queues offered: the core's lengths, milliseconds (`AUDIO_QUEUES`, every host's), or adaptive. */
export type AudioQueue = (typeof AUDIO_QUEUES)[number] | "adaptive";

/** Where the browser keeps its choice. */
export const AUDIO_QUEUE_KEY = "ngfxe.audioQueue";

/** The browser's default, 1.5 s (no audible gap in Chrome's cold boot tunes at 1.5 s, against 3–8.5 at 0.8 s [C:run]);
 *  the desktop's is its host's (off). */
export const PAGE_DEFAULT: AudioQueue = 1500;

/** Each queue in the setting's words. */
const WORDS: Record<AudioQueue, string> = {
  0: "Off",
  adaptive: "Adaptive",
  400: "0.4 s",
  800: "0.8 s",
  1500: "1.5 s",
  2000: "2 s",
};

/** The choices as the setting lists them: off, adaptive, then the core's lengths. */
export const QUEUES: readonly { ms: AudioQueue; words: string }[] = [0, "adaptive", ...AUDIO_QUEUES.slice(1)].map(
  (ms) => ({ ms: ms as AudioQueue, words: WORDS[ms as AudioQueue] }),
);

/** What the setting does, said where it is chosen. */
export const QUEUE_COST = "Smooths tunes when the emulator runs slow.";

/** A queue as kept (a stored string, a host's number, "adaptive"): one offered, else `fallback`. */
export function audioQueueOf(kept: string | number | null | undefined, fallback: AudioQueue): AudioQueue {
  if (kept === "adaptive") return "adaptive";
  const n = typeof kept === "number" ? kept : kept == null || kept.trim() === "" ? NaN : Number(kept);
  return QUEUES.some((q) => q.ms === n) ? (n as AudioQueue) : fallback;
}

/** A queue's length, milliseconds: an adaptive queue's the cushion it arms (`ADAPTIVE_ARMED_MS`). */
export function queueMsOf(q: AudioQueue): number {
  return q === "adaptive" ? ADAPTIVE_ARMED_MS : q;
}
