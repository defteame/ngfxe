// SPDX-License-Identifier: MPL-2.0
// Where the desktop app keeps its data: the folder said; a portable copy's choice written through the shell for its
// next start; an installed copy offered no choice.

import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import type { DataHome } from "../../core/env";
import { DataHomeDialog } from "./DataHomeDialog";

const beside: DataHome = {
  place: "beside",
  folder: "D:\\ngfxe\\data",
  portable: true,
  keep: "beside",
  next: "beside",
  why: null,
};

afterEach(() => {
  delete (globalThis as Record<string, unknown>).__TAURI_INTERNALS__;
});

describe("where the desktop app keeps its data", () => {
  it("a portable copy: its folder beside the program, and the user's folders chosen for the next start", async () => {
    const asked: [string, unknown][] = [];
    (globalThis as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: (command: string, args: unknown) => {
        asked.push([command, args]);
        return Promise.resolve({ ...beside, next: "user" });
      },
    };
    let changed: DataHome | null = null;
    const dialog = (home: DataHome) => (
      <DataHomeDialog
        open={true}
        onClose={() => undefined}
        home={home}
        onChanged={(h) => {
          changed = h;
        }}
      />
    );
    const { rerender } = render(dialog(beside));
    expect(document.querySelector("[data-data-note]")).toHaveTextContent(
      "Takes effect at the next start; data kept now doesn't move.",
    );
    expect(screen.getByText("Portable: kept beside the program.")).toBeInTheDocument();
    expect(screen.getByText("D:\\ngfxe\\data")).toBeInTheDocument();
    const save = screen.getByRole("button", { name: "Apply" });
    expect(save).toBeDisabled();
    await userEvent.click(screen.getByRole("radio", { name: "User folders" }));
    expect(save).toBeEnabled();
    await userEvent.click(save);
    // the shell's IPC is loaded on first use (a chunk of its own): its answer comes once that has loaded
    await waitFor(() => {
      expect(changed).toEqual({ ...beside, next: "user" });
    });
    expect(asked).toEqual([["data_home_keep", { keep: "user" }]]);
    // Storage… hands the shell's answer back: the change said
    rerender(dialog({ ...beside, next: "user" }));
    expect(document.querySelector("[data-data-note]")).toHaveTextContent(
      "Changed: takes effect at the next start; data kept now doesn't move.",
    );
  });

  it("an installed copy: its user folders, no choice", () => {
    render(
      <DataHomeDialog
        open={true}
        onClose={() => undefined}
        home={{
          ...beside,
          place: "user",
          folder: "C:\\Users\\u\\AppData\\Local\\ngfxe",
          portable: false,
          keep: null,
          next: null,
        }}
        onChanged={() => undefined}
      />,
    );
    expect(screen.getByText(/in your user folders/)).toBeInTheDocument();
    expect(screen.queryByRole("radio")).toBeNull();
    expect(screen.queryByRole("button", { name: "Apply" })).toBeNull();
  });

  it("a portable copy that could not write its folder: said, with why in a person's words", () => {
    render(
      <DataHomeDialog
        open={true}
        onClose={() => undefined}
        home={{ ...beside, place: "unwritable", why: "C:\\Program Files\\ngfxe\\data: Access is denied." }}
        onChanged={() => undefined}
      />,
    );
    expect(screen.getByText("Kept in your user folders: the program's folder isn't writable.")).toBeInTheDocument();
  });
});
