// SPDX-License-Identifier: MPL-2.0
// What a transport to a native core carries, whatever the protocol and whatever the way (./tauri.ts): the envelope a
// client posts, and the blob message, an event with its bytes beside.

/** The envelope as a client posts it: the protocol's version and `command`, its request id where it asks one (`req`,
 *  the core answering with it), and what travels beside it on the web. */
export interface Envelope {
  protocol: number;
  command: { type: string; [k: string]: unknown };
  req?: number;
  canvas?: OffscreenCanvas;
  port?: MessagePort;
}

/** A blob message as the client takes it, the event's envelope with its bytes beside as the web's `blob`; null for one
 *  that does not read. `header`: its header's length. */
export function blobEvent(b: Uint8Array, header: number): object | null {
  const env = blobEnvelope(b, header);
  return env === null ? null : { ...env.value, blob: new Blob([b.slice(header + env.length)]) };
}

/** A blob message's envelope (after the tag, three zeros and the JSON's length) and that length, its header `header`
 *  bytes long; null where the message is too short for it or the JSON is no object. */
function blobEnvelope(b: Uint8Array, header: number): { value: object; length: number } | null {
  if (b.length < header) return null;
  const n = ((b[4] ?? 0) | ((b[5] ?? 0) << 8) | ((b[6] ?? 0) << 16) | ((b[7] ?? 0) << 24)) >>> 0;
  if (b.length < header + n) return null;
  let value: unknown;
  try {
    value = JSON.parse(new TextDecoder().decode(b.subarray(header, header + n)));
  } catch {
    return null;
  }
  return typeof value === "object" && value !== null ? { value, length: n } : null;
}
