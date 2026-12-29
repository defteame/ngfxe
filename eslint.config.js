// SPDX-License-Identifier: MPL-2.0
// The web workspace's lint (ESLint flat config): one set of rules for its packages and the browser drivers —
// typescript-eslint's strict, type-checked rules, the Rules of React for the app's sources (eslint-plugin-react-hooks),
// and a few of the repository's own: no console output left in a page's code, no `any`, no non-null assertions, the
// words a person reads (the kit's lint/words.mjs: no internal ID, no command line's flag, no "the core" on screen), and
// a helper taken from its one home (the kit's lint/homes.mjs: the page's storage, a thrown value's words, a command
// line, where things are on the page, how the device is held, the emulator's controls for a phone, a phone's keys).
// Each package's `npm run lint` and the workspace's (`npm run lint` here, the fast tier's step: the browser drivers,
// the deployment's scripts, the tools' scripts and pages) read this file. ESLint, its rules and Prettier are the
// workspace's own tools (the root package.json's devDependencies), typescript-eslint excepted (below).
import { createRequire } from "node:module";

import js from "@eslint/js";
import reactHooks from "eslint-plugin-react-hooks";
import globals from "globals";

import { homesPlugin, storageGlobals } from "./src/shared/libs/ui/ngfxe-ui-kit/lint/homes.mjs";
import { uiWordsRule } from "./src/shared/libs/ui/ngfxe-ui-kit/lint/words.mjs";

// typescript-eslint is installed in the app's package, beside the compiler it reads the sources with: its range ends
// below TypeScript 7, the root's (which only the packages with no page type-check with: @ngfxe/core,
// @ngfxe/host-web, @ngfxe/fw-studio-client), so it stays where the app's own TypeScript 6 resolves for it (every UI
// package pins 6) -- declared at the root, it would meet the root's 7
const tseslint = createRequire(new URL("./src/emulator/apps/ngfxe-app-ui/package.json", import.meta.url))(
  "typescript-eslint",
);

export default tseslint.config(
  {
    ignores: [
      "**/dist/**",
      "**/coverage/**",
      "**/node_modules/**",
      // made by `cargo xtask gen ts` and `cargo xtask web`
      "src/emulator/libs/app/ngfxe-core/src/generated/**",
      "src/emulator/libs/app/ngfxe-core/wasm/*.js",
      "src/shared/libs/ui/ngfxe-preview/wasm/*.js",
      "src/firmware-tools/libs/facade/ngfxe-fw-studio-client/src/generated/**",
      "src/firmware-tools/libs/facade/ngfxe-fw-studio-client/wasm/*.js",
      "src/shared/libs/host/ngfxe-host-web/src/generated/**",
      // made by `cargo xtask catalog gen`
      "src/product-catalog/apps/ngfxe-catalog-browser/src/model/generated/**",
    ],
  },
  js.configs.recommended,
  { plugins: { ngfxe: homesPlugin } },
  {
    // a Node script reads its command line with `parseArgs`
    files: ["**/*.{js,mjs,ts,tsx}"],
    rules: { "ngfxe/parse-args": "error" },
  },
  {
    files: ["**/*.{ts,tsx}"],
    extends: [...tseslint.configs.strictTypeChecked, ...tseslint.configs.stylisticTypeChecked],
    languageOptions: {
      globals: globals.browser,
      parserOptions: { projectService: true, tsconfigRootDir: import.meta.dirname },
    },
    rules: {
      "@typescript-eslint/restrict-template-expressions": ["error", { allowNumber: true, allowBoolean: true }],
      "@typescript-eslint/no-confusing-void-expression": ["error", { ignoreArrowShorthand: true }],
      "@typescript-eslint/consistent-type-definitions": "off",
      "@typescript-eslint/no-unnecessary-condition": ["error", { allowConstantLoopConditions: true }],
      // a parameter unused on purpose has a leading underscore, as the compiler's own check (`noUnusedParameters`) has it
      "@typescript-eslint/no-unused-vars": ["error", { ignoreRestSiblings: true, argsIgnorePattern: "^_" }],
      "no-console": ["error", { allow: ["warn", "error"] }],
    },
  },
  {
    files: [
      "src/emulator/apps/ngfxe-app-ui/src/**/*.{ts,tsx}",
      "src/firmware-tools/apps/ngfxe-fw-studio-ui/src/**/*.{ts,tsx}",
      "src/product-catalog/apps/ngfxe-catalog-browser/src/**/*.{ts,tsx}",
      "src/shared/libs/ui/ngfxe-ui-kit/src/**/*.{ts,tsx}",
      "src/shared/libs/ui/ngfxe-brand/src/**/*.{ts,tsx}",
      "src/shared/libs/ui/ngfxe-preview/src/**/*.{ts,tsx}",
      "src/site/apps/ngfxe-site/src/**/*.{ts,tsx}",
    ],
    ...reactHooks.configs.flat.recommended,
  },
  {
    // the words on screen: the UIs' own sources, not their tests. Left out,
    // each for its reason:
    // - the app's demo core (core/mock.ts): the unit tests' stand-in for the emulator, and `?core=demo`'s, a
    //   developer's look without a firmware image; where it stands in for the Rust core's own text (a phone's title
    //   with the core's "--", a card's or a catalogue row's "on this machine") it writes that text as the core does,
    //   and the Rust side's checks hold those words, not the page's;
    // - the app's measurement panel (measure.ts): a developer's instrument, shown only when the page's address asks
    //   for it (`?dsp=lle&measure`), in the measurement's own words (LLE mode, the die, the held state);
    // - one line of the app's page.ts, disabled where it stands: the test drivers' hook (`window.__ngfxe`) rejecting a
    //   probe in the core's words, an answer to a driver that no person reads.
    files: [
      "src/emulator/apps/ngfxe-app-ui/src/**/*.{ts,tsx}",
      "src/firmware-tools/apps/ngfxe-fw-studio-ui/src/**/*.{ts,tsx}",
      "src/product-catalog/apps/ngfxe-catalog-browser/src/**/*.{ts,tsx}",
      "src/shared/libs/ui/ngfxe-ui-kit/src/**/*.{ts,tsx}",
      "src/shared/libs/ui/ngfxe-brand/src/**/*.{ts,tsx}",
      "src/shared/libs/ui/ngfxe-preview/src/**/*.{ts,tsx}",
      "src/site/apps/ngfxe-site/src/**/*.{ts,tsx}",
    ],
    ignores: [
      "**/*.test.{ts,tsx}",
      "**/test/**",
      "src/emulator/apps/ngfxe-app-ui/src/core/mock.ts",
      "src/emulator/apps/ngfxe-app-ui/src/features/developer/measure.ts",
    ],
    rules: { "no-restricted-syntax": uiWordsRule },
  },
  {
    // the pages' storage and a thrown value's words from their homes, in the sources that ship. Left out, each for
    // its reason:
    // - the homes themselves (the kit's storage.ts, `@ngfxe/host-web`'s text.ts);
    // - the diagnostics' collector (diag/collector.ts): it reads the storage of the window it is handed (a test's own)
    //   and records a thrown value's name and stack, not its words;
    // - the theme loader (ngfxe-ui-tokens' vite.ts): its storage calls are the text of the script the build writes
    //   into the page's head, which runs before any module.
    files: ["src/**/*.{ts,tsx}"],
    ignores: [
      "**/*.test.{ts,tsx}",
      "**/test/**",
      "src/shared/libs/ui/ngfxe-ui-kit/src/storage.ts",
      "src/shared/libs/host/ngfxe-host-web/src/text.ts",
      "src/emulator/apps/ngfxe-app-ui/src/diag/collector.ts",
      "src/shared/libs/ui/ngfxe-ui-tokens/src/vite.ts",
    ],
    rules: {
      "ngfxe/storage-home": "error",
      "ngfxe/error-text": "error",
      "no-restricted-globals": ["error", ...storageGlobals],
    },
  },
  {
    // the emulator's page lies turned in the window for a phone held to the right: its boxes, points, safe areas and
    // lengths, and those of the kit it is made of, come from the page's frame. The other pages never turn
    files: [
      "src/emulator/apps/ngfxe-app-ui/src/**/*.{ts,tsx}",
      "src/shared/libs/ui/ngfxe-brand/src/**/*.{ts,tsx}",
      "src/shared/libs/ui/ngfxe-preview/src/**/*.{ts,tsx}",
      "src/shared/libs/ui/ngfxe-ui-kit/src/**/*.{ts,tsx}",
    ],
    ignores: ["**/*.test.{ts,tsx}", "**/test/**", "src/shared/libs/ui/ngfxe-ui-kit/src/frame.ts"],
    rules: { "ngfxe/frame-home": "error" },
  },
  {
    files: ["src/**/*.{ts,tsx}"],
    ignores: ["**/*.test.{ts,tsx}", "src/shared/libs/ui/ngfxe-ui-kit/src/gravity.ts"],
    rules: { "ngfxe/gravity-home": "error" },
  },
  {
    // the emulator's own buttons for a running phone, in the files that draw its bar, and the menu's rail, whose button
    // is the same one beside a tablet's stage
    files: ["src/emulator/apps/ngfxe-app-ui/src/**/*.tsx"],
    ignores: [
      "**/*.test.tsx",
      "src/emulator/apps/ngfxe-app-ui/src/features/phone/shell/**",
      "src/emulator/apps/ngfxe-app-ui/src/features/phone/menu/MenuRail.tsx",
    ],
    rules: { "ngfxe/bar-home": "error" },
  },
  {
    // the keys of a phone, by the one list of them; the demo's own phones are made with their names
    files: ["src/emulator/apps/ngfxe-app-ui/src/**/*.{ts,tsx}"],
    ignores: [
      "**/*.test.{ts,tsx}",
      "src/emulator/apps/ngfxe-app-ui/src/test/**",
      "src/emulator/apps/ngfxe-app-ui/src/core/mock*.ts",
      "src/emulator/apps/ngfxe-app-ui/src/model/skin/keys.ts",
      "src/emulator/apps/ngfxe-app-ui/src/model/skin/keycaps.ts",
    ],
    rules: { "ngfxe/key-home": "error" },
  },
  {
    // the bar, View and the app's sheet: one for every phone
    files: ["src/emulator/apps/ngfxe-app-ui/src/features/phone/{registry,shell}/**/*.{ts,tsx}"],
    ignores: ["**/*.test.{ts,tsx}"],
    rules: { "ngfxe/every-phone": "error" },
  },
  {
    // the problems the catalog browser's server finds, which its Problems page shows
    files: [
      "src/product-catalog/apps/ngfxe-catalog-browser/server/catalog/checks.ts",
      "src/product-catalog/apps/ngfxe-catalog-browser/server/catalog/reading.ts",
      "src/product-catalog/apps/ngfxe-catalog-browser/server/schema.ts",
    ],
    rules: { "no-restricted-syntax": uiWordsRule },
  },
  {
    // what Node runs of the packages
    files: ["src/emulator/libs/app/ngfxe-core/test/**/*.ts"],
    languageOptions: { globals: globals.node },
  },
  {
    // the catalog browser's server and tests: they run in Node and may log
    files: [
      "src/product-catalog/apps/ngfxe-catalog-browser/server/**/*.ts",
      "src/product-catalog/apps/ngfxe-catalog-browser/test/**/*.ts",
    ],
    languageOptions: { globals: globals.node },
    rules: { "no-console": "off" },
  },
  {
    files: ["**/*.{js,mjs}"],
    languageOptions: { globals: { ...globals.node, ...globals.browser } },
  },
  {
    // the measurement tools' scripts, which Bun runs as well as Node (JavaScriptCore, Safari's engine)
    files: ["tools/lab/ngfxe-xlat-web/js/**/*.mjs", "tools/measure/ngfxe-bench/js/**/*.mjs"],
    languageOptions: { globals: { Bun: "readonly" } },
  },
);
