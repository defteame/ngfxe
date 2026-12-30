// SPDX-License-Identifier: MPL-2.0

//! Where a phone's files lie, by its folders: the folders' names as a person reads them, the folders a file came into
//! from the camera or from someone else, the Gallery, the Java apps' folders and the message store.
//!
//! The phones' own names decide, never a product: the FileManager's folders have the same few names on every build
//! \[C:run: the folder trees of the 6220, 6610i, 7250i, 5140 and 3220 dies\], and the by-path file system of the Series
//! 40 2nd Edition (the 3220's Gallery) names its folders by aliases (`predefgallery/predefphotos`). A Series 60 phone (the
//! 7610, the 6600) has no Gallery folder: a person's files lie in `Nokia/Images` and its like, which its File manager shows
//! by names of its own, on the memory card too ([`on_series60`]). On a communicator and on the 7710 they lie in *My files*,
//! which the one names so on its drive and the other `Mydocs`, and the card's folders have no other names
//! ([`on_my_files`]).

use ngfxe_app_proto::protocol::{AppKind, FileFrom};
use ngfxe_media::names::display_name;
use ngfxe_media::{Class, Kind};

/// The aliases of the by-path file system's predefined folders, with their names in the phone's own menus.
const ALIASES: [(&str, &str); 17] = [
    ("predefgallery", "Gallery"),
    ("predefphotos", "Images"),
    ("predefvideos", "Video clips"),
    ("predefmusic", "Music files"),
    ("predefgraphics", "Graphics"),
    ("predefclipart", "Clip-arts"),
    ("predefcliparts", "Clip-arts"),
    ("predeftones", "Tones"),
    ("predefrecordings", "Recordings"),
    ("predefthemes", "Themes"),
    ("predeffilereceived", "Received files"),
    ("predeffilerecieved", "Received files"),
    ("predefreceived", "Received files"),
    ("predefmessages", "Messages"),
    ("predefjava", "java"),
    ("predefplaylist", "Playlists"),
    ("predefhiddenfolder", "Hidden"),
];

/// The phone's own name of a predefined folder a person names by its menu name (`Music files`: `predefmusic`), any case;
/// a name that is already the phone's, or no predefined folder's, as it is. Where two aliases share a menu name the first
/// is given: name such a folder by the phone's own name.
#[must_use]
pub fn alias_of(name: &str) -> &str {
    ALIASES
        .iter()
        .find(|(alias, words)| alias.eq_ignore_ascii_case(name) || words.eq_ignore_ascii_case(name))
        .map_or(name, |(alias, _)| alias)
}

/// A folder's name for a person: a predefined folder's by its menu name, else its own, its hidden characters left out.
#[must_use]
pub fn shown(name: &str) -> String {
    ALIASES
        .iter()
        .find(|(alias, _)| alias.eq_ignore_ascii_case(name))
        .map_or_else(|| display_name(name), |(_, words)| (*words).to_owned())
}

/// The folders of a Series 60 phone's `Nokia`, and of its memory card, with the names its File manager gives them \[C:run:
/// the 7610 and the 6600 in English\].
const SERIES60: [(&str, &str); 6] = [
    ("Images", "Images"),
    ("Sounds", "Sound clips"),
    ("Videos", "Video clips"),
    ("Games", "Games"),
    ("Installs", "Installed files"),
    ("Others", "Other"),
];

/// The folder the files at the top of a Series 60 phone's own memory are listed in.
pub const PHONE_MEMORY: &str = "Phone memory";
/// The folder the other Symbian OS phones keep a person's files in, as they show it, whatever its name on the drive.
const MY_FILES: &str = "My files";
/// The folder a Series 60 phone's installed Java apps are listed in.
pub const JAVA_APPS: &str = "Java apps";

/// The names `folder` (its raw names from the top) of a Series 60 phone is shown by: as the phone's File manager shows it,
/// which begins inside `Nokia`. The card's are under [`CARD`].
#[must_use]
pub fn on_series60(folder: &[String]) -> Vec<String> {
    let named = |rest: &[String]| -> Vec<String> {
        let (first, more) = rest.split_first().map_or((None, rest), |(f, more)| (Some(f), more));
        let first = first.map(|f| {
            let known = SERIES60.iter().find(|(raw, _)| raw.eq_ignore_ascii_case(f));
            known.map_or_else(|| display_name(f), |(_, words)| (*words).to_owned())
        });
        first.into_iter().chain(more.iter().map(|f| display_name(f))).collect()
    };
    match folder {
        // of the system's folder there, only installed apps are listed
        [card, top, ..] if card == CARD && top.eq_ignore_ascii_case("System") => {
            vec![CARD.to_owned(), JAVA_APPS.to_owned()]
        }
        [card, rest @ ..] if card == CARD => std::iter::once(CARD.to_owned()).chain(named(rest)).collect(),
        [top] if top.eq_ignore_ascii_case("Nokia") => vec![PHONE_MEMORY.to_owned()],
        [] => vec![PHONE_MEMORY.to_owned()],
        [top, rest @ ..] if top.eq_ignore_ascii_case("Nokia") => named(rest),
        [top, rest @ ..] if top.eq_ignore_ascii_case("Mydocs") => std::iter::once(MY_FILES.to_owned())
            .chain(rest.iter().map(|f| display_name(f)))
            .collect(),
        _ if place(folder) == Place::Java => vec![JAVA_APPS.to_owned()],
        _ => folder.iter().map(|f| display_name(f)).collect(),
    }
}

/// The same of a Symbian OS phone that is no Series 60 one: its File manager shows the card's folders by the names they have
/// there \[C:run: `Sounds` on the 7710\].
#[must_use]
pub fn on_my_files(folder: &[String]) -> Vec<String> {
    match folder {
        [card, top, ..] if card == CARD && !top.eq_ignore_ascii_case("System") => {
            folder.iter().map(|f| display_name(f)).collect()
        }
        _ => on_series60(folder),
    }
}

/// What a folder of the phone is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// In the Gallery.
    Gallery,
    /// In the Java apps' folders.
    Java,
    /// In the message store: its files' names hold the senders' numbers.
    Messages,
    /// On the memory card, under [`CARD`]: the reader says so, whatever the folders' names.
    Card,
    /// Anywhere else.
    Other,
}

/// The folder a memory card's files are listed in.
pub const CARD: &str = "Memory card";

/// The names of `folder` as [`shown`] gives them, lower case.
fn plain(folder: &[String]) -> Vec<String> {
    folder.iter().map(|f| shown(f).to_lowercase()).collect()
}

/// What `folder` (its raw names from the top) is for.
#[must_use]
pub fn place(folder: &[String]) -> Place {
    let names = plain(folder);
    match names.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["gallery", ..] => Place::Gallery,
        // the second is where a Series 60 phone installs them
        ["java", ..] | ["system", "midlets", ..] => Place::Java,
        ["messages", ..] => Place::Messages,
        _ => Place::Other,
    }
}

/// Which of the phone's lists the app in `folder` (its raw names from the top) is in: its games or its applications. An
/// e-mail program lies in a folder of its own, in neither \[C:run: the same dies\], and outside their Java folders nothing
/// says.
#[must_use]
pub fn app(folder: &[String]) -> Option<AppKind> {
    let names = plain(folder);
    match names.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["java", "games", ..] => Some(AppKind::Game),
        ["java", "applications", ..] => Some(AppKind::App),
        _ => None,
    }
}

/// Whether `folder` (its raw names from the top) is one app's own, in the phone's lists of games and applications: what
/// the phone's own *Delete* takes whole. Its e-mail program, beside those, is in no such list.
#[must_use]
pub fn one_app(folder: &[String]) -> bool {
    matches!(
        plain(folder).iter().map(String::as_str).collect::<Vec<_>>().as_slice(),
        ["java", "games" | "applications", _]
    )
}

/// Whether the file `name` of `folder` is a part of the list of its apps that a phone keeps beside their files, with each
/// one's name, its files' numbers and what it may do. The phone takes an app off it in its own *Delete*; one deleted over
/// the cable stays on it at least until the phone starts again, and the next of its name from the air is taken for a newer
/// version of it \[C:run: the 5140's 03.17 and the 3220's 06.22; the 6220, the 6610i and the 7250i have none\].
#[must_use]
pub fn list_of_apps(folder: &[String], name: &str) -> bool {
    // a letter no one types stands between its words
    let letters: String = name.chars().filter(char::is_ascii).collect();
    plain(folder) == ["hidden"] && letters.to_ascii_lowercase().starts_with("javamidletreg")
}

/// Where the files of `folder` (its raw names from the top) came from, where its name says.
#[must_use]
pub fn from(folder: &[String]) -> Option<FileFrom> {
    let names = plain(folder);
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    match names.as_slice() {
        // the camera's pictures ("Images" on the second generation of these builds, "Photos" on the first) and clips
        ["gallery", "images" | "photos" | "video clips", ..] => Some(FileFrom::Camera),
        ["gallery", "received files" | "received", ..] | ["received files" | "received", ..] => {
            Some(FileFrom::Received)
        }
        _ => None,
    }
}

/// Whether a file of `folder` (its raw names from the top) is a person's own folder's: the camera's pictures, the
/// recordings and what others sent. An image brought in from elsewhere, a used phone's, has its user's files there; a
/// factory die can have its own (the 3100's pictures, in Gallery › Images \[C:run: its two dies\]), so a phone made from
/// one counts the die's files as pre-built wherever they are (`reader::MadeFrom`). On a Series 60 phone's drive every folder
/// is the person's: what came with it is in its ROM, but for a few pictures.
#[must_use]
pub fn own(folder: &[String]) -> bool {
    let names = plain(folder);
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    matches!(
        names.as_slice(),
        [
            "gallery",
            "images" | "photos" | "recordings" | "received files" | "received",
            ..
        ] | ["received files" | "received", ..]
            | ["nokia" | "my files" | "mydocs", ..]
            | ["system", "midlets", ..]
    )
}

/// The folder of its memory card a phone that sorts the card itself has for files of `kind`, by its name on the card;
/// `None`: the card's top, where the phone's file manager shows an app and any other file at once \[C:run: the 7610 and
/// the 6600 make `Images`, `Sounds`, `Videos` and `Others` on a card\].
#[must_use]
pub const fn card_home(kind: Kind) -> Option<&'static str> {
    match kind.class() {
        Class::Picture => Some("Images"),
        Class::Sound => Some("Sounds"),
        Class::Video => Some("Videos"),
        Class::App | Class::Theme | Class::Message | Class::Card | Class::Text | Class::Other => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(path: &str) -> Vec<String> {
        path.split('/').filter(|p| !p.is_empty()).map(str::to_owned).collect()
    }

    #[test]
    fn the_camera_s_folder_and_the_received_one_are_known_by_either_file_system_s_names() {
        for (path, want) in [
            ("Gallery/Images", Some(FileFrom::Camera)),
            ("Gallery/Photos/Holiday", Some(FileFrom::Camera)),
            ("predefgallery/predefphotos", Some(FileFrom::Camera)),
            ("Gallery/Received files", Some(FileFrom::Received)),
            ("Received files", Some(FileFrom::Received)),
            ("Gallery/Graphics", None),
            ("Images", None),
            ("", None),
        ] {
            assert_eq!(from(&f(path)), want, "{path}");
        }
    }

    #[test]
    fn what_the_person_made_is_theirs_by_its_folder() {
        for (path, want) in [
            ("Gallery/Images", true),
            ("Gallery/Recordings", true),
            ("predefgallery/predefreceived", true),
            ("Received files", true),
            ("Gallery/Graphics", false),
            ("Gallery/Video clips", false),
            ("java/games/Snake", false),
            ("Nokia/Images", true),
            ("My files/Downloaded", true),
            ("Mydocs", true),
            ("System/MIDlets/[1013f50e]", true),
            ("", false),
        ] {
            assert_eq!(own(&f(path)), want, "{path}");
        }
    }

    /// The predefined folders with a name here are the ones a menu names; any other is the phone's, with all in it.
    #[test]
    fn a_predefined_folder_no_menu_names_is_the_phone_s_with_all_in_it() {
        use ngfxe_app_proto::protocol::predefined::{NAMED, unnamed};
        assert_eq!(ALIASES.map(|(alias, _)| alias), NAMED);
        for (path, want) in [
            ("predefgallery/predefthemeactive/themes_setup2", true),
            ("predefgallery/predefthemepreview", true),
            ("predefgallery/predefgraphics/Holiday", false),
            ("predefgallery/PredefPhotos", false),
            ("Gallery/Images/Holiday", false),
        ] {
            assert_eq!(unnamed(&f(path)), want, "{path}");
        }
    }

    /// The folders a Symbian OS phone keeps for the kinds are the ones named here, and stay; what is in them, and beside
    /// them in the person's own folder, is a person's. The card's folders are told by their own flag.
    #[test]
    fn a_symbian_phone_s_own_folders_stay() {
        use ngfxe_app_proto::protocol::series60::{KINDS, is_persons, stays};
        assert_eq!(SERIES60.map(|(raw, _)| raw), KINDS);
        for (path, theirs, stay) in [
            ("Nokia", true, true),
            ("nokia/images", true, true),
            ("Nokia/Others", true, true),
            ("Nokia/Trip", true, false),
            ("Nokia/Images/Trip", true, false),
            ("Nokia/Images/Images", true, false),
            ("NokiaX/Images", false, false),
            ("System/Data", false, false),
            ("Memory card/Nokia", false, false),
            ("Memory card/Nokia/Images", false, false),
            ("Nokia/../System", false, false),
            ("Nokia/Images\\..\\..\\System", false, false),
            ("My files", true, true),
            ("My files/Sound clips", true, true),
            ("My files/Sounds", true, false),
            ("my files/Images/Trip", true, false),
            ("Mydocs/downloaded", true, true),
            ("Mydocs/Trip", true, false),
            ("Mydocs/../System", false, false),
            ("temp", false, false),
            ("", false, false),
        ] {
            assert_eq!((is_persons(&f(path)), stays(&f(path))), (theirs, stay), "{path}");
        }
    }

    #[test]
    fn an_app_is_a_game_by_its_folder() {
        for (path, want) in [
            ("java/games/Snake", Some(AppKind::Game)),
            ("predefjava/Games", Some(AppKind::Game)),
            ("java/applications/Converter", Some(AppKind::App)),
            ("java/email/Mail", None),
            ("Gallery/Received files", None),
            ("games", None),
        ] {
            assert_eq!(app(&f(path)), want, "{path}");
        }
    }

    #[test]
    fn a_folder_s_place_is_its_top_folder_s() {
        for (path, want) in [
            ("Gallery", Place::Gallery),
            ("predefgallery/predeftones", Place::Gallery),
            ("java/games/Snake", Place::Java),
            ("Messages/INBOX", Place::Messages),
            ("predefmessages/predefinbox", Place::Messages),
            ("PBookImg", Place::Other),
            ("System/MIDlets/[1013f50e]", Place::Java),
            ("System/Data", Place::Other),
            ("Nokia/Images", Place::Other),
            ("", Place::Other),
        ] {
            assert_eq!(place(&f(path)), want, "{path}");
        }
    }

    #[test]
    fn a_card_s_file_goes_where_the_phone_looks_for_its_kind() {
        for (kind, want) in [
            (Kind::Jpeg, Some("Images")),
            (Kind::Wbmp, Some("Images")),
            (Kind::NokiaPicture, Some("Images")),
            (Kind::Midi, Some("Sounds")),
            (Kind::Aac, Some("Sounds")),
            (Kind::ThreeGp, Some("Videos")),
            (Kind::Jar, None),
            (Kind::Sis, None),
            (Kind::Unknown, None),
        ] {
            assert_eq!(card_home(kind), want, "{kind:?}");
        }
    }

    #[test]
    fn a_folder_s_hidden_characters_are_not_shown() {
        assert_eq!(shown("a\u{202E}gpj"), "agpj");
        assert_eq!(shown("predefGallery"), "Gallery");
    }

    #[test]
    fn a_series_60_phone_s_folders_are_named_as_its_file_manager_names_them() {
        for (path, want) in [
            ("Nokia/Images", "Images"),
            ("Nokia/Sounds/Digital", "Sound clips/Digital"),
            ("nokia/videos", "Video clips"),
            ("Nokia/Installs", "Installed files"),
            ("Nokia/Others/Sounds", "Other/Sounds"),
            ("Nokia/Trip", "Trip"),
            ("Nokia", "Phone memory"),
            ("My files/Images/Trip", "My files/Images/Trip"),
            ("Mydocs", "My files"),
            ("Mydocs/Sounds", "My files/Sounds"),
            ("", "Phone memory"),
            ("System/MIDlets/[1013f50e]", "Java apps"),
            ("Tools/Images", "Tools/Images"),
            ("Memory card", "Memory card"),
            ("Memory card/Sounds/Trip", "Memory card/Sound clips/Trip"),
            ("Memory card/Nokia/Sounds", "Memory card/Nokia/Sounds"),
            ("Memory card/System/MIDlets/[1013f50e]", "Memory card/Java apps"),
        ] {
            assert_eq!(on_series60(&f(path)), f(want), "{path}");
        }
        for (path, want) in [
            ("Mydocs/Sound clips", "My files/Sound clips"),
            ("Memory card", "Memory card"),
            ("Memory card/Sounds/Trip", "Memory card/Sounds/Trip"),
            ("Memory card/System/MIDlets/[1013f50e]", "Memory card/Java apps"),
        ] {
            assert_eq!(on_my_files(&f(path)), f(want), "{path}");
        }
        // the other phones' cards keep their folders' own names
        assert_eq!(shown("Videos"), "Videos");
    }
}
