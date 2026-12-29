// SPDX-License-Identifier: MPL-2.0
// When a view without a bar says a phone's speed, and what it says (`./useSlow.ts`).

import { act, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { renderIn, running, started } from "../../../test/harness";
import { useSlow } from "./useSlow";

function Sign() {
  const slow = useSlow();
  return <output>{slow === null ? "none" : `${String(slow)}%`}</output>;
}

afterEach(() => {
  vi.useRealTimers();
});

describe("the speed's sign", () => {
  it("comes after three slow seconds, in steps of five, and never says 100 %", async () => {
    const h = await started({ tickMs: 20 });
    await h.store.getState().powerOn();
    await running(h);
    vi.useFakeTimers();
    renderIn(h, <Sign />);
    const said = () => screen.getByRole("status").textContent;
    const at = (speed_pct: number, ms: number) => {
      act(() => {
        h.store.setState((s) => ({ phone: s.phone && { ...s.phone, status: { ...s.phone.status, speed_pct } } }));
      });
      act(() => {
        vi.advanceTimersByTime(ms);
      });
      return said();
    };
    expect(at(41, 2000)).toBe("none");
    expect(at(41, 1100)).toBe("40%");
    expect(at(2, 100)).toBe("5%");
    // nearly there: still slow for a while, and nothing to say of it
    expect(at(96, 100)).toBe("95%");
    expect(at(99, 100)).toBe("none");
    expect(at(60, 100)).toBe("60%");
    expect(at(99, 3100)).toBe("none");
    // kept up for a while: slow anew only after a while
    expect(at(60, 100)).toBe("none");
  });
});
