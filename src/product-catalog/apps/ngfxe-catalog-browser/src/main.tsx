// SPDX-License-Identifier: MPL-2.0
// The catalog browser's entry point: the styles, the catalog's store over the page's own server, and the app.

import "./styles/globals.css";

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { App } from "./app/App.tsx";
import { httpApi } from "./store/api.ts";
import { createCatalog } from "./store/catalog.ts";

const root = document.getElementById("root");
if (root !== null) {
  const catalog = createCatalog(httpApi);
  createRoot(root).render(
    <StrictMode>
      <App catalog={catalog} />
    </StrictMode>,
  );
}
