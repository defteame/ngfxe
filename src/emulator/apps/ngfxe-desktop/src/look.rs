// SPDX-License-Identifier: MPL-2.0

//! The window's look (`docs/architecture/apps.md#the-desktop-app`): it opens in the page's last theme, dark at first;
//! its title bar, background and title follow the page; the choice is kept in [`FILE`] in the configuration folder.
//! The window's background is the page's own, so WebView2 shows no white flash before a dark page paints.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use tauri::window::Color;
use tauri::{Manager, Runtime, Theme, WebviewWindow, WebviewWindowBuilder};

/// The file the choice is kept in.
pub(crate) const FILE: &str = "window.toml";

/// The page's background in each mode: the default theme's `--background` in sRGB, generated from the theme
/// (`ground.rs`, by `@ngfxe/ui-tokens`' `npm run gen`).
use crate::ground::{DARK, LIGHT};

/// The background for a dark or a light page.
pub(crate) fn ground(dark: bool) -> Color {
    if dark { DARK } else { LIGHT }
}

/// The page's colour mode (`@ngfxe/ui-kit`'s `MODES`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    Dark,
    Light,
    /// The system's.
    System,
}

impl Choice {
    /// A mode by its name.
    pub(crate) fn parse(name: &str) -> Option<Choice> {
        match name {
            "dark" => Some(Choice::Dark),
            "light" => Some(Choice::Light),
            "system" => Some(Choice::System),
            _ => None,
        }
    }

    /// Its name, as the page and the file write it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Choice::Dark => "dark",
            Choice::Light => "light",
            Choice::System => "system",
        }
    }

    /// The window's theme; none follows the system.
    pub(crate) fn window(self) -> Option<Theme> {
        match self {
            Choice::Dark => Some(Theme::Dark),
            Choice::Light => Some(Theme::Light),
            Choice::System => None,
        }
    }

    /// Whether the page shows dark; none for *system*, which only the window knows.
    pub(crate) fn dark(self) -> Option<bool> {
        match self {
            Choice::Dark => Some(true),
            Choice::Light => Some(false),
            Choice::System => None,
        }
    }
}

/// The choice in a file's `text` (`theme = "…"`), if any.
pub(crate) fn from_text(text: &str) -> Option<Choice> {
    text.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        if key.trim() == "theme" {
            Choice::parse(value.trim().trim_matches('"'))
        } else {
            None
        }
    })
}

/// The file's text for a choice.
pub(crate) fn to_text(choice: Choice) -> String {
    format!("theme = \"{}\"\n", choice.name())
}

/// The choice kept in the folder `dir`, if any.
pub(crate) fn read(dir: &Path) -> Option<Choice> {
    std::fs::read_to_string(dir.join(FILE))
        .ok()
        .as_deref()
        .and_then(from_text)
}

/// Keeps a choice in the folder `dir`, creating it if needed. Written through a temporary file and a rename, so a write
/// cut short leaves the last choice.
fn keep(dir: &Path, choice: Choice) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let part = dir.join(format!("{FILE}.part"));
    std::fs::write(&part, to_text(choice))?;
    std::fs::rename(&part, dir.join(FILE))
}

/// The window's title: the page's, then the program's name. The page's alone where it already starts or ends with the
/// name as a word (a phone switched on from an image is *ngfxe -- Nokia 6220 … -- DSP: …*); the name alone for a page
/// with no title.
pub(crate) fn title(page: &str, program: &str) -> String {
    let page = page.trim();
    if page.is_empty() {
        program.to_owned()
    } else if page == program
        || page.strip_prefix(program).is_some_and(|rest| rest.starts_with(' '))
        || page.strip_suffix(program).is_some_and(|rest| rest.ends_with(' '))
    {
        page.to_owned()
    } else {
        format!("{page} — {program}")
    }
}

/// The window's look: where the choice is kept, the kept choice, and what shows now.
pub(crate) struct Look {
    /// The configuration folder (none: nothing is kept).
    dir: Option<PathBuf>,
    /// The choice in [`FILE`], as last read or written.
    kept: Mutex<Option<Choice>>,
    /// The page's choice now and whether it shows dark.
    now: Mutex<(Choice, bool)>,
}

impl Look {
    /// The look the window starts in: the choice kept in `dir`, else dark.
    pub(crate) fn start(dir: Option<PathBuf>) -> Look {
        let kept = dir.as_deref().and_then(read);
        let choice = kept.unwrap_or(Choice::Dark);
        Look {
            dir,
            kept: Mutex::new(kept),
            now: Mutex::new((choice, choice.dark().unwrap_or(true))),
        }
    }

    /// The page's choice now and whether it shows dark.
    pub(crate) fn now(&self) -> (Choice, bool) {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The window to build in this look: its theme, its background (for *system*, hidden until [`Look::shown`]), its
    /// title the page's with `program`'s name.
    pub(crate) fn window<'a, R: Runtime, M: Manager<R>>(
        &self,
        b: WebviewWindowBuilder<'a, R, M>,
        program: &'static str,
    ) -> WebviewWindowBuilder<'a, R, M> {
        let (choice, _) = self.now();
        let b = b.theme(choice.window()).on_document_title_changed(move |w, page| {
            let _ = w.set_title(&title(&page, program));
        });
        match choice.dark() {
            Some(dark) => b.background_color(ground(dark)),
            None => b.visible(false),
        }
    }

    /// The window built: for *system*, its background set from the system's theme, then shown.
    pub(crate) fn shown<R: Runtime>(&self, w: &WebviewWindow<R>) {
        let (choice, _) = self.now();
        if choice.dark().is_some() {
            return;
        }
        let dark = !matches!(w.theme(), Ok(Theme::Light));
        *self.now.lock().unwrap_or_else(PoisonError::into_inner) = (choice, dark);
        let _ = w.set_background_color(Some(ground(dark)));
        let _ = w.show();
    }

    /// The page's theme (`window_theme`): the window's title bar and background follow; a new choice is kept.
    ///
    /// # Errors
    /// A choice that is none of the three.
    pub(crate) fn told<R: Runtime>(&self, w: &WebviewWindow<R>, theme: &str, dark: bool) -> Result<(), String> {
        let choice = Choice::parse(theme).ok_or_else(|| format!("{theme}: a theme is dark, light or system"))?;
        let _ = w.set_theme(choice.window());
        let _ = w.set_background_color(Some(ground(dark)));
        *self.now.lock().unwrap_or_else(PoisonError::into_inner) = (choice, dark);
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if *kept != Some(choice)
            && let Some(dir) = &self.dir
            && keep(dir, choice).is_ok()
        {
            *kept = Some(choice);
        }
        Ok(())
    }

    /// What the window shows, for the test host: its title, its theme (*system* resolved), the page's choice, whether
    /// it is dark, the kept choice, the page's size (logical pixels).
    #[cfg(feature = "test-host")]
    pub(crate) fn facts<R: Runtime>(&self, w: &WebviewWindow<R>) -> serde_json::Value {
        let (choice, dark) = self.now();
        let size = w
            .inner_size()
            .ok()
            .zip(w.scale_factor().ok())
            .map(|(s, f)| s.to_logical::<f64>(f));
        serde_json::json!({
            "title": w.title().ok(),
            "theme": w.theme().ok().map(|t| if t == Theme::Dark { "dark" } else { "light" }),
            "choice": choice.name(),
            "dark": dark,
            "kept": self.dir.as_deref().and_then(read).map(Choice::name),
            "size": size.map(|s| [s.width.round(), s.height.round()]),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_choice_reads_back_and_anything_else_is_none() {
        for c in [Choice::Dark, Choice::Light, Choice::System] {
            assert_eq!(from_text(&to_text(c)), Some(c));
            assert_eq!(Choice::parse(c.name()), Some(c));
        }
        assert_eq!(from_text("theme = 'dark'"), None);
        assert_eq!(from_text("theme = \"blue\"\n"), None);
        assert_eq!(from_text("# theme\nother = 1\n"), None);
        assert_eq!(from_text(""), None);
        assert_eq!(from_text("  theme=\"light\"  "), Some(Choice::Light));
        // a file with an older header
        let old = "# ngfxe: the window's theme as the page last chose it -- dark, light or system -- so that the window \
                   opens in it. The window writes this file.\ntheme = \"light\"\n";
        assert_eq!(from_text(old), Some(Choice::Light));
    }

    #[test]
    fn the_choice_is_kept_and_a_first_start_is_dark() {
        let dir = std::env::temp_dir().join(format!("ngfxe_desktop_look_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(read(&dir), None);
        let look = Look::start(Some(dir.clone()));
        assert_eq!(look.now(), (Choice::Dark, true));
        keep(&dir, Choice::System).expect("kept");
        assert_eq!(read(&dir), Some(Choice::System));
        assert_eq!(Look::start(Some(dir.clone())).now().0, Choice::System);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_window_theme_and_ground_follow_the_choice() {
        assert_eq!(Choice::Dark.window(), Some(Theme::Dark));
        assert_eq!(Choice::Light.window(), Some(Theme::Light));
        assert_eq!(Choice::System.window(), None);
        assert_eq!(Choice::System.dark(), None);
        assert_eq!(ground(true), DARK);
        assert_eq!(ground(false), LIGHT);
        // the default theme's background (`#0e0e0e`, `#fafafa`), not WebView2's white
        assert_eq!(DARK, Color(14, 14, 14, 255));
        assert_eq!(LIGHT, Color(250, 250, 250, 255));
    }

    #[test]
    fn the_firmware_studios_look_is_the_same_code() {
        let (path, text) = crate::tests::studio("look.rs");
        let text = text.replace("use super::ground::", "use crate::ground::");
        assert_eq!(
            crate::tests::code_of(&text, "use std::", false),
            crate::tests::code_of(include_str!("look.rs"), "use std::", false),
            "{}",
            path.display()
        );
    }

    #[test]
    fn the_title_is_the_page_s_then_the_program_s() {
        assert_eq!(title("ngfxe", "ngfxe"), "ngfxe");
        assert_eq!(title("  ", "ngfxe"), "ngfxe");
        // a title that names the program already
        let image = "ngfxe -- Demo phone (AB-12) -- DSP: HLE";
        assert_eq!(title(image, "ngfxe"), image);
        assert_eq!(title("Demo phone — ngfxe", "ngfxe"), "Demo phone — ngfxe");
        assert_eq!(title("ngfxe-fw-studio", "ngfxe"), "ngfxe-fw-studio — ngfxe");
        assert_eq!(title("Demo phone — DSP: LLE", "ngfxe"), "Demo phone — DSP: LLE — ngfxe");
    }
}
