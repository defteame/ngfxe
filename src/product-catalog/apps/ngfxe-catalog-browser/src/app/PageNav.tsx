// SPDX-License-Identifier: MPL-2.0
// The top bar's page links, the current one on (`aria-current`): as words where the bar holds them, else one Pages
// menu (an action sheet under a finger). Compare says how many are compared; only Problems carries a badge, and only
// when there are problems.

import { ChevronDownIcon } from "lucide-react";
import type { ReactNode } from "react";

import { Badge } from "@ngfxe/ui-kit/components/badge";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Menu, MenuContent, MenuRadioGroup, MenuRadioItem, MenuTrigger } from "@ngfxe/ui-kit/components/menu";

import { type Route, href } from "../model/routes.ts";
import { useCatalog } from "../store/context.tsx";
import { useCompare } from "../store/prefs.ts";
import { navigate } from "../shared/lib/router.ts";
import { Link } from "../shared/ui/Link.tsx";

interface PageLink {
  id: string;
  words: string;
  to: string;
  pages: readonly Route["page"][];
}

export function PageNav({ route }: { route: Route }): ReactNode {
  const compare = useCompare();
  const problems = useCatalog((s) => s.reading?.lookups.index.problems ?? null);
  const errors = problems?.some((p) => p.level === "error") ?? false;
  const compared = compare.ids.length;
  const links: PageLink[] = [
    { id: "overview", words: "Overview", to: href.overview(), pages: ["overview"] },
    { id: "products", words: "Products", to: href.products(), pages: ["products", "product", "family"] },
    { id: "hardware", words: "Hardware", to: href.hardware(), pages: ["hardware", "item"] },
    {
      id: "compare",
      words: compared === 0 ? "Compare" : `Compare (${compared})`,
      to: href.compare(compared === 0 ? null : compare.ids),
      pages: ["compare"],
    },
    { id: "sources", words: "Sources", to: href.sources(), pages: ["sources"] },
    { id: "problems", words: "Problems", to: href.problems(), pages: ["problems"] },
  ];
  const here = links.find((l) => l.pages.includes(route.page))?.id ?? "";
  const badge = (id: string) =>
    id === "problems" && problems !== null && problems.length > 0 ? (
      <Badge variant={errors ? "destructive" : "warning"} size="count">
        {problems.length}
      </Badge>
    ) : null;
  return (
    <>
      <nav aria-label="Pages" className="hidden min-w-0 items-center gap-0.5 @4xl/page:flex">
        {links.map((l) => (
          <Button key={l.id} variant="ghost" size="sm" asChild>
            <Link
              to={l.to}
              page
              aria-current={l.id === here ? "page" : undefined}
              {...(l.id === "compare" ? { "data-testid": "compare-link" } : {})}
            >
              {l.words}
              {/* on its own page the head gives the count; the on-state ground would leave the tinted count under 4.5:1 */}
              {l.id === here ? null : badge(l.id)}
            </Link>
          </Button>
        ))}
      </nav>
      <div className="flex min-w-0 @4xl/page:hidden">
        <Menu>
          <MenuTrigger>
            <Button variant="ghost" size="sm">
              Pages <ChevronDownIcon aria-hidden="true" />
            </Button>
          </MenuTrigger>
          <MenuContent title="Pages" align="start">
            <MenuRadioGroup
              value={here}
              onValueChange={(id) => {
                const to = links.find((l) => l.id === id)?.to;
                if (to !== undefined) navigate(to);
              }}
            >
              {links.map((l) => (
                <MenuRadioItem key={l.id} value={l.id}>
                  {l.words}
                  {badge(l.id)}
                </MenuRadioItem>
              ))}
            </MenuRadioGroup>
          </MenuContent>
        </Menu>
      </div>
    </>
  );
}
