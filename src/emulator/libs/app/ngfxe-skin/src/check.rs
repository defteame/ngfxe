// SPDX-License-Identifier: MPL-2.0

//! What is wrong with a package, in words that say what to fix ([`Report`]): a package is refused for an error and
//! shown with its notes. The format's check fills it ([`crate::v5::Package::check`], [`crate::v5::Folder::check`]), and
//! so does fitting a package to a phone's face ([`crate::v5::Package::fit`]).
//!
//! Each line also says where it points ([`Report::place_of`], a [`Place`]), its words unchanged: the look and view by
//! index in the package, a shape of the view by its kind and index in the view's list of that kind, and the field at
//! fault, as far as the line goes, so an editor's list of findings selects what each is about. A line about two shapes
//! (two keys sharing a pixel, a display placed twice) points at the later one; a line with no place is about the
//! package as a whole.

/// Errors (a package with any is refused) and notes (said, not refused), and where each points.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// What is wrong.
    pub errors: Vec<String>,
    /// What is worth saying.
    pub notes: Vec<String>,
    /// Where its lines point, each line given one by [`Report::error_at`] or [`Report::note_at`]
    /// ([`Report::place_of`]).
    pub places: Vec<(Line, Place)>,
    /// What the fit's notes are about, by the ids they name ([`Report::note_about`], [`Report::about_of`]), so that an
    /// app can say them in its own words.
    pub abouts: Vec<(Line, About)>,
}

/// What a note of the fit is about (the look is its [`Place`]'s): the ids it names, for an app that words it for people
/// with its own names for them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum About {
    /// The phone's keys no view of the look places, by name, in the face's order.
    Keys(Vec<String>),
    /// A display of the phone no view of the look places, by id.
    Display(String),
    /// A light of the phone no view of the look places, by id.
    Light(String),
    /// A pose of the phone the look has no front view of, by id.
    Pose(String),
    /// The look is a 3D model, which is not drawn.
    Model,
}

/// A line of a [`Report`]: an error or a note, by its index in [`Report::errors`] or [`Report::notes`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// The error of that index.
    Error(usize),
    /// The note of that index.
    Note(usize),
}

/// What a line of a [`Report`] is about, as far as the line goes: none of its parts, the package as a
/// whole.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    /// The look, by its index in the package.
    pub skin: Option<usize>,
    /// The view, by its index in its skin.
    pub view: Option<usize>,
    /// A shape of the view: what it is and its index in the view's list of that kind (the frame's: 0).
    pub shape: Option<(ShapeKind, usize)>,
    /// The field at fault, by its name in the manifest where the line points (`licence`, `picture`, `cutout`).
    pub field: Option<&'static str>,
}

/// What a shape of a view is (a [`Place`]'s `shape`), each kind in its own list: a key (`keys`), a cap of several keys
/// (`caps`), a light (`lights`), a move (`moves`), a screen (`screens`), a hole the cutout cuts
/// (`picture.cutout.holes`), the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeKind {
    /// A key.
    Key,
    /// A cap of several keys.
    Cap,
    /// A light.
    Light,
    /// A move to another pose.
    Move,
    /// A screen.
    Screen,
    /// A hole the cutout cuts.
    Hole,
    /// The view's frame.
    Frame,
}

impl Place {
    /// The skin `skin`.
    pub(crate) const fn skin(skin: usize) -> Place {
        Place {
            skin: Some(skin),
            view: None,
            shape: None,
            field: None,
        }
    }

    /// The view `view` of the skin `skin`.
    pub(crate) const fn view(skin: usize, view: usize) -> Place {
        Place {
            skin: Some(skin),
            view: Some(view),
            shape: None,
            field: None,
        }
    }

    /// The package's field `field`.
    pub(crate) const fn package(field: &'static str) -> Place {
        Place {
            skin: None,
            view: None,
            shape: None,
            field: Some(field),
        }
    }

    /// This place's shape `kind` of index `index`.
    pub(crate) const fn shape(self, kind: ShapeKind, index: usize) -> Place {
        Place {
            shape: Some((kind, index)),
            ..self
        }
    }

    /// This place's field `field`.
    pub(crate) const fn field(self, field: &'static str) -> Place {
        Place {
            field: Some(field),
            ..self
        }
    }
}

impl Report {
    /// No error.
    #[must_use]
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }

    /// An error.
    pub fn error(&mut self, e: impl Into<String>) {
        self.errors.push(e.into());
    }

    /// An error about `place`.
    pub fn error_at(&mut self, place: Place, e: impl Into<String>) {
        self.places.push((Line::Error(self.errors.len()), place));
        self.errors.push(e.into());
    }

    /// A note.
    pub fn note(&mut self, n: impl Into<String>) {
        self.notes.push(n.into());
    }

    /// A note about `place`.
    pub fn note_at(&mut self, place: Place, n: impl Into<String>) {
        self.places.push((Line::Note(self.notes.len()), place));
        self.notes.push(n.into());
    }

    /// A note about `place` that says `about`.
    pub fn note_about(&mut self, place: Place, about: About, n: impl Into<String>) {
        self.abouts.push((Line::Note(self.notes.len()), about));
        self.note_at(place, n);
    }

    /// Another report's errors and notes after this one's, each pointing where it did.
    pub fn extend(&mut self, other: Report) {
        let (errors, notes) = (self.errors.len(), self.notes.len());
        let moved = |line: Line| match line {
            Line::Error(i) => Line::Error(errors + i),
            Line::Note(i) => Line::Note(notes + i),
        };
        self.places
            .extend(other.places.into_iter().map(|(line, place)| (moved(line), place)));
        self.abouts
            .extend(other.abouts.into_iter().map(|(line, about)| (moved(line), about)));
        self.errors.extend(other.errors);
        self.notes.extend(other.notes);
    }

    /// What `line` is about, where it is a note of the fit that says ([`Report::note_about`]).
    #[must_use]
    pub fn about_of(&self, line: Line) -> Option<&About> {
        self.abouts.iter().find(|(l, _)| *l == line).map(|(_, a)| a)
    }

    /// Where `line` points: the package as a whole ([`Place::default`]) for a line given no place.
    #[must_use]
    pub fn place_of(&self, line: Line) -> Place {
        self.places
            .iter()
            .find(|(l, _)| *l == line)
            .map_or_else(Place::default, |(_, p)| *p)
    }

    /// The errors in one line (a refusal's words).
    #[must_use]
    pub fn why(&self) -> String {
        self.errors.join("; ")
    }
}
