// SPDX-License-Identifier: MPL-2.0

//! What a session is opened with, read at the edge: the files the options name ([`inputs`]), `--cover-suite`'s JAD
//! and JAR ([`cover_suite_files`]) and the DSP resolved against the image ([`dsp_at_the_edge`]). Shared by
//! `ngfxe run`, `ngfxe snapshot schema` and `ngfxe identify`, which read an image as a run does.

use ngfxe_emu_proto::api::BlobKind;
use ngfxe_emu_proto::options::{DspChoice, SessionOptions};
use ngfxe_emu_session::SessionInputs;
use ngfxe_emu_session::dsp::DspRequest;
use ngfxe_host::files::{self, ReadError};
use ngfxe_host::placement::Policy;
use ngfxe_hostlink::frontend;
use ngfxe_media::manifest::{Attributes, Grammar};

use super::install;

/// The staging buffer: an image longer than this (64 MiB, [`ngfxe_fw_write::lay::STAGE_MAX`]) is refused by its length.
pub(crate) const STAGE_MAX: u64 = ngfxe_fw_write::lay::STAGE_MAX as u64;
/// `--cover-suite FILE.jad`: the JAD and the JAR its `MIDlet-Jar-URL` names beside it (a bare file name), or why not.
pub(super) fn cover_suite_files(path: &str) -> Result<ngfxe_emu_session::CoverSuiteFiles, String> {
    let read = |p: &str| {
        files::read(p, Some(install::READ_MAX)).map_err(|e| match e {
            ReadError::Unread(n) => format!("{p}: larger than the {n} bytes any phone here takes"),
            ReadError::Missing | ReadError::CannotOpen => format!("{p}: cannot open"),
        })
    };
    let jad = read(path)?;
    let attrs = Attributes::parse(&jad, Grammar::Jad).map_err(|e| format!("not a JAD: {e}"))?;
    let Some(url) = attrs.get("MIDlet-Jar-URL") else {
        return Err(String::from("not a JAD: no MIDlet-Jar-URL"));
    };
    if url.is_empty() || url.contains(['/', '\\', ':', '?', '#']) {
        return Err(format!("its MIDlet-Jar-URL ({url}) is not a file beside it"));
    }
    let jar_path = std::path::Path::new(path).with_file_name(url);
    let jar = read(&jar_path.to_string_lossy())?;
    Ok(ngfxe_emu_session::CoverSuiteFiles { jad, jar })
}

/// Reads the files the options name (the host's time for `--rtc`). `builtin`: without `--signatures`, the built-in
/// landmark set for the firmware (signature sets are code, never a file read at run time), which the image's opener
/// chooses through the firmware's pairing (`ngfxe_emu_session::open::dct4::builtin_signatures`); a firmware with none
/// gets the `landmarks none` line. `--signatures FILE` reads a landmark-set file (`ngfxe.signatures/1`);
/// `--no-landmarks` means none at all.
///
/// The host side is shared by every frontend (`frontend::inputs::host_side`: `--signatures`, `--camera FILE`, `--mic`,
/// `--rtc`, and the LLE translator's compile threads, placed by `placement` relative to this thread, which runs the
/// machine); the image and the other files are read as every frontend reads them (`frontend::inputs::file`).
pub(crate) fn inputs(o: &SessionOptions, builtin: bool, now_unix: i64, placement: Policy) -> SessionInputs {
    let mut i = frontend::inputs::host_side(o, now_unix, placement);
    if let Some(src) = &o.media.image {
        i.image = Some(frontend::inputs::file(
            BlobKind::Image,
            src.path().as_str(),
            Some(STAGE_MAX),
        ));
    }
    // a flash image's other media, the files beside a `--flash` image named by their slots (none on a board of one
    // medium): each read, or why not; the session lays each, and refuses a die's medium that is missing by its name
    for (slot, path) in ngfxe_emu_session::open::media::media_beside(o, &i) {
        let most = ngfxe_emu_session::open::media::longest(&slot.0, STAGE_MAX);
        i.media.push((slot, frontend::inputs::file_beside(&path, Some(most))));
    }
    if let Some(p) = &o.media.pmm {
        i.pmm = Some(frontend::inputs::file(BlobKind::Pmm, p.as_str(), Some(STAGE_MAX)));
    }
    if let Some(p) = &o.media.ppm {
        i.ppm = Some(frontend::inputs::file(BlobKind::Ppm, p.as_str(), Some(STAGE_MAX)));
    }
    if o.instruments.signatures.is_none() {
        i.builtin_signatures = builtin;
    }
    if let Some(p) = &o.scripts.scenario {
        i.scenario = Some(frontend::inputs::text(BlobKind::Scenario, p.as_str()));
    }
    if let Some(p) = &o.snapshots.restore {
        i.restore = Some(frontend::inputs::file(BlobKind::Restore, p.as_str(), None));
    }
    dsp_script(o, &mut i);
    i
}

/// `--dsp replay:FILE`'s transcript, read (none for any other DSP).
fn dsp_script(o: &SessionOptions, i: &mut SessionInputs) {
    i.dsp_script = match &o.machine.dsp {
        DspChoice::Replay(p) => Some(Box::new(frontend::inputs::file(BlobKind::DspScript, p.as_str(), None))),
        _ => None,
    };
}

/// The DSP, resolved at the edge (`ngfxe_emu_session::dsp`): where `--dsp` was left out or named DSP slots, the image in
/// `ins` is resolved to its board and `o.machine.dsp` becomes what its slots run, each the command line's choice, else
/// its build's default (the DSP's own code on every build; the scenario goldens name `--dsp hle`, which they were
/// recorded on). `--dsp IMPL` for every slot stands as given, except the stand-in: `--dsp hle` (and `hle` for a slot)
/// is judged against the image's program and refused where the stand-in has not admitted it. Nothing changes where no
/// machine resolves: the session refuses that image itself.
///
/// Returns the note to print when the build's default DSP is not the `hle` stand-in.
///
/// # Errors
/// `--dsp`'s refusal: a slot the board lacks, the stand-in on a program it has not admitted, slots that would run
/// different implementations.
pub(crate) fn dsp_at_the_edge(
    o: &mut SessionOptions,
    ins: &mut SessionInputs,
    request: &DspRequest,
) -> Result<Option<String>, String> {
    if matches!(request, DspRequest::All(c) if *c != DspChoice::Hle) {
        return Ok(None);
    }
    let refused = |why: String| match request.spelling() {
        Some(given) => format!("--dsp {given}: {why}"),
        None => format!("--dsp: {why}"),
    };
    let Some(edge) = ngfxe_emu_session::dsp::at_the_edge(o, ins, request).map_err(refused)? else {
        return Ok(None);
    };
    if edge.choice != o.machine.dsp {
        o.machine.dsp = edge.choice;
        dsp_script(o, ins);
    }
    Ok(edge.note)
}

#[cfg(test)]
mod tests {
    use ngfxe_testkit::scratch::TempDir;

    use super::cover_suite_files;

    /// A JAD saved with a byte-order mark is read; a line with no colon and an archive in a folder are refused.
    #[test]
    fn a_cover_suites_jad_is_read_as_the_install_flow_reads_it() {
        let d = TempDir::new("cli-cover-jad").unwrap();
        d.write("a.jar", b"PK").unwrap();
        let ok = d
            .write("ok.jad", b"\xEF\xBB\xBFMIDlet-Jar-URL: a.jar\r\nMIDlet-Name: A\r\n")
            .unwrap();
        assert_eq!(cover_suite_files(&ok.to_string_lossy()).unwrap().jar, b"PK");
        let bad = d.write("bad.jad", b"MIDlet-Jar-URL: a.jar\nno colon\n").unwrap();
        assert_eq!(
            cover_suite_files(&bad.to_string_lossy()).unwrap_err(),
            "not a JAD: line 2 is not \"Name: value\""
        );
        let deep = d.write("deep.jad", b"MIDlet-Jar-URL: x/a.jar\n").unwrap();
        assert_eq!(
            cover_suite_files(&deep.to_string_lossy()).unwrap_err(),
            "its MIDlet-Jar-URL (x/a.jar) is not a file beside it"
        );
    }
}
