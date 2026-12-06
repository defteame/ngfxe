// SPDX-License-Identifier: MPL-2.0
// The ways to add a look, as items of a menu (the package row's +, its ⋯, the look's crumb): a picture look from a
// file (its dialog asks the picture and its rights), one like each picture look of the package (its views, outlines
// and pictures, the pictures replaced after), a generic look, and a 3D model look turned off with why (the app draws
// none yet). Each is off, with why, where the package holds the most looks it may.

import { BoxIcon, CopyPlusIcon, ImageIcon, PaletteIcon } from "lucide-react";
import { useMemo } from "react";

import { MenuItem, MenuItemText, MenuLabel } from "@ngfxe/ui-kit/components/menu";

import { LIMITS, packageTreeOf, type PackageNode } from "../../model/skin-edit/structure";
import { addGenericLook, addLookLike } from "../../model/skin-edit/structureOps";
import { dashes } from "../../shared/lib/text";
import { docNow, useSession, useSessionStore } from "./session";
import { applyOp, askStructure } from "./structureState";

/** Why a look cannot be added where the package is full. */
const FULL = `A skin holds ${String(LIMITS.looks)} looks at most.`;

/** An item's two lines: what it does, and a line on it (the kit's two-line row: its icon on the first). */
function Two({ words, note }: { words: string; note: string }) {
  return <MenuItemText title={words} note={note} />;
}

export function AddLookItems() {
  const session = useSessionStore();
  const treeText = useSession((s) => JSON.stringify(packageTreeOf(docNow(s))));
  const tree = useMemo(() => JSON.parse(treeText) as PackageNode, [treeText]);
  const full = tree.looks.length >= LIMITS.looks;
  const doc = () => docNow(session.getState());
  return (
    <>
      <MenuLabel>{full ? FULL : `Add a look to ${dashes(tree.title)}`}</MenuLabel>
      <MenuItem
        disabled={full}
        data-add-look="picture"
        onSelect={() => {
          askStructure(session, { kind: "picture-look" });
        }}
      >
        <ImageIcon aria-hidden="true" />
        <Two words="Picture look from a file…" note="A photo or an SVG drawing of the front; more views after" />
      </MenuItem>
      {tree.looks
        .filter((l) => l.kind === "picture")
        .map((l) => (
          <MenuItem
            key={l.id}
            disabled={full}
            data-add-look={`like:${l.id}`}
            onSelect={() => {
              applyOp(session, addLookLike(doc(), l.look));
            }}
          >
            <CopyPlusIcon aria-hidden="true" />
            <Two words={`Like ${l.title}`} note={`Its ${l.holds} and outlines; then replace each picture`} />
          </MenuItem>
        ))}
      <MenuItem
        disabled={full}
        data-add-look="generic"
        onSelect={() => {
          applyOp(session, addGenericLook(doc()));
        }}
      >
        <PaletteIcon aria-hidden="true" />
        <Two words="Generic look" note="The phone drawn from colours, no picture" />
      </MenuItem>
      <MenuItem disabled data-add-look="model">
        <BoxIcon aria-hidden="true" />
        <Two words="3D model look" note="Not drawn by this app" />
      </MenuItem>
    </>
  );
}
