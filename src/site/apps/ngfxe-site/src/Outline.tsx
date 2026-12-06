// SPDX-License-Identifier: MPL-2.0
// The Nokia 6220 in outline, behind the landing page: line art drawn from the grey look's front picture in
// `modules/ngfxe-assets/skins/rh-20/` (`grey-front.webp`, 624 x 1020 pixels). The path data is in its pixels, x measured
// from the phone's axis (the middle of its screen, the picture's x 305.32). The phone is mirror-symmetric but for its
// volume rocker, and so is the drawing: the outline fitted to the left half averaged with the mirrored right half, then
// mirrored exactly; the parts measured on the picture (each key four edges and one corner radius, on even rows with one
// gap; the display two concentric rounded rectangles; the earpiece's lenses, ovals and slot; the handset one filled
// glyph), checked by drawing them over it. Only the lines ship: no pixel of the picture, and not the maker's name.

/** The body's outline (one half mirrored) and the volume rocker on its left side, the faceplate's edge against the
 *  black side panels, the silver wings that flare down each side, and the keypad's surround at the keys' own gap. */
const BODY =
  "M0 38.5c40.7 0 81.9 3.9 121.8 11.9c15.1 3.1 35.6 5.8 46.8 17.3c11.2 11.3 11.8 31.7 14.1 46.6c5.9 38.1 11.3 76.3 13.1 114.8c6.8 153.3-6.2 306.3-15 459.2c-3.7 63.4-6.5 126.9-8.6 190.3c-.6 18.9 2.2 61.7-9.2 76c-11.4 14.1-31.7 12.8-48 13.4c-38.4 1.5-76.6 2.5-115 2.5c-38.4 0-76.6-1-115-2.5c-16.3-.6-36.6.7-48-13.4c-11.4-14.3-8.6-57.1-9.2-76c-2.1-63.4-4.9-126.9-8.6-190.3c-8.8-152.9-21.8-305.9-15-459.2c1.8-38.5 7.2-76.7 13.1-114.8c2.3-14.9 2.9-35.3 14.1-46.6c11.2-11.5 31.7-14.2 46.8-17.3c39.9-8 81.1-11.9 121.8-11.9zM-192.8 190c-.5.1-1.3.8-1.7 1.1c-3.7 2.4-3.5 3-4 7.3c-1.1 8.2.2 16.9.2 25.2c0 31.7-.7 63.7-5.2 95.2c-1.1 7.6-1.9 14.3.4 21.8c.3.9.4 2.5 1 3.4c.5.6 1.8 1.2 2.5 1.6c.5.4 1.5 1.3 2.1 1.4M-150.9 471c-3.2-21.8-2.9-44-3.8-66c-1.7-37.4-3.8-75.1-3.6-112.6c0-15.2 1.5-30.2 2.1-45.4c.4-10.1-.4-20.1 0-30.1c.6-18.5 2.5-36.9 3.9-55.4c1.7-24.2 2.9-48.3 5.3-72.4c.9-9.6 1.2-23.6 8.3-31c8-8.5 25.2-8.5 36-10.4c33.6-5.9 68.6-9.2 102.7-9.2c34.1 0 69.1 3.3 102.7 9.2c10.8 1.9 28 1.9 36 10.4c7.1 7.4 7.4 21.4 8.3 31c2.4 24.1 3.6 48.2 5.3 72.4c1.4 18.5 3.3 36.9 3.9 55.4c.4 10-.4 20 0 30.1c.6 15.2 2.1 30.2 2.1 45.4c.2 37.5-1.9 75.2-3.6 112.6c-.9 22-.6 44.2-3.8 66M-189.1 551.4c16.8 139.1 41.2 277.1 59 416.1m319.2-416.1c-16.8 139.1-41.2 277.1-59 416.1M154.4 482.6c-4.4 95.9-13.5 191.4-27.6 286.3c-3.1 21.1-6.5 42.2-10.1 63.3c-2.7 15.6-5.1 31.1-16.9 42.8c-21.6 21.3-69.1 19.6-97.8 19.6c-32.7 0-80.2 1.7-101.8-19.6c-11.8-11.7-14.2-27.2-16.9-42.8c-3.6-21.1-7-42.2-10.1-63.3c-14.1-94.9-23.2-190.4-27.6-286.3";

/** The display: the window and the screen in it, two rounded rectangles with one gap all round, their corners
 *  concentric. */
const DISPLAY =
  "M-120.6 211.4h241.2a6.5 6.5 0 0 1 6.5 6.5v242.8a6.5 6.5 0 0 1 -6.5 6.5h-241.2a6.5 6.5 0 0 1 -6.5-6.5v-242.8a6.5 6.5 0 0 1 6.5-6.5zM-120.6 216.4h241.2a1.5 1.5 0 0 1 1.5 1.5v242.8a1.5 1.5 0 0 1 -1.5 1.5h-241.2a1.5 1.5 0 0 1 -1.5-1.5v-242.8a1.5 1.5 0 0 1 1.5-1.5z";

/** The earpiece's recess, a superellipse: no hard edge on the phone, drawn faint. */
const RECESS =
  "M46 103.8c0 5.4.2 11.1-1.1 16.4c-.4 1.8-1 3.6-2 5.3c-6.3 11.2-22.9 11.2-34 11.3c-2.9 0-5.9 0-8.9 0c-3 0-6 0-8.9 0c-11.1-.1-27.7-.1-34-11.3c-1-1.7-1.6-3.5-2-5.3c-1.3-5.3-1.1-11-1.1-16.4c0-5.4-.2-11.1 1.1-16.4c.4-1.8 1-3.6 2-5.3c6.3-11.2 22.9-11.2 34-11.3c2.9 0 5.9 0 8.9 0c3 0 6 0 8.9 0c11.1.1 27.7.1 34 11.3c1 1.7 1.6 3.5 2 5.3c1.3 5.3 1.1 11 1.1 16.4z";

/** The earpiece's openings: a lens above and one below (arched with the recess), an oval at each side, a rounded
 *  slot in the middle. */
const EARPIECE =
  "M-23.4 78.2c-.5.2-.4.7.1.8c.6.2 2 .3 2.7.4c3.5.4 7.1.8 10.7 1c8.6.5 17.2.3 25.8-.5c2-.2 4-.4 5.9-.7c.5 0 1.9 0 1.9-.5c.1-.4-.3-.5-.5-.6c-.7-.3-1.3-.5-2-.8c-2.8-1-5.7-1.8-8.7-2.3c-8.9-1.8-18.2-1.7-27.1.4c-2.1.5-4.2 1.1-6.3 1.8c-.6.3-2 .7-2.5 1zm.1 50.4c-.8.2-.4.7.2 1c1.3.5 2.6.9 3.9 1.3c3.4 1.1 7 1.9 10.5 2.4c10.7 1.5 21.6.2 31.6-3.7c.3-.1 1.3-.4.7-.9c-.3-.3-.9-.2-1.2-.3c-.9-.1-1.8-.2-2.7-.3c-3.7-.4-7.5-.8-11.3-1c-7.5-.4-15-.2-22.5.4c-2.1.2-4.2.4-6.3.7c-.6.1-2.4.2-2.9.4zm-18.5-24.8a4.8 16 0 1 1 9.6 0a4.8 16 0 1 1 -9.6 0zm74 0a4.8 16 0 1 1 9.6 0a4.8 16 0 1 1 -9.6 0zm-38.2-4.5h12a2 2 0 0 1 2 2v5a2 2 0 0 1 -2 2h-12a2 2 0 0 1 -2-2v-5a2 2 0 0 1 2-2z";

/** The keys, each four edges (straight, or one shallow arc) and one corner radius, every corner an exact fillet: the
 *  four-way key; the soft keys, Send and End; the keypad's twelve on even rows with one gap. */
const KEYS =
  "M-63.1 490.4q63.1 4.7 126.2 0a5.5 5.5 0 0 1 5.9 5.2q3.6 67.6-14.7 135.3a3.5 3.5 0 0 1 -3.1 2.6q-51.2 3.4-102.4 0a3.5 3.5 0 0 1 -3.1-2.6q-18.3-67.7-14.7-135.3a5.5 5.5 0 0 1 5.9-5.2zM-146.8 479.8q34 6 68.1 9.2a3.5 3.5 0 0 1 3.2 3.7q-1.8 30.3.7 60.7a4 4 0 0 1 -4.4 4.3q-30.2-3.2-60.5-8.7a7.5 7.5 0 0 1 -6.1-6.9l-3.4-60.2a2 2 0 0 1 2.4-2.1zm293.6 0q-34 6-68.1 9.2a3.5 3.5 0 0 0 -3.2 3.7q1.8 30.3-.7 60.7a4 4 0 0 0 4.4 4.3q30.2-3.2 60.5-8.7a7.5 7.5 0 0 0 6.1-6.9l3.4-60.2a2 2 0 0 0 -2.4-2.1zm-285.6 74.5q31.9 5.7 63.8 8.9a1.5 1.5 0 0 1 1.3 1.3q3.7 33.1 12.7 66.3a1.5 1.5 0 0 1 -1.6 1.9q-35.7-2.9-71.5-9a7 7 0 0 1 -5.8-6.3l-4.7-57.8a5 5 0 0 1 5.8-5.3zm277.6 0q-31.9 5.7-63.8 8.9a1.5 1.5 0 0 0 -1.3 1.3q-3.7 33.1-12.7 66.3a1.5 1.5 0 0 0 1.6 1.9q35.7-2.9 71.5-9a7 7 0 0 0 5.8-6.3l4.7-57.8a5 5 0 0 0 -5.8-5.3zm-274.4 74.2q35.7 6.2 71.5 9.1a3.5 3.5 0 0 1 3.2 3.2l4.3 51.5a4.5 4.5 0 0 1 -4.5 4.9q-32.1-.7-64.1-2a7.5 7.5 0 0 1 -7.1-6.7l-6.3-57.3a2.5 2.5 0 0 1 3-2.7zm271.2 0q-35.7 6.2-71.5 9.1a3.5 3.5 0 0 0 -3.2 3.2l-4.3 51.5a4.5 4.5 0 0 0 4.5 4.9q32.1-.7 64.1-2a7.5 7.5 0 0 0 7.1-6.7l6.3-57.3a2.5 2.5 0 0 0 -3-2.7zm-188.7 10q53.1 3.6 106.2 0a2.5 2.5 0 0 1 2.7 2.7l-4.4 52.1a4.5 4.5 0 0 1 -4.4 4.2q-47 .7-94 0a4.5 4.5 0 0 1 -4.4-4.2l-4.4-52.1a2.5 2.5 0 0 1 2.7-2.7zm-70.7 61.8q31.8 1.3 63.6 2a5 5 0 0 1 4.8 4.6l4.2 49.1a5 5 0 0 1 -4.9 5.4q-29.3 1-58.6 3a8 8 0 0 1 -8.5-6.9l-6.8-50.4a6 6 0 0 1 6.2-6.8zm247.6 0q-31.8 1.3-63.6 2a5 5 0 0 0 -4.8 4.6l-4.2 49.1a5 5 0 0 0 4.9 5.4q29.3 1 58.6 3a8 8 0 0 0 8.5-6.9l6.8-50.4a6 6 0 0 0 -6.2-6.8zm-170 2.2q46.2.7 92.4 0a4 4 0 0 1 4.1 4.4l-4.2 50a4.5 4.5 0 0 1 -4.6 4.1q-41.5-1.1-83 0a4.5 4.5 0 0 1 -4.6-4.1l-4.2-50a4 4 0 0 1 4.1-4.4zm-68.7 67q29.4-2 58.8-3a6 6 0 0 1 6.2 5.5l4.1 49.2a3.5 3.5 0 0 1 -3.2 3.8q-27.7 2.1-55.5 6.5a7 7 0 0 1 -8-5.8l-7.9-49.2a6 6 0 0 1 5.5-7zm229.8 0q-29.4-2-58.8-3a6 6 0 0 0 -6.2 5.5l-4.1 49.2a3.5 3.5 0 0 0 3.2 3.8q27.7 2.1 55.5 6.5a7 7 0 0 0 8-5.8l7.9-49.2a6 6 0 0 0 -5.5-7zm-156.5-3.5q41.6-1 83.2 0a3.5 3.5 0 0 1 3.4 3.8l-4.2 51.2a3.5 3.5 0 0 1 -3.7 3.2q-37.1-2.2-74.2 0a3.5 3.5 0 0 1 -3.7-3.2l-4.2-51.2a3.5 3.5 0 0 1 3.4-3.8zm-62.9 70.6q27-4.4 53.9-6.5a5.5 5.5 0 0 1 6 5.1l4 48.1a4 4 0 0 1 -3.8 4.3q-19 1.1-38.1-6.8a43.5 43.5 0 0 1 -26.1-32.5l-.9-4.7a6 6 0 0 1 5-7zm209 0q-27-4.4-53.9-6.5a5.5 5.5 0 0 0 -6 5.1l-4 48.1a4 4 0 0 0 3.8 4.3q19 1.1 38.1-6.8a43.5 43.5 0 0 0 26.1-32.5l.9-4.7a6 6 0 0 0 -5-7zm-139.9-7.5q35.4-1.9 70.8 0a4.5 4.5 0 0 1 4.3 4.9l-4.1 48.2a7.5 7.5 0 0 1 -7.2 6.9q-28.4.9-56.8 0a7.5 7.5 0 0 1 -7.2-6.9l-4.1-48.2a4.5 4.5 0 0 1 4.3-4.9z";

/** On the keys: the four-way key's four marks, and the edges of the plate behind the four-way key, seen on the keys
 *  beside it. */
const MARKS =
  "M-9 510.4c6-2.1 12-2.1 18 0m-18 107.1c6 2.2 12 2.2 18 0m-63.6-64.5c-1.6 6.3-1.6 12.7 0 19m109.2-19c1.6 6.3 1.6 12.7 0 19M-77.2 503.4c-2.5.5-4.9 1.3-7.2 2.5c-6.6 3.6-11.2 10.2-12.3 17.6c-.6 4-.3 8.2-.3 12.2c0 6.2 0 12.5 0 18.7m194 0c0-6.2 0-12.5 0-18.7c0-4 .3-8.2-.3-12.2c-1.1-7.4-5.7-14-12.3-17.6c-2.3-1.2-4.7-2-7.2-2.5m-174.2 58.5c0 10.9 0 21.9 0 32.8c0 4.7-.4 11.7.5 16.1c1.7 8.2 7.7 15.1 15.5 17.8c5.8 2 12.5 1.4 18.5 1.4m125 0c6 0 12.7.6 18.5-1.4c7.8-2.7 13.8-9.6 15.5-17.8c.9-4.4.5-11.4.5-16.1c0-10.9 0-21.9 0-32.8";

/** The handsets printed on Send and End, filled: one glyph (a curved handle, its earpiece and mouthpiece), End's
 *  Send's mirrored, with its bar. */
const HANDSETS =
  "M-129.2 596.3c-.4.1-.7.3-.9.7c-.2.7.7 5.8.8 6.9c.1.7 0 1.7.9 2c.5.1 6.1-.6 6.5-.9c.7-.4.4-1.4 1.2-1.5c1.6-.4 7.2 2.6 8.6 3.5c1.4 1 5.2 4 5.9 5.5c.4 1-.9 1.2-.9 2.1c0 .6 1.5 5.4 1.9 6c.1.1.3.3.4.4c.9.3 2.4-.5 3.2-.8c.9-.3 4.9-1.3 5.3-1.9c.6-.8-.3-2.6-.6-3.4c-.3-1-.5-2.3-1-3.2c-.4-.6-1.1-.4-1.5-.9c-1.2-1.6-2.3-3.3-3.7-4.7c-3.6-3.8-8.1-6.7-13.1-8.3c-2-.7-4.5-.9-5.8-1.3c-.5-.2-.7-.8-1.2-.9c-.8-.2-5 .5-6 .7zm258.4 0c.4.1.7.3.9.7c.2.7-.7 5.8-.8 6.9c-.1.7 0 1.7-.9 2c-.5.1-6.1-.6-6.5-.9c-.7-.4-.4-1.4-1.2-1.5c-1.6-.4-7.2 2.6-8.6 3.5c-1.4 1-5.2 4-5.9 5.5c-.4 1 .9 1.2.9 2.1c0 .6-1.5 5.4-1.9 6c-.1.1-.3.3-.4.4c-.9.3-2.4-.5-3.2-.8c-.9-.3-4.9-1.3-5.3-1.9c-.6-.8.3-2.6.6-3.4c.3-1 .5-2.3 1-3.2c.4-.6 1.1-.4 1.5-.9c1.2-1.6 2.3-3.3 3.7-4.7c3.6-3.8 8.1-6.7 13.1-8.3c2-.7 4.5-.9 5.8-1.3c.5-.2.7-.8 1.2-.9c.8-.2 5 .5 6 .7zm-12.7 12.9c-1.1-1.5-3.3.6-4.4 1.3c-.9.5-3.3 1.7-3.5 2.8c-.1.7 1.1 2.2 1.5 2.9c1.1 1.5 3.4-.6 4.4-1.3c.9-.6 3.4-1.8 3.5-2.8c.1-.7-1-2.2-1.5-2.9z";

/** The soft keys' two short lines, the phone's one colour. */
const ACCENTS = "M-136 506.2l40.5 3.9m231.5-3.9l-40.5 3.9";

/** The view box: the phone's 426 x 946 pixels round its axis (x 0), the screen's middle on it. */
const VIEW_BOX = "-213 32 426 946";

/** The outline, sized and placed by `className`; hidden from screen readers (the page's words say what ngfxe is). */
export function Outline({ className }: { className?: string }) {
  return (
    <svg
      aria-hidden="true"
      focusable="false"
      data-outline=""
      viewBox={VIEW_BOX}
      fill="none"
      stroke="currentColor"
      strokeLinecap="round"
      strokeLinejoin="round"
      className={className}
    >
      <defs>
        <radialGradient id="ngfxe-outline-glow" cx="50%" cy="45%" r="60%">
          <stop offset="0" className="outline-glow-stop" />
          <stop offset="1" className="outline-glow-stop" />
        </radialGradient>
      </defs>
      <rect
        x="-122.07"
        y="216.45"
        width="244.14"
        height="245.74"
        fill="url(#ngfxe-outline-glow)"
        stroke="none"
        className="outline-glow"
      />
      <g className="outline-lines">
        <path pathLength={1} d={BODY} />
        <path pathLength={1} d={DISPLAY} />
        <path pathLength={1} d={RECESS} className="outline-recess" />
        <path pathLength={1} d={EARPIECE} className="outline-faint" />
        <path pathLength={1} d={KEYS} className="outline-keys" />
        <path pathLength={1} d={MARKS} className="outline-keys outline-faint" />
      </g>
      <path pathLength={1} d={ACCENTS} className="outline-accent" />
      <g className="outline-keys">
        <path d={HANDSETS} fill="currentColor" stroke="none" className="outline-fill" />
      </g>
    </svg>
  );
}
