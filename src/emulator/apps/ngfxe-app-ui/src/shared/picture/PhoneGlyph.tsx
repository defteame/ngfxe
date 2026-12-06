// SPDX-License-Identifier: MPL-2.0
// A generic handset, the app's own drawing (no maker's artwork): what a phone card or a skin's tile shows where there
// is no picture.

/** The handset, sized by `className`; its body in `body` where given (a generic look's colour), else muted. */
export function PhoneGlyph({ body = null, className }: { body?: string | null; className?: string }) {
  return (
    <svg viewBox="0 0 40 72" aria-hidden="true" className={className}>
      <rect
        x="3"
        y="2"
        width="34"
        height="68"
        rx="9"
        className={body === null ? "fill-muted-foreground/25 stroke-muted-foreground/60" : "stroke-muted-foreground/60"}
        style={body === null ? undefined : { fill: body }}
        strokeWidth="1.5"
      />
      <rect x="8" y="9" width="24" height="21" rx="2.5" className="fill-background stroke-muted-foreground/50" />
      <circle cx="20" cy="39" r="4.5" className="fill-muted-foreground/40" />
      {[0, 1, 2, 3].map((r) =>
        [0, 1, 2].map((c) => (
          <rect
            key={`${String(r)}-${String(c)}`}
            x={9 + c * 8}
            y={47 + r * 5.5}
            width="6"
            height="3.6"
            rx="1.4"
            className="fill-muted-foreground/45"
          />
        )),
      )}
    </svg>
  );
}
