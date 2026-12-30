// SPDX-License-Identifier: MPL-2.0
// Phone content on the demo core: beside a running phone and over Home, choosing, saving, previews, and *Export
// all content…*.

import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type * as Preview from "@ngfxe/preview";
import { beforeAll, describe, expect, it, vi } from "vitest";

import { App } from "../../app/App";
import { createMockCore, type MockOptions } from "../../core/mock";
import { DAMAGED } from "../../core/mockFiles";
import type { Core, CoreEventName, FolderHeld } from "../../core/types";
import { CONTENT_UNREAD } from "../../model/files/words";
import { runningPhone } from "../../test/app";
import { renderIn, started, type Harness } from "../../test/harness";
import { loadFilesSection } from ".";

// the section's code loaded before the first test, on the host's time: a loaded host takes longer over it than a test
// waits for what it opens
beforeAll(async () => {
  await loadFilesSection();
});

const region = () => screen.getByRole("region", { name: "Phone content" });

/** How often a file's row was drawn. */
const drawn = vi.hoisted(() => ({ rows: 0 }));
vi.mock("@ngfxe/preview", async (original) => {
  const all = await original<typeof Preview>();
  const rowFacts: typeof all.rowFacts = (...a) => {
    drawn.rows += 1;
    return all.rowFacts(...a);
  };
  return { ...all, rowFacts };
});

/** The running phone's section open; `change` changes the core before the phone starts. */
async function section(
  mock: MockOptions = {},
  change?: (core: Core) => void,
): Promise<{ h: Harness; user: ReturnType<typeof userEvent.setup> }> {
  const core = createMockCore({ tickMs: 20, ...mock });
  change?.(core);
  const h = await runningPhone("phone:everyday", { mock: { tickMs: 20, ...mock }, core });
  act(() => {
    h.store.getState().setMenu(true, "files");
  });
  return { h, user: userEvent.setup() };
}

/** Home with a stopped phone's menu used. */
async function fromHome(item: string, mock: MockOptions = {}) {
  const h = await started({ tickMs: 20, ...mock });
  renderIn(h, <App />);
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "Actions for Everyday phone" }));
  await user.click(await screen.findByRole("menuitem", { name: item }));
  return { h, user };
}

type User = ReturnType<typeof userEvent.setup>;

const open = async (user: User, kind: RegExp) => {
  await user.click(await screen.findByRole("button", { name: kind }));
};
const back = async (user: User) => {
  await user.click(screen.getByRole("button", { name: /^Back to / }));
};
const SHOWN = "Show pre-built content";
/** An item of the list's *Sort and filter*, chosen. */
const view = async (user: User, item: string | RegExp) => {
  await user.click(await screen.findByRole("button", { name: "Sort and filter" }));
  await user.click(
    await screen.findByRole(item === SHOWN || item === "Received" ? "menuitemcheckbox" : "menuitemradio", {
      name: item,
    }),
  );
};
/** The files' names as they are listed. */
const listed = () =>
  within(screen.getByRole("list", { name: "Files" }))
    .getAllByRole("listitem")
    .map((x) => x.getAttribute("aria-label"));
/** The running phone takes files, as the app's hosts do: what it is given to install. */
const takes = (h: Harness) => {
  const install = vi.fn<NonNullable<Harness["core"]["install"]>>();
  h.core.install = install;
  act(() => {
    h.store.setState({ content: { ...h.store.getState().content, available: true } });
  });
  return install;
};

describe("Phone content beside a running phone", () => {
  it("opens on the kinds the phone holds, when they were read under Refresh, and Export all content… at its head", async () => {
    await section();
    const kinds = within(await within(region()).findByRole("group", { name: "Kinds" }));
    await waitFor(() => {
      expect(kinds.getAllByRole("button").map((b) => b.textContent.replace(/\d.*$/, ""))).toEqual([
        "Photos and videos",
        "Pictures",
        "Sounds",
        "Apps and games",
        "Themes",
        "Contacts",
        "Messages",
        "Calendar",
        "Calls",
        "All files",
      ]);
    });
    await waitFor(() => {
      expect(within(region()).getByRole("button", { name: "Refresh" })).toHaveAttribute(
        "aria-description",
        expect.stringMatching(/^Last read \d\d:\d\d:\d\d$/),
      );
    });
    expect(within(region()).queryByText(/kept|read/i)).toBeNull();
    expect(within(region()).getByRole("button", { name: "Export all content…" })).toBeInTheDocument();
  });

  it("chooses files and saves them as one download, its bar saying how many and how much", async () => {
    const { h, user } = await section();
    await open(user, /^Photos and videos/);
    await user.click(await screen.findByRole("checkbox", { name: "Choose Image001.jpg" }));
    await user.click(screen.getByRole("checkbox", { name: "Choose Image002.jpg" }));
    expect(screen.getByText("2 chosen ·")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Save 2 files" }));
    await waitFor(() => {
      expect(h.deps.saved.map((d) => d.name)).toEqual([expect.stringMatching(/\.zip$/)]);
    });
    // ticked, and offered again
    expect(await screen.findByRole("button", { name: "Save again: Image001.jpg" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Clear the choice" }));
    expect(screen.queryByText(/chosen/)).toBeNull();
  });

  it("saves all that is shown: the kind, less what its filters and its search leave out", async () => {
    const { h, user } = await section();
    const saved = vi.spyOn(h.core, "saveFiles");
    await open(user, /^Sounds/);
    expect(await screen.findByText(/^8 files · /)).toBeInTheDocument();
    await view(user, SHOWN);
    expect(screen.getByText(/^1 file · /)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Save all" }));
    expect(saved).toHaveBeenCalledOnce();
    expect(saved.mock.calls[0]?.[1]).toHaveLength(1);
    await back(user);
    await open(user, /^Photos and videos/);
    await view(user, "Received");
    expect(listed()).toHaveLength(3);
    expect(screen.getByText(/^3 files · /)).toBeInTheDocument();
    await view(user, "Received");
    await user.type(screen.getByRole("searchbox", { name: "Find a file" }), "image01");
    const found = listed();
    expect(found.every((n) => n?.startsWith("Image01"))).toBe(true);
    await user.click(screen.getByRole("button", { name: "Save all" }));
    expect(saved.mock.lastCall?.[1]).toHaveLength(found.length);
  });

  it("goes through the phone's own folders under All files", async () => {
    const { user } = await section();
    await open(user, /^All files/);
    await user.click(await screen.findByRole("button", { name: /^Gallery/ }));
    await user.click(await screen.findByRole("button", { name: /^Received files/ }));
    expect(await screen.findByRole("heading", { name: "Received files" })).toBeInTheDocument();
    expect(screen.getByRole("listitem", { name: "Meeting notes.txt" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Back to Gallery" }));
    expect(await screen.findByRole("heading", { name: "Gallery" })).toBeInTheDocument();
  });

  it("is drawn as its files change, and not with every report of the phone", async () => {
    const { h, user } = await section();
    await open(user, /^Pictures/);
    await screen.findByRole("list", { name: "Files" });
    const time = () => h.store.getState().pulse.guest_ms;
    const [rows, at] = [drawn.rows, time()];
    expect(rows).toBeGreaterThan(0);
    // ten reports and more
    await waitFor(() => {
      expect(time()).toBeGreaterThan(at + 250);
    });
    expect(drawn.rows).toBe(rows);
  });

  it("is one stop for Tab: the arrows move, Space chooses, Ctrl+A chooses all", async () => {
    const { user } = await section();
    await open(user, /^Pictures/);
    const list = await screen.findByRole("list", { name: "Files" });
    const rows = [...list.querySelectorAll<HTMLElement>("[data-row]")];
    expect(rows.filter((r) => r.tabIndex === 0)).toHaveLength(1);
    act(() => rows[0]?.focus());
    await user.keyboard("{ArrowDown}");
    expect(rows[1]).toHaveFocus();
    await user.keyboard(" ");
    expect(screen.getByText("1 chosen ·")).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).toBeNull();
    await user.keyboard("{Control>}a{/Control}");
    expect(screen.getByText(`${String(rows.length)} chosen ·`)).toBeInTheDocument();
  });

  it("shows a file with no preview by its facts and Save, and goes on to the next", async () => {
    const { h, user } = await section();
    await open(user, /^Sounds/);
    await user.click(await screen.findByRole("button", { name: /^Attraction\.mid/ }));
    const dialog = within(await screen.findByRole("dialog", { name: "Attraction.mid" }));
    expect(dialog.getByText("MIDI tone")).toBeInTheDocument();
    expect(dialog.getByText("Gallery › Tones")).toBeInTheDocument();
    await user.click(dialog.getByRole("button", { name: "Save" }));
    await waitFor(() => {
      expect(h.deps.saved.map((d) => d.name)).toEqual(["Attraction.mid"]);
    });
    await user.click(dialog.getByRole("button", { name: "Next file" }));
    expect(await screen.findByRole("dialog", { name: "Brook.mid" })).toBeInTheDocument();
  });

  it("shows hex with the developer's lines alone", async () => {
    const { h, user } = await section();
    await open(user, /^Sounds/);
    await user.click(await screen.findByRole("button", { name: /^Brook\.mid/ }));
    expect(screen.queryByRole("button", { name: "Show as hex" })).toBeNull();
    act(() => {
      h.store.getState().setDevDetails(true);
    });
    await user.click(await screen.findByRole("button", { name: "Show as hex" }));
    await waitFor(() => {
      expect(document.querySelector("[data-file-hex]")).toHaveTextContent(/^0000 00 00/);
    });
  });

  it("says what a save waits for while the phone writes, and stops it", async () => {
    const { h, user } = await section({ phoneFiles: "writing" });
    await open(user, /^Photos and videos/);
    const row = within(await screen.findByRole("listitem", { name: "Image013.jpg" }));
    expect(row.getByText("Being written")).toBeInTheDocument();
    await user.click(row.getByRole("button", { name: "Save: Image013.jpg" }));
    expect(await screen.findByText("Image013.jpg is being written. It is saved at the next keep.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(screen.queryByText(/is being written/)).toBeNull();
    });
    expect(h.deps.saved).toEqual([]);
  });

  it("has no filter of what came with the phone where that is not known, and its export says so", async () => {
    const { user } = await section({ phoneFiles: "unknown" });
    await screen.findByRole("button", { name: /^Pictures ?\d/ });
    expect(screen.queryByRole("switch")).toBeNull();
    await open(user, /^Pictures/);
    await user.click(await screen.findByRole("button", { name: "Sort and filter" }));
    expect(await screen.findByRole("menuitemradio", { name: "Size" })).toBeInTheDocument();
    expect(screen.queryByRole("menuitemcheckbox")).toBeNull();
    await user.keyboard("{Escape}");
    await back(user);
    await user.click(screen.getByRole("button", { name: "Export all content…" }));
    expect(await screen.findByText("Pre-built files can't be told apart on this phone.")).toBeInTheDocument();
  });

  it("says why the files could not be read, and tries again", async () => {
    const { h, user } = await section({ phoneFiles: "failed" });
    const again = vi.spyOn(h.core, "refreshFiles");
    expect(await screen.findByText("Its file system could not be found in its memory.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(again).toHaveBeenCalledWith("");
  });

  it("is open in the core only while it is shown", async () => {
    const { h } = await section();
    await screen.findByRole("group", { name: "Kinds" });
    const closed = vi.spyOn(h.core, "closeFiles");
    act(() => {
      h.store.getState().setMenu(true, "status");
    });
    expect(closed).toHaveBeenCalledWith("");
  });

  it("is there of a phone whose files cannot be read, and says so", async () => {
    const h = await runningPhone("phone:extra-keys", { mock: { tickMs: 20, queue: true } });
    act(() => {
      h.store.getState().setMenu(true, "files");
    });
    expect(h.store.getState().menu.section).toBe("files");
    expect(screen.getByText(CONTENT_UNREAD)).toBeInTheDocument();
    // what goes into it is among its Actions, as on every phone
    act(() => {
      h.store.getState().setMenu(true, "actions");
    });
    expect(screen.getByRole("region", { name: "Install" })).toBeInTheDocument();
  });
});

describe("Phone content of a stopped phone", () => {
  it("open in a window over Home, as the phone was last kept", async () => {
    const { h, user } = await fromHome("Phone content…");
    const dialog = within(await screen.findByRole("dialog", { name: "Content of Everyday phone" }));
    await dialog.findByRole("button", { name: /^Photos and videos ?\d/ });
    expect(dialog.getByRole("button", { name: "Refresh" })).toHaveAttribute(
      "aria-description",
      expect.stringMatching(/^Last kept \d+ [A-Z][a-z]{2} /),
    );
    // files go in over the running phone's cable: it has no button, and says so once
    expect(dialog.queryByRole("button", { name: "Add files…" })).toBeNull();
    await user.click(dialog.getByRole("button", { name: /^All files/ }));
    expect(await dialog.findByText("Files can be added while the phone runs.")).toBeInTheDocument();
    await user.click(dialog.getByRole("button", { name: "Back to Phone content" }));
    await user.click(dialog.getByRole("button", { name: /^Photos and videos/ }));
    expect(await dialog.findByText("May be cut short")).toBeInTheDocument();
    await user.click(dialog.getByRole("button", { name: "Close" }));
    await waitFor(() => {
      expect(h.store.getState().phoneFiles).toEqual({});
    });
  });

  it("closes at the second Escape in a search that holds words: the first clears them", async () => {
    const { h, user } = await fromHome("Phone content…");
    const dialog = within(await screen.findByRole("dialog", { name: "Content of Everyday phone" }));
    await user.click(await dialog.findByRole("button", { name: /^All files/ }));
    const search = await dialog.findByRole("searchbox", { name: "Find a file" });
    await user.type(search, "chess");
    await user.keyboard("{Escape}");
    expect(search).toHaveValue("");
    expect(search).toHaveFocus();
    expect(h.store.getState().phoneFiles).not.toEqual({});
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
  });

  it("are offered nowhere where the host reads none", async () => {
    const h = await started({ tickMs: 20, phoneFiles: "off" });
    renderIn(h, <App />);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Actions for Everyday phone" }));
    await screen.findByRole("menuitem", { name: "Snapshots…" });
    expect(screen.queryByRole("menuitem", { name: "Phone content…" })).toBeNull();
    expect(screen.queryByRole("menuitem", { name: "Export all content…" })).toBeNull();
  });
});

it("each place opens at its top, and the one gone back to stands as it was left", async () => {
  const { user } = await section();
  const scroller = region().querySelector<HTMLElement>("[data-menu-scroll]");
  if (scroller === null) throw new Error("nothing scrolls the section");
  const to = (top: number) => {
    scroller.scrollTop = top;
    scroller.dispatchEvent(new Event("scroll"));
  };
  await screen.findByRole("button", { name: /^Photos and videos ?\d/ });
  to(120);
  await open(user, /^Photos and videos/);
  expect(scroller.scrollTop).toBe(0);
  to(400);
  await user.click(await screen.findByRole("button", { name: "Back to Phone content" }));
  expect(scroller.scrollTop).toBe(120);
  await open(user, /^Photos and videos/);
  expect(scroller.scrollTop).toBe(0);
});

it("each place opened has the keyboard on its first row, and the one gone back to on the row one came from", async () => {
  const { user } = await section();
  const kind = await screen.findByRole("button", { name: /^Photos and videos ?\d/ });
  kind.focus();
  await user.keyboard("{Enter}");
  const list = await screen.findByRole("list", { name: "Files" });
  expect(list.querySelector("[data-row]")).toHaveFocus();
  await user.click(screen.getByRole("button", { name: "Back to Phone content" }));
  expect(screen.getByRole("button", { name: /^Photos and videos/ })).toHaveFocus();
  // a folder's folder, and up by a way back that stays: the keyboard stays on it
  screen.getByRole("button", { name: /^All files/ }).focus();
  await user.keyboard("{Enter}");
  await user.click(await screen.findByRole("button", { name: /^Gallery/ }));
  await screen.findByRole("heading", { name: "Gallery" });
  expect(document.querySelector("[data-files] [data-row]")).toHaveFocus();
  const up = screen.getByRole("button", { name: /^Back to / });
  await user.click(up);
  expect(up).toHaveFocus();
  await user.click(up);
  expect(screen.getByRole("button", { name: /^All files/ })).toHaveFocus();
  // a list with no row yet: the way back
  screen.getByRole("button", { name: /^Contacts/ }).focus();
  await user.keyboard("{Enter}");
  await waitFor(() => {
    expect(region()).toContainElement(document.activeElement as HTMLElement);
  });
  expect(document.activeElement).not.toHaveAttribute("data-section-body");
});

describe("Show pre-built content", () => {
  const filter = () => screen.getByRole("switch", { name: SHOWN });
  const kind = (name: string) => screen.getByRole("button", { name: new RegExp(`^${name}`) }).textContent;

  it("is one choice for the kinds' figures, the lists and the folders, and on again as the browser opens", async () => {
    const { h, user } = await section();
    await screen.findByRole("button", { name: /^Sounds ?8/ });
    const all = kind("All files");
    expect(filter()).toBeChecked();
    await user.click(filter());
    expect(kind("Sounds")).toMatch(/^Sounds1 · /);
    expect(kind("Themes")).toBe("ThemesNone");
    expect(kind("All files")).not.toBe(all);
    await open(user, /^Sounds/);
    expect(listed()).toHaveLength(1);
    await back(user);
    await open(user, /^All files/);
    await user.click(await screen.findByRole("button", { name: /^Gallery/ }));
    await user.click(await screen.findByRole("button", { name: /^Recordings/ }));
    expect(within(screen.getByRole("list", { name: "Files" })).queryByText("Pre-built")).toBeNull();
    act(() => {
      h.store.getState().setMenu(true, "status");
    });
    act(() => {
      h.store.getState().setMenu(true, "files");
      h.store.getState().goFiles("", { at: "kinds" });
    });
    await screen.findByRole("button", { name: /^Sounds ?8/ });
    expect(filter()).toBeChecked();
    expect(kind("All files")).toBe(all);
  });

  it("leaves a list that has nothing else with the way to show it", async () => {
    const { user } = await section();
    await screen.findByRole("button", { name: /^Themes ?\d/ });
    await user.click(filter());
    await open(user, /^Themes/);
    expect(await screen.findByText("Only pre-built content is here.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Save all" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Show it" }));
    expect(listed().length).toBeGreaterThan(0);
  });

  it("ends the choice of the files it hides, and keeps that of the others", async () => {
    const { user } = await section();
    await open(user, /^Sounds/);
    await user.click(await screen.findByRole("checkbox", { name: "Select all" }));
    expect(screen.getByText("8 chosen ·")).toBeInTheDocument();
    await view(user, SHOWN);
    expect(screen.getByText("1 chosen ·")).toBeInTheDocument();
    await view(user, SHOWN);
    expect(screen.getByText("1 chosen ·")).toBeInTheDocument();
  });

  it("is not what an export takes: that has its own switch, on", async () => {
    const { user } = await section();
    await screen.findByRole("button", { name: /^Sounds ?8/ });
    await user.click(filter());
    await user.click(screen.getByRole("button", { name: "Export all content…" }));
    expect(await screen.findByRole("switch", { name: "Include pre-built content" })).toBeChecked();
  });
});

describe("the search and the order of a list of files", () => {
  const search = () => screen.getByRole("searchbox", { name: "Find a file" });

  it("finds through everything below the place, each result with its folder, and says where there is none", async () => {
    const { user } = await section();
    await open(user, /^All files/);
    await user.type(search(), "notes meeting");
    expect(listed()).toEqual(["Meeting notes.txt"]);
    expect(screen.getByRole("listitem", { name: "Meeting notes.txt" })).toHaveTextContent("Gallery › Received files");
    await user.clear(search());
    await user.type(search(), "no such file");
    expect(screen.getByText("Nothing found.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Save all" })).toBeNull();
    await user.click(screen.getAllByRole("button", { name: "Clear the search" }).at(-1) ?? document.body);
    expect(search()).toHaveValue("");
    expect(await screen.findByRole("button", { name: /^Gallery/ })).toBeInTheDocument();
  });

  it("ends the choice of what a search leaves out, and Select all takes what it found", async () => {
    const { user } = await section();
    await open(user, /^Photos and videos/);
    await user.click(await screen.findByRole("checkbox", { name: "Choose Image001.jpg" }));
    await user.click(screen.getByRole("checkbox", { name: "Choose Image010.jpg" }));
    await user.type(search(), "e01");
    expect(screen.getByText("1 chosen ·")).toBeInTheDocument();
    const found = listed();
    expect(found).toContain("Image010.jpg");
    expect(found.length).toBeGreaterThan(1);
    await user.click(screen.getByRole("checkbox", { name: "Select all" }));
    await user.clear(search());
    expect(listed().length).toBeGreaterThan(found.length);
    expect(screen.getByText(`${String(found.length)} chosen ·`)).toBeInTheDocument();
  });

  it("goes as it is chosen, round where it is chosen again, through every list, and back to the list's own", async () => {
    const { h, user } = await section();
    await open(user, /^Photos and videos/);
    await screen.findByRole("list", { name: "Files" });
    const own = listed();
    await view(user, "Name");
    const byName = listed();
    expect(byName.indexOf("Image001.jpg")).toBeLessThan(byName.indexOf("Image002.jpg"));
    await view(user, /^Name/);
    expect(listed().indexOf("Image001.jpg")).toBeGreaterThan(listed().indexOf("Image002.jpg"));
    expect(screen.getByRole("button", { name: "Sort and filter" })).toHaveAttribute("aria-description", "Name: z to a");
    // a preview's arrows go as the list does
    const [first = "", second = ""] = listed();
    await user.click(screen.getByRole("button", { name: new RegExp(`^${first?.replaceAll(".", "\\.")}`) }));
    await user.click(await screen.findByRole("button", { name: "Next file" }));
    expect(await screen.findByRole("dialog", { name: second ?? "" })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    await back(user);
    await open(user, /^Sounds/);
    await screen.findByRole("list", { name: "Files" });
    expect(screen.getByRole("button", { name: "Sort and filter" })).toHaveAttribute("aria-description", "Name: z to a");
    await back(user);
    await open(user, /^Photos and videos/);
    await view(user, "Default");
    expect(listed()).toEqual(own);
    // nothing of it is kept
    await view(user, "Size");
    act(() => {
      h.store.getState().setMenu(true, "status");
    });
    act(() => {
      h.store.getState().setMenu(true, "files");
    });
    await waitFor(() => {
      expect(listed()).toEqual(own);
    });
    expect(JSON.stringify(Object.entries(localStorage))).not.toContain('"size"');
  });

  it("offers Kind where files of every kind stand together", async () => {
    const { user } = await section();
    const offered = async () => {
      await user.click(await screen.findByRole("button", { name: "Sort and filter" }));
      const items = (await screen.findAllByRole("menuitemradio")).map((x) => x.textContent);
      await user.keyboard("{Escape}");
      return items;
    };
    await open(user, /^Photos and videos/);
    expect(await offered()).toEqual(["Default", "Name", "Date", "Size"]);
    await back(user);
    await open(user, /^All files/);
    expect(await offered()).toEqual(["Default", "Name", "Date", "Size", "Kind"]);
  });
});

describe("Delete…", () => {
  it("stands in the rows it can delete, asks first, and leaves the keyboard on the next row", async () => {
    const { h, user } = await section();
    vi.spyOn(h.core, "deleteFiles").mockResolvedValue({ files: 1 });
    await open(user, /^Photos and videos/);
    await screen.findByRole("list", { name: "Files" });
    const [, second = "", third = ""] = listed();
    await user.click(screen.getByRole("button", { name: `Delete…: ${second ?? ""}` }));
    await user.click(
      within(await screen.findByRole("alertdialog", { name: `Delete ${second ?? ""} from the phone?` })).getByRole(
        "button",
        { name: "Delete" },
      ),
    );
    await waitFor(() => {
      expect(screen.queryByRole("listitem", { name: second ?? "" })).toBeNull();
    });
    await waitFor(() => {
      expect(
        within(screen.getByRole("listitem", { name: third ?? "" }))
          .getAllByRole("button")
          .find((b) => b.hasAttribute("data-row")),
      ).toHaveFocus();
    });
  });

  it("asks first, says how far it is, and takes the rows away before the listing follows", async () => {
    const { h, user } = await section();
    await open(user, /^Photos and videos/);
    await user.click(await screen.findByRole("checkbox", { name: "Choose Image001.jpg" }));
    await user.click(screen.getByRole("checkbox", { name: "Choose Image002.jpg" }));
    let done: () => void = () => undefined;
    const asked = vi.spyOn(h.core, "deleteFiles").mockImplementation(
      () =>
        new Promise((ok) => {
          done = () => {
            ok({ files: 2 });
          };
        }),
    );
    await user.click(screen.getByRole("button", { name: "Delete…" }));
    const ask = within(
      await screen.findByRole("alertdialog", { name: "Delete Image002.jpg and Image001.jpg from the phone?" }),
    );
    expect(ask.getByText(/^Snapshots taken before keep them, and they can still be recovered/)).toBeInTheDocument();
    await user.click(ask.getByRole("button", { name: "Cancel" }));
    expect(asked).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Delete…" }));
    await user.click(await screen.findByRole("button", { name: "Delete" }));
    expect(asked.mock.calls[0]?.[0].map((f) => f.name)).toEqual(["Image002.jpg", "Image001.jpg"]);
    expect(await screen.findByText("Deleting 1 of 2 files")).toBeInTheDocument();
    act(() => {
      done();
    });
    await waitFor(() => {
      expect(screen.queryByRole("checkbox", { name: "Choose Image001.jpg" })).toBeNull();
    });
    expect(h.store.getState().phoneFiles[""]?.view?.files.some((f) => f.name === "Image001.jpg")).toBe(true);
    expect(screen.getByRole("checkbox", { name: "Choose Image003.jpg" })).not.toBeChecked();
  });

  it("ends the choice as it is confirmed, whatever became of the files", async () => {
    const { h, user } = await section();
    await open(user, /^Photos and videos/);
    const box = (name: string) => screen.findByRole("checkbox", { name: `Choose ${name}` });
    await user.click(await box("Image001.jpg"));
    await user.click(await box("Image002.jpg"));
    vi.spyOn(h.core, "deleteFiles").mockResolvedValue({ files: 0, error: "The phone didn't answer. It may be busy." });
    await user.click(screen.getByRole("button", { name: "Delete…" }));
    await user.click(await screen.findByRole("button", { name: "Delete" }));
    await waitFor(() => {
      expect(h.store.getState().phoneFiles[""]?.busy).toBeNull();
    });
    expect(await box("Image001.jpg")).not.toBeChecked();
    expect(await box("Image002.jpg")).not.toBeChecked();
    expect(screen.queryByText(/chosen/)).toBeNull();
  });

  it("chooses no file that comes in the place of a chosen one, its name and number the same", async () => {
    const { h, user } = await section();
    await open(user, /^Photos and videos/);
    const box = () => screen.findByRole("checkbox", { name: "Choose Image001.jpg" });
    await user.click(await box());
    expect(await box()).toBeChecked();
    act(() => {
      const all = h.store.getState().phoneFiles;
      const now = all[""];
      if (!now?.view) throw new Error("no listing");
      const files = now.view.files.map((f) => (f.name === "Image001.jpg" ? { ...f, crc: f.crc + 1 } : f));
      h.store.setState({ phoneFiles: { ...all, "": { ...now, view: { ...now.view, files } } } });
    });
    expect(await box()).not.toBeChecked();
  });

  it("remembers nothing of it once the listing has the files no more", async () => {
    const { h, user } = await section();
    await open(user, /^Photos and videos/);
    await user.click(await screen.findByRole("checkbox", { name: "Choose Image001.jpg" }));
    await user.click(screen.getByRole("button", { name: "Delete…" }));
    await user.click(await screen.findByRole("button", { name: "Delete" }));
    await waitFor(
      () => {
        const now = h.store.getState().phoneFiles[""];
        expect(now?.view?.files.some((f) => f.name === "Image001.jpg")).toBe(false);
        expect(now?.gone.size).toBe(0);
      },
      { timeout: 10_000 },
    );
    expect(screen.queryByRole("checkbox", { name: "Choose Image001.jpg" })).toBeNull();
  });

  it("says what is left and why, the file back in its place", async () => {
    const { h, user } = await section();
    await open(user, /^Photos and videos/);
    vi.spyOn(h.core, "deleteFiles").mockResolvedValue({
      files: 0,
      left_out: [{ name: "Image001.jpg", why: "another file is in its place now" }],
    });
    await user.click(await screen.findByRole("button", { name: /^Image001\.jpg/ }));
    const preview = within(await screen.findByRole("dialog", { name: "Image001.jpg" }));
    await user.click(preview.getByRole("button", { name: "Delete…" }));
    await user.click(await screen.findByRole("button", { name: "Delete" }));
    await waitFor(() => {
      expect(h.store.getState().filesSaid).toMatchObject({ text: "Image001.jpg was not deleted", left: true });
    });
    expect(h.store.getState().phoneFiles[""]?.gone.size).toBe(0);
  });

  it("is not there for a phone that does not run", async () => {
    const { user } = await fromHome("Phone content…");
    await open(user, /^Photos and videos/);
    await user.click(await screen.findByRole("checkbox", { name: "Choose Image001.jpg" }));
    expect(screen.queryByRole("button", { name: "Delete…" })).toBeNull();
  });
});

describe("Apps and games", () => {
  const apps = async () => within(await screen.findByRole("list", { name: "Apps" }));

  it("lists apps, a person's own first, each with its maker, its version and its size, and counts them", async () => {
    const { user } = await section();
    await user.click(await screen.findByRole("button", { name: /^Apps and games ?6 · / }));
    const list = await apps();
    expect(list.getAllByRole("listitem").map((x) => x.getAttribute("aria-label"))).toEqual([
      "Расписание пригородных поездов и автобусов с пересадками",
      "Chess Puzzle",
      "game(2).jar",
      "Converter",
      "E-mail",
      "Harbour Rapids",
    ]);
    const chess = list.getByRole("listitem", { name: "Chess Puzzle" });
    expect(chess).toHaveTextContent(/Anna's Workshop · 2\.3 · 41\.1 KB/);
    expect(screen.getByText(/^6 apps · /)).toBeInTheDocument();
    await user.type(screen.getByRole("searchbox", { name: "Find an app" }), "workshop");
    expect(list.getAllByRole("listitem")).toHaveLength(1);
    expect(screen.getByText(/^1 app · /)).toBeInTheDocument();
    // the files are in All files, as they are
    await back(user);
    await open(user, /^All files/);
    await user.type(screen.getByRole("searchbox", { name: "Find a file" }), "chess");
    expect(listed()).toEqual(["Chess.jad", "Chess.jar"]);
  });

  it("saves an app with all its files, from its row, its opened view and a choice", async () => {
    const { h, user } = await section();
    const save = vi.spyOn(h.core, "saveFiles");
    await open(user, /^Apps and games/);
    await user.click((await apps()).getByRole("button", { name: "Save: Harbour Rapids" }));
    expect(save.mock.lastCall?.[1]).toHaveLength(3);
    expect(await (await apps()).findByRole("button", { name: "Save again: Harbour Rapids" })).toBeInTheDocument();
    await user.click((await apps()).getByRole("button", { name: /^Chess Puzzle/ }));
    const view = within(await screen.findByRole("dialog", { name: "Chess Puzzle" }));
    for (const words of ["Anna's Workshop", "2.3", "Java game", "41.1 KB in 2 files", "20 Nov 2004 20:14"])
      expect(view.getByText(words)).toBeInTheDocument();
    expect(view.queryByText("Delete it in the phone's own menu.")).toBeNull();
    await user.click(view.getByRole("button", { name: "Save" }));
    expect(save.mock.lastCall?.[1]).toHaveLength(2);
    await waitFor(() => {
      expect(view.getByRole("button", { name: "Save again" })).toBeEnabled();
    });
    await user.keyboard("{Escape}");
    await user.click(screen.getByRole("checkbox", { name: "Choose Converter" }));
    await user.click(screen.getByRole("checkbox", { name: "Choose Chess Puzzle" }));
    await user.click(screen.getByRole("button", { name: "Save 2 apps" }));
    expect(save.mock.lastCall?.[1]).toHaveLength(4);
  });

  it("deletes an app whole where the phone can, says that what it saved goes too, and takes its files away", async () => {
    const { h, user } = await section();
    const asked = vi.spyOn(h.core, "deleteFiles");
    await open(user, /^Apps and games/);
    const list = await apps();
    // not the e-mail program, nor one that lies in the Gallery: Save alone
    for (const name of ["E-mail", "game(2).jar"])
      expect(list.queryByRole("button", { name: `Delete…: ${name}` })).toBeNull();
    await user.click(list.getByRole("button", { name: "Delete…: Chess Puzzle" }));
    const ask = within(await screen.findByRole("alertdialog", { name: "Delete Chess Puzzle from the phone?" }));
    expect(ask.getByText(/^What it saved goes too, scores for example\. Snapshots taken before/)).toBeInTheDocument();
    await user.click(ask.getByRole("button", { name: "Delete" }));
    expect(asked.mock.calls[0]?.[0].map((x) => [x.name, "files" in x])).toEqual([["Chess Puzzle", true]]);
    await waitFor(() => {
      expect(list.queryByRole("listitem", { name: "Chess Puzzle" })).toBeNull();
    });
    await back(user);
    expect(await screen.findByRole("button", { name: /^Apps and games ?5 · / })).toBeInTheDocument();
    await open(user, /^All files/);
    await user.type(screen.getByRole("searchbox", { name: "Find a file" }), "chess");
    expect(screen.getByText("Nothing found.")).toBeInTheDocument();
  });

  it("says where only the phone's own menu deletes its apps", async () => {
    const { user } = await section({ phoneFiles: "applist" });
    await open(user, /^Apps and games/);
    const list = await apps();
    expect(list.queryByRole("button", { name: /^Delete…/ })).toBeNull();
    await user.click(list.getByRole("button", { name: /^Chess Puzzle/ }));
    const view = within(await screen.findByRole("dialog", { name: "Chess Puzzle" }));
    expect(view.getByText("Delete it in the phone's own menu.")).toBeInTheDocument();
    expect(view.queryByRole("button", { name: "Delete…" })).toBeNull();
    // nor does that menu delete its e-mail program
    await user.keyboard("{Escape}");
    await user.click(list.getByRole("button", { name: /^E-mail/ }));
    const mail = within(await screen.findByRole("dialog", { name: "E-mail" }));
    expect(mail.queryByText("Delete it in the phone's own menu.")).toBeNull();
  });
});

describe("Add files…", () => {
  const song = new File(["x"], "Song.mid", { type: "audio/midi" });
  // the install queue beside it has one too
  const add = () => within(region()).queryByRole("button", { name: "Add files…" });
  const drop = (h: Harness) => {
    act(() => {
      h.store.getState().dropFiles({ content: [song], firmware: [], skins: [] });
    });
  };

  it("is at the kinds and at the head of each, and sends files where the phone keeps their kind, as a drop does", async () => {
    const { h, user } = await section();
    expect(add()).toBeNull();
    const install = takes(h);
    await screen.findByRole("button", { name: /^Sounds ?\d/ });
    const places = [null, /^Photos and videos/, /^Pictures/, /^Sounds/, /^Apps and games/, /^Themes/];
    for (const [i, kind] of places.entries()) {
      if (kind !== null) await open(user, kind);
      expect(add()).toBeInTheDocument();
      await user.upload(screen.getByLabelText("Files for the phone"), song);
      expect(install).toHaveBeenLastCalledWith([song], undefined);
      drop(h);
      expect(install).toHaveBeenLastCalledWith([song], undefined);
      expect(install).toHaveBeenCalledTimes(2 * (i + 1));
      if (kind !== null) await back(user);
    }
    for (const list of [/^Contacts/, /^Messages/, /^All files/]) {
      await open(user, list);
      expect(add()).toBeNull();
      await back(user);
    }
  });

  it("in a folder of the Gallery, an empty one too, sends them into it, as a drop does", async () => {
    const { h, user } = await section();
    const install = takes(h);
    await open(user, /^All files/);
    await user.click(await screen.findByRole("button", { name: /^Gallery/ }));
    await user.click(await screen.findByRole("button", { name: /^Music/ }));
    expect(await screen.findByText("No files here.")).toBeInTheDocument();
    expect(add()).toBeInTheDocument();
    await user.upload(screen.getByLabelText("Files for Gallery › Music"), song);
    expect(install).toHaveBeenLastCalledWith([song], expect.objectContaining({ folder: ["Gallery", "Music"] }));
    drop(h);
    expect(install).toHaveBeenCalledTimes(2);
    expect(install.mock.lastCall?.[1]).toMatchObject({ held: { words: "Gallery › Music" } });
  });

  it("asks with the host's own dialog where it has one, and tells it the folder a drop goes into", async () => {
    const h = await runningPhone("phone:everyday", { mock: { tickMs: 20, desktop: true } });
    const [pick, into] = [vi.fn(), vi.fn()];
    h.core.pick = pick;
    h.core.dropInto = into;
    act(() => {
      h.store.getState().setMenu(true, "files");
    });
    takes(h);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Add files…" }));
    expect(pick).toHaveBeenLastCalledWith("content", undefined);
    await open(user, /^All files/);
    await user.click(await screen.findByRole("button", { name: /^Gallery/ }));
    await user.click(await screen.findByRole("button", { name: /^Tones/ }));
    await user.click(await screen.findByRole("button", { name: "Add files…" }));
    const tones = expect.objectContaining({ folder: ["Gallery", "Tones"] }) as unknown;
    expect(pick).toHaveBeenLastCalledWith("content", tones);
    expect(into).toHaveBeenLastCalledWith(tones, false);
    await back(user);
    expect(into).toHaveBeenLastCalledWith(null, false);
  });
});

describe("Export all content…", () => {
  it("lists every kind ticked, exports what is left ticked, and says what it wrote and what it leaves out", async () => {
    const { h, user } = await fromHome("Export all content…");
    const dialog = within(await screen.findByRole("dialog", { name: "Export all content" }));
    const boxes = await dialog.findAllByRole("checkbox");
    // a phone that does not run has the files and its multimedia messages; the rest only the phone can tell
    expect(boxes.map((b) => b.getAttribute("aria-checked"))).toEqual([
      ...Array<string>(7).fill("true"),
      ...Array<string>(4).fill("false"),
    ]);
    expect(dialog.getByRole("checkbox", { name: "Contacts" })).toBeDisabled();
    expect(dialog.getByText("Start the phone to include them.")).toBeInTheDocument();
    expect(
      dialog.getByText(/^This holds other people's names and numbers\. Settings and profiles/),
    ).toBeInTheDocument();
    const asked = vi.spyOn(h.core, "exportFiles");
    await user.click(dialog.getByRole("checkbox", { name: "Apps and games" }));
    await user.click(dialog.getByRole("switch", { name: "Include pre-built content" }));
    // themes are the phone's own alone: nothing of them left to take
    expect(dialog.getByRole("checkbox", { name: "Themes" })).toBeDisabled();
    await user.click(dialog.getByRole("button", { name: "Export" }));
    expect(asked).toHaveBeenCalledWith("phone:everyday", {
      groups: ["photos", "pictures", "sounds", "other", "messages"],
      prebuilt: false,
    });
    expect(await dialog.findByText(/^Exported \d+ files · /)).toBeInTheDocument();
    expect(h.deps.saved).toHaveLength(1);
    await user.click(dialog.getAllByRole("button", { name: "Close" })[0] ?? document.body);
    expect(h.store.getState().exportOpen).toBeNull();
  });

  it("says of every kind what the list of kinds says of it, the apps too, with what came with the phone and without", async () => {
    const { h, user } = await section();
    await within(region()).findByRole("button", { name: /^Photos and videos ?\d/ });
    const KINDS = ["photos", "pictures", "sounds", "apps", "themes"];
    /** What each kind's row says after its name. */
    const said = (row: (kind: string) => Element | null | undefined) =>
      KINDS.map((k) => `${k} ${row(k)?.textContent.replace(/^[A-Z][a-z ]+(?=\d|None)/, "") ?? "is not there"}`);
    const listed = () => said((k) => region().querySelector(`[data-files-kind="${k}"]`));
    const all = listed();
    await user.click(within(region()).getByRole("switch", { name: SHOWN }));
    const own = listed();
    expect(all.at(3)).toMatch(/^apps 6 · /);
    // what a person saved in an app that came with the phone is theirs
    expect(own.at(3)).toMatch(/^apps 3 apps, 1 file · /);
    act(() => {
      h.store.getState().showExport("");
    });
    const dialog = await screen.findByRole("dialog", { name: "Export all content" });
    await within(dialog).findByRole("checkbox", { name: /^Apps and games/ });
    const exported = () =>
      said((k) => dialog.querySelector(`[data-export-kind="${k}"]`)?.closest('[data-slot="check-row"]'));
    expect(exported()).toEqual(all);
    await user.click(within(dialog).getByRole("switch", { name: "Include pre-built content" }));
    expect(exported()).toEqual(own);
  });

  it("goes on while it is closed, and opens again at how far it has come", async () => {
    const { h, user } = await fromHome("Export all content…", { saveHeld: true });
    const dialog = within(await screen.findByRole("dialog", { name: "Export all content" }));
    await waitFor(() => {
      expect(dialog.getByRole("button", { name: "Export" })).toBeEnabled();
    });
    await user.click(dialog.getByRole("button", { name: "Export" }));
    expect(await dialog.findByText(/^Saving \d+ of \d+ files$/)).toBeInTheDocument();
    act(() => {
      h.store.getState().showExport(null);
    });
    act(() => {
      h.store.getState().showExport("phone:everyday");
    });
    expect(await screen.findByText(/^Saving \d+ of \d+ files$/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Export" })).toBeEnabled();
    });
    expect(h.deps.saved).toEqual([]);
  });

  it("asks where first on a host with its own dialogs, a zip on request, and says where it went", async () => {
    const { h, user } = await fromHome("Export all content…", { desktop: true });
    const dialog = within(await screen.findByRole("dialog", { name: "Export all content" }));
    await user.click(await dialog.findByRole("checkbox", { name: "As one zip file" }));
    const asked = vi.spyOn(h.core, "exportFiles");
    await user.click(dialog.getByRole("button", { name: "Export…" }));
    expect(asked.mock.calls[0]?.[1]).toMatchObject({ zip: true, prebuilt: true });
    expect(await dialog.findByText(/^Exported /)).toBeInTheDocument();
    expect(h.deps.saved).toEqual([]);
  });
});

describe("The memory card", () => {
  const clip = new File(["y".repeat(3000)], "New clip.3gp", { type: "video/3gpp" });
  // a stopped phone's content is a window over Home
  const add = () => screen.queryByRole("button", { name: "Add files…" });
  /** A stopped phone's content over Home, with a card in. */
  const stopped = () => fromHome("Phone content…", { phoneFiles: "card" });
  const into = async (user: User, ...names: string[]) => {
    await open(user, /^All files/);
    for (const name of names) await user.click(await screen.findByRole("button", { name: new RegExp(`^${name}`) }));
  };

  it("stands beside the phone memory's folders, saying how full it is, with the phone memory's room under them", async () => {
    const { user } = await stopped();
    await open(user, /^All files/);
    const card = await screen.findByRole("button", { name: /^Memory card/ });
    expect(card.textContent).toContain("2 files");
    // the memory card's own icon, not a folder's
    expect(card.querySelector('[class*="lucide-memory-card"]')).not.toBeNull();
    expect(card.querySelector('[class*="lucide-folder"]')).toBeNull();
    // what is used in tenths, never rounded up, of the size the card is sold as
    expect(card.textContent).toContain("3.1 MB of 32 MB used");
    expect(screen.getByRole("button", { name: /^Gallery/ })).toBeInTheDocument();
    expect(screen.getByText("Phone memory: 2.2 MB free")).toBeInTheDocument();
    expect(
      screen.getByText("Files can be added to the phone's memory while it runs, and to its memory card now."),
    ).toBeInTheDocument();
  });

  it("keeps a running phone's files as last read where its memory is damaged, and says so beside them", async () => {
    const { h, user } = await fromHome("Phone content…", { phoneFiles: "damaged" });
    expect(await screen.findByText(DAMAGED)).toBeInTheDocument();
    // the foot says whose files a list has: this kind's are all the card's, the phone's own are among the rest
    await open(user, /^Music/);
    expect(await screen.findByText(/^1 file on the card · /)).toBeInTheDocument();
    await back(user);
    await open(user, /^All files/);
    expect(await screen.findByRole("button", { name: /^Gallery/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^Memory card/ })).toBeInTheDocument();
    expect(screen.getByText(/^\d+ files · /)).toBeInTheDocument();
    act(() => {
      h.store.getState().showExport("phone:everyday");
    });
    const dialog = within(await screen.findByRole("dialog", { name: "Export all content" }));
    expect((await dialog.findByRole("alert")).textContent).toBe(DAMAGED);
  });

  it("is listed beside why the phone's own memory can't be read, and an export says that it has the card's files alone", async () => {
    const { h, user } = await fromHome("Phone content…", { phoneFiles: "unread" });
    const again = vi.spyOn(h.core, "refreshFiles");
    const why = "This phone's memory can't be read.";
    expect(await screen.findByText(why)).toBeInTheDocument();
    // a press shows, however soon the answer comes, and the button can be pressed again after it
    const retry = screen.getByRole("button", { name: "Try again" });
    await user.click(retry);
    expect(again).toHaveBeenCalledTimes(1);
    expect(retry).toHaveAttribute("aria-busy", "true");
    expect(screen.getByText("Reading…")).toBeInTheDocument();
    await waitFor(() => {
      expect(retry).not.toHaveAttribute("aria-busy");
    });
    // nobody knows that there are none
    expect(screen.queryByText("None")).toBeNull();
    await open(user, /^Pictures/);
    expect(await screen.findByText(why)).toBeInTheDocument();
    expect(screen.queryByText("No pictures yet.")).toBeNull();
    await back(user);
    await open(user, /^All files/);
    const card = await screen.findByRole("button", { name: /^Memory card/ });
    expect(card.textContent).toContain("2 files");
    expect(screen.queryByRole("button", { name: /^Gallery/ })).toBeNull();
    // under the card, so that it is in sight beside a running phone on a small screen
    expect(card.compareDocumentPosition(screen.getByText(why))).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    // however long the list, its foot says whose files they are
    expect(screen.getByText(/^2 files on the card · /)).toBeInTheDocument();
    // the card's own folders are whole
    await user.click(card);
    expect(await screen.findByRole("button", { name: /^Music files/ })).toBeInTheDocument();
    expect(screen.getByText(/^2 files · /)).toBeInTheDocument();
    expect(screen.queryByText(why)).toBeNull();
    act(() => {
      h.store.getState().showExport("phone:everyday");
    });
    const dialog = within(await screen.findByRole("dialog", { name: "Export all content" }));
    expect((await dialog.findByRole("alert")).textContent).toBe(
      `Of the phone's files, only those on its memory card can be exported. ${why}`,
    );
  });

  it("says so in a kind's row of a file on it", async () => {
    const { user } = await stopped();
    await open(user, /^Photos and videos/);
    const row = await screen.findByRole("listitem", { name: "Trip.3gp" });
    // its place on a line of its own under its name, its facts under that
    const place = within(row).getByTitle("Memory card › Video clips");
    expect(place.textContent).toBe("Memory card › Video clips");
    expect(row.textContent).toMatch(/Trip\.3gpMemory card › Video clips[\d.]+ (KB|MB) · /);
  });

  it("takes files into its folders while the phone is off, as a card reader does, and nothing elsewhere", async () => {
    const { h, user } = await stopped();
    const put = vi.spyOn(h.core, "cardAdd");
    await into(user, "Gallery", "Graphics");
    expect(add()).toBeNull();
    await back(user);
    await back(user);
    await user.click(await screen.findByRole("button", { name: /^Memory card/ }));
    await user.click(await screen.findByRole("button", { name: /^Video clips/ }));
    expect(add()).toBeInTheDocument();
    // any file goes, as into a folder of the phone's Gallery
    expect(screen.getByLabelText("Files for Memory card › Video clips")).not.toHaveAttribute("accept");
    await user.upload(screen.getByLabelText("Files for Memory card › Video clips"), clip);
    const clips = expect.objectContaining({ path: ["Video clips"], card: true }) as unknown;
    await waitFor(() => {
      expect(put).toHaveBeenCalledWith(expect.stringMatching(/^phone:/), expect.objectContaining({ held: clips }), [
        clip,
      ]);
    });
    expect(await screen.findByRole("listitem", { name: "New clip.3gp" })).toBeInTheDocument();
    expect(await screen.findByText("New clip.3gp is on the memory card")).toBeInTheDocument();
  });

  it("deletes its files while the phone is off, and none of the phone memory's", async () => {
    const { h, user } = await stopped();
    const gone = vi.spyOn(h.core, "cardDelete");
    await open(user, /^Photos and videos/);
    expect(screen.queryByRole("button", { name: "Delete…: Image001.jpg" })).toBeNull();
    await user.click(await screen.findByRole("button", { name: "Delete…: Trip.3gp" }));
    await user.click(await screen.findByRole("button", { name: "Delete" }));
    const onCard = expect.objectContaining({ card: true }) as unknown;
    await waitFor(() => {
      expect(gone).toHaveBeenCalledWith(expect.stringMatching(/^phone:/), [
        expect.objectContaining({ name: "Trip.3gp", held: onCard }),
      ]);
    });
    await waitFor(() => {
      expect(screen.queryByRole("listitem", { name: "Trip.3gp" })).toBeNull();
    });
  });

  it("asks before a running phone is switched off and on again for files on its card, and does nothing unasked", async () => {
    const { h, user } = await section({ phoneFiles: "card" });
    const put = vi.fn(() => Promise.resolve([]));
    h.core.cardAdd = put;
    const restart = vi.spyOn(h.store.getState(), "restart");
    await into(user, "Memory card", "Music files");
    await user.upload(screen.getByLabelText("Files for Memory card › Music files"), clip);
    const ask = await screen.findByRole("alertdialog", { name: "Switch the phone off to add to its card?" });
    expect(
      within(ask).getByText(
        "The memory card is under the phone's battery. The phone is switched off, the files are put on the card, and the phone starts again.",
      ),
    ).toBeInTheDocument();
    await user.click(within(ask).getByRole("button", { name: "Cancel" }));
    expect(put).not.toHaveBeenCalled();
    expect(restart).not.toHaveBeenCalled();
    await user.upload(screen.getByLabelText("Files for Memory card › Music files"), clip);
    await user.click(await screen.findByRole("button", { name: "Switch off and add" }));
    const music = expect.objectContaining({ path: ["Music files"] }) as unknown;
    await waitFor(() => {
      expect(put).toHaveBeenCalledWith(h.store.getState().phone?.key ?? "?", expect.objectContaining({ held: music }), [
        clip,
      ]);
    });
    const off = expect.any(Function) as unknown;
    expect(restart).toHaveBeenCalledWith("kept", expect.objectContaining({ off }));
  });

  /** A running phone with a card, asked to put a file on it, and the answer it is waited for. */
  async function writing() {
    let still: (ok: boolean) => void = () => undefined;
    const { h, user } = await section({ phoneFiles: "card" }, (core) => {
      core.finishWriting = () =>
        new Promise((ok) => {
          still = ok;
        });
    });
    const put = vi.fn(() => Promise.resolve([]));
    h.core.cardAdd = put;
    const restart = vi.spyOn(h.store.getState(), "restart");
    await into(user, "Memory card", "Music files");
    const asks = async () => {
      await user.upload(screen.getByLabelText("Files for Memory card › Music files"), clip);
      await user.click(await screen.findByRole("button", { name: "Switch off and add" }));
      expect(
        await within(region()).findByText("Waiting for the phone to finish writing. Then it is switched off."),
      ).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Add files…" })).toBeDisabled();
    };
    const answers = (ok: boolean) =>
      act(async () => {
        still(ok);
        await Promise.resolve();
      });
    return { h, put, restart, asks, answers };
  }

  it("switches the phone off for its card once it has written what it was writing, and leaves it on where it goes on", async () => {
    const { h, put, restart, asks, answers } = await writing();
    await asks();
    await answers(false);
    expect(
      await screen.findByText(
        "The phone is still writing to its memory, so it was left on and its card was not changed. End what it is doing, such as a recording, or switch it off with its power key. Then try again.",
      ),
    ).toBeInTheDocument();
    expect(restart).not.toHaveBeenCalled();
    expect(put).not.toHaveBeenCalled();
    await asks();
    await answers(true);
    // what the toast says: a loaded computer looks for it once it is gone again
    await waitFor(() => {
      expect(h.store.getState().filesSaid?.text).toBe("New clip.3gp is on the memory card");
    });
    expect(restart).toHaveBeenCalledTimes(1);
  });

  it("changes nothing on the card where the phone is stopped while that is waited for", async () => {
    const { h, put, asks, answers } = await writing();
    await asks();
    act(() => {
      h.store.getState().stop(true);
    });
    await answers(true);
    expect(put).not.toHaveBeenCalled();
    expect(h.store.getState().phone).toBeNull();
    expect(h.store.getState().cardBusy).toBe(false);
  });

  it("says what goes on the card while the running phone is off for it, over the phone too, its screen dark", async () => {
    const { h, user } = await section({ phoneFiles: "card" });
    let done: (() => void) | null = null;
    h.core.cardAdd = () =>
      new Promise((ok) => {
        done = () => {
          ok([]);
        };
      });
    await into(user, "Memory card", "Music files");
    // the card's folder by its whole path: its files never pass for the phone memory's
    expect(region().querySelector("h3")).toHaveTextContent("Memory card › Music files");
    await user.upload(screen.getByLabelText("Files for Memory card › Music files"), clip);
    await user.click(await screen.findByRole("button", { name: "Switch off and add" }));
    const words = "Phone off while New clip.3gp goes on its memory card. It starts again by itself.";
    const said = await screen.findAllByText(words);
    // in Phone content, and over the phone, each a status with its spinner; the phone's screens dark meanwhile
    expect(
      said.map((e) => e.closest('[role="status"]')?.closest("[data-card-doing], [data-card-off]")?.tagName ?? null),
    ).toEqual(["DIV", "DIV"]);
    expect(document.querySelector("[data-phone-keys]")?.className).toContain("[&_[data-lcd]]:brightness-0");
    expect(h.store.getState().phone?.off).toBe(true);
    // nothing more meanwhile: no other change of the card offered
    expect(screen.getByRole("button", { name: "Add files…" })).toBeDisabled();
    act(() => {
      done?.();
    });
    // the card changed: what was done said at once, the phone starting again by itself
    expect(await screen.findByText("New clip.3gp is on the memory card")).toBeInTheDocument();
    expect(screen.queryByText(words)).toBeNull();
    await waitFor(() => {
      expect(h.store.getState().phone?.off).toBeUndefined();
    });
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Add files…" })).toBeEnabled();
    });
    expect(document.querySelector("[data-phone-keys]")?.className).not.toContain("brightness-0");
  });

  it("says the phone is Off while its card changes, the close of its session before said meanwhile", async () => {
    // a core says the session before closed once the change has begun (the demo's says it at once): held back here
    let holding = false;
    const held: (() => void)[] = [];
    const { h, user } = await section({ phoneFiles: "card" }, (core) => {
      const on = core.on.bind(core);
      core.on = ((event: CoreEventName, cb: (payload: unknown) => void) =>
        on(
          event,
          event === "state"
            ? (s: unknown) => {
                if (holding && s === "closed") held.push(() => cb(s));
                else cb(s);
              }
            : cb,
        )) as Core["on"];
    });
    let done: (() => void) | null = null;
    h.core.cardAdd = () =>
      new Promise((ok) => {
        done = () => {
          ok([]);
        };
      });
    const badge = () => screen.getByRole("banner").querySelector("[data-phone-state]");
    await into(user, "Memory card", "Music files");
    await user.upload(screen.getByLabelText("Files for Memory card › Music files"), clip);
    holding = true;
    await user.click(await screen.findByRole("button", { name: "Switch off and add" }));
    await screen.findAllByText("Phone off while New clip.3gp goes on its memory card. It starts again by itself.");
    holding = false;
    act(() => {
      for (const f of held.splice(0)) f();
    });
    expect(h.store.getState().phone?.state).toBe("closed");
    expect(badge()).toHaveTextContent(/^Off$/);
    act(() => {
      done?.();
    });
    await waitFor(() => {
      expect(badge()).toHaveTextContent(/^Running$/);
    });
  });

  it("takes what the host's window was given while a card's folder is shown: the host keeps it, the person is asked", async () => {
    // the desktop's shell takes drops itself: its core keeps the files for the card and says so (`cardFiles`)
    const said = new Set<(e: { folder: FolderHeld }) => void>();
    const { h, user } = await section({ phoneFiles: "card" }, (core) => {
      const on = core.on.bind(core) as (event: CoreEventName, cb: (payload: unknown) => void) => () => void;
      core.on = ((event: CoreEventName, cb: (payload: unknown) => void) => {
        if (event !== "cardFiles") return on(event, cb);
        const f = cb as (e: { folder: FolderHeld }) => void;
        said.add(f);
        return () => said.delete(f);
      }) as Core["on"];
    });
    const put = vi.fn(() => Promise.resolve([]));
    const picked = vi.fn(() => Promise.resolve(true));
    h.core.cardAdd = put;
    h.core.pickCardFiles = picked;
    await into(user, "Memory card", "Music files");
    const folder = { path: ["Music files"], words: "Memory card › Music files", card: true };
    act(() => {
      for (const f of said) f({ folder });
    });
    await user.click(await screen.findByRole("button", { name: "Switch off and add" }));
    const music = expect.objectContaining({ path: ["Music files"] }) as unknown;
    await waitFor(() => {
      expect(put).toHaveBeenCalledWith(
        h.store.getState().phone?.key ?? "?",
        expect.objectContaining({ held: music }),
        [],
      );
    });
    expect(picked).not.toHaveBeenCalled();
  });

  it("deletes a running phone's files on it over the cable, as the phone memory's", async () => {
    const { h, user } = await section({ phoneFiles: "card" });
    const cable = vi.spyOn(h.core, "deleteFiles");
    const card = vi.spyOn(h.core, "cardDelete");
    await into(user, "Memory card", "Music files");
    await user.click(await screen.findByRole("button", { name: "Delete…: Song.mp3" }));
    await user.click(await screen.findByRole("button", { name: "Delete" }));
    await waitFor(() => {
      expect(cable).toHaveBeenCalledWith([expect.objectContaining({ name: "Song.mp3" })]);
    });
    expect(card).not.toHaveBeenCalled();
  });
});
