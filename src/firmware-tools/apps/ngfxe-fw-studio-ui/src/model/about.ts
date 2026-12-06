// SPDX-License-Identifier: MPL-2.0
// About's facts in one list of names and values (as the app's About): the version, the backend, where it runs, the
// engine, its knowledge base, then the host's own lines (`Settings: …`, `Die cache: …`), each said once. The host's
// first line names its backend again (`Web · the core and the engine in this tab's workers`); that word is left to
// the backend's row.

/** A fact: its name, its value, whether the value is a literal (a path, a digest) in the code's face. */
export interface AboutFact {
  name: string;
  value: string;
  literal: boolean;
}

/** What About reads: the core's version, its backend (`Web · 1 worker`), the engine's (when known), the host's lines. */
export interface AboutFrom {
  version: string;
  backend: string;
  engine: { version: string; formats: number; kb: string } | null;
  lines: readonly string[];
}

/** The facts in About's order. */
export function aboutFacts(a: AboutFrom): AboutFact[] {
  const facts: AboutFact[] = [
    { name: "Version", value: a.version, literal: false },
    { name: "Backend", value: a.backend, literal: false },
  ];
  // the backend's own word (`Web`, `Native`) said once, in its row
  const word = a.backend.split(" · ")[0] ?? "";
  for (const line of a.lines) {
    const named = /^([^:·]+): (.+)$/.exec(line);
    if (named?.[1] !== undefined && named[2] !== undefined) {
      facts.push({ name: named[1], value: named[2], literal: true });
      continue;
    }
    const lead = `${word} · `;
    facts.push({
      name: "Runs",
      value: word !== "" && line.startsWith(lead) ? line.slice(lead.length) : line,
      literal: false,
    });
  }
  if (a.engine) {
    facts.push({
      name: "Engine",
      value: `${a.engine.version} · ${String(a.engine.formats)} ${a.engine.formats === 1 ? "format" : "formats"}`,
      literal: false,
    });
    facts.push({ name: "Knowledge base", value: a.engine.kb.slice(0, 16), literal: true });
  }
  return facts;
}
