// SPDX-License-Identifier: MPL-2.0

//! The device's cameras for the core, and Android's word on the app's use of them and of the microphone. The shell has
//! Android's side of it ([`Sensors`]): it opens a camera and hands over its pictures as the camera gives them, lying as
//! the camera lies in the device. Here they are set upright and made no larger than the phone's own camera needs.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ngfxe_app_driver::native::devices::pixels::{Layout, factor, to_rgb, turned};
use ngfxe_app_driver::native::devices::{Camera, Devices, Frame, LiveDevice};
use ngfxe_app_driver::native::mic;

/// The shell's side of the cameras and of the app's rights, called from the core's threads.
pub trait Sensors: Send + Sync + 'static {
    /// The cameras by name, the one on the back first.
    ///
    /// # Errors
    /// Why there is no list, in the person's words.
    fn cameras(&self) -> Result<Vec<String>, String>;
    /// Opens the camera of that name as `id`, its pictures no smaller than `want` where it has such. It answers later:
    /// with [`Cameras::picture`], or with [`Cameras::failed`].
    fn open(&self, id: i32, name: &str, want: (u32, u32));
    /// The next picture of camera `id` is wanted: one, and no more until this is called again.
    fn want(&self, id: i32);
    /// Camera `id` is done with.
    fn close(&self, id: i32);
    /// Whether the person has allowed the app this device.
    fn allowed(&self, device: LiveDevice) -> bool;
    /// Has Android ask the person for it, and waits for their answer.
    fn ask(&self, device: LiveDevice) -> bool;
}

/// A picture as Android's cameras give it.
#[derive(Clone, Copy, Debug)]
pub struct Yuv<'a> {
    /// Its size.
    pub width: u32,
    /// Its height.
    pub height: u32,
    /// How many quarter turns clockwise set it upright.
    pub quarters: u32,
    /// Its planes, Y then U then V, the two at half size ([`Layout::J420`]).
    pub planes: &'a [u8],
}

impl Yuv<'_> {
    /// Upright and in RGB, shrunk by a whole factor while it still covers `want`; none where the planes are cut short.
    fn upright(&self, want: (u32, u32)) -> Option<Frame> {
        let size = |n: u32| usize::try_from(n).ok();
        let (w, h) = (size(self.width)?, size(self.height)?);
        let (across, down) = (size(want.0)?, size(want.1)?);
        let lying = if !self.quarters.is_multiple_of(2) {
            (down, across)
        } else {
            (across, down)
        };
        let (w, h, rgb) = to_rgb(Layout::J420, self.planes, w, h, factor(w, h, lying))?;
        let (w, h, rgb) = turned(rgb, w, h, self.quarters)?;
        Some(Frame {
            width: u32::try_from(w).ok()?,
            height: u32::try_from(h).ok()?,
            rgb,
            seq: 0,
        })
    }
}

/// What a camera gave that nobody took yet.
#[derive(Default)]
struct Given {
    want: (u32, u32),
    frame: Option<Frame>,
    count: u64,
    failed: Option<String>,
}

#[derive(Default)]
struct Opened {
    last: i32,
    open: BTreeMap<i32, Given>,
}

/// The process's cameras: each open one by its number.
pub struct Cameras {
    sensors: Arc<dyn Sensors>,
    opened: Arc<Mutex<Opened>>,
}

fn held(m: &Mutex<Opened>) -> MutexGuard<'_, Opened> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Cameras {
    /// None open.
    #[must_use]
    pub fn new(sensors: Arc<dyn Sensors>) -> Cameras {
        Cameras {
            sensors,
            opened: Arc::default(),
        }
    }

    /// A picture of camera `id`; one of a camera closed meanwhile is dropped.
    pub fn picture(&self, id: i32, picture: &Yuv<'_>) {
        let Some(want) = held(&self.opened).open.get(&id).map(|g| g.want) else {
            return;
        };
        let frame = picture.upright(want);
        if let Some(g) = held(&self.opened).open.get_mut(&id) {
            g.count += 1;
            g.frame = frame.map(|f| Frame { seq: g.count, ..f });
        }
    }

    /// Camera `id` does not open, or stopped: why, in the person's words.
    pub fn failed(&self, id: i32, why: &str) {
        if let Some(g) = held(&self.opened).open.get_mut(&id) {
            g.failed.get_or_insert_with(|| why.to_owned());
        }
    }
}

impl Devices for Cameras {
    fn cameras(&self) -> Result<Vec<String>, String> {
        self.sensors.cameras()
    }

    /// The one Android chooses: what is plugged in or worn, else the device's own.
    fn microphones(&self) -> Result<Vec<String>, String> {
        Ok(vec![mic::DEFAULT.to_owned()])
    }

    fn open(&self, name: &str, want: (u32, u32)) -> Result<Box<dyn Camera>, String> {
        let id = {
            let mut o = held(&self.opened);
            o.last = o.last.wrapping_add(1);
            let id = o.last;
            o.open.insert(
                id,
                Given {
                    want,
                    ..Given::default()
                },
            );
            id
        };
        self.sensors.open(id, name, want);
        Ok(Box::new(Open {
            id,
            sensors: Arc::clone(&self.sensors),
            opened: Arc::clone(&self.opened),
        }))
    }

    fn allowed(&self, device: LiveDevice) -> bool {
        self.sensors.allowed(device)
    }

    fn ask(&self, device: LiveDevice) -> bool {
        self.sensors.ask(device)
    }
}

/// A camera open.
struct Open {
    id: i32,
    sensors: Arc<dyn Sensors>,
    opened: Arc<Mutex<Opened>>,
}

impl Camera for Open {
    fn request(&self) {
        self.sensors.want(self.id);
    }

    fn take(&self) -> Option<Frame> {
        held(&self.opened).open.get_mut(&self.id)?.frame.take()
    }

    fn failed(&self) -> Option<String> {
        held(&self.opened).open.get(&self.id)?.failed.clone()
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        held(&self.opened).open.remove(&self.id);
        self.sensors.close(self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Script(Mutex<Vec<String>>);

    impl Script {
        fn tell(&self, what: String) {
            self.0.lock().unwrap().push(what);
        }
    }

    impl Sensors for Script {
        fn cameras(&self) -> Result<Vec<String>, String> {
            Ok(vec!["Back camera".into()])
        }
        fn open(&self, id: i32, name: &str, want: (u32, u32)) {
            self.tell(format!("open {id} {name} {} x {}", want.0, want.1));
        }
        fn want(&self, id: i32) {
            self.tell(format!("want {id}"));
        }
        fn close(&self, id: i32) {
            self.tell(format!("close {id}"));
        }
        fn allowed(&self, _: LiveDevice) -> bool {
            true
        }
        fn ask(&self, _: LiveDevice) -> bool {
            true
        }
    }

    /// A picture whose left half is black and whose right half is white.
    fn halves(width: u32, height: u32) -> Vec<u8> {
        let row = (0..width).map(|x| if x < width / 2 { 0 } else { 255 });
        let mut planes: Vec<u8> = (0..height).flat_map(|_| row.clone()).collect();
        planes.resize(planes.len() + (width * height / 2) as usize, 128);
        planes
    }

    #[test]
    fn a_picture_comes_upright_and_no_larger_than_the_phones_camera_needs() {
        let planes = halves(1280, 720);
        let of = |quarters, want| {
            let p = Yuv {
                width: 1280,
                height: 720,
                quarters,
                planes: &planes,
            };
            p.upright(want).unwrap()
        };
        let lying = of(0, (352, 288));
        assert_eq!((lying.width, lying.height), (640, 360));
        assert_eq!((lying.rgb[0], lying.rgb[639 * 3]), (0, 255), "black on the left");
        // the device held upright: its camera lies on its side, and 720 pixels are across
        let upright = of(1, (352, 288));
        assert_eq!((upright.width, upright.height), (360, 640));
        let last = upright.rgb.len() - 3;
        assert_eq!((upright.rgb[0], upright.rgb[last]), (0, 255), "black at the top");
        assert_eq!(of(1, (640, 480)).width, 720, "never smaller than the phone's camera");
        let cut = Yuv {
            width: 1280,
            height: 720,
            quarters: 0,
            planes: &planes[1..],
        };
        assert!(cut.upright((352, 288)).is_none());
    }

    #[test]
    fn a_camera_gives_each_picture_once_and_nothing_once_it_is_closed() {
        let script = Arc::new(Script::default());
        let c = Cameras::new(Arc::clone(&script) as Arc<dyn Sensors>);
        let planes = halves(4, 2);
        let picture = Yuv {
            width: 4,
            height: 2,
            quarters: 0,
            planes: &planes,
        };
        let one = c.open("Back camera", (352, 288)).unwrap();
        one.request();
        assert!(one.take().is_none());
        c.picture(7, &picture);
        assert!(one.take().is_none(), "another camera's");
        c.picture(1, &picture);
        c.picture(1, &picture);
        assert_eq!(one.take().unwrap().seq, 2, "the newest");
        assert!(one.take().is_none());
        c.failed(1, "Another app has the camera");
        c.failed(1, "It was closed");
        assert_eq!(one.failed().as_deref(), Some("Another app has the camera"));
        drop(one);
        c.picture(1, &picture);
        assert!(held(&c.opened).open.is_empty());
        let told = script.0.lock().unwrap().join(", ");
        assert_eq!(told, "open 1 Back camera 352 x 288, want 1, close 1");
    }
}
