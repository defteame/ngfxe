// SPDX-License-Identifier: MPL-2.0
// *Storage…*'s rows: what the core keeps, by kind (its `storage` answer), and in a browser what the page itself keeps
// beside it (the built-in sounds, the app's offline files, anything else of the origin's file system), with the
// browser's quota (`navigator.storage.estimate()`).
//
// The size used is what the rows add up to, never the browser's own count, which can be wrong: Chrome never counts the
// bytes a file gets through a synchronous access handle (how the core writes every file), yet takes a file's size off
// when it is removed. Until 0.3.1 the core removed such files whole, so the count went below zero, and after a restart
// Chrome reads it back as nearly 4 GiB (`[C]` Chrome 153 and 158: one 16 MiB file written, closed and removed reads
// 4080 MiB). The core puts the count right as it starts (`@ngfxe/core`'s `storage-count.ts`).

import type { StorageKind, StorageUse } from "@ngfxe/core";

import type { BrowserUse } from "../../core/types";

/** A row of the list. */
export interface StorageRow {
  id: StorageKind | "sounds" | "offline";
  label: string;
  bytes: number;
}

/** The rows' names. */
export const KIND_WORDS: Record<StorageRow["id"], string> = {
  phones: "Phone instances",
  images: "Flash images",
  downloads: "Unfinished downloads",
  dsp: "Start-up cache",
  skins: "Skins",
  settings: "Settings",
  sounds: "Built-in sounds",
  offline: "Offline files",
  other: "Other",
};

/** What *Storage…* shows. */
export interface StorageView {
  rows: StorageRow[];
  /** The size used: what the rows add up to, bytes. */
  used: number;
  /** The browser's quota, or null. */
  quota: number | null;
}

/** The rows and sizes of `u` (the core's) and `b` (the browser's, none on the desktop); `kept`: kinds shown even when
 *  they hold nothing (the start-up cache just cleared, its row at 0 B). */
export function storageView(u: StorageUse, b: BrowserUse | null, kept: readonly StorageRow["id"][] = []): StorageView {
  const rows: StorageRow[] = u.parts
    .filter((p) => p.bytes > 0 || p.files > 0)
    .map((p) => ({ id: p.kind, label: KIND_WORDS[p.kind], bytes: p.bytes }));
  for (const id of kept) if (!rows.some((r) => r.id === id)) rows.push({ id, label: KIND_WORDS[id], bytes: 0 });
  if (b !== null) {
    const add = (id: StorageRow["id"], bytes: number) => {
      if (bytes <= 0) return;
      const at = rows.find((r) => r.id === id);
      if (at) at.bytes += bytes;
      else rows.push({ id, label: KIND_WORDS[id], bytes });
    };
    add("sounds", b.sounds);
    add("offline", b.offline);
    add("other", b.other);
  }
  const order: StorageRow["id"][] = [
    "phones",
    "images",
    "downloads",
    "skins",
    "dsp",
    "sounds",
    "offline",
    "settings",
    "other",
  ];
  rows.sort((a, c) => order.indexOf(a.id) - order.indexOf(c.id));
  return { rows, used: rows.reduce((a, r) => a + r.bytes, 0), quota: b?.quota ?? null };
}
