// SPDX-License-Identifier: MPL-2.0
// The workspace's own ESLint rules that point to a helper's one home: the page's storage through the kit
// (`storageOf`, `pageStorage` in ./src/storage.ts), a thrown value's words through `errorText`
// (`@ngfxe/host-web/text`), a Node script's command line through `node:util`'s `parseArgs`, and where things are on the
// page and how large it is through its frame (`boxOf`, `pointOf`, … in ./src/frame.ts, `--view-h`, `--safe-top`, … in
// ./src/styles.css), which alone knows how the page lies in the window. The root's
// eslint.config.js applies them and names the files each leaves out, and why.

/** A member `x.localStorage` or `x.sessionStorage` read outside a call to `storageOf`. */
const storageHome = {
  meta: {
    type: "problem",
    messages: { home: "the page's storage comes from the kit: `storageOf` or `pageStorage` (@ngfxe/ui-kit/storage)" },
    schema: [],
  },
  create(context) {
    const stores = new Set(["localStorage", "sessionStorage"]);
    const insideStorageOf = (node) => {
      for (let n = node.parent; n; n = n.parent) {
        if (n.type === "CallExpression" && n.callee.type === "Identifier" && n.callee.name === "storageOf") return true;
      }
      return false;
    };
    return {
      MemberExpression(node) {
        if (!node.computed && node.property.type === "Identifier" && stores.has(node.property.name)) {
          if (!insideStorageOf(node)) context.report({ node, messageId: "home" });
        }
      },
    };
  },
};

/** `x instanceof Error ? … : …`: a thrown value's words by hand. */
const errorText = {
  meta: {
    type: "problem",
    messages: { home: "a thrown value's words come from `errorText` (@ngfxe/host-web/text)" },
    schema: [],
  },
  create(context) {
    return {
      ConditionalExpression(node) {
        const t = node.test;
        if (
          t.type === "BinaryExpression" &&
          t.operator === "instanceof" &&
          t.right.type === "Identifier" &&
          t.right.name === "Error"
        ) {
          context.report({ node, messageId: "home" });
        }
      },
    };
  },
};

/** `argv.indexOf(…)` or `process.argv.includes(…)`: a command line read by hand. */
const parseArgs = {
  meta: {
    type: "problem",
    messages: {
      home: "a command line is read by `node:util`'s `parseArgs` (strict: an option it does not know is refused)",
    },
    schema: [],
  },
  create(context) {
    const isArgv = (o) =>
      (o.type === "Identifier" && o.name === "argv") ||
      (o.type === "MemberExpression" && !o.computed && o.property.type === "Identifier" && o.property.name === "argv");
    return {
      CallExpression(node) {
        const c = node.callee;
        if (
          c.type === "MemberExpression" &&
          !c.computed &&
          c.property.type === "Identifier" &&
          (c.property.name === "indexOf" || c.property.name === "includes") &&
          isArgv(c.object)
        ) {
          context.report({ node, messageId: "home" });
        }
      },
    };
  },
};

/** The browser's own answers, in the window's directions: what each is taken from instead. */
const RAW = new Map([
  ["getBoundingClientRect", "`boxOf`"],
  ["clientX", "`pointOf`"],
  ["clientY", "`pointOf`"],
  ["pageX", "`pointOf`"],
  ["pageY", "`pointOf`"],
  ["elementFromPoint", "`elementAt`"],
  ["elementsFromPoint", "`elementAt`"],
  ["innerWidth", "`frameNow`"],
  ["innerHeight", "`frameNow`"],
]);
const SAFE_AREA = /env\(\s*safe-area-inset-/;
/** A length of the window's in a style or a class name (`90vw`, `100dvh`). */
const WINDOW_LENGTH = /(?:^|[^\w.#-])\d*\.?\d+[dsl]?v(?:w|h|min|max)\b/;

/** A box, a point, a safe area or a length of the window's, not of the page's frame. */
const frameHome = {
  meta: {
    type: "problem",
    messages: {
      home: "{{raw}} is the window's, which a turned page isn't: {{home}} (@ngfxe/ui-kit/frame)",
      safe: "a safe area comes from the page's frame: `var(--safe-top)`, `--safe-right`, `--safe-bottom`, `--safe-left`",
      length: "a length of the window comes from the page's frame: `var(--view-w)`, `var(--view-h)`",
    },
    schema: [],
  },
  create(context) {
    const name = (node, key) => {
      const home = !node.computed && key.type === "Identifier" ? RAW.get(key.name) : undefined;
      if (home !== undefined) context.report({ node: key, messageId: "home", data: { raw: key.name, home } });
    };
    const words = (node, text) => {
      if (SAFE_AREA.test(text)) context.report({ node, messageId: "safe" });
      if (WINDOW_LENGTH.test(text)) context.report({ node, messageId: "length" });
    };
    return {
      MemberExpression: (node) => name(node, node.property),
      // `const { clientX } = e`
      "ObjectPattern > Property": (node) => name(node, node.key),
      Literal(node) {
        if (typeof node.value === "string") words(node, node.value);
      },
      TemplateElement: (node) => words(node, node.value.cooked ?? ""),
    };
  },
};

/** The rules as an ESLint plugin. */
export const homesPlugin = {
  rules: { "storage-home": storageHome, "error-text": errorText, "parse-args": parseArgs, "frame-home": frameHome },
};

/** The bare globals the storage rule's member form cannot see, for `no-restricted-globals`. */
export const storageGlobals = ["localStorage", "sessionStorage"].map((name) => ({
  name,
  message: "the page's storage comes from the kit: `storageOf` or `pageStorage` (@ngfxe/ui-kit/storage)",
}));
