// SPDX-License-Identifier: MPL-2.0
// The list's views: the examples, the person's own (kept in this browser), saving the one shown, deleting one of
// theirs after an ask, and the view the list's bare address opens in.

import { ChevronDownIcon } from "lucide-react";
import { type ReactNode, useState } from "react";

import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@ngfxe/ui-kit/components/alert-dialog";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Input } from "@ngfxe/ui-kit/components/form";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuItemText,
  MenuLabel,
  MenuSeparator,
  MenuTrigger,
} from "@ngfxe/ui-kit/components/menu";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";

import { type ListName, href } from "../../../model/routes.ts";
import { readState, stateQuery } from "../../../model/url.ts";
import { SHIPPED_VIEWS, TABLE_QUERY, defaultOpening, shippedOpening } from "../../../model/views.ts";
import { usePref } from "../../../store/prefs.ts";
import { navigate } from "../../../shared/lib/router.ts";

/** A view's query as the opening view compares and keeps it: in the address's own order, the bare table
 *  `TABLE_QUERY`. */
const asOpening = (query: string) => {
  const q = stateQuery(readState(new URLSearchParams(query)));
  return q === "" ? TABLE_QUERY : q;
};

export function ViewsMenu({
  list,
  query,
  shown,
}: {
  list: ListName;
  /** The query a saved view keeps: the view shown, with its pictures' size and cards' details. */
  query: string;
  /** The view shown, as the list's opening view keeps it. */
  shown: string;
}): ReactNode {
  const [own, setOwn] = usePref(`views.${list}`);
  const [opening, setOpening] = usePref(`opening.${list}`);
  const [saving, setSaving] = useState(false);
  const [asking, setAsking] = useState(false);
  const [name, setName] = useState("");
  const shipped = SHIPPED_VIEWS.filter((v) => v.list === list);
  const opens = defaultOpening(list, opening);
  const isOpening = (q: string) => asOpening(q) === asOpening(opens ?? "");
  const usual = shippedOpening(list);
  const named = [...shipped, ...own].find((v) => isOpening(v.query))?.name ?? "a view of yours";
  // a saved view keeps the table's own query where the bare address opens another view
  const stored = opens === null ? query : asOpening(query);
  const current = own.find((v) => asOpening(v.query) === asOpening(stored));
  const hrefOf = (q: string) => href.listQuery(list, q, opens !== null);
  const save = () => {
    const trimmed = name.trim();
    if (trimmed === "") return;
    setOwn((before) => [
      ...before.filter((v) => v.name !== trimmed),
      { name: trimmed, about: "", list, query: stored },
    ]);
    setName("");
    setSaving(false);
  };
  return (
    <>
      <Menu>
        <MenuTrigger>
          <Button variant="outline" data-menu="views">
            Views
            <ChevronDownIcon aria-hidden="true" />
          </Button>
        </MenuTrigger>
        <MenuContent title="Views" align="end">
          <MenuLabel>Examples</MenuLabel>
          {shipped.map((v) => (
            <MenuItem key={v.name} item={v.name} onSelect={() => navigate(hrefOf(v.query))}>
              <MenuItemText title={v.name} note={v.about} />
            </MenuItem>
          ))}
          <MenuSeparator />
          <MenuLabel>Yours, kept in this browser</MenuLabel>
          {own.map((v) => (
            <MenuItem key={v.name} item={v.name} onSelect={() => navigate(hrefOf(v.query))}>
              {v.name}
            </MenuItem>
          ))}
          <MenuItem item="save-view" onSelect={() => setSaving(true)}>
            Save view…
          </MenuItem>
          <MenuItem
            item="delete-view"
            variant="destructive"
            disabled={current === undefined}
            onSelect={() => setAsking(true)}
          >
            <MenuItemText
              title="Delete view…"
              note={current === undefined ? "Open one of your views to delete it" : current.name}
            />
          </MenuItem>
          <MenuSeparator />
          <MenuLabel>
            <span data-testid="opening">
              Opens in {opens === null ? "the table" : named}
              {opening !== null ? " (your choice)" : ""}
            </span>
          </MenuLabel>
          <MenuItem
            item="pin-opening"
            disabled={isOpening(shown)}
            onSelect={() => setOpening(asOpening(shown) === asOpening(usual ?? "") ? null : asOpening(shown))}
          >
            Open the list in this view
          </MenuItem>
          {opening !== null ? (
            <MenuItem item="usual-opening" onSelect={() => setOpening(null)}>
              Open the list as usual
            </MenuItem>
          ) : null}
        </MenuContent>
      </Menu>
      <Dialog
        open={saving}
        onClose={() => setSaving(false)}
        title="Save view"
        description="Kept in this browser. A view is also its address: a bookmark keeps it too."
        size="form"
        footer={
          <Button disabled={name.trim() === ""} onClick={save}>
            Save
          </Button>
        }
      >
        <Input
          aria-label="Name"
          placeholder="Name"
          value={name}
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") save();
          }}
        />
      </Dialog>
      <AlertDialog open={asking} onOpenChange={setAsking}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete the view “{current?.name}”?</AlertDialogTitle>
            <AlertDialogDescription>
              It is deleted from this browser. Its address still opens it.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              onClick={() => setOwn((before) => before.filter((v) => v.name !== current?.name))}
            >
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  );
}
