// SPDX-License-Identifier: MPL-2.0

// The Skins page's *Preview* of a skin (a card's own top opens it): the picture of the look its card showed,
// larger, on the phones' stage (fitted by the phone's frame, as the card's tile), and beside it what its check found,
// then labelled rows: the phones it fits as Home names them, its looks to switch between as on the card, and its
// description in full. At its foot its one primary — *Edit* (behind the editor's flag), else *Duplicate…* — and
// *Close*; a skin this version cannot use has neither, and closes by its ×. The picture is as tall as the dialog's
// room: in a short window (a phone turned on its side) the whole phone shows without a scroll, and where the rows
// stand under it (a phone's width) the looks to switch between show too.

import type { ReactNode } from "react";
import { useLayoutEffect, useState } from "react";

import type { SkinPackage } from "@ngfxe/core";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Callout } from "@ngfxe/ui-kit/components/form";
import { SectionLabel } from "@ngfxe/ui-kit/components/section-label";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { boxOf } from "@ngfxe/ui-kit/frame";

import { firstLook, fitsList, lookFront, type NameOf } from "../../model/skin/library";
import { dashes } from "../../shared/lib/text";
import { Finding } from "./Finding";
import { LookSwitcher } from "./LookSwitcher";
import { PhoneWords } from "./PhoneWords";
import { SkinTile } from "./SkinTile";

/** The picture's height, CSS pixels: the card's tile, larger. */
const PICTURE = 360;

/** The least the picture is drawn to fit a short window, CSS pixels: under it the body scrolls to the rest. */
const SMALLEST = 120;

/** The stage's padding above and below the picture, CSS pixels (its `p-3`). */
const STAGE_PAD = 24;

/** The picture's height: `PICTURE`, or less where the dialog has less room, so the whole phone shows without a scroll
 *  and, where the rows stand under it, the looks under it too. The room is the frame's tallest less its head and foot,
 *  the body's padding and, under the picture, what stands between it and the looks' end: none of them changes with
 *  the picture's size. Read once the picture's stage `el` is in the page (the dialog's content comes a render after the
 *  dialog itself), and again whenever the frame or its body resizes. */
function useFittedPicture(el: HTMLElement | null): number {
  const [size, setSize] = useState(PICTURE);
  useLayoutEffect(() => {
    const body = el?.closest<HTMLElement>('[data-slot="dialog-body"]');
    const frame = el?.closest<HTMLElement>('[data-slot="dialog-content"]');
    if (!el || !body || !frame || typeof ResizeObserver !== "function") return;
    const read = () => {
      const most = parseFloat(getComputedStyle(frame).maxHeight);
      if (!Number.isFinite(most)) return;
      const pad = getComputedStyle(body);
      // the rows under the picture (not beside it): the looks' end in sight with it
      const looks = frame.querySelector("[data-skin-looks]");
      const under =
        looks && el.parentElement && getComputedStyle(el.parentElement).flexDirection === "column"
          ? boxOf(looks).bottom - boxOf(el).bottom
          : 0;
      const room =
        most -
        (frame.offsetHeight - body.clientHeight) -
        parseFloat(pad.paddingTop) -
        parseFloat(pad.paddingBottom) -
        STAGE_PAD -
        Math.max(0, under);
      setSize(Math.max(SMALLEST, Math.min(PICTURE, Math.floor(room))));
    };
    read();
    const sized = new ResizeObserver(read);
    sized.observe(frame);
    sized.observe(body);
    return () => {
      sized.disconnect();
    };
  }, [el]);
  return size;
}

/** *Preview*: `ask` the skin and the look its card showed; `onEdit` none without the editor's flag. */
export function PreviewSkin({
  ask,
  nameOf,
  onEdit,
  onDuplicate,
  onClose,
  onCloseFocus,
}: {
  ask: { pkg: SkinPackage; look?: string } | null;
  nameOf: NameOf;
  onEdit?: (pkg: SkinPackage) => void;
  onDuplicate: (pkg: SkinPackage) => void;
  onClose: () => void;
  /** Where the focus goes as it closes (its card's top). */
  onCloseFocus: () => void;
}) {
  const pkg = ask?.pkg ?? null;
  return pkg === null ? null : (
    <PreviewBody
      key={pkg.id}
      pkg={pkg}
      look={ask?.look}
      nameOf={nameOf}
      {...(onEdit === undefined ? {} : { onEdit })}
      onDuplicate={onDuplicate}
      onClose={onClose}
      onCloseFocus={onCloseFocus}
    />
  );
}

/** A row of the Preview: its label, what it says under it (`mark`: its `data-skin-…` mark, on what it says). */
function Row({ label, mark, children }: { label: string; mark?: string; children: ReactNode }) {
  return (
    <div className="flex min-w-0 flex-col gap-1.5">
      <SectionLabel asChild>
        <dt>{label}</dt>
      </SectionLabel>
      <dd className="min-w-0 text-body" {...(mark === undefined ? {} : { [`data-skin-${mark}`]: "" })}>
        {children}
      </dd>
    </div>
  );
}

function PreviewBody({
  pkg,
  look: asked,
  nameOf,
  onEdit,
  onDuplicate,
  onClose,
  onCloseFocus,
}: {
  pkg: SkinPackage;
  look: string | undefined;
  nameOf: NameOf;
  onEdit?: (pkg: SkinPackage) => void;
  onDuplicate: (pkg: SkinPackage) => void;
  onClose: () => void;
  onCloseFocus: () => void;
}) {
  const [shown, setShown] = useState(() => asked ?? firstLook(pkg)?.id ?? "");
  const look = pkg.skins.find((s) => s.id === shown) ?? firstLook(pkg);
  const file = look === undefined ? null : lookFront(pkg, look);
  const title = dashes(pkg.title);
  const description = pkg.description == null ? "" : dashes(pkg.description.trim());
  const unusable = pkg.skins.length === 0 && pkg.findings.length > 0;
  // the picture's stage as it comes into the page: the dialog's content is drawn after the dialog
  const [stage, setStage] = useState<HTMLDivElement | null>(null);
  const size = useFittedPicture(stage);
  const duplicate = (
    <Button
      variant={onEdit === undefined ? "default" : "outline"}
      onClick={() => {
        onDuplicate(pkg);
      }}
    >
      Duplicate…
    </Button>
  );
  return (
    <Dialog
      open
      onClose={onClose}
      onCloseFocus={onCloseFocus}
      size="wide"
      title={title}
      {...(unusable
        ? {}
        : {
            ...(onEdit === undefined ? {} : { footerStart: duplicate }),
            footer: (
              <>
                <Button variant="outline" onClick={onClose}>
                  Close
                </Button>
                {onEdit === undefined ? (
                  duplicate
                ) : (
                  <Button
                    onClick={() => {
                      onEdit(pkg);
                    }}
                  >
                    Edit
                  </Button>
                )}
              </>
            ),
          })}
    >
      <div className="@container">
        <div className="flex flex-col gap-4 @md:flex-row @md:items-start">
          {look === undefined ? null : (
            <div
              ref={setStage}
              className="thumb-stage flex shrink-0 items-center justify-center rounded-lg p-3"
              data-skin-preview-picture=""
            >
              <SkinTile pkg={pkg} look={look} file={file} size={size} bare label={`${title}, from the front`} />
            </div>
          )}
          <div className="flex min-w-0 flex-1 flex-col gap-4">
            {pkg.findings.length > 0 ? (
              <Callout variant="warning" data-skin-findings="">
                <span className="flex min-w-0 flex-col gap-1">
                  {pkg.findings.map((f) => (
                    <span key={f} className="break-words">
                      <Finding words={f} />
                    </span>
                  ))}
                </span>
              </Callout>
            ) : null}
            <dl className="flex min-w-0 flex-col gap-4">
              {unusable ? null : (
                <Row label="Fits" mark="fits">
                  <PhoneWords text={fitsList(pkg, nameOf)} />
                </Row>
              )}
              {look === undefined ? null : (
                <Row label="Looks">
                  <LookSwitcher
                    looks={pkg.skins}
                    shown={look.id}
                    onShow={setShown}
                    label={`Looks of ${title}`}
                    packageTitle={title}
                  />
                </Row>
              )}
              {description === "" ? null : (
                <Row label="About" mark="description">
                  <span className="break-words">{description}</span>
                </Row>
              )}
            </dl>
          </div>
        </div>
      </div>
    </Dialog>
  );
}
