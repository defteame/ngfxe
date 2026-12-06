// SPDX-License-Identifier: MPL-2.0
// A link within the page.

import { type AnchorHTMLAttributes, createContext, useContext } from "react";

import { forBrowser, navigate } from "../lib/router.ts";

/** Where provided, offered a plain click on a link to `to`: it returns true when it took the click, and the page does
 *  not follow the link. */
export const LinkFollow = createContext<((to: string) => boolean) | null>(null);

/** A link within the page: a real `<a href>`, followed by the page unless the click is the browser's. */
export function Link({
  to,
  replace,
  page,
  onClick,
  ...props
}: AnchorHTMLAttributes<HTMLAnchorElement> & {
  to: string;
  replace?: boolean;
  /** Opens the page, never the side panel. */
  page?: boolean;
}) {
  const follow = useContext(LinkFollow);
  return (
    <a
      href={to}
      onClick={(e) => {
        onClick?.(e);
        if (forBrowser(e) || (props.target !== undefined && props.target !== "_self")) return;
        e.preventDefault();
        if (page !== true && follow?.(to) === true) return;
        navigate(to, replace === true ? { replace: true } : {});
      }}
      {...props}
    />
  );
}
