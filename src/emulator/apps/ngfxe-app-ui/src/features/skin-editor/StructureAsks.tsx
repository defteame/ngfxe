// SPDX-License-Identifier: MPL-2.0
// The Structure panel's dialogs (`./structureState.ts`'s `ask`): Add a picture look, make a look a picture look, Add a
// view, Copy outlines from…, and the confirmations of a deletion or kind change that would delete placed work. Each
// runs its operation through `applyOp` and stays open with the refusal said where it refuses.

import { useId, useMemo, useState } from "react";

import {
  AlertDialog,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@ngfxe/ui-kit/components/alert-dialog";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Input, Label } from "@ngfxe/ui-kit/components/form";
import { CheckRow, RadioRow } from "@ngfxe/ui-kit/components/form-row";
import { NativeSelect, NativeSelectOption } from "@ngfxe/ui-kit/components/native-select";
import { RadioGroup } from "@ngfxe/ui-kit/components/radio-group";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";

import { viewAt, type ShapeRef, type ViewRef } from "../../model/skin-edit/document";
import { viewName } from "../../model/skin-edit/pictures";
import {
  LIST_WORDS,
  LIMITS,
  lookIdFrom,
  lookIdRefusal,
  packageTreeOf,
  type ListKind,
  type PackageNode,
} from "../../model/skin-edit/structure";
import {
  addPictureLook,
  addView,
  changeLookKind,
  copyOutlines,
  deleteLook,
  duplicateView,
  renameShape,
  deleteView,
  freeSlotsOf,
  kindLoss,
  lookLoss,
  viewLoss,
  type CopySpec,
} from "../../model/skin-edit/structureOps";
import { dashes } from "../../shared/lib/text";
import { NO_PICTURE, pictureInOf, type PictureRightsIn } from "./pictureFile";
import { PictureInFields } from "./PictureInFields";
import { docNow, useSession, useSessionStore, type Session } from "./session";
import { wordsOf } from "./shapes";
import { applyOp, askStructure, lossWords, useStructure, type StructureAsk } from "./structureState";
import { focusAfter } from "./treeFocus";

/** The lists a copy of outlines takes, in their order (the frame is each view's own). */
const COPIED: readonly ListKind[] = ["screen", "key", "cap", "light", "move"];

/** The face's poses as the core's check gives them (none on a phone of one pose, or before the check answers). */
function posesOf(s: Session): readonly string[] {
  const rows = s.getState().checked?.result.views.flatMap((v) => v.rows) ?? [];
  return [...new Set(rows.filter((r) => r.kind === "pose").map((r) => r.name))];
}

/** The picture views of the package a copy may come from (`but`: the view copied into, left out), as a select's
 *  options: their key and words. */
function sourcesOf(tree: PackageNode, but?: ViewRef): { key: string; ref: ViewRef; words: string }[] {
  return tree.looks.flatMap((l) =>
    l.views
      .filter((v) => v.ref.look !== but?.look || v.ref.view !== but.view)
      .map((v) => ({
        key: `${String(v.ref.look)}/${String(v.ref.view)}`,
        ref: v.ref,
        words: `${l.title} · ${v.words}`,
      })),
  );
}

/** The outlines copied into a new view or look: from a view of the package, or none. */
function CopyFrom({ tree, value, onChange }: { tree: PackageNode; value: string; onChange: (key: string) => void }) {
  const id = useId();
  const sources = sourcesOf(tree);
  return (
    <div className="flex flex-col gap-1.5">
      <Label htmlFor={`${id}-copy`}>Outlines</Label>
      <NativeSelect
        wrapperClassName="w-full"
        id={`${id}-copy`}
        value={value}
        onChange={(e) => {
          onChange(e.target.value);
        }}
      >
        <NativeSelectOption value="">None yet: place them from the structure</NativeSelectOption>
        {sources.map((s) => (
          <NativeSelectOption key={s.key} value={s.key}>
            {`Copied from ${s.words}, by the two frames`}
          </NativeSelectOption>
        ))}
      </NativeSelect>
    </div>
  );
}

/** A copy's spec from a source's key ("" none): every list, filling what the new view leaves out. */
function copyOf(tree: PackageNode, key: string): CopySpec | undefined {
  const s = sourcesOf(tree).find((x) => x.key === key);
  return s === undefined ? undefined : { from: s.ref, lists: COPIED, mode: "missing" };
}

export function StructureAsks() {
  const session = useSessionStore();
  const ask = useStructure((s) => s.ask);
  const treeText = useSession((s) => JSON.stringify(packageTreeOf(docNow(s))));
  const tree = useMemo(() => JSON.parse(treeText) as PackageNode, [treeText]);
  const close = () => {
    askStructure(session, null);
  };
  if (ask === null || ask.kind === "rename") return null;
  if (ask.kind === "picture-look") return <PictureLook tree={tree} onClose={close} />;
  if (ask.kind === "kind" && ask.to === "picture") return <PictureLook tree={tree} kindOf={ask.look} onClose={close} />;
  if (ask.kind === "view") return <AddView tree={tree} look={ask.look} onClose={close} />;
  if (ask.kind === "copy") return <CopyOutlines tree={tree} to={ask.to} onClose={close} />;
  if (ask.kind === "duplicate-view") return <DuplicateView tree={tree} at={ask.ref} onClose={close} />;
  if (ask.kind === "rename-shape") return <RenameShape at={ask.ref} names={ask.names} onClose={close} />;
  return <AskFirst ask={ask} tree={tree} onClose={close} />;
}

/** What a dialog's button still waits for, said at the form's end (its description); nothing where it waits for
 *  nothing. */
function Wanted({ id, parts }: { id: string; parts: readonly string[] }) {
  if (parts.length === 0) return null;
  return (
    <p id={id} className="text-note text-muted-foreground" role="status" data-wanted="">
      {`Still needed: ${parts.join(", ")}.`}
    </p>
  );
}

/** What a new picture's fields still want before it is taken: the picture (`what`), its credit. */
function pictureWanted(v: PictureRightsIn, what: string): string[] {
  return [...(v.picked === null ? [what] : []), ...(v.credit.trim() === "" ? ["its credit"] : [])];
}

/** *Add a picture look*, or a look made a picture look (`kindOf`). */
function PictureLook({ tree, kindOf, onClose }: { tree: PackageNode; kindOf?: number; onClose: () => void }) {
  const session = useSessionStore();
  const id = useId();
  const made = kindOf === undefined ? null : (tree.looks[kindOf] ?? null);
  const doc = () => docNow(session.getState());
  const [title, setTitle] = useState(made?.title ?? "");
  const [lookId, setLookId] = useState<string | null>(null);
  const [front, setFront] = useState<PictureRightsIn>(NO_PICTURE);
  const [copy, setCopy] = useState(() => {
    const at = session.getState().view;
    return made === null && tree.looks[at.look]?.views[at.view] !== undefined
      ? `${String(at.look)}/${String(at.view)}`
      : "";
  });
  const [fits, setFits] = useState("");
  // on a phone of several poses, the front's pose and the scale its poses line up by (the look's other views')
  const poses = posesOf(session);
  const [pose, setPose] = useState(poses[0] ?? "");
  const scaleNow = docNow(session.getState())
    .manifest.looks.flatMap((x) => (x.kind === "picture" ? x.views : []))
    .find((v) => v.scale !== undefined)?.scale;
  const [scale, setScale] = useState(scaleNow === undefined ? "" : String(scaleNow));
  const posed = poses.length === 0 ? {} : { pose, poses, ...(scale === "" ? {} : { scale: Number(scale) }) };
  const anyPhone = tree.fits.length === 1 && tree.fits[0] === "*";
  const shownId = lookId ?? lookIdFrom(doc(), title.trim() === "" ? "look" : title);
  const idWhy = made === null ? lookIdRefusal(doc(), tree.looks.length, shownId) : null;
  const picture = pictureInOf(front);
  const wanted = [
    ...pictureWanted(front, "the front's picture"),
    ...(made === null && title.trim() === "" ? ["a title"] : []),
    ...(made === null && anyPhone && fits.trim() === "" ? ["the phones it fits"] : []),
  ];
  const ready =
    picture !== null &&
    title.trim() !== "" &&
    title.trim().length <= LIMITS.lookTitle &&
    idWhy === null &&
    (!anyPhone || fits.trim() !== "" || made !== null);
  const done = () => {
    if (picture === null) return;
    const copied = copyOf(tree, copy);
    const r =
      made === null || kindOf === undefined
        ? addPictureLook(doc(), {
            title: title.trim(),
            id: shownId,
            front: picture,
            ...(anyPhone ? { fits: fits.split(/[\s,]+/).filter((f) => f !== "") } : {}),
            ...(copied === undefined ? {} : { copy: copied }),
            ...posed,
          })
        : changeLookKind(doc(), kindOf, "picture", picture, {
            ...posed,
            ...(anyPhone ? { fits: fits.split(/[\s,]+/).filter((f) => f !== "") } : {}),
          });
    if (applyOp(session, r)) onClose();
  };
  return (
    <Dialog
      open
      onClose={onClose}
      onCloseFocus={() => {
        focusAfter(session);
      }}
      title={made === null ? "Add a picture look" : `Make ${made.title} a picture look`}
      description={
        made === null
          ? `A new look of ${dashes(tree.title)} with this picture as its front. Add its other views later from the structure.`
          : `This picture becomes its front, and ${made.kind === "generic" ? "its colours are" : "its model is"} deleted. Undo brings it all back.`
      }
      footer={
        <>
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button
            type="submit"
            form={`${id}-f`}
            disabled={!ready}
            aria-describedby={wanted.length === 0 ? undefined : `${id}-wanted`}
          >
            {made === null ? "Add look" : "Make it a picture look"}
          </Button>
        </>
      }
    >
      <form
        id={`${id}-f`}
        className="flex flex-col gap-3"
        data-add-picture-look=""
        onSubmit={(e) => {
          e.preventDefault();
          done();
        }}
      >
        <PictureInFields label="Picture of the front" value={front} onChange={setFront} />
        {poses.length === 0 ? null : (
          <div className="grid grid-cols-2 gap-2">
            <div className="flex flex-col gap-1.5">
              <Label htmlFor={`${id}-pose`}>Pose</Label>
              <NativeSelect
                wrapperClassName="w-full"
                id={`${id}-pose`}
                value={pose}
                onChange={(e) => {
                  setPose(e.target.value);
                }}
              >
                {poses.map((p) => (
                  <NativeSelectOption key={p} value={p}>
                    {p}
                  </NativeSelectOption>
                ))}
              </NativeSelect>
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor={`${id}-scale`}>Scale (pixels per mm)</Label>
              <Input
                id={`${id}-scale`}
                mono
                inputMode="decimal"
                value={scale}
                onChange={(e) => {
                  setScale(e.target.value);
                }}
              />
            </div>
          </div>
        )}
        {made === null ? (
          <>
            <div className="grid grid-cols-2 gap-2">
              <div className="flex flex-col gap-1.5">
                <Label htmlFor={`${id}-title`}>Title</Label>
                <Input
                  id={`${id}-title`}
                  placeholder="Dark grey"
                  maxLength={LIMITS.lookTitle}
                  value={title}
                  onChange={(e) => {
                    setTitle(e.target.value);
                  }}
                />
              </div>
              <div className="flex flex-col gap-1.5">
                <Label htmlFor={`${id}-id`}>Id</Label>
                <Input
                  id={`${id}-id`}
                  mono
                  value={shownId}
                  aria-invalid={idWhy !== null}
                  onChange={(e) => {
                    setLookId(e.target.value);
                  }}
                />
              </div>
            </div>
            {idWhy === null ? null : (
              <p className="text-note text-destructive" role="alert">
                {idWhy}
              </p>
            )}
            <CopyFrom tree={tree} value={copy} onChange={setCopy} />
            {anyPhone ? (
              <div className="flex flex-col gap-1.5">
                <Label htmlFor={`${id}-fits`}>Fits</Label>
                <Input
                  id={`${id}-fits`}
                  mono
                  placeholder="RH-20" // not-a-model-name: an example of the form
                  value={fits}
                  onChange={(e) => {
                    setFits(e.target.value);
                  }}
                />
                <p className="text-note text-muted-foreground">
                  A skin with only generic looks fits every phone; a picture look fits the phones named here.
                </p>
              </div>
            ) : null}
          </>
        ) : null}
        <Wanted id={`${id}-wanted`} parts={wanted} />
      </form>
    </Dialog>
  );
}

/** *Add a view* to the picture look `look`. */
function AddView({ tree, look, onClose }: { tree: PackageNode; look: number; onClose: () => void }) {
  const session = useSessionStore();
  const id = useId();
  const doc = () => docNow(session.getState());
  const poses = posesOf(session);
  const slots = freeSlotsOf(doc(), look, poses);
  const l = tree.looks[look];
  const [slot, setSlot] = useState(0);
  const [picture, setPicture] = useState<PictureRightsIn>(NO_PICTURE);
  const [copy, setCopy] = useState("");
  const scaleNow = (() => {
    const m = docNow(session.getState()).manifest.looks[look];
    return m?.kind === "picture" ? m.views.find((v) => v.scale !== undefined)?.scale : undefined;
  })();
  const [scale, setScale] = useState(scaleNow === undefined ? "" : String(scaleNow));
  const pic = pictureInOf(picture);
  const chosen = slots[slot];
  const scaleN = Number(scale);
  const scaled = poses.length === 0 || (scale !== "" && Number.isFinite(scaleN));
  const wanted = [...pictureWanted(picture, "its picture"), ...(scaled ? [] : ["its scale"])];
  const ready = pic !== null && chosen !== undefined && scaled;
  const done = () => {
    if (pic === null || chosen === undefined) return;
    const c = copyOf(tree, copy);
    const r = addView(doc(), look, {
      slot: chosen,
      picture: pic,
      poses,
      ...(scale === "" ? {} : { scale: scaleN }),
      ...(c === undefined ? {} : { copy: c }),
    });
    if (applyOp(session, r)) onClose();
  };
  return (
    <Dialog
      open
      onClose={onClose}
      onCloseFocus={() => {
        focusAfter(session);
      }}
      title={`Add a view to ${l?.title ?? "the look"}`}
      description="Another side of the phone (in a pose, on a phone with several), drawn by its own picture."
      footer={
        <>
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button
            type="submit"
            form={`${id}-f`}
            disabled={!ready}
            aria-describedby={wanted.length === 0 || chosen === undefined ? undefined : `${id}-wanted`}
          >
            Add view
          </Button>
        </>
      }
    >
      <form
        id={`${id}-f`}
        className="flex flex-col gap-3"
        data-add-view=""
        onSubmit={(e) => {
          e.preventDefault();
          done();
        }}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor={`${id}-slot`}>Side</Label>
          {slots.length === 0 ? (
            <p className="text-note text-muted-foreground" role="status">
              {`${l?.title ?? "The look"} has a view of every side${poses.length === 0 ? "" : " and pose"} the editor can add.`}
            </p>
          ) : (
            <NativeSelect
              wrapperClassName="w-full"
              id={`${id}-slot`}
              value={String(slot)}
              onChange={(e) => {
                setSlot(Number(e.target.value));
              }}
            >
              {slots.map((s, i) => (
                <NativeSelectOption key={viewName(s)} value={String(i)}>
                  {viewName(s)}
                </NativeSelectOption>
              ))}
            </NativeSelect>
          )}
        </div>
        <PictureInFields label="Picture" value={picture} onChange={setPicture} />
        {poses.length === 0 ? null : (
          <div className="flex flex-col gap-1.5">
            <Label htmlFor={`${id}-scale`}>Scale (pixels per mm)</Label>
            <Input
              id={`${id}-scale`}
              mono
              inputMode="decimal"
              value={scale}
              onChange={(e) => {
                setScale(e.target.value);
              }}
            />
            <p className="text-note text-muted-foreground">
              On a phone with several poses every view needs a scale, so the poses line up.
            </p>
          </div>
        )}
        <CopyFrom tree={tree} value={copy} onChange={setCopy} />
        <Wanted id={`${id}-wanted`} parts={chosen === undefined ? [] : wanted} />
      </form>
    </Dialog>
  );
}

/** *Copy outlines from…* into the view `to`. */
function CopyOutlines({ tree, to, onClose }: { tree: PackageNode; to: ViewRef; onClose: () => void }) {
  const session = useSessionStore();
  const id = useId();
  const sources = sourcesOf(tree, to);
  const [from, setFrom] = useState(sources[0]?.key ?? "");
  const [lists, setLists] = useState<readonly ListKind[]>(COPIED);
  const [mode, setMode] = useState<CopySpec["mode"]>("missing");
  const target = tree.looks[to.look]?.views[to.view];
  const source = sources.find((s) => s.key === from);
  const ready = source !== undefined && lists.length > 0;
  const done = () => {
    if (source === undefined) return;
    if (applyOp(session, copyOutlines(docNow(session.getState()), to, { from: source.ref, lists, mode }))) onClose();
  };
  return (
    <Dialog
      open
      onClose={onClose}
      onCloseFocus={() => {
        focusAfter(session);
      }}
      title="Copy outlines"
      description={`Into ${tree.looks[to.look]?.title ?? ""} · ${target?.words ?? ""}, mapped from the other view's frame to this one's.`}
      footer={
        <>
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button type="submit" form={`${id}-f`} disabled={!ready}>
            Copy
          </Button>
        </>
      }
    >
      <form
        id={`${id}-f`}
        className="flex flex-col gap-3"
        data-copy-outlines=""
        onSubmit={(e) => {
          e.preventDefault();
          done();
        }}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor={`${id}-from`}>From</Label>
          <NativeSelect
            wrapperClassName="w-full"
            id={`${id}-from`}
            value={from}
            onChange={(e) => {
              setFrom(e.target.value);
            }}
          >
            {sources.map((s) => (
              <NativeSelectOption key={s.key} value={s.key}>
                {s.words}
              </NativeSelectOption>
            ))}
          </NativeSelect>
        </div>
        {/* each choice a row of the kit's, a field's height (a finger's 44 px), one under the other */}
        <fieldset className="flex flex-col gap-1.5">
          <legend className="mb-1.5 text-body text-muted-foreground">Lists</legend>
          <div className="flex flex-col">
            {COPIED.map((k) => (
              <CheckRow
                key={k}
                checked={lists.includes(k)}
                data-copy-list={k}
                onCheckedChange={(on) => {
                  setLists(
                    on === true ? COPIED.filter((x) => x === k || lists.includes(x)) : lists.filter((x) => x !== k),
                  );
                }}
              >
                {LIST_WORDS[k]}
              </CheckRow>
            ))}
          </div>
        </fieldset>
        <div className="flex flex-col gap-1.5">
          <span id={`${id}-mode`} className="text-body text-muted-foreground">
            Outlines this view has
          </span>
          <RadioGroup
            aria-labelledby={`${id}-mode`}
            className="gap-0"
            value={mode}
            onValueChange={(v) => {
              setMode(v === "replace" ? "replace" : "missing");
            }}
          >
            <RadioRow value="missing">Kept: copy only what it lacks</RadioRow>
            <RadioRow value="replace">Replaced by the copies</RadioRow>
          </RadioGroup>
        </div>
      </form>
    </Dialog>
  );
}

/** A view duplicated onto a side (and pose) its look has not got: its picture and outlines with it. */
function DuplicateView({ tree, at, onClose }: { tree: PackageNode; at: ViewRef; onClose: () => void }) {
  const session = useSessionStore();
  const id = useId();
  const slots = freeSlotsOf(docNow(session.getState()), at.look, posesOf(session));
  const [slot, setSlot] = useState(0);
  const chosen = slots[slot];
  const l = tree.looks[at.look];
  const v = l?.views[at.view];
  const done = () => {
    if (chosen === undefined) return;
    if (applyOp(session, duplicateView(docNow(session.getState()), at, chosen))) onClose();
  };
  return (
    <Dialog
      open
      onClose={onClose}
      onCloseFocus={() => {
        focusAfter(session);
      }}
      title={`Duplicate ${l?.title ?? "the look"}'s ${v?.words ?? "view"}`}
      description="Copies this view (picture and outlines) to a side the look lacks; then replace its picture."
      footer={
        <>
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button type="submit" form={`${id}-f`} disabled={chosen === undefined}>
            Duplicate
          </Button>
        </>
      }
    >
      <form
        id={`${id}-f`}
        className="flex flex-col gap-3"
        data-duplicate-view=""
        onSubmit={(e) => {
          e.preventDefault();
          done();
        }}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor={`${id}-slot`}>As the side</Label>
          {slots.length === 0 ? (
            <p className="text-note text-muted-foreground" role="status">
              {`${l?.title ?? "The look"} has a view of every side it can have.`}
            </p>
          ) : (
            <NativeSelect
              wrapperClassName="w-full"
              id={`${id}-slot`}
              value={String(slot)}
              onChange={(e) => {
                setSlot(Number(e.target.value));
              }}
            >
              {slots.map((s, i) => (
                <NativeSelectOption key={viewName(s)} value={String(i)}>
                  {viewName(s)}
                </NativeSelectOption>
              ))}
            </NativeSelect>
          )}
        </div>
      </form>
    </Dialog>
  );
}

/** A shape given another of the phone's names its list lacks. */
function RenameShape({ at, names, onClose }: { at: ShapeRef; names: readonly string[]; onClose: () => void }) {
  const session = useSessionStore();
  const id = useId();
  const [name, setName] = useState(names[0] ?? "");
  const now = docNow(session.getState());
  const v = viewAt(now, at);
  const words = v === undefined ? "the shape" : wordsOf(v, at);
  const done = () => {
    if (name === "") return;
    if (applyOp(session, renameShape(docNow(session.getState()), at, name))) onClose();
  };
  return (
    <Dialog
      open
      onClose={onClose}
      onCloseFocus={() => {
        focusAfter(session);
      }}
      title={`Rename ${words}`}
      description="Pick one of the phone's names this view lacks; the outline stays."
      footer={
        <>
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button type="submit" form={`${id}-f`} disabled={name === ""}>
            Rename
          </Button>
        </>
      }
    >
      <form
        id={`${id}-f`}
        className="flex flex-col gap-3"
        data-rename-shape=""
        onSubmit={(e) => {
          e.preventDefault();
          done();
        }}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor={`${id}-name`}>Name</Label>
          {names.length === 0 ? (
            <p className="text-note text-muted-foreground" role="status">
              Every name in this list is placed on the view.
            </p>
          ) : (
            <NativeSelect
              wrapperClassName="w-full"
              id={`${id}-name`}
              value={name}
              onChange={(e) => {
                setName(e.target.value);
              }}
            >
              {names.map((n) => (
                <NativeSelectOption key={n} value={n}>
                  {n}
                </NativeSelectOption>
              ))}
            </NativeSelect>
          )}
        </div>
      </form>
    </Dialog>
  );
}

/** A deletion or a kind change that would take placed work out, asked first. */
function AskFirst({
  ask,
  tree,
  onClose,
}: {
  ask: Extract<StructureAsk, { kind: "delete" | "kind" }>;
  tree: PackageNode;
  onClose: () => void;
}) {
  const session = useSessionStore();
  const doc = () => docNow(session.getState());
  let title: string;
  let words: string;
  let button: string;
  let act: () => void;
  if (ask.kind === "kind") {
    const l = tree.looks[ask.look];
    title = `Make ${l?.title ?? "the look"} a generic look?`;
    words = `${lossWords(kindLoss(doc(), ask.look, "generic"))} will be deleted, and the look is drawn from colours. Undo brings them back.`;
    button = "Make it generic";
    act = () => {
      if (applyOp(session, changeLookKind(doc(), ask.look, "generic"))) onClose();
    };
  } else if (ask.node.kind === "look") {
    const look = ask.node.look;
    const l = tree.looks[look];
    title = `Delete ${l?.title ?? "the look"}?`;
    words = `${lossWords(lookLoss(doc(), look))} will be deleted. Undo brings them back.`;
    button = "Delete look";
    act = () => {
      if (applyOp(session, deleteLook(doc(), look))) onClose();
    };
  } else {
    const ref: ViewRef =
      ask.node.kind === "view" || ask.node.kind === "list"
        ? { look: ask.node.look, view: ask.node.view }
        : { look: 0, view: 0 };
    const l = tree.looks[ref.look];
    const v = l?.views[ref.view];
    title = `Delete ${l?.title ?? "the look"}'s ${v?.words ?? "view"}?`;
    words = `${lossWords(viewLoss(doc(), ref))} will be deleted. Undo brings them back.`;
    button = "Delete view";
    act = () => {
      if (applyOp(session, deleteView(doc(), ref))) onClose();
    };
  }
  const cap = (words[0] ?? "").toUpperCase() + words.slice(1);
  // the kit's confirmation, the focus on Cancel; its action is not the dialog's own, which would close it before a
  // refusal is said
  return (
    <AlertDialog
      open
      onOpenChange={(o) => {
        if (!o) onClose();
      }}
    >
      <AlertDialogContent
        onCloseAutoFocus={(e) => {
          e.preventDefault();
          focusAfter(session);
        }}
      >
        <AlertDialogHeader>
          <AlertDialogTitle>{title}</AlertDialogTitle>
          <AlertDialogDescription>{cap}</AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Cancel</AlertDialogCancel>
          <Button variant="destructive" onClick={act} data-ask-first="">
            {button}
          </Button>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
