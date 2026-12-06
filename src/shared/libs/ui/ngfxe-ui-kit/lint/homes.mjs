// SPDX-License-Identifier: MPL-2.0
// The workspace's own ESLint rules that point to a helper's one home: the page's storage through the kit
// (`storageOf`, `pageStorage` in ./src/storage.ts), a thrown value's words through `errorText`
// (`@ngfxe/host-web/text`), and a Node script's command line through `node:util`'s `parseArgs`. The root's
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

/** The rules as an ESLint plugin. */
export const homesPlugin = {
  rules: { "storage-home": storageHome, "error-text": errorText, "parse-args": parseArgs },
};

/** The bare globals the storage rule's member form cannot see, for `no-restricted-globals`. */
export const storageGlobals = ["localStorage", "sessionStorage"].map((name) => ({
  name,
  message: "the page's storage comes from the kit: `storageOf` or `pageStorage` (@ngfxe/ui-kit/storage)",
}));
