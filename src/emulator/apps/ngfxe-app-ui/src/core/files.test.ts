// SPDX-License-Identifier: MPL-2.0
// Files in and out: a dropped folder walked (its files with their paths, in each folder's order, a reader's batches
// read to the end, an entry that cannot be read skipped), the pickers made with the test drivers' ids.

import { afterEach, describe, expect, it, vi } from "vitest";

import { createPickers, dropEntries, PICKERS, relPath, walkEntries } from "./files";

type Node = { name: string; children?: Node[]; broken?: boolean };

/** A fake `FileSystemEntry` tree (Chrome's shape: `fullPath`, `isFile`, callbacks; directories read in batches of 2). */
function entry(n: Node, parent = ""): FileSystemEntry {
  const fullPath = `${parent}/${n.name}`;
  if (!n.children) {
    return {
      name: n.name,
      fullPath,
      isFile: true,
      isDirectory: false,
      file(ok: (f: File) => void, fail: (e: Error) => void) {
        if (n.broken === true) fail(new Error("unreadable"));
        else ok(new File([n.name], n.name));
      },
    } as unknown as FileSystemEntry;
  }
  const kids = n.children.map((c) => entry(c, fullPath));
  return {
    name: n.name,
    fullPath,
    isFile: false,
    isDirectory: true,
    createReader() {
      let at = 0;
      return {
        readEntries(ok: (batch: FileSystemEntry[]) => void) {
          const batch = kids.slice(at, at + 2);
          at += 2;
          setTimeout(() => {
            ok(batch);
          }, 0);
        },
      };
    },
  } as unknown as FileSystemEntry;
}

afterEach(() => {
  document.body.innerHTML = "";
});

describe("a drop", () => {
  it("walks folders, every file with its path", async () => {
    const tree = entry({
      name: "phones",
      children: [
        { name: "a", children: [{ name: "phone.nor" }, { name: "options.ini" }, { name: "broken.bin", broken: true }] },
        { name: "b", children: [{ name: "media", children: [{ name: "a.nor" }] }, { name: "rtc.txt" }] },
        { name: "loose.nor" },
      ],
    });
    const files = await walkEntries([tree, entry({ name: "x.fls" })]);
    expect(files.map((f) => f.path)).toEqual([
      "x.fls",
      "phones/loose.nor",
      "phones/a/phone.nor",
      "phones/a/options.ini",
      "phones/b/rtc.txt",
      "phones/b/media/a.nor",
    ]);
    expect(files[0]?.file.name).toBe("x.fls");
  });

  it("takes the loose files where the browser gives no entries", () => {
    const f = new File(["x"], "die.nor");
    const dt = {
      items: [{ kind: "file", webkitGetAsEntry: () => null }],
      files: [f],
    } as unknown as DataTransfer;
    expect(dropEntries(dt)).toEqual({ entries: [], loose: [{ file: f, path: "die.nor" }] });
  });
});

describe("the pickers", () => {
  it("are made with the drivers' ids and hand their files over", () => {
    const got = vi.fn();
    const p = createPickers(document, got);
    for (const d of PICKERS) {
      const input = document.getElementById(d.id) as HTMLInputElement;
      expect(input.type).toBe("file");
      expect(input.hasAttribute("webkitdirectory")).toBe(d.folder);
      // several at once: images, and skin packages
      expect(input.multiple).toBe(d.purpose === "images" || d.purpose === "skins");
    }
    const open = document.getElementById("ngfxe_open") as HTMLInputElement;
    const click = vi.spyOn(open, "click");
    p.pick("images");
    expect(click).toHaveBeenCalled();
    const f = new File(["x"], "die.nor");
    Object.defineProperty(open, "files", { value: [f], configurable: true });
    open.dispatchEvent(new Event("change"));
    expect(got).toHaveBeenCalledWith([{ file: f, path: "die.nor" }], "images");
    // Import an instance…: the zip Export instance saved, handed to the import as a file of its own
    const instance = document.getElementById("ngfxe_instance") as HTMLInputElement;
    expect(instance.accept).toBe(".zip,application/zip");
    const zip = new File(["PK"], "desk-phone.zip");
    Object.defineProperty(instance, "files", { value: [zip], configurable: true });
    instance.dispatchEvent(new Event("change"));
    expect(got).toHaveBeenLastCalledWith([{ file: zip, path: "desk-phone.zip" }], "images");
    p.dispose();
    expect(document.getElementById("ngfxe_open")).toBeNull();
  });

  it("keep a folder's relative paths", () => {
    const f = new File(["x"], "final.nor");
    Object.defineProperty(f, "webkitRelativePath", { value: "dies/ab12/r3/final.nor" });
    expect(relPath(f)).toBe("dies/ab12/r3/final.nor");
    expect(relPath(new File(["x"], "a.nor"))).toBe("a.nor");
  });
});
