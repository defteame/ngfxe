// SPDX-License-Identifier: MPL-2.0
// The built-in sounds in the core's worker: the FM radio's stations, what a call's far end plays, the microphone's
// sample when none is chosen. The machine names a sound by the SHA-256 of what it takes and asks the host for it; here
// the host is this layer, in front of the core's module:
//
// - **The hook**: the layer gives the core the hook the phone's driver calls when the machine asks, with the sound asked
//   (the protocol's `SoundAsk`: the SHA-256 the machine named, the file's path under the sounds folder, the file's own
//   SHA-256 and length, and for a decoding its rate and channels, 0 and 0 for a call's frames). The hook only queues
//   the work: it is called within the slice, the core in hand.
// - **The file** is fetched from the sounds folder beside the page (`sounds/<file>`, the site's copy of
//   `modules/ngfxe-assets/sounds/`) the first time, then kept in the browser's private storage (OPFS,
//   `ngfxe-sounds/<the file's SHA-256>`); it is checked against its length and SHA-256 before it is kept or used.
// - **The decoding** is done by the sounds module (src/emulator/apps/ngfxe-web-sounds), loaded the first time a
//   decoding is asked for (a page whose phone never asks never downloads it). It is the decoder every host uses, so the
//   samples are the native ones bit for bit. A call's frames are the file itself.
// - **The answer** goes to the core (`supply_sound`), which hands it to the session at the next slice: the session
//   checks it against the SHA-256 the machine named before the machine hears it, and logs it as the sound's supply.
// - A sound that does not load (offline, a folder without it, the module not loading) is reported once as a notice,
//   and the phone hears silence where it plays; the next phone started asks again.

import type { SoundAsk } from "../generated/protocol.ts";
import { PROTOCOL } from "../generated/protocol.ts";
import { errorText } from "../images/rust-str.ts";
import type { CoreModule, Port } from "../worker/layer.ts";

/** What the layer asks of the core's handle (its module's `CoreHandle`). */
export interface SoundHandle {
  set_sound_hook(hook: ((ask: SoundAsk) => unknown) | null | undefined): void;
  supply_sound(sha256: string, pcm?: Int16Array | null, frames?: Uint8Array | null): void;
}

/** The sounds module, loaded and instantiated (its glue's exports, `../../wasm/ngfxe_web_sounds.d.ts`). */
export interface SoundsModule {
  decode(file: Uint8Array, rate: number, channels: number): Int16Array;
}

/** How the layer loads the sounds module: the browser's own (./load.ts), or a test's. */
export type LoadSounds = () => Promise<SoundsModule>;

/** Where a sound's file comes from and is kept (./load.ts: the sounds' folder beside the page, and OPFS). */
export interface SoundFiles {
  /** The file kept under its SHA-256, or null. */
  kept(sha256: string): Promise<Uint8Array | null>;
  /** Keeps the file under its SHA-256 (a failure does not matter: it is fetched again next time). */
  keep(sha256: string, bytes: Uint8Array): Promise<void>;
  /** The file at `path` under the sounds' folder. */
  fetch(path: string): Promise<Uint8Array>;
  /** The SHA-256 of `bytes`, lowercase hex; null where this scope cannot compute it (no `crypto.subtle`: the session's
   *  own check stands alone). */
  sha256(bytes: Uint8Array): Promise<string | null>;
}

/** How the layer reports what went wrong: a notice to the page. */
export type Say = (text: string) => void;

/** The layer (module head). */
export class Sounds {
  /** The sounds asked for and not yet answered. */
  private readonly pending = new Set<string>();
  /** The files reported missing (each once). */
  private readonly said = new Set<string>();
  private module: Promise<SoundsModule> | null = null;
  private readonly core: SoundHandle;
  private readonly files: SoundFiles;
  private readonly load: LoadSounds;
  private readonly say: Say;

  constructor(core: SoundHandle, files: SoundFiles, load: LoadSounds, say: Say) {
    this.core = core;
    this.files = files;
    this.load = load;
    this.say = say;
  }

  /** The core's hook (module head): queues the work and calls nothing of the core. */
  readonly hook = (ask: SoundAsk): unknown => {
    if (this.pending.has(ask.sha256)) {
      return undefined;
    }
    this.pending.add(ask.sha256);
    void this.give(ask).finally(() => {
      this.pending.delete(ask.sha256);
    });
    return undefined;
  };

  /** Fetches (or reads back), checks, decodes and hands over one sound. */
  async give(a: SoundAsk): Promise<void> {
    let raw: Uint8Array;
    try {
      raw = await this.file(a);
    } catch (e) {
      this.missing(a.file, errorText(e));
      return;
    }
    if (a.rate === 0) {
      this.core.supply_sound(a.sha256, undefined, raw);
      return;
    }
    try {
      this.module ??= this.load();
      const m = await this.module;
      this.core.supply_sound(a.sha256, m.decode(raw, a.rate, a.channels), undefined);
    } catch (e) {
      this.module = null;
      this.missing(a.file, `the sounds module: ${errorText(e)}`);
    }
  }

  /** The file, kept or fetched, checked against its length and SHA-256. */
  private async file(a: SoundAsk): Promise<Uint8Array> {
    const ok = async (b: Uint8Array) => {
      if (b.length !== a.bytes) {
        return false;
      }
      const sha = await this.files.sha256(b);
      return sha === null || sha === a.file_sha256;
    };
    const kept = await this.files.kept(a.file_sha256).catch(() => null);
    if (kept !== null && (await ok(kept))) {
      return kept;
    }
    const got = await this.files.fetch(a.file);
    if (!(await ok(got))) {
      throw new Error(`it is not the set's file (its length or its SHA-256 differs)`);
    }
    await this.files.keep(a.file_sha256, got).catch(() => undefined);
    return got;
  }

  private missing(file: string, reason: string): void {
    if (this.said.has(file)) {
      return;
    }
    this.said.add(file);
    this.say(`Built-in sound sounds/${file} did not load (${reason}); it plays as silence`);
  }
}

function isSoundHandle(h: unknown): h is SoundHandle {
  return (
    typeof h === "object" &&
    h !== null &&
    typeof (h as Partial<SoundHandle>).set_sound_hook === "function" &&
    typeof (h as Partial<SoundHandle>).supply_sound === "function"
  );
}

/**
 * The core's module with the sounds layer in front of it (module head): `start` starts the core on `port` and gives its
 * handle the layer's hook; the handle passes through, for the content layer in front. `files` null: no sounds folder
 * (the page named none), no hook, and the machine's sounds are silent.
 */
export function withSounds<H>(core: CoreModule<H>, files: SoundFiles | null, load: LoadSounds): CoreModule<H> {
  return {
    factory_revision: () => core.factory_revision(),
    machine_behaviour: () => core.machine_behaviour(),
    start(port: unknown): H | undefined {
      const handle = core.start(port);
      if (files !== null && isSoundHandle(handle)) {
        const out = port as Port;
        const say: Say = (text) => {
          out.postMessage({ protocol: PROTOCOL, event: { type: "notice", text, error: false } }, []);
        };
        handle.set_sound_hook(new Sounds(handle, files, load, say).hook);
      }
      return handle;
    },
  };
}
