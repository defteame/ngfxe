// SPDX-License-Identifier: MPL-2.0
// What a page or a part shows when it has nothing to show: the kit's centred empty state.

import type { ReactNode } from "react";

import {
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
  Empty as KitEmpty,
} from "@ngfxe/ui-kit/components/empty";

export function Empty({
  title,
  children,
  icon,
  action,
}: {
  title: string;
  children?: ReactNode;
  icon?: ReactNode;
  /** Its one action (an outline button or link). */
  action?: ReactNode;
}): ReactNode {
  return (
    <KitEmpty data-empty="">
      <EmptyHeader>
        {icon !== undefined ? <EmptyMedia>{icon}</EmptyMedia> : null}
        <EmptyTitle>{title}</EmptyTitle>
        {children !== undefined ? <EmptyDescription>{children}</EmptyDescription> : null}
      </EmptyHeader>
      {action !== undefined ? <EmptyContent>{action}</EmptyContent> : null}
    </KitEmpty>
  );
}
