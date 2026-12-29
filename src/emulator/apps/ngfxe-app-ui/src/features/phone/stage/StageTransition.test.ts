// SPDX-License-Identifier: MPL-2.0
// The stage's transition: what a person changes (the docked menu's panel, the phone's bar under the stage, the
// immersive view, a size chosen) is told before it is laid out; a change the layout alone makes is not.

import { describe, expect, it, vi } from "vitest";

import type { AppState, PhoneSession } from "../../../store/store";
import { StageTransition } from "./StageTransition";

const phone = (p: Partial<PhoneSession>) =>
  ({ session: 1, size: "fit", scale: 2, measure: null, ...p }) as unknown as PhoneSession;
const state = (s: {
  panelOpen?: boolean;
  immersive?: boolean | null;
  lyingImmersive?: boolean | null;
  phone?: PhoneSession | null;
  barCollapsed?: boolean;
}) =>
  ({
    menu: { panelOpen: s.panelOpen ?? true },
    immersive: s.immersive ?? null,
    lyingImmersive: s.lyingImmersive ?? null,
    phone: s.phone ?? null,
    barCollapsed: s.barCollapsed ?? false,
  }) as unknown as AppState;

describe("the stage's transition", () => {
  it("eases the room's change a person makes: the docked panel, the immersive view", () => {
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
    t.changed(state({ immersive: true }), state({ immersive: null }));
    expect([expect_.mock.calls.length, before.mock.calls.length]).toEqual([2, 2]);
    // of a phone that lies on its side with the page: by the person, not as the page turns
    t.changed(state({ lyingImmersive: false }), state({ lyingImmersive: true }));
    expect([expect_.mock.calls.length, before.mock.calls.length]).toEqual([3, 3]);
    t.changed(state({ lyingImmersive: true }), state({ lyingImmersive: null }));
    t.changed(state({ lyingImmersive: null }), state({ lyingImmersive: true }));
    expect([expect_.mock.calls.length, before.mock.calls.length]).toEqual([3, 3]);
  });

  it("eases the room the phone's bar gives or takes back, under the stage or beside it", () => {
    const t = new StageTransition(
      () => undefined,
      () => false,
    );
    const before = vi.spyOn(t.motion, "before");
    const expect_ = vi.spyOn(t.motion, "expect");
    // no bar of the phone's own (the full screen, another shell): no room of it changes
    t.changed(state({ barCollapsed: true }), state({ barCollapsed: false }));
    expect(before).not.toHaveBeenCalled();
    t.line(true);
    t.changed(state({ barCollapsed: true }), state({ barCollapsed: false }));
    expect([expect_.mock.calls.length, before.mock.calls.length]).toEqual([1, 1]);
    t.changed(state({ barCollapsed: false }), state({ barCollapsed: true }));
    expect([expect_.mock.calls.length, before.mock.calls.length]).toEqual([2, 2]);
    // the same state again: nothing
    t.changed(state({ barCollapsed: false }), state({ barCollapsed: false }));
    expect(expect_).toHaveBeenCalledTimes(2);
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
});
