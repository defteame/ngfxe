// SPDX-License-Identifier: MPL-2.0
// The catalog browser's server (`node server/main.ts`; Node 22.18 or later runs the TypeScript with its types
// stripped): reads the catalog, watches its folder and serves the page until SIGTERM or Ctrl-C. Exit codes: 0 a clean
// stop (or `--check` read every file), 1 a failure (the port taken, or `--check` found an unreadable file), 2 usage.

import { type AddressInfo } from "node:net";

import { type Config, ConfigError, HELP, PACKAGE_DIR, configOf } from "./config.ts";
import { Catalog } from "./catalog/catalog.ts";
import { type App, createApp } from "./http/app.ts";
import { errorText } from "./text.ts";
import { type Watching, watchCatalog } from "./watch.ts";

export interface Running {
  app: App;
  catalog: Catalog;
  /** The page's address. */
  url: string;
  stop: () => Promise<void>;
}

function summary(catalog: Catalog): string {
  const { index } = catalog.current;
  const errors = index.problems.filter((p) => p.level === "error").length;
  const warnings = index.problems.length - errors;
  return `${index.products.length} product types, ${index.items.length} inventory items, ${index.files.photos} photos, read in ${index.load_ms} ms; ${errors} files unreadable, ${warnings} warnings`;
}

/** Reads the catalog, starts the server and the watch. */
export async function start(config: Config, log: (line: string) => void = console.log): Promise<Running> {
  const catalog = new Catalog(config.catalog, config.pictures, config.originals);
  await catalog.refresh();
  log(`the catalog: ${catalog.rootPath}`);
  log(`the pictures: ${catalog.picturesPath}`);
  log(summary(catalog));
  log(
    catalog.originalsPath === null
      ? "the originals held outside the repository: none served (--originals names their folder)"
      : `the originals held outside the repository: served from ${catalog.originalsPath}`,
  );
  const app = createApp(config, catalog);
  await app.publish(catalog.current);

  let vite: { close: () => Promise<void> } | null = null;
  if (config.dev) {
    // the page from its sources with hot reload: Vite handles every request outside the server's own routes
    const { createServer } = await import("vite");
    const dev = await createServer({
      root: PACKAGE_DIR,
      appType: "spa",
      server: { middlewareMode: true, hmr: { server: app.server } },
    });
    app.fallthrough = (req, res) => {
      dev.middlewares(req, res, () => {
        res.statusCode = 404;
        res.end();
      });
    };
    vite = dev;
  }

  await new Promise<void>((ok, fail) => {
    app.server.once("error", fail);
    app.server.listen(config.port, config.host, () => {
      app.server.off("error", fail);
      ok();
    });
  });
  const address = app.server.address() as AddressInfo;
  const shown = ["0.0.0.0", "::"].includes(config.host)
    ? "localhost"
    : config.host.includes(":")
      ? `[${config.host}]`
      : config.host;
  const url = `http://${shown}:${address.port}/`;

  const watching: Watching = watchCatalog(catalog, {
    watch: config.watch,
    pollMs: config.pollMs,
    log,
    onChange: (reading) => {
      log(`read again (reading ${reading.index.reading}): ${summary(catalog)}`);
      app.publish(reading).catch((e: unknown) => {
        log(`the open pages were not told of reading ${reading.index.reading} (${errorText(e)})`);
      });
    },
  });
  log(`the folders are ${watching.how}`);
  log(`listening on ${url}${config.dev ? " (development: the page from its sources)" : ""}`);
  if (!["127.0.0.1", "::1", "localhost"].includes(config.host)) {
    log(
      `note: listening on ${config.host}, beyond this computer's loopback — the catalog carries Nokia's press photos: keep the port to this computer`,
    );
  }

  return {
    app,
    catalog,
    url,
    async stop() {
      watching.close();
      await vite?.close();
      await app.close();
    },
  };
}

async function main(): Promise<number> {
  let config: Config | "help";
  try {
    config = configOf(process.argv.slice(2), process.env);
  } catch (e) {
    if (!(e instanceof ConfigError)) throw e;
    console.error(`${e.message}\n\n${HELP}`);
    return 2;
  }
  if (config === "help") {
    console.log(HELP);
    return 0;
  }
  if (config.check) {
    const catalog = new Catalog(config.catalog, config.pictures);
    await catalog.refresh();
    const { index } = catalog.current;
    console.log(`the catalog: ${catalog.rootPath}`);
    console.log(`the pictures: ${catalog.picturesPath}`);
    console.log(summary(catalog));
    for (const p of index.problems)
      console.log(`${p.level}: ${p.file}${p.at === undefined ? "" : ` (${p.at})`}: ${p.message}`);
    return index.problems.some((p) => p.level === "error") ? 1 : 0;
  }
  let running: Running;
  try {
    running = await start(config);
  } catch (e) {
    const code = (e as NodeJS.ErrnoException).code;
    if (code === "EADDRINUSE")
      console.error(`port ${config.port} on ${config.host} is taken: choose another with --port`);
    else console.error(e);
    return 1;
  }
  await new Promise<void>((done) => {
    const stop = () => {
      process.off("SIGINT", stop);
      process.off("SIGTERM", stop);
      // a second signal, or a stop that hangs, ends the process anyway
      setTimeout(() => process.exit(0), 3000).unref();
      void running.stop().then(done);
    };
    process.on("SIGINT", stop);
    process.on("SIGTERM", stop);
  });
  return 0;
}

// run as a program (not imported by a test)
if (process.argv[1] !== undefined && import.meta.filename === process.argv[1]) {
  process.exitCode = await main();
}
