// SPDX-License-Identifier: MPL-2.0
// The permanent memory's pages, a cell each in the flash's order: how much of a page live records take, how much those no
// longer live do, and how much is free, so it shows where the phone writes and what a clean-up would gain. A page opens in
// the hex view. One tab stop; the arrows walk the pages.

import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { useStore } from "zustand";

import type { PhonePage } from "@ngfxe/fw-studio-client";
import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { cn } from "@ngfxe/ui-kit/utils";

import { count, hex8, human } from "../../model/format";
import type { StudioStore } from "../../store/store";

const PARTS = [
  { part: "live", words: "Live", tint: "bg-success" },
  { part: "dead", words: "No longer live", tint: "bg-warning" },
  { part: "free", words: "Free", tint: "bg-secondary" },
] as const;

/** A page in words. */
export function pageWords(p: PhonePage, index: number): string {
  const held = PARTS.filter((x) => p[x.part] > 0).map((x) => `${human(p[x.part])} ${x.words.toLowerCase()}`);
  return `Page ${index} at ${hex8(p.address)}: ${p.state}, generation ${p.generation}; ${held.join(", ")}`;
}

export function PageStrip({ store, image }: { store: StudioStore; image: string }) {
  const records = useStore(store, (s) => s.records);
  const asked = records.state !== "not_asked";
  useEffect(() => {
    if (!asked) store.getState().send({ type: "records" });
  }, [store, asked, image]);
  const box = useRef<HTMLDivElement>(null);
  const [focus, setFocus] = useState(0);
  const pages = records.value?.pages ?? [];
  if (pages.length === 0) return null;
  const active = pages.filter((p) => p.records > 0).length;
  const open = (p: PhonePage) => {
    store.getState().send({ type: "select", path: image, region: null });
    store.getState().send({ type: "hex_goto", text: hex8(p.address) });
    store.getState().setTab("hex");
  };
  const onKeyDown = (e: KeyboardEvent) => {
    const step = { ArrowRight: 1, ArrowLeft: -1, Home: -pages.length, End: pages.length }[e.key];
    if (step === undefined) return;
    e.preventDefault();
    e.stopPropagation();
    const to = Math.min(Math.max(focus + step, 0), pages.length - 1);
    setFocus(to);
    box.current?.querySelector<HTMLButtonElement>(`[data-page="${to}"]`)?.focus();
  };
  return (
    <div className="flex flex-col gap-2">
      <h3 className="font-heading text-section-title font-semibold">
        {`Pages: ${active} of ${count(pages.length, "page")} in use`}
      </h3>
      <div ref={box} role="toolbar" aria-label="Pages" className="flex flex-wrap gap-1" onKeyDown={onKeyDown}>
        {pages.map((p, i) => {
          const whole = Math.max(1, p.live + p.dead + p.free);
          return (
            <button
              key={p.address}
              type="button"
              data-page={i}
              tabIndex={i === focus ? 0 : -1}
              aria-label={pageWords(p, i)}
              title={pageWords(p, i)}
              className={cn(
                interactive({ focus: "apart", icon: "none", dim: false }),
                "relative flex h-5 w-2.5 flex-col-reverse rounded-sm bg-secondary ring-1 ring-border hover:ring-foreground",
              )}
              onFocus={() => {
                setFocus(i);
              }}
              onClick={() => {
                open(p);
              }}
            >
              {PARTS.slice(0, 2).map((x) => (
                <span
                  key={x.part}
                  className={cn("block w-full shrink-0", x.tint)}
                  style={{ height: `${(p[x.part] / whole) * 100}%` }}
                />
              ))}
            </button>
          );
        })}
      </div>
      <ul aria-label="Colours" className="flex flex-wrap gap-x-3 gap-y-1 text-note text-muted-foreground">
        {PARTS.map((x) => (
          <li key={x.part} className="flex items-center gap-1.5">
            <span aria-hidden="true" className={cn("size-2.5 rounded-sm ring-1 ring-border", x.tint)} />
            {x.words}
          </li>
        ))}
      </ul>
    </div>
  );
}
