// SPDX-License-Identifier: MPL-2.0
// A window that loads the first time it opens: said to be coming from when it is asked for until it is there.

import { render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { expect, it } from "vitest";

import { lateWindow, windowComing } from "./lateWindow";

it("is coming from when it is asked for until it is there, not while it is only loaded ahead", async () => {
  let there: (window: () => ReactNode) => void = () => undefined;
  const Window = lateWindow(
    () =>
      new Promise<() => ReactNode>((ok) => {
        there = ok;
      }),
  );
  const { rerender } = render(<Window asked={false} />);
  expect(windowComing()).toBe(false);
  rerender(<Window />);
  expect(windowComing()).toBe(true);
  there(() => <p>Here</p>);
  expect(await screen.findByText("Here")).toBeInTheDocument();
  expect(windowComing()).toBe(false);
});
