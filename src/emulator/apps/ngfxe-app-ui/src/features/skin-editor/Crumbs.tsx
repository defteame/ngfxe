// SPDX-License-Identifier: MPL-2.0
// The top row's breadcrumb: the look the canvas shows and its view, each a menu (the look's lists the skin's looks,
// each with its kind's icon, swatch and contents, and the ways to add one; the view's lists the look's views and *Add
// view…*), so the look and view shown are in sight and can be switched with the Structure panel folded and on a phone's
// window (read-only: the switches alone). A generic or model look has no view crumb: the canvas shows no picture of it.

import { ChevronDownIcon, ChevronRightIcon, PlusIcon } from "lucide-react";
import { useMemo } from "react";

import { Swatch } from "@ngfxe/ui-kit/components/swatch";
import { Button } from "@ngfxe/ui-kit/components/button";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuTrigger,
} from "@ngfxe/ui-kit/components/menu";

import { LIMITS, packageTreeOf, type PackageNode } from "../../model/skin-edit/structure";
import { dashes } from "../../shared/lib/text";
import { AddLookItems } from "./AddLookItems";
import { KIND_ICON } from "./lookKinds";
import { docNow, useSession, useSessionStore } from "./session";
import { askStructure, showNode } from "./structureState";
import { useTarget } from "./target";

export function Crumbs({ readOnly = false }: { readOnly?: boolean }) {
  const finger = useTarget().control;
  const session = useSessionStore();
  const treeText = useSession((s) => JSON.stringify(packageTreeOf(docNow(s))));
  const tree = useMemo(() => JSON.parse(treeText) as PackageNode, [treeText]);
  const at = useSession((s) => s.view);
  const look = tree.looks[at.look];
  if (look === undefined) return null;
  const view = look.views[at.view];
  const LookIcon = KIND_ICON[look.kind];
  return (
    <nav aria-label="Look and view shown" className="flex min-w-0 items-center gap-0.5" data-skin-crumbs="">
      <Menu>
        <MenuTrigger>
          <Button className={finger} variant="ghost" size="sm" aria-label={`Look: ${look.title}`} data-crumb="look">
            <LookIcon aria-hidden="true" />
            {look.swatch === null ? null : <Swatch colour={look.swatch} />}
            <span className="truncate" title={look.title}>
              {look.title}
            </span>
            <ChevronDownIcon aria-hidden="true" />
          </Button>
        </MenuTrigger>
        <MenuContent title={`Looks of ${dashes(tree.title)}`} align="start">
          <MenuRadioGroup
            value={String(at.look)}
            onValueChange={(v) => {
              showNode(session, { kind: "look", look: Number(v) });
            }}
          >
            {tree.looks.map((l) => {
              const Icon = KIND_ICON[l.kind];
              return (
                <MenuRadioItem key={l.id} value={String(l.look)}>
                  <Icon aria-hidden="true" />
                  <span className="flex-1">{l.title}</span>
                  <span aria-hidden="true" className="text-note text-muted-foreground">
                    {l.holds}
                  </span>
                </MenuRadioItem>
              );
            })}
          </MenuRadioGroup>
          {readOnly ? null : (
            <>
              <MenuSeparator />
              <AddLookItems />
            </>
          )}
        </MenuContent>
      </Menu>
      {view === undefined ? null : (
        <>
          <ChevronRightIcon aria-hidden="true" className="size-icon-xs shrink-0 text-muted-foreground" />
          <Menu>
            <MenuTrigger>
              <Button className={finger} variant="ghost" size="sm" aria-label={`View: ${view.words}`} data-crumb="view">
                <span className="truncate" title={view.words}>
                  {view.words}
                </span>
                <ChevronDownIcon aria-hidden="true" />
              </Button>
            </MenuTrigger>
            <MenuContent title={`Views of ${look.title}`} align="start">
              <MenuRadioGroup
                value={String(at.view)}
                onValueChange={(v) => {
                  showNode(session, { kind: "view", look: at.look, view: Number(v) });
                }}
              >
                {look.views.map((v) => (
                  <MenuRadioItem key={v.words} value={String(v.ref.view)}>
                    <span className="flex-1">{v.words}</span>
                    <span
                      aria-hidden="true"
                      className="text-note text-muted-foreground"
                    >{`${String(v.keys)} ${v.keys === 1 ? "key" : "keys"}`}</span>
                  </MenuRadioItem>
                ))}
              </MenuRadioGroup>
              {readOnly ? null : (
                <>
                  <MenuSeparator />
                  <MenuItem
                    disabled={look.views.length >= LIMITS.views}
                    onSelect={() => {
                      askStructure(session, { kind: "view", look: at.look });
                    }}
                  >
                    <PlusIcon aria-hidden="true" />
                    Add view…
                  </MenuItem>
                </>
              )}
            </MenuContent>
          </Menu>
        </>
      )}
    </nav>
  );
}
