// SPDX-License-Identifier: MPL-2.0
// The name of the phone's key under a resting mouse, and the computer's keys that press it, at the key itself: on a
// phone held sideways, whose keys are too many to look up at the foot of the window.

import { useEffect, useState } from "react";
import { createPortal } from "react-dom";

import { FLOATING } from "@ngfxe/ui-kit/components/surface";
import { boxOf, frameNow } from "@ngfxe/ui-kit/frame";
import { cn } from "@ngfxe/ui-kit/utils";
import { capOf } from "../../../model/skin/keycaps";
import { keyInfo, keyTitle } from "../../../model/skin/keys";
import { useApp } from "../../../store/context";
import type { PhoneSession } from "../../../store/store";

/** How long the mouse rests on a key first, ms; and the names of the computer's keys that are said. */
const REST_MS = 450;
const MOST = 2;

interface Tip {
  readonly x: number;
  readonly y: number;
  readonly under: boolean;
}

export function KeyTip({ phone, hover, pressed }: { phone: PhoneSession; hover: number | null; pressed: boolean }) {
  const bindings = useApp((s) => s.keymap?.bindings);
  const [at, setAt] = useState<Tip | null>(null);
  const asked = pressed ? null : hover;
  const [was, setWas] = useState(asked);
  if (was !== asked) {
    setWas(asked);
    setAt(null);
  }
  useEffect(() => {
    if (asked === null) return;
    const timer = setTimeout(() => {
      const all = document.querySelectorAll(":is([data-phone-keys], [data-edge-keys]) [data-key]:hover");
      const key = boxOf(all[all.length - 1]);
      if (key === undefined) return;
      const under = key.top < 34;
      setAt({ x: key.left + key.width / 2, y: under ? key.bottom + 6 : key.top - 6, under });
    }, REST_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [asked]);
  if (hover === null || at === null) return null;
  const name = phone.face.names[hover] ?? "";
  const label = keyInfo(name)?.label ?? "";
  const caps = (bindings?.[name] ?? []).map((k) => capOf(k).text);
  const title = keyTitle(name, phone.face);
  // a letter says itself, and so does a key with the same name on the computer
  if ([label, title.replace(/ key$/, "")].some((own) => own !== "" && own.toLowerCase() === caps[0]?.toLowerCase()))
    return null;
  return createPortal(
    <div
      // in the window whole, however long its words are
      ref={(el) => {
        if (el === null) return;
        const half = el.offsetWidth / 2 + 6;
        el.style.left = `${String(Math.max(half, Math.min(frameNow().width - half, at.x)))}px`;
      }}
      className={cn(
        FLOATING,
        "pointer-events-none fixed z-(--z-popover) flex w-max items-center gap-2 px-2 py-1 text-micro",
      )}
      style={{
        left: `${String(at.x)}px`,
        top: `${String(at.y)}px`,
        transform: `translate(-50%, ${at.under ? "0" : "-100%"})`,
      }}
      data-key-tip={name}
      aria-hidden="true"
    >
      <span>{title}</span>
      {caps.slice(0, MOST).map((c) => (
        <kbd key={c} className="rounded-sm border border-edge px-1 font-mono text-muted-foreground">
          {c}
        </kbd>
      ))}
    </div>,
    document.body,
  );
}
