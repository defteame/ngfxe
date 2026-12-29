// SPDX-License-Identifier: MPL-2.0
// About this phone: the machine in words (`../../../model/status/aboutFacts.ts`), the DSP, this window's cross-origin
// isolation, the keyboard map, the folder, the storage, the host links and the picture's credit. One name column for
// every section; the code face for file names alone.

import { Fragment, type ReactNode } from "react";

import { nativeCore } from "../../../core/env";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { KeyValue, KeyValueGrid, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";
import { SectionLabel } from "@ngfxe/ui-kit/components/section-label";
import { running as dspRunning } from "../../../model/options/dsp";
import { isolationOf } from "../../../model/options/isolation";
import { pcToolsHere } from "../../../model/options/links";
import { useApp } from "../../../store/context";
import { defaultPhoto } from "../../../model/skin/shown";
import { usePhoneUi } from "../PhoneUi";
import { packageTitle, photoCredit, pictureWord } from "../../../model/skin/looks";
import { useClose } from "./useClose";
import { aboutFacts, folderPlace } from "../../../model/status/aboutFacts";
import { unbroken } from "../../../model/library/models";

interface Fact {
  label: string;
  value: ReactNode;
}

/** The keyboard map's place: its file name in the code face, then where it is kept ("keymap.ini, in this browser's
 *  storage"); a desktop's whole path is a literal. */
function keymapPlace(path: string): ReactNode {
  const [file = path, ...rest] = path.split(", ");
  return (
    <>
      <span className="font-mono">{file}</span>
      {rest.length === 0 ? null : `, ${rest.join(", ")}`}
    </>
  );
}

/** The phone's folder as a value, as its peers are (the body's type, the text's colour): where it is kept ("In this
 *  browser:"), then its path in the code face, which may break after each slash. */
function folderValue(folder: string): ReactNode {
  const { lead, path } = folderPlace(folder);
  const parts = path.split(/(?<=[/\\])/);
  return (
    <>
      {lead === undefined ? null : `${lead} `}
      <span className="font-mono" data-folder="">
        {parts.map((p, i) => (
          <Fragment key={i}>
            {p}
            {i < parts.length - 1 ? <wbr /> : null}
          </Fragment>
        ))}
      </span>
    </>
  );
}

export function AboutDialog() {
  const ui2 = usePhoneUi();
  const open = useApp((s) => s.dialog === "about");
  const phone = useApp((s) => s.phone);
  const keymap = useApp((s) => s.keymap);
  const info = useApp((s) => s.info);
  const dsp = useApp((s) => s.dsp);
  const close = useClose();
  if (!phone) return null;
  const direct = info?.capabilities.includes("tcp_links") === true;
  const photo = defaultPhoto(phone.face, phone.options.skin);
  // the machine's sections, a version kept whole on its line (V 01.00), a size with its sign (128 × 128)
  const machine = aboutFacts(phone.face.about).map((sec) => ({
    title: sec.title,
    facts: sec.rows.map(([label, value]): Fact => ({
      label,
      value: unbroken(value).replace(/(\d) x (?=\d)/g, "$1 × "),
    })),
  }));
  const own = aboutFacts(`This window\n${(info?.about ?? []).map((l) => `  ${l}`).join("\n")}`)[0]?.rows ?? [];
  const windowFacts: Fact[] = [
    { label: "DSP", value: dspRunning(dsp) ?? "a stand-in" },
    // whether the emulated DSP's two workers share memory here
    { label: "Isolation", value: isolationOf(window, nativeCore()).line },
    { label: "Keyboard map", value: keymapPlace(keymap?.path ?? "keymap.ini") },
    ...(phone.folder === "" ? [] : [{ label: "Folder", value: folderValue(phone.folder) }]),
    {
      label: "Storage",
      value: `${info?.storage ?? "?"}${info?.persisted === false ? " (the browser may clear it)" : ""}`,
    },
    // the host links: this computer's TCP ports where the host listens itself (`tcp_links`), else the page's WebSockets;
    // no line where the host has none
    ...(pcToolsHere(info)
      ? [
          {
            label: "Links",
            value: direct ? "TCP on this computer" : `${info?.links ?? "?"} (a bridge on this computer)`,
          },
        ]
      : []),
    ...own.map(([label, value]) => ({ label, value })),
  ];
  const sections = [...machine, { title: "This window", facts: windowFacts }];
  return (
    <Dialog open={open} onClose={close} onCloseFocus={ui2.focusBack} wide title="About this phone">
      <div className="@container flex flex-col gap-6">
        <KeyValueGrid className="gap-y-1" data-about-facts="">
          {sections.map((sec, i) => (
            <Fragment key={sec.title}>
              <SectionLabel className={i === 0 ? undefined : "mt-4"}>{sec.title}</SectionLabel>
              <KeyValueList layout="shared">
                {sec.facts.map((f, k) => (
                  <KeyValue key={`${f.label}${String(k)}`} label={f.label}>
                    {f.value}
                  </KeyValue>
                ))}
              </KeyValueList>
            </Fragment>
          ))}
        </KeyValueGrid>
        {photo ? (
          <p className="text-body text-muted-foreground">
            {pictureWord(photo.view)}:{" "}
            {[photoCredit(photo.view), packageTitle(photo.skin)].filter((part) => part !== "").join(" — ")}.
          </p>
        ) : null}
      </div>
    </Dialog>
  );
}
