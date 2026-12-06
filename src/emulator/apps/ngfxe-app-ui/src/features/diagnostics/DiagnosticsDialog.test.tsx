// SPDX-License-Identifier: MPL-2.0
// Diagnostics and the environment's badge: the environment's name outside prod and *Overrides* when one applies; every
// flag with its value and where it came from; *Reset overrides* forgetting this browser's.

import type { EnvFile } from "@ngfxe/core";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { readStored, resolveFlags, setPage } from "../../core/flags";
import { ngMock, renderIn, started } from "../../test/harness";
import { DiagnosticsDialog } from "./DiagnosticsDialog";
import { EnvBadge } from "../chrome/EnvBadge";

const env = (name: string, overrides: "any" | "listed"): EnvFile => ({
  schema: "ngfxe.env/1",
  env: name,
  public: false,
  overrides,
});

describe("Diagnostics", () => {
  afterEach(() => {
    setPage(null, resolveFlags("", null, null));
    localStorage.clear();
  });

  it("badges the environment outside prod, and the overrides", () => {
    setPage(env("dev", "any"), resolveFlags("", env("dev", "any"), null));
    const { unmount } = render(<EnvBadge />);
    expect(screen.getByText("DEV")).toBeTruthy();
    expect(screen.queryByText("Overrides")).toBeNull();
    unmount();
    setPage(env("prod", "listed"), resolveFlags("", env("prod", "listed"), null));
    const none = render(<EnvBadge />);
    expect(none.container.textContent).toBe("");
    none.unmount();
    setPage(env("prod", "listed"), resolveFlags("?xlat=off", env("prod", "listed"), null));
    render(<EnvBadge />);
    expect(screen.getByText("Overrides")).toBeTruthy();
  });

  it("lists every flag with its value and its source, and forgets this browser's overrides", async () => {
    localStorage.setItem("ngfxe.flags", JSON.stringify({ "dsp.xlat_maker": "rounds" }));
    const dev = env("dev", "any");
    setPage(dev, resolveFlags("?xlat=off", dev, readStored()));
    const h = await started(undefined, ngMock());
    renderIn(h, <DiagnosticsDialog />);
    act(() => {
      h.store.getState().openDialog("diagnostics");
    });
    const dialog = await screen.findByRole("dialog", { name: "Diagnostics" });
    // its text takes the keyboard as it opens: a stray Enter resets nothing
    await waitFor(() => {
      expect(document.activeElement).toBe(dialog.querySelector("[data-diagnostics-text]"));
    });
    const row = (key: string) => {
      const r = dialog.querySelector(`[data-flag="${key}"]`);
      if (!(r instanceof HTMLElement)) throw new Error(`no row for ${key}`);
      return r;
    };
    expect(within(row("dsp.xlat")).getByText("off")).toBeTruthy();
    expect(row("dsp.xlat").dataset.source).toBe("address");
    expect(row("dsp.xlat_maker").dataset.source).toBe("browser");
    expect(row("images.premade").dataset.source).toBe("default");
    expect(within(dialog).getByText("dev")).toBeTruthy();
    await userEvent.setup().click(within(dialog).getByRole("button", { name: "Reset overrides" }));
    expect(readStored()).toBeNull();
    // an ungated site: no line of an access code, nothing to forget
    expect(dialog.querySelector("[data-diagnostics-code]")).toBeNull();
  });

  it("says a page was opened with an access code, never the code, and forgets it", async () => {
    const gated: EnvFile = {
      ...env("dev", "any"),
      gate: { cookie: "__Secure-ngfxe_code_dev", domain: "ngfxe.com", days: 90 },
    };
    setPage(gated, resolveFlags("", gated, null));
    const set: string[] = [];
    const jar = Object.getOwnPropertyDescriptor(Document.prototype, "cookie");
    Object.defineProperty(document, "cookie", {
      configurable: true,
      get: () => "theme=dark; __Secure-ngfxe_code_dev=AAAAAAAAAAAAAAAAAAAAAA",
      set: (v: string) => set.push(v),
    });
    try {
      const h = await started(undefined, ngMock());
      renderIn(h, <DiagnosticsDialog />);
      act(() => {
        h.store.getState().openDialog("diagnostics");
      });
      const dialog = await screen.findByRole("dialog", { name: "Diagnostics" });
      expect(within(dialog).getByText("Opened with an access code")).toBeTruthy();
      expect(dialog.textContent).not.toContain("AAAAAAAAAAAAAAAAAAAAAA");
      await userEvent.setup().click(within(dialog).getByRole("button", { name: "Forget code" }));
      expect(set).toEqual(["__Secure-ngfxe_code_dev=; Domain=ngfxe.com; Path=/; Max-Age=0; Secure; SameSite=Lax"]);
    } finally {
      if (jar) Object.defineProperty(document, "cookie", jar);
      Reflect.deleteProperty(document, "cookie");
    }
  });
});
