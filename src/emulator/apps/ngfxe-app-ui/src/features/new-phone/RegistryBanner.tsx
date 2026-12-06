// SPDX-License-Identifier: MPL-2.0
// The offer to turn ngfxe's registry on, at the top of a model's list of flash images on the desktop: the registry is
// off until the person turns it on, and nothing is asked of any server before. The host says when to offer it (the
// offer's `banner`: off, nothing chosen yet, the banner not closed; never in a browser). One quiet line, *Enable*
// and a close button: *Enable* turns the registry on and the list loads; × closes the offer for good, the registry
// staying off. Either way Settings › Registries… changes it later. Under it, one quiet line for each registry
// on whose last read failed (the host skips it and keeps the list it gave last; the settings say more).

import { XIcon } from "lucide-react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Callout } from "@ngfxe/ui-kit/components/form";

import { useApp, useAppStore } from "../../store/context";

/** The banner's words. */
export const REGISTRY_BANNER =
  "Enable pre-built flash images from ngfxe's registry (files.ngfxe.com)? Change this later in Settings › Registries…";

/** The registries on whose last read failed, a quiet line each (module head); nothing when none did. */
function RegistryNotes() {
  const registries = useApp((s) => s.images.catalog?.registries);
  const failed = (registries ?? []).filter((r) => r.enabled && r.failed === true);
  if (failed.length === 0) return null;
  return (
    <ul className="flex flex-col gap-0.5 text-note text-muted-foreground" data-registry-notes="">
      {failed.map((r) => (
        <li key={r.id} data-registry-note={r.id}>
          {r.ngfxe === true ? "ngfxe's registry" : r.name}: {r.status}
        </li>
      ))}
    </ul>
  );
}

/** The banner (module head), or nothing when the host does not offer it; the failing registries' lines under it. */
export function RegistryBanner() {
  const store = useAppStore();
  const offered = useApp((s) => s.images.catalog?.banner === true);
  const busy = useApp((s) => s.images.loading);
  if (!offered) return <RegistryNotes />;
  return (
    <>
      <Callout className="flex flex-wrap items-center gap-x-3 gap-y-2" role="status" data-registry-banner="">
        <span className="min-w-0 flex-1 basis-64">{REGISTRY_BANNER}</span>
        <span className="flex items-center gap-1">
          <Button
            size="sm"
            loading={busy}
            data-registry-enable=""
            onClick={() => {
              void store.getState().setImageSource({ enabled: true });
            }}
          >
            Enable
          </Button>
          <Button
            variant="ghost"
            size="icon-xs"
            aria-label="Close"
            data-registry-close=""
            onClick={() => {
              void store.getState().setImageSource({ banner: false });
            }}
          >
            <XIcon />
          </Button>
        </span>
      </Callout>
      <RegistryNotes />
    </>
  );
}
