// SPDX-License-Identifier: MPL-2.0

//! The app's class `com.ngfxe.Core`: the methods of this library Java calls, and those of the class the core's threads
//! call. Nothing else crosses: text, bytes, numbers and the page's number.

#![allow(
    clippy::large_stack_frames,
    reason = "`bind_java_type` looks all of the class's methods up in one closure, once, as the library is loaded"
)]

use std::io::{PipeReader, PipeWriter};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use jni::errors::Result;
use jni::objects::{JByteArray, JClass, JObject, JString};
use jni::refs::LoaderContext;
use jni::strings::JNIString;
use jni::sys::{jboolean, jint, jlong};
use jni::vm::{AttachConfig, JavaVM};
use jni::{DEFAULT_LOCAL_FRAME_CAPACITY, Env, bind_java_type};

use ngfxe_app_driver::native::devices::LiveDevice;
use ngfxe_app_driver::native::files_helper::serve_bound;

use crate::{Program, Sensors, Shell, Start, Yuv};

bind_java_type! {
    Core => com.ngfxe.Core,
    methods {
        static fn on_event(page: jint, envelope: JString),
        static fn on_bytes(page: jint, message: jbyte[]),
        static fn on_picture(page: jint),
        static fn on_ask(id: jint, what: JString, name: JString),
        static fn on_written(path: JString) -> JString,
        static fn on_page_file(path: JString) -> jbyte[],
        static fn on_update(status: JString),
        static fn on_browse(url: JString) -> jboolean,
        static fn on_cameras() -> JString,
        static fn on_camera(camera: jint, name: JString, width: jint, height: jint),
        static fn on_camera_want(camera: jint),
        static fn on_camera_close(camera: jint),
        static fn on_allowed(device: JString) -> jboolean,
        static fn on_ask_right(device: JString) -> jboolean,
        static fn on_help(number: jint, asks: jint, answers: jint),
        static fn on_help_over(number: jint),
        static fn on_dropped(path: JString),
        static fn on_making(image: JString, stage: JString, done: jint, of: jint),
        static fn on_made(image: JString, how: JString),
        static fn on_open(folder: JString),
        static fn on_shot(name: JString, png: jbyte[]) -> JString,
    },
    native_methods {
        /// Once, before all else, with the app's own context: the sound finds the device through it.
        static extern fn init(context: android.content.Context),
        /// The certificates servers are trusted by, packed ([`Program::trust`]), or null and why there are none.
        static extern fn trust(certificates: jbyte[], why: JString),
        /// A core for `page`: null, or why it did not start. `image` may be empty.
        static extern fn start(page: jint, files: JString, sounds: JString, image: JString, sound: jboolean) -> JString,
        static extern fn post(page: jint, envelope: JString),
        static extern fn picture(page: jint) -> jbyte[],
        static extern fn drawn(page: jint, late: jboolean) -> jbyte[],
        static extern fn answered(id: jint, paths: JString),
        static extern fn updates(ask: JString) -> JString,
        static extern fn sounding() -> jboolean,
        static extern fn hush(on: jboolean),
        static extern fn leave(limit_ms: jint) -> jboolean,
        static extern fn back(),
        static extern fn stop(),
        static extern fn camera_picture(camera: jint, width: jint, height: jint, quarters: jint, planes: jbyte[]),
        static extern fn camera_failed(camera: jint, why: JString),
        /// The whole work of a files helper's process, over the two pipes' ends that are its own now.
        static extern fn serve(asks: jint, answers: jint),
        /// How far `Core.onWritten` is with a path: files there, their bytes. Whether it goes on.
        static extern fn given(path: JString, files: jint, bytes: jlong) -> jboolean,
        static extern fn cancel_making(),
        static extern fn shared(paths: JString),
    },
}

/// What an answer in words starts with where it was done, and what came of it follows (`Core.onWritten`: the file's place;
/// `Core.updates`: how they stand; `Core.onCameras`: their names); and where it was not, and why follows.
const DONE: char = '+';
const WHY: char = '-';

/// The process's program, from its first core on.
static PROGRAM: OnceLock<Program> = OnceLock::new();

/// The class, as the core's threads reach it.
#[derive(Clone)]
struct JavaShell(JavaVM);

impl JavaShell {
    /// Calls the class on this thread, which stays attached until it ends, under its own name: without one Java gives it
    /// a number, and so do Android's reports. A failure is Java's own to report: what the core says is never waited for.
    fn call<T>(&self, f: impl FnOnce(&mut Env<'_>) -> Result<T>) -> Result<T> {
        let name = JNIString::from(std::thread::current().name().unwrap_or("ngfxe"));
        self.0.attach_current_thread_with_config(
            || AttachConfig::new().thread_name(&name),
            Some(DEFAULT_LOCAL_FRAME_CAPACITY),
            f,
        )
    }
}

impl Shell for JavaShell {
    fn event(&self, page: i32, envelope: &str) {
        let _ = self.call(|env| {
            let text = JString::from_str(env, envelope)?;
            Core::on_event(env, page, &text)
        });
    }

    fn bytes(&self, page: i32, message: &[u8]) {
        let _ = self.call(|env| {
            let bytes = env.byte_array_from_slice(message)?;
            Core::on_bytes(env, page, &bytes)
        });
    }

    fn picture(&self, page: i32) {
        let _ = self.call(|env| Core::on_picture(env, page));
    }

    fn ask(&self, id: i32, what: &str, name: &str) {
        let asked = self.call(|env| {
            let (what, name) = (JString::from_str(env, what)?, JString::from_str(env, name)?);
            Core::on_ask(env, id, &what, &name)
        });
        // a question that never got there is given up, or the core would wait for ever
        if let (Err(_), Some(p)) = (asked, PROGRAM.get()) {
            p.answered(id, "");
        }
    }

    fn written(&self, path: &Path) -> std::result::Result<String, String> {
        let said = self.call(|env| {
            let path = JString::from_str(env, path.display().to_string())?;
            Core::on_written(env, &path)?.try_to_string(env)
        });
        answer(&said.map_err(|e| e.to_string())?)
    }

    fn page_file(&self, path: &str) -> Option<Vec<u8>> {
        let bytes = self.call(|env| {
            let path = JString::from_str(env, path)?;
            let bytes = Core::on_page_file(env, &path)?;
            if bytes.is_null() {
                return Ok(None);
            }
            env.convert_byte_array(&bytes).map(Some)
        });
        bytes.ok().flatten()
    }

    fn update(&self, status: &str) {
        let _ = self.call(|env| {
            let status = JString::from_str(env, status)?;
            Core::on_update(env, &status)
        });
    }

    fn browse(&self, url: &str) -> std::result::Result<(), String> {
        let opened = self.call(|env| {
            let url = JString::from_str(env, url)?;
            Core::on_browse(env, &url)
        });
        match opened {
            Ok(true) => Ok(()),
            _ => Err("No browser opened on this device".to_owned()),
        }
    }

    fn help(&self, number: i32, asks: PipeReader, answers: PipeWriter) -> std::result::Result<(), String> {
        let (asks, answers) = (fd(asks)?, fd(answers)?);
        self.call(|env| Core::on_help(env, number, asks, answers))
            .map_err(|e| e.to_string())
    }

    fn help_over(&self, number: i32) {
        let _ = self.call(|env| Core::on_help_over(env, number));
    }

    fn dropped(&self, path: &Path) {
        let _ = self.call(|env| {
            let path = JString::from_str(env, path.display().to_string())?;
            Core::on_dropped(env, &path)
        });
    }

    fn making(&self, image: &str, stage: &str, done: i32, of: i32) {
        let _ = self.call(|env| {
            let (image, stage) = (JString::from_str(env, image)?, JString::from_str(env, stage)?);
            Core::on_making(env, &image, &stage, done, of)
        });
    }

    fn made(&self, image: &str, how: Option<std::result::Result<(), &str>>) {
        let how = match how {
            Some(Ok(())) => DONE.to_string(),
            Some(Err(why)) => format!("{WHY}{why}"),
            None => String::new(),
        };
        let _ = self.call(|env| {
            let (image, how) = (JString::from_str(env, image)?, JString::from_str(env, how)?);
            Core::on_made(env, &image, &how)
        });
    }

    fn open(&self, folder: &Path) {
        let _ = self.call(|env| {
            let folder = JString::from_str(env, folder.display().to_string())?;
            Core::on_open(env, &folder)
        });
    }

    fn shot(&self, name: &str, png: &[u8]) -> std::result::Result<String, String> {
        let said = self.call(|env| {
            let (name, png) = (JString::from_str(env, name)?, env.byte_array_from_slice(png)?);
            Core::on_shot(env, &name, &png)?.try_to_string(env)
        });
        answer(&said.map_err(|e| e.to_string())?)
    }
}

/// A pipe's end for Java, whose it is then.
#[cfg(unix)]
#[allow(clippy::unnecessary_wraps, reason = "another system has none to give")]
fn fd(end: impl std::os::fd::IntoRawFd) -> std::result::Result<jint, String> {
    Ok(end.into_raw_fd())
}

#[cfg(not(unix))]
fn fd<T>(_: T) -> std::result::Result<jint, String> {
    Err("No process for a files helper here".to_owned())
}

/// Serves over the ends of two pipes that are this process's ([`serve_bound`]).
#[cfg(unix)]
#[allow(unsafe_code, reason = "what Java gives of a pipe is its number")]
fn serve_over(asks: jint, answers: jint) {
    use std::os::fd::FromRawFd as _;
    // SAFETY: `Core.serve`'s caller has detached both ends from what owned them, for this call: they are open, and nothing
    // else closes them.
    let (asks, answers) = unsafe { (PipeReader::from_raw_fd(asks), PipeWriter::from_raw_fd(answers)) };
    serve_bound(asks, answers);
}

#[cfg(not(unix))]
fn serve_over(_: jint, _: jint) {
    let _: fn(PipeReader, PipeWriter) = serve_bound;
}

/// What came of it, or why not, from an answer of the class's in words.
fn answer(said: &str) -> std::result::Result<String, String> {
    said.strip_prefix(DONE)
        .map(str::to_owned)
        .ok_or_else(|| said.strip_prefix(WHY).unwrap_or(said).to_owned())
}

/// A device as the class names it.
const fn word(device: LiveDevice) -> &'static str {
    match device {
        LiveDevice::Camera => "camera",
        LiveDevice::Mic => "microphone",
    }
}

impl Sensors for JavaShell {
    fn cameras(&self) -> std::result::Result<Vec<String>, String> {
        let said = self.call(|env| Core::on_cameras(env)?.try_to_string(env));
        answer(&said.map_err(|e| e.to_string())?).map(|names| names.lines().map(str::to_owned).collect())
    }

    fn open(&self, id: i32, name: &str, want: (u32, u32)) {
        let size = |n: u32| jint::try_from(n).unwrap_or(jint::MAX);
        let _ = self.call(|env| {
            let name = JString::from_str(env, name)?;
            Core::on_camera(env, id, &name, size(want.0), size(want.1))
        });
    }

    fn want(&self, id: i32) {
        let _ = self.call(|env| Core::on_camera_want(env, id));
    }

    fn close(&self, id: i32) {
        let _ = self.call(|env| Core::on_camera_close(env, id));
    }

    fn allowed(&self, device: LiveDevice) -> bool {
        let may = self.call(|env| {
            let device = JString::from_str(env, word(device))?;
            Core::on_allowed(env, &device)
        });
        may.unwrap_or(false)
    }

    fn ask(&self, device: LiveDevice) -> bool {
        let may = self.call(|env| {
            let device = JString::from_str(env, word(device))?;
            Core::on_ask_right(env, &device)
        });
        may.unwrap_or(false)
    }
}

fn path(env: &Env<'_>, s: &JString<'_>) -> Result<PathBuf> {
    s.try_to_string(env).map(PathBuf::from)
}

/// Bytes for Java, or null.
fn given<'local>(env: &mut Env<'local>, bytes: Option<Vec<u8>>) -> Result<JByteArray<'local>> {
    match bytes {
        Some(b) => env.byte_array_from_slice(&b),
        None => Ok(JByteArray::null()),
    }
}

impl CoreNativeInterface for CoreAPI {
    type Error = jni::errors::Error;

    fn init<'local>(env: &mut Env<'local>, _: JClass<'local>, context: JObject<'local>) -> Result<()> {
        // found here, on a thread of the app's: a thread of the core's would look among the system's classes
        CoreAPI::get(env, &LoaderContext::FromObject(&context))?;
        context_kept(env, &context)?;
        let vm = env.get_java_vm()?;
        PROGRAM.get_or_init(|| {
            let shell = JavaShell(vm);
            Program::new(Arc::new(shell.clone()), Arc::new(shell))
        });
        Ok(())
    }

    fn trust<'local>(
        env: &mut Env<'local>,
        _: JClass<'local>,
        certificates: JByteArray<'local>,
        why: JString<'local>,
    ) -> Result<()> {
        let given = if certificates.is_null() {
            Err(why.try_to_string(env)?)
        } else {
            Ok(env.convert_byte_array(&certificates)?)
        };
        if let Some(p) = PROGRAM.get() {
            p.trust(given.as_deref().map_err(String::as_str));
        }
        Ok(())
    }

    fn start<'local>(
        env: &mut Env<'local>,
        _: JClass<'local>,
        page: jint,
        files: JString<'local>,
        sounds: JString<'local>,
        image: JString<'local>,
        sound: jboolean,
    ) -> Result<JString<'local>> {
        let image = path(env, &image)?;
        let start = Start {
            files: path(env, &files)?,
            sounds: path(env, &sounds)?,
            image: (!image.as_os_str().is_empty()).then_some(image),
            sound,
        };
        let started = match PROGRAM.get() {
            Some(p) => p.start(page, &start),
            None => Err("the library was not set up".to_owned()),
        };
        match started {
            Ok(()) => Ok(JString::null()),
            Err(why) => JString::from_str(env, why),
        }
    }

    fn post<'local>(env: &mut Env<'local>, _: JClass<'local>, page: jint, envelope: JString<'local>) -> Result<()> {
        let envelope = envelope.try_to_string(env)?;
        if let Some(p) = PROGRAM.get() {
            p.post(page, envelope);
        }
        Ok(())
    }

    fn picture<'local>(env: &mut Env<'local>, _: JClass<'local>, page: jint) -> Result<JByteArray<'local>> {
        given(env, PROGRAM.get().and_then(|p| p.picture(page)))
    }

    fn drawn<'local>(
        env: &mut Env<'local>,
        _: JClass<'local>,
        page: jint,
        late: jboolean,
    ) -> Result<JByteArray<'local>> {
        given(env, PROGRAM.get().and_then(|p| p.drawn(page, late)))
    }

    fn answered<'local>(env: &mut Env<'local>, _: JClass<'local>, id: jint, paths: JString<'local>) -> Result<()> {
        let paths = paths.try_to_string(env)?;
        if let Some(p) = PROGRAM.get() {
            p.answered(id, &paths);
        }
        Ok(())
    }

    fn updates<'local>(env: &mut Env<'local>, _: JClass<'local>, ask: JString<'local>) -> Result<JString<'local>> {
        let ask = ask.try_to_string(env)?;
        let said = PROGRAM.get().map_or_else(|| Ok("null".to_owned()), |p| p.updates(&ask));
        let (mark, words) = match said {
            Ok(status) => (DONE, status),
            Err(why) => (WHY, why),
        };
        JString::from_str(env, format!("{mark}{words}"))
    }

    fn sounding<'local>(_: &mut Env<'local>, _: JClass<'local>) -> Result<jboolean> {
        Ok(PROGRAM.get().is_some_and(Program::sounding))
    }

    fn hush<'local>(_: &mut Env<'local>, _: JClass<'local>, on: jboolean) -> Result<()> {
        if let Some(p) = PROGRAM.get() {
            p.hush(on);
        }
        Ok(())
    }

    fn leave<'local>(_: &mut Env<'local>, _: JClass<'local>, limit_ms: jint) -> Result<jboolean> {
        let limit = Duration::from_millis(u64::try_from(limit_ms).unwrap_or(0));
        Ok(PROGRAM.get().is_none_or(|p| p.leave(limit)))
    }

    fn back<'local>(_: &mut Env<'local>, _: JClass<'local>) -> Result<()> {
        if let Some(p) = PROGRAM.get() {
            p.back();
        }
        Ok(())
    }

    fn stop<'local>(_: &mut Env<'local>, _: JClass<'local>) -> Result<()> {
        if let Some(p) = PROGRAM.get() {
            p.stop();
        }
        Ok(())
    }

    fn camera_picture<'local>(
        env: &mut Env<'local>,
        _: JClass<'local>,
        camera: jint,
        width: jint,
        height: jint,
        quarters: jint,
        planes: JByteArray<'local>,
    ) -> Result<()> {
        let planes = env.convert_byte_array(&planes)?;
        let size = |n: jint| u32::try_from(n).unwrap_or(0);
        if let Some(p) = PROGRAM.get() {
            let picture = Yuv {
                width: size(width),
                height: size(height),
                quarters: size(quarters),
                planes: &planes,
            };
            p.camera_picture(camera, &picture);
        }
        Ok(())
    }

    fn camera_failed<'local>(
        env: &mut Env<'local>,
        _: JClass<'local>,
        camera: jint,
        why: JString<'local>,
    ) -> Result<()> {
        let why = why.try_to_string(env)?;
        if let Some(p) = PROGRAM.get() {
            p.camera_failed(camera, &why);
        }
        Ok(())
    }

    fn serve<'local>(_: &mut Env<'local>, _: JClass<'local>, asks: jint, answers: jint) -> Result<()> {
        serve_over(asks, answers);
        Ok(())
    }

    fn given<'local>(
        env: &mut Env<'local>,
        _: JClass<'local>,
        at: JString<'local>,
        files: jint,
        bytes: jlong,
    ) -> Result<jboolean> {
        let at = path(env, &at)?;
        let (files, bytes) = (u32::try_from(files).unwrap_or(0), u64::try_from(bytes).unwrap_or(0));
        Ok(PROGRAM.get().is_none_or(|p| p.given(&at, files, bytes)))
    }

    fn cancel_making<'local>(_: &mut Env<'local>, _: JClass<'local>) -> Result<()> {
        if let Some(p) = PROGRAM.get() {
            p.cancel_making();
        }
        Ok(())
    }

    fn shared<'local>(env: &mut Env<'local>, _: JClass<'local>, paths: JString<'local>) -> Result<()> {
        let paths = paths.try_to_string(env)?;
        if let Some(p) = PROGRAM.get() {
            p.shared(&paths);
        }
        Ok(())
    }
}

/// The app's context kept where the sound looks for it, for the life of the process.
#[cfg(target_os = "android")]
#[allow(unsafe_code, reason = "what cpal reads the context from takes raw pointers")]
fn context_kept(env: &Env<'_>, context: &JObject<'_>) -> Result<()> {
    static ONCE: std::sync::Once = std::sync::Once::new();
    let vm = env.get_java_vm()?;
    let context = env.new_global_ref(context)?;
    ONCE.call_once(|| {
        // SAFETY: the process's own machine, and a global reference that is never let go (nothing owns it any more); set
        // once, before any thread reads it.
        unsafe { ndk_context::initialize_android_context(vm.get_raw().cast(), context.into_raw().cast()) };
    });
    Ok(())
}

#[cfg(not(target_os = "android"))]
#[allow(clippy::unnecessary_wraps, reason = "Android's keeps a reference, which can fail")]
fn context_kept(_: &Env<'_>, _: &JObject<'_>) -> Result<()> {
    Ok(())
}
