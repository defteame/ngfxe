// SPDX-License-Identifier: MPL-2.0

//! The live sources' commands: the host's camera frame and microphone sound, and a replay's live input given back.
//! Each is applied at this stop and logged as what the machine takes in ([`crate::live`]).

use ngfxe_emu_proto::payload::{FrameFormat, InputSupply};

use super::unsupported;
use crate::session::Session;

impl Session {
    /// [`Command::CameraFrame`](ngfxe_emu_proto::api::Command::CameraFrame): the live camera's frame.
    pub(super) fn camera_frame(&mut self, (width, height, format): (u16, u16, FrameFormat), data: &[u8], steps: u64) {
        let epoch = self.drivers.epoch;
        let camera = self
            .camera_at()
            .map(|(n, c)| (&mut self.assembled.machine.nodes_mut()[n], c));
        if let Err(what) = self.live.camera_frame(
            camera,
            &mut self.drivers.events,
            (epoch, steps),
            (width, height, format),
            data,
        ) {
            self.drivers.events.push(unsupported(steps, what));
        }
    }

    /// [`Command::MicPcm`](ngfxe_emu_proto::api::Command::MicPcm): the live microphone's sound.
    pub(super) fn mic_pcm(&mut self, (rate, channels): (u32, u8), samples: &[i16], steps: u64) {
        let epoch = self.drivers.epoch;
        let Some((n, m)) = self.mic_at() else {
            self.drivers
                .events
                .push(unsupported(steps, "microphone sound (no microphone)"));
            return;
        };
        let node = &mut self.assembled.machine.nodes_mut()[n];
        if let Err(what) = self.live.mic_pcm(
            (node, m),
            &mut self.drivers.events,
            (epoch, steps),
            (rate, channels),
            samples,
        ) {
            self.drivers.events.push(unsupported(steps, what));
        }
    }

    /// [`Command::Supply`](ngfxe_emu_proto::api::Command::Supply): a replay's live input given back (or a frontend's
    /// supply), taken in as recorded.
    pub(super) fn supply(&mut self, supply: InputSupply, steps: u64) {
        let epoch = self.drivers.epoch;
        match supply {
            InputSupply::Camera(picture) => {
                let camera = self
                    .camera_at()
                    .map(|(n, c)| (&mut self.assembled.machine.nodes_mut()[n], c));
                if let Err(what) = self
                    .live
                    .camera_supply(camera, &mut self.drivers.events, (epoch, steps), picture)
                {
                    self.drivers.events.push(unsupported(steps, what));
                }
            }
            InputSupply::Mic(pcm) => {
                let Some((n, m)) = self.mic_at() else {
                    self.drivers
                        .events
                        .push(unsupported(steps, "microphone sound (no microphone)"));
                    return;
                };
                let node = &mut self.assembled.machine.nodes_mut()[n];
                if let Err(what) = self
                    .live
                    .mic_supply((node, m), &mut self.drivers.events, (epoch, steps), pcm)
                {
                    self.drivers.events.push(unsupported(steps, what));
                }
            }
        }
    }
}
