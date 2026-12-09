// SPDX-License-Identifier: MPL-2.0
// @ngfxe/preview: what a phone's file is, in words and pictures.

export { KindIcon } from "./KindIcon";
export { MarkBadges, badgesOf } from "./MarkBadges";
export { Preview } from "./Preview";
export { WORKER_KINDS } from "./kinds";
export { hostDecoder } from "./packed";
export { Thumb } from "./Thumb";
export { Thumbs, type ThumbSource } from "./thumbs";
export {
  DAMAGED,
  NO_PREVIEW,
  PictureProblem,
  shownAsPicture,
  TOO_LARGE,
  TOO_SLOW,
  type Decoder,
  type Frame,
  type Picture,
} from "./pictures";
export { factsOf, kindWords, MARK_WORDS, mediumOf, phoneTime, rowFacts, storedAsWords, type Medium } from "./words";
export type { Fact, FileKind, FileKindBy, FileMark, FileView, PreviewInput } from "./types";
