// SPDX-License-Identifier: MPL-2.0
// Status's groups of what the phone sees and hears: the camera and microphone (`./MediaInputs.tsx`), and the sound (its
// buffer, the captured sounds: the newest few, all in their dialog). The sensors are the configuration's.

import { useId } from "react";

import { RowHead } from "@ngfxe/ui-kit/components/form-row";
import { NativeSelect, NativeSelectOption } from "@ngfxe/ui-kit/components/native-select";
import { mediaTitle } from "../../../model/options/mediaLive";
import { QUEUE_COST, QUEUES, audioQueueOf } from "../../../store/audioQueue";
import { useApp, useAppStore } from "../../../store/context";
import { MEDIA_GROUP, type PhoneSession } from "../../../store/store";
import { SoundsList } from "../dialogs/SoundsList";
import { Group } from "./Group";
import { MediaInputs } from "./MediaInputs";

/** The sound queued before it plays after a silence (`../../../store/audioQueue.ts`): off, 0.4, 0.8, 1.5 or 2 s,
 *  applied at once; its cost under it. */
function AudioQueueField() {
  const store = useAppStore();
  const queue = useApp((s) => s.audioQueue);
  const id = useId();
  return (
    <div className="flex flex-col gap-1.5" data-sound-field="buffer">
      <RowHead label="Sound buffer" htmlFor={id} />
      <NativeSelect
        id={id}
        name="audio-queue"
        width="full"
        aria-describedby={`${id}-cost`}
        value={String(queue)}
        onChange={(e) => {
          store.getState().setAudioQueue(audioQueueOf(e.target.value, queue));
        }}
      >
        {QUEUES.map((q) => (
          <NativeSelectOption key={q.ms} value={String(q.ms)}>
            {q.words}
          </NativeSelectOption>
        ))}
      </NativeSelect>
      <p id={`${id}-cost`} className="text-note text-muted-foreground">
        {QUEUE_COST}
      </p>
    </div>
  );
}

/** How many of the newest captured sounds Status shows; the rest are in their dialog. */
export const SOUNDS_SHOWN = 5;

/** The groups in Status after the readouts: camera and microphone (`MEDIA_GROUP`, what opens there) and the sound. */
export function MediaGroups({ phone }: { phone: PhoneSession }) {
  const dsp = useApp((s) => s.dsp);
  const id = useId();
  return (
    <>
      <Group title={mediaTitle(phone.face.abilities.camera)} name={MEDIA_GROUP}>
        <MediaInputs phone={phone} />
      </Group>
      <Group title="Sound" name="sound">
        <div className="flex flex-col gap-4">
          <AudioQueueField />
          <div
            className="flex flex-col gap-1.5"
            role="group"
            aria-labelledby={`${id}-sounds`}
            data-sound-field="sounds"
          >
            <RowHead label="Captured sounds" labelId={`${id}-sounds`} />
            {dsp === "lle" ? (
              <SoundsList newest={SOUNDS_SHOWN} />
            ) : (
              <p className="text-note text-muted-foreground">Only with LLE.</p>
            )}
          </div>
        </div>
      </Group>
    </>
  );
}
