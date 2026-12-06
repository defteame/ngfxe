// SPDX-License-Identifier: MPL-2.0
// A picture the browser decodes into an image element.

/** The picture at `url`, decoded; null where it does not load or the page has no `Image`. */
export function loadImage(url: string): Promise<HTMLImageElement | null> {
  if (typeof Image === "undefined") return Promise.resolve(null);
  return new Promise((ok) => {
    const img = new Image();
    img.onload = () => {
      ok(img);
    };
    img.onerror = () => {
      ok(null);
    };
    img.src = url;
  });
}
