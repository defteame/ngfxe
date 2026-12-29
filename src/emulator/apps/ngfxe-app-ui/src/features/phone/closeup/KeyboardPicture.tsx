// SPDX-License-Identifier: MPL-2.0
// The picture of a phone's keyboard under its display close up, the part its view shows (`./photo.ts`).

import type { Box } from "../../../model/skin/scene";
import styles from "./CloseUp.module.css";
import type { KeyboardPhoto } from "./photo";

export function KeyboardPicture({ photo: { view, url }, at }: { photo: KeyboardPhoto; at: Box }) {
  const [x, y, w, h] = view.frame;
  const [kx, ky] = [at.w / w, at.h / h];
  return (
    <div
      className={styles.picture}
      data-keyboard-picture=""
      style={{ left: at.x, top: at.y, width: at.w, height: at.h }}
      aria-hidden="true"
    >
      {url === null ? null : (
        <img
          src={url}
          alt=""
          draggable={false}
          style={{ left: -x * kx, top: -y * ky, width: view.size[0] * kx, height: view.size[1] * ky }}
        />
      )}
    </div>
  );
}
