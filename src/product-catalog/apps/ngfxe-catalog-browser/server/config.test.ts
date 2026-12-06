// SPDX-License-Identifier: MPL-2.0
// The settings: the command line over the environment over the defaults, the default catalog and pictures folders,
// and what is refused.
import { existsSync } from "node:fs";
import { join } from "node:path";

import { afterAll, describe, expect, it } from "vitest";

import { cleanup, tempDir } from "../test/support.ts";
import { ConfigError, DEFAULT_PORT, configOf, defaultCatalog, defaultPictures } from "./config.ts";

afterAll(cleanup);

describe("the server's settings", () => {
  it("listens on this computer alone, on its own port, unless told otherwise", () => {
    const c = configOf([], {});
    if (c === "help") throw new Error("help");
    expect(c).toMatchObject({
      host: "127.0.0.1",
      port: DEFAULT_PORT,
      watch: true,
      pollMs: 0,
      dev: false,
      check: false,
      allowedHosts: [],
      // no held originals served unless their folder is named
      originals: null,
    });
    expect(c.catalog).toBe(defaultCatalog());
    expect(c.pictures).toBe(defaultPictures());
    // no cache folder: the server writes nothing
    expect(c).not.toHaveProperty("cacheDir");
  });

  it("takes the command line first, then the environment", () => {
    const env = {
      CATALOG_DIR: "/env/catalog",
      CATALOG_PICTURES_DIR: "/env/pictures",
      HOST: "0.0.0.0",
      PORT: "9000",
      CATALOG_POLL_MS: "3000",
      CATALOG_ALLOWED_HOSTS: "Catalog.Lan, other",
      CATALOG_ORIGINALS_DIR: "/env/originals",
    };
    expect(configOf([], env)).toMatchObject({
      catalog: "/env/catalog",
      pictures: "/env/pictures",
      originals: "/env/originals",
      host: "0.0.0.0",
      port: 9000,
      pollMs: 3000,
      allowedHosts: ["catalog.lan", "other"],
    });
    expect(
      configOf(
        [
          "--catalog",
          "/arg",
          "--pictures",
          "/arg/pictures",
          "--originals",
          "/arg/originals",
          "--host",
          "::1",
          "--port",
          "9001",
          "--poll",
          "0",
          "--allow-host",
          "box",
          "--no-watch",
          "--dev",
          "--check",
        ],
        env,
      ),
    ).toMatchObject({
      catalog: "/arg",
      pictures: "/arg/pictures",
      originals: "/arg/originals",
      host: "::1",
      port: 9001,
      pollMs: 0,
      allowedHosts: ["box", "catalog.lan", "other"],
      watch: false,
      dev: true,
      check: true,
    });
    expect(configOf([], { CATALOG_ORIGINALS_DIR: "" })).toMatchObject({ originals: null });
    expect(configOf(["--help"], {})).toBe("help");
    expect(configOf(["--port", "1", "-h"], {})).toBe("help");
  });

  it("refuses what it does not know and what is not a number", () => {
    for (const argv of [
      ["--nope"],
      ["--port"],
      ["--originals"],
      ["--pictures"],
      ["--port", "eighty"],
      ["--port", "70000"],
      ["--poll", "-1"],
      ["--poll", "1.5"],
      // no cache setting: the server writes nothing
      ["--cache", "/c"],
    ]) {
      expect(() => configOf(argv, {}), argv.join(" ")).toThrow(ConfigError);
    }
    expect(() => configOf([], { PORT: "x" })).toThrow("PORT");
  });

  it("takes the repository's data as the catalog, whether or not the folder is there (its absence is said when it is read)", () => {
    const product = tempDir();
    expect(defaultCatalog(product)).toBe(join(product, "data"));
    // this checkout's catalog
    expect(existsSync(join(defaultCatalog(), "SCHEMA.md"))).toBe(true);
  });

  it("takes the assets' product-catalog/ as the pictures' folder", () => {
    const repository = tempDir();
    expect(defaultPictures(repository)).toBe(join(repository, "modules", "ngfxe-assets", "product-catalog"));
    expect(defaultPictures()).toBe(
      join(defaultCatalog(), "..", "..", "..", "modules", "ngfxe-assets", "product-catalog"),
    );
  });
});
