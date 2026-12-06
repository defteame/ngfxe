// SPDX-License-Identifier: MPL-2.0

//! The host's own camera and microphone (`Capability::HostCapture`; the live sources): listed by the host
//! (`ngfxe_host::capture`'s DirectShow cameras, `cpal`'s microphones), chosen by name (`live_camera`, `live_mic`)
//! before start or while the phone runs, and fed to the phone as the web core's driver takes the page's: a camera frame
//! whenever the phone's camera asks for the next (`need_frame`, answered here), the microphone's sound queued for the
//! session at the top of each slice (`Host::mic`). The choice outlives a phone (the next one started sees and hears
//! it); the devices are open while a phone runs and released at its close, so the camera's light goes out.

use crate::native::mic::{self, Microphone};
use ngfxe_app_model::command::Notice;
use ngfxe_app_proto::protocol::Event;
use ngfxe_emu_proto::payload::FrameFormat;
use ngfxe_host::capture::{self, Camera};

use super::{Core, In};
use crate::driver::Live;

/// The host's camera in use: the device, whether the phone's camera wants a frame (and it was asked of the device), its
/// failure reported once.
struct Cam {
    cam: Camera,
    wanted: bool,
    requested: bool,
    failed: bool,
}

/// The host's camera and microphone: the choices, and the devices open while a phone runs.
#[derive(Default)]
pub(in crate::native) struct HostDevices {
    camera: Option<String>,
    mic_name: Option<String>,
    cam: Option<Cam>,
    mic: Option<Microphone>,
    mic_failed: bool,
}

impl HostDevices {
    /// What the driver's host borrows: the camera's frame wanted, the microphone.
    pub(in crate::native) fn parts(&mut self) -> (Option<&mut bool>, Option<&mut Microphone>) {
        (self.cam.as_mut().map(|c| &mut c.wanted), self.mic.as_mut())
    }

    /// The devices let go (the phone closed): the choices stay for the next phone.
    pub(in crate::native) fn close_devices(&mut self) {
        self.cam = None;
        self.mic = None;
    }
}

impl Core {
    /// The host's cameras and microphones listed on a thread (`Command::Devices`): `Event::Devices` answers.
    pub(super) fn devices(&mut self) {
        let me = self.me.clone();
        let spawned = std::thread::Builder::new()
            .name("ngfxe-devices".to_owned())
            .spawn(move || {
                let mut errors = Vec::new();
                let cameras = capture::cameras().map_or_else(
                    |e| {
                        errors.push(format!("the cameras: {e}"));
                        Vec::new()
                    },
                    |v| v.into_iter().map(|c| c.name).collect(),
                );
                // the host's default microphone first, as `mic::microphones` lists them
                let mics = mic::microphones().map_or_else(
                    |e| {
                        errors.push(format!("the microphones: {e}"));
                        Vec::new()
                    },
                    |v| v.into_iter().map(|m| m.name).collect(),
                );
                let error = (!errors.is_empty()).then(|| errors.join("; "));
                let _ = me.send(In::Devices(cameras, mics, error));
            });
        if spawned.is_err() {
            self.post(&Event::Devices {
                cameras: Vec::new(),
                mics: Vec::new(),
                error: Some("no thread to list the devices".to_owned()),
            });
        }
    }

    /// The host's camera chosen (`Command::LiveCamera`): opened at once when a phone runs, else when one starts; `None`
    /// releases it and restores the phone's own scene.
    pub(super) fn live_camera(&mut self, name: Option<String>) {
        if self.services.live.camera == name
            && (name.is_none() || self.services.live.cam.is_some() || self.phone.is_none())
        {
            return;
        }
        self.services.live.camera = name;
        self.services.live.cam = None;
        if self.phone.is_some() {
            self.open_camera();
        }
    }

    /// The host's microphone chosen (`Command::LiveMic`): as the camera.
    pub(super) fn live_mic(&mut self, name: Option<String>) {
        if self.services.live.mic_name == name
            && (name.is_none() || self.services.live.mic.is_some() || self.phone.is_none())
        {
            return;
        }
        self.services.live.mic_name = name;
        self.services.live.mic = None;
        if self.phone.is_some() {
            self.open_mic();
        }
    }

    /// The chosen devices opened for the phone just opened.
    pub(super) fn live_open(&mut self) {
        if self.services.live.camera.is_some() {
            self.open_camera();
        }
        if self.services.live.mic_name.is_some() {
            self.open_mic();
        }
    }

    /// Opens the chosen camera to cover the phone's sensor and gives it to the phone; with none chosen, the phone's own
    /// scene again.
    fn open_camera(&mut self) {
        let Some(name) = self.services.live.camera.clone() else {
            let _ = self.with_phone(|p, host| p.live(Live::Camera(None), host));
            return;
        };
        let sensor = self.phone.as_ref().and_then(|p| p.camera_sensor());
        let Some((w, h)) = sensor else {
            self.notice(Notice::error("This phone has no camera"));
            return;
        };
        match Camera::open(&name, (u32::from(w), u32::from(h))) {
            Ok(cam) => {
                cam.request();
                self.services.live.cam = Some(Cam {
                    cam,
                    wanted: true,
                    requested: true,
                    failed: false,
                });
                let _ = self.with_phone(|p, host| p.live(Live::Camera(Some(name)), host));
            }
            Err(why) => {
                self.notice(Notice::error(format!("The live camera cannot be used: {why}")));
                let _ = self.with_phone(|p, host| p.live(Live::Camera(None), host));
            }
        }
    }

    /// The chosen microphone opened and given the phone; or, with none chosen, the phone's own sound again.
    fn open_mic(&mut self) {
        let Some(name) = self.services.live.mic_name.clone() else {
            let _ = self.with_phone(|p, host| p.live(Live::Mic(None), host));
            return;
        };
        match Microphone::open(Some(&name)) {
            Ok(m) => {
                self.services.live.mic = Some(m);
                self.services.live.mic_failed = false;
                let _ = self.with_phone(|p, host| p.live(Live::Mic(Some(name)), host));
            }
            Err(why) => {
                self.notice(Notice::error(format!("The live microphone cannot be used: {why}")));
                let _ = self.with_phone(|p, host| p.live(Live::Mic(None), host));
            }
        }
    }

    /// Gives the host camera's newest frame to the phone when its camera asked for one (at a slice's top: the device is
    /// asked once per ask, at most 15 frames a second); a device that stopped is reported once.
    pub(super) fn feed_camera(&mut self) {
        let mut said = Vec::new();
        if let Some(m) = self.services.live.mic.as_ref()
            && !self.services.live.mic_failed
            && let Some(why) = m.failed()
        {
            self.services.live.mic_failed = true;
            said.push(format!("The live microphone stopped: {why}"));
        }
        let mut frame = None;
        if let Some(c) = self.services.live.cam.as_mut() {
            if c.wanted && !c.requested {
                c.cam.request();
                c.requested = true;
            }
            if c.wanted
                && let Some(f) = c.cam.take()
            {
                (c.wanted, c.requested) = (false, false);
                frame = Some(f);
            }
            if !c.failed
                && let Some(why) = c.cam.failed()
            {
                c.failed = true;
                said.push(format!("The live camera stopped: {why}"));
            }
        }
        if let Some(f) = frame {
            let _ = self.with_phone(|p, host| {
                p.live(
                    Live::Frame {
                        width: f.width,
                        height: f.height,
                        format: FrameFormat::Rgb888,
                        data: f.rgb,
                    },
                    host,
                );
            });
        }
        for w in said {
            self.notice(Notice::error(w));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_emu_session::live::frame_rgb;

    #[test]
    fn a_host_frame_reaches_the_session_as_the_rgb_its_rgba_gave() {
        // the camera's RGB888 as it comes, and as it was once widened to RGBA for the driver
        let (rgb, rgba) = ([1, 2, 3, 4, 5, 6], [1, 2, 3, 255, 4, 5, 6, 255]);
        assert_eq!(
            frame_rgb(2, 1, FrameFormat::Rgb888, &rgb),
            frame_rgb(2, 1, FrameFormat::Rgba8888, &rgba)
        );
        assert_eq!(frame_rgb(2, 1, FrameFormat::Rgb888, &rgb), Some(rgb.to_vec()));
    }
}
