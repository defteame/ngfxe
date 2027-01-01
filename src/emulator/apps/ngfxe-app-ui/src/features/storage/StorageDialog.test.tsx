// SPDX-License-Identifier: MPL-2.0
// *Settings › Storage…* on the demo core: what is kept, by kind, with sizes, the size used theirs, never the browser's
// wrong count; the start-up cache's *Clear*, at once and while a phone runs; *Remove leftovers…* and *Clear all
// data…*, each asked first; *Clear all data* refused while a phone runs, here or in another tab.

import { act, cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { ANDROID_SHELL } from "@ngfxe/host-web/transport";
import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";
import { ThemeProvider } from "@ngfxe/ui-kit/ThemeProvider";

import { createMockCore } from "../../core/mock";
import { renderIn, runningStore, started } from "../../test/harness";
import { ThemeMenu } from "../theme/ThemeMenu";
import { STORAGE_WORDS, StorageDialog } from "./StorageDialog";

/** The dialog opened from the Settings menu, read once its figures are in. */
async function opened(h: Awaited<ReturnType<typeof started>>) {
  renderIn(
    h,
    <ThemeProvider>
      <TooltipProvider>
        <ThemeMenu />
        <StorageDialog />
      </TooltipProvider>
    </ThemeProvider>,
  );
  await userEvent.click(screen.getByRole("button", { name: "Settings" }));
  await userEvent.click(await screen.findByRole("menuitem", { name: /Storage…/ }));
  const dialog = await screen.findByRole("dialog", { name: STORAGE_WORDS.title });
  await screen.findByText(/used of/);
  return dialog;
}

const row = (dialog: HTMLElement, id: string) => dialog.querySelector(`[data-storage-row="${id}"]`);

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("Storage…", () => {
  it("names the folders on a computer, and none on Android, where nobody can go by the app's own paths", async () => {
    const h = await started({ desktop: true });
    const report = await h.core.storage();
    h.core.storage = () => Promise.resolve({ ...report, use: { ...report.use, folders: ["/data/phones"] } });
    const dialog = await opened(h);
    expect(within(dialog).getByText(STORAGE_WORDS.folders)).toBeTruthy();
    cleanup();

    vi.stubGlobal(ANDROID_SHELL, { postMessage: vi.fn(), addEventListener: vi.fn() });
    h.store.getState().closeDialog();
    const android = await opened(h);
    expect(within(android).queryByText(STORAGE_WORDS.folders)).toBeNull();
    await userEvent.click(within(android).getByRole("button", { name: STORAGE_WORDS.clear }));
    const clear = await screen.findByRole("alertdialog", { name: STORAGE_WORDS.askClear });
    expect(within(clear).getByText(STORAGE_WORDS.askClearAll("on this device"))).toBeTruthy();
  });

  it("opened from Settings by the keyboard keeps the focus as the menu closes, never taken back to Settings", async () => {
    const h = await started();
    renderIn(
      h,
      <ThemeProvider>
        <TooltipProvider>
          <ThemeMenu />
          <StorageDialog />
        </TooltipProvider>
      </ThemeProvider>,
    );
    const user = userEvent.setup();
    const settings = screen.getByRole("button", { name: "Settings" });
    act(() => {
      settings.focus();
    });
    await user.keyboard("{Enter}");
    const storage = await screen.findByRole("menuitem", { name: /Storage…/ });
    act(() => {
      storage.focus();
    });
    await user.keyboard("{Enter}");
    const dialog = await screen.findByRole("dialog", { name: STORAGE_WORDS.title });
    await waitFor(() => {
      expect(document.querySelector('[role="menu"]')).toBeNull();
    });
    expect(dialog.contains(document.activeElement)).toBe(true);
    expect(document.activeElement).not.toBe(settings);
  });

  it("lists what is kept with sizes, the size used theirs, never the browser's wrong count", async () => {
    const opts = { tickMs: 20, storage: "wrong" as const };
    const h = await started(opts, createMockCore(opts));
    const dialog = await opened(h);
    expect(within(dialog).getByText(STORAGE_WORDS.keeps("in this browser"))).toBeTruthy();
    expect(row(dialog, "images")?.textContent).toMatch(/^Flash images.*MB$/);
    expect(row(dialog, "downloads")?.textContent).toBe("Unfinished downloads6.1 MB");
    expect(row(dialog, "dsp")?.querySelector("[data-storage-cache-size]")?.textContent).toBe("8.4 MB");
    expect(row(dialog, "sounds")?.textContent).toBe("Built-in sounds1.0 MB");
    expect(row(dialog, "offline")?.textContent).toBe("Offline files30.8 MB");
    // the size used is what the rows add up to: the browser's count (nearly 4 GiB here) neither shown nor named
    const used = Number(dialog.querySelector<HTMLElement>("[data-storage-used]")?.dataset.storageUsed);
    const rows = [...dialog.querySelectorAll<HTMLElement>("[data-storage-row]")];
    expect(rows.map((r) => r.dataset.storageRow)).not.toContain("wrong");
    expect(used).toBe(rows.reduce((a, r) => a + Number(r.getAttribute("title")?.replace(/\D/g, "") ?? Number.NaN), 0));
    expect(used).toBeLessThan(200_000_000);
    // in tenths from a hundred too, as every figure here, so the rows read against what they add up to
    expect(used).toBeGreaterThan(100_000_000);
    expect(dialog.querySelector("[data-storage-used]")?.textContent).toMatch(/^\d{3}\.\d MB used of \d+\.\d GB$/);
    // and it reads as the figures shown add up: the rows in megabytes summed tenth by tenth (a row in kilobytes adds
    // nothing to megabytes)
    const tenths = (t: string, unit: RegExp) => Math.round(Number(unit.exec(t)?.[1]?.replace(/,/g, "") ?? 0) * 10);
    const figures = rows.map((r) => (r.querySelector("[data-storage-cache-size]") ?? r).textContent);
    const total = dialog.querySelector("[data-storage-used]")?.textContent ?? "";
    expect(tenths(total, /^([\d,]+\.\d) MB used/)).toBe(figures.reduce((a, t) => a + tenths(t, /([\d,]+\.\d) MB$/), 0));
    expect(within(dialog).queryByText(/count/i)).toBeNull();
  });

  it("opens with its figures where they come at once, never a moment of Counting… first", async () => {
    const h = await started();
    let counted = false;
    const watch = new MutationObserver(() => {
      if (document.querySelector('[role="dialog"]')?.textContent.includes(STORAGE_WORDS.counting)) counted = true;
    });
    watch.observe(document.body, { childList: true, subtree: true, characterData: true });
    const dialog = await opened(h);
    watch.disconnect();
    expect(counted).toBe(false);
    expect(row(dialog, "images")).not.toBeNull();
  });

  it("shows each opening's own figures, never the last opening's while it counts", async () => {
    const core = createMockCore({});
    const h = await started({}, core);
    const dialog = await opened(h);
    expect(row(dialog, "dsp")).not.toBeNull();
    const foot = within(dialog)
      .getAllByRole("button", { name: STORAGE_WORDS.close })
      .find((b) => b.textContent.trim() === STORAGE_WORDS.close);
    if (!foot) throw new Error("no Close");
    await userEvent.click(foot);
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: STORAGE_WORDS.title })).toBeNull();
    });
    // the next answer held back, as a core busy with a running phone answers
    const held: (() => void)[] = [];
    const real = core.storage.bind(core);
    core.storage = () =>
      new Promise((ok) => {
        held.push(() => {
          void real().then(ok);
        });
      });
    await userEvent.click(screen.getByRole("button", { name: "Settings" }));
    await userEvent.click(await screen.findByRole("menuitem", { name: /Storage…/ }));
    // kept waiting, it shows itself counting once COUNTING_AFTER_MS have passed
    const again = await screen.findByRole("dialog", { name: STORAGE_WORDS.title });
    expect(within(again).getByText(STORAGE_WORDS.counting)).toBeTruthy();
    expect(row(again, "dsp")).toBeNull();
    act(() => {
      for (const go of held) go();
    });
    await waitFor(() => {
      expect(row(again, "dsp")).not.toBeNull();
    });
  });

  it("clears the start-up cache at once, its row at 0 B saying nothing of the person's is lost", async () => {
    const h = await started();
    const dialog = await opened(h);
    const cache = row(dialog, "dsp") as HTMLElement;
    expect(within(cache).getByText(STORAGE_WORDS.cacheNote)).toBeTruthy();
    const clear = within(cache).getByRole("button", { name: STORAGE_WORDS.clearCacheName });
    // a row's action as a section head's: a ghost on the content's edge, its words the plain verb
    expect(clear).toHaveAttribute("data-variant", "ghost");
    expect(clear.textContent.trim()).toBe(STORAGE_WORDS.clearCache);
    await userEvent.click(clear);
    // nothing of the person's goes: no question
    await waitFor(() => {
      expect(cache.querySelector("[data-storage-cache-size]")?.textContent).toBe("0 B");
    });
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(clear).toHaveProperty("disabled", true);
    expect(row(dialog, "images")?.textContent).toMatch(/MB$/);
    expect(h.store.getState().library?.phones.length).toBeGreaterThan(0);
  });

  it("clears the start-up cache while a phone runs", async () => {
    const h = await runningStore();
    const dialog = await opened(h);
    const cache = row(dialog, "dsp") as HTMLElement;
    await userEvent.click(within(cache).getByRole("button", { name: STORAGE_WORDS.clearCacheName }));
    await waitFor(() => {
      expect(cache.querySelector("[data-storage-cache-size]")?.textContent).toBe("0 B");
    });
    expect(h.store.getState().phone?.status).toBeTruthy();
  });

  it("removes the leftovers and clears all data, each asked first", async () => {
    const h = await started();
    const dialog = await opened(h);
    expect(dialog.querySelector("[data-storage-left]")?.textContent).toBe("1 item, 6.1 MB");
    // the section head's action a ghost on its edge, the dismiss the secondary button: Storage has no primary
    expect(within(dialog).getByRole("button", { name: STORAGE_WORDS.removeLeftovers })).toHaveAttribute(
      "data-variant",
      "ghost",
    );
    const foot = within(dialog)
      .getAllByRole("button", { name: STORAGE_WORDS.close })
      .find((b) => b.textContent.trim() === STORAGE_WORDS.close);
    expect(foot).toHaveAttribute("data-variant", "outline");
    await userEvent.click(within(dialog).getByRole("button", { name: STORAGE_WORDS.removeLeftovers }));
    const ask = await screen.findByRole("alertdialog", { name: STORAGE_WORDS.askLeftovers });
    // words that follow the count
    expect(within(ask).getByText("1 item (6.1 MB) goes. No phone uses it.")).toBeTruthy();
    // given up: the keyboard back on what asked
    await userEvent.click(within(ask).getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(document.activeElement?.textContent).toBe(STORAGE_WORDS.removeLeftovers);
    });
    await userEvent.click(within(dialog).getByRole("button", { name: STORAGE_WORDS.removeLeftovers }));
    const again = await screen.findByRole("alertdialog", { name: STORAGE_WORDS.askLeftovers });
    await userEvent.click(within(again).getByRole("button", { name: STORAGE_WORDS.remove }));
    await screen.findByText(STORAGE_WORDS.noLeftovers);
    expect(row(dialog, "downloads")).toBeNull();
    // what asked is gone: the keyboard still in Storage
    await waitFor(() => {
      expect(dialog.contains(document.activeElement)).toBe(true);
    });

    await userEvent.click(within(dialog).getByRole("button", { name: STORAGE_WORDS.clear }));
    const clear = await screen.findByRole("alertdialog", { name: STORAGE_WORDS.askClear });
    expect(within(clear).getByText(STORAGE_WORDS.askClearAll("in this browser"))).toBeTruthy();
    await userEvent.click(within(clear).getByRole("button", { name: STORAGE_WORDS.clearYes }));
    await act(async () => {
      await new Promise((ok) => setTimeout(ok, 50));
    });
    expect(row(dialog, "images")).toBeNull();
    expect(h.store.getState().library?.phones ?? []).toEqual([]);
  });

  it("says why Clear all data deleted nothing, and can be asked again", async () => {
    const h = await started({ tickMs: 20, fail: "clear" });
    const dialog = await opened(h);
    const clear = within(dialog).getByRole("button", { name: STORAGE_WORDS.clear });
    for (let n = 0; n < 2; n++) {
      await userEvent.click(clear);
      const ask = await screen.findByRole("alertdialog", { name: STORAGE_WORDS.askClear });
      await userEvent.click(within(ask).getByRole("button", { name: STORAGE_WORDS.clearYes }));
      expect((await within(dialog).findByRole("alert")).textContent).toBe(
        "Nothing was deleted: Everyday phone is open in another tab. Close it there, then try again.",
      );
      expect(clear).toHaveProperty("disabled", false);
    }
    expect(row(dialog, "images")?.textContent).toMatch(/MB$/);
    expect(h.store.getState().library?.phones.length).toBeGreaterThan(0);
  });

  it("refuses Clear all data while a phone runs", async () => {
    const h = await runningStore();
    const dialog = await opened(h);
    const clear = within(dialog).getByRole("button", { name: STORAGE_WORDS.clear });
    expect(clear).toHaveProperty("disabled", true);
    expect(clear.getAttribute("title")).toBe("Stop the phone first.");
    const why = dialog.querySelector("[data-storage-busy]");
    expect(why?.textContent).toBe(STORAGE_WORDS.busy);
    // a note in the muted words, never at the buttons' strength between them
    expect(why).toHaveClass("text-muted-foreground");
  });
});
