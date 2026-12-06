// SPDX-License-Identifier: MPL-2.0
// Words that name code between backticks (a check's or a refusal's from the core: "`demo-phone` is taken"): each part
// in the code face, without the backticks. A lone backtick stays as written.

import { Fragment } from "react";

function CodeWords({ children }: { children: string }) {
  const parts = children.split("`");
  return (
    <>
      {parts.map((part, i) => {
        if (i % 2 === 0) return <Fragment key={i}>{part}</Fragment>;
        if (i === parts.length - 1) return <Fragment key={i}>{`\`${part}`}</Fragment>;
        return (
          <code key={i} data-slot="code-words-code" className="font-mono">
            {part}
          </code>
        );
      })}
    </>
  );
}

export { CodeWords };
