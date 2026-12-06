// SPDX-License-Identifier: MPL-2.0
// Words that name phones (`Fits the Nokia 6220 (RH-20)`), a type designator never broken at its hyphen: where the line
// has no room for `(RH-20)`, the designator goes to the next line whole rather than as `(RH-` and `20)`.

/** A type designator, with the brackets round it where it has them (`(RH-20)`, `NHL-4JX`). */
const DESIGNATOR = /(\(?\b[A-Z]{1,4}-[0-9A-Z]{1,4}\b\)?)/;

/** The words, each designator in them kept on one line. */
export function PhoneWords({ text }: { text: string }) {
  return (
    <>
      {text.split(DESIGNATOR).map((part, i) =>
        i % 2 === 1 ? (
          <span key={i} className="whitespace-nowrap">
            {part}
          </span>
        ) : (
          part
        ),
      )}
    </>
  );
}
