// SPDX-License-Identifier: MPL-2.0
// The words a person reads in the UIs, held by the lint: nothing on screen names an internal identifier, a command
// line's flag or the program's insides ("the core", "the session", "LLE mode", "this machine"), and the page writes a
// real dash, not ASCII "--".
//
// ESLint's `no-restricted-syntax`, one entry a rule, over the text of a UI's sources: string literals (a JSX
// attribute's among them), template literals' text and JSX text. A comment and a regular expression's pattern are
// not text a person reads, and are not looked at; the tests are left out by the configs that apply it. The apps, the
// landing site, the kit and the brand take it in the workspace's config (eslint.config.js at the root), which lists
// what each leaves out, and why.

// a rule: what it finds, the pattern (a regular expression's source, as an ESLint selector writes it: no "/") and
// what to say instead
const RULES = [
  {
    name: "internal-id",
    pattern: String.raw`\bplan \d{4}\b|\bWP [A-Z][A-Z0-9]*\.\d|\bngfxe:N\d{4}\b|\bnfw:[a-z]\d+\b|\bND-\d+\b`,
    flags: "",
    say: "an internal identifier: say what the control does, not where it came from",
  },
  {
    name: "cli-flag",
    pattern: String.raw`(?:^|[\s(])--[a-z][a-z0-9-]*[ =][\w"]`,
    flags: "",
    say: "a command line's flag: say what it does in the page's words",
  },
  {
    name: "double-dash",
    pattern: String.raw`\s--\s`,
    flags: "",
    say: 'a program\'s "--" between words: the page writes the dash "—"',
  },
  {
    name: "impl-mode",
    pattern: String.raw`\b[LH]LE mode\b|\bthe (?:LLE|machine) module\b`,
    flags: "",
    say: 'the DSP\'s mode as the program names it: say "LLE" or "HLE" alone',
  },
  {
    name: "this-machine",
    pattern: String.raw`\bthis machine\b`,
    flags: "i",
    say: '"this machine": "this computer" (the desktop) or "this browser" (the web)',
  },
  {
    name: "core",
    pattern: String.raw`\b(?:the|this|a|tools'|studio's) core\b`,
    flags: "i",
    say: '"the core" names the program\'s insides: "the emulator", "the flash image", or what it does',
  },
  {
    name: "session",
    pattern: String.raw`\bthe session\b`,
    flags: "i",
    say: '"the session" names the program\'s insides: "the phone", "the run", or what it does',
  },
];

/** `no-restricted-syntax`'s options: one selector a rule, over the three kinds of node that carry a page's text. */
export const uiWordsSyntax = RULES.map(({ name, pattern, flags, say }) => {
  const re = `/${pattern}/${flags}`;
  return {
    selector: `:matches(Literal[value=${re}], TemplateElement[value.cooked=${re}], JSXText[value=${re}])`,
    message: `Words on screen (${name}): ${say}.`,
  };
});

/** The rule's setting for a config's `rules`. */
export const uiWordsRule = ["error", ...uiWordsSyntax];
