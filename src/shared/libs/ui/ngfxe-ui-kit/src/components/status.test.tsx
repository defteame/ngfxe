// SPDX-License-Identifier: MPL-2.0
// A state's dot: filled in its tone, or its tone's ring alone (hollow), decorative either way.

import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { StatusDot } from "./status";

describe("the status dot", () => {
  it("is filled in its tone, or hollow: its tone's ring and no fill", () => {
    const { container } = render(
      <>
        <StatusDot tone="live" />
        <StatusDot tone="quiet" hollow />
      </>,
    );
    const [filled, hollow] = [...container.querySelectorAll<HTMLElement>('[data-slot="status-dot"]')];
    expect(filled?.className).toContain("bg-status-live");
    expect(filled?.hasAttribute("data-hollow")).toBe(false);
    expect(hollow?.hasAttribute("data-hollow")).toBe(true);
    expect(hollow?.className).toContain("shadow-[inset_0_0_0_1.5px_var(--status-quiet)]");
    expect(hollow?.className).not.toMatch(/\bbg-/);
    for (const dot of [filled, hollow]) expect(dot?.getAttribute("aria-hidden")).toBe("true");
  });
});
