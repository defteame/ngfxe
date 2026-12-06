// SPDX-License-Identifier: MPL-2.0
// The sound queued before it plays. A tune, a ring or a melody starting after a silence plays once this much of it is
// queued: it starts that much after its screen (longer while the emulator runs slow), and the queue then rides out the
// emulator's slow stretches, where the sound would otherwise break up. The vibra's start is part of the sound: after a
// silence it, and what follows the motor (the buzz, the device's vibration), wait for the queue too, even with no sound
// after it. A key's own sounds are never delayed: the sound's output hears of every key, and a key cuts the queue
// short. Off, 0.4, 0.8, 1.5 or 2 s, one setting in the browser and the desktop app: the browser's kept per browser
// (`ngfxe.audioQueue`), 1.5 s unless chosen; the desktop's kept by its host (`audio.toml`, said in its `ready`), off
// unless chosen.

import { AUDIO_QUEUES } from "@ngfxe/core";

/** The queues offered, milliseconds: the core's (`AUDIO_QUEUES`, every host's). */
export type AudioQueue = (typeof AUDIO_QUEUES)[number];

/** Where the browser keeps its choice. */
export const AUDIO_QUEUE_KEY = "ngfxe.audioQueue";

/** The browser's default, 1.5 s (no audible gap in Chrome's cold boot tunes at 1.5 s, against 3–8.5 at 0.8 s [C:run]);
 *  the desktop's is its host's (off). */
export const PAGE_DEFAULT: AudioQueue = 1500;

/** Each queue in the setting's words. */
const WORDS: Record<AudioQueue, string> = { 0: "Off", 400: "0.4 s", 800: "0.8 s", 1500: "1.5 s", 2000: "2 s" };

/** The choices as the setting lists them, in the core's order. */
export const QUEUES: readonly { ms: AudioQueue; words: string }[] = AUDIO_QUEUES.map((ms) => ({
  ms,
  words: WORDS[ms],
}));

/** What the setting does, said where it is chosen. */
export const QUEUE_COST = "Smooths tunes when the emulator runs slow.";

/** A queue as kept (a stored string, a host's number): one offered, else `fallback`. */
export function audioQueueOf(kept: string | number | null | undefined, fallback: AudioQueue): AudioQueue {
  const n = typeof kept === "number" ? kept : kept == null || kept.trim() === "" ? NaN : Number(kept);
  return QUEUES.some((q) => q.ms === n) ? (n as AudioQueue) : fallback;
}
