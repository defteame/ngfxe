// SPDX-License-Identifier: MPL-2.0
// The access code's cookie: what the access link's page (`/pass/`) sets from the link's fragment, and what the app
// renews at each load and offers to forget. One place for its form, imported by both pages (a chunk under `/pass/`, the
// one path the gate lets through without the cookie). The page never shows, logs or sends the code: the browser sends
// the cookie.

/** The gate as `env.json` and `pass/gate.json` name it (`ngfxe_app_model::env::Gate`). */
export interface GateCookie {
  /** The cookie's name: `__Secure-ngfxe_code_<env>`. */
  cookie: string;
  /** The domain it is set for (`ngfxe.com`: the app's host and the gateway's). */
  domain: string;
  /** Its lifetime, days. */
  days: number;
}

/** An access code as the link carries it: base64url, 22 characters for the 128 random bits (a longer one taken). */
const CODE_FORM = /^[A-Za-z0-9_-]{22,64}$/;

/** Whether `v` is a gate's description (`pass/gate.json`'s fields). */
export function isGateCookie(v: unknown): v is GateCookie {
  if (typeof v !== "object" || v === null) return false;
  const g = v as Record<string, unknown>;
  return (
    typeof g.cookie === "string" &&
    /^__Secure-[A-Za-z0-9_-]+$/.test(g.cookie) &&
    typeof g.domain === "string" &&
    /^[a-z0-9-]+(\.[a-z0-9-]+)+$/.test(g.domain) &&
    typeof g.days === "number" &&
    Number.isInteger(g.days) &&
    g.days > 0
  );
}

/** Whether the site refused a probe of the app's `env.json` (`no-store`, a redirect not followed): the edge's `403`, or
 *  a redirect to the front door. */
export function gateRefused(r: Pick<Response, "type" | "status">): boolean {
  return r.type === "opaqueredirect" || r.status === 403 || (r.status >= 300 && r.status < 400);
}

/** The code a link's fragment carries (`#<code>`), or null when it carries none or a malformed one. */
export function codeOfFragment(hash: string): string | null {
  const code = hash.startsWith("#") ? hash.slice(1) : hash;
  return CODE_FORM.test(code) ? code : null;
}

/** The value of the cookie `name` in `cookies` (a `document.cookie`), or null. */
export function cookieValue(cookies: string, name: string): string | null {
  for (const part of cookies.split(";")) {
    const at = part.indexOf("=");
    if (at > 0 && part.slice(0, at).trim() === name) return part.slice(at + 1).trim();
  }
  return null;
}

/** The `document.cookie` assignment that keeps `code` for `gate`'s lifetime: for its domain and the whole site,
 *  `Secure` (its `__Secure-` prefix makes the browser refuse it otherwise), `SameSite=Lax` (a link opened from a chat
 *  app is a cross-site navigation). */
export function keepText(gate: GateCookie, code: string): string {
  return `${gate.cookie}=${code}; Domain=${gate.domain}; Path=/; Max-Age=${gate.days * 86400}; Secure; SameSite=Lax`;
}

/** The assignment that forgets it (the next load is refused until the link is opened again). */
export function forgetText(gate: GateCookie): string {
  return `${gate.cookie}=; Domain=${gate.domain}; Path=/; Max-Age=0; Secure; SameSite=Lax`;
}
