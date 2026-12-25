// SPDX-License-Identifier: MPL-2.0
// A phone instance's picture on Home: the look it chose (its options' skin, as it starts with it), else its model's
// default; the model's card keeps the model's default whatever its instances chose. A built-in look's by its small copy.

import { act, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { App } from "../../app/App";
import type { Panel, PhoneOptions, Skin } from "../../core/types";
import { defaultPhoto } from "../../model/skin/shown";
import { renderIn, started } from "../../test/harness";

describe("a phone instance's picture", () => {
  it("is the look it chose, else its model's default; the model's card keeps the default", async () => {
    const h = await started({ tickMs: 20, skins: "library" });
    const lib = h.store.getState().library;
    if (!lib) throw new Error("no library");
    const key = "phone:everyday";
    const panel = lib.panels.find(([k]) => k === key)?.[1];
    const card = lib.phones.find((p) => p.key === key);
    const own = lib.options.find(([k]) => k === key)?.[1];
    const face = panel?.face;
    const grey = face?.skins.find((s) => s.kind === "picture");
    if (!panel || !card || !own || !face || !grey) throw new Error("no phone instance with a picture look");
    // a second look of its skin, its pictures another drawing of the demo's (its back's)
    const blue: Skin = {
      ...grey,
      id: "blue",
      title: "Blue",
      views: grey.views.map((v) => ({ ...v, file: "back.svg" })),
    };
    const both = { ...face, skins: [...face.skins, blue] };
    const two = "phone:everyday-two";
    h.store.setState({
      library: {
        ...lib,
        phones: [...lib.phones, { ...card, key: two, name: "Second everyday phone" }],
        panels: [
          ...lib.panels.map(([k, p]): [string, Panel] => [k, k === key ? { ...p, face: both } : p]),
          [two, { ...panel, face: both }],
        ],
        options: [
          ...lib.options.map(([k, o]): [string, PhoneOptions] => [
            k,
            k === key ? { ...o, skin: `${grey.package}/blue` } : o,
          ]),
          [two, { ...own, skin: "" }],
        ],
      },
    });
    renderIn(h, <App />);
    const src = (k: string) => document.querySelector(`[data-phone="${k}"] img`)?.getAttribute("src") ?? null;
    const chose = defaultPhoto(both, `${grey.package}/blue`);
    const plain = defaultPhoto(both, "");
    if (!chose || !plain) throw new Error("no photo");
    expect(chose.skin.id).toBe("blue");
    expect(plain.skin.id).toBe(grey.id);
    const [blueUrl, greyUrl] = await Promise.all([
      h.core.skinUrl(chose.skin, chose.view),
      h.core.skinUrl(plain.skin, plain.view),
    ]);
    expect(blueUrl).not.toBe(greyUrl);
    // the instance that chose a look shows it; the one that chose none, its model's default
    await waitFor(() => {
      expect(src(key)).toBe(blueUrl);
      expect(src(two)).toBe(greyUrl);
    });
    // their model's card: its own default look, never an instance's choice
    const image = lib.images.find((i) => i.key === card.image);
    if (!image) throw new Error("no image");
    // its card is named by the model and its product, as the image names them ("Photo Phone (CD-34)")
    const model = await screen.findByRole("button", { name: image.model });
    await waitFor(() => {
      expect(model.querySelector("img")).not.toBeNull();
    });
    expect(model.querySelector("img")?.getAttribute("src")).not.toBe(blueUrl);
  });

  it("is a built-in look's small copy, a person's own look its whole picture", async () => {
    const h = await started({ tickMs: 20, skins: "library" });
    const lib = h.store.getState().library;
    const key = "phone:everyday";
    const face = lib?.panels.find(([k]) => k === key)?.[1].face;
    if (!lib || !face) throw new Error("no phone instance with a face");
    const cards = vi
      .spyOn(h.core, "skinCard")
      .mockImplementation((id, file) => ({ url: `https://ngfxe.test/skins/${id}/card/${file}`, scale: 0.25 }));
    const shown = defaultPhoto(face, "");
    if (!shown) throw new Error("no photo");
    renderIn(h, <App />);
    const src = () => document.querySelector(`[data-phone="${key}"] img`)?.getAttribute("src") ?? null;
    await waitFor(() => {
      expect(src()).toBe(`https://ngfxe.test/skins/${shown.skin.package}/card/${shown.view.file}`);
    });
    expect(cards).toHaveBeenCalledWith(shown.skin.package, shown.view.file, shown.view.frame);
    const own = { ...face, skins: face.skins.map((s) => ({ ...s, installed: true })) };
    act(() => {
      h.store.setState({
        library: {
          ...lib,
          panels: lib.panels.map(([k, p]): [string, Panel] => [k, k === key ? { ...p, face: own } : p]),
        },
      });
    });
    await waitFor(() => {
      expect(src()).toMatch(/^data:image\/svg\+xml/);
    });
  });
});
