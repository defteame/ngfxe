// SPDX-License-Identifier: MPL-2.0
// The sounds layer in the core's worker, against a fake core (its handle: the hook, the supplies), fake files (a folder
// and a keep) and a fake sounds module: a decoding fetched, checked, kept and decoded; a call's frames handed over as
// they are; a kept file used without a fetch; a file that is not the set's refused and reported once; the module loaded
// once, and again after it failed; the hook given only where a folder is named; the folder read back from the worker's
// name.

import { describe, expect, it } from "vitest";

import type { SoundAsk } from "../src/generated/protocol.ts";
import { type SoundFiles, type SoundHandle, type SoundsModule, withSounds } from "../src/sounds/layer.ts";
import { workerConfig } from "../src/worker/config.ts";

/** The sounds' folder a worker's name says (`workerConfig`'s). */
const soundsBase = (name: string | undefined): string | null => workerConfig(name).sounds;

/** A fake core's handle: the hook it was given, the sounds supplied. */
class FakeHandle implements SoundHandle {
  hook: ((ask: SoundAsk) => unknown) | null = null;
  supplied: { sha256: string; pcm: number[] | null; frames: number[] | null }[] = [];

  set_sound_hook(hook: ((ask: SoundAsk) => unknown) | null | undefined): void {
    this.hook = hook ?? null;
  }

  supply_sound(sha256: string, pcm?: Int16Array | null, frames?: Uint8Array | null): void {
    this.supplied.push({ sha256, pcm: pcm ? [...pcm] : null, frames: frames ? [...frames] : null });
  }
}

/** The fake folder: the files by path, the keep by SHA-256 (the "SHA-256" of a file is its bytes joined). */
class FakeFiles implements SoundFiles {
  folder = new Map<string, Uint8Array>();
  store = new Map<string, Uint8Array>();
  fetched: string[] = [];

  kept(sha256: string): Promise<Uint8Array | null> {
    return Promise.resolve(this.store.get(sha256) ?? null);
  }
  keep(sha256: string, bytes: Uint8Array): Promise<void> {
    this.store.set(sha256, bytes);
    return Promise.resolve();
  }
  fetch(path: string): Promise<Uint8Array> {
    this.fetched.push(path);
    const f = this.folder.get(path);
    return f ? Promise.resolve(f) : Promise.reject(new Error(`${path}: 404 Not Found`));
  }
  sha256(bytes: Uint8Array): Promise<string | null> {
    return Promise.resolve([...bytes].join("."));
  }
}

/** A fake module: decodes a file to its bytes, scaled by the rate. */
function fakeModule(loads: { n: number }, fail = false): () => Promise<SoundsModule> {
  return () => {
    loads.n++;
    return fail
      ? Promise.reject(new Error("no wasm here"))
      : Promise.resolve({
          decode: (file: Uint8Array, rate: number, channels: number) =>
            Int16Array.from([...file].map((b) => b * (rate / 8000) * channels)),
        });
  };
}

/** The layer over the fakes: the handle, the notices, a hook call's arguments in, and a wait for the work. */
function rig(files: FakeFiles | null, loads = { n: 0 }, fail = false) {
  const handle = new FakeHandle();
  const notices: string[] = [];
  const port = {
    postMessage(m: unknown) {
      notices.push((m as { event: { text: string } }).event.text);
    },
  };
  const core = withSounds(
    { start: () => handle, factory_revision: () => 1, machine_behaviour: () => 13 },
    files,
    fakeModule(loads, fail),
  );
  expect(core.start(port)).toBe(handle);
  const ask = async (sha: string, file: string, fileSha: string, bytes: number, rate: number, channels: number) => {
    handle.hook?.({ sha256: sha, file, file_sha256: fileSha, bytes, rate, channels });
    await new Promise((r) => setTimeout(r, 0));
  };
  return { handle, notices, ask };
}

describe("the sounds layer", () => {
  it("fetches a decoding's file, checks it, keeps it and hands the samples over", async () => {
    const files = new FakeFiles();
    files.folder.set("mic/test-phrase.opus", new Uint8Array([1, 2, 3]));
    const loads = { n: 0 };
    const { handle, notices, ask } = rig(files, loads);
    await ask("aa", "mic/test-phrase.opus", "1.2.3", 3, 8000, 1);
    expect(handle.supplied).toEqual([{ sha256: "aa", pcm: [1, 2, 3], frames: null }]);
    expect(files.store.get("1.2.3")).toEqual(new Uint8Array([1, 2, 3]));
    // the next decoding of the same file comes from the keep, the module loaded once
    await ask("bb", "mic/test-phrase.opus", "1.2.3", 3, 16000, 1);
    expect(handle.supplied[1]).toEqual({ sha256: "bb", pcm: [2, 4, 6], frames: null });
    expect(files.fetched).toEqual(["mic/test-phrase.opus"]);
    expect(loads.n).toBe(1);
    expect(notices).toEqual([]);
  });

  it("hands a call's frames over as the file is, with no module", async () => {
    const files = new FakeFiles();
    files.folder.set("calls/arpeggio.fr.frames", new Uint8Array([9, 8]));
    const loads = { n: 0 };
    const { handle, ask } = rig(files, loads);
    await ask("cc", "calls/arpeggio.fr.frames", "9.8", 2, 0, 0);
    expect(handle.supplied).toEqual([{ sha256: "cc", pcm: null, frames: [9, 8] }]);
    expect(loads.n).toBe(0);
  });

  it("refuses a file that is not the set's, and says so once", async () => {
    const files = new FakeFiles();
    files.folder.set("radio/test-tones.opus", new Uint8Array([7]));
    files.store.set("1.1", new Uint8Array([6, 6]));
    const { handle, notices, ask } = rig(files);
    await ask("dd", "radio/test-tones.opus", "1.1", 2, 16000, 1);
    await ask("ee", "radio/test-tones.opus", "1.1", 2, 16000, 1);
    expect(handle.supplied).toEqual([]);
    expect(notices).toHaveLength(1);
    expect(notices[0]).toMatch(/sounds\/radio\/test-tones\.opus did not load \(it is not the set's file/);
    // a file the folder lacks: reported by its path
    await ask("ff", "calls/missing.opus", "0", 1, 8000, 1);
    expect(notices[1]).toMatch(/calls\/missing\.opus did not load \(calls\/missing\.opus: 404 Not Found\)/);
  });

  it("says a module that does not load, and loads it again at the next need", async () => {
    const files = new FakeFiles();
    files.folder.set("mic/test-phrase.opus", new Uint8Array([1]));
    const loads = { n: 0 };
    const { handle, notices, ask } = rig(files, loads, true);
    await ask("aa", "mic/test-phrase.opus", "1", 1, 8000, 1);
    await ask("bb", "mic/test-phrase.opus", "1", 1, 16000, 1);
    expect(handle.supplied).toEqual([]);
    expect(loads.n).toBe(2);
    expect(notices).toEqual([
      "Built-in sound sounds/mic/test-phrase.opus did not load (the sounds module: no wasm here); it plays as silence",
    ]);
  });

  it("gives no hook where no folder is named", () => {
    const { handle } = rig(null);
    expect(handle.hook).toBeNull();
  });

  it("reads the folder from the worker's name", () => {
    const url = "https://example.test/app/sounds/";
    expect(soundsBase(`ngfxe-core sounds=${encodeURIComponent(url)}`)).toBe(url);
    expect(soundsBase(`ngfxe-core-lle nomaker makers=2 sounds=${encodeURIComponent(url)}`)).toBe(url);
    expect(soundsBase("ngfxe-core")).toBeNull();
    expect(soundsBase(undefined)).toBeNull();
    expect(soundsBase("ngfxe-core sounds=not%20a%20url")).toBeNull();
  });
});
