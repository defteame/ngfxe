// SPDX-License-Identifier: MPL-2.0
// The demo core's packages of the two-pose phone (a clamshell closed and open, a move on each front to the other pose,
// a back for both, one scale) and the Demo Phone drawn as an SVG picture: each of `ngfxe.skin/5`, its rings drawn by
// the page's port of the crate's drawing, its pictures SVG drawings under the format's static profile, the face
// carrying its looks as a core's does, and the demo core serving the library's rows, pictures and manifest.

import { describe, expect, it } from "vitest";

import { photoPresenter } from "../model/skin/photoPresenter";
import { chords } from "../model/skin/ring";
import { posesFit, standsIn } from "../model/skin/scene";
import { barFace } from "../test/skins";
import { createMockCore } from "./mock";
import {
  faceSkinOf,
  POSES_DISPLAYS,
  posesOfFace,
  posesPackage,
  posesPictures,
  svgPackage,
  svgPictures,
  turnedPackage,
  turnedPictures,
} from "./mockDemos";
import { checkDemoSkin } from "./mockSkinCheck";
import { readStoredZip } from "./mockZip";
import type { Download, Face } from "./types";
import type { Skin5Package } from "@ngfxe/core";

/** Every ring of a package (its keys', caps', holes', lights' and moves'), by where it is. */
function rings(pkg: Skin5Package): [string, Parameters<typeof chords>[0]][] {
  return pkg.looks.flatMap((l) =>
    l.kind !== "picture"
      ? []
      : l.views.flatMap((v) => [
          ...(v.keys ?? []).map((k): [string, Parameters<typeof chords>[0]] => [`${v.side} ${k.key}`, k.outline]),
          ...(v.lights ?? []).map((k): [string, Parameters<typeof chords>[0]] => [`${v.side} ${k.light}`, k.outline]),
          ...(v.moves ?? []).map((k): [string, Parameters<typeof chords>[0]] => [`${v.side} to ${k.to}`, k.outline]),
        ]),
  );
}

/** The area a chord ring encloses. */
function area(ring: readonly [number, number][]): number {
  let a = 0;
  ring.forEach(([x0, y0], i) => {
    const [x1, y1] = ring[(i + 1) % ring.length] ?? [0, 0];
    a += x0 * y1 - x1 * y0;
  });
  return Math.abs(a / 2);
}

const NAMES = "1 2 3 4 5 6 7 8 9 * 0 # lsk rsk up down left right send end volup voldown power".split(" ");

describe("the demo's packages of the next format", () => {
  it("draw every ring, each enclosing more than a pixel", () => {
    for (const pkg of [posesPackage(), svgPackage(), turnedPackage()]) {
      for (const [where, ring] of rings(pkg)) expect(area(chords(ring)), `${pkg.id}: ${where}`).toBeGreaterThan(1);
    }
  });

  it("are pictured by SVG drawings under the static profile, each named by a view", () => {
    for (const [pkg, pictures] of [
      [posesPackage(), posesPictures()],
      [svgPackage(), svgPictures()],
      [turnedPackage(), turnedPictures()],
    ] as const) {
      const files = pkg.looks.flatMap((l) => (l.kind === "picture" ? l.views.map((v) => v.picture.file) : []));
      expect(Object.keys(pictures).sort()).toEqual([...new Set(files)].sort());
      for (const [file, svg] of Object.entries(pictures)) {
        expect(svg, file).toMatch(
          /^<svg xmlns="http:\/\/www\.w3\.org\/2000\/svg" width="(\d+)" height="(\d+)" viewBox="0 0 \1 \2">/,
        );
        expect(svg, file).not.toMatch(/<(text|tspan|filter|script|foreignObject|image|a)\b/);
        expect(svg, file).not.toMatch(/\bon[a-z]+=/);
      }
    }
  });

  it("pass the demo's check, the two-pose phone's views by side and pose", () => {
    const poses = posesPackage();
    const face = { product: "EF-56", displays: ["main", "sub"], keys: NAMES.map((name) => ({ name })), lights: [] };
    const c = checkDemoSkin(JSON.stringify(poses), undefined, { ...face, poses: ["closed", "open"] });
    expect(c.findings.filter((f) => f.error)).toEqual([]);
    const look = poses.looks[0];
    expect(look?.kind === "picture" ? look.views.map((v) => [v.side, v.pose, v.moves?.map((m) => m.to)]) : []).toEqual([
      ["front", "closed", ["open"]],
      ["front", "open", ["closed"]],
      ["back", ["closed", "open"], undefined],
    ]);
  });

  it("are served by the demo core where they are asked: the library's rows, the face's looks, the pictures", async () => {
    const svg = createMockCore({ skins: "svg" });
    const lib = new Promise<{ packages: { id: string; fits: string[]; description?: string | null }[] }>((ok) => {
      svg.on("skins", (l) => {
        ok(l);
      });
    });
    svg.skinList();
    const listed = (await lib).packages.find((p) => p.id === "demo-svg");
    expect(listed?.fits).toEqual(["AB-12"]);
    expect(listed?.description).toMatch(/SVG picture/);
    const url = await svg.skinPictureUrl(
      { id: "demo-svg", title: "", built_in: true, skins: [], fits: [], findings: [], files: [], front: null },
      "front.svg",
    );
    expect(url).toMatch(/^data:image\/svg\+xml/);
    const opened = await svg.skinOpen({
      id: "demo-svg",
      title: "",
      built_in: true,
      skins: [],
      fits: [],
      findings: [],
      files: [],
      front: null,
    });
    expect((JSON.parse(opened.manifest) as Skin5Package).schema).toBe("ngfxe.skin/5");
    expect(Object.keys(opened.pictures)).toEqual(["front.svg"]);
  });

  it("turn the Demo Phone onto its side, its screen's picture turned a quarter with it", () => {
    const upright = svgPackage().looks[0];
    const side = turnedPackage().looks[0];
    const u = upright?.kind === "picture" ? upright.views[0] : undefined;
    const t = side?.kind === "picture" ? side.views[0] : undefined;
    // the 600 x 1400 drawing on its side: 1400 x 600, its frame and its screen turned, the screen's picture with them
    expect(t?.frame).toEqual([30, 30, 1340, 540]);
    expect(t?.screens).toEqual([{ display: "main", rect: [844, 172, 256, 256], rotate: 90 }]);
    // every key placed, each where its upright place lands: the upright key 5's middle, turned
    expect(t?.keys?.map((k) => k.key)).toEqual(u?.keys?.map((k) => k.key));
    const middle = (o: Parameters<typeof chords>[0]) => {
      const c = chords(o);
      const xs = c.map((p) => p[0]);
      const ys = c.map((p) => p[1]);
      return [(Math.min(...xs) + Math.max(...xs)) / 2, (Math.min(...ys) + Math.max(...ys)) / 2];
    };
    const five = (v: typeof u) => v?.keys?.find((k) => k.key === "5")?.outline ?? [];
    const [ux, uy] = middle(five(u));
    expect(middle(five(t))).toEqual([1400 - (uy ?? 0), ux]);
    expect(turnedPictures()["front-side.svg"]).toContain('<g transform="translate(1400 0) rotate(90)">');
  });

  it("export a package as its container: a zip of its manifest and its drawings, a copy's under its own id", async () => {
    const core = createMockCore({ skins: "svg" });
    const pkg = {
      id: "demo-svg",
      title: "",
      built_in: true,
      skins: [],
      fits: [],
      findings: [],
      files: [],
      front: null,
    };
    await core.skinDuplicate(pkg, "my-drawn", "My drawn phone");
    const saved = new Promise<Download>((ok) => {
      core.on("download", (d) => {
        ok(d);
      });
    });
    core.skinExport({ ...pkg, id: "my-drawn", built_in: false });
    const { name, blob } = await saved;
    expect(name).toBe("my-drawn.ngfxe-skin");
    const files = readStoredZip(new Uint8Array(await blob.arrayBuffer()));
    expect(files?.map((f) => f.name)).toEqual(["skin.json", "front.svg"]);
    const manifest = JSON.parse(new TextDecoder().decode(files?.[0]?.bytes)) as Skin5Package;
    expect([manifest.schema, manifest.id, manifest.title]).toEqual(["ngfxe.skin/5", "my-drawn", "My drawn phone"]);
    expect(new TextDecoder().decode(files?.[1]?.bytes)).toBe(svgPictures()["front.svg"]);
  });

  it("check the two-pose package against the two-pose phone's face: its sub display and its poses its own", async () => {
    const core = createMockCore({ skins: "poses" });
    const pkg = {
      id: "demo-poses",
      title: "",
      built_in: true,
      skins: [],
      fits: [],
      findings: [],
      files: [],
      front: null,
    };
    const opened = await core.skinOpen(pkg);
    const c = await core.skinCheck(opened.manifest);
    expect(c.board).toBe("ef56-0100");
    const rows = (view: number) => c.views.find((v) => v.view === view)?.rows ?? [];
    // nothing of either front is a name the phone lacks
    expect(c.views.flatMap((v) => v.rows).filter((r) => r.state === "not_on_phone")).toEqual([]);
    // closed: the sub display placed, the closed pose shown and the open pose not (its move's row)
    expect(rows(0).find((r) => r.kind === "display" && r.name === "sub")?.state).toBe("placed");
    expect(
      rows(0)
        .filter((r) => r.kind === "pose")
        .map((r) => [r.name, r.state]),
    ).toEqual([
      ["closed", "placed"],
      ["open", "unplaced"],
    ]);
    // open: the main display placed
    expect(rows(1).find((r) => r.kind === "display" && r.name === "main")?.state).toBe("placed");
  });

  it("fit the two-pose phone to a desktop window's stage in either pose, at one size and at a device pixel a pixel", () => {
    const bare = barFace(128, 128, [], NAMES);
    const face: Face = {
      ...bare,
      displays: POSES_DISPLAYS.map((d) => ({ ...d })),
      form: "fold",
      poses: posesOfFace(NAMES),
    };
    const skin = faceSkinOf(posesPackage(), face, posesPictures())[0];
    const p = skin ? photoPresenter(face, skin) : null;
    if (!p) throw new Error("no photo presenter");
    // a 1440 x 900 window's stage beside the menu docked open, between the top bar and the status bar
    const room = { width: 1440 - 400, height: 900 - 48 - 40, dpr: 1 };
    const poses = face.poses.map(
      (_, pose) => (scale: number, dpr: number) => p.layout({ pose, views: p.shown(pose), scale, dpr }),
    );
    // as large as every pose fits: the open phone stands in the stage crisp, a device pixel a phone pixel
    const fit = posesFit(room, poses);
    expect(fit).toEqual({ scale: 1, dpr: 1 });
    poses.forEach((at, pose) => {
      expect(standsIn(at(fit.scale, fit.dpr), room), face.poses[pose]?.id).toEqual({ x: true, y: true });
    });
  });

  it("draw an edge around each drawn phone's screen, between its display and the glass", () => {
    const look = svgPackage().looks[0];
    const screen = look?.kind === "picture" ? look.views[0]?.screens?.[0]?.rect : undefined;
    if (screen === undefined) throw new Error("no screen");
    const [sx, sy, sw, sh] = screen;
    for (const [file, svg] of [
      ["front.svg", svgPictures()["front.svg"] ?? ""],
      ["front-side.svg", turnedPictures()["front-side.svg"] ?? ""],
    ] as const) {
      const rects = [...svg.matchAll(/<rect x="(\d+)" y="(\d+)" width="(\d+)" height="(\d+)"[^>]*fill="([^"]+)"/g)].map(
        (m) => ({ box: [m[1], m[2], m[3], m[4]].map(Number), fill: m[5] ?? "" }),
      );
      const at = rects.findIndex((r) => r.box.join() === screen.join());
      expect(at, file).toBeGreaterThan(0);
      // the shape drawn just before the display: around it on every side, in a colour of its own (the glass's a
      // gradient)
      const [x = 0, y = 0, w = 0, h = 0] = rects[at - 1]?.box ?? [];
      expect([x < sx, y < sy, x + w > sx + sw, y + h > sy + sh], file).toEqual([true, true, true, true]);
      expect(rects[at - 1]?.fill, file).not.toMatch(/^url\(/);
    }
  });
});
