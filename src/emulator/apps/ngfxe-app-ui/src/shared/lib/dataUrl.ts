// SPDX-License-Identifier: MPL-2.0
// `data:` URLs: a file's octets as one (base64, as the page's protocol carries them), and one read back.

/** A file's octets as a `data:` URL (base64), as the page's protocol carries them. */
export function dataUrlOf(f: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => {
      if (typeof r.result === "string") resolve(r.result);
      else reject(new Error("The file could not be read: choose it again"));
    };
    r.onerror = () => {
      reject(r.error ?? new Error("The file could not be read: choose it again"));
    };
    r.readAsDataURL(f);
  });
}

/** A `data:` URL's parts: its media type with any parameters but `;base64`, whether its data is base64, and the data
 *  after the comma. */
export interface DataUrlParts {
  type: string;
  base64: boolean;
  data: string;
}

/** `url`'s parts; null where it is no `data:` URL or has no comma. */
export function dataUrlParts(url: string): DataUrlParts | null {
  if (!url.startsWith("data:")) return null;
  const comma = url.indexOf(",");
  if (comma < 0) return null;
  const head = url.slice("data:".length, comma);
  const base64 = head.endsWith(";base64");
  return { type: base64 ? head.slice(0, -";base64".length) : head, base64, data: url.slice(comma + 1) };
}

/** How many octets a `data:` URL carries: its base64's (RFC 4648 §4, its padding not counted), else its text's
 *  length. */
export function dataUrlOctets(url: string): number {
  const p = dataUrlParts(url);
  if (p === null) return 0;
  if (!p.base64) return p.data.length;
  const pad = p.data.endsWith("==") ? 2 : p.data.endsWith("=") ? 1 : 0;
  return Math.floor((p.data.length * 3) / 4) - pad;
}

/** The octets `url` carries: its base64 decoded, or its percent-encoded text as UTF-8. Null where it is no `data:` URL
 *  or its data does not decode. */
export function dataUrlBytes(url: string): Uint8Array<ArrayBuffer> | null {
  const p = dataUrlParts(url);
  if (p === null) return null;
  try {
    return p.base64
      ? Uint8Array.from(atob(p.data), (c) => c.charCodeAt(0))
      : new TextEncoder().encode(decodeURIComponent(p.data));
  } catch {
    return null;
  }
}

/** The text `url` carries, its octets read as UTF-8; null where `dataUrlBytes` gives none. */
export function dataUrlText(url: string): string | null {
  const bytes = dataUrlBytes(url);
  return bytes === null ? null : new TextDecoder().decode(bytes);
}
