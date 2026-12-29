// SPDX-License-Identifier: MPL-2.0
// The scene drawn: the stage behind it, laid out from the scene, never a presenter's insides (`./stageGeometry.ts`'s
// `stageOf`), and each item by its presenter kind's drawing (`../face/Item.tsx`). One item that is all of the
// scene stands in the stage's flow; several, or one with room beside it, stand in a box the scene's size, each at its
// own box, side by side at one physical scale on one floor. When the scene's presenter goes (another skin, the
// picture given up, the view closed) or the phone takes another pose, what the pointers hold is released, so no key
// stays down in the machine. A pose is drawn once its pictures are there (`../face/pictures.ts`): until then the phone
// stays as it stood.

import { useEffect, useRef } from "react";

import { useLaid } from "@ngfxe/ui-kit/frame";

import { useCore } from "../../../store/context";
import { letGoAll, usePhoneUi } from "../PhoneUi";
import type { Presenter } from "../../../model/skin/presenter";
import type { Scene } from "../../../model/skin/scene";
import type { SteadyStatus } from "../../../model/status/pulse";
import { Stage } from "./Stage";
import styles from "../face/Face.module.css";
import { Item } from "../face/Item";
import { usePicturesAhead, useScenePictured } from "../face/pictures";
import { screenLight, stageOf } from "./stageGeometry";

/** The scene the phone view shows and its presenter (the test drivers' hook, `window.__ngfxe.scene()` and `hit(x, y)`).
 */
let shown: { presenter: Presenter; scene: Scene } | null = null;

/** The scene shown now, or null. */
export function shownScene(): { presenter: Presenter; scene: Scene } | null {
  return shown;
}

/** Says that a phone view shows this scene of the presenter's phone, until what it returns is called. */
export function sayShown(presenter: Presenter, scene: Scene): () => void {
  const now = { presenter, scene };
  shown = now;
  return () => {
    if (shown === now) shown = null;
  };
}

interface SceneViewProps {
  presenter: Presenter;
  scene: Scene;
  status: SteadyStatus;
}

/** The scene is one item and nothing beside it: that one needs no box of its own. */
function fillsScene({ items, w, h }: Scene): boolean {
  const [one] = items;
  return items.length === 1 && one?.box.w === w && one.box.h === h;
}

export function SceneView({ presenter, scene: next, status }: SceneViewProps) {
  const core = useCore();
  const scene = useScenePictured(presenter, next);
  usePicturesAhead(presenter, scene);
  const ui = usePhoneUi();
  const { turn } = useLaid();
  // the phone view's shared parts as last drawn: what the pointers hold is read when the presenter or the pose goes
  const latest = useRef(ui);
  useEffect(() => {
    latest.current = ui;
  });
  useEffect(
    () => () => {
      letGoAll(latest.current.hands, latest.current);
    },
    [core, presenter, scene.pose],
  );
  useEffect(() => sayShown(presenter, scene), [presenter, scene]);
  return (
    <>
      <Stage
        geometry={stageOf(scene, turn)}
        dpr={scene.dpr}
        screen={screenLight(status.powered, status.display_light)}
        paused={status.paused}
      />
      {fillsScene(scene) ? (
        <Item
          key={`${scene.items[0]?.device ?? ""}/${scene.items[0]?.view ?? ""}`}
          presenter={presenter}
          scene={scene}
          index={0}
          status={status}
        />
      ) : (
        <div className={styles.row} style={{ width: `${scene.w}px`, height: `${scene.h}px` }} data-scene-row="">
          {scene.items.map((item, i) => (
            <div
              key={`${item.device}/${item.view}`}
              className={styles.rowItem}
              style={{ left: `${item.box.x}px`, top: `${item.box.y}px` }}
              data-view={item.view}
            >
              <Item presenter={presenter} scene={scene} index={i} status={status} />
            </div>
          ))}
        </div>
      )}
    </>
  );
}
