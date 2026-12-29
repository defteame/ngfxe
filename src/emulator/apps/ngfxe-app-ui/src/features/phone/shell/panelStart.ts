// SPDX-License-Identifier: MPL-2.0
// How the menu's panel stands as a phone starts, until a person has moved it: expanded beside the stage where the phone
// is as large with it, else its rail alone, so that no phone is drawn smaller for a panel nobody asked for. It is told
// as the phone comes, before its page is laid out: the page is drawn once, with the panel as it stays.

import { useEffect, useRef } from "react";

import { withPills, pillWays } from "../../../model/skin/edgePills";
import { betweenFit, posesFit, standing } from "../../../model/skin/scene";
import { shownSkin } from "../../../model/skin/shown";
import { fitsBetween, sizedByPose } from "../../../model/skin/size";
import { shownViews } from "../../../model/skin/views";
import { stageKeep, type Edges } from "../../../shared/layout/occluders";
import { safeInsets, stageRoom, type Room } from "../../../shared/layout/room";
import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { layoutWindow } from "../../../shared/layout/window";
import { useAppStore } from "../../../store/context";
import type { PhoneSession } from "../../../store/store";
import { fitRoomOf } from "../stage/fitRoom";

/** How wide each pose of a phone is at Fit in a stage of `room`, whole. */
function widths(phone: Pick<PhoneSession, "face" | "photo" | "options">, room: Room, beside: Edges): number[] {
  const { face, photo, options } = phone;
  const { presenter } = shownSkin(face, photo ? "photo" : "drawn", options.skin);
  return face.poses.map(({ hold }, pose) => {
    const views = shownViews(presenter, pose, options.views);
    const at = (scale: number, dpr: number) =>
      withPills(presenter.layout({ pose, views, scale, dpr }), face, room, () => null);
    const fitRoom = fitRoomOf(room, {
      beside,
      drawn: presenter.kind === "generic",
      sideways: hold === "right",
      alone: sizedByPose(face),
      phoneShell: false,
      ...pillWays(at(1, room.dpr)),
    });
    const crisp = posesFit(fitRoom, [at]);
    const { scale, dpr } = (fitsBetween(face, pose) ? betweenFit(fitRoom, at, crisp) : null) ?? crisp;
    return standing(at(scale, dpr)).w;
  });
}

/** Whether a phone is as large in the stage `beside` the panel as in the one without it, in each of its poses. */
export function panelIsFree(
  phone: Pick<PhoneSession, "face" | "photo" | "options">,
  rooms: { readonly beside: Room; readonly without: Room },
  keep: Edges,
): boolean {
  const without = widths(phone, rooms.without, keep);
  return widths(phone, rooms.beside, keep).every((w, pose) => w > (without[pose] ?? 0) - 1);
}

/** Told of every phone that starts, for the page's life. */
export function usePanelStart(): void {
  const store = useAppStore();
  const layout = useShellLayout();
  const latest = useRef(layout);
  useEffect(() => {
    latest.current = layout;
  });
  useEffect(
    () =>
      store.subscribe((s, was) => {
        const { phone } = s;
        if (phone === null || phone.session === was.phone?.session) return;
        const { shell, menu, density } = latest.current;
        if (menu !== "dock") return;
        const room = (open: boolean) => stageRoom(layoutWindow(), open, safeInsets(), shell, false, density);
        s.startPanel(panelIsFree(phone, { beside: room(true), without: room(false) }, stageKeep(shell, menu, false)));
      }),
    [store],
  );
}
