// SPDX-License-Identifier: MPL-2.0
// The folders of a phone's memory card in *All files*: one made in the folder shown, its name asked, and one deleted with all
// there is in it, asked about first; a running phone switched off once for each. Where a link shows the phone's drives, both on
// the card and in the phone's memory, the phone on.

import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeAll, describe, expect, it, vi } from "vitest";

import type { MockOptions } from "../../core/mock";
import { filesOnDrives, listedId } from "../../model/files/drives";
import { fileMark } from "../../model/files/listing";
import { foldersOver } from "../../store/can";
import { dropWords, INTO_THE_FOLDER } from "../../store/content";
import { folderShown } from "../../store/files";
import { runningPhone } from "../../test/app";
import { loadCardAsks, loadFilesSection } from ".";

beforeAll(async () => {
  await Promise.all([loadFilesSection(), loadCardAsks()]);
});

const region = () => screen.getByRole("region", { name: "Phone content" });
const names = () =>
  [...within(region()).getByRole("list", { name: "Files" }).children].map(
    (li) => li.querySelector("[dir=auto]")?.textContent,
  );

/** The card of a running phone whose files go there alone, in *All files*, and its folder `path`. */
const card = (...path: string[]) => drive({ card: "songs", cardOnly: true }, "Memory card (E:)", ...path);

/** The same of a phone that shows its drives over a link while it runs, from the drive `top` on. */
const reached = (top: string, ...path: string[]) =>
  drive({ card: "songs", cardOnly: true, drives: true }, top, ...path);

async function drive(mock: MockOptions, top: string, ...path: string[]) {
  const h = await runningPhone("phone:everyday", { mock: { tickMs: 20, ...mock } });
  act(() => {
    h.store.getState().setMenu(true, "files");
  });
  const user = userEvent.setup();
  await user.click(await within(region()).findByRole("button", { name: /^All files/ }));
  for (const name of [top, ...path])
    await user.click(
      await within(region()).findByRole("button", { name: new RegExp(`^${name.replace(/[()]/g, "\\$&")}`) }),
    );
  return { h, user };
}

describe("the folders of a memory card", () => {
  it("are made by a name that is free there, the phone switched off once for it", async () => {
    const { h, user } = await card();
    const made = vi.spyOn(h.core, "cardFolder");
    const restart = vi.spyOn(h.store.getState(), "restart");
    await user.click(within(region()).getByRole("button", { name: "New folder…" }));
    const ask = within(await screen.findByRole("dialog", { name: "New folder" }));
    expect(ask.getByText(/The phone is switched off, the folder is made, and the phone starts again\./)).toBeVisible();
    const go = ask.getByRole("button", { name: "Switch off and create" });
    expect(go).toBeDisabled();
    const name = ask.getByRole("textbox", { name: "Name" });
    await user.type(name, "sounds");
    expect(ask.getByText("There is a file or folder with this name already.")).toBeVisible();
    expect(go).toBeDisabled();
    await user.clear(name);
    await user.type(name, "Holiday 2004");
    await user.click(go);
    await waitFor(() => {
      expect(names()).toContain("Holiday 2004");
    });
    expect(made).toHaveBeenCalledTimes(1);
    expect(made.mock.calls[0]?.[1].held).toMatchObject({ path: [], card: true });
    expect(restart).toHaveBeenCalledTimes(1);
  });

  it("are deleted with all in them, which is said first; none of the phone's own system folders is", async () => {
    const { h, user } = await card();
    const gone = vi.spyOn(h.core, "cardDelete");
    expect(within(region()).queryByRole("button", { name: "Delete…: System" })).toBeNull();
    await user.click(within(region()).getByRole("button", { name: "Delete…: Sounds" }));
    const ask = within(
      await screen.findByRole("alertdialog", { name: "Delete the folder Sounds from the memory card?" }),
    );
    expect(
      ask.getByText(/^1 file in it goes too\..*The phone is switched off for it, and starts again\./),
    ).toBeVisible();
    await user.click(ask.getByRole("button", { name: "Switch off and delete" }));
    await waitFor(() => {
      expect(names()).not.toContain("Sounds");
    });
    expect(gone).toHaveBeenCalledTimes(1);
    expect(gone.mock.calls[0]?.[1]).toEqual([]);
    expect(gone.mock.calls[0]?.[2]?.map((f) => f.held.path)).toEqual([["Sounds"]]);
    expect(names()).toContain("Videos");
  });

  it("are not made or deleted on the phone's own drives", async () => {
    const { user } = await card();
    await user.click(within(region()).getByRole("button", { name: "Back to All files" }));
    expect(within(region()).queryByRole("button", { name: /^Delete…/ })).toBeNull();
    await user.click(within(region()).getByRole("button", { name: /^Phone memory/ }));
    expect(within(region()).queryByRole("button", { name: "New folder…" })).toBeNull();
    expect(within(region()).queryByRole("button", { name: /^Delete…/ })).toBeNull();
  });
});

describe("the folders of a phone whose drives a link shows", () => {
  /** The host's calls that would switch the phone off for its card. */
  const watched = (h: Awaited<ReturnType<typeof reached>>["h"]) => ({
    off: [vi.spyOn(h.store.getState(), "restart"), vi.spyOn(h.core, "cardFolder"), vi.spyOn(h.core, "cardDelete")],
    makes: vi.spyOn(h.core, "makeFolder"),
    deletes: vi.spyOn(h.core, "deleteFiles"),
  });
  const stayedOn = (h: ReturnType<typeof watched>) => {
    for (const call of h.off) expect(call).not.toHaveBeenCalled();
  };

  it.each([
    { top: "Phone memory (C:)", path: ["Nokia", "Images"], card: undefined, where: "on the phone" },
    { top: "Memory card (E:)", path: ["Sounds"], card: true, where: "on the memory card" },
  ])("are made $where while it runs, with no word of switching it off", async ({ top, path, card: on, where }) => {
    const { h, user } = await reached(top, ...path);
    const seen = watched(h);
    const doing = new Set<string | null>();
    h.store.subscribe((now) => doing.add(now.cardDoing));
    await user.click(within(region()).getByRole("button", { name: "New folder…" }));
    const ask = within(await screen.findByRole("dialog", { name: "New folder" }));
    expect(ask.getByText(`In ${[top, ...path].join(" › ")}.`)).toBeVisible();
    await user.type(ask.getByRole("textbox", { name: "Name" }), "Trip");
    await user.click(ask.getByRole("button", { name: "Create" }));
    await waitFor(() => {
      expect(names()).toContain("Trip");
    });
    expect([...doing]).toEqual([null, `Creating the folder Trip ${where}…`]);
    expect(h.store.getState().filesSaid?.text).toBe(`Created the folder Trip ${where}`);
    expect(seen.makes.mock.calls.map(([into, name]) => [into.held.path, into.held.card, name])).toEqual([
      [path, on, "Trip"],
    ]);
    stayedOn(seen);
  });

  it("say why one was not made", async () => {
    const { h, user } = await reached("Phone memory (C:)", "Nokia");
    h.core.makeFolder = () => Promise.resolve({ error: "The phone did not make the folder." });
    await user.click(within(region()).getByRole("button", { name: "New folder…" }));
    const ask = within(await screen.findByRole("dialog", { name: "New folder" }));
    await user.type(ask.getByRole("textbox", { name: "Name" }), "Trip");
    await user.click(ask.getByRole("button", { name: "Create" }));
    await waitFor(() => {
      expect(h.store.getState().notice).toMatchObject({ text: "The phone did not make the folder.", error: true });
    });
    expect(names()).not.toContain("Trip");
  });

  it("are deleted with all in them, each file named; the ones the phone counts on are not", async () => {
    const { h, user } = await reached("Phone memory (C:)");
    const button = (name: string) => within(region()).queryByRole("button", { name });
    expect(button("Delete…: Nokia")).toBeNull();
    expect(button("Delete…: System")).toBeNull();
    expect(button("New folder…")).toBeNull();
    await user.click(await within(region()).findByRole("button", { name: /^Nokia/ }));
    for (const kind of ["Images", "Sounds", "Videos"]) expect(button(`Delete…: ${kind}`)).toBeNull();
    expect(button("New folder…")).toBeVisible();
    await user.click(await within(region()).findByRole("button", { name: /^Sounds/ }));
    const seen = watched(h);
    await user.click(within(region()).getByRole("button", { name: "Delete…: Digital" }));
    const ask = within(await screen.findByRole("alertdialog", { name: "Delete the folder Digital from the phone?" }));
    expect(ask.getByText(/files in it go too\..*can still be recovered from the phone's memory\.$/)).toBeVisible();
    await user.click(ask.getByRole("button", { name: "Delete" }));
    await waitFor(() => {
      expect(button("Delete…: Digital")).toBeNull();
    });
    expect(h.store.getState().filesSaid?.text).toBe("Deleted the folder Digital from the phone");
    const [files, folders] = seen.deletes.mock.calls[0] ?? [];
    expect(folders?.map((f) => f.held.path)).toEqual([["Nokia", "Sounds", "Digital"]]);
    expect(files?.length).toBeGreaterThan(1);
    expect(files?.every((f) => f.held?.folder.join("/") === "Nokia/Sounds/Digital")).toBe(true);
    stayedOn(seen);
  });

  it("are deleted without a file that went a moment ago, which the listing has still", async () => {
    const { h, user } = await reached("Phone memory (C:)", "Nokia", "Sounds");
    const all = h.store.getState().phoneFiles;
    const now = all[""];
    if (!now?.view) throw new Error("no listing");
    const inside = filesOnDrives(now.view, now.drives).filter((f) => f.folder.at(-1) === "Digital");
    const went = now.view.files.find((f) => inside.some((x) => listedId(x.id) === f.id));
    if (!went) throw new Error("no file in the folder");
    act(() => {
      h.store.setState({ phoneFiles: { ...all, "": { ...now, gone: new Set([fileMark(went)]) } } });
    });
    const { deletes } = watched(h);
    await user.click(within(region()).getByRole("button", { name: "Delete…: Digital" }));
    const ask = within(await screen.findByRole("alertdialog", { name: "Delete the folder Digital from the phone?" }));
    await user.click(ask.getByRole("button", { name: "Delete" }));
    await waitFor(() => {
      expect(deletes).toHaveBeenCalledTimes(1);
    });
    const ids = deletes.mock.calls[0]?.[0].map((f) => listedId(f.id));
    expect(ids).toEqual(inside.map((f) => listedId(f.id)).filter((id) => id !== went.id));
  });

  it("have their files deleted one by one too, and none of the system's", async () => {
    const { h, user } = await reached("Phone memory (C:)", "Nokia", "Images");
    const seen = watched(h);
    await user.click(within(region()).getByRole("button", { name: "Delete…: House.bmp" }));
    await user.click(
      within(await screen.findByRole("alertdialog", { name: "Delete House.bmp from the phone?" })).getByRole("button", {
        name: "Delete",
      }),
    );
    await waitFor(() => {
      expect(names()).not.toContain("House.bmp");
    });
    expect(seen.deletes).toHaveBeenCalledTimes(1);
    stayedOn(seen);
    await user.click(within(region()).getByRole("button", { name: "Back to Nokia" }));
    await user.click(within(region()).getByRole("button", { name: "Back to Phone memory (C:)" }));
    await user.click(await within(region()).findByRole("button", { name: /^System/ }));
    await user.click(await within(region()).findByRole("button", { name: /^Data/ }));
    expect(within(region()).queryByRole("button", { name: /^Delete…/ })).toBeNull();
    expect(within(region()).queryByRole("button", { name: "New folder…" })).toBeNull();
  });

  it("take what is dropped on them over the link, those of the card too", async () => {
    const { h } = await drive(
      { card: "songs", cardOnly: true, drives: true, queue: true },
      "Memory card (E:)",
      "Sounds",
    );
    const shown = folderShown(h.store.getState());
    expect(shown?.held).toMatchObject({ path: ["Sounds"], card: true });
    expect(dropWords(h.store.getState(), "content", shown).lines).toEqual([INTO_THE_FOLDER]);
    const given = vi.fn();
    h.core.install = given;
    h.store.getState().addFiles(shown, [new File(["tune"], "Tune.mp3")]);
    await waitFor(() => {
      expect(given).toHaveBeenCalledTimes(1);
    });
    expect(h.store.getState().cardAsk).toBeNull();
  });
});

describe("the folders of a phone's Gallery", () => {
  const button = (name: string) => within(region()).queryByRole("button", { name });

  it("are made and deleted over the cable while it runs, the ones it came with not deleted", async () => {
    const { h, user } = await drive({}, "Gallery");
    const off = [vi.spyOn(h.store.getState(), "restart"), vi.spyOn(h.core, "cardFolder")];
    const makes = vi.spyOn(h.core, "makeFolder");
    const deletes = vi.spyOn(h.core, "deleteFiles");
    expect(button("New folder…")).toBeNull();
    expect(button("Delete…: Graphics")).toBeNull();
    await user.click(within(region()).getByRole("button", { name: "Delete…: Music" }));
    const sure = within(await screen.findByRole("alertdialog", { name: "Delete the folder Music from the phone?" }));
    expect(sure.getByText("There are no files in it.")).toBeVisible();
    await user.click(sure.getByRole("button", { name: "Delete" }));
    await waitFor(() => {
      expect(button("Delete…: Music")).toBeNull();
    });
    expect(deletes.mock.calls[0]?.[1]?.map((f) => f.held.path)).toEqual([["Gallery", "Music"]]);
    await user.click(await within(region()).findByRole("button", { name: /^Graphics/ }));
    await user.click(within(region()).getByRole("button", { name: "New folder…" }));
    const ask = within(await screen.findByRole("dialog", { name: "New folder" }));
    expect(ask.getByText("In Gallery › Graphics.")).toBeVisible();
    await user.type(ask.getByRole("textbox", { name: "Name" }), "Trip");
    await user.click(ask.getByRole("button", { name: "Create" }));
    await waitFor(() => {
      expect(names()).toContain("Trip");
    });
    expect(makes.mock.calls.map(([into, name]) => [into.held.path, name])).toEqual([[["Gallery", "Graphics"], "Trip"]]);
    expect(button("Delete…: Trip")).toBeVisible();
    for (const call of off) expect(call).not.toHaveBeenCalled();
  });

  it("stay as they are while it does not run", async () => {
    const { h } = await drive({}, "Gallery");
    const now = h.store.getState();
    expect([foldersOver(now), foldersOver(now, now.phone?.key), foldersOver(now, "phone:other")]).toEqual([
      "own",
      "own",
      "none",
    ]);
    expect(foldersOver({ ...now, phone: null })).toBe("none");
  });
});
