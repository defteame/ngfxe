// SPDX-License-Identifier: MPL-2.0

//! The camera on Windows, through DirectShow (why not Media Foundation: the `capture` module's docs).
//!
//! Each device runs in its own graph on its own thread (the COM objects stay in that thread's apartment): the source
//! filter, the Sample Grabber (`qedit.dll`, in buffered mode) taking the source's own format, and the Null Renderer.
//! No converter is let in: measured, OBS Virtual Camera delivers nothing through the colour converter DirectShow
//! inserts for RGB24 or through its YUY2 pin, and delivers its NV12 at once. The format is chosen from the device's
//! capabilities: the smallest that covers what was asked, uncompressed (NV12, I420, YUY2, RGB24, RGB32). A frame is
//! taken on request, at most 15 a second, converted to RGB888 and shrunk by a whole factor ([`super::pixels`]).
//!
//! One of the crate's two `unsafe` modules (repo-policy.toml `[unsafe]`; the other is `placement/os.rs`): COM calls,
//! and the media types the device allocates, read through their raw pointers and freed as COM says. The thread's
//! start and the camera's handle make no COM call ([`super::handle`]).

#![allow(unsafe_code)] // repo-policy.toml [unsafe]: DirectShow's COM interfaces and the media types they allocate

use core::ffi::c_void;
use std::sync::PoisonError;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use windows::Win32::Media::DirectShow::{
    IAMStreamConfig, IBaseFilter, ICaptureGraphBuilder2, ICreateDevEnum, IGraphBuilder, IMediaControl,
};
use windows::Win32::Media::MediaFoundation::{
    AM_MEDIA_TYPE, CLSID_CaptureGraphBuilder2, CLSID_FilterGraph, CLSID_SystemDeviceEnum, FORMAT_VideoInfo,
    MEDIASUBTYPE_I420, MEDIASUBTYPE_IYUV, MEDIASUBTYPE_NV12, MEDIASUBTYPE_RGB24, MEDIASUBTYPE_RGB32, MEDIASUBTYPE_YUY2,
    MEDIATYPE_Video, PIN_CATEGORY_CAPTURE, VIDEOINFOHEADER,
};
use windows::Win32::System::Com::StructuredStorage::IPropertyBag;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
    IEnumMoniker, IMoniker,
};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{BOOL, GUID, Interface, w};

use super::handle::{STEP_BOUND, Shared, Start};
use super::pixels::{Layout, factor, to_rgb};
use super::{CameraInfo, Frame};

/// The video input category (`uuids.h`).
const CLSID_VIDEO_INPUT_DEVICE_CATEGORY: GUID = GUID::from_u128(0x860B_B310_5D01_11D0_BD3B_00A0_C911_CE86);
/// The Sample Grabber (`qedit.dll`).
const CLSID_SAMPLE_GRABBER: GUID = GUID::from_u128(0xC1F4_00A0_3F08_11D3_9F0B_0060_0803_9E37);
/// The Null Renderer (`qedit.dll`).
const CLSID_NULL_RENDERER: GUID = GUID::from_u128(0xC1F4_00A4_3F08_11D3_9F0B_0060_0803_9E37);
/// The fewest milliseconds between two frames taken: 15 a second, the phone's sensor's rate.
const FRAME_MS: u64 = 66;
/// How long connecting the graph may take: the start's one heavy step, work on this thread (OBS Virtual Camera: about
/// 0.45 s of its CPU time, kernel and user, nearly all of the start), so it slows with the host's load (a whole start
/// over 10 s seen on a fully loaded host).
const CONNECT_BOUND: Duration = Duration::from_secs(60);

/// The Sample Grabber's interface (`qedit.h`, which the Windows SDK no longer ships; its vtable is COM's, its names
/// the SDK's).
#[allow(non_snake_case)]
mod qedit {
    use core::ffi::c_void;

    use windows::Win32::Media::MediaFoundation::AM_MEDIA_TYPE;
    use windows::core::{BOOL, HRESULT, IUnknown, IUnknown_Vtbl};

    #[windows_core::interface("6B652FFF-11FE-4fce-92AD-0266B5D7C78F")]
    pub unsafe trait ISampleGrabber: IUnknown {
        pub fn SetOneShot(&self, one_shot: BOOL) -> HRESULT;
        pub fn SetMediaType(&self, mt: *const AM_MEDIA_TYPE) -> HRESULT;
        pub fn GetConnectedMediaType(&self, mt: *mut AM_MEDIA_TYPE) -> HRESULT;
        pub fn SetBufferSamples(&self, buffer: BOOL) -> HRESULT;
        pub fn GetCurrentBuffer(&self, size: *mut i32, buffer: *mut i32) -> HRESULT;
        pub fn GetCurrentSample(&self, sample: *mut *mut c_void) -> HRESULT;
        pub fn SetCallback(&self, callback: *mut c_void, which: i32) -> HRESULT;
    }
}
use qedit::ISampleGrabber;

/// COM for this thread, undone when dropped if it was done: a thread already in another apartment refuses it
/// (`RPC_E_CHANGED_MODE`), and that thread's own initialisation is not the guard's to undo.
struct Com(bool);

impl Com {
    fn init() -> Com {
        // SAFETY: initialising COM for the calling thread; S_OK and S_FALSE (already initialised) each count once, to
        // be balanced by the CoUninitialize in Drop, and a refusal counts nothing.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Com(hr.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: balances this thread's CoInitializeEx above, which succeeded; every COM object of the thread is
            // dropped before (the guard is declared first, so it drops last).
            unsafe { CoUninitialize() };
        }
    }
}

/// A HRESULT as text.
fn hr_text(e: &windows::core::Error) -> String {
    format!("{} (HRESULT 0x{:08X})", e.message().trim(), e.code().0)
}

/// The devices, by their friendly names, with their monikers (in DirectShow's order).
fn devices() -> Result<Vec<(String, IMoniker)>, String> {
    // SAFETY: plain COM calls on interfaces this function owns; the out-parameters are locals of the right type.
    unsafe {
        let dev: ICreateDevEnum = CoCreateInstance(&CLSID_SystemDeviceEnum, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("DirectShow's device enumerator: {}", hr_text(&e)))?;
        let mut em: Option<IEnumMoniker> = None;
        dev.CreateClassEnumerator(&CLSID_VIDEO_INPUT_DEVICE_CATEGORY, &mut em, 0)
            .map_err(|e| format!("DirectShow's video devices: {}", hr_text(&e)))?;
        // S_FALSE and no enumerator: the category is empty
        let Some(em) = em else { return Ok(Vec::new()) };
        let mut out = Vec::new();
        loop {
            let mut m: [Option<IMoniker>; 1] = [None];
            let mut n = 0u32;
            if em.Next(&mut m, Some(&raw mut n)).is_err() || n == 0 {
                break;
            }
            let Some(m) = m[0].take() else { break };
            let name = m
                .BindToStorage(None, None)
                .ok()
                .and_then(|bag: IPropertyBag| {
                    let mut v = VARIANT::default();
                    bag.Read(w!("FriendlyName"), &raw mut v, None)
                        .ok()
                        .map(|()| v.to_string())
                })
                .unwrap_or_else(|| "an unnamed camera".to_owned());
            out.push((name, m));
        }
        Ok(out)
    }
}

/// The cameras DirectShow lists.
pub(super) fn cameras() -> Result<Vec<CameraInfo>, String> {
    let _com = Com::init();
    Ok(devices()?
        .into_iter()
        .map(|(name, _)| CameraInfo {
            name,
            backend: "DirectShow",
        })
        .collect())
}

/// A media type a device allocated: freed as COM says when dropped.
struct MediaType(*mut AM_MEDIA_TYPE);

impl MediaType {
    /// The type's subtype, and the picture its `VIDEOINFOHEADER` describes (width, height with its sign).
    fn video(&self) -> Option<(GUID, i32, i32)> {
        // SAFETY: the pointer came from GetStreamCaps (non-null, a whole AM_MEDIA_TYPE); its format block is read only
        // when it is a VIDEOINFOHEADER that fits in cbFormat bytes.
        unsafe { video_of(&*self.0) }
    }
}

impl Drop for MediaType {
    fn drop(&mut self) {
        if self.0.is_null() {
            return;
        }
        // SAFETY: DirectShow's DeleteMediaType: the format block and the structure are CoTaskMem allocations the
        // device made for us; pUnk, when set, holds a reference that is ours to release.
        unsafe {
            free_format(&mut *self.0);
            CoTaskMemFree(Some(self.0.cast_const().cast()));
        }
    }
}

/// A media type's format block and reference freed (DirectShow's FreeMediaType).
///
/// # Safety
/// `mt` is a media type COM allocated the format block of.
unsafe fn free_format(mt: &mut AM_MEDIA_TYPE) {
    if mt.cbFormat != 0 && !mt.pbFormat.is_null() {
        // SAFETY: the caller's: pbFormat is a CoTaskMem block of cbFormat bytes.
        unsafe { CoTaskMemFree(Some(mt.pbFormat.cast_const().cast())) };
    }
    mt.cbFormat = 0;
    mt.pbFormat = core::ptr::null_mut();
    // SAFETY: pUnk is ManuallyDrop; taking it drops the reference the type held exactly once.
    drop(unsafe { core::mem::ManuallyDrop::take(&mut mt.pUnk) });
}

/// A video media type's subtype and picture.
///
/// # Safety
/// `mt.pbFormat` points at `mt.cbFormat` readable bytes.
unsafe fn video_of(mt: &AM_MEDIA_TYPE) -> Option<(GUID, i32, i32)> {
    if mt.formattype != FORMAT_VideoInfo
        || mt.pbFormat.is_null()
        || (mt.cbFormat as usize) < size_of::<VIDEOINFOHEADER>()
    {
        return None;
    }
    // SAFETY: the caller's, and the size checked above; the block may be unaligned, so it is read unaligned.
    let vih = unsafe { core::ptr::read_unaligned(mt.pbFormat.cast::<VIDEOINFOHEADER>()) };
    Some((mt.subtype, vih.bmiHeader.biWidth, vih.bmiHeader.biHeight))
}

/// The pixel layout of a subtype this module reads.
fn layout_of(subtype: GUID) -> Option<Layout> {
    if subtype == MEDIASUBTYPE_NV12 {
        Some(Layout::Nv12)
    } else if subtype == MEDIASUBTYPE_I420 || subtype == MEDIASUBTYPE_IYUV {
        Some(Layout::I420)
    } else if subtype == MEDIASUBTYPE_YUY2 {
        Some(Layout::Yuy2)
    } else if subtype == MEDIASUBTYPE_RGB24 {
        Some(Layout::Bgr24BottomUp)
    } else if subtype == MEDIASUBTYPE_RGB32 {
        Some(Layout::Bgrx32BottomUp)
    } else {
        None
    }
}

/// A subtype's four characters or its GUID, for the messages.
fn subtype_name(g: GUID) -> String {
    let d = g.data1.to_le_bytes();
    if g.data2 == 0 && d.iter().all(u8::is_ascii_graphic) {
        String::from_utf8_lossy(&d).into_owned()
    } else {
        format!("{g:?}")
    }
}

/// The capability to set: the smallest that covers `want` in a layout this module reads, else the largest such;
/// `None` when the device offers none (or no stream config at all: its default is taken).
fn choose_format(cfg: &IAMStreamConfig, want: (u32, u32)) -> Option<(MediaType, String)> {
    let (mut count, mut size) = (0i32, 0i32);
    // SAFETY: out-parameters are locals.
    unsafe { cfg.GetNumberOfCapabilities(&raw mut count, &raw mut size) }.ok()?;
    let mut scc = vec![0u8; usize::try_from(size).unwrap_or(0).max(256)];
    let mut best: Option<(MediaType, (bool, u64), String)> = None;
    for i in 0..count {
        let mut pmt: *mut AM_MEDIA_TYPE = core::ptr::null_mut();
        // SAFETY: `scc` holds at least the size the device asked for; `pmt` receives a type we free (MediaType).
        if unsafe { cfg.GetStreamCaps(i, &raw mut pmt, scc.as_mut_ptr()) }.is_err() || pmt.is_null() {
            continue;
        }
        let mt = MediaType(pmt);
        let Some((sub, w, h)) = mt.video() else { continue };
        if layout_of(sub).is_none() || w <= 0 || h == 0 {
            continue;
        }
        let (w, h) = (w.unsigned_abs(), h.unsigned_abs());
        let covers = w >= want.0 && h >= want.1;
        let area = u64::from(w) * u64::from(h);
        // covering beats not; among covering the smallest, among the rest the largest
        let key = (covers, if covers { u64::MAX - area } else { area });
        if best.as_ref().is_none_or(|b| key > b.1) {
            best = Some((mt, key, format!("{} {w}x{h}", subtype_name(sub))));
        }
    }
    best.map(|(mt, _, d)| (mt, d))
}

/// The graph a camera runs in.
struct Graph {
    control: IMediaControl,
    grabber: ISampleGrabber,
    layout: Layout,
    width: usize,
    height: usize,
    description: String,
}

/// Builds the graph for the device named `name` and runs it, telling `step` as each step begins and how long it may take.
fn build(name: &str, want: (u32, u32), step: &dyn Fn(&'static str, Duration)) -> Result<Graph, String> {
    step("listing the cameras", STEP_BOUND);
    let (_, moniker) = devices()?
        .into_iter()
        .find(|(n, _)| n == name)
        .ok_or_else(|| format!("{name}: no such camera (unplugged?)"))?;
    let fail = |what: &str, e: &windows::core::Error| format!("{name}: {what}: {}", hr_text(e));
    // SAFETY: COM calls on interfaces owned here, with out-parameters that are locals of the right types; the media
    // types are freed by their owners (MediaType, free_format).
    unsafe {
        step("opening the device", STEP_BOUND);
        let src: IBaseFilter = moniker
            .BindToObject(None, None)
            .map_err(|e| fail("the camera does not open (busy or refused?)", &e))?;
        step("building its graph", STEP_BOUND);
        let graph: IGraphBuilder = CoCreateInstance(&CLSID_FilterGraph, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| fail("no filter graph", &e))?;
        let builder: ICaptureGraphBuilder2 = CoCreateInstance(&CLSID_CaptureGraphBuilder2, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| fail("no capture graph builder", &e))?;
        builder
            .SetFiltergraph(&graph)
            .map_err(|e| fail("the capture graph", &e))?;
        graph
            .AddFilter(&src, w!("camera"))
            .map_err(|e| fail("the camera's filter", &e))?;
        // the format: the smallest that covers the sensor, uncompressed
        let mut chosen = String::from("its default format");
        let mut cfg: *mut c_void = core::ptr::null_mut();
        if builder
            .FindInterface(
                Some(&PIN_CATEGORY_CAPTURE),
                Some(&MEDIATYPE_Video),
                &src,
                &IAMStreamConfig::IID,
                &raw mut cfg,
            )
            .is_ok()
            && !cfg.is_null()
        {
            let cfg = IAMStreamConfig::from_raw(cfg);
            if let Some((mt, d)) = choose_format(&cfg, want) {
                if let Err(e) = cfg.SetFormat(mt.0) {
                    chosen = format!("{d} refused ({}), its default", hr_text(&e));
                } else {
                    chosen = d;
                }
            }
        }
        let grabber_f: IBaseFilter = CoCreateInstance(&CLSID_SAMPLE_GRABBER, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| fail("no Sample Grabber (qedit.dll)", &e))?;
        let grabber: ISampleGrabber = grabber_f.cast().map_err(|e| fail("the Sample Grabber", &e))?;
        // the source's own format, video of any subtype: no converter let in (see the module docs)
        let mt = AM_MEDIA_TYPE {
            majortype: MEDIATYPE_Video,
            ..AM_MEDIA_TYPE::default()
        };
        grabber
            .SetMediaType(&raw const mt)
            .ok()
            .map_err(|e| fail("the grabber's type", &e))?;
        grabber
            .SetBufferSamples(BOOL(1))
            .ok()
            .map_err(|e| fail("the grabber's buffering", &e))?;
        grabber.SetOneShot(BOOL(0)).ok().map_err(|e| fail("the grabber", &e))?;
        graph
            .AddFilter(&grabber_f, w!("grabber"))
            .map_err(|e| fail("the grabber's filter", &e))?;
        let null: IBaseFilter = CoCreateInstance(&CLSID_NULL_RENDERER, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| fail("no Null Renderer (qedit.dll)", &e))?;
        graph
            .AddFilter(&null, w!("null"))
            .map_err(|e| fail("the Null Renderer's filter", &e))?;
        step("connecting its graph", CONNECT_BOUND);
        builder
            .RenderStream(Some(&PIN_CATEGORY_CAPTURE), &MEDIATYPE_Video, &src, &grabber_f, &null)
            .map_err(|e| fail("the camera did not connect (busy, refused or unsupported format)", &e))?;
        let mut cmt = AM_MEDIA_TYPE::default();
        grabber
            .GetConnectedMediaType(&raw mut cmt)
            .ok()
            .map_err(|e| fail("the connected format", &e))?;
        let video = video_of(&cmt);
        free_format(&mut cmt);
        let (sub, w, h) = video.ok_or_else(|| format!("{name}: the connected format is not video"))?;
        let layout = layout_of(sub).ok_or_else(|| {
            format!(
                "{name}: the camera gives {} {w}x{h}, a format this build does not read (NV12, I420, YUY2, RGB24, \
                 RGB32 are)",
                subtype_name(sub)
            )
        })?;
        let control: IMediaControl = graph.cast().map_err(|e| fail("the graph's control", &e))?;
        step("running it", STEP_BOUND);
        control
            .Run()
            .map_err(|e| fail("the camera does not start (busy or refused?)", &e))?;
        Ok(Graph {
            control,
            grabber,
            layout,
            width: usize::try_from(w.unsigned_abs()).unwrap_or(0),
            height: usize::try_from(h.unsigned_abs()).unwrap_or(0),
            description: format!(
                "{name} (DirectShow, {chosen}; taken as {} {w}x{})",
                subtype_name(sub),
                h.abs()
            ),
        })
    }
}

/// The camera's thread ([`super::handle::open`] starts it): the graph built and run, frames taken on request, the graph
/// stopped at the end.
pub(super) fn run(name: &str, want: (u32, u32), shared: &Shared, started: &Sender<Start>) {
    let _com = Com::init();
    let g = match build(name, want, &|s, bound| {
        let _ = started.send(Start::Step(s, bound));
    }) {
        Ok(g) => g,
        Err(why) => {
            let _ = started.send(Start::Failed(why));
            return;
        }
    };
    let _ = started.send(Start::Started(g.description.clone()));
    let want_px = (want.0 as usize, want.1 as usize);
    let k = factor(g.width, g.height, want_px);
    let mut seq = 0u64;
    let mut last: Option<Instant> = None;
    let mut buf: Vec<u8> = Vec::new();
    let started_at = Instant::now();
    let mut waiting_since: Option<Instant> = None;
    while !shared.stop.load(Relaxed) {
        if !shared.wanted.load(Relaxed) {
            std::thread::park_timeout(Duration::from_millis(100));
            continue;
        }
        if let Some(t) = last {
            let since = t.elapsed();
            if since < Duration::from_millis(FRAME_MS) {
                std::thread::sleep(Duration::from_millis(FRAME_MS) - since);
            }
        }
        let mut size = 0i32;
        // SAFETY: the size query writes a local; the copy writes at most `size` bytes into a buffer of that length.
        let got = unsafe {
            let hr = g.grabber.GetCurrentBuffer(&raw mut size, core::ptr::null_mut());
            if hr.is_ok() && size > 0 {
                buf.resize(usize::try_from(size).unwrap_or(0), 0);
                g.grabber
                    .GetCurrentBuffer(&raw mut size, buf.as_mut_ptr().cast::<i32>())
            } else {
                hr
            }
        };
        if got.is_err() || size <= 0 {
            // no sample yet: a device that never gives one within 10 s has failed
            let since = *waiting_since.get_or_insert_with(Instant::now);
            if since.elapsed() > Duration::from_secs(10) && started_at.elapsed() > Duration::from_secs(10) {
                *shared.failed.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some(format!("{name}: no picture for 10 s (HRESULT 0x{:08X})", got.0));
                waiting_since = Some(Instant::now());
            }
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }
        waiting_since = None;
        last = Some(Instant::now());
        let Some((w, h, rgb)) = to_rgb(g.layout, &buf, g.width, g.height, k) else {
            *shared.failed.lock().unwrap_or_else(PoisonError::into_inner) = Some(format!(
                "{name}: a frame of {} bytes, shorter than its format",
                buf.len()
            ));
            continue;
        };
        seq += 1;
        shared.wanted.store(false, Relaxed);
        *shared.frame.lock().unwrap_or_else(PoisonError::into_inner) = Some(Frame {
            width: u32::try_from(w).unwrap_or(0),
            height: u32::try_from(h).unwrap_or(0),
            rgb,
            seq,
        });
    }
    // SAFETY: a COM call on the graph this thread built.
    let _ = unsafe { g.control.Stop() };
}

#[cfg(test)]
mod tests {
    use windows::Win32::Foundation::{S_FALSE, S_OK};
    use windows::Win32::System::Com::COINIT_APARTMENTTHREADED;

    use super::*;

    /// A thread already in a single-threaded apartment refuses the guard's multithreaded init (`RPC_E_CHANGED_MODE`);
    /// the guard's drop then leaves the thread's own initialisation standing.
    #[test]
    fn com_refused_on_a_thread_of_another_apartment_leaves_its_own() {
        std::thread::spawn(|| {
            // SAFETY: COM for this test's own thread, undone below.
            let own = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            assert_eq!(own, S_OK);
            drop(Com::init());
            // SAFETY: as above: S_FALSE while the thread's own initialisation stands, S_OK if it was undone.
            let again = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            for _ in 0..if again == S_FALSE { 2 } else { 1 } {
                // SAFETY: one for each initialisation still counted on this thread.
                unsafe { CoUninitialize() };
            }
            assert_eq!(
                again, S_FALSE,
                "the thread's own COM was undone by a guard that did not initialise it"
            );
        })
        .join()
        .unwrap();
    }
}
