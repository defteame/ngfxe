// SPDX-License-Identifier: MPL-2.0
// A part of the page that fails as it is drawn (`./PageBoundary.tsx`): a card in its place, never an empty page; Home a
// click away with the phones as they were; a running phone, which runs on meanwhile, shown again or stopped as Stop
// does; what stands over the views held too. That the phones are kept is said only where nothing is being written and
// no save was refused.

import { act, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi, type MockInstance } from "vitest";

import { onTestsClock, person } from "../test/clock";
import { renderIn, runningStore, started, until, type Harness } from "../test/harness";
import { App } from "./App";

/** The parts that fail as they are drawn. */
const fails = vi.hoisted(() => new Set<string>());

vi.mock(import("../features/home/ModelPage"), async (load) => {
  const { ModelPage } = await load();
  return {
    ModelPage: () => {
      if (fails.has("model")) throw new Error("the model's page fails");
      return <ModelPage />;
    },
  };
});
vi.mock(import("../features/phone/PhoneScreen"), async (load) => {
  const { PhoneScreen } = await load();
  return {
    PhoneScreen: () => {
      if (fails.has("phone")) throw new Error("the phone's view fails");
      return <PhoneScreen />;
    },
  };
});
vi.mock(import("../features/emulators"), async (load) => ({
  ...(await load()),
  OtherEmulatorsDialog: () => {
    throw new Error("the dialog fails");
  },
}));

onTestsClock();

const KEPT = "Your phones are kept as they are.";
/** A phone of the demo core's, with a name of its own. */
const EVERYDAY = "phone:everyday";

/** What the console was told: React says a failure there, where a development build's diagnostics read it too. */
let told: MockInstance<typeof console.error>;

beforeEach(() => {
  told = vi.spyOn(console, "error").mockImplementation(() => undefined);
});
afterEach(() => {
  fails.clear();
  told.mockRestore();
});

const card = () => screen.findByRole("alert");
const press = async (name: string) => {
  await person().click(within(await card()).getByRole("button", { name }));
};
const buttons = async () =>
  within(await card())
    .getAllByRole("button")
    .map((b) => b.textContent);
const runningPhone = (h: Harness) => {
  const p = h.store.getState().phone;
  if (!p) throw new Error("no phone runs");
  return p;
};
/** The running phone's own clock, ms. */
const clock = (h: Harness) => h.store.getState().phone?.status.guest_ms ?? 0;
/** Home drawn, with no card. */
const atHome = (h: Harness) => {
  expect(screen.queryByRole("alert")).toBeNull();
  expect(h.store.getState().route).toBe("home");
  expect(document.querySelector("[data-top-bar]")).not.toBeNull();
};

/** Home, then a model's page, which fails. */
async function failedModelPage(): Promise<Harness> {
  const h = await started();
  renderIn(h, <App />);
  await screen.findByRole("list", { name: "Phone instances" });
  fails.add("model");
  await person().click(screen.getByRole("button", { name: "Demo Phone (AB-12)" }));
  await card();
  return h;
}

describe("a part of the page that fails as it is drawn", () => {
  it("leaves a model's page to a card, all phones a click away and the phones as they were", async () => {
    const h = await failedModelPage();
    const phones = h.store.getState().library?.phones;
    expect(phones?.length).toBeGreaterThan(0);
    expect(await card()).toHaveTextContent("This page could not be shown");
    expect(await card()).toHaveTextContent(KEPT);
    expect(await buttons()).toEqual(["All phones", "Reload"]);
    expect(told).toHaveBeenCalled();
    await press("All phones");
    atHome(h);
    expect(h.store.getState().library?.phones).toEqual(phones);
  });

  it("says that the phones are kept only where nothing is being written and no save was refused", async () => {
    const h = await failedModelPage();
    expect(await card()).toHaveTextContent(KEPT);
    act(() => {
      h.store.setState({ closing: true });
    });
    expect(await card()).not.toHaveTextContent(KEPT);
    act(() => {
      h.store.setState({ closing: false });
    });
    expect(await card()).toHaveTextContent(KEPT);
    act(() => {
      h.store.getState().showNotice({ text: "The phone's state could not be kept (the disk is full).", error: true });
      // what is said after it does not take it back
      h.store.getState().say("Stopped: Demo Phone is saved");
    });
    expect(await card()).not.toHaveTextContent(KEPT);
    expect(await buttons()).toEqual(["All phones", "Reload"]);
  });

  it("lets a running phone run on, and shows the same one again", async () => {
    const h = await runningStore();
    const { session, key } = runningPhone(h);
    fails.add("phone");
    renderIn(h, <App />);
    expect(await card()).toHaveTextContent("is still running. Stopping it saves its memory.");
    expect(await buttons()).toEqual(["Show the phone again", "Stop the phone and go to all phones"]);
    const then = clock(h);
    await until(() => clock(h) > then + 100);
    fails.clear();
    await press("Show the phone again");
    expect(await screen.findByRole("application", { name: /the phone/i })).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(h.store.getState().phone).toMatchObject({ session, key, state: "running" });
    expect(clock(h)).toBeGreaterThan(then);
  });

  it("stops a running phone and goes Home as Stop does, its memory kept", async () => {
    // Stop's own answer, then the card's button: the core asked the same, the same said, the same phone listed
    const ends = [];
    for (const way of ["Stop", "the card"]) {
      const h = await runningStore(EVERYDAY);
      const close = vi.spyOn(h.core, "closePhone");
      if (way === "Stop") h.store.getState().stop(true);
      else {
        fails.add("phone");
        renderIn(h, <App />);
        await press("Stop the phone and go to all phones");
        atHome(h);
      }
      expect(h.store.getState().phone).toBeNull();
      await until(() => !h.store.getState().closing);
      const kept = h.store.getState().library?.phones.find((p) => p.key === EVERYDAY);
      expect(kept?.why).toBeNull();
      ends.push({ closes: close.mock.calls, said: h.store.getState().message, name: kept?.name, memory: kept?.memory });
    }
    expect(ends[0]?.closes).toHaveLength(1);
    expect(ends[0]?.said?.text).toMatch(/is saved$/);
    expect(ends[1]).toEqual(ends[0]);
  });

  it("holds a failure of what stands over the views too, and Home closes it", async () => {
    const h = await started();
    renderIn(h, <App />);
    act(() => {
      h.store.getState().openDialog("emulators");
    });
    expect(await card()).toHaveTextContent("This page could not be shown");
    await press("All phones");
    expect(h.store.getState().dialog).toBeNull();
    atHome(h);
  });
});
