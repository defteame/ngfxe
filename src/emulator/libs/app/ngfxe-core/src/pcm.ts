// SPDX-License-Identifier: MPL-2.0
// PCM as the core and the worklets pass it (ngfxe-emu-proto's PCM message, `PcmHeader`): a 16-byte little-endian
// header (the tag 0x11, the channels, two zero bytes, the rate as u32, the first sample's index in its stream as u64),
// then interleaved signed 16-bit little-endian samples. The core posts the phone's 16 kHz sound this way to the sound's
// worklet (./audio-worklet.ts); a live microphone's worklet (./mic-worklet.ts), or a test's tone, posts to the core
// the same way. It needs no bundler: the mock, the tests, the app and the worklets import it as is.

/** The header's size, bytes. */
export const PCM_HEADER = 16;

/** The header's tag, its first byte. */
export const PCM_TAG = 0x11;

/** A PCM message's header written at the start of `v`: the tag, the channels, the rate, the first sample's index. */
export function writePcmHeader(v: DataView, channels: number, rate: number, first: number): void {
  v.setUint8(0, PCM_TAG);
  v.setUint8(1, channels);
  v.setUint32(4, rate, true);
  v.setBigUint64(8, BigInt(first), true);
}

/** A PCM message of `samples` (interleaved), the first of which is sample `first` of its stream. */
export function pcmMessage(samples: Int16Array, first: number, rate = 16000, channels = 1): ArrayBuffer {
  const buf = new ArrayBuffer(PCM_HEADER + samples.length * 2);
  const v = new DataView(buf);
  writePcmHeader(v, channels, rate, first);
  for (let i = 0; i < samples.length; i++) {
    v.setInt16(PCM_HEADER + i * 2, samples[i] ?? 0, true);
  }
  return buf;
}
