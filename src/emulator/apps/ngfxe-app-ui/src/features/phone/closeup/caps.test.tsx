// SPDX-License-Identifier: MPL-2.0
// Whether the Caps key is on (`./caps.ts`), counted from the phone's start and from each snapshot it goes back to.

import { act, fireEvent, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { useApp } from "../../../store/context";
import type { PhoneSession } from "../../../store/store";
import { handCore, renderIn, reportOf, runningStore } from "../../../test/harness";
import { useCaps } from "./caps";

function Key({ phone }: { phone: PhoneSession }) {
  const { caps, pressed } = useCaps(phone);
  return (
    <button
      type="button"
      onClick={() => {
        pressed(phone.face.names.indexOf("kb-caps"));
      }}
    >
      {caps === null ? "off" : "on"}
    </button>
  );
}

function Caps() {
  const phone = useApp((s) => s.phone);
  return phone === null ? null : <Key phone={phone} />;
}

describe("the Caps key", () => {
  it("is on from a press to the next, whatever the phone reports, and off once it went back to a snapshot", async () => {
    const { core, emit } = handCore({ still: true });
    const h = await runningStore(undefined, { core });
    h.store.setState(({ phone: p }) => ({
      phone: p && { ...p, face: { ...p.face, names: [...p.face.names, "kb-caps"] } },
    }));
    renderIn(h, <Caps />);
    const caps = screen.getByRole("button");
    const at = (guest_ms: number) => {
      act(() => {
        emit("status", reportOf(h, { guest_ms }));
      });
      return caps.textContent;
    };
    expect(at(60_000)).toBe("off");
    fireEvent.click(caps);
    expect(at(60_250)).toBe("on");
    fireEvent.click(caps);
    expect(at(60_500)).toBe("off");
    fireEvent.click(caps);
    expect(at(60_750)).toBe("on");
    // the clock back: another past, in which nobody pressed it
    expect(at(41_000)).toBe("off");
    expect(at(41_250)).toBe("off");
    fireEvent.click(caps);
    expect(at(41_500)).toBe("on");
  });
});
