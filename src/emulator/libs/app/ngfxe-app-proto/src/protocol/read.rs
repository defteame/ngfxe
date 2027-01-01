// SPDX-License-Identifier: MPL-2.0

//! A command read off its JSON value by hand ([`Command::from_value`]). serde's derive stays the definition of the wire
//! and the tests hold this reader to it variant by variant; serde's tagged-enum reader cost ~55 K lines of the machine
//! module's wasm and ~13 KB of its brotli budget, these readers little.
//!
//! It takes what the derive takes from a JSON object: the tag anywhere, every non-`Option` field present and of its
//! type (an `Option` may be left out or null), unknown fields ignored, enum names in snake case; a phone's options and
//! a probe's request go through serde itself. It differs from the derive on two spellings no page writes: a command as
//! an array of its fields (refused here) and a field given twice (the last kept here).

use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use super::ImportFor;
use super::skins::SkinDraftOp;
use super::{Command, DspMode, JsonError, PhoneCommand, PickFor, StoreChoice};
use crate::library::RestartFrom;
use ngfxe_app_model::content::QueueCmd;
use ngfxe_app_model::content::headset::HeadsetCmd;
use ngfxe_app_model::options::BuzzerChoice;
use ngfxe_app_model::settings::SettingsKind;
use ngfxe_emu_proto::smart::Smart;

/// [`StoreChoice`] by its names on the wire.
pub(super) const STORES: [(&str, StoreChoice); 4] = [
    ("auto", StoreChoice::Auto),
    ("opfs", StoreChoice::Opfs),
    ("idb", StoreChoice::Idb),
    ("memory", StoreChoice::Memory),
];

/// [`SettingsKind`] by its names on the wire.
pub(super) const SETTINGS_KINDS: [(&str, SettingsKind); 6] = [
    ("all", SettingsKind::All),
    ("internet", SettingsKind::Internet),
    ("mms", SettingsKind::Mms),
    ("ptt", SettingsKind::Ptt),
    ("mail", SettingsKind::Mail),
    ("sync", SettingsKind::Sync),
];

/// [`BuzzerChoice`] by its names on the wire.
pub(super) const BUZZER_CHOICES: [(&str, BuzzerChoice); 2] =
    [("softer", BuzzerChoice::Softer), ("brighter", BuzzerChoice::Brighter)];

/// [`SkinDraftOp`] by its names on the wire.
pub(super) const DRAFT_OPS: [(&str, SkinDraftOp); 3] = [
    ("discard", SkinDraftOp::Discard),
    ("keep", SkinDraftOp::Keep),
    ("read", SkinDraftOp::Read),
];

/// [`ImportFor`] by its names on the wire.
pub(super) const PURPOSES: [(&str, ImportFor); 6] = [
    ("images", ImportFor::Images),
    ("camera", ImportFor::Camera),
    ("mic", ImportFor::Mic),
    ("snapshot", ImportFor::Snapshot),
    ("probe", ImportFor::Probe),
    ("skins", ImportFor::Skins),
];

/// [`DspMode`] by its names on the wire.
pub(super) const DSPS: [(&str, DspMode); 2] = [("hle", DspMode::Hle), ("lle", DspMode::Lle)];

/// [`PickFor`] by its names on the wire.
pub(super) const PICKS: [(&str, PickFor); 11] = [
    ("images", PickFor::Images),
    ("folder", PickFor::Folder),
    ("instance", PickFor::Instance),
    ("camera", PickFor::Camera),
    ("mic", PickFor::Mic),
    ("snapshot", PickFor::Snapshot),
    ("content", PickFor::Content),
    ("skin", PickFor::Skin),
    ("skin_folder", PickFor::SkinFolder),
    ("firmware", PickFor::Firmware),
    ("firmware_folder", PickFor::FirmwareFolder),
];

/// A command's object, and its tag for the words of an error.
struct Fields<'a> {
    tag: &'a str,
    o: &'a Map<String, Value>,
}

impl<'a> Fields<'a> {
    fn wrong(&self, name: &str, what: &str) -> JsonError {
        JsonError(format!("`{}`: the field `{name}` is not {what}", self.tag))
    }

    /// A field that must be there.
    fn get(&self, name: &str) -> Result<&'a Value, JsonError> {
        self.o
            .get(name)
            .ok_or_else(|| JsonError(format!("`{}`: missing field `{name}`", self.tag)))
    }

    /// A field that may be left out or null.
    fn opt(&self, name: &str) -> Option<&'a Value> {
        self.o.get(name).filter(|v| !v.is_null())
    }

    fn string(&self, name: &str) -> Result<String, JsonError> {
        self.get(name)?
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| self.wrong(name, "a string"))
    }

    fn opt_string(&self, name: &str) -> Result<Option<String>, JsonError> {
        self.opt(name)
            .map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| self.wrong(name, "a string"))
            })
            .transpose()
    }

    fn opt_char(&self, name: &str) -> Result<Option<char>, JsonError> {
        self.opt(name)
            .map(|v| {
                let mut chars = v.as_str().unwrap_or_default().chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => Ok(c),
                    _ => Err(self.wrong(name, "one character")),
                }
            })
            .transpose()
    }

    fn boolean(&self, name: &str) -> Result<bool, JsonError> {
        self.get(name)?
            .as_bool()
            .ok_or_else(|| self.wrong(name, "true or false"))
    }

    fn opt_boolean(&self, name: &str) -> Result<Option<bool>, JsonError> {
        self.opt(name)
            .map(|v| v.as_bool().ok_or_else(|| self.wrong(name, "true or false")))
            .transpose()
    }

    /// A whole number in `T`'s range (serde's rule: no fraction, no sign it cannot hold).
    fn uint<T: TryFrom<u64>>(&self, name: &str) -> Result<T, JsonError> {
        uint_of(self.get(name)?).ok_or_else(|| self.wrong(name, "a whole number in range"))
    }

    fn int<T: TryFrom<i64>>(&self, name: &str) -> Result<T, JsonError> {
        self.get(name)?
            .as_i64()
            .and_then(|n| T::try_from(n).ok())
            .ok_or_else(|| self.wrong(name, "a whole number in range"))
    }

    fn opt_uint<T: TryFrom<u64>>(&self, name: &str) -> Result<Option<T>, JsonError> {
        self.opt(name)
            .map(|v| uint_of(v).ok_or_else(|| self.wrong(name, "a whole number in range")))
            .transpose()
    }

    fn strings(&self, name: &str) -> Result<Vec<String>, JsonError> {
        self.get(name)?
            .as_array()
            .ok_or_else(|| self.wrong(name, "a list of strings"))?
            .iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| self.wrong(name, "a list of strings"))
            })
            .collect()
    }

    /// A unit enum's variant by its name.
    fn unit<T: Copy>(&self, name: &str, all: &[(&str, T)]) -> Result<T, JsonError> {
        self.unit_of(name, self.get(name)?, all)
    }

    /// A unit enum's variant by its name, in a field that may be left out or null.
    fn opt_unit<T: Copy>(&self, name: &str, all: &[(&str, T)]) -> Result<Option<T>, JsonError> {
        self.opt(name).map(|v| self.unit_of(name, v, all)).transpose()
    }

    fn unit_of<T: Copy>(&self, name: &str, v: &Value, all: &[(&str, T)]) -> Result<T, JsonError> {
        let s = v.as_str().ok_or_else(|| self.wrong(name, "a string"))?;
        all.iter().find(|(n, _)| *n == s).map(|&(_, t)| t).ok_or_else(|| {
            let names: Vec<&str> = all.iter().map(|(n, _)| *n).collect();
            self.wrong(name, &format!("one of `{}` (it is `{s}`)", names.join("`, `")))
        })
    }

    /// A struct serde reads (a phone's options, a probe's request).
    fn serde<T: DeserializeOwned>(&self, name: &str) -> Result<T, JsonError> {
        serde_json::from_value(self.get(name)?.clone())
            .map_err(|e| JsonError(format!("`{}`: the field `{name}`: {e}", self.tag)))
    }

    /// A value serde reads, in a field that may be left out or null.
    fn opt_serde<T: DeserializeOwned>(&self, name: &str) -> Result<Option<T>, JsonError> {
        match self.opt(name) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => serde_json::from_value(v.clone())
                .map(Some)
                .map_err(|e| JsonError(format!("`{}`: the field `{name}`: {e}", self.tag))),
        }
    }

    /// Where a phone starts from: `"kept"`, `"newest_snapshot"`, `"resume"` or `{ "snapshot": path }`.
    fn restart(&self, name: &str) -> Result<RestartFrom, JsonError> {
        let v = self.get(name)?;
        match v {
            Value::String(s) if s == "kept" => return Ok(RestartFrom::Kept),
            Value::String(s) if s == "newest_snapshot" => return Ok(RestartFrom::NewestSnapshot),
            Value::String(s) if s == "resume" => return Ok(RestartFrom::Resume),
            Value::Object(o) if o.len() == 1 => {
                if let Some(p) = o.get("snapshot").and_then(Value::as_str) {
                    return Ok(RestartFrom::Snapshot(p.to_owned()));
                }
            }
            _ => {}
        }
        Err(self.wrong(name, "`kept`, `newest_snapshot`, `resume` or `{ snapshot: path }`"))
    }
}

fn uint_of<T: TryFrom<u64>>(v: &Value) -> Option<T> {
    v.as_u64().and_then(|n| T::try_from(n).ok())
}

/// The object and its tag `tag`.
fn tagged<'a>(v: &'a Value, tag: &str) -> Result<Fields<'a>, JsonError> {
    let o = v
        .as_object()
        .ok_or_else(|| JsonError("a command is a JSON object".to_owned()))?;
    let t = o
        .get(tag)
        .ok_or_else(|| JsonError(format!("missing field `{tag}`")))?
        .as_str()
        .ok_or_else(|| JsonError(format!("the field `{tag}` is not a string")))?;
    Ok(Fields { tag: t, o })
}

impl Command {
    /// A command from its JSON value, by hand.
    ///
    /// # Errors
    /// Not an object, an unknown `type`, a field missing or of another type.
    pub fn from_value(v: &Value) -> Result<Command, JsonError> {
        let f = tagged(v, "type")?;
        // a memory card's, by a helper of their own: their tags in the match would push this frame past clippy's stack
        // threshold
        if MEMORY_CARD.contains(&f.tag) {
            return memory_card(&f);
        }
        Ok(match f.tag {
            // returned as they are, never through `?`: each helper's temporaries would push this frame past clippy's
            // stack threshold
            "hello" => return hello(&f),
            "refresh" => Command::Refresh,
            "import" => Command::Import {
                purpose: f.unit("purpose", &PURPOSES)?,
                paths: f.strings("paths")?,
            },
            "remove" => Command::Remove { key: f.string("key")? },
            "reset" => Command::Reset { key: f.string("key")? },
            "export" => Command::Export {
                key: f.string("key")?,
                without_history: f.opt_boolean("without_history")?.unwrap_or_default(),
            },
            "export_image" => return export_image(&f),
            "open" | "remember" | "probe" => return options(&f),
            "phone" => Command::Phone(PhoneCommand::from_value(v)?),
            "display" => Command::Display {
                display: f.opt_uint("display")?,
                scale: f.uint("scale")?,
                dim: f.boolean("dim")?,
                margin: f.opt_uint("margin")?,
                plain: f.opt_boolean("plain")?,
                strength: f.opt_uint("strength")?,
            },
            "audio" => Command::Audio,
            "write_config" => Command::WriteConfig {
                name: f.string("name")?,
                text: f.string("text")?,
            },
            "check_keymap" => Command::CheckKeymap {
                text: f.string("text")?,
            },
            "hash" => Command::Hash {
                path: f.string("path")?,
            },
            "skin_file" => Command::SkinFile {
                id: f.string("id")?,
                file: f.string("file")?,
                draft: f.opt_boolean("draft")?.unwrap_or_default(),
            },
            "skin_list" | "skin_export" | "skin_duplicate" | "skin_rename" | "skin_draft" | "skin_open"
            | "skin_save" | "skin_save_copy" | "skin_new" | "skin_check" | "skin_import_svg" | "skin_export_svg" => {
                return skins(&f);
            }
            "live_camera" => Command::LiveCamera {
                name: f.opt_string("name")?,
            },
            "camera_frame" => Command::CameraFrame {
                width: f.uint("width")?,
                height: f.uint("height")?,
            },
            "camera_card" => Command::CameraCard {
                lines: f.strings("lines")?,
            },
            "camera_source" => Command::CameraSource {
                scene: f.string("scene")?,
                path: f.opt_string("path")?.unwrap_or_default(),
            },
            "watch_uses" => Command::WatchUses { on: f.boolean("on")? },
            "preview_camera" => Command::PreviewCamera { on: f.boolean("on")? },
            "live_mic" => Command::LiveMic {
                name: f.opt_string("name")?,
            },
            "catalog" | "fetch_image" | "cancel_image" | "install" | "content" | "pick" | "drop" | "drop_into"
            | "open_folder" | "save_sound" | "save_text" | "devices" | "close_window" | "hold_close" | "dsp"
            | "audio_queue" | "online" | "storage" | "remove_leftovers" | "clear_data" | "clear_cache"
            | "read_personal" | "stop_personal" | "delete_files" | "make_folder" | "stop_delete" | "clear_received"
            | "headset" | "synchronise" | "stop_synchronise" => {
                return services(&f);
            }
            "make_phone" | "edit_phone" | "copy_phone" | "snapshots" | "name_snapshot" | "remove_snapshot"
            | "firmware" | "firmware_files" | "build_image" | "firmware_variants" | "cancel_build"
            | "let_go_firmware" => {
                return library(&f);
            }
            "open_files" | "refresh_files" | "close_files" | "file_bytes" | "save_files" | "export_files"
            | "cancel_files" => return phone_files(&f),
            other => return Err(JsonError(format!("unknown variant `{other}` of `type`"))),
        })
    }
}

/// The skin library's commands (`skin_*`), read apart to keep [`Command::from_value`]'s frame under clippy's stack
/// threshold.
#[inline(never)]
fn skins(f: &Fields<'_>) -> Result<Command, JsonError> {
    Ok(match f.tag {
        "skin_list" => Command::SkinList,
        "skin_export" => Command::SkinExport {
            package: f.string("package")?,
            paths: f.opt_serde("paths")?.unwrap_or_default(),
        },
        "skin_duplicate" => Command::SkinDuplicate {
            from: f.string("from")?,
            id: f.string("id")?,
            title: f.string("title")?,
            paths: f.opt_serde("paths")?.unwrap_or_default(),
            replace: f.opt_boolean("replace")?.unwrap_or_default(),
        },
        "skin_rename" => Command::SkinRename {
            package: f.string("package")?,
            title: f.string("title")?,
        },
        "skin_draft" => Command::SkinDraft {
            op: f.unit("op", &DRAFT_OPS)?,
            id: f.string("id")?,
            package: f.opt_string("package")?,
            manifest: f.opt_string("manifest")?,
            editor: f.opt_string("editor")?,
            files: f.opt_serde("files")?.unwrap_or_default(),
            copies: f.opt_serde("copies")?.unwrap_or_default(),
        },
        "skin_open" => Command::SkinOpen {
            package: f.string("package")?,
        },
        "skin_save" => Command::SkinSave {
            package: f.string("package")?,
            manifest: f.string("manifest")?,
            files: f.opt_serde("files")?.unwrap_or_default(),
            copies: f.opt_serde("copies")?.unwrap_or_default(),
        },
        "skin_save_copy" => Command::SkinSaveCopy {
            from: f.string("from")?,
            manifest: f.string("manifest")?,
            paths: f.opt_serde("paths")?.unwrap_or_default(),
            replace: f.opt_boolean("replace")?.unwrap_or_default(),
            files: f.opt_serde("files")?.unwrap_or_default(),
            copies: f.opt_serde("copies")?.unwrap_or_default(),
        },
        "skin_new" => Command::SkinNew {
            manifest: f.string("manifest")?,
            files: f.opt_serde("files")?.unwrap_or_default(),
        },
        "skin_check" => Command::SkinCheck {
            manifest: f.string("manifest")?,
            board: f.opt_string("board")?,
        },
        "skin_import_svg" => Command::SkinImportSvg {
            manifest: f.string("manifest")?,
            view: f.string("view")?,
            svg: f.string("svg")?,
            size: f.serde("size")?,
            board: f.opt_string("board")?,
        },
        "skin_export_svg" => Command::SkinExportSvg {
            manifest: f.string("manifest")?,
            view: f.string("view")?,
            size: f.serde("size")?,
        },
        other => return Err(JsonError(format!("unknown variant `{other}` of `type`"))),
    })
}

/// The commands that carry a phone's options or a probe's request, the largest of them, read apart for the same reason
/// as [`skins`].
#[inline(never)]
fn options(f: &Fields<'_>) -> Result<Command, JsonError> {
    Ok(match f.tag {
        "open" => Command::Open {
            key: f.string("key")?,
            options: f.serde("options")?,
            from: f.restart("from")?,
            dsp: f.opt_unit("dsp", &DSPS)?,
            fast: f.opt_boolean("fast")?,
            left: f.opt_serde("left")?,
        },
        "remember" => Command::Remember {
            key: f.string("key")?,
            options: f.serde("options")?,
        },
        "probe" => Command::Probe {
            request: f.serde("request")?,
            sliced: f.boolean("sliced")?,
        },
        other => return Err(JsonError(format!("unknown variant `{other}` of `type`"))),
    })
}

/// The tags of a memory card's commands ([`memory_card`]).
const MEMORY_CARD: [&str; 10] = [
    "make_card",
    "insert_card",
    "take_out_card",
    "save_card",
    "pick_card_files",
    "card_add",
    "card_folder",
    "card_delete",
    "read_card",
    "write_card",
];

/// A phone's memory card made, put in, taken out, saved or changed, read apart for the same reason as [`hello`].
#[inline(never)]
fn memory_card(f: &Fields<'_>) -> Result<Command, JsonError> {
    if f.tag == "make_card" {
        return Ok(Command::MakeCard {
            from: f.serde("from")?,
            mb: f.serde("mb").unwrap_or_default(),
        });
    }
    if f.tag == "pick_card_files" {
        return Ok(Command::PickCardFiles);
    }
    let key = f.string("key")?;
    if f.tag == "save_card" {
        let name = f.string("name")?;
        return Ok(Command::SaveCard { key, name });
    }
    if f.tag == "card_add" {
        let folder = f.opt_serde("folder")?;
        return Ok(Command::CardAdd { key, folder });
    }
    if f.tag == "card_folder" {
        let folder = f.serde("folder")?;
        let name = f.string("name")?;
        return Ok(Command::CardFolder { key, folder, name });
    }
    if f.tag == "card_delete" {
        let files = f.serde("files")?;
        let folders = f.opt_serde("folders")?.unwrap_or_default();
        return Ok(Command::CardDelete { key, files, folders });
    }
    if f.tag == "read_card" {
        return Ok(Command::ReadCard { key });
    }
    if f.tag == "write_card" {
        let digest = f.string("digest")?;
        return Ok(Command::WriteCard { key, digest });
    }
    let replace = f.opt_boolean("replace")?.unwrap_or_default();
    if f.tag == "take_out_card" {
        return Ok(Command::TakeOutCard { key, replace });
    }
    let from = f.serde("from")?;
    Ok(Command::InsertCard { key, from, replace })
}

/// *Export flash image…* (`export_image`), read apart for the same reason as [`hello`].
#[inline(never)]
fn export_image(f: &Fields<'_>) -> Result<Command, JsonError> {
    Ok(Command::ExportImage {
        key: f.string("key")?,
        name: f.string("name")?,
        snapshot: f.opt_string("snapshot")?,
    })
}

/// The page's `hello`, read apart (it carries the speed switches) for the same reason as [`library`].
#[inline(never)]
fn hello(f: &Fields<'_>) -> Result<Command, JsonError> {
    Ok(Command::Hello {
        protocol: f.uint("protocol")?,
        macos: f.boolean("macos")?,
        store: f.unit("store", &STORES)?,
        links: f.string("links")?,
        internet: f.opt_serde("internet")?,
        xlat: f.opt_boolean("xlat")?,
        speed: f.opt_serde("speed")?.unwrap_or_default(),
        log: f.opt_serde("log")?.unwrap_or_default(),
        keep_live_inputs: f.opt_boolean("keep_live_inputs")?.unwrap_or(false),
    })
}

/// The host services' commands (pre-built images, the content queue, the host's dialogs and drops, devices, the window,
/// the DSP kept), read apart (`BuildImage` carries its variant) for the same reason as [`library`].
#[inline(never)]
fn services(f: &Fields<'_>) -> Result<Command, JsonError> {
    Ok(match f.tag {
        "catalog" => Command::ImageOffer {
            server: f.string("server")?,
            enabled: f.opt_boolean("enabled")?,
            banner: f.opt_boolean("banner")?,
            change: f.opt_serde("change")?,
        },
        "fetch_image" => Command::FetchImage {
            id: f.string("id")?,
            replace: f.boolean("replace")?,
        },
        "cancel_image" => Command::CancelImage { id: f.string("id")? },
        "install" => Command::Install {
            names: f.strings("names")?,
            folder: f.opt_serde("folder")?,
        },
        "content" => Command::Content {
            cmd: queue_cmd(f.get("cmd")?)?,
        },
        "read_personal" => Command::ReadPersonal {
            lists: f.serde("lists")?,
        },
        "stop_personal" => Command::StopPersonal,
        "delete_files" => Command::DeleteFiles {
            files: f.serde("files")?,
            folders: f.opt_serde("folders")?.unwrap_or_default(),
        },
        "make_folder" => Command::MakeFolder {
            folder: f.serde("folder")?,
            name: f.string("name")?,
        },
        "stop_delete" => Command::StopDelete,
        "synchronise" => Command::Synchronise {
            restart: f.opt_boolean("restart")?.unwrap_or_default(),
            air: f.opt_boolean("air")?.unwrap_or_default(),
            over: f.opt_serde("over")?,
        },
        "stop_synchronise" => Command::StopSynchronise,
        "clear_received" => Command::ClearReceived { ids: f.strings("ids")? },
        "headset" => Command::Headset {
            cmd: headset_cmd(f.get("cmd")?)?,
        },
        "pick" => Command::Pick {
            what: f.unit("what", &PICKS)?,
            folder: f.opt_serde("folder")?,
        },
        "drop" => Command::Drop {
            paths: f.strings("paths")?,
        },
        "drop_into" => Command::DropInto {
            folder: f.opt_serde("folder")?,
            card: f.opt_boolean("card")?.unwrap_or_default(),
        },
        "open_folder" => Command::OpenFolder { key: f.string("key")? },
        "save_sound" => Command::SaveSound {
            name: f.string("name")?,
        },
        "save_text" => Command::SaveText {
            name: f.string("name")?,
            text: f.string("text")?,
        },
        "devices" => Command::Devices,
        "storage" => Command::Storage,
        "remove_leftovers" => Command::RemoveLeftovers,
        "clear_data" => Command::ClearData,
        "clear_cache" => Command::ClearCache,
        "close_window" => Command::CloseWindow,
        "hold_close" => Command::HoldClose {
            hold: f.boolean("hold")?,
        },
        "dsp" => Command::Dsp {
            dsp: f.unit("dsp", &DSPS)?,
        },
        "audio_queue" => Command::AudioQueue {
            ms: f.uint("ms")?,
            floor_ms: f.opt_uint("floor_ms")?,
            adaptive: f.opt_boolean("adaptive")?,
        },
        "online" => Command::Online {
            online: f.boolean("online")?,
        },
        other => return Err(JsonError(format!("unknown variant `{other}` of `type`"))),
    })
}

/// The library's, its phones' and firmware's commands, read apart to keep [`Command::from_value`]'s frame small.
#[inline(never)]
fn library(f: &Fields<'_>) -> Result<Command, JsonError> {
    Ok(match f.tag {
        "make_phone" => Command::MakePhone {
            image: f.string("image")?,
            name: f.string("name")?,
            options: f.serde("options")?,
            dsp: f.unit("dsp", &DSPS)?,
        },
        "edit_phone" => Command::EditPhone {
            key: f.string("key")?,
            name: f.opt_string("name")?,
            dsp: f.opt_unit("dsp", &DSPS)?,
        },
        "copy_phone" => Command::CopyPhone {
            key: f.string("key")?,
            name: f.string("name")?,
            snapshot: f.opt_string("snapshot")?,
        },
        "snapshots" => Command::Snapshots { key: f.string("key")? },
        "name_snapshot" => Command::NameSnapshot {
            key: f.string("key")?,
            file: f.string("file")?,
            name: f.string("name")?,
        },
        "remove_snapshot" => Command::RemoveSnapshot {
            key: f.string("key")?,
            file: f.string("file")?,
        },
        "firmware" => Command::Firmware,
        "firmware_files" => Command::FirmwareFiles {
            paths: f.strings("paths")?,
        },
        "build_image" => Command::BuildImage {
            build: f.string("build")?,
            paths: f.strings("paths")?,
            variant: f.opt_string("variant")?,
        },
        "firmware_variants" => Command::FirmwareVariants {
            build: f.string("build")?,
            paths: f.strings("paths")?,
        },
        "cancel_build" => Command::CancelBuild {
            build: f.string("build")?,
        },
        "let_go_firmware" => Command::LetGoFirmware {
            paths: f.strings("paths")?,
        },
        other => return Err(JsonError(format!("unknown variant `{other}` of `type`"))),
    })
}

/// A phone's own files' commands, read apart to keep [`Command::from_value`]'s frame small.
#[inline(never)]
fn phone_files(f: &Fields<'_>) -> Result<Command, JsonError> {
    let key = f.string("key")?;
    Ok(match f.tag {
        "open_files" => Command::OpenFiles { key },
        "refresh_files" => Command::RefreshFiles { key },
        "close_files" => Command::CloseFiles { key },
        "file_bytes" => Command::FileBytes {
            key,
            id: f.string("id")?,
            max: f.opt_uint("max")?,
            picture: f.opt_boolean("picture")?.unwrap_or_default(),
        },
        "save_files" => Command::SaveFiles {
            key,
            ids: f.strings("ids")?,
            personal: f.opt_serde("personal")?,
        },
        "export_files" => Command::ExportFiles {
            key,
            groups: f.serde("groups")?,
            prebuilt: f.boolean("prebuilt")?,
            drives: f.opt_boolean("drives")?.unwrap_or_default(),
            zip: f.opt_boolean("zip")?.unwrap_or_default(),
            personal: f.opt_serde("personal")?,
        },
        "cancel_files" => Command::CancelFiles { key },
        other => return Err(JsonError(format!("unknown variant `{other}` of `type`"))),
    })
}

/// What is done with the headset, from its JSON value (its tag `op`).
fn headset_cmd(v: &Value) -> Result<HeadsetCmd, JsonError> {
    let f = tagged(v, "op")?;
    Ok(match f.tag {
        "near" => HeadsetCmd::Near { on: f.boolean("on")? },
        "press" => HeadsetCmd::Press,
        other => return Err(JsonError(format!("unknown variant `{other}` of `op`"))),
    })
}

/// A change to the install queue from its JSON value (its tag `op`).
fn queue_cmd(v: &Value) -> Result<QueueCmd, JsonError> {
    let f = tagged(v, "op")?;
    Ok(match f.tag {
        "prefer" => QueueCmd::Prefer {
            via: f.opt_serde("via")?,
        },
        "route" => QueueCmd::Route {
            item: f.uint("item")?,
            route: f.uint("route")?,
        },
        "retry" => QueueCmd::Retry { item: f.uint("item")? },
        "remove" => QueueCmd::Remove { item: f.uint("item")? },
        "clear" => QueueCmd::Clear,
        "cancel" => QueueCmd::Cancel { item: f.uint("item")? },
        "cancel_all" => QueueCmd::CancelAll,
        "name" => QueueCmd::Name {
            item: f.uint("item")?,
            replace: f.boolean("replace")?,
        },
        "listed" => QueueCmd::Listed {
            item: f.uint("item")?,
            there: f.boolean("there")?,
        },
        other => return Err(JsonError(format!("unknown variant `{other}` of `op`"))),
    })
}

impl PhoneCommand {
    /// A phone command from its JSON value (its tag `cmd`), by hand.
    ///
    /// # Errors
    /// Not an object, an unknown `cmd`, a field missing or of another type.
    pub fn from_value(v: &Value) -> Result<PhoneCommand, JsonError> {
        let f = tagged(v, "cmd")?;
        Ok(match f.tag {
            "key" => PhoneCommand::Key {
                code: f.string("code")?,
                mods: f.uint("mods")?,
                down: f.boolean("down")?,
                repeat: f.boolean("repeat")?,
                typed: f.opt_char("typed")?,
            },
            "focus_lost" => PhoneCommand::FocusLost,
            "press" => PhoneCommand::Press {
                key: f.opt_uint("key")?,
                down: f.boolean("down")?,
            },
            "touch" => PhoneCommand::Touch {
                display: f.uint("display")?,
                x: f.uint("x")?,
                y: f.uint("y")?,
                down: f.boolean("down")?,
            },
            "hold" => PhoneCommand::Hold {
                key: f.uint("key")?,
                ms: f.uint("ms")?,
            },
            "power" => PhoneCommand::Power,
            "telephone_on" => PhoneCommand::TelephoneOn,
            "power_tap" => PhoneCommand::PowerTap,
            "headset_button" => PhoneCommand::HeadsetButton,
            "plug" => PhoneCommand::Plug {
                connector: f.string("connector")?,
                accessory: f.string("accessory")?,
            },
            "sms" => PhoneCommand::Sms {
                from: f.string("from")?,
                text: f.string("text")?,
                flash: f.opt_boolean("flash")?.unwrap_or_default(),
            },
            "service" => PhoneCommand::Service {
                opens: f.boolean("opens")?,
                url: f.string("url")?,
                text: f.string("text")?,
            },
            "broadcast" => PhoneCommand::Broadcast {
                topic: f.uint("topic")?,
                text: f.string("text")?,
            },
            "smart" => PhoneCommand::Smart {
                from: f.string("from")?,
                kind: f.unit("kind", &Smart::ALL.map(|k| (k.name(), k)))?,
                content: f.string("content")?,
            },
            "position" => PhoneCommand::Position {
                from: f.string("from")?,
                allows: f.boolean("allows")?,
            },
            "call" => PhoneCommand::Call {
                from: f.string("from")?,
            },
            "hangup" => PhoneCommand::Hangup {
                from: f.opt_string("from")?.unwrap_or_default(),
            },
            "settings" => PhoneCommand::Settings {
                what: f.opt_unit("what", &SETTINGS_KINDS)?.unwrap_or_default(),
            },
            "mms_in" => PhoneCommand::MmsIn {
                from: f.string("from")?,
                subject: f.string("subject")?,
                text: f.string("text")?,
                picture: f.opt_string("picture")?,
                clips: f.opt_serde("clips")?.unwrap_or_default(),
            },
            "mail_in" => PhoneCommand::MailIn {
                from: f.string("from")?,
                subject: f.string("subject")?,
                text: f.string("text")?,
                files: f.opt_serde("files")?.unwrap_or_default(),
            },
            "sync_in" => PhoneCommand::SyncIn {
                files: f.serde("files")?,
                again: f.opt_boolean("again")?.unwrap_or_default(),
            },
            "ota_offer" => PhoneCommand::OtaOffer {
                jad: f.string("jad")?,
                jar: f.string("jar")?,
            },
            "pause" => PhoneCommand::Pause,
            "resume" => PhoneCommand::Resume,
            "run_for" => PhoneCommand::RunFor { ms: f.uint("ms")? },
            "full_speed" => PhoneCommand::FullSpeed { on: f.boolean("on")? },
            "links" => PhoneCommand::Links {
                fbus: f.string("fbus")?,
                ir: f.string("ir")?,
                log: f.boolean("log")?,
            },
            "save_snapshot" => PhoneCommand::SaveSnapshot {
                name: f.opt_string("name")?,
            },
            "load_snapshot" => PhoneCommand::LoadSnapshot {
                path: f.opt_string("path")?,
            },
            "screenshot" => PhoneCommand::Screenshot {
                scale: f.uint("scale")?,
            },
            "battery" => PhoneCommand::Battery {
                percent: f.opt_uint("percent")?,
            },
            "sensor" => PhoneCommand::Sensor {
                name: f.string("name")?,
                value: f.int("value")?,
            },
            "pose" => PhoneCommand::Pose { pose: f.uint("pose")? },
            "keep_sounds" => PhoneCommand::KeepSounds {
                count: f.uint("count")?,
            },
            "buzzer" => PhoneCommand::Buzzer {
                tone: f.unit("tone", &BUZZER_CHOICES)?,
            },
            "persist" => PhoneCommand::Persist,
            "finish_writing" => PhoneCommand::FinishWriting,
            "close" => PhoneCommand::Close,
            other => return Err(JsonError(format!("unknown variant `{other}` of `cmd`"))),
        })
    }
}
