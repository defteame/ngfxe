// SPDX-License-Identifier: MPL-2.0
// A build's variant on the demo core (its package is made up: `core/mock.ts`): the variant a card builds (the tested
// one unless another is chosen), *Change…* and the package's list, and a variant chosen and built, marked untested
// wherever it shows.

import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { App } from "../../app/App";
import { imageName } from "../../model/library/imageName";
import { renderIn, started } from "../../test/harness";
import { NOT_TRIALLED, OPERATOR_WORDS, TRIALLED } from "../../model/library/variants";

type User = ReturnType<typeof userEvent.setup>;

/** The demo's model page, *New from firmware package*, the files `names` given: the card of V 01.10. */
async function card(names: string[]) {
  return cardOf(await started({ tickMs: 20 }), names);
}

/** [`card`] on the page `h`. */
async function cardOf(h: Awaited<ReturnType<typeof started>>, names: string[]) {
  renderIn(h, <App />);
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "Demo Phone (AB-12)" }));
  await screen.findByRole("heading", { level: 2, name: "Demo Phone" });
  await user.click(screen.getByRole("tab", { name: "New from firmware files" }));
  const part = screen.getByRole("tabpanel");
  const input = document.getElementById("ngfxe_firmware") as HTMLInputElement;
  await userEvent.setup({ applyAccept: false }).upload(
    input,
    names.map((n) => new File(["x"], n)),
  );
  const build = await within(part).findByRole("listitem", { name: "V 01.10 from your files" });
  return { h, user, part, build };
}

/** The list's groups as they read: each title and its entries' slugs. */
function groupsOf(list: HTMLElement): [string | null, string[]][] {
  return within(list)
    .getAllByRole("radiogroup")
    .map((g) => [
      g.getAttribute("aria-label"),
      [...g.querySelectorAll<HTMLElement>("[data-variant-entry]")].map((e) => e.dataset.variantEntry ?? ""),
    ]);
}

/** The element `selector` finds in `within`, there. */
function the(within: ParentNode, selector: string): HTMLElement {
  const el = within.querySelector<HTMLElement>(selector);
  if (!el) throw new Error(`nothing is ${selector}`);
  return el;
}

async function change(user: User, build: HTMLElement): Promise<HTMLElement> {
  await user.click(within(build).getByRole("button", { name: /^Change \(/ }));
  const list = build.querySelector<HTMLElement>("[data-variant-list]");
  if (!list) throw new Error("no variant list");
  return list;
}

describe("a build's variant", () => {
  it("is the tested one, said in one line; Change… lists the package's in three groups, the reference first", async () => {
    const { user, build } = await card(["ab12_110.exe"]);
    const line = await within(build).findByLabelText("The variant built");
    expect(line).toHaveTextContent(`Euro A — English, French, German, Spanish${TRIALLED}`);
    expect(build.querySelector("[data-chosen-variant]")).toHaveAttribute("data-chosen-reference", "true");
    // nobody has to choose: the build button names no variant
    expect(within(build).getByRole("button", { name: /Build V 01.10/ })).toHaveTextContent(/^Build V 01\.10$/);
    const list = await change(user, build);
    expect(groupsOf(list)).toEqual([
      ["Standard", ["0500001", "0500010", "pack-d"]],
      ["Country editions", ["0500020"]],
      ["Operator editions", ["0500030"]],
    ]);
    // each entry's languages spelled out, whether it is tested, its product codes; the one chosen checked
    const ref = list.querySelector<HTMLElement>('[data-variant-entry="0500001"]');
    expect(ref).toHaveAttribute("aria-checked", "true");
    expect(ref).toHaveTextContent(TRIALLED);
    expect(ref).toHaveTextContent("2 product codes 0500001, 0500002");
    const b = list.querySelector<HTMLElement>('[data-variant-entry="0500010"]');
    expect(b).toHaveTextContent(
      "Euro Buntested variantEnglish, Finnish, Swedish, Danish, Norwegianproduct code 0500010",
    );
    expect(list.querySelector('[data-variant-entry="pack-d"]')).toHaveTextContent(/pack d$/);
    expect(list.querySelector('[data-variant-entry="0500030"]')).toHaveTextContent(OPERATOR_WORDS);
    // no line under the search: it finds what it finds
    expect(list).not.toHaveTextContent("not Nokia's data");
  });

  it("is searched by language, country, operator or product code", async () => {
    const { user, build } = await card(["ab12_110.exe"]);
    await within(build).findByLabelText("The variant built");
    const list = await change(user, build);
    const search = within(list).getByRole("searchbox", { name: "Search the variants" });
    const shown = () => groupsOf(list).flatMap(([, s]) => s);
    await user.type(search, "Finland");
    expect(shown()).toEqual(["0500010"]);
    await user.clear(search);
    await user.type(search, "Українська");
    expect(shown()).toEqual(["0500020"]);
    await user.clear(search);
    await user.type(search, "north");
    expect(shown()).toEqual(["0500030"]);
    await user.clear(search);
    await user.type(search, "0500010");
    expect(shown()).toEqual(["0500010"]);
    await user.clear(search);
    await user.type(search, "Brazil");
    expect(within(list).getByRole("status")).toHaveTextContent(/^No matches\.$/);
  });

  it("chosen and built: its own image, marked untested on the card, at the build's end and among the images", async () => {
    const { h, user, build } = await card(["ab12_110.exe"]);
    await within(build).findByLabelText("The variant built");
    const list = await change(user, build);
    await user.click(the(list, '[data-variant-entry="0500010"]'));
    expect(build.querySelector("[data-variant-list]")).toBeNull();
    expect(h.store.getState().chosenVariant["ab12-0110"]).toBe("0500010");
    const line = within(build).getByLabelText("The variant built");
    expect(line).toHaveTextContent("Euro B — English, Finnish, Swedish, Danish, Norwegian");
    expect(line).toHaveTextContent(`Euro B — English, Finnish, Swedish, Danish, Norwegian${NOT_TRIALLED}`);
    expect(build.querySelector("[data-chosen-variant]")).toHaveAttribute("data-chosen-reference", "false");
    const go = within(build).getByRole("button", { name: /Build V 01.10/ });
    expect(go).toHaveTextContent("Build V 01.10 · Euro B");
    await user.click(go);
    const kept = await within(build).findByText(/^Built in this browser/, {}, { timeout: 3000 });
    expect(kept).toHaveTextContent(/^Built in this browser: Euro B, untested variant\.$/);
    // its own die id: the build's, the variant's slug, from the installer alone
    const key = "dies/ab12-0110-0500010-bare/r3/final.nor";
    expect(h.store.getState().builds["ab12-0110"]).toMatchObject({ kind: "done", key, reference: false });
    expect(h.store.getState().builtVariant["ab12-0110"]).toBe("Euro B");
    // the new phone's dialog says what it is made from
    await user.click(within(build).getByRole("button", { name: /^Start a new phone instance from/ }));
    await waitFor(() => {
      expect(document.querySelector("[data-made-from]")).toHaveTextContent(/^V 01\.10 · Euro B \(untested variant\)/);
    });
    await user.keyboard("{Escape}");
    // this variant built: Rebuild…; another variant chosen: Build it by name, and no Start (none of it is here)
    await waitFor(() => {
      expect(within(build).getByRole("button", { name: "Rebuild…" })).toBeInTheDocument();
    });
    await user.click(the(await change(user, build), '[data-variant-entry="0500020"]'));
    const other = within(build).getByRole("button", { name: /Build V 01.10/ });
    expect(other).toHaveTextContent(/^Build V 01\.10 · /);
    expect(other).not.toHaveTextContent("Euro B");
    expect(within(build).queryByRole("button", { name: "Rebuild…" })).toBeNull();
    expect(within(build).queryByRole("button", { name: /^Start a new phone instance from/ })).toBeNull();
    // back to Euro B: its image is here again, Start first
    await user.click(the(await change(user, build), '[data-variant-entry="0500010"]'));
    expect(
      within(build.querySelector<HTMLElement>("[data-build-actions]") ?? build)
        .getAllByRole("button")
        .map((b) => b.textContent.trim()),
    ).toEqual(["Start", "Rebuild…"]);
    // among the model's images in New from image, built from firmware: its variant by its name, and its mark
    await user.click(screen.getByRole("tab", { name: "New from flash image" }));
    await waitFor(() => {
      expect(document.querySelector(`[data-image="${key}"]`)).not.toBeNull();
    });
    const row = the(document.body, `[data-image="${key}"]`);
    expect(row).toHaveAttribute("data-kind", "built");
    expect(row).toHaveTextContent("Euro B (untested variant)");
    const image = h.store.getState().library?.images.find((i) => i.key === key);
    expect(image?.variant).toEqual({ name: "Euro B", trial: "not_trialled" });
    if (!image) throw new Error("no image");
    expect(imageName(image, true, h.store.getState().support)).toMatch(/^V 01\.10 · Euro B/);
  });

  it("goes back to the reference one, which the build then names no more", async () => {
    const { h, user, build } = await card(["ab12_110.exe"]);
    await within(build).findByLabelText("The variant built");
    await user.click(the(await change(user, build), '[data-variant-entry="0500030"]'));
    expect(within(build).getByLabelText("The variant built")).toHaveTextContent(OPERATOR_WORDS);
    await user.click(the(await change(user, build), '[data-variant-entry="0500001"]'));
    expect(h.store.getState().chosenVariant["ab12-0110"]).toBeUndefined();
    expect(within(build).getByRole("button", { name: /Build V 01.10/ })).toHaveTextContent(/^Build V 01\.10$/);
    await user.click(within(build).getByRole("button", { name: /Build V 01.10/ }));
    await within(build).findByText("Built: identical to the tested image.", {}, { timeout: 3000 });
    expect(h.store.getState().builds["ab12-0110"]).toMatchObject({
      key: "dies/ab12-0110-bare/r3/final.nor",
      reference: true,
    });
  });

  it("of a package's files given loose: one entry a language pack, by its letter; one without its content not chosen", async () => {
    const { user, build } = await card(["ab1201.100", "ab12_01.10a", "ab12_01.10.ucp_a", "ab12_01.10b"]);
    const line = await within(build).findByLabelText("The variant built");
    expect(line).toHaveTextContent(`English, French, German, Spanish${TRIALLED}`);
    const list = await change(user, build);
    expect(groupsOf(list)).toEqual([["Standard", ["pack-a", "pack-b"]]]);
    const b = list.querySelector<HTMLElement>('[data-variant-entry="pack-b"]');
    expect(b).toBeDisabled();
    expect(b).toHaveTextContent(/pack b · incomplete$/);
  });

  it("that lacks files no row names: says which, and has no Build until they are here", async () => {
    const h = await started({ tickMs: 20 });
    const variants = h.core.firmwareVariants?.bind(h.core);
    if (!variants) throw new Error("the demo lists no variants");
    // the package's one variant without two of its files, then whole
    let whole = false;
    vi.spyOn(h.core, "firmwareVariants").mockImplementation(async (build, paths) => {
      const of = await variants(build, paths);
      const lacking = { complete: false, lacks: "ab12n.l120 and ab12n.u120" };
      return { ...of, entries: of.entries.slice(0, 1).map((e) => (whole ? e : { ...e, ...lacking })) };
    });
    const { user, build } = await cardOf(h, ["ab12_110.exe", "ab12.pm"]);
    const line = await within(build).findByLabelText("The variant built");
    expect(the(line, "[data-variant-needs]")).toHaveTextContent(/^Still needed: ab12n\.l120 and ab12n\.u120\.$/);
    // its rows wait for nothing, and there is still no Build, nor a list of its one variant
    expect(build.querySelector('[data-file-state="needed"]')).toBeNull();
    expect(within(build).queryByRole("button", { name: /^Build/ })).toBeNull();
    expect(within(build).queryByRole("button", { name: /^Change \(/ })).toBeNull();
    whole = true;
    h.store.setState({ variants: {} });
    await user.click(await within(build).findByRole("button", { name: /^Build V 01\.10/ }));
    expect(build.querySelector("[data-variant-needs]")).toBeNull();
    expect(await within(build).findByText(/^Built/, {}, { timeout: 3000 })).toBeVisible();
  });

  it("shows nothing until the card has its package's files: a product file alone makes no card", async () => {
    const h = await started({ tickMs: 20 });
    renderIn(h, <App />);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Demo Phone (AB-12)" }));
    await user.click(await screen.findByRole("tab", { name: "New from firmware files" }));
    const part = screen.getByRole("tabpanel");
    const input = document.getElementById("ngfxe_firmware") as HTMLInputElement;
    await userEvent.setup({ applyAccept: false }).upload(input, [new File(["x"], "ab12.pm")]);
    await waitFor(() => {
      expect(h.store.getState().offered.map((f) => f.name)).toEqual(["ab12.pm"]);
    });
    expect(within(part).queryByRole("listitem", { name: "V 01.10 from your files" })).toBeNull();
    expect(part.querySelector("[data-chosen-variant]")).toBeNull();
    expect(within(part).queryByRole("button", { name: /^Change \(/ })).toBeNull();
  });
});
