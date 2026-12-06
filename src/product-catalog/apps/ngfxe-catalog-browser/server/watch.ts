// SPDX-License-Identifier: MPL-2.0
// Watches the catalog, its pictures and its originals' folder and reads them again when a file changes, so an edit or a
// `cargo xtask catalog gen` run shows in the page without a restart.
//
// Two ways, either or both: recursive `fs.watch` notifications, acted on once a burst of events settles (the
// generator rewrites hundreds of files at once); and a periodic walk (`--poll`) for a folder without notifications,
// such as a container mount or a network drive. Where notifications fail, the walk takes over.

import { type FSWatcher, existsSync, watch } from "node:fs";

import type { Catalog, Reading } from "./catalog/catalog.ts";
import { errorText } from "./text.ts";

/** The quiet time after the last event before the catalog is read again, in milliseconds. */
const SETTLE_MS = 250;
/** The walk's period when it replaces the notifications. */
const FALLBACK_POLL_MS = 2000;

export interface Watching {
  /** How the folder is watched, for the start-up log. */
  how: string;
  close: () => void;
}

interface Timers {
  settle: NodeJS.Timeout | null;
  walk: NodeJS.Timeout | null;
  watchers: FSWatcher[];
  closed: boolean;
}

export function watchCatalog(
  catalog: Catalog,
  opts: { watch: boolean; pollMs: number; onChange: (reading: Reading) => void; log: (line: string) => void },
): Watching {
  const t: Timers = { settle: null, walk: null, watchers: [], closed: false };

  let running = false;
  let again = false;
  const reload = () => {
    if (t.closed) return;
    // one reading at a time; a change during one is read after it
    if (running) {
      again = true;
      return;
    }
    running = true;
    catalog
      .refresh()
      .then((reading) => {
        if (reading !== "unchanged" && !t.closed) opts.onChange(reading);
      })
      .catch((e: unknown) => {
        // the folder caught half-written: the next event or walk reads it again
        opts.log(`the catalog could not be read again (${errorText(e)}); the last reading stays`);
      })
      .finally(() => {
        running = false;
        if (again) {
          again = false;
          reload();
        }
      });
  };
  const soon = () => {
    if (t.settle !== null) clearTimeout(t.settle);
    t.settle = setTimeout(reload, SETTLE_MS);
  };
  const walkEvery = (ms: number) => {
    if (t.walk !== null) clearInterval(t.walk);
    t.walk = setInterval(reload, ms);
    t.walk.unref();
  };
  const fallback = opts.pollMs > 0 ? opts.pollMs : FALLBACK_POLL_MS;

  let how = "not watched";
  if (opts.watch) {
    try {
      // the originals' folder may be on a drive that is not there; the catalog and its pictures are watched anyway
      const originals = catalog.originalsPath;
      if (originals !== null && !existsSync(originals))
        opts.log(`${originals} is not there: its changes are not watched`);
      const optional = originals !== null && existsSync(originals) ? [originals] : [];
      for (const dir of [catalog.rootPath, catalog.picturesPath, ...optional]) {
        if (!existsSync(dir)) throw new Error(`${dir} is not there`);
        const watcher = watch(dir, { recursive: true }, soon);
        watcher.on("error", (e) => {
          opts.log(
            `the folders' change notifications stopped (${e.message}): walking them every ${fallback} ms instead`,
          );
          for (const w of t.watchers) w.close();
          t.watchers = [];
          walkEvery(fallback);
        });
        watcher.unref();
        t.watchers.push(watcher);
      }
      how = "watched for changes";
    } catch (e) {
      for (const w of t.watchers) w.close();
      t.watchers = [];
      opts.log(`no change notifications for the folders (${errorText(e)}): walking them every ${fallback} ms instead`);
      walkEvery(fallback);
      how = `walked every ${fallback} ms`;
    }
  }
  if (opts.pollMs > 0 && t.walk === null) {
    walkEvery(opts.pollMs);
    how = how === "not watched" ? `walked every ${opts.pollMs} ms` : `${how}, and walked every ${opts.pollMs} ms`;
  }

  return {
    how,
    close() {
      t.closed = true;
      if (t.settle !== null) clearTimeout(t.settle);
      if (t.walk !== null) clearInterval(t.walk);
      for (const w of t.watchers) w.close();
    },
  };
}
