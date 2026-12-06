// SPDX-License-Identifier: MPL-2.0
// The server's settings: the command line, then the environment, then the defaults.
//
// **Loopback by default** (`127.0.0.1`): the catalog carries Nokia's press photos, which must not be served beyond
// this computer.
//
// **Held originals** (SCHEMA.md, *The originals*) are served only from a folder named by `--originals`. Nothing else
// outside the catalog and its pictures is read, and nothing is written.

import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

import { errorText } from "./text.ts";

export interface Config {
  /** The catalog's folder. */
  catalog: string;
  /** The pictures' folder: each display copy at its record's `file`. */
  pictures: string;
  /** The held originals' folder, or null to serve none. */
  originals: string | null;
  host: string;
  port: number;
  /** Watch the folder with the operating system's change notifications. */
  watch: boolean;
  /** Also walk the folder every so many milliseconds (0: never), for a folder without change notifications. */
  pollMs: number;
  /** `Host` names allowed besides the loopback's: the check stops another site's page from reaching this server
   *  through a DNS name it controls. */
  allowedHosts: string[];
  /** Serve the page through Vite's development server (hot reload) instead of the built files. */
  dev: boolean;
  /** Read the catalog once, print what was found, and exit. */
  check: boolean;
  /** The built page's folder. */
  dist: string;
}

/** The package's folder, the product catalog's (`src/product-catalog`) and the repository's root. */
export const PACKAGE_DIR = resolve(fileURLToPath(new URL("..", import.meta.url)));
const PRODUCT = resolve(PACKAGE_DIR, "..", "..");
const REPOSITORY = resolve(PRODUCT, "..", "..");

export const DEFAULT_PORT = 8460;

export const HELP = `The catalog browser: a local web app over the product catalog's files.

  node server/main.ts [options]

  --catalog <dir>    the catalog's folder (CATALOG_DIR; default: this repository's src/product-catalog/data/)
  --pictures <dir>   the pictures' folder (CATALOG_PICTURES_DIR; default: this repository's
                     modules/ngfxe-assets/product-catalog/)
  --originals <dir>  serve the pictures' originals held outside the repository from this folder, as
                     <generation>/<folder>/<name>-original.<ext>
                     (CATALOG_ORIGINALS_DIR; default: none served)
  --host <address>   the address to listen on (HOST; default 127.0.0.1: this computer alone)
  --port <number>    the port (PORT; default ${DEFAULT_PORT})
  --poll <ms>        also walk the folder for changes every <ms> milliseconds (CATALOG_POLL_MS; default 0: rely on
                     the system's change notifications)
  --no-watch         turn the change notifications off; with no --poll, the catalog is read once
  --allow-host <name>  a host name requests may use beside localhost (CATALOG_ALLOWED_HOSTS, comma-separated)
  --dev              serve the page through Vite's development server (hot reload)
  --check            read the catalog once, print what was found and its problems, and exit (1 when a file
                     could not be read)
  --help             this text

The catalog is only read: nothing is ever written to it. It carries Nokia's press photos: do not serve it beyond
this computer.`;

/** A wrong setting: the server prints it with the help text and exits with 2. */
export class ConfigError extends Error {}

/** The catalog's folder when none is given: the product catalog's `data/`, beside its `apps/`. */
export function defaultCatalog(product = PRODUCT): string {
  return join(product, "data");
}

/** The pictures' folder when none is given: the assets' `product-catalog/`. */
export function defaultPictures(repository = REPOSITORY): string {
  return join(repository, "modules", "ngfxe-assets", "product-catalog");
}

/** The command line's options, read by `parseArgs`, strict: an option it does not know is refused. */
const OPTIONS = {
  catalog: { type: "string" },
  pictures: { type: "string" },
  originals: { type: "string" },
  host: { type: "string" },
  port: { type: "string" },
  poll: { type: "string" },
  "allow-host": { type: "string", multiple: true },
  "no-watch": { type: "boolean" },
  dev: { type: "boolean" },
  check: { type: "boolean" },
  help: { type: "boolean", short: "h" },
} as const;

/** The command line's values; one it refuses is a `ConfigError`. */
function optionsOf(argv: readonly string[]) {
  try {
    return parseArgs({ args: [...argv], options: OPTIONS, strict: true }).values;
  } catch (e) {
    throw new ConfigError(errorText(e));
  }
}

/** The settings from a command line and an environment, or `"help"`. */
export function configOf(argv: readonly string[], env: Readonly<Record<string, string | undefined>>): Config | "help" {
  const values = optionsOf(argv);
  if (values.help === true) return "help";
  const number = (flag: string, given: string | undefined, name: string, fallback: number, max: number): number => {
    const raw = given ?? env[name];
    if (raw === undefined || raw === "") return fallback;
    const n = Number(raw);
    if (!Number.isInteger(n) || n < 0 || n > max)
      throw new ConfigError(`${flag} (${name}): \`${raw}\` is not a whole number from 0 to ${max}`);
    return n;
  };
  const catalog = values.catalog ?? env.CATALOG_DIR;
  const pictures = values.pictures ?? env.CATALOG_PICTURES_DIR;
  const originals = values.originals ?? env.CATALOG_ORIGINALS_DIR;
  return {
    catalog: catalog === undefined || catalog === "" ? defaultCatalog() : catalog,
    pictures: pictures === undefined || pictures === "" ? defaultPictures() : pictures,
    originals: originals === undefined || originals === "" ? null : originals,
    host: values.host ?? env.HOST ?? "127.0.0.1",
    port: number("--port", values.port, "PORT", DEFAULT_PORT, 65535),
    watch: values["no-watch"] !== true,
    pollMs: number("--poll", values.poll, "CATALOG_POLL_MS", 0, 3_600_000),
    allowedHosts: [...(values["allow-host"] ?? []), ...(env.CATALOG_ALLOWED_HOSTS ?? "").split(",")]
      .map((h) => h.trim().toLowerCase())
      .filter((h) => h !== ""),
    dev: values.dev === true,
    check: values.check === true,
    dist: join(PACKAGE_DIR, "dist"),
  };
}
