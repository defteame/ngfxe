// SPDX-License-Identifier: MPL-2.0
// The web's built-in key map as text (`ngfxe_app_model::keymap::web_default_text`): `ngfxe-app-model`'s
// `keymaps/keymap.ini` (byte for byte) followed by its `keymaps/keymap-web.ini` (`[keys.web]`, `[shortcuts.web]`),
// which the key-map editor's "Built-in map" puts back. The two files are bundled as text in their own chunk, loaded
// when the editor asks.

/** The built-in map's text, with the Rust function's line ends (LF) and its blank line between the two files. */
export async function builtinKeymapText(): Promise<string> {
  const [base, web] = await Promise.all([
    import("../../../../libs/app/ngfxe-app-model/keymaps/keymap.ini?raw"),
    import("../../../../libs/app/ngfxe-app-model/keymaps/keymap-web.ini?raw"),
  ]);
  let t = base.default.replace(/\r\n/g, "\n");
  if (!t.endsWith("\n")) t += "\n";
  return `${t}\n${web.default.replace(/\r\n/g, "\n")}`;
}
