// SPDX-License-Identifier: MPL-2.0

//! The host's own camera in the native core, where the system asks the person before the app may use it: asked as a
//! phone is to see it and at no other time, opened once the person said yes, left alone once they said no, and closed
//! with the phone and as the app goes out of sight. The cameras are drawn ones and the phone's die is the synthetic test
//! program under an RH-20's identity block: no firmware, and no camera of this computer.

#![cfg(all(feature = "native", not(target_arch = "wasm32")))]
#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "a trial: its files and its clock"
)]

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ngfxe_app_driver::native::devices::{Camera, Devices, Frame};
use ngfxe_app_driver::native::{NativeCore, Options, Outlet, Roots};
use ngfxe_app_proto::protocol::{LiveDevice, PROTOCOL};
use ngfxe_emu_testkit::synthetic;
use ngfxe_testkit::scratch::TempDir;
use serde_json::{Value, json};

const LONG: Duration = Duration::from_secs(120);

/// The identity block of the phone's die: its version, its date, its designator (a phone with a camera).
const IDENTITY: &[u8] = b"V 5.15\n06-10-2005\nRH-20\n(c) Nokia.\0";

/// The bytes of its NOR.
const NOR: usize = 8 << 20;

struct Tap(Mutex<Sender<Value>>);

impl Outlet for Tap {
    fn event(&self, envelope: String) {
        let v: Value = serde_json::from_str(&envelope).expect("an envelope is JSON");
        let _ = self.0.lock().unwrap().send(v["event"].clone());
    }

    fn frame(&self, _message: Vec<u8>) {}
}

/// What the drawn cameras were told, in order.
type Told = Arc<Mutex<Vec<String>>>;

/// A system that asks the person: what they said so far, and their next answer, waited for.
struct Asking {
    told: Told,
    may: Mutex<bool>,
    answer: Mutex<Receiver<bool>>,
}

struct Drawn {
    told: Told,
}

impl Camera for Drawn {
    fn request(&self) {}

    fn take(&self) -> Option<Frame> {
        Some(Frame {
            width: 2,
            height: 1,
            rgb: vec![9; 6],
            seq: 1,
        })
    }

    fn failed(&self) -> Option<String> {
        None
    }
}

impl Drop for Drawn {
    fn drop(&mut self) {
        self.told.lock().unwrap().push("closed".into());
    }
}

impl Devices for Asking {
    fn cameras(&self) -> Result<Vec<String>, String> {
        Ok(vec!["Back camera".into(), "Front camera".into()])
    }

    fn microphones(&self) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }

    fn open(&self, name: &str, want: (u32, u32)) -> Result<Box<dyn Camera>, String> {
        let mut told = self.told.lock().unwrap();
        told.push(format!("{name} for {} x {}", want.0, want.1));
        Ok(Box::new(Drawn {
            told: Arc::clone(&self.told),
        }))
    }

    fn allowed(&self, device: LiveDevice) -> bool {
        assert_eq!(device, LiveDevice::Camera);
        *self.may.lock().unwrap()
    }

    fn ask(&self, _: LiveDevice) -> bool {
        self.told.lock().unwrap().push("asked".into());
        let may = self.answer.lock().unwrap().recv().unwrap();
        *self.may.lock().unwrap() = may;
        may
    }
}

struct App {
    core: NativeCore,
    rx: Receiver<Value>,
    told: Told,
    person: Sender<bool>,
    open: Value,
    _scratch: TempDir,
}

impl App {
    /// A core that lists one phone, its system's cameras not allowed yet.
    fn new(name: &str) -> App {
        let scratch = TempDir::new(name).expect("a scratch directory");
        let roots = Roots::under(&scratch.path().join("data"));
        std::fs::create_dir_all(&roots.config).unwrap();
        let mut die = synthetic::synthetic_image();
        die.resize(die.len().next_multiple_of(4), 0xFF);
        die.extend_from_slice(IDENTITY);
        die.resize(NOR, 0xFF);
        let image = scratch.path().join("final.nor");
        std::fs::write(&image, &die).unwrap();
        let (tx, rx) = channel();
        let (person, answer) = channel();
        let told = Told::default();
        let options = Options {
            devices: Arc::new(Asking {
                told: Arc::clone(&told),
                may: Mutex::new(false),
                answer: Mutex::new(answer),
            }),
            image: Some(image.clone()),
            ..Options::new(roots, false)
        };
        let core = NativeCore::start(options, Arc::new(Tap(Mutex::new(tx)))).unwrap();
        let mut app = App {
            core,
            rx,
            told,
            person,
            open: Value::Null,
            _scratch: scratch,
        };
        app.say(&json!({ "type": "hello", "protocol": PROTOCOL, "macos": false, "store": "auto", "links": "" }));
        let lib = app.next("the library", |e| e["type"] == "library" && e["busy"] == false);
        let key = image.display().to_string();
        let all = lib["options"].as_array().expect("the options");
        let mut options = all.iter().find(|o| o[0] == json!(key)).expect("the image's options")[1].clone();
        options["keep_state"] = json!(false);
        options["sound"] = json!(false);
        app.open = json!({ "type": "open", "key": key, "options": options, "from": "kept", "dsp": "lle" });
        app
    }

    fn say(&self, command: &Value) {
        self.core
            .post(json!({ "protocol": PROTOCOL, "command": command }).to_string());
    }

    fn next(&self, what: &str, pick: impl Fn(&Value) -> bool) -> Value {
        let t = Instant::now();
        loop {
            match self.rx.recv_timeout(LONG.saturating_sub(t.elapsed())) {
                Ok(e) if pick(&e) => return e,
                Ok(e) => assert!(e["state"]["refused"].is_null(), "{what}: {e}"),
                Err(_) => panic!("{what}: nothing within {} s", LONG.as_secs()),
            }
        }
    }

    fn right(&self, right: &str) {
        let e = self.next(right, |e| e["type"] == "live_right");
        assert_eq!((&e["device"], &e["right"]), (&json!("camera"), &json!(right)));
    }

    fn open(&self) {
        self.say(&self.open);
        self.next("the phone runs", |e| e["type"] == "state" && e["state"] == "running");
    }

    /// What the cameras were told since the last look, once there are `n` words.
    fn told(&self, n: usize) -> Vec<String> {
        let t = Instant::now();
        while self.told.lock().unwrap().len() < n {
            assert!(t.elapsed() < LONG, "{:?}", self.told.lock().unwrap());
            std::thread::sleep(Duration::from_millis(5));
        }
        std::mem::take(&mut *self.told.lock().unwrap())
    }

    /// The core has done what it was sent so far.
    fn settled(&self) {
        self.say(&json!({ "type": "devices" }));
        let e = self.next("the devices", |e| e["type"] == "devices");
        assert_eq!(e["cameras"], json!(["Back camera", "Front camera"]));
    }
}

#[test]
fn the_camera_opens_once_the_person_allows_it_and_closes_with_the_phone_and_out_of_sight() {
    let app = App::new("native-live-yes");
    app.open();
    app.settled();
    assert!(
        app.told(0).is_empty(),
        "nobody is asked before the phone is to see a camera"
    );
    app.say(&json!({ "type": "live_camera", "name": "Back camera" }));
    app.right("asked");
    // named once more while the question stands: it is not asked twice, and the page hears that it stands
    app.say(&json!({ "type": "live_camera", "name": "Back camera" }));
    app.right("asked");
    app.settled();
    assert_eq!(app.told(1), ["asked"]);
    app.person.send(true).unwrap();
    app.right("given");
    assert_eq!(app.told(1), ["Back camera for 352 x 288"]);
    // out of sight it is closed; back in sight the phone sees again, with no question
    assert!(app.core.leave(LONG));
    assert_eq!(app.told(1), ["closed"]);
    app.core.back();
    assert_eq!(app.told(1), ["Back camera for 352 x 288"]);
    app.say(&json!({ "type": "live_camera", "name": null }));
    assert_eq!(app.told(1), ["closed"]);
    app.say(&json!({ "type": "live_camera", "name": "Front camera" }));
    assert_eq!(app.told(1), ["Front camera for 352 x 288"]);
    app.say(&json!({ "type": "phone", "cmd": "close" }));
    assert_eq!(app.told(1), ["closed"]);
    app.core.stop();
}

#[test]
fn a_no_leaves_the_phone_its_own_and_is_not_asked_again_by_itself() {
    let app = App::new("native-live-no");
    app.open();
    app.say(&json!({ "type": "live_camera", "name": "Back camera" }));
    app.right("asked");
    app.person.send(false).unwrap();
    app.right("refused");
    assert_eq!(app.told(1), ["asked"]);
    // the phone runs on, and coming back into sight asks nobody
    assert!(app.core.leave(LONG));
    app.core.back();
    app.settled();
    assert!(app.told(0).is_empty());
    // named again, it asks again
    app.say(&json!({ "type": "live_camera", "name": "Back camera" }));
    app.right("asked");
    // an answer that comes as the phone no longer wants it opens nothing
    app.say(&json!({ "type": "live_camera", "name": null }));
    app.person.send(true).unwrap();
    app.right("given");
    app.settled();
    assert_eq!(app.told(1), ["asked"]);
    app.core.stop();
}
