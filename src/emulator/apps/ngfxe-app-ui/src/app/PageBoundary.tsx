// SPDX-License-Identifier: MPL-2.0
// A part of the page that fails as it is drawn. React takes away everything up to the nearest boundary then, and where
// there is none, the whole page: it stays empty. There are two (`./App.tsx`): around the view the page shows (Home, a
// model's page, Skins, *Try it*, the running phone), and around the whole page, for what stands over its views. In the
// place of what failed stands what its owner gives instead (`./PageFailure.tsx`), with the way to draw it again.

import { Component, type ReactNode } from "react";

interface Props {
  children: ReactNode;
  /** What stands in the part's place; `again` draws the part anew. */
  instead: (again: () => void) => ReactNode;
}

export class PageBoundary extends Component<Props, { failed: boolean }> {
  override state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  private readonly again = () => {
    this.setState({ failed: false });
  };

  override render() {
    return this.state.failed ? this.props.instead(this.again) : this.props.children;
  }
}
