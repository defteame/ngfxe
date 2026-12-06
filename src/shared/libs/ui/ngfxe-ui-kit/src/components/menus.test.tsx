// SPDX-License-Identifier: MPL-2.0
// Menu titles under a mouse and a finger: a mouse opens a menu on press, a finger on a tap alone (never on touch,
// after moving past the slop, or when the browser took it for a scroll); a menu bar's title pressed while a menu fades
// out opens and keeps its menu. The menu spec: a chosen row's tick at its end, no shortcut under a finger, a line
// before every labelled block, a menu as wide as its widest row within its floor and cap, a two-line row; the action
// sheet on a phone and a tablet; a closing dropdown's focus back on its title, not after a press outside nor from a
// dialog its row opened.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { afterEach, describe, expect, it } from "vitest";

import { LayoutProvider } from "../layout";
import type { Placed } from "../registry";
import { SLOP_PX } from "../tap";
import { MenuBlocks, MenubarBlocks } from "./commands";
import { Dialog, DialogContent, DialogTitle } from "./dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuShortcut,
  DropdownMenuTrigger,
  MenuItemText,
} from "./dropdown-menu";
import { Menu, MenuCheckboxItem, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from "./menu";
import { Sheet, SheetContent, SheetTitle } from "./sheet";
import {
  Menubar,
  MenubarContent,
  MenubarItem,
  MenubarMenu,
  MenubarRadioGroup,
  MenubarRadioItem,
  MenubarShortcut,
  MenubarTrigger,
} from "./menubar";

afterEach(cleanup);

const finger = (x: number, y: number) => ({ pointerId: 7, pointerType: "touch", button: 0, clientX: x, clientY: y });
const mouse = { pointerId: 1, pointerType: "mouse", button: 0, clientX: 5, clientY: 5 };

function dropdown() {
  render(
    <DropdownMenu modal={false}>
      <DropdownMenuTrigger>More</DropdownMenuTrigger>
      <DropdownMenuContent>
        <DropdownMenuItem>Rename</DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>,
  );
  return screen.getByRole("button", { name: "More" });
}

function menubar() {
  render(
    <Menubar>
      <MenubarMenu>
        <MenubarTrigger>Phone</MenubarTrigger>
        <MenubarContent>
          <MenubarItem>Power</MenubarItem>
        </MenubarContent>
      </MenubarMenu>
      <MenubarMenu>
        <MenubarTrigger>View</MenubarTrigger>
        <MenubarContent>
          <MenubarItem>Theme</MenubarItem>
        </MenubarContent>
      </MenubarMenu>
    </Menubar>,
  );
  return {
    phone: screen.getByRole("menuitem", { name: "Phone" }),
    view: screen.getByRole("menuitem", { name: "View" }),
  };
}

const open = () => document.querySelectorAll('[role="menu"]').length;

/** A finger's tap on `el`: down, up where it went down, the click the browser sends. */
function tap(el: Element) {
  fireEvent.pointerDown(el, finger(10, 10));
  fireEvent.pointerUp(el, finger(11, 10));
  fireEvent.click(el, { detail: 1 });
}

describe("a dropdown menu's title", () => {
  it("opens at the mouse's press, as a desktop's menus do", () => {
    const t = dropdown();
    fireEvent.pointerDown(t, mouse);
    expect(open()).toBe(1);
    expect(t.getAttribute("aria-expanded")).toBe("true");
  });

  it("opens at a finger's tap, not at its touch, and closes at the next", () => {
    const t = dropdown();
    fireEvent.pointerDown(t, finger(10, 10));
    expect(open()).toBe(0);
    fireEvent.pointerUp(t, finger(10, 10));
    fireEvent.click(t, { detail: 1 });
    expect(open()).toBe(1);
    act(() => {
      tap(t);
    });
    expect(open()).toBe(0);
  });

  it("opens nothing for a finger that scrolled: moved past the slop, or taken by the browser", () => {
    const t = dropdown();
    fireEvent.pointerDown(t, finger(10, 10));
    fireEvent.pointerMove(t, finger(10, 10 + SLOP_PX + 1));
    fireEvent.pointerUp(t, finger(10, 10 + SLOP_PX + 1));
    fireEvent.click(t, { detail: 1 });
    expect(open()).toBe(0);
    fireEvent.pointerDown(t, finger(10, 10));
    fireEvent.pointerCancel(t, finger(10, 30));
    fireEvent.click(t, { detail: 1 });
    expect(open()).toBe(0);
  });

  it("opens from the keyboard as Radix has it", () => {
    const t = dropdown();
    fireEvent.keyDown(t, { key: "Enter" });
    expect(open()).toBe(1);
  });
});

describe("a menu bar's title", () => {
  it("opens at the mouse's press, and the mouse entering another title opens that one", () => {
    const { phone, view } = menubar();
    fireEvent.pointerDown(phone, mouse);
    expect(open()).toBe(1);
    expect(screen.getByRole("menuitem", { name: "Power" })).toBeTruthy();
    fireEvent.pointerEnter(view, mouse);
    expect(screen.getByRole("menuitem", { name: "Theme" })).toBeTruthy();
  });

  it("opens at a finger's tap alone; a finger touching another title while one is open opens nothing then", () => {
    const { phone, view } = menubar();
    fireEvent.pointerDown(phone, finger(10, 10));
    expect(open()).toBe(0);
    fireEvent.pointerUp(phone, finger(10, 10));
    fireEvent.click(phone, { detail: 1 });
    expect(screen.getByRole("menuitem", { name: "Power" })).toBeTruthy();
    // a finger landing on View (as it sets off to scroll): Phone's menu as it was
    fireEvent.pointerEnter(view, finger(40, 10));
    fireEvent.pointerDown(view, finger(40, 10));
    expect(screen.queryByRole("menuitem", { name: "Theme" })).toBeNull();
    // its tap: View's menu
    fireEvent.pointerUp(view, finger(40, 10));
    fireEvent.click(view, { detail: 1 });
    expect(screen.getByRole("menuitem", { name: "Theme" })).toBeTruthy();
    // a tap on the open menu's title closes it
    act(() => {
      tap(view);
    });
    expect(open()).toBe(0);
  });

  it("closes at a tap on the open menu's title, where the touch outside the menu closed it first", async () => {
    const { phone } = menubar();
    act(() => {
      tap(phone);
    });
    expect(open()).toBe(1);
    // the open menu's layer listens for a touch outside it from the next task on: the title's touch closes the menu
    await act(async () => {
      await new Promise((ok) => setTimeout(ok, 10));
    });
    act(() => {
      fireEvent.pointerDown(phone, finger(10, 10));
    });
    expect(open()).toBe(0);
    // and its tap does not open it again
    act(() => {
      fireEvent.pointerUp(phone, finger(10, 10));
      fireEvent.click(phone, { detail: 1 });
    });
    expect(open()).toBe(0);
  });

  it("opens nothing for a finger that scrolled", () => {
    const { phone } = menubar();
    fireEvent.pointerDown(phone, finger(10, 10));
    fireEvent.pointerCancel(phone, finger(10, 10));
    fireEvent.click(phone, { detail: 1 });
    expect(open()).toBe(0);
  });
});

describe("a menu bar's menu on its way out", () => {
  /** The menus' fades as the kit's sheet draws them (Radix's presence keeps a menu mounted while its exit runs): an
   *  animation of their own for each state, which never ends here. */
  function fading() {
    const style = document.createElement("style");
    style.textContent =
      '[data-slot="menubar-content"][data-state="open"] { animation-name: enter; animation-duration: 1s } [data-slot="menubar-content"][data-state="closed"] { animation-name: exit; animation-duration: 1s }';
    document.head.append(style);
    return () => {
      style.remove();
    };
  }
  const layer = (state: "open" | "closed") =>
    document.querySelectorAll(`[data-slot="menubar-content"][data-state="${state}"]`).length;
  const settle = () =>
    act(async () => {
      await new Promise((ok) => setTimeout(ok, 10));
    });
  const escape = () => {
    act(() => {
      fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
    });
  };

  it("leaves a press on a title to that title: the menu it opens stays open, its own again or another", async () => {
    const unstyle = fading();
    try {
      const { phone, view } = menubar();
      fireEvent.pointerDown(phone, mouse);
      await settle();
      escape();
      // still on its way out, its layer listening
      expect(layer("closed")).toBe(1);
      act(() => {
        fireEvent.pointerDown(phone, mouse);
      });
      await settle();
      expect(phone.getAttribute("aria-expanded")).toBe("true");
      expect(layer("open")).toBe(1);
      escape();
      expect(layer("closed")).toBe(1);
      act(() => {
        fireEvent.pointerDown(view, mouse);
      });
      await settle();
      expect(view.getAttribute("aria-expanded")).toBe("true");
      expect(screen.getByRole("menuitem", { name: "Theme" })).toBeTruthy();
      // the open menu's own title pressed still closes it
      act(() => {
        fireEvent.pointerDown(view, mouse);
      });
      expect(view.getAttribute("aria-expanded")).toBe("false");
    } finally {
      unstyle();
    }
  });
});

describe("a menu bar's menu opened again just after one closed", () => {
  it("keeps it: the closed menu's late focus (a caller's, sending the keyboard elsewhere) gives way to it", async () => {
    render(
      <div>
        <Menubar>
          <MenubarMenu>
            <MenubarTrigger>Phone</MenubarTrigger>
            <MenubarContent
              onCloseAutoFocus={(e) => {
                e.preventDefault();
                screen.getByRole("button", { name: "stage" }).focus();
              }}
            >
              <MenubarItem>Power</MenubarItem>
            </MenubarContent>
          </MenubarMenu>
        </Menubar>
        <button type="button">stage</button>
      </div>,
    );
    const phone = screen.getByRole("menuitem", { name: "Phone" });
    fireEvent.pointerDown(phone, mouse);
    await act(async () => {
      await new Promise((ok) => setTimeout(ok, 10));
    });
    // closed, its focus at its close not yet run (Radix's runs a task later; a loaded machine's, later still), and
    // Phone pressed again meanwhile
    act(() => {
      fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
    });
    expect(open()).toBe(0);
    act(() => {
      fireEvent.pointerDown(phone, mouse);
    });
    await act(async () => {
      await new Promise((ok) => setTimeout(ok, 10));
    });
    expect(phone.getAttribute("aria-expanded")).toBe("true");
    expect(screen.getByRole("menuitem", { name: "Power" })).toBeTruthy();
    expect(document.activeElement?.textContent).not.toBe("stage");
    // closed for good, the caller's focus runs
    act(() => {
      fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
    });
    await act(async () => {
      await new Promise((ok) => setTimeout(ok, 10));
    });
    expect(document.activeElement?.textContent).toBe("stage");
  });
});

describe("a dropdown menu opened just after a dialog closed", () => {
  it("keeps it: the dialog's late focus (a caller's, sending the keyboard to its opener) gives way to it", async () => {
    function Page() {
      const [open, setOpen] = useState(true);
      return (
        <div>
          <button type="button">opener</button>
          <Dialog open={open} onOpenChange={setOpen}>
            <DialogContent
              aria-describedby={undefined}
              onCloseAutoFocus={(e) => {
                e.preventDefault();
                screen.getByRole("button", { name: "opener" }).focus();
              }}
            >
              <DialogTitle>Privacy</DialogTitle>
            </DialogContent>
          </Dialog>
          <DropdownMenu modal={false}>
            <DropdownMenuTrigger>More</DropdownMenuTrigger>
            <DropdownMenuContent>
              <DropdownMenuItem>Configure</DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
      );
    }
    render(<Page />);
    await act(async () => {
      await new Promise((ok) => setTimeout(ok, 10));
    });
    act(() => {
      fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
    });
    expect(screen.queryByRole("dialog")).toBeNull();
    // its focus at its close not yet run (a task later; on a loaded machine, later still): More pressed meanwhile
    act(() => {
      fireEvent.pointerDown(screen.getByRole("button", { name: "More" }), mouse);
    });
    await act(async () => {
      await new Promise((ok) => setTimeout(ok, 10));
    });
    expect(screen.getByRole("menuitem", { name: "Configure" })).toBeTruthy();
    expect(document.activeElement?.textContent).not.toBe("opener");
  });

  it("leaves a menu in a dialog its own focus back: the dialog opened before it, not since", async () => {
    render(
      <Dialog open={true}>
        <DialogContent aria-describedby={undefined}>
          <DialogTitle>Configure</DialogTitle>
          <DropdownMenu modal={false}>
            <DropdownMenuTrigger>Look</DropdownMenuTrigger>
            <DropdownMenuContent>
              <DropdownMenuItem>Photo</DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        </DialogContent>
      </Dialog>,
    );
    const look = screen.getByRole("button", { name: "Look" });
    fireEvent.pointerDown(look, mouse);
    await act(async () => {
      await new Promise((ok) => setTimeout(ok, 10));
    });
    expect(screen.getByRole("menuitem", { name: "Photo" })).toBeTruthy();
    act(() => {
      fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
    });
    await act(async () => {
      await new Promise((ok) => setTimeout(ok, 10));
    });
    expect(screen.queryByRole("menuitem", { name: "Photo" })).toBeNull();
    expect(document.activeElement).toBe(look);
  });
});

describe("a press outside an open menu", () => {
  /** A menu and, beside it, a button (a phone's key) that counts what reaches it. */
  function besideMenu(kind: "dropdown" | "menu" | "menubar") {
    const seen: string[] = [];
    render(
      <div>
        {kind === "dropdown" ? (
          <DropdownMenu>
            <DropdownMenuTrigger>More</DropdownMenuTrigger>
            <DropdownMenuContent>
              <DropdownMenuItem>Rename</DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        ) : kind === "menu" ? (
          <LayoutProvider layout={{ pointer: { fine: true, coarse: false, hover: true }, viewport: "large" }}>
            <Menu>
              <MenuTrigger>
                <button type="button">More</button>
              </MenuTrigger>
              <MenuContent title="More">
                <MenuItem>Rename</MenuItem>
              </MenuContent>
            </Menu>
          </LayoutProvider>
        ) : (
          <Menubar>
            <MenubarMenu>
              <MenubarTrigger>Phone</MenubarTrigger>
              <MenubarContent>
                <MenubarItem>Power</MenubarItem>
              </MenubarContent>
            </MenubarMenu>
          </Menubar>
        )}
        <button
          type="button"
          onPointerDown={() => seen.push("pointerdown")}
          onPointerUp={() => seen.push("pointerup")}
          onClick={() => seen.push("click")}
        >
          5
        </button>
      </div>,
    );
    return { seen, key: screen.getByRole("button", { name: "5" }) };
  }

  /** The menu's layer listens from the next task on. */
  const settle = () =>
    act(async () => {
      await new Promise((ok) => setTimeout(ok, 10));
    });

  for (const kind of ["dropdown", "menubar"] as const) {
    for (const by of ["mouse", "finger"] as const) {
      it(`closes a ${kind}'s menu and reaches nothing under it (${by})`, async () => {
        const { seen, key } = besideMenu(kind);
        const title =
          kind === "dropdown"
            ? screen.getByRole("button", { name: "More" })
            : screen.getByRole("menuitem", { name: "Phone" });
        if (by === "mouse") fireEvent.pointerDown(title, mouse);
        else tap(title);
        expect(open()).toBe(1);
        await settle();
        const p = by === "mouse" ? mouse : finger(60, 60);
        act(() => {
          fireEvent.pointerDown(key, p);
          fireEvent.pointerUp(key, p);
          fireEvent.click(key, { detail: 1 });
        });
        expect(open()).toBe(0);
        expect(seen).toEqual([]);
        // the next press is the key's own again
        await settle();
        fireEvent.pointerDown(key, p);
        fireEvent.click(key, { detail: 1 });
        expect(seen).toEqual(["pointerdown", "click"]);
      });
    }
  }

  it("closes a menu's dropdown (the kit's Menu under a pointer) and reaches nothing under it", async () => {
    const { seen, key } = besideMenu("menu");
    fireEvent.pointerDown(screen.getByRole("button", { name: "More" }), mouse);
    expect(open()).toBe(1);
    await settle();
    act(() => {
      fireEvent.pointerDown(key, mouse);
      fireEvent.pointerUp(key, mouse);
      fireEvent.click(key, { detail: 1 });
    });
    expect(open()).toBe(0);
    expect(seen).toEqual([]);
  });

  // a menu is not modal: the page stays as it is to assistive technology, its controls not hidden while focusable
  for (const [kind, words] of [
    ["dropdown", "a dropdown menu"],
    ["menu", "a Menu's dropdown"],
  ] as const) {
    it(`hides nothing of the page while ${words} is open`, () => {
      const { key } = besideMenu(kind);
      fireEvent.pointerDown(screen.getByRole("button", { name: "More" }), mouse);
      expect(open()).toBe(1);
      expect(key.closest("[aria-hidden]")).toBeNull();
    });
  }
});

describe("a closing menu's row", () => {
  it("keeps the keyboard where it is as the pointer leaves it: what its command opened keeps it", () => {
    render(
      <DropdownMenu open>
        <DropdownMenuTrigger>More</DropdownMenuTrigger>
        <DropdownMenuContent>
          <DropdownMenuItem>Rename</DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>,
    );
    const menu = screen.getByRole("menu");
    const row = screen.getByRole("menuitem", { name: "Rename" });
    const leave = { pointerType: "mouse" };
    // open: the pointer leaving a row gives the menu the keyboard, as Radix has it
    act(() => {
      row.focus();
    });
    fireEvent.pointerLeave(row, leave);
    expect(document.activeElement).toBe(menu);
    // closing (fading out): the keyboard stays where the row's command put it
    act(() => {
      row.focus();
    });
    menu.setAttribute("data-state", "closed");
    fireEvent.pointerLeave(row, leave);
    expect(document.activeElement).toBe(row);
  });
});

describe("the one menu spec", () => {
  /** A dropdown open on its own, its rows `children`. */
  function openDropdown(children: ReactNode) {
    render(
      <DropdownMenu open modal={false}>
        <DropdownMenuTrigger>More</DropdownMenuTrigger>
        <DropdownMenuContent>{children}</DropdownMenuContent>
      </DropdownMenu>,
    );
  }

  it("marks a chosen row with a tick at its end, in a dropdown and in a menu bar's menu: no dot before it, its room kept on the others", () => {
    openDropdown(
      <DropdownMenuRadioGroup value="dark">
        <DropdownMenuRadioItem value="dark">Dark</DropdownMenuRadioItem>
        <DropdownMenuRadioItem value="light">Light</DropdownMenuRadioItem>
      </DropdownMenuRadioGroup>,
    );
    const dark = screen.getByRole("menuitemradio", { name: "Dark" });
    const light = screen.getByRole("menuitemradio", { name: "Light" });
    expect(dark.lastElementChild?.querySelector("svg.lucide-check")).not.toBeNull();
    expect(dark.querySelector("svg.lucide-circle")).toBeNull();
    // the others keep the tick's room, unseen, so shortcuts line up
    const room = light.lastElementChild;
    expect(room?.getAttribute("data-state")).toBe("unchecked");
    expect(room?.className).toMatch(/data-\[state=unchecked\]:invisible/);
    expect(dark.className).not.toMatch(/\bpl-8\b/);
    cleanup();
    render(
      <Menubar defaultValue="view">
        <MenubarMenu value="view">
          <MenubarTrigger>View</MenubarTrigger>
          <MenubarContent>
            <MenubarRadioGroup value="fit">
              <MenubarRadioItem value="fit">
                Fit<MenubarShortcut>Ctrl+0</MenubarShortcut>
              </MenubarRadioItem>
            </MenubarRadioGroup>
          </MenubarContent>
        </MenubarMenu>
      </Menubar>,
    );
    const fit = screen.getByRole("menuitemradio", { name: /Fit/ });
    // the tick after the shortcut, the row's last
    expect(fit.lastElementChild?.querySelector("svg.lucide-check")).not.toBeNull();
    expect(fit.lastElementChild?.previousElementSibling?.getAttribute("data-slot")).toBe("menubar-shortcut");
  });

  it("mutes a shortcut in every row, a destructive one's too, and takes it away under a finger", () => {
    openDropdown(
      <DropdownMenuItem variant="destructive">
        Delete<DropdownMenuShortcut>Del</DropdownMenuShortcut>
      </DropdownMenuItem>,
    );
    const key = screen.getByText("Del");
    expect(key.className).toMatch(/\btext-muted-foreground\b/);
    expect(key.className).toMatch(/\bpointer-coarse:hidden\b/);
    expect(key.className).not.toMatch(/faint/);
  });

  it("starts every labelled block with a line, a joined one too; a joined block with no label goes on", () => {
    const run = () => undefined;
    const blocks = [
      { id: "power", menu: "Emulator", kind: "actions", joined: false, items: [{ id: "pause", words: "Pause", run }] },
      {
        id: "speed",
        menu: "Emulator",
        kind: "choice",
        label: "Emulation speed",
        joined: true,
        items: [{ id: "real", words: "Realtime", on: true, run }],
      },
      { id: "more", menu: "Emulator", kind: "actions", joined: true, items: [{ id: "turbo", words: "Turbo", run }] },
    ] as unknown as readonly Placed[];
    render(
      <Menubar defaultValue="emu">
        <MenubarMenu value="emu">
          <MenubarTrigger>Emulator</MenubarTrigger>
          <MenubarContent>
            <MenubarBlocks blocks={blocks} />
          </MenubarContent>
        </MenubarMenu>
      </Menubar>,
    );
    const menu = screen.getByRole("menu");
    const kinds = [...menu.children].map((e) => e.getAttribute("role"));
    // Pause, the line, the speed's group (its label and its row), Turbo straight on
    expect(kinds).toEqual(["menuitem", "separator", "group", "menuitem"]);
    cleanup();
    render(
      <LayoutProvider layout={{ pointer: { fine: true, coarse: false, hover: true }, viewport: "large" }}>
        <Menu open>
          <MenuTrigger>
            <button type="button">More</button>
          </MenuTrigger>
          <MenuContent title="Emulator">
            <MenuBlocks blocks={blocks} />
          </MenuContent>
        </Menu>
      </LayoutProvider>,
    );
    expect(screen.getAllByRole("separator")).toHaveLength(1);
  });

  it("is as wide as its widest row, between a floor and a cap of 20rem or the room beside its trigger", () => {
    openDropdown(<DropdownMenuItem>Duplicate phone instance…</DropdownMenuItem>);
    const content = document.querySelector('[data-slot="dropdown-menu-content"]');
    expect(content?.className).toMatch(/\bw-max\b/);
    expect(content?.className).toMatch(/\bmin-w-48\b/);
    expect(content?.className).toContain("max-w-[min(20rem,var(--radix-dropdown-menu-content-available-width))]");
    expect(content?.className).not.toMatch(/\bw-(?:44|56|60)\b/);
  });

  it("draws a row of two lines: its title on one line, its note wrapping under it, its icon on the title's line", () => {
    openDropdown(
      <DropdownMenuItem disabled>
        <svg data-icon="" />
        <MenuItemText title="Delete look" note="A skin keeps one look" />
      </DropdownMenuItem>,
    );
    const row = screen.getByRole("menuitem");
    const note = row.querySelector('[data-slot="menu-item-note"]');
    expect(note?.textContent).toBe("A skin keeps one look");
    expect(note?.className).not.toMatch(/nowrap|truncate/);
    expect(note?.previousElementSibling?.className).toMatch(/\bwhitespace-nowrap\b/);
    expect(row.className).toContain("has-[[data-slot=menu-item-note]]:items-start");
  });

  for (const [form, layout] of [
    ["a dropdown", { pointer: { fine: true, coarse: false, hover: true }, viewport: "large" }],
    ["an action sheet", { pointer: { fine: false, coarse: true, hover: false }, viewport: "phone" }],
  ] as const) {
    it(`names a tick of two lines by its title, its note its description, and marks it as asked (${form})`, async () => {
      render(
        <LayoutProvider layout={layout}>
          <Menu open>
            <MenuTrigger>
              <button type="button">Settings</button>
            </MenuTrigger>
            <MenuContent title="Settings">
              <MenuCheckboxItem
                checked={false}
                onSelect={() => undefined}
                note="Nothing about you is sent."
                data-setting="updates"
              >
                Update check
              </MenuCheckboxItem>
            </MenuContent>
          </Menu>
        </LayoutProvider>,
      );
      const tick = await screen.findByRole("menuitemcheckbox", { name: "Update check" });
      expect(document.getElementById(tick.getAttribute("aria-describedby") ?? "")?.textContent).toBe(
        "Nothing about you is sent.",
      );
      expect(tick.getAttribute("data-setting")).toBe("updates");
      expect(tick.querySelector('[data-slot="menu-item-note"]')?.className).not.toMatch(/nowrap|truncate/);
    });
  }

  for (const [form, layout] of [
    ["a dropdown", { pointer: { fine: true, coarse: false, hover: true }, viewport: "large" }],
    ["an action sheet", { pointer: { fine: false, coarse: true, hover: false }, viewport: "phone" }],
  ] as const) {
    it(`passes what a wrapper gives its trigger on to the trigger's child (a tooltip's) (${form})`, () => {
      render(
        <LayoutProvider layout={layout}>
          <Menu>
            <MenuTrigger data-wrapped="">
              <button type="button">Settings</button>
            </MenuTrigger>
            <MenuContent title="Settings" sideOffset={14}>
              <MenuItem>Skins…</MenuItem>
            </MenuContent>
          </Menu>
        </LayoutProvider>,
      );
      expect(screen.getByRole("button", { name: "Settings" }).getAttribute("data-wrapped")).toBe("");
    });
  }

  const resize = (width: number, height: number) => {
    (
      window as unknown as { happyDOM: { setViewport: (v: { width: number; height: number }) => void } }
    ).happyDOM.setViewport({ width, height });
  };
  afterEach(() => {
    resize(1024, 768);
  });

  for (const [shell, layout] of [
    ["a phone", { pointer: { fine: false, coarse: true, hover: false }, viewport: "phone" }],
    ["a tablet held upright", { pointer: { fine: false, coarse: true, hover: false }, viewport: "large" }],
  ] as const) {
    it(`is an action sheet on ${shell}: its title over a line, its groups apart, a row's line from the row above`, async () => {
      resize(820, 1180);
      render(
        <LayoutProvider layout={layout}>
          <Menu open>
            <MenuTrigger>
              <button type="button">More</button>
            </MenuTrigger>
            <MenuContent title="Demo phone">
              <MenuItem>Configure…</MenuItem>
              <MenuItem>Rename…</MenuItem>
              <MenuSeparator />
              <MenuItem variant="destructive">Delete…</MenuItem>
            </MenuContent>
          </Menu>
        </LayoutProvider>,
      );
      await waitFor(() => {
        expect(document.querySelector('[data-slot="menu-sheet"]')).not.toBeNull();
      });
      expect(document.querySelector('[data-slot="dropdown-menu-content"]')).toBeNull();
      expect(screen.getByText("Demo phone").className).toMatch(/\bborder-b\b/);
      expect(document.querySelector('[data-slot="menu-sheet-separator"]')).not.toBeNull();
      const rows = document.querySelectorAll('[data-slot="menu-sheet-item"]');
      expect(rows).toHaveLength(3);
      for (const row of rows) expect(row.className).toContain("[[data-slot=menu-sheet-item]+&]:hairline-t");
      expect(document.querySelector('[data-slot="menu-sheet-cancel"]')?.className).toMatch(/\bhover:overlay-hover\b/);
      // a window too short for every row: the rows scroll under their edge fades, Cancel keeps its height
      expect(document.querySelector('[data-slot="menu-sheet-cancel"]')?.className).toMatch(/\bshrink-0\b/);
      expect(screen.getByRole("menu", { name: "Demo phone" }).className).toMatch(/\bscroll-fade\b/);
    });
  }

  it("opens beside its trigger where asked (a row's menu in a tall list), to slide whole into the window", async () => {
    render(
      <LayoutProvider layout={{ pointer: { fine: true, coarse: false, hover: true }, viewport: "large" }}>
        <Menu open>
          <MenuTrigger>
            <button type="button">More</button>
          </MenuTrigger>
          <MenuContent title="Grey" side="right" align="start">
            <MenuItem>Rename…</MenuItem>
          </MenuContent>
        </Menu>
      </LayoutProvider>,
    );
    await waitFor(() => {
      expect(document.querySelector('[data-slot="dropdown-menu-content"]')).not.toBeNull();
    });
    expect(document.querySelector('[data-slot="dropdown-menu-content"]')?.getAttribute("data-side")).toBe("right");
  });

  it("anchors at its trigger under a finger on a large window, its rows a finger's target", async () => {
    resize(1440, 900);
    render(
      <LayoutProvider layout={{ pointer: { fine: false, coarse: true, hover: false }, viewport: "large" }}>
        <Menu open>
          <MenuTrigger>
            <button type="button">More</button>
          </MenuTrigger>
          <MenuContent title="Demo phone">
            <MenuItem>Configure…</MenuItem>
          </MenuContent>
        </Menu>
      </LayoutProvider>,
    );
    await waitFor(() => {
      expect(document.querySelector('[data-slot="dropdown-menu-content"]')).not.toBeNull();
    });
    expect(document.querySelector('[data-slot="menu-sheet"]')).toBeNull();
    expect(screen.getByRole("menuitem", { name: "Configure…" }).className).toMatch(/\bpointer-coarse:min-h-finger\b/);
  });
});

describe("an action sheet's keys", () => {
  it("moves the focus among its items by the arrows, Home and End, round from either end", async () => {
    render(
      <LayoutProvider layout={{ pointer: { fine: false, coarse: true, hover: false }, viewport: "phone" }}>
        <Menu open>
          <MenuTrigger>
            <button type="button">More</button>
          </MenuTrigger>
          <MenuContent title="Snapshot">
            <MenuItem onSelect={() => undefined}>Rename…</MenuItem>
            <MenuItem onSelect={() => undefined} disabled>
              Duplicate
            </MenuItem>
            <MenuItem onSelect={() => undefined}>Export</MenuItem>
            <MenuItem onSelect={() => undefined}>Delete…</MenuItem>
          </MenuContent>
        </Menu>
      </LayoutProvider>,
    );
    await waitFor(() => {
      expect(document.querySelector('[data-slot="menu-sheet"]')).not.toBeNull();
    });
    const item = (name: string) => screen.getByRole("menuitem", { name });
    const list = screen.getByRole("menu", { name: "Snapshot" });
    act(() => {
      item("Rename…").focus();
    });
    fireEvent.keyDown(list, { key: "ArrowDown" });
    // the greyed item passed over
    expect(document.activeElement).toBe(item("Export"));
    fireEvent.keyDown(list, { key: "End" });
    expect(document.activeElement).toBe(item("Delete…"));
    fireEvent.keyDown(list, { key: "ArrowDown" });
    expect(document.activeElement).toBe(item("Rename…"));
    fireEvent.keyDown(list, { key: "ArrowUp" });
    expect(document.activeElement).toBe(item("Delete…"));
    fireEvent.keyDown(list, { key: "Home" });
    expect(document.activeElement).toBe(item("Rename…"));
  });
});

describe("an action sheet opened inside a sheet or a dialog", () => {
  const FINGER = { pointer: { fine: false, coarse: true, hover: false }, viewport: "phone" } as const;
  /** The window a phone turned on its side gives: wide and short, where the sheet's item lies over a Start. */
  const TURNED = { ...FINGER, orientation: "landscape" } as const;
  const resize = (width: number, height: number) => {
    (
      window as unknown as { happyDOM: { setViewport: (v: { width: number; height: number }) => void } }
    ).happyDOM.setViewport({ width, height });
  };
  afterEach(() => {
    resize(1024, 768);
  });

  /** Where a tap on `el` lands as a browser hit-tests it: on `el` where it takes pointer events, else through it on
   *  `beneath`, what lies under it on the screen (a modal surface's page-wide block is `pointer-events: none` on the
   *  page, `auto` on the surface's own layer). */
  const lands = (el: Element, beneath: Element): Element => {
    for (let e: Element | null = el; e !== null; e = e.parentElement) {
      const pe = e instanceof HTMLElement ? e.style.pointerEvents : "";
      if (pe === "none") return beneath;
      if (pe !== "") return el;
    }
    return el;
  };

  for (const [where, Outer] of [
    [
      "a sheet",
      ({ children, onOpenChange }: { children: ReactNode; onOpenChange: (open: boolean) => void }) => (
        <Sheet open onOpenChange={onOpenChange}>
          <SheetContent aria-describedby={undefined}>
            <SheetTitle>Snapshots</SheetTitle>
            {children}
          </SheetContent>
        </Sheet>
      ),
    ],
    [
      "a dialog",
      ({ children, onOpenChange }: { children: ReactNode; onOpenChange: (open: boolean) => void }) => (
        <Dialog open onOpenChange={onOpenChange}>
          <DialogContent aria-describedby={undefined}>
            <DialogTitle>Snapshots</DialogTitle>
            {children}
          </DialogContent>
        </Dialog>
      ),
    ],
  ] as const) {
    for (const [window_, layout, size] of [
      ["upright", FINGER, [390, 844]],
      ["turned (wide and short)", TURNED, [844, 390]],
    ] as const) {
      it(`is put inside ${where}, ${window_}: a tapped item runs, nothing under it does, and ${where} stays open`, async () => {
        resize(size[0], size[1]);
        const ran: string[] = [];
        const closed: boolean[] = [];
        render(
          <LayoutProvider layout={layout}>
            <Outer onOpenChange={(open) => closed.push(!open)}>
              {/* the row under the sheet's item: a snapshot's Start, which must never take a tap meant for the item */}
              <button type="button" onClick={() => ran.push("start")}>
                Start from it
              </button>
              <Menu open>
                <MenuTrigger>
                  <button type="button">More</button>
                </MenuTrigger>
                <MenuContent title="Before the update">
                  <MenuItem onSelect={() => ran.push("rename")}>Rename…</MenuItem>
                </MenuContent>
              </Menu>
            </Outer>
          </LayoutProvider>,
        );
        await waitFor(() => {
          expect(document.querySelector('[data-slot="menu-sheet"]')).not.toBeNull();
        });
        const outer = document.querySelector('[data-slot="sheet-content"], [data-slot="dialog-content"]');
        const sheet = document.querySelector('[data-slot="menu-sheet"]');
        // inside the outer surface's own element: its presses and its focus, never under its page-wide block
        expect(outer?.contains(sheet ?? null)).toBe(true);
        const item = screen.getByRole("menuitem", { name: "Rename…" });
        const target = lands(item, screen.getByText("Start from it"));
        fireEvent.pointerDown(target, { pointerType: "touch", button: 0 });
        fireEvent.pointerUp(target, { pointerType: "touch", button: 0 });
        fireEvent.click(target);
        await waitFor(() => {
          expect(ran).toEqual(["rename"]);
        });
        expect(closed).not.toContain(true);
        expect(document.querySelector('[data-slot="sheet-content"], [data-slot="dialog-content"]')).not.toBeNull();
      });
    }
  }
});

describe("a dropdown menu's focus as it closes", () => {
  const POINTER = { pointer: { fine: true, coarse: false, hover: true }, viewport: "large" } as const;
  const settle = () =>
    act(async () => {
      await new Promise((ok) => setTimeout(ok, 20));
    });

  /** A column's menu: Move earlier greys itself once the column is first, the menu closing as the row is chosen; Find
   *  puts the focus in the page's own field. */
  function ColumnMenu({ onDialog }: { onDialog?: boolean }) {
    const [first, setFirst] = useState(false);
    const [dialog, setDialog] = useState(false);
    const find = useRef<HTMLInputElement>(null);
    // a browser drops the focus to the page when the focused row goes grey (no longer focusable); the test's page does
    // not, so it is done here
    useEffect(() => {
      const a = document.activeElement;
      if (first && a instanceof HTMLElement && a.getAttribute("role") === "menuitem") a.blur();
    }, [first]);
    return (
      <LayoutProvider layout={POINTER}>
        <button type="button">Beside</button>
        <input ref={find} aria-label="Find" />
        <Menu>
          <MenuTrigger>
            {/* drawn anew as the column moves (a new element): the focus finds it all the same */}
            <button key={String(first)} type="button">
              Column
            </button>
          </MenuTrigger>
          <MenuContent title="Column">
            <MenuItem disabled={first} onSelect={() => setFirst(true)}>
              Move earlier
            </MenuItem>
            <MenuItem onSelect={() => setDialog(true)}>Rename…</MenuItem>
            <MenuItem onSelect={() => find.current?.focus()}>Find</MenuItem>
          </MenuContent>
        </Menu>
        {onDialog === true ? (
          <Dialog open={dialog} onOpenChange={setDialog}>
            <DialogContent aria-describedby={undefined}>
              <DialogTitle>Rename</DialogTitle>
              <input aria-label="Name" />
            </DialogContent>
          </Dialog>
        ) : null}
      </LayoutProvider>
    );
  }
  const title = () => document.querySelector<HTMLElement>('[aria-haspopup="menu"]');
  const openByKey = async () => {
    const t = title();
    if (t === null) throw new Error("no title");
    act(() => {
      t.focus();
    });
    fireEvent.keyDown(t, { key: "Enter" });
    await settle();
    expect(open()).toBe(1);
  };
  const choose = async (words: string) => {
    const row = screen.getByRole("menuitem", { name: words });
    act(() => {
      row.focus();
    });
    fireEvent.keyDown(row, { key: "Enter" });
    await settle();
    await settle();
  };

  it("goes back to its title after a choice by key, the chosen row greyed and the title drawn anew as it closes", async () => {
    render(<ColumnMenu />);
    await openByKey();
    await choose("Move earlier");
    expect(open()).toBe(0);
    expect(document.activeElement).toBe(title());
  });

  it("goes back to its title after a choice by the pointer", async () => {
    render(<ColumnMenu />);
    const t = title();
    if (t === null) throw new Error("no title");
    fireEvent.pointerDown(t, mouse);
    await settle();
    expect(open()).toBe(1);
    const row = screen.getByRole("menuitem", { name: "Move earlier" });
    fireEvent.pointerDown(row, mouse);
    fireEvent.pointerUp(row, mouse);
    fireEvent.click(row);
    await settle();
    expect(open()).toBe(0);
    expect(document.activeElement).toBe(title());
  });

  it("goes back to its title on Escape", async () => {
    render(<ColumnMenu />);
    await openByKey();
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    await settle();
    expect(open()).toBe(0);
    expect(document.activeElement).toBe(title());
  });

  it("stays where the person pressed after a press outside", async () => {
    render(<ColumnMenu />);
    await openByKey();
    // the whole gesture (its release and click swallowed with it)
    const beside = screen.getByRole("button", { name: "Beside", hidden: true });
    fireEvent.pointerDown(beside, mouse);
    fireEvent.pointerUp(beside, mouse);
    fireEvent.click(beside);
    await settle();
    expect(open()).toBe(0);
    expect(document.activeElement).not.toBe(title());
  });

  it("leaves the focus in a field of the page a row's choice put it in", async () => {
    render(<ColumnMenu />);
    await openByKey();
    await choose("Find");
    expect(open()).toBe(0);
    expect(document.activeElement).toBe(screen.getByRole("textbox", { name: "Find", hidden: true }));
  });

  it("leaves the keyboard in a dialog its row opened", async () => {
    render(<ColumnMenu onDialog />);
    await openByKey();
    await choose("Rename…");
    expect(document.querySelectorAll('[role="menu"]')).toHaveLength(0);
    // the dialog has the keyboard (its field), not the menu's title behind it
    expect(document.querySelector('[role="dialog"]')?.contains(document.activeElement)).toBe(true);
    expect(document.activeElement).not.toBe(title());
  });

  /** A menu whose close comes late, as on a busy page: its rows fade out (an animation the test ends itself), the menu
   *  still there meanwhile. Snapshots shows a field elsewhere on the page; Rename… opens a dialog with its field. */
  function LateMenu() {
    const [field, setField] = useState(false);
    const [dialog, setDialog] = useState(false);
    return (
      <LayoutProvider layout={POINTER}>
        <Menu>
          <MenuTrigger>
            <button type="button">Emulator</button>
          </MenuTrigger>
          <MenuContent title="Emulator">
            <MenuItem onSelect={() => setField(true)}>Snapshots</MenuItem>
            <MenuItem onSelect={() => setDialog(true)}>Rename…</MenuItem>
          </MenuContent>
        </Menu>
        {field ? <input aria-label="Snapshot name" /> : null}
        <Dialog open={dialog} onOpenChange={setDialog}>
          <DialogContent aria-describedby={undefined}>
            <DialogTitle>Rename</DialogTitle>
            <input aria-label="Name" />
          </DialogContent>
        </Dialog>
      </LayoutProvider>
    );
  }
  /** The menu's fade as a style sheet gives it (open, then closing), so it stays until its animation ends. */
  const fading = () => {
    const sheet = document.createElement("style");
    sheet.textContent =
      '[data-slot="dropdown-menu-content"][data-state="open"] { animation-name: menu-in; }' +
      '[data-slot="dropdown-menu-content"][data-state="closed"] { animation-name: menu-out; }';
    document.head.append(sheet);
    return sheet;
  };
  const menuEl = () => document.querySelector<HTMLElement>('[data-slot="dropdown-menu-content"]');
  const fadeEnds = async () => {
    const el = menuEl();
    if (el === null) throw new Error("no menu fading");
    fireEvent.animationEnd(el, { animationName: "menu-out" });
    await settle();
    await settle();
  };

  it("leaves a field the person reached as the menu faded out, the close coming late", async () => {
    const sheet = fading();
    try {
      render(<LateMenu />);
      await openByKey();
      await choose("Snapshots");
      // chosen: the menu still there, fading out; the field the row showed reached at once
      expect(menuEl()?.dataset.state).toBe("closed");
      const field = screen.getByRole("textbox", { name: "Snapshot name", hidden: true });
      fireEvent.pointerDown(field, mouse);
      act(() => {
        field.focus();
      });
      await fadeEnds();
      expect(menuEl()).toBeNull();
      expect(document.activeElement).toBe(field);
    } finally {
      sheet.remove();
    }
  });

  it("leaves the keyboard in a dialog its row opened, the close coming late", async () => {
    const sheet = fading();
    try {
      render(<LateMenu />);
      await openByKey();
      await choose("Rename…");
      await waitFor(() => {
        expect(document.querySelector('[role="dialog"]')?.contains(document.activeElement)).toBe(true);
      });
      expect(menuEl()?.dataset.state).toBe("closed");
      await fadeEnds();
      expect(menuEl()).toBeNull();
      expect(document.querySelector('[role="dialog"]')?.contains(document.activeElement)).toBe(true);
      expect(document.activeElement).not.toBe(title());
    } finally {
      sheet.remove();
    }
  });

  it("goes back to its title once the late close ends, where nothing took the focus meanwhile", async () => {
    const sheet = fading();
    try {
      render(<LateMenu />);
      await openByKey();
      fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
      await settle();
      expect(menuEl()?.dataset.state).toBe("closed");
      await fadeEnds();
      expect(menuEl()).toBeNull();
      expect(document.activeElement).toBe(title());
    } finally {
      sheet.remove();
    }
  });

  it("shows no ring on its title given the focus back after a pointer's choice (a key brings it back)", () => {
    const sheet = readFileSync(join(import.meta.dirname, "..", "styles.css"), "utf8").replace(/\s+/g, " ");
    expect(sheet).toContain(
      ':root[data-input="pointer"] [aria-haspopup="menu"]:focus-visible { outline-style: none; }',
    );
  });
});
