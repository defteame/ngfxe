// SPDX-License-Identifier: MPL-2.0
// A destructive question (Reset to factory state, Delete, a flash image's Remove (pre-built or built: it can come back)
// or Delete (imported: it needs its file), or replacing it with the registry's) or Restart now's, on Home and the
// running phone alike. What removing a flash image does to the phones made from it is said where it does something: one
// that has run keeps its own memory (`ngfxe_app_shell::cards`) and is untouched; one that never ran cannot start
// without it. A flash image's removal keeps its question open, its button busy, until the core answers (`removeImage`).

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
import { TextLink } from "@ngfxe/ui-kit/components/text-link";
import { useOpenerFocus } from "@ngfxe/ui-kit/opener-focus";
import { hostCan } from "../../store/can";
import { useApp, useAppStore, useCan, useWhere } from "../../store/context";
import { cardOf, imageOf } from "../../store/phones";
import { imageUsers, notStarting } from "../../model/library/imageUsers";
import { kindOf, versionOf } from "../../model/library/images";
import { firmwareOf, unbroken } from "../../model/library/models";

/** A destructive question, or Restart now's. */
export function Confirm() {
  const store = useAppStore();
  const ask = useApp((s) =>
    s.ask && s.ask.kind !== "rename" && s.ask.kind !== "duplicate" && s.ask.kind !== "stop" ? s.ask : null,
  );
  const card = useApp((s) => cardOf(s, ask?.key ?? null));
  const image = useApp((s) =>
    imageOf(s, ask?.kind === "delete-image" || ask?.kind === "replace-image" ? ask.key : null),
  );
  const library = useApp((s) => s.library);
  const support = useApp((s) => s.support);
  // a flash image's removal under way: the question stays, busy
  const removing = useApp((s) => s.removingImage !== null);
  // answered or given up: the keyboard back on the button that asked, if still there (`useOpenerFocus`)
  const giveBack = useOpenerFocus(ask !== null);
  const w = useWhere();
  // a phone's Delete offers its export first, the question kept open meanwhile
  const exports = useCan("export");
  const hostFiles = useApp((s) => hostCan(s, "host_files"));
  const users = (image?.used_by ?? [])
    .map((k) => cardOf({ library }, k))
    .filter((p) => p !== undefined)
    .filter((p) => !p.memory)
    .map((p) => p.name);
  const act = store.getState;
  let title = "";
  let words = "";
  let yes = "";
  let busyWords = "";
  const key = ask?.key ?? "";
  let run: () => void = () => undefined;
  switch (ask?.kind) {
    case "reset":
      // asked as Delete asks: the instance named on a line of its own under the question
      title = "Reset this phone instance to its factory state?";
      // what goes and what stays by the reset's own rule (`ngfxe_app_model::folder::reset_beside`)
      words = `This erases the phone's memory and puts in a new SIM card. Contacts, messages and settings are lost. ${
        card?.card_slot?.card === undefined ? "Snapshots" : "The memory card, snapshots"
      } and configuration stay.`;
      yes = "Reset it";
      run = () => {
        void act().reset(key);
        act().openAsk(null);
      };
      break;
    case "delete":
      title = "Delete this phone instance?";
      words = "Its memory, configuration and snapshots are deleted for good.";
      yes = "Delete it";
      run = () => {
        void act().deletePhone(key);
      };
      break;
    case "delete-image": {
      // a pre-built or built image is removed (it can come back), an imported one deleted
      const kind = image ? kindOf(image) : "imported";
      const version = image ? versionOf(firmwareOf(support, image.build, image.firmware)).version : "";
      const what = version === "" ? "the flash image" : `the flash image ${unbroken(version)}`;
      const affected = users.length > 0 ? ` ${notStarting(users)}` : "";
      title = kind === "imported" ? `Delete ${what}?` : `Remove ${what} from ${w.here}?`;
      words =
        kind === "premade"
          ? `Download it again any time.${affected}`
          : kind === "built"
            ? `Build it again any time.${affected}`
            : `You'll need its file to add it again.${affected}`;
      yes = kind === "imported" ? "Delete" : "Remove";
      busyWords = kind === "imported" ? "Deleting…" : "Removing…";
      run = () => {
        void act().removeImage(key);
      };
      break;
    }
    case "replace-image": {
      const row = ask.row ?? "";
      title = `Replace your flash image of ${
        image ? `${image.model} ${unbroken(firmwareOf(support, image.build, image.firmware))}` : "this firmware"
      }?`;
      words = imageUsers(users);
      yes = "Replace it";
      const then = ask.then;
      run = () => {
        if (then !== undefined) void act().fetchThen(row, true, then);
        else void act().fetchImage(row, true);
        act().openAsk(null);
      };
      break;
    }
    case "restart":
      title = "Restart the phone now?";
      words = "Anything open on its screen is lost; what it saved stays.";
      yes = "Restart now";
      run = () => {
        void act().restartNow(true);
      };
      break;
    default:
      break;
  }
  return (
    <AlertDialog
      open={ask !== null}
      onOpenChange={(o) => {
        if (!o && !removing) act().openAsk(null);
      }}
    >
      <AlertDialogContent onCloseAutoFocus={giveBack}>
        <AlertDialogHeader>
          <AlertDialogTitle>{title}</AlertDialogTitle>
          {ask?.kind === "reset" ? (
            <AlertDialogDescription asChild>
              <div className="flex flex-col gap-2">
                <strong className="font-strong break-words text-foreground" data-phone-asked="">
                  {card?.name ?? ""}
                </strong>
                <p>{words}</p>
              </div>
            </AlertDialogDescription>
          ) : ask?.kind === "delete" ? (
            // the phone named, what goes, and its export offered (the question kept open meanwhile)
            <AlertDialogDescription asChild>
              <div className="flex flex-col gap-2">
                <strong className="font-strong break-words text-foreground" data-phone-asked="">
                  {card?.name ?? ""}
                </strong>
                <p>{words}</p>
                {exports ? (
                  <p>
                    <TextLink tone="action" asChild>
                      <button
                        type="button"
                        data-export-first=""
                        onClick={() => {
                          void act().exportPhone(key);
                        }}
                      >
                        {hostFiles ? "Export a copy first…" : "Export a copy first"}
                      </button>
                    </TextLink>
                  </p>
                ) : null}
              </div>
            </AlertDialogDescription>
          ) : (
            <AlertDialogDescription>{words}</AlertDialogDescription>
          )}
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel disabled={removing}>Cancel</AlertDialogCancel>
          {ask?.kind === "delete-image" ? (
            // not the dialog's own action, which closes it at once: the question waits for the core's answer
            <Button
              variant="destructive"
              loading={removing}
              onClick={() => {
                if (!removing) run();
              }}
            >
              {removing ? busyWords : yes}
            </Button>
          ) : (
            <AlertDialogAction variant={ask?.kind === "restart" ? "default" : "destructive"} onClick={run}>
              {yes}
            </AlertDialogAction>
          )}
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
