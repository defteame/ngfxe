// SPDX-License-Identifier: MPL-2.0
// A model's page › *New from firmware files* on the demo core: the drop, the forms a build takes and those it does not,
// a build's files in their three states, a build from the installer alone, and the image it keeps. (The models:
// `../../model/library/packageFiles.test.ts`.)

import { ANDROID_SHELL } from "@ngfxe/host-web/transport";
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { createMockCore } from "../../core/mock";
import type { Core } from "../../core/types";
import { handCore, started } from "../../test/harness";
import { firmwareOf } from "../../model/library/models";
import { FORM_WORDS } from "../../model/library/packageForms";
import { modelPage as openModelPage } from "../../test/app";

type User = ReturnType<typeof userEvent.setup>;

/** Home, then the model's page `name` from *Start new*. */
const modelPage = (name?: string, core?: Core) => openModelPage(name, { core });

const IMAGE = "New from flash image";
const PACKAGE = "New from firmware files";

/** The chooser's option `name` chosen; its part (the tab panel shown). */
async function view(user: User, name: string | RegExp): Promise<HTMLElement> {
  await user.click(screen.getByRole("tab", { name }));
  return screen.getByRole("tabpanel");
}

describe("New from firmware files: what it takes, and a build's files in their states", () => {
  it("drops first, says in one line that the files stay here, and what it takes behind What files can I use?", async () => {
    const { h, user } = await modelPage();
    const part = await view(user, PACKAGE);
    // the drop first, its line under it: that the files stay here
    const drop = part.querySelector<HTMLElement>("[data-firmware-drop]");
    expect(drop).toHaveTextContent("Drop the firmware files here, or");
    expect(part.querySelector("[data-builds-line]")).toHaveTextContent(/^Your files stay in this browser\.$/);
    // the rest behind one disclosure, closed
    const what = part.querySelector<HTMLDetailsElement>("[data-what-files]");
    expect(what?.open).toBe(false);
    expect(what?.querySelector("summary")).toHaveTextContent("What files can I use?");
    await user.click(within(part).getByText("What files can I use?"));
    expect(what?.open).toBe(true);
    expect(within(part).getByRole("heading", { level: 4, name: "Accepted files" })).toBeInTheDocument();
    expect(within(part).getByRole("heading", { level: 4, name: "Versions" })).toBeInTheDocument();
    const taken = within(part).getByRole("list", { name: "Accepted files" });
    expect(
      within(taken)
        .getAllByRole("listitem")
        .map((li) => li.textContent),
    ).toEqual([
      "The data package installer (.exe), usually tens of MB. ngfxe never runs or installs it: it extracts the file " +
        "and takes only what it needs.",
      // a .rar too
      "An archive (.zip, .7z, .rar) of the installer or the unpacked files.",
      // A package's files given loose, or a folder of them
      "The unpacked files, or a folder of them.",
      // one of the model's versions waits for its product file (the demo's V 01.00): the line says it as needed
      "Your product file (.pm), beside it.",
    ]);
    expect(taken).not.toHaveTextContent(/optional|if you have one/i);
    // each ticked: accepted — the tick says so, and a file a build waits for has it as the installer has
    expect(
      [...taken.querySelectorAll("[data-taken-tick]")].map((t) => [
        t.getAttribute("title"),
        t.getAttribute("data-taken-tick"),
      ]),
    ).toEqual([
      ["Accepted", "full"],
      ["Accepted", "full"],
      ["Accepted", "full"],
      ["Accepted", "full"],
    ]);
    const not = within(part).getByRole("list", { name: "Forms of a firmware not taken yet" });
    expect(
      within(not)
        .getAllByRole("listitem")
        .map((li) => li.textContent),
    ).toEqual(["An update package: add the full package.", "A flash image: use New from flash image."]);
    // every entry of the data is on the page, in one group or the other
    for (const f of FORM_WORDS) {
      expect(part.querySelector(`[data-form~="${f.id}"]`)).not.toBeNull();
    }
    // the whole image is the other tab's: its name there is a link to it
    await user.click(within(not).getByRole("button", { name: "New from flash image" }));
    expect(screen.getByRole("tab", { name: IMAGE })).toHaveAttribute("aria-selected", "true");
    expect(h.store.getState().modelView["AB-12"]).toBe("image");
  });

  it("says of an update package and a whole memory image what they are — the factory's kind — and what to do instead", async () => {
    const { user } = await modelPage();
    await view(user, PACKAGE);
    const input = document.getElementById("ngfxe_firmware") as HTMLInputElement;
    const update = new File(["packs"], "ab12_upd100.exe");
    const image = new File(["die"], "ab12-0100.nor");
    await userEvent.setup({ applyAccept: false }).upload(input, [update, image]);
    const yours = await screen.findByRole("list", { name: "Your files" });
    const rows = within(yours).getAllByRole("listitem");
    expect(rows.map((r) => [r.getAttribute("data-form"), r.textContent.includes("not yet")])).toEqual([
      ["update-package", true],
      ["flash-image", true],
    ]);
    expect(rows[0]).toHaveTextContent("An update package: add the full package.");
    expect(rows[1]).toHaveTextContent("A flash image: use New from flash image.");
  });

  it("says of a version known not to start that it doesn't, and what to use instead: no card, no Build", async () => {
    const { user } = await modelPage();
    const part = await view(user, PACKAGE);
    const input = document.getElementById("ngfxe_firmware") as HTMLInputElement;
    await userEvent.setup({ applyAccept: false }).upload(input, [new File(["x"], "ab12_090.exe")]);
    const yours = await screen.findByRole("list", { name: "Your files" });
    expect(within(yours).getByRole("listitem")).toHaveTextContent(
      "Version 00.90 doesn't start in ngfxe yet. Use 01.10.",
    );
    expect(within(part).queryByRole("list", { name: "What your files build" })).toBeNull();
    expect(within(part).queryByRole("button", { name: /^Build/ })).toBeNull();
  });

  it("says of an archive not taken what it is, in its own row — told by its signature, not by its name", async () => {
    // a table that does not take a .rar (a factory without the .rar reader): the form a page tells by its bytes
    const core = createMockCore({ tickMs: 20 });
    const firmware = core.firmware.bind(core);
    core.firmware = async () => {
      const table = await firmware();
      return { ...table, forms: table.forms.map((f) => (f.id === "rar" ? { ...f, taken: false } : f)) };
    };
    const { user } = await modelPage(undefined, core);
    const part = await view(user, PACKAGE);
    const input = document.getElementById("ngfxe_firmware") as HTMLInputElement;
    const rar = new File([Uint8Array.from([0x52, 0x61, 0x72, 0x21, 0x1a, 0x07, 0, 0])], "ab12_100.rar");
    const named = new File(["just words"], "notes.rar");
    // an archive a build takes is the factory's to identify: one that holds no package is said so by the core
    const zip = new File([Uint8Array.from([0x50, 0x4b, 0x03, 0x04, 20, 0, 0, 0])], "photos.zip");
    await userEvent.setup({ applyAccept: false }).upload(input, [rar, named, zip]);
    const yours = await screen.findByRole("list", { name: "Your files" });
    const rows = within(yours).getAllByRole("listitem");
    expect(rows).toHaveLength(3);
    expect(rows[0]).toHaveTextContent("An archive (.rar): take the installer out of it first.");
    expect(rows[0]).toHaveTextContent("not yet");
    expect(rows[0]).toHaveAttribute("data-form", "rar");
    // a file that only has an archive's name: the core's own sentence, nothing guessed
    for (const r of [rows[1], rows[2]]) {
      expect(r).toHaveTextContent("not a file of a firmware ngfxe builds");
      expect(r).not.toHaveTextContent("An archive");
      expect(r).not.toHaveAttribute("data-form");
    }
    expect(within(part).queryByRole("list", { name: "What your files build" })).toBeNull();
    // taken back: nothing of it kept
    await user.click(within(yours).getByRole("button", { name: "Remove ab12_100.rar" }));
    expect(within(yours).getAllByRole("listitem")).toHaveLength(2);
  });

  it("an optional product file — where the factory's table says so — is offered, and the build waits for nothing", async () => {
    // every version of the model built from the installer alone (the demo's V 01.00 waits for its file: made optional)
    const core = createMockCore({ tickMs: 20 });
    const firmware = core.firmware.bind(core);
    core.firmware = async () => {
      const table = await firmware();
      return {
        forms: table.forms,
        models: table.models.map((m) => ({
          ...m,
          builds: m.builds.map((b) => ({
            ...b,
            files: b.files.map((f) => (f.role === "product_file" ? { ...f, optional: true } : f)),
          })),
        })),
      };
    };
    const { user } = await modelPage(undefined, core);
    const part = await view(user, PACKAGE);
    // the accepted files follow the table
    const taken = within(part).getByRole("list", { name: "Accepted files" });
    expect(taken).toHaveTextContent("If you have one, your own product file (.pm), beside it.");
    // accepted as the installer is — the same tick —, and an option: its tick and its words lighter, so it does not
    // read as a second requirement
    expect(
      [...taken.querySelectorAll("[data-taken-tick]")].map((t) => [
        t.getAttribute("title"),
        t.getAttribute("data-taken-tick"),
      ]),
    ).toEqual([
      ["Accepted", "full"],
      ["Accepted", "full"],
      ["Accepted", "full"],
      ["Accepted", "light"],
    ]);
    const line = within(taken).getByText("If you have one, your own product file (.pm), beside it.");
    expect(line).toHaveClass("text-muted-foreground");
    expect(within(taken).getByText(/^The data package installer/)).not.toHaveClass("text-muted-foreground");
    const input = document.getElementById("ngfxe_firmware") as HTMLInputElement;
    await userEvent.setup({ applyAccept: false }).upload(input, [new File(["x"], "ab12_100.exe")]);
    const build = await within(part).findByRole("listitem", { name: "V 01.00 from your files" });
    const product = within(build).getByRole("listitem", { name: "ab12.pm" });
    expect(product).toHaveAttribute("data-file-state", "optional");
    expect(product).toHaveTextContent("Optional.");
    expect(within(product).getByRole("button", { name: "Add a product file" })).toHaveTextContent(
      "Add a product file…",
    );
    // enabled at once, with no note
    expect(within(build).getByRole("button", { name: /Build V 01.00/ })).toBeEnabled();
    expect(within(build).queryByRole("note")).toBeNull();
    // given, it is added as any file is
    await userEvent.setup({ applyAccept: false }).upload(input, [new File(["z"], "ab12.pm")]);
    await waitFor(() => {
      expect(within(build).getByRole("listitem", { name: "ab12.pm" })).toHaveAttribute("data-file-state", "added");
    });
    expect(within(build).getByRole("listitem", { name: "ab12.pm" })).toHaveTextContent(
      "Your product file: the phone starts from it.",
    );
  });

  it("a product file given for a phone built from its package alone: said not to be used, the build waits for nothing", async () => {
    const core = createMockCore({ tickMs: 20 });
    const firmware = core.firmware.bind(core);
    core.firmware = async () => {
      const table = await firmware();
      return {
        forms: table.forms,
        models: table.models.map((m) => ({
          ...m,
          builds: m.builds.map((b) => ({ ...b, files: b.files.filter((f) => f.role === "installer") })),
        })),
      };
    };
    const { user } = await modelPage(undefined, core);
    const part = await view(user, PACKAGE);
    // nothing said of a product file among the accepted files
    expect(within(part).getByRole("list", { name: "Accepted files" })).not.toHaveTextContent("product file");
    const input = document.getElementById("ngfxe_firmware") as HTMLInputElement;
    await userEvent.setup({ applyAccept: false }).upload(input, [new File(["x"], "ab12_100.exe")]);
    const build = await within(part).findByRole("listitem", { name: "V 01.00 from your files" });
    expect(build.querySelector("[data-left-out]")).toBeNull();
    await userEvent.setup({ applyAccept: false }).upload(input, [new File(["z"], "ab12.pm")]);
    await waitFor(() => {
      expect(build.querySelector("[data-left-out]")).toHaveTextContent(
        "ab12.pm isn't used: this phone is built without a product file.",
      );
    });
    expect(within(build).queryByRole("listitem", { name: "ab12.pm" })).toBeNull();
    // the library holds this version's image already: built again, not for the first time
    expect(within(build).getByRole("button", { name: /^Rebuild/ })).toBeEnabled();
  });

  it("a version of two installers: either one makes its card, which names the other and takes it", async () => {
    const core = createMockCore({ tickMs: 20 });
    const firmware = core.firmware.bind(core);
    core.firmware = async () => {
      const table = await firmware();
      const second = { role: "variant_installer", name: "ab12_b.exe", what: "second installer", format: "" } as const;
      return {
        forms: table.forms,
        models: table.models.map((m) => ({
          ...m,
          builds: m.builds.map((b) => ({ ...b, files: [...b.files.filter((f) => f.role === "installer"), second] })),
        })),
      };
    };
    const builds = ["ab12-0100"];
    core.firmwareFiles = (files) =>
      Promise.resolve(
        [...files].map((f) => {
          const name = (f as File).name;
          const one = { path: name, name, size: 1, what: "a data package installer", builds };
          return name === "first.exe"
            ? { ...one, role: "installer" as const, without_variant: builds }
            : { ...one, role: "variant_installer" as const };
        }),
      );
    // no variant of the first's own: the tested one is asked for
    core.firmwareVariants = (build) => Promise.resolve({ type: "firmware_variants", build, entries: [] });
    const { user } = await modelPage(undefined, core);
    const part = await view(user, PACKAGE);
    expect(within(part).getByRole("list", { name: "Accepted files" })).toHaveTextContent(
      "Its second installer, beside it: the tested variant is in that one.",
    );
    expect(part.querySelector('[data-supported="ab12-0100"]')).toHaveTextContent(
      "V 01.00 — for example ab12_100.exe and ab12_b.exe",
    );
    const input = document.getElementById("ngfxe_firmware") as HTMLInputElement;
    const give = (name: string) => userEvent.setup({ applyAccept: false }).upload(input, [new File(["x"], name)]);
    await give("second.exe");
    const card = await within(part).findByRole("listitem", { name: "V 01.00 from your files" });
    const states = () =>
      [...card.querySelectorAll<HTMLElement>("li[data-file]")].map((x) => [x.dataset.file, x.dataset.fileState]);
    expect(states()).toEqual([
      ["installer", "needed"],
      ["variant_installer", "added"],
    ]);
    expect(within(card).getByRole("listitem", { name: "ab12_100.exe" })).toHaveTextContent(
      "Needed to build: the phone's software is in this installer.",
    );
    expect(within(card).getByRole("button", { name: "Add the installer: ab12_100.exe" })).toBeEnabled();
    expect(within(card).queryByRole("button", { name: /^(Build|Rebuild)/ })).toBeNull();
    await give("first.exe");
    await waitFor(() => {
      expect(states()).toEqual([
        ["installer", "added"],
        ["variant_installer", "added"],
      ]);
    });
    expect(within(card).getByRole("button", { name: /^Rebuild/ })).toBeEnabled();
    // the second let go: asked for by its package's usual name
    await user.click(within(part).getByRole("button", { name: "Remove second.exe" }));
    expect(within(card).getByRole("listitem", { name: "ab12_b.exe" })).toHaveTextContent(
      "Needed to build: the tested variant is in this second installer.",
    );
    expect(within(card).getByRole("button", { name: "Add the second installer: ab12_b.exe" })).toBeEnabled();
    expect(within(card).queryByRole("button", { name: /^(Build|Rebuild)/ })).toBeNull();
  });

  it("a version whose flash loader is in another phone's package: asked for by name, no card from that one alone", async () => {
    const core = createMockCore({ tickMs: 20 });
    const firmware = core.firmware.bind(core);
    core.firmware = async () => {
      const table = await firmware();
      const other = {
        role: "loader_package",
        name: "cd34_1.exe",
        what: "package of the Nokia 3400",
        format: "",
      } as const;
      return {
        forms: table.forms,
        models: table.models.map((m) => ({
          ...m,
          builds: m.builds.map((b) => ({ ...b, files: [...b.files.filter((f) => f.role === "installer"), other] })),
        })),
      };
    };
    const builds = ["ab12-0100"];
    core.firmwareFiles = (files) =>
      Promise.resolve(
        [...files].map((f) => {
          const name = (f as File).name;
          const one = { path: name, name, size: 1, builds };
          return name === "own.exe"
            ? { ...one, what: "a data package installer", role: "installer" as const }
            : { ...one, what: "a package of the Nokia 3400", role: "loader_package" as const, loader_of: builds };
        }),
      );
    core.firmwareVariants = (build) => Promise.resolve({ type: "firmware_variants", build, entries: [] });
    const { user } = await modelPage(undefined, core);
    const part = await view(user, PACKAGE);
    expect(within(part).getByRole("list", { name: "Accepted files" })).toHaveTextContent(
      "Another phone's package, beside it, for the flash loader in it. Its name is under Versions.",
    );
    expect(part.querySelector('[data-supported="ab12-0100"]')).toHaveTextContent(
      "V 01.00 — for example ab12_100.exe and cd34_1.exe",
    );
    const input = document.getElementById("ngfxe_firmware") as HTMLInputElement;
    const give = (name: string) => userEvent.setup({ applyAccept: false }).upload(input, [new File(["x"], name)]);
    // that package alone: said for what it is, no version's card
    await give("other.exe");
    const yours = await screen.findByRole("list", { name: "Your files" });
    expect(yours.querySelector('[data-offered="other.exe"]')).toHaveTextContent("a package of the Nokia 3400");
    expect(within(part).queryByRole("list", { name: "What your files build" })).toBeNull();
    expect(within(part).queryByRole("note")).toBeNull();
    // with the phone's own: the card, with both
    await give("own.exe");
    const card = await within(part).findByRole("listitem", { name: "V 01.00 from your files" });
    const states = () =>
      [...card.querySelectorAll<HTMLElement>("li[data-file]")].map((x) => [x.dataset.file, x.dataset.fileState]);
    expect(states()).toEqual([
      ["installer", "added"],
      ["loader_package", "added"],
    ]);
    expect(within(card).getByRole("button", { name: /^Rebuild/ })).toBeEnabled();
    // let go: asked for by its name, and no Build until it is there
    await user.click(within(part).getByRole("button", { name: "Remove other.exe" }));
    expect(within(card).getByRole("listitem", { name: "cd34_1.exe" })).toHaveTextContent(
      "Needed to build: the phone's memory is written with the flash loader in it.",
    );
    expect(within(card).getByRole("button", { name: "Add this package: cd34_1.exe" })).toBeEnabled();
    expect(within(card).queryByRole("button", { name: /^(Build|Rebuild)/ })).toBeNull();
  });

  it("with the product file alone: no card, as a version's card comes with its installer", async () => {
    const { user } = await modelPage();
    const part = await view(user, PACKAGE);
    const input = document.getElementById("ngfxe_firmware") as HTMLInputElement;
    await userEvent.setup({ applyAccept: false }).upload(input, [new File(["z"], "ab12.pm")]);
    const yours = await screen.findByRole("list", { name: "Your files" });
    expect(yours.querySelector('[data-offered="ab12.pm"]')).not.toBeNull();
    expect(within(part).queryByRole("list", { name: "What your files build" })).toBeNull();
    // the model's own file: not said to build nothing, and nothing asked for
    expect(within(part).queryByRole("note")).toBeNull();
    expect(part).not.toHaveTextContent("Add this file");
    // its installer given: its version's card, the product file on it
    await userEvent.setup({ applyAccept: false }).upload(input, [new File(["x"], "ab12_100.exe")]);
    const build = await within(part).findByRole("listitem", { name: "V 01.00 from your files" });
    expect(within(build).getByRole("listitem", { name: "ab12.pm" })).toHaveAttribute("data-file-state", "added");
    expect(within(part).queryByRole("listitem", { name: "V 01.10 from your files" })).toBeNull();
  });

  it("takes a package's flash files given loose: what is there and what is still needed, then the build", async () => {
    const { h, user } = await modelPage();
    const part = await view(user, PACKAGE);
    const input = document.getElementById("ngfxe_firmware") as HTMLInputElement;
    // the phone's software alone: its card says it is there, and what is still needed
    await userEvent.setup({ applyAccept: false }).upload(input, [new File(["m"], "ab1201.100")]);
    const build = await within(part).findByRole("listitem", { name: "V 01.10 from your files" });
    expect(within(part).queryByRole("listitem", { name: "V 01.00 from your files" })).toBeNull();
    const row = within(build).getByRole("listitem", { name: "ab12_110.exe" });
    expect(row).toHaveAttribute("data-file-state", "needed");
    expect(row).toHaveTextContent("Still needed: a language pack and a content pack, or the installer.");
    expect(row).toHaveTextContent("ab1201.100");
    // the row says what is missing: no note, no Build greyed, nothing to add on the installer's row
    expect(within(build).queryByRole("note")).toBeNull();
    expect(within(build).queryByRole("button", { name: /Build V 01.10/ })).toBeNull();
    expect(within(row).queryByRole("button")).toBeNull();
    const yours = screen.getByRole("list", { name: "Your files" });
    expect(within(yours).getByText("flash file")).toBeInTheDocument();
    // another variant's language pack: the build's note says what it still lacks
    await userEvent.setup({ applyAccept: false }).upload(input, [new File(["e"], "ab12_01.10e")]);
    await waitFor(() => {
      expect(h.store.getState().offered.map((f) => f.name)).toContain("ab12_01.10e");
    });
    expect(row).toHaveTextContent("Still needed: a language pack and a content pack, or the installer.");
    expect(within(build).queryByRole("button", { name: /Build V 01.10/ })).toBeNull();
    // and its content: that variant whole, built as it
    await userEvent.setup({ applyAccept: false }).upload(input, [new File(["v"], "ab12_01.10.ucp_e")]);
    await waitFor(() => {
      expect(within(build).getByRole("listitem", { name: "ab12_110.exe" })).toHaveAttribute("data-file-state", "added");
    });
    expect(within(build).getByRole("listitem", { name: "ab12_110.exe" })).toHaveTextContent(
      "Builds variant e (untested variant).",
    );
    expect(within(build).getByRole("button", { name: /Build V 01.10/ })).toBeEnabled();
    expect(row).not.toHaveTextContent("not built yet");
    // the reference variant's two: added, the build waits for nothing
    await userEvent
      .setup({ applyAccept: false })
      .upload(input, [new File(["a"], "ab12_01.10a"), new File(["u"], "ab12_01.10.ucp_a")]);
    await waitFor(() => {
      expect(within(build).getByRole("listitem", { name: "ab12_110.exe" })).toHaveAttribute("data-file-state", "added");
    });
    expect(within(build).getByRole("listitem", { name: "ab12_110.exe" })).toHaveTextContent("All files here.");
    const go = within(build).getByRole("button", { name: /Build V 01.10/ });
    expect(go).toBeEnabled();
    expect(within(build).queryByRole("note")).toBeNull();
    await user.click(go);
    await within(build).findByText(/^Built/, {}, { timeout: 3000 });
    expect(h.store.getState().builds["ab12-0110"]).toMatchObject({ kind: "done" });
  });

  it("takes a folder of a package's files as one, and a mixed drop as a card a version", async () => {
    const { user } = await modelPage();
    const part = await view(user, PACKAGE);
    expect(within(part).getByRole("button", { name: "Choose a folder…" })).toBeInTheDocument();
    const folder = document.getElementById("ngfxe_firmware_folder") as HTMLInputElement;
    expect(folder).toHaveAttribute("webkitdirectory");
    const inFolder = (name: string) => {
      const f = new File(["x"], name);
      Object.defineProperty(f, "webkitRelativePath", { value: `AB-12/${name}` });
      return f;
    };
    await userEvent
      .setup({ applyAccept: false })
      .upload(folder, [
        inFolder("ab1201.000"),
        inFolder("ab12_01.00a"),
        inFolder("ab12_01.00.ucp_a"),
        inFolder("ab1201.100"),
      ]);
    const yours = await screen.findByRole("list", { name: "Your files" });
    expect(within(yours).getAllByRole("listitem")).toHaveLength(1);
    expect(within(yours).getByText("package's files")).toBeInTheDocument();
    // one card a phone software: 01.00's whole, 01.10's still needing its packs
    const cards = await within(part).findByRole("list", { name: "What your files build" });
    expect(
      [...cards.querySelectorAll<HTMLElement>("li[data-build]")].map((c) => [
        c.dataset.build,
        c.querySelector<HTMLElement>('li[data-file="installer"]')?.dataset.fileState,
      ]),
    ).toEqual([
      ["ab12-0100", "added"],
      ["ab12-0110", "needed"],
    ]);
  });

  it("asks before it builds again an image kept of the same version and variant, and rebuilds it in its place", async () => {
    const { h, user } = await modelPage();
    const part = await view(user, PACKAGE);
    const input = document.getElementById("ngfxe_firmware") as HTMLInputElement;
    await userEvent.setup({ applyAccept: false }).upload(input, [new File(["x"], "ab12_110.exe")]);
    const build = await within(part).findByRole("listitem", { name: "V 01.10 from your files" });
    // the first build: nothing of it here, nothing asked
    await user.click(within(build).getByRole("button", { name: /Build V 01.10/ }));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    await within(build).findByText(/^Built/, {}, { timeout: 3000 });
    await waitFor(() => {
      expect(h.store.getState().library?.images.some((i) => i.build === "ab12-0110-bare")).toBe(true);
    });
    const built = vi.spyOn(h.core, "buildImage");
    // its actions now: Start first, then Rebuild…, which asks first; neither a primary
    const row = build.querySelector<HTMLElement>("[data-build-actions]");
    if (!row) throw new Error("no actions");
    const actions = within(row).getAllByRole("button");
    expect(actions.map((b) => b.textContent.trim())).toEqual(["Start", "Rebuild…"]);
    expect(actions.map((b) => b.getAttribute("data-variant"))).toEqual(["outline", "outline"]);
    expect(actions[1]).toHaveAttribute("title", "Rebuild the flash image V 01.10");
    // again: asked first; given up, nothing built
    await user.click(within(build).getByRole("button", { name: "Rebuild…" }));
    const ask = await screen.findByRole("alertdialog", { name: "Rebuild the flash image V 01.10?" });
    expect(ask).toHaveTextContent("Rebuilding replaces the one here; phone instances keep their memory.");
    expect(
      within(ask)
        .getAllByRole("button")
        .map((b) => b.textContent),
    ).toEqual(["Cancel", "Rebuild and replace"]);
    await user.click(within(ask).getByRole("button", { name: "Cancel" }));
    expect(built).not.toHaveBeenCalled();
    // asked again, and rebuilt: the same image, in its place
    await user.click(within(build).getByRole("button", { name: "Rebuild…" }));
    await user.click(
      within(await screen.findByRole("alertdialog", { name: "Rebuild the flash image V 01.10?" })).getByRole("button", {
        name: "Rebuild and replace",
      }),
    );
    expect(built).toHaveBeenCalledTimes(1);
    await within(build).findByText(/^Built/, {}, { timeout: 3000 });
    expect(h.store.getState().library?.images.filter((i) => i.build === "ab12-0110-bare")).toHaveLength(1);
    // a host that finds the image here is already the one these files make: nothing was made, and the card says so
    const id = build.dataset.build ?? "";
    const done = h.store.getState().builds[id];
    if (done?.kind !== "done") throw new Error("not built");
    act(() => {
      h.store.setState((s) => ({ builds: { ...s.builds, [id]: { ...done, kept: true } } }));
    });
    expect(within(build).getByRole("status")).toHaveTextContent(/^Already up to date\.$/);
    expect(within(build).getByRole("button", { name: /^Start a new phone instance from/ })).toBeEnabled();
  });

  it("has a version's card only while its installer is held: its × takes the card; the product file's, the file", async () => {
    const { user } = await modelPage();
    const part = await view(user, PACKAGE);
    const input = document.getElementById("ngfxe_firmware") as HTMLInputElement;
    await userEvent
      .setup({ applyAccept: false })
      .upload(input, [new File(["x"], "ab12_110.exe"), new File(["z"], "ab12.pm")]);
    const build = await within(part).findByRole("listitem", { name: "V 01.10 from your files" });
    await waitFor(() => {
      expect(within(build).getByRole("listitem", { name: "ab12.pm" })).toHaveAttribute("data-file-state", "added");
    });
    // never asked for an installer, nor told a next step
    expect(part).not.toHaveTextContent("Add this file");
    expect(within(build).queryByRole("note")).toBeNull();
    const yours = screen.getByRole("list", { name: "Your files" });
    // the product file taken back: the card stays, the file offered again (optional here)
    await user.click(within(yours).getByRole("button", { name: "Remove ab12.pm" }));
    const product = within(build).getByRole("listitem", { name: "ab12.pm" });
    expect(product).toHaveAttribute("data-file-state", "optional");
    expect(within(product).getByRole("button", { name: "Add a product file" })).toHaveTextContent(
      "Add a product file…",
    );
    expect(within(build).getByRole("button", { name: /Build V 01.10/ })).toBeEnabled();
    // the installer taken back: its card goes altogether, nothing left to add or greyed
    await user.click(within(yours).getByRole("button", { name: "Remove ab12_110.exe" }));
    expect(within(part).queryByRole("list", { name: "What your files build" })).toBeNull();
    expect(part).not.toHaveTextContent("Add this file");
  });

  it("shows no card on a fresh page, nor once the page is left after a build: the image keeps its Start in the list", async () => {
    const { h, user } = await modelPage();
    let part = await view(user, PACKAGE);
    expect(within(part).queryByRole("list", { name: "What your files build" })).toBeNull();
    const input = document.getElementById("ngfxe_firmware") as HTMLInputElement;
    await userEvent.setup({ applyAccept: false }).upload(input, [new File(["x"], "ab12_110.exe")]);
    const build = await within(part).findByRole("listitem", { name: "V 01.10 from your files" });
    await user.click(within(build).getByRole("button", { name: /Build V 01.10/ }));
    await within(build).findByText(/^Built/, {}, { timeout: 3000 });
    await waitFor(() => {
      expect(h.store.getState().library?.images.some((i) => i.build === "ab12-0110-bare")).toBe(true);
    });
    // Home, then the model's page again: the files let go, no card
    act(() => {
      h.store.getState().goHome();
    });
    expect(h.store.getState().offered).toEqual([]);
    await user.click(await screen.findByRole("button", { name: "Demo Phone (AB-12)" }));
    await screen.findByRole("heading", { level: 2, name: "Demo Phone" });
    part = screen.getByRole("tabpanel");
    expect(screen.getByRole("tab", { name: PACKAGE })).toHaveAttribute("aria-selected", "true");
    expect(within(part).queryByRole("list", { name: "Your files" })).toBeNull();
    expect(within(part).queryByRole("list", { name: "What your files build" })).toBeNull();
    // the image built: in the flash images, with its Start
    const images = await view(user, IMAGE);
    await waitFor(() => {
      const row = images.querySelector<HTMLElement>('[data-image="dies/ab12-0110-bare/r3/final.nor"]');
      expect(row).toHaveAttribute("data-kind", "built");
      expect(row?.querySelector("[data-start-new]")).not.toBeNull();
    });
  });

  it("builds from the installer alone, and keeps the image as what it is: the image the trials run", async () => {
    const { h, user } = await modelPage();
    const part = await view(user, PACKAGE);
    const input = document.getElementById("ngfxe_firmware") as HTMLInputElement;
    await userEvent.setup({ applyAccept: false }).upload(input, [new File(["x"], "ab12_110.exe")]);
    const build = await within(part).findByRole("listitem", { name: "V 01.10 from your files" });
    const product = within(build).getByRole("listitem", { name: "ab12.pm" });
    expect(product).toHaveAttribute("data-file-state", "optional");
    expect(product).toHaveTextContent("Optional.");
    const go = within(build).getByRole("button", { name: /Build V 01.10/ });
    expect(go).toBeEnabled();
    // nothing to wait for: no tooltip that says what its name says
    expect(go).not.toHaveAttribute("title");
    expect(within(build).queryByRole("note")).toBeNull();
    await user.click(go);
    expect(await within(build).findByRole("progressbar", { name: "The build" })).toBeInTheDocument();
    const kept = await within(build).findByText(/^Built/, {}, { timeout: 3000 });
    expect(kept).toHaveTextContent(/^Built: identical to the tested image\.$/);
    // the factory's own permanent memory: nothing said of it
    expect(build).not.toHaveTextContent("Its permanent memory");
    expect(build).not.toHaveTextContent(/unverified|not the reference/i);
    // the image from the installer alone: its own die id, kept for the model as built
    expect(h.store.getState().builds["ab12-0110"]).toMatchObject({
      kind: "done",
      key: "dies/ab12-0110-bare/r3/final.nor",
      reference: true,
    });
    expect(h.store.getState().builtFrom["ab12-0110"]).toBe("installer");
    expect(
      within(build).getByRole("button", { name: /^Start a new phone instance from the flash image V 01\.10$/ }),
    ).toBeInTheDocument();
    expect(within(build).queryByRole("button", { name: /^Configure and start/ })).toBeNull();
    // among the model's images in New from image, built from firmware — its firmware named as the table names its build
    const images = await view(user, IMAGE);
    await waitFor(() => {
      const row = images.querySelector('[data-image="dies/ab12-0110-bare/r3/final.nor"]');
      expect(row).toHaveAttribute("data-kind", "built");
      expect(row).toHaveTextContent(/^V 01\.10.*Built from firmware/);
    });
    expect(firmwareOf(h.store.getState().support, "ab12-0110-bare", "V b1.10 01-02-04")).toBe("V 01.10 01-02-04");
    expect(firmwareOf(h.store.getState().support, "zz99-0100", "V b1.10")).toBe("V 01.10");
  });

  it("builds a version no build registers from its own card, marked not tested there and at the build's end", async () => {
    const { h, user } = await modelPage();
    const part = await view(user, PACKAGE);
    const input = document.getElementById("ngfxe_firmware") as HTMLInputElement;
    await userEvent.setup({ applyAccept: false }).upload(input, [new File(["x"], "ab12_120.exe")]);
    // its card, from the row its file brings: not tested in place of known to run, and what that means
    const build = await within(part).findByRole("listitem", { name: "V 01.20 from your files" });
    expect(within(build).getByText("untested version")).toHaveAttribute("data-trial", "not_tested");
    expect(build).toHaveTextContent("ngfxe's tests do not run this version");
    expect(build).not.toHaveTextContent("known to run");
    expect(build.querySelector("[data-not-tested]")).toHaveTextContent(
      /^Untested version: ngfxe's tests do not run this version\. Its display, calls or sound may not work\.$/,
    );
    // the list of what builds here is the table's, the version no build registers is not in it
    expect(part.querySelector('[data-supported="ab12-v0120"]')).toBeNull();
    // its variant: the reference one, not tested too
    const chosen = await within(build).findByLabelText("The variant built");
    expect(chosen).toHaveTextContent("its model's reference variant, untested version");
    // built from the installer alone, its product file optional as its row says
    expect(within(build).getByRole("listitem", { name: "ab12.pm" })).toHaveAttribute("data-file-state", "optional");
    await user.click(within(build).getByRole("button", { name: /Build V 01.20/ }));
    const kept = await within(build).findByText(/^Built/, {}, { timeout: 3000 });
    expect(kept).toHaveTextContent(/^Built in this browser, untested version\.$/);
    expect(h.store.getState().builds["ab12-v0120"]).toMatchObject({
      kind: "done",
      key: "dies/ab12-v0120-bare/r3/final.nor",
      reference: false,
    });
    // among the model's images in New from image, built from firmware: its mark
    const images = await view(user, IMAGE);
    await waitFor(() => {
      const row = images.querySelector('[data-image="dies/ab12-v0120-bare/r3/final.nor"]');
      expect(row).toHaveAttribute("data-kind", "built");
      expect(row).toHaveTextContent("untested version");
    });
    // its version as its card spells it, the phone's own spelling in its tooltip
    const row = images.querySelector<HTMLElement>('[data-image="dies/ab12-v0120-bare/r3/final.nor"]');
    if (!row) throw new Error("no row");
    expect(row).toHaveTextContent(/^V 01\.20.*Built from firmware/);
    expect(within(row).getByText("V 01.20")).toHaveAttribute("title", "The phone calls it V b1.20");
  });

  it("shows a build begun before this page with no files of it: how far it is, Cancel, and how it ended", async () => {
    const { core, emit } = handCore();
    const cancelBuild = vi.fn();
    core.cancelBuild = cancelBuild;
    const { user } = await modelPage(undefined, core);
    const part = await view(user, PACKAGE);
    expect(within(part).queryByRole("list", { name: "Builds begun before" })).toBeNull();
    // as the core tells a page that begins: this model's, another's, and a version of this model's no build registers
    const at = { kind: "running", stage: "first boot", done: 420, of: 1000 } as const;
    act(() => {
      emit("build", { build: "ab12-0110", progress: at });
      emit("build", { build: "zz99-0100", progress: at });
      emit("build", { build: "ab12-v0777", progress: at });
    });
    const list = within(part).getByRole("list", { name: "Builds begun before" });
    expect([...list.querySelectorAll<HTMLElement>("[data-begun]")].map((x) => x.dataset.begun)).toEqual([
      "ab12-0110",
      "ab12-v0777",
    ]);
    const row = within(list).getByRole("listitem", { name: "The build of V 01.10" });
    expect(row).toHaveTextContent("First boot");
    expect(row).toHaveTextContent("42%");
    await user.click(within(row).getByRole("button", { name: "Cancel" }));
    expect(cancelBuild).toHaveBeenCalledExactlyOnceWith("ab12-0110");
    act(() => {
      emit("build", { build: "ab12-0110", progress: { kind: "cancelled" } });
    });
    expect(row).toHaveTextContent("Cancelled.");
    expect(within(row).queryByRole("button")).toBeNull();
    // its files given: its card has the build, and no second row
    const input = document.getElementById("ngfxe_firmware") as HTMLInputElement;
    await userEvent.setup({ applyAccept: false }).upload(input, [new File(["x"], "ab12_110.exe")]);
    await within(part).findByRole("listitem", { name: "V 01.10 from your files" });
    expect(within(part).queryByRole("listitem", { name: "The build of V 01.10" })).toBeNull();
  });

  it.each([
    ["in a browser", false],
    ["in the Android app", true],
  ])("says what a build asks of the device on Android alone, before it begins: %s", async (_, android) => {
    if (android) vi.stubGlobal(ANDROID_SHELL, { postMessage: vi.fn(), addEventListener: vi.fn() });
    try {
      const { user } = await modelPage();
      const part = await view(user, PACKAGE);
      const input = document.getElementById("ngfxe_firmware") as HTMLInputElement;
      await userEvent.setup({ applyAccept: false }).upload(input, [new File(["x"], "ab12_110.exe")]);
      const build = await within(part).findByRole("listitem", { name: "V 01.10 from your files" });
      const words = build.querySelector("[data-build-words]");
      if (android) expect(words).toHaveTextContent(/charger.*the build goes on\.$/);
      else expect(words).toBeNull();
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("tells the core of each file the page shows no more, whose copies a host may have made", async () => {
    const core = createMockCore({ tickMs: 20 });
    const letGo = vi.fn();
    core.letGoFirmware = letGo;
    const { store } = await started({ tickMs: 20 }, core);
    const file = (path: string, name: string) => ({
      path,
      name,
      size: 1,
      what: "a data package installer",
      role: "installer" as const,
      builds: ["ab12-0100"],
    });
    // offered again under its name from another place: the earlier copy goes; from the same place, none does
    core.firmwareFiles = (files) => Promise.resolve([file((files[0] as File).type, "ab12_100.exe")]);
    const give = (path: string) => store.getState().offerFiles([new File(["x"], "ab12_100.exe", { type: path })]);
    await give("in/1");
    await give("in/1");
    expect(letGo).not.toHaveBeenCalled();
    await give("in/2");
    expect(letGo).toHaveBeenLastCalledWith(["in/1"]);
    store.getState().unofferFile("ab12_100.exe");
    expect(letGo).toHaveBeenLastCalledWith(["in/2"]);
    await give("in/3");
    store.getState().letGoFiles();
    expect(letGo).toHaveBeenLastCalledWith(["in/3"]);
    expect(letGo).toHaveBeenCalledTimes(3);
  });

  it("refuses, in the demo as in the factory, a build without a file its row needs", async () => {
    const h = await started({ tickMs: 20 });
    await expect(h.core.buildImage?.("ab12-0100", ["ab12_100.exe"])).rejects.toThrow("missing: ab12.pm");
  });
});
