// SPDX-License-Identifier: MPL-2.0
// The whole app on the tests' page (./harness.tsx's store and fakes): a phone running in it, or a model's page open.

import { act, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

import { App } from "../app/App";
import { createMockCore, type MockOptions } from "../core/mock";
import type { Core } from "../core/types";
import { renderIn, running, started, type Harness, type PageOptions } from "./harness";

/** The app with its phone `key` powered on and running. `before` runs on the started store, before the app renders. */
export async function runningPhone(
  key = "phone:everyday",
  {
    mock = { tickMs: 20 },
    core,
    before,
    ...page
  }: { mock?: MockOptions; core?: Core | undefined; before?: (h: Harness) => void } & PageOptions = {},
): Promise<Harness> {
  const h = await started(mock, core ?? createMockCore(mock), page);
  before?.(h);
  renderIn(h, <App />);
  await act(async () => {
    await h.store.getState().powerOn(key);
  });
  await act(async () => {
    await running(h);
  });
  return h;
}

/** The app with the model `name`'s page open, from Home's button of that name, once its heading shows. */
export async function modelPage(
  name = "Demo Phone (AB-12)",
  { mock = { tickMs: 20 }, core }: { mock?: MockOptions; core?: Core | undefined } = {},
) {
  const h = await started(mock, core ?? createMockCore(mock));
  renderIn(h, <App />);
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name }));
  await screen.findByRole("heading", { level: 2, name: name.replace(/ \(.*\)$/, "") });
  return { h, user };
}
