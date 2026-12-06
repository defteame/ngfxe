// SPDX-License-Identifier: MPL-2.0
// The catalog's YAML files parsed, each kept while its size and modification time are unchanged, so a reload parses
// only what changed.

import { readFile } from "node:fs/promises";
import { join } from "node:path";

import type { Problem, YamlMap } from "../../src/model/wire.ts";
import { errorText } from "../text.ts";
import { parseYaml } from "../yaml.ts";
import { PARALLEL, type Scan, type Stamp, each } from "./walk.ts";

/** A parsed file, or its parse error, and the stamp it was read at. */
interface Cached extends Stamp {
  doc: YamlMap | null;
  error: string | null;
}

export class ParseCache {
  private readonly rootPath: string;
  /** By path from the catalog's root. */
  private readonly cache = new Map<string, Cached>();

  constructor(rootPath: string) {
    this.rootPath = rootPath;
  }

  /** Parses the walked YAML files that changed since they were last parsed. */
  async update(scan: Scan): Promise<void> {
    const stale = [...scan.stamps].filter(([rel, st]) => {
      if (st === null || !rel.endsWith(".yaml")) return false;
      const c = this.cache.get(rel);
      return c?.size !== st.size || c.mtimeMs !== st.mtimeMs;
    });
    await each(stale, PARALLEL, async ([rel, st]) => {
      if (st === null) return;
      const c: Cached = { ...st, doc: null, error: null };
      try {
        c.doc = parseYaml(await readFile(join(this.rootPath, rel), "utf8"));
      } catch (e) {
        c.error = errorText(e);
      }
      this.cache.set(rel, c);
    });
    for (const rel of this.cache.keys()) if ((scan.stamps.get(rel) ?? null) === null) this.cache.delete(rel);
  }

  /** A file as last parsed; a missing or unparsed file is a problem. */
  doc(rel: string, scan: Scan, problems: Problem[]): YamlMap | null {
    const c = (scan.stamps.get(rel) ?? null) === null ? undefined : this.cache.get(rel);
    if (c === undefined) {
      problems.push({ level: "error", kind: "unreadable", file: rel, message: "the file is not there" });
      return null;
    }
    if (c.error !== null) problems.push({ level: "error", kind: "unreadable", file: rel, message: c.error });
    return c.doc;
  }
}
