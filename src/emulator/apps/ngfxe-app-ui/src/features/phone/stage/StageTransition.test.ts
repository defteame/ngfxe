// SPDX-License-Identifier: MPL-2.0
// The stage's transition: what a person changes (the docked menu's panel, the bars, full screen, a size chosen) is told
// before it is laid out; a change the layout alone makes is not, nor the page's turn.

import { describe, expect, it, vi } from "vitest";

import type { AppState, PhoneSession } from "../../../store/store";
import { StageTransition } from "./StageTransition";

const phone = (p: Partial<PhoneSession>) =>
  ({ session: 1, size: "fit", scale: 2, measure: null, ...p }) as unknown as PhoneSession;
const state = (s: {
  panelOpen?: boolean;
  immersive?: boolean;
  lying?: AppState["lying"];
  barsSaid?: boolean | null;
  phone?: PhoneSession | null;
  barCollapsed?: boolean;
  keysAt?: AppState["keysAt"];
}) =>
  ({
    menu: { panelOpen: s.panelOpen ?? true },
    immersive: s.immersive ?? false,
    lying: s.lying ?? null,
    barsSaid: s.barsSaid ?? null,
    phone: s.phone ?? null,
    barCollapsed: s.barCollapsed ?? false,
    keysAt: s.keysAt,
  }) as unknown as AppState;

describe("the stage's transition", () => {
  it("eases the room's change a person makes: the docked panel, full screen", () => {
    const t = new StageTransition(
      () => undefined,
      () => false,
    );
    const before = vi.spyOn(t.motion, "before");
    const expect_ = vi.spyOn(t.motion, "expect");
    // the panel's change while the menu is not docked: no room of the stage's changes
    t.changed(state({ panelOpen: false }), state({ panelOpen: true }));
    expect(before).not.toHaveBeenCalled();
    t.dock(true);
    t.changed(state({ panelOpen: false }), state({ panelOpen: true }));
    expect([expect_.mock.calls.length, before.mock.calls.length]).toEqual([1, 1]);
    t.changed(state({ immersive: true }), state({ immersive: false }));
    expect([expect_.mock.calls.length, before.mock.calls.length]).toEqual([2, 2]);
  });

  it("eases the room the bars give or take back, but not as the page turns", () => {
    const t = new StageTransition(
      () => undefined,
      () => false,
    );
    const before = vi.spyOn(t.motion, "before");
    const expect_ = vi.spyOn(t.motion, "expect");
    t.changed(state({ barCollapsed: true }), state({ barCollapsed: false }));
    expect([expect_.mock.calls.length, before.mock.calls.length]).toEqual([1, 1]);
    t.changed(state({ barCollapsed: false }), state({ barCollapsed: true }));
    expect([expect_.mock.calls.length, before.mock.calls.length]).toEqual([2, 2]);
    // in full screen, and beside a phone on its side
    t.changed(state({ barsSaid: true }), state({ barsSaid: null }));
    expect([expect_.mock.calls.length, before.mock.calls.length]).toEqual([3, 3]);
    // the page's turn hides them anew: laid out at once; and the same state again: nothing
    t.changed(state({ lying: "left", barsSaid: null }), state({ barsSaid: true }));
    t.changed(state({ barCollapsed: false }), state({ barCollapsed: false }));
    expect(expect_).toHaveBeenCalledTimes(3);
  });

  it("eases the display alone as the keys are put beside it or below", () => {
    const t = new StageTransition(
      () => undefined,
      () => false,
    );
    const before = vi.spyOn(t.motion, "before");
    const [beside, below] = [{}, { "phone:wide": { front: "below" } }] as const;
    t.changed(state({ keysAt: below }), state({ keysAt: beside }));
    expect(before).toHaveBeenCalledExactlyOnceWith(false, true);
    t.changed(state({ keysAt: below }), state({ keysAt: below }));
    expect(before).toHaveBeenCalledOnce();
  });

  it("eases a size a person chose, not one the room's measure gave", () => {
    const t = new StageTransition(
      () => undefined,
      () => false,
    );
    const before = vi.spyOn(t.motion, "before");
    const m = {} as PhoneSession["measure"];
    t.changed(state({ phone: phone({ scale: 3, measure: m }) }), state({ phone: phone({ scale: 2, measure: m }) }));
    expect(before).toHaveBeenCalledTimes(1);
    t.changed(
      state({ phone: phone({ scale: 3, measure: {} as PhoneSession["measure"] }) }),
      state({ phone: phone({ scale: 2, measure: m }) }),
    );
    expect(before).toHaveBeenCalledTimes(1);
    // another session's scale: its own first layout
    t.changed(state({ phone: phone({ session: 2, scale: 3 }) }), state({ phone: phone({ scale: 2 }) }));
    expect(before).toHaveBeenCalledTimes(1);
  });

  it("takes the phone's place as a new room is given only while a change of the person's is expected", () => {
    const t = new StageTransition(
      () => undefined,
      () => false,
    );
    const before = vi.spyOn(t.motion, "before");
    t.roomWillChange();
    expect(before).not.toHaveBeenCalled();
    t.motion.expect();
    t.roomWillChange();
    expect(before).toHaveBeenCalledTimes(1);
  });

  it("eases what a window's steps came to, though no person changed the room", () => {
    const t = new StageTransition(
      () => undefined,
      () => false,
    );
    const before = vi.spyOn(t.motion, "before");
    t.roomWillChange(true);
    expect(before).toHaveBeenCalledTimes(1);
  });
});
