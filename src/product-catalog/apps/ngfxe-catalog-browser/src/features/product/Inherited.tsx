// SPDX-License-Identifier: MPL-2.0
// A link to the product type a section inherits from.

import type { ReactNode } from "react";

import { href } from "../../model/routes.ts";
import { useLookups } from "../../store/hooks.ts";
import { Link } from "../../shared/ui/Link.tsx";
import { LINK } from "../../shared/ui/links.ts";

/** A link to the product type a section inherits from, with its model. */
export function Inherited({ id }: { id: string }): ReactNode {
  const lookups = useLookups();
  const model = lookups.productById.get(id)?.model;
  return (
    <Link to={href.product(id)} className={LINK}>
      {model === undefined || model === id ? "" : `the ${model} `}
      {id}
    </Link>
  );
}
