// SPDX-License-Identifier: MPL-2.0
// A kind's icon: what stands for a file with no picture of its own.

import {
  BlocksIcon,
  CalendarIcon,
  ContactIcon,
  FileArchiveIcon,
  FileCodeIcon,
  FileIcon,
  FileTextIcon,
  GlobeIcon,
  ImageIcon,
  MessageSquareIcon,
  MicIcon,
  MusicIcon,
  PaletteIcon,
  Settings2Icon,
  VideoIcon,
  type LucideIcon,
} from "lucide-react";

import type { FileKind } from "./types";

const ICONS: Record<FileKind, LucideIcon> = {
  jpeg: ImageIcon,
  gif: ImageIcon,
  png: ImageIcon,
  bmp: ImageIcon,
  wbmp: ImageIcon,
  "nokia-picture": ImageIcon,
  midi: MusicIcon,
  "nokia-tone": MusicIcon,
  amr: MicIcon,
  "amr-wb": MicIcon,
  mp3: MusicIcon,
  aac: MusicIcon,
  wav: MusicIcon,
  "3gp": VideoIcon,
  mp4: VideoIcon,
  jar: BlocksIcon,
  jad: FileTextIcon,
  "java-data": FileIcon,
  sis: BlocksIcon,
  theme: PaletteIcon,
  zip: FileArchiveIcon,
  mms: MessageSquareIcon,
  settings: Settings2Icon,
  vcard: ContactIcon,
  vcalendar: CalendarIcon,
  html: GlobeIcon,
  wml: GlobeIcon,
  smil: FileCodeIcon,
  xml: FileCodeIcon,
  text: FileTextIcon,
  unknown: FileIcon,
};

export function KindIcon({ kind, className }: { kind: FileKind; className?: string }) {
  const Icon = ICONS[kind];
  return <Icon aria-hidden="true" className={className} />;
}
