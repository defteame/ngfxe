// SPDX-License-Identifier: MPL-2.0
// The list of sounds kept whole (`./SoundsList.tsx`) over the demo core and a page that plays them: Play, Stop and Save
// on each line; Status's newest five with *See all (N)…*; the dialog's whole list in the app; and its words while the
// phone keeps none.

import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";
import { App } from "../../../app/App";
import { createMockCore, demoTake } from "../../../core/mock";
import { capturedWords, takeAt } from "../../../model/status/takeWords";
import { AppProvider } from "../../../store/context";
import { createAppStore, type AppState } from "../../../store/store";
import { fakeDeps, renderIn, running, started } from "../../../test/harness";
import { SoundsList } from "./SoundsList";

const A = "sound-lle-20261103-150001.wav";
const B = "sound-lle-20261103-150002.wav";
/** A host's Downloads folder, as its save dialog gives it. */
const DOWNLOADS = String.raw`C:\Users\me\Downloads`;

/** The Play button's name of the sound `name`: when it was captured. */
const play = (name: string) => `Play the sound of ${capturedWords(takeAt(name) ?? 0, Date.now())}`;

/** The list over the demo core with `names` kept whole, its page playing each as the test ends it. */
async function list(names = [A, B], newest?: number) {
  const core = createMockCore({ tickMs: 20 });
  const plays: { stop: ReturnType<typeof vi.fn>; end: () => void }[] = [];
  const deps = {
    ...fakeDeps(),
    playSound: () => {
      let end: () => void = () => undefined;
      const ended = new Promise<void>((ok) => {
        end = ok;
      });
      const stop = vi.fn(() => {
        end();
      });
      plays.push({ stop, end });
      return Promise.resolve({ seconds: 2, ended, stop });
    },
  };
  const store = createAppStore(core, deps);
  await store.getState().start();
  for (const name of names) core.emitDownload({ name, blob: new Blob([new Uint8Array(44 + 64_000)]) });
  const view = render(
    <AppProvider store={store} core={core}>
      <TooltipProvider>
        <SoundsList {...(newest === undefined ? {} : { newest })} />
      </TooltipProvider>
    </AppProvider>,
  );
  return { store, plays, view, deps };
}

describe("the sounds kept whole's list", () => {
  it("says when each was captured and how long it is, Play before a quiet Save, newest first", async () => {
    await list();
    const lines = [...document.querySelectorAll("[data-sound-take]")];
    expect(lines.map((l) => l.getAttribute("data-sound-take"))).toEqual([B, A]);
    const line = screen.getByRole("button", { name: play(A) }).closest("li");
    if (!line) throw new Error("no line");
    expect(line.querySelector("[data-captured]")?.textContent).toBe(capturedWords(takeAt(A) ?? 0, Date.now()));
    expect(line.textContent).toContain("2.0 s");
    // no file name in sight until it is saved: Save's own name says it
    expect(line.textContent).not.toContain(A);
    const buttons = [...line.querySelectorAll("button")].map((b) => b.getAttribute("aria-label"));
    expect(buttons).toEqual([play(A), `Save: ${A}`]);
  });

  it("saves, and then says the file's name", async () => {
    const t = await list();
    fireEvent.click(screen.getByRole("button", { name: `Save: ${A}` }));
    expect(t.deps.saved.map((d) => d.name)).toEqual([A]);
    const line = screen.getByRole("button", { name: `Save again: ${A}` }).closest("li");
    expect(line?.querySelector("[data-saved-as]")?.textContent).toBe(`Saved as ${A}`);
  });

  it("on a host with its own dialogs: Save… asks where, and the line says the folder and the name it went to", async () => {
    const core = createMockCore({ tickMs: 20, desktop: true });
    // the host's save dialog: A's copy put in the Downloads folder; B's dialog cancelled; A again refused by the disk
    const answers = [Promise.resolve(`${DOWNLOADS}\\${A}`), Promise.resolve(null)];
    const saveSound = vi.fn(
      (_name: string): Promise<string | null> =>
        answers.shift() ?? Promise.reject(new Error("Save: cannot copy it: the disk is full")),
    );
    core.saveSound = saveSound;
    const deps = fakeDeps();
    const store = createAppStore(core, deps);
    await store.getState().start();
    for (const name of [A, B]) core.emitDownload({ name, blob: new Blob([new Uint8Array(44 + 64_000)]) });
    render(
      <AppProvider store={store} core={core}>
        <TooltipProvider>
          <SoundsList />
        </TooltipProvider>
      </AppProvider>,
    );
    fireEvent.click(screen.getByRole("button", { name: `Save…: ${A}` }));
    const line = (await screen.findByRole("button", { name: `Save again…: ${A}` })).closest("li");
    expect(line?.querySelector("[data-saved-as]")?.textContent).toBe(`Saved to ${DOWNLOADS} as ${A}`);
    // the dialog cancelled: nothing saved, the line as it was
    fireEvent.click(screen.getByRole("button", { name: `Save…: ${B}` }));
    await waitFor(() => {
      expect(saveSound).toHaveBeenCalledTimes(2);
    });
    expect(
      screen
        .getByRole("button", { name: `Save…: ${B}` })
        .closest("li")
        ?.querySelector("[data-saved-as]"),
    ).toBeNull();
    // refused: said once, in the core's words, the line saying where it went before
    fireEvent.click(screen.getByRole("button", { name: `Save again…: ${A}` }));
    await waitFor(() => {
      expect(store.getState().message?.text).toBe("Save: cannot copy it: the disk is full");
    });
    expect(line?.querySelector("[data-saved-as]")?.textContent).toBe(`Saved to ${DOWNLOADS} as ${A}`);
    // never the browser's download
    expect(deps.saved).toHaveLength(0);
  });

  it("is Stop while the sound plays, says how far it is, and Play again at Stop and at its end", async () => {
    const t = await list();
    fireEvent.click(screen.getByRole("button", { name: play(A) }));
    const stop = await screen.findByRole("button", { name: "Stop" });
    expect(stop.closest("li")?.hasAttribute("data-playing")).toBe(true);
    expect(stop.closest("li")?.querySelector("[data-played]")?.textContent).toMatch(/^\d+\.\d \/ 2\.0 s$/);
    // the other line still offers its own
    expect(screen.getByRole("button", { name: play(B) })).toBeTruthy();
    fireEvent.click(stop);
    expect(t.plays[0]?.stop).toHaveBeenCalled();
    expect(await screen.findByRole("button", { name: play(A) })).toBeTruthy();
    // played to its end
    fireEvent.click(screen.getByRole("button", { name: play(B) }));
    await screen.findByRole("button", { name: "Stop" });
    await waitFor(() => {
      expect(t.plays).toHaveLength(2);
    });
    act(() => {
      t.plays[1]?.end();
    });
    expect(await screen.findByRole("button", { name: play(B) })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Stop" })).toBeNull();
  });

  it("stops the sound it started when it closes", async () => {
    const t = await list();
    fireEvent.click(screen.getByRole("button", { name: play(A) }));
    await waitFor(() => {
      expect(t.plays).toHaveLength(1);
    });
    t.view.unmount();
    expect(t.plays[0]?.stop).toHaveBeenCalled();
    expect(t.store.getState().playing).toBeNull();
  });

  it("plays even while the phone's own sound is turned off: a Play pressed asks to hear it", async () => {
    const t = await list();
    act(() => {
      t.store.setState({ phone: { options: { sound: false } } as unknown as AppState["phone"] });
    });
    const p = screen.getByRole("button", { name: play(A) });
    expect(p).toHaveProperty("disabled", false);
    expect(p.getAttribute("title")).toBeNull();
    fireEvent.click(p);
    expect(await screen.findByRole("button", { name: "Stop" })).toBeTruthy();
    await waitFor(() => {
      expect(t.plays).toHaveLength(1);
    });
  });

  it("shows the newest five, then See all (N)… to the dialog, and says when older ones were let go", async () => {
    const names = Array.from({ length: 12 }, (_, i) => demoTake(i).name);
    const t = await list(names, 5);
    const lines = [...document.querySelectorAll("[data-sound-take]")].map((l) => l.getAttribute("data-sound-take"));
    expect(lines).toEqual(names.slice(-5).reverse());
    expect(document.querySelector("[data-sounds-let-go]")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "See all (12)…" }));
    expect(t.store.getState().dialog).toBe("sounds");
    // fewer kept than came: the oldest let go, and said
    act(() => {
      t.store.setState({ soundsLetGo: 4 });
    });
    expect(document.querySelector("[data-sounds-let-go]")?.textContent).toBe(
      "Older sounds let go: the newest 20 are kept.",
    );
  });
});

describe("the captured sounds in the app", () => {
  it("lists every one in the dialog", async () => {
    const h = await started({ tickMs: 20, sounds: 12 });
    await h.store.getState().powerOn("dies/ab12-0100/r3/final.nor");
    await running(h);
    renderIn(h, <App />);
    await waitFor(() => {
      expect(h.store.getState().sounds).toHaveLength(12);
    });
    act(() => {
      h.store.getState().openDialog("sounds");
    });
    const dialog = await screen.findByRole("dialog", { name: "Captured sounds" });
    expect(within(dialog).getAllByRole("listitem")).toHaveLength(12);
    expect(within(dialog).queryByRole("button", { name: /^See all/ })).toBeNull();
  });

  it("says none are kept, and where to turn them on, while Keep captured sounds is off", async () => {
    const h = await started({ tickMs: 20, sounds: 3 });
    await h.store.getState().powerOn("dies/ab12-0100/r3/final.nor");
    await running(h);
    act(() => {
      h.store.getState().changeRunning({ keep_sounds: false });
    });
    renderIn(
      h,
      <TooltipProvider>
        <SoundsList />
      </TooltipProvider>,
    );
    expect(document.querySelector("[data-sounds-off]")?.textContent).toBe(
      "Captured sounds aren't kept. Turn on Keep captured sounds in Configuration › Sound and media.",
    );
    expect(screen.queryByRole("list", { name: "Captured sounds" })).toBeNull();
  });
});
