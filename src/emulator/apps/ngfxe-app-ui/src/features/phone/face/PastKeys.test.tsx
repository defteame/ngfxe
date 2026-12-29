// SPDX-License-Identifier: MPL-2.0
// The step past the phone's keys: from before a whole keyboard to behind it, and on no other phone.

import { useRef } from "react";
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { KeysEnd } from "./KeysEnd";
import { PastKeys } from "./PastKeys";

function Keys({ count }: { count: number }) {
  const end = useRef<HTMLSpanElement>(null);
  return (
    <>
      <PastKeys keys={count} end={end} />
      <div role="group" />
      <KeysEnd keys={count} end={end} />
    </>
  );
}

describe("the step past the phone's keys", () => {
  it("leads from before a whole keyboard to behind it", () => {
    render(<Keys count={75} />);
    const past = screen.getByRole("button", { name: "Go past the phone's keys" });
    const keys = screen.getByRole("group");
    const after = Node.DOCUMENT_POSITION_FOLLOWING;
    expect(past.compareDocumentPosition(keys) & after).toBe(after);
    fireEvent.click(past);
    expect(document.activeElement).toHaveTextContent("End of the phone's keys");
    expect(keys.compareDocumentPosition(document.activeElement ?? past) & after).toBe(after);
  });

  it("isn't there for the keys of a phone without one", () => {
    render(<Keys count={25} />);
    expect(screen.queryByRole("button")).toBeNull();
    expect(screen.getByRole("group").nextSibling).toBeNull();
  });
});
