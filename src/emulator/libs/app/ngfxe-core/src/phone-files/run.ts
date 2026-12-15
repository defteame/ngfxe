// SPDX-License-Identifier: MPL-2.0
// A phone's files worker: a module worker that runs the files module (src/emulator/apps/ngfxe-web-files, put in
// ../../wasm by `cargo xtask web`) for one phone, started by ./page.ts when the page opens its files and ended when it
// closes them. The core's worker hands it the phone's flash over a port; the page asks it for a file's bytes, a save or
// an export. One thing at a time, in order, but a save, which lets the rest in between its files: a file the phone is
// still writing is waited for until the flash shows it settled.

import type { FilesSaved, FilesSaving, FilesView, PersonalData } from "../generated/protocol.ts";
import { errorText } from "../images/rust-str.ts";
import type { PhoneFiles } from "../../wasm/ngfxe_web_files.js";
import type { Port } from "../worker/layer.ts";
import type { About, Feed, FilesIn, FilesOut } from "./messages.ts";

/** What the files module's glue exports (`../../wasm/ngfxe_web_files.d.ts`). */
export interface FilesGlue {
  default: () => Promise<unknown>;
  PhoneFiles: new (key: string, name: string, model: string, firmware: string) => PhoneFiles;
}

/** How long a save waits in all for files the phone is still writing, ms: several writes of the kept state. */
export const WRITING_MS = 90_000;

/** How often a save says how far it is, ms. */
const SAY_MS = 100;

/** Runs this worker over `glue` (module head); `scope` is the worker's own, or a test's. */
export function runFilesWorker(glue: FilesGlue, scope: Port = self as unknown as Port, writingMs = WRITING_MS): void {
  let files: PhoneFiles | null = null;
  let broken = false;
  let cancelled = false;
  let saving = false;
  /** A save waits for the next flash. */
  let wake: (() => void) | null = null;
  /** The work in hand, in order: the flash and the page's asks. */
  let queue: Promise<void> = Promise.resolve();

  const post = (m: FilesOut) => {
    scope.postMessage(m, []);
  };
  const broke = (e: unknown) => {
    broken = true;
    post({ type: "broken", why: errorText(e) });
  };
  /** `f` in its turn; what it throws ends the worker's work (a trap leaves the module unusable). */
  const then = (f: () => void | Promise<void>) => {
    queue = queue.then(() => (broken ? undefined : f())).catch(broke);
  };
  const news = (p: PhoneFiles) => {
    const v = p.news();
    if (v !== undefined) post({ type: "view", view: JSON.parse(v) as FilesView });
  };

  async function start(about: About, port: MessagePort): Promise<void> {
    await glue.default();
    const p = new glue.PhoneFiles(about.key, about.name, about.model, about.firmware);
    files = p;
    port.onmessage = (ev: MessageEvent) => {
      then(() => {
        post({ type: "busy" });
        feed(p, ev.data as Feed, port);
        news(p);
        post({ type: "idle" });
        wake?.();
      });
    };
  }

  function feed(p: PhoneFiles, m: Feed, port: MessagePort): void {
    switch (m.type) {
      case "flash":
        p.flash(
          m.source,
          m.at,
          m.whole,
          m.running,
          m.paused,
          m.followed,
          m.guest_us,
          m.blocks,
          m.changed,
          new Uint8Array(m.bytes),
        );
        break;
      case "prebuilt":
        p.prebuilt(m.tsv);
        break;
      case "image": {
        let tsv: string;
        try {
          tsv = p.prebuilt_of(new Uint8Array(m.bytes), m.factory === true);
        } catch (e) {
          // a trap is the module's end; an image without a file store tells nothing apart, and the listing says so
          if (e instanceof WebAssembly.RuntimeError) throw e;
          break;
        }
        port.postMessage({ prebuilt: tsv });
        break;
      }
      case "dropped":
        p.dropped(m.state);
        break;
      case "failed":
        p.failed(m.why);
        break;
    }
  }

  /** The next flash, or `ms` gone: whether one came. */
  const flashWithin = (ms: number) =>
    new Promise<boolean>((ok) => {
      const t = setTimeout(() => {
        wake = null;
        ok(false);
      }, ms);
      wake = () => {
        wake = null;
        clearTimeout(t);
        ok(true);
      };
    });

  /** A save begun in the module, to its end: the file's parts gathered into one `Blob`, what it did said. */
  async function save(p: PhoneFiles, id: number): Promise<void> {
    const parts: BlobPart[] = [];
    const until = performance.now() + writingMs;
    let said = 0;
    const say = () => {
      const s = p.progress();
      if (s !== undefined) post({ type: "saving", id, saving: JSON.parse(s) as FilesSaving });
      said = performance.now();
    };
    const end = (name: string, type: string, off: boolean) => {
      const s = p.end(name, off);
      if (s === undefined) throw new Error("the save ended twice");
      const saved = JSON.parse(s) as FilesSaved;
      const none = off || saved.files === 0;
      post({ type: "saved", id, saved, blob: none ? null : new Blob(parts, { type }) });
    };
    say();
    for (;;) {
      if (cancelled) {
        end("", "", true);
        return;
      }
      const s = p.next();
      if (s.waiting) {
        say();
        const left = until - performance.now();
        if (s.paused || left <= 0 || !(await flashWithin(left))) p.give_up();
        continue;
      }
      for (const b of s.parts ?? []) parts.push(b as Uint8Array<ArrayBuffer>);
      if (s.name !== undefined) {
        end(s.name ?? "", s.type ?? "", false);
        return;
      }
      if (performance.now() - said >= SAY_MS) {
        say();
        // the flash and a cancel get their turn
        await new Promise((ok) => setTimeout(ok, 0));
      }
    }
  }

  /** Begins a save or an export with `begin`, unless one is under way. */
  function begin(id: number, f: (p: PhoneFiles) => void): void {
    const p = files;
    if (p === null) return;
    if (saving) {
      post({ type: "refused", id, why: "Another save of this phone's files is under way" });
      return;
    }
    saving = true;
    cancelled = false;
    try {
      f(p);
    } catch (e) {
      saving = false;
      throw e;
    }
    // not in the queue: the flash it may wait for comes through that
    void save(p, id)
      .catch(broke)
      .finally(() => {
        saving = false;
      });
  }

  scope.onmessage = (ev: MessageEvent) => {
    const m = ev.data as FilesIn;
    // the module is ./worker.ts's
    if (m.type === "module") return;
    if (m.type === "cancel") {
      cancelled = true;
      wake?.();
      return;
    }
    then(() => {
      if (m.type === "start") return start(m.about, m.port);
      const p = files;
      if (p === null) return undefined;
      const personalOf = (d: PersonalData | undefined) => (d === undefined ? undefined : JSON.stringify(d));
      if (m.type === "save") {
        begin(m.id, (f) => {
          f.save(m.ids, personalOf(m.personal), m.today);
        });
      } else if (m.type === "export") {
        begin(m.id, (f) => {
          f.export(m.groups, m.prebuilt, personalOf(m.personal), m.today);
        });
      } else {
        try {
          const b = p.bytes(m.file, m.max);
          const blob = new Blob([b.bytes as Uint8Array<ArrayBuffer>], { type: b.type });
          post({ type: "bytes", id: m.id, blob, ...(b.total === undefined ? {} : { total: b.total }) });
        } catch (e) {
          if (e instanceof WebAssembly.RuntimeError) throw e;
          post({ type: "refused", id: m.id, why: errorText(e) });
        }
      }
      return undefined;
    });
  };
}
