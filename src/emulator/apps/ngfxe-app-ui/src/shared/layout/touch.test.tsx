// SPDX-License-Identifier: MPL-2.0
// Whether the person works the page by touch (`./touch.ts`): a coarse primary pointer, or the last press a finger's —
// a mouse's press or a key after it says otherwise again.

import { act, renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it } from "vitest";

import { LayoutProvider } from "@ngfxe/ui-kit/layout";

import { useTouch } from "./touch";

/** `useTouch` in a page whose primary pointer is coarse or not, as `coarse` says. */
function touch(coarse: boolean) {
  return renderHook(() => useTouch(), {
    wrapper: ({ children }: { children: ReactNode }) => (
      <LayoutProvider layout={{ pointer: { coarse, fine: !coarse, hover: !coarse } }}>{children}</LayoutProvider>
    ),
  });
}

/** A press's end on the window, of a pointer of `type`. */
function press(type: string) {
  act(() => {
    window.dispatchEvent(Object.assign(new Event("pointerup"), { pointerType: type }));
  });
}

describe("the page worked by touch", () => {
  it("is so where the primary pointer is coarse (a phone, a tablet)", () => {
    expect(touch(true).result.current).toBe(true);
  });

  it("is not with a mouse until a finger presses, and again not after a mouse's press or a key", () => {
    const { result } = touch(false);
    expect(result.current).toBe(false);
    press("touch");
    expect(result.current).toBe(true);
    press("mouse");
    expect(result.current).toBe(false);
    act(() => {
      window.dispatchEvent(new Event("touchend"));
    });
    expect(result.current).toBe(true);
    act(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "a" }));
    });
    expect(result.current).toBe(false);
  });
});
