// SPDX-License-Identifier: MPL-2.0
// A drop goes by what it holds: each dropped file routed by its extension, else its first bytes as
// `ngfxe_content::sniff` reads them; a folder whole to the list of phones; and the overlay's guess of a drag before the
// drop.

import { describe, expect, it } from "vitest";

import { extOf } from "../../core/files";
import { guessDrag, planDrop, routeOf } from "./dropRoute";

const file = (name: string, bytes: number[] | string) =>
  new File([typeof bytes === "string" ? new TextEncoder().encode(bytes) : new Uint8Array(bytes)], name);

/** A zip archive of `names` (each file empty, stored): its local headers, its central directory and its end record,
 *  as a zip writer lays them (APPNOTE 6.3.10 §4.3; the CRC-32s left 0, which routing never reads). */
function storedZip(names: string[]): Uint8Array<ArrayBuffer> {
  const enc = new TextEncoder();
  const parts: number[] = [];
  const central: number[] = [];
  const u16 = (a: number[], v: number) => a.push(v & 0xff, (v >> 8) & 0xff);
  const u32 = (a: number[], v: number) => a.push(v & 0xff, (v >> 8) & 0xff, (v >> 16) & 0xff, (v >>> 24) & 0xff);
  for (const name of names) {
    const n = [...enc.encode(name)];
    const at = parts.length;
    u32(parts, 0x04034b50);
    for (const v of [20, 0, 0, 0, 0]) u16(parts, v);
    for (const v of [0, 0, 0]) u32(parts, v);
    u16(parts, n.length);
    u16(parts, 0);
    parts.push(...n);
    u32(central, 0x02014b50);
    for (const v of [20, 20, 0, 0, 0, 0]) u16(central, v);
    for (const v of [0, 0, 0]) u32(central, v);
    for (const v of [n.length, 0, 0, 0, 0]) u16(central, v);
    u32(central, 0);
    u32(central, at);
    central.push(...n);
  }
  const end: number[] = [];
  u32(end, 0x06054b50);
  for (const v of [0, 0, names.length, names.length]) u16(end, v);
  u32(end, central.length);
  u32(end, parts.length);
  u16(end, 0);
  return new Uint8Array([...parts, ...central, ...end]);
}

/** A file's entry as a drop gives it (`webkitGetAsEntry`). */
function fileEntry(path: string, f: File): FileSystemEntry {
  return {
    isFile: true,
    isDirectory: false,
    name: f.name,
    fullPath: `/${path}`,
    file: (ok: (f: File) => void) => {
      ok(f);
    },
  } as unknown as FileSystemEntry;
}

/** A folder's entry, its children read in one batch. */
function folderEntry(path: string, children: FileSystemEntry[]): FileSystemEntry {
  let read = false;
  return {
    isFile: false,
    isDirectory: true,
    name: path,
    fullPath: `/${path}`,
    createReader: () => ({
      readEntries: (ok: (e: FileSystemEntry[]) => void) => {
        ok(read ? [] : children);
        read = true;
      },
    }),
  } as unknown as FileSystemEntry;
}

describe("a dropped file's route", () => {
  it("goes by its name's extension first: the content kinds', the list of phones' images'", async () => {
    for (const n of [
      "Game.jar",
      "Game.JAD",
      "Chess.SIS",
      "t.mid",
      "t.midi",
      "t.nrt",
      "t.ott",
      "a.amr",
      "p.gif",
      "p.JPG",
      "p.jpeg",
    ]) {
      expect(await routeOf(file(n, "?")), n).toBe("content");
    }
    for (const n of ["p.png", "p.bmp", "p.wbmp", "c.vcf", "e.vcs"])
      expect(await routeOf(file(n, "?")), n).toBe("content");
    // a firmware name wins over bytes that would read as content
    for (const n of ["phone.nor", "mcu.bin", "x.fls", "d.img", "cache.zip"]) {
      expect(await routeOf(file(n, "MThd")), n).toBe("firmware");
    }
    expect([extOf("a.b.JAR"), extOf("jar"), extOf(".jar"), extOf("")]).toEqual(["jar", "", "", ""]);
  });

  it("else by its first bytes, as ngfxe-content sniffs them", async () => {
    const content: [string, number[] | string][] = [
      ["tone", "MThd\0\0\0\x06\0\0\0\x01"],
      ["notes.txt", "﻿\r\n begin:vcard\r\nVERSION:2.1\r\nEND:VCARD"],
      ["cal", "BEGIN:VCALENDAR\r\n"],
      ["descriptor", "MIDlet-Name: G\nMIDlet-Jar-URL: g.jar\n"],
      ["archive", [0x50, 0x4b, 0x03, 0x04, 0x14]],
      ["picture", [0xff, 0xd8, 0xff, 0xe0]],
      ["picture2", "GIF89a\x01\0\x01\0"],
      ["speech", "#!AMR\n"],
      ["ringing", [0x02, 0x4a, 0x3a, 0x80]],
      ["symbian", [1, 0, 0, 0, 0x12, 0x3a, 0x00, 0x10, 0x19, 0x04, 0x00, 0x10]],
      ["symbian9", [0x7a, 0x1a, 0x20, 0x10, 0, 0, 0, 0]],
    ];
    for (const [n, b] of content) expect(await routeOf(file(n, b)), n).toBe("content");
    // music and video by their frames and boxes, whatever the name
    const media: [string, number[] | string][] = [
      ["tagged", "ID3\x04\0\0\0\0\0\0"],
      ["tagless", [0xff, 0xf3, 0x70, 0xc4, 0, 0, 0, 0]],
      ["adts", [0xff, 0xf1, 0x5c, 0x40, 0x02, 0x3f, 0xfc]],
      ["clip", "\0\0\0\x1cftyp3gp4\0\0\x02\0"],
      ["m4a", "\0\0\0\x1cftypM4A \0\0\x02\0"],
      ["wave", "RIFF\0\0\0\0WAVEfmt "],
    ];
    for (const [n, b] of media) expect(await routeOf(file(n, b)), n).toBe("content");
    for (const n of ["s.mp3", "s.aac", "c.3gp", "s.m4a", "s.wav", "v.mp4", "t.nth"])
      expect(await routeOf(file(n, "?")), n).toBe("content");
    const firmware: [string, number[] | string][] = [
      ["manifest", "Manifest-Version: 1.0\nMIDlet-Name: G\nMIDlet-1: G, , a.B\n"],
      ["dump.dat", [0xff, 0xff, 0x00, 0x12]],
      ["bitmap-like", "BM12"],
      ["almost", [0x02, 0x4a, 0x3a]],
      ["another system's", [1, 0, 0, 0, 0x37, 0x00, 0x00, 0x10, 0x19, 0x04, 0x00, 0x10]],
      ["", []],
    ];
    for (const [n, b] of firmware) expect(await routeOf(file(n, b)), n).toBe("firmware");
  });
});

describe("a dropped zip whose name says nothing", () => {
  it("is a phone's when it holds a phone folder's medium (Export phone's, saved under a name a browser made up): the list of phones', never a JAR's", async () => {
    // Export phone's zip under a GUID with no extension: its archive holds the phone's folder, its medium under media/
    const phone = new File(
      [storedZip(["my-phone/image.stamp", "my-phone/media/flash.nor", "my-phone/rtc.txt"])],
      "3f2b8c1e-9d4a-4c6b-8e2f-7a1d5b9c0e34",
    );
    expect(await routeOf(phone)).toBe("firmware");
    const plan = await planDrop([], [{ file: phone, path: phone.name }]);
    expect(plan.firmware.map((f) => f.path)).toEqual([phone.name]);
    expect(plan.content).toEqual([]);
    // a JAR under such a name stays a phone's content: its archive holds no phone folder
    const jar = new File([storedZip(["META-INF/MANIFEST.MF", "a/Game.class"])], "game");
    expect(await routeOf(jar)).toBe("content");
    // a medium not in a phone folder's media/ (at the root, or deeper) is no phone's zip
    expect(await routeOf(new File([storedZip(["media/flash.nor"])], "a"))).toBe("content");
    expect(await routeOf(new File([storedZip(["p/q/media/flash.nor"])], "b"))).toBe("content");
  });
});

describe("a drop's plan", () => {
  it("takes a folder whole to the list of phones, and routes each loose file", async () => {
    const nor = file("phone.nor", [0xff, 0xff]);
    const inFolder = file("Game.jar", "PK\x03\x04");
    const jar = file("Game.jar", "PK\x03\x04");
    const plan = await planDrop(
      [
        folderEntry("old-phone", [fileEntry("old-phone/phone.nor", nor), fileEntry("old-phone/Game.jar", inFolder)]),
        fileEntry("Game.jar", jar),
      ],
      [{ file: file("logo.gif", "GIF87a"), path: "logo.gif" }],
    );
    expect(plan.content.map((f) => f.name)).toEqual(["Game.jar", "logo.gif"]);
    expect(plan.firmware.map((f) => f.path)).toEqual(["old-phone/phone.nor", "old-phone/Game.jar"]);
    expect(plan.skins).toEqual([]);
  });

  it("on a running phone's view takes every file, a folder's too, for the phone, never for firmware; a skin stays a skin", async () => {
    const nor = file("phone.nor", [0xff, 0xff]);
    const song = file("song.wav", "RIFF\0\0\0\0WAVEfmt ");
    const zip = file("my-skin.ngfxe-skin", "PK");
    const plan = await planDrop(
      [folderEntry("old-phone", [fileEntry("old-phone/phone.nor", nor)]), fileEntry("my-skin.ngfxe-skin", zip)],
      [{ file: song, path: "song.wav" }],
      { toPhone: true },
    );
    expect(plan.content.map((f) => f.name)).toEqual(["phone.nor", "song.wav"]);
    expect(plan.firmware).toEqual([]);
    expect(plan.skins.map((f) => f.path)).toEqual(["my-skin.ngfxe-skin"]);
  });

  it("takes a skin package, zipped or its folder, to be installed as a skin", async () => {
    const zip = file("my-skin.ngfxe-skin", "PK");
    const manifest = file("skin.json", '{"schema": "ngfxe.skin/5"}');
    const png = file("front.png", [0x89, 0x50, 0x4e, 0x47]);
    const plan = await planDrop(
      [
        folderEntry("my-other", [fileEntry("my-other/skin.json", manifest), fileEntry("my-other/front.png", png)]),
        fileEntry("my-skin.ngfxe-skin", zip),
      ],
      [],
    );
    expect(plan.skins.map((f) => f.path)).toEqual(["my-other/skin.json", "my-other/front.png", "my-skin.ngfxe-skin"]);
    expect(plan.content).toEqual([]);
    expect(plan.firmware).toEqual([]);
  });

  it("takes a retired folder with a skin.toml for a skin too: the install says why not", async () => {
    const old = file("skin.toml", 'schema = "ngfxe.skin/1"');
    const plan = await planDrop([folderEntry("old-skin", [fileEntry("old-skin/skin.toml", old)])], []);
    expect(plan.skins.map((f) => f.path)).toEqual(["old-skin/skin.toml"]);
    expect(plan.firmware).toEqual([]);
  });
});

describe("a drag, before the drop", () => {
  it("is content when the browser types every item as a content kind, else not known", () => {
    const dt = (types: string[]) =>
      ({ items: types.map((type) => ({ kind: "file", type })) }) as unknown as DataTransfer;
    expect(guessDrag(dt(["image/gif", "application/x-java-archive", "text/x-vcard", "audio/midi"]))).toBe("content");
    expect(guessDrag(dt(["image/gif", ""]))).toBe("unknown");
    expect(guessDrag(dt(["application/octet-stream"]))).toBe("unknown");
    expect(guessDrag(dt([]))).toBe("unknown");
    expect(guessDrag(null)).toBe("unknown");
  });
});
