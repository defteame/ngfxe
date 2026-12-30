// SPDX-License-Identifier: MPL-2.0

//! The registry: a machine's models by stable name, and the registry buffer they save into.
//!
//! **The buffer**: a `u32` section count, then per section a `u16` name length, the name, a `u32` version, a `u64`
//! payload length and the payload, all little-endian, in registration order.
//!
//! **A load refuses before touching any model**: an unknown, duplicated, truncated or trailing section, a model the
//! snapshot lacks (unless optional), or another version than the model's (or an older one it reads as its own,
//! [`Registry::register_reading`]). Then the models load **in registration order**, not file
//! order, since a model may re-derive state from an earlier one (the CPU's fetch window from the regions), and after
//! them the sections of options the machine is without ([`Registry::register_gone`]), which no save writes. Each visit
//! must consume its section exactly. Bad input is a refusal, never a panic.
//!
//! **The machine is not in the registry**, which keeps names and versions, not `(fn, self)` pointers. The machine
//! visits section `i` when asked ([`SectionSource`]): a `match` on the index, with split borrows the borrow checker
//! can see.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_emu_core::{ResultCode, Visit, VisitError, Visitor};

use crate::packed::{Packed, Packer, Room};
use crate::visitors::{Loader, Saver, Sizer};

/// A name must be shorter than this (40 bytes with a terminating NUL).
pub const NAME_MAX: usize = 40;
// a name a node composes or a machine writes whole always fits (`ngfxe_emu_core::section::SectionName`)
const _: () = assert!(ngfxe_emu_core::SectionName::MAX + 1 == NAME_MAX);
/// Entries a registry holds: two nodes' sections and the machine's. A UPP phone's machine registers 75 to 78 in the
/// LLE \[C: the held states of the shipped UPP builds, 21 December 2026\], so a board with a second node of as many
/// needs more than 128. Raising it moves no saved byte: the buffer writes only the sections registered.
pub const MAX_ENTRIES: usize = 256;

/// One registered section.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Entry {
    /// The stable name a section is found by.
    pub name: String,
    /// The model's version; a section written by another version is refused.
    pub version: u32,
    /// The oldest version whose sections the model reads as its own (the bytes the same); [`Entry::version`] for most.
    pub reads_from: u32,
    /// Whether a snapshot may lack it (the model then keeps the state it has).
    pub optional: bool,
}

/// A machine's sections, in registration (visit and load) order.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Registry {
    entries: Vec<Entry>,
    /// The sections a snapshot may hold though the machine has none, in the order a load gives them.
    gone: Vec<Entry>,
}

/// What the registry visits: the machine, section by section.
pub trait SectionSource {
    /// Visits section `index` (its registration index) with `v`.
    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor);

    /// A load gives section `index` of [`Registry::register_gone`]'s with `v`, after every registered one.
    fn visit_gone(&mut self, index: usize, v: &mut dyn Visitor) {
        v.fail(ResultCode::ErrInval, format!("no section {index} of an option"));
    }

    /// Called once every section has loaded, to re-derive what is not state: a restore resets the step's caches
    /// (`quiet_until`, the cached interrupt lines, `plain_until`) and the CPU re-derives its fetch window. Not called
    /// after a refusal.
    fn loaded(&mut self) {}
}

impl<F: FnMut(usize, &mut dyn Visitor)> SectionSource for F {
    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        self(index, v);
    }
}

/// A list of models, one per section in registration order (tests and small machines).
impl SectionSource for [&mut dyn Visit] {
    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        match self.get_mut(index) {
            Some(m) => m.visit(v),
            None => v.fail(ResultCode::ErrInval, format!("no model for section {index}")),
        }
    }
}

fn err(code: ResultCode, why: String) -> VisitError {
    VisitError { code, why }
}

/// Whether section `e` reads one saved by version `v`.
fn reads(e: &Entry, v: u32) -> Result<(), VisitError> {
    if (e.reads_from..=e.version).contains(&v) {
        return Ok(());
    }
    Err(err(
        ResultCode::ErrMismatch,
        format!(
            "'{}' was saved by version {v} of its model; this build's is {}",
            e.name, e.version
        ),
    ))
}

/// Loads section `e` from `payload`, saved by version `version`, which `visit` must read to its end.
fn load_one(e: &Entry, version: u32, payload: &[u8], visit: impl FnOnce(&mut dyn Visitor)) -> Result<(), VisitError> {
    let mut l = Loader::new(&e.name, payload).of_version(version);
    visit(&mut l);
    let left = l.remaining();
    if let Some(f) = l.into_error() {
        return Err(err(f.code, format!("loading {}: {}", e.name, f.why)));
    }
    if left != 0 {
        return Err(err(
            ResultCode::ErrFormat,
            format!(
                "loading {}: {} of its {} bytes were not read -- the visit and the section disagree",
                e.name,
                left,
                payload.len()
            ),
        ));
    }
    Ok(())
}

/// Where a buffer has each section: its payload's range and version, `None` for one it lacks.
type Found = Vec<Option<(core::ops::Range<usize>, u32)>>;

/// A section that refused a save.
fn unsaved(e: &Entry, f: &VisitError) -> VisitError {
    err(f.code, format!("saving {}: {}", e.name, f.why))
}

impl Registry {
    /// An empty registry.
    #[must_use]
    pub const fn new() -> Registry {
        Registry {
            entries: Vec::new(),
            gone: Vec::new(),
        }
    }

    /// The registered sections.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The index of section `name`.
    #[must_use]
    pub fn find(&self, name: &str) -> Option<usize> {
        self.entries.iter().position(|e| e.name == name)
    }

    /// Registers a model; returns its index.
    ///
    /// # Errors
    ///
    /// `ERR_INVAL` for an empty name, a name of [`NAME_MAX`] bytes or more, or a name already registered;
    /// `ERR_NOMEM` when [`MAX_ENTRIES`] are registered.
    pub fn register(&mut self, name: &str, version: u32) -> Result<usize, VisitError> {
        self.add(name, version, version, false)
    }

    /// Registers a model that reads the sections of versions `reads_from` to `version` as its own (a version raised
    /// where the saved bytes stayed the same, or whose visit asks [`Visitor::saved_version`]); `optional` as
    /// [`Registry::register_optional`].
    ///
    /// # Errors
    ///
    /// As [`Registry::register`], and `ERR_INVAL` for `reads_from` past `version`.
    pub fn register_reading(
        &mut self,
        name: &str,
        version: u32,
        reads_from: u32,
        optional: bool,
    ) -> Result<usize, VisitError> {
        if reads_from > version {
            return Err(err(
                ResultCode::ErrInval,
                format!("section '{name}' reads from version {reads_from}, past its own {version}"),
            ));
        }
        self.add(name, version, reads_from, optional)
    }

    /// Registers a model a snapshot may lack: an instrument the run may add at a restore, never a model of the
    /// machine.
    ///
    /// # Errors
    ///
    /// As [`Registry::register`].
    pub fn register_optional(&mut self, name: &str, version: u32) -> Result<usize, VisitError> {
        self.add(name, version, version, true)
    }

    /// Registers a section a snapshot may hold though the machine has none, an option's that it is without: no save
    /// writes it, and a load that finds it gives it to [`SectionSource::visit_gone`]. Returns its index there.
    ///
    /// # Errors
    ///
    /// As [`Registry::register`].
    pub fn register_gone(&mut self, name: &str, version: u32, reads_from: u32) -> Result<usize, VisitError> {
        let at = self.add(name, version, reads_from, true)?;
        let e = self.entries.remove(at);
        self.gone.push(e);
        Ok(self.gone.len() - 1)
    }

    fn add(&mut self, name: &str, version: u32, reads_from: u32, optional: bool) -> Result<usize, VisitError> {
        if name.is_empty() || name.len() >= NAME_MAX {
            return Err(err(
                ResultCode::ErrInval,
                format!("a section name must be 1..{NAME_MAX} bytes: '{name}'"),
            ));
        }
        if self.find(name).is_some() || self.gone.iter().any(|e| e.name == name) {
            return Err(err(
                ResultCode::ErrInval,
                format!("section '{name}' is registered twice"),
            ));
        }
        if self.entries.len() >= MAX_ENTRIES {
            return Err(err(
                ResultCode::ErrNomem,
                format!("the registry holds {MAX_ENTRIES} sections"),
            ));
        }
        self.entries.push(Entry {
            name: name.to_owned(),
            version,
            reads_from,
            optional,
        });
        Ok(self.entries.len() - 1)
    }

    /// Saves every section into one registry buffer.
    ///
    /// # Errors
    ///
    /// The first visit's failure, worded `"saving <name>: <why>"`.
    pub fn save<S: SectionSource + ?Sized>(&self, m: &mut S) -> Result<Vec<u8>, VisitError> {
        self.save_into(m, Vec::new())
    }

    /// How long [`Registry::save`]'s buffer would be, each section visited and nothing written: a machine that refuses the
    /// save refuses here.
    ///
    /// # Errors
    ///
    /// As [`Registry::save`].
    pub fn measure<S: SectionSource + ?Sized>(&self, m: &mut S) -> Result<usize, VisitError> {
        let mut len = 4;
        for (i, e) in self.entries.iter().enumerate() {
            let mut s = Sizer::new(&e.name);
            m.visit_section(i, &mut s);
            // the frame: the name's length, the name, the version, the payload's length
            len += 2 + e.name.len() + 4 + 8 + s.finish().map_err(|f| unsaved(e, &f))?;
        }
        Ok(len)
    }

    /// [`Registry::save`] in `buf`'s room: the same bytes, in place of those it held. A refusal drops the buffer.
    ///
    /// # Errors
    ///
    /// As [`Registry::save`].
    pub fn save_into<S: SectionSource + ?Sized>(&self, m: &mut S, buf: Vec<u8>) -> Result<Vec<u8>, VisitError> {
        self.framed(buf, |i, e, buf| {
            let mut s = Saver::appending(&e.name, buf);
            m.visit_section(i, &mut s);
            s.into_parts()
        })
    }

    /// [`Registry::save`] into `out`, in place of what it held: the same bytes, those of empty pages left out.
    ///
    /// # Errors
    ///
    /// As [`Registry::save`].
    pub fn save_packed<S: SectionSource + ?Sized>(&self, m: &mut S, out: Packed) -> Result<Packed, VisitError> {
        let mut out = self.framed(out, |i, e, out| {
            let mut s = Packer::appending(&e.name, out);
            m.visit_section(i, &mut s);
            s.into_parts()
        })?;
        out.trim();
        Ok(out)
    }

    /// Frames a registry buffer for every save ([`Registry::save`], [`record`](crate::schema::record)): the section
    /// count, then each section's name, version and length around the payload `visit` appends, in place of what `buf`
    /// held.
    /// `visit(index, entry, buf)` returns the buffer and the visit's first failure, if any.
    ///
    /// # Errors
    ///
    /// The first visit's failure, worded `"saving <name>: <why>"`.
    pub(crate) fn framed<B: Room>(
        &self,
        mut buf: B,
        mut visit: impl FnMut(usize, &Entry, B) -> (B, Option<VisitError>),
    ) -> Result<B, VisitError> {
        buf.empty();
        buf.put(&(self.entries.len() as u32).to_le_bytes());
        for (i, e) in self.entries.iter().enumerate() {
            buf.put(&(e.name.len() as u16).to_le_bytes());
            buf.put(e.name.as_bytes());
            buf.put(&e.version.to_le_bytes());
            let len_at = buf.written();
            buf.put(&[0u8; 8]);
            let start = buf.written();
            let (b, failed) = visit(i, e, buf);
            buf = b;
            if let Some(f) = failed {
                return Err(unsaved(e, &f));
            }
            let len = (buf.written() - start) as u64;
            buf.patch(len_at, &len.to_le_bytes());
        }
        Ok(buf)
    }

    /// Loads every section from a registry buffer, by the module's rules. A refusal after the first model loaded can
    /// leave the machine partly restored: the caller must not run it.
    ///
    /// # Errors
    ///
    /// The refusal, with its code and text.
    pub fn load<S: SectionSource + ?Sized>(&self, m: &mut S, input: &[u8]) -> Result<(), VisitError> {
        let (found, gone) = self.find_all(input)?;
        for (i, (e, at)) in self.entries.iter().zip(found).enumerate() {
            if let Some((range, version)) = at {
                load_one(e, version, &input[range], |v| m.visit_section(i, v))?;
            }
        }
        for (i, (e, at)) in self.gone.iter().zip(gone).enumerate() {
            if let Some((range, version)) = at {
                load_one(e, version, &input[range], |v| m.visit_gone(i, v))?;
            }
        }
        m.loaded();
        Ok(())
    }

    /// Checks a registry buffer against this registry without loading anything: every refusal
    /// [`Registry::load`] makes before it touches a model. Returns, per entry, the payload's range and version
    /// (`None` for an absent optional section).
    ///
    /// # Errors
    ///
    /// The refusal, with its code and text.
    #[allow(clippy::type_complexity)]
    pub fn index(&self, input: &[u8]) -> Result<Vec<Option<(core::ops::Range<usize>, u32)>>, VisitError> {
        Ok(self.find_all(input)?.0)
    }

    /// [`Registry::index`], and the same of the sections the machine is without ([`Registry::register_gone`]).
    fn find_all(&self, input: &[u8]) -> Result<(Found, Found), VisitError> {
        let mut found: Found = vec![None; self.entries.len()];
        let mut gone: Found = vec![None; self.gone.len()];
        for s in Framing::new(input) {
            let s = s?;
            let of = |all: &[Entry]| all.iter().position(|e| e.name.as_bytes() == s.name);
            let at = match (of(&self.entries), of(&self.gone)) {
                (Some(i), _) => &mut found[i],
                (None, Some(i)) => &mut gone[i],
                (None, None) => {
                    return Err(err(
                        ResultCode::ErrMismatch,
                        format!(
                            "the snapshot has a section '{}' this machine has no model for",
                            s.name_lossy()
                        ),
                    ));
                }
            };
            if at.is_some() {
                return Err(err(
                    ResultCode::ErrFormat,
                    format!("section '{}' appears twice", s.name_lossy()),
                ));
            }
            *at = Some((s.range, s.version));
        }
        for (i, e) in self.entries.iter().enumerate() {
            match &found[i] {
                None if e.optional => {}
                None => {
                    return Err(err(
                        ResultCode::ErrMismatch,
                        format!("this machine has a model '{}' the snapshot does not carry", e.name),
                    ));
                }
                Some((_, v)) => reads(e, *v)?,
            }
        }
        for (e, at) in self.gone.iter().zip(&gone) {
            if let Some((_, v)) = at {
                reads(e, *v)?;
            }
        }
        Ok((found, gone))
    }
}

/// One section of a registry buffer, as [`Framing`] finds it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Framed<'a> {
    /// Its index in the buffer.
    pub index: u32,
    /// Its name, as it is compared: the bytes up to the first NUL.
    pub name: &'a [u8],
    /// Its version.
    pub version: u32,
    /// Its payload's range in the buffer.
    pub range: core::ops::Range<usize>,
}

impl Framed<'_> {
    /// The name for messages: the bytes up to the NUL.
    #[must_use]
    pub fn name_lossy(&self) -> String {
        String::from_utf8_lossy(self.name).into_owned()
    }
}

/// Walks a registry buffer's sections, checking each frame; a final item refuses trailing bytes. Needs no machine.
#[derive(Clone, Debug)]
pub struct Framing<'a> {
    input: &'a [u8],
    pos: usize,
    k: u32,
    n: u32,
    done: bool,
}

impl<'a> Framing<'a> {
    /// Walks `input`.
    #[must_use]
    pub fn new(input: &'a [u8]) -> Framing<'a> {
        Framing {
            input,
            pos: 0,
            k: 0,
            n: 0,
            done: false,
        }
    }

    fn le_at(&self, at: usize, width: usize) -> u64 {
        let mut x = 0u64;
        for i in 0..width {
            x |= u64::from(self.input[at + i]) << (8 * i);
        }
        x
    }
}

impl<'a> Iterator for Framing<'a> {
    type Item = Result<Framed<'a>, VisitError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let in_len = self.input.len();
        if self.pos == 0 && self.k == 0 && self.n == 0 {
            if in_len < 4 {
                self.done = true;
                return Some(Err(err(ResultCode::ErrFormat, "no section count".into())));
            }
            self.n = self.le_at(0, 4) as u32;
            self.pos = 4;
        }
        if self.k == self.n {
            self.done = true;
            if self.pos != in_len {
                return Some(Err(err(
                    ResultCode::ErrFormat,
                    format!("{} bytes after the last section", in_len - self.pos),
                )));
            }
            return None;
        }
        let k = self.k;
        if in_len - self.pos < 2 {
            self.done = true;
            return Some(Err(err(ResultCode::ErrFormat, format!("section {k} is cut short"))));
        }
        let nl = self.le_at(self.pos, 2) as usize;
        self.pos += 2;
        if nl == 0 || nl >= NAME_MAX || in_len - self.pos < nl + 12 {
            self.done = true;
            return Some(Err(err(ResultCode::ErrFormat, format!("section {k} has a bad name"))));
        }
        let raw = &self.input[self.pos..self.pos + nl];
        let name = raw.split(|&b| b == 0).next().unwrap_or(raw);
        self.pos += nl;
        let version = self.le_at(self.pos, 4) as u32;
        self.pos += 4;
        let len = self.le_at(self.pos, 8);
        self.pos += 8;
        let left = (in_len - self.pos) as u64;
        if len > left {
            self.done = true;
            return Some(Err(err(
                ResultCode::ErrFormat,
                format!(
                    "section {} runs past the end of the snapshot",
                    String::from_utf8_lossy(name)
                ),
            )));
        }
        let range = self.pos..self.pos + len as usize;
        self.pos = range.end;
        self.k += 1;
        Some(Ok(Framed {
            index: k,
            name,
            version,
            range,
        }))
    }
}
