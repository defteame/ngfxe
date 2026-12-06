// SPDX-License-Identifier: MPL-2.0
// *Settings › Storage…* on the demo core: what is kept, by kind, with sizes, the size used theirs, never the browser's
// wrong count; *Remove leftovers…* and *Clear all data…*, each asked first; *Clear all data* refused while a phone
// runs.

import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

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

describe("Storage…", () => {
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
    expect(within(dialog).getByText(STORAGE_WORDS.browser)).toBeTruthy();
    expect(row(dialog, "images")?.textContent).toMatch(/^Flash images.*MB$/);
    expect(row(dialog, "downloads")?.textContent).toBe("Unfinished downloads6.1 MB");
    expect(row(dialog, "dsp")?.textContent).toBe("DSP translation cache8.4 MB");
    expect(row(dialog, "sounds")?.textContent).toBe("Built-in sounds1.0 MB");
    expect(row(dialog, "offline")?.textContent).toBe("Offline files30.8 MB");
    // the size used is what the rows add up to: the browser's count (nearly 4 GiB here) neither shown nor named
    const used = Number(dialog.querySelector<HTMLElement>("[data-storage-used]")?.dataset.storageUsed);
    const rows = [...dialog.querySelectorAll<HTMLElement>("[data-storage-row]")];
    expect(rows.map((r) => r.dataset.storageRow)).not.toContain("wrong");
    expect(used).toBe(rows.reduce((a, r) => a + Number(r.getAttribute("title")?.replace(/\D/g, "") ?? Number.NaN), 0));
    expect(used).toBeLessThan(200_000_000);
    expect(within(dialog).queryByText(/count/i)).toBeNull();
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
    await userEvent.click(within(ask).getByRole("button", { name: STORAGE_WORDS.remove }));
    await screen.findByText(STORAGE_WORDS.noLeftovers);
    expect(row(dialog, "downloads")).toBeNull();

    await userEvent.click(within(dialog).getByRole("button", { name: STORAGE_WORDS.clear }));
    const clear = await screen.findByRole("alertdialog", { name: STORAGE_WORDS.askClear });
    expect(within(clear).getByText(STORAGE_WORDS.askClearBrowser)).toBeTruthy();
    await userEvent.click(within(clear).getByRole("button", { name: STORAGE_WORDS.clearYes }));
    await act(async () => {
      await new Promise((ok) => setTimeout(ok, 50));
    });
    expect(row(dialog, "images")).toBeNull();
    expect(h.store.getState().library?.phones ?? []).toEqual([]);
  });

  it("refuses Clear all data while a phone runs", async () => {
    const h = await runningStore();
    const dialog = await opened(h);
    const clear = within(dialog).getByRole("button", { name: STORAGE_WORDS.clear });
    expect(clear).toHaveProperty("disabled", true);
    expect(clear.getAttribute("title")).toBe("Stop the phone first.");
    expect(dialog.querySelector("[data-storage-busy]")?.textContent).toBe(STORAGE_WORDS.busy);
  });
});
