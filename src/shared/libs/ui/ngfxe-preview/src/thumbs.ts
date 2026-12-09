// SPDX-License-Identifier: MPL-2.0
// The thumbnails of a list: each made once from its file's bytes, small, and kept while the list is in use. A few are
// made at a time, the last one asked for first (what is in view now), and one no longer in view is not made at all.

import { decode, letGo, pageDecodes, type Decoder, type Picture } from "./pictures";
import type { FileView } from "./types";

/** A thumbnail as it is drawn: a picture at the size of its box, in the screen's pixels. */
export interface ThumbArt {
  image: HTMLCanvasElement;
}

/** What a list's thumbnails need of their host. */
export interface ThumbSource {
  /** A file's bytes. */
  bytes: (file: FileView) => Promise<Blob>;
  /** The host's decoder for the kinds the page has none for. */
  decoder?: Decoder | null;
  /** A thumbnail's side in the screen's pixels (none: a row's, `THUMB_PX`). */
  side?: number;
  /** A light ground is the whole box's, not the picture's alone: an icon's tile. */
  tiles?: boolean;
}

/** How many are made at once. */
const AT_ONCE = 3;
/** How many are kept (the last used). */
const KEPT = 400;
/** A thumbnail's side in the screen's pixels: its box (44 CSS pixels) on a screen of two to one and more. */
export const THUMB_PX = 132;

/** A picture drawn into a square of `side` pixels: a photo fills it, cut at its longer side; any other stands whole in
 *  it, enlarged in whole steps, on a light ground of its own size or, as a `tile`, of the square's. */
export function thumbOf(picture: Picture, photo: boolean, side: number, tile = false): ThumbArt | null {
  const frame = picture.frames[0];
  const image = document.createElement("canvas");
  image.width = side;
  image.height = side;
  const on = image.getContext("2d");
  if (frame === undefined || on === null) return null;
  const { width, height } = picture;
  const fill = side / Math.min(width, height);
  const whole = side / Math.max(width, height);
  const by = photo ? fill : whole > 1 ? Math.floor(whole) : whole;
  // photos shrink smoothly; a small picture is enlarged pixel by pixel
  on.imageSmoothingEnabled = by < 1 || photo;
  on.imageSmoothingQuality = "high";
  const [w, h] = [width * by, height * by];
  const [x, y] = [Math.round((side - w) / 2), Math.round((side - h) / 2)];
  if (picture.ground) {
    on.fillStyle = "white";
    if (tile) on.fillRect(0, 0, side, side);
    else on.fillRect(x, y, Math.round(w), Math.round(h));
  }
  on.drawImage(frame.image, x, y, w, h);
  return { image };
}

type Job = { key: string; file: FileView; give: ((art: ThumbArt | null) => void)[] };

/** A list's thumbnails, over its host's bytes. */
export class Thumbs {
  private readonly source: ThumbSource;
  private readonly made = new Map<string, ThumbArt | null>();
  private readonly waiting: Job[] = [];
  private readonly running = new Map<string, Job>();

  /** A thumbnail's side in the screen's pixels. */
  readonly side: number;

  constructor(source: ThumbSource) {
    this.source = source;
    this.side = source.side ?? THUMB_PX;
  }

  /** The thumbnail of `key` where it is made (null: the file has none), else undefined. */
  ready(key: string): ThumbArt | null | undefined {
    const art = this.made.get(key);
    if (art === undefined) return undefined;
    // the last used at the end
    this.made.delete(key);
    this.made.set(key, art);
    return art;
  }

  /** Asks for the thumbnail of `file` (`key`: the file and its bytes' state, so a changed file has another); given once
   *  made, null where it has none. Gives back its end: no longer wanted. */
  want(key: string, file: FileView, give: (art: ThumbArt | null) => void): () => void {
    const ready = this.ready(key);
    if (ready !== undefined) {
      give(ready);
      return () => undefined;
    }
    let job = this.running.get(key) ?? this.waiting.find((j) => j.key === key);
    if (job === undefined) {
      job = { key, file, give: [] };
      this.waiting.push(job);
    }
    const mine = job;
    mine.give.push(give);
    this.next();
    return () => {
      const at = mine.give.indexOf(give);
      if (at >= 0) mine.give.splice(at, 1);
      const w = this.waiting.indexOf(mine);
      if (mine.give.length === 0 && w >= 0) this.waiting.splice(w, 1);
    };
  }

  private next(): void {
    while (this.running.size < AT_ONCE) {
      const job = this.waiting.pop();
      if (job === undefined) return;
      this.running.set(job.key, job);
      void this.make(job.file).then((art) => {
        this.running.delete(job.key);
        // a file whose bytes could not be had is asked for again when it is next in view
        if (art !== undefined) this.keep(job.key, art);
        for (const f of job.give) f(art ?? null);
        this.next();
      });
    }
  }

  /** A file's thumbnail; null: it has none to show; undefined: its bytes could not be had. */
  private async make(file: FileView): Promise<ThumbArt | null | undefined> {
    let bytes: Blob;
    try {
      bytes = await this.source.bytes(file);
    } catch {
      return undefined;
    }
    try {
      // the first frame is enough: the page's own decoder where it has one
      const host = pageDecodes(file.kind) ? null : (this.source.decoder ?? null);
      const picture = await decode(file.kind, bytes, host);
      const art = thumbOf(picture, file.kind === "jpeg", this.side, this.source.tiles);
      letGo(picture);
      return art;
    } catch {
      return null;
    }
  }

  private keep(key: string, art: ThumbArt | null): void {
    this.made.set(key, art);
    for (const old of this.made.keys()) {
      if (this.made.size <= KEPT) break;
      this.made.delete(old);
    }
  }
}
