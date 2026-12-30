// SPDX-License-Identifier: MPL-2.0
// The computer's names for the phone's keys, on the phone while the menu's Keyboard section is open: F1 on the key that
// F1 presses (`../../../model/skin/keyLabels.ts` says which keys have one, and where). Only where the page has a mouse
// or a touchpad: a phone or a tablet in the hand has no such keys. They take no pointer, and a screen reader has the
// section's list.

import { useMemo } from "react";

import { Kbd } from "@ngfxe/ui-kit/components/form";
import { keyLabels, placeLabels } from "../../../model/skin/keyLabels";
import type { Room } from "../../../model/skin/layout";
import type { Scene } from "../../../model/skin/scene";
import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { useApp } from "../../../store/context";
import { menuShown, type PhoneSession } from "../../../store/store";

interface KeyNamesProps {
  phone: PhoneSession;
  scene: Scene;
  room: Pick<Room, "width" | "height">;
}

export function KeyNames(props: KeyNamesProps) {
  const shown = useApp((s) => menuShown(s.menu) && s.menu.section === "keyboard");
  const { fingerOnly } = useShellLayout();
  return shown && !fingerOnly ? <Names {...props} /> : null;
}

function Names({ phone, scene, room }: KeyNamesProps) {
  const bindings = useApp((s) => s.keymap?.bindings);
  const { face } = phone;
  const labels = useMemo(() => keyLabels(face, bindings ?? {}, scene.pose), [face, bindings, scene.pose]);
  const placed = useMemo(() => placeLabels(face, labels, scene, room), [face, labels, scene, room]);
  return (
    <div className="pointer-events-none absolute inset-0 z-(--z-raised)" aria-hidden="true" data-key-names="">
      {placed.map(({ keys, text, box }) => (
        <span
          key={keys.join(" ")}
          className="absolute flex"
          style={{ left: `${box.x}px`, top: `${box.y}px`, width: `${box.w}px`, height: `${box.h}px` }}
          data-key-label={keys.map((k) => face.names[k]).join(" ")}
          data-own-place=""
        >
          <Kbd variant="tag">{text}</Kbd>
        </span>
      ))}
    </div>
  );
}
