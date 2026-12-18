// SPDX-License-Identifier: MPL-2.0
// The PCM sink's ring (./audio-worklet.ts; test/audio-ring.test.ts holds these to their rule): its input rate, target
// fill, longest queue (2 s) and length, with room past twice that queue so the resync's trim (past twice the goal)
// comes before an overflow. The rate, target and queues are every host's rules (`gen ts`: `SOUND_RING`,
// `AUDIO_QUEUES`); the desktop's twin of the length is ngfxe-app-driver's native/resample.rs `RING_MS`.

import { AUDIO_QUEUES, SOUND_RING } from "./generated/protocol.ts";

/** The phone's mixer rate, Hz. */
export const IN_RATE = SOUND_RING.rate;

/** The fill the steer aims at, samples: 50 ms, the desktop's too. */
export const TARGET = (SOUND_RING.rate * SOUND_RING.target_ms) / 1000;

/** The longest queue, milliseconds (the longest of `AUDIO_QUEUES`). */
export const AUDIO_QUEUE_MAX_MS = Math.max(...AUDIO_QUEUES);

/** The cushion an adaptive queue arms, milliseconds (`SOUND_RING.adaptive_armed_ms`, every host's). */
export const ADAPTIVE_ARMED_MS = SOUND_RING.adaptive_armed_ms;

/** The ring's length, samples: 4.1 s at 16 kHz, room past twice the longest queue. */
export const CAPACITY = 65536;
