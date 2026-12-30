// SPDX-License-Identifier: MPL-2.0

//! The four visitors: [`Saver`], [`Loader`], [`Hasher`] (the FNV-1a-64 and length of what a save would write, to
//! compare states without keeping them) and [`Sizer`] (the length alone).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64};
use ngfxe_emu_core::{ResultCode, Visit, VisitError, Visitor};

pub(crate) fn record(err: &mut Option<VisitError>, code: ResultCode, why: String) {
    if err.is_none() {
        *err = Some(VisitError { code, why });
    }
}

/// Saves: appends every visited value to a growing buffer.
#[derive(Clone, Debug, Default)]
pub struct Saver {
    buf: Vec<u8>,
    err: Option<VisitError>,
    section: String,
}

impl Saver {
    /// A saver for section `section` (named in failures).
    #[must_use]
    pub fn new(section: &str) -> Saver {
        Saver {
            buf: Vec::new(),
            err: None,
            section: section.into(),
        }
    }

    /// A saver that appends to `buf` (the registry frames sections in one buffer).
    #[must_use]
    pub fn appending(section: &str, buf: Vec<u8>) -> Saver {
        Saver {
            buf,
            err: None,
            section: section.into(),
        }
    }

    /// The bytes written so far.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.buf
    }

    /// The buffer, or the first failure.
    ///
    /// # Errors
    ///
    /// The first failure a visit reported.
    pub fn finish(self) -> Result<Vec<u8>, VisitError> {
        match self.err {
            Some(e) => Err(e),
            None => Ok(self.buf),
        }
    }

    /// The buffer and the first failure, both (the registry keeps the buffer to reuse it).
    #[must_use]
    pub fn into_parts(self) -> (Vec<u8>, Option<VisitError>) {
        (self.buf, self.err)
    }
}

impl Visitor for Saver {
    fn loading(&self) -> bool {
        false
    }
    fn error(&self) -> Option<&VisitError> {
        self.err.as_ref()
    }
    fn fail(&mut self, code: ResultCode, why: String) {
        record(&mut self.err, code, why);
    }
    fn section(&self) -> &str {
        &self.section
    }
    fn raw(&mut self, buf: &mut [u8]) {
        if self.err.is_none() {
            self.buf.extend_from_slice(buf);
        }
    }
    fn rest(&mut self, buf: &mut Vec<u8>) {
        if self.err.is_none() {
            self.buf.extend_from_slice(buf);
        }
    }
}

/// Loads: reads every visited value back from one section's payload.
#[derive(Clone, Debug)]
pub struct Loader<'a> {
    input: &'a [u8],
    pos: usize,
    err: Option<VisitError>,
    section: String,
    version: Option<u32>,
}

impl<'a> Loader<'a> {
    /// A loader over `input`, the payload of section `section`.
    #[must_use]
    pub fn new(section: &str, input: &'a [u8]) -> Loader<'a> {
        Loader {
            input,
            pos: 0,
            err: None,
            section: section.into(),
            version: None,
        }
    }

    /// The same loader, its payload saved under `version` ([`Visitor::saved_version`]).
    #[must_use]
    pub const fn of_version(mut self, version: u32) -> Loader<'a> {
        self.version = Some(version);
        self
    }

    /// Bytes not yet consumed.
    #[must_use]
    pub const fn remaining(&self) -> usize {
        self.input.len() - self.pos
    }

    /// The first failure, if any.
    #[must_use]
    pub fn into_error(self) -> Option<VisitError> {
        self.err
    }
}

impl Visitor for Loader<'_> {
    fn loading(&self) -> bool {
        true
    }
    fn error(&self) -> Option<&VisitError> {
        self.err.as_ref()
    }
    fn fail(&mut self, code: ResultCode, why: String) {
        record(&mut self.err, code, why);
    }
    fn section(&self) -> &str {
        &self.section
    }
    fn saved_version(&self) -> Option<u32> {
        self.version
    }
    fn raw(&mut self, buf: &mut [u8]) {
        if self.err.is_some() {
            return;
        }
        let Some(src) = self.input.get(self.pos..self.pos + buf.len()) else {
            let why = format!(
                "section {} ends after {} bytes; its visit wants more",
                self.section,
                self.input.len()
            );
            record(&mut self.err, ResultCode::ErrFormat, why);
            return;
        };
        buf.copy_from_slice(src);
        self.pos += buf.len();
    }
    fn rest(&mut self, buf: &mut Vec<u8>) {
        if self.err.is_some() {
            return;
        }
        buf.clear();
        buf.extend_from_slice(&self.input[self.pos..]);
        self.pos = self.input.len();
    }
}

/// Hashes: the FNV-1a-64 of exactly the bytes a save would write, without keeping them.
#[derive(Clone, Debug)]
pub struct Hasher {
    h: u64,
    len: u64,
    err: Option<VisitError>,
    section: String,
}

impl Hasher {
    /// A hasher for section `section`.
    #[must_use]
    pub fn new(section: &str) -> Hasher {
        Hasher {
            h: FNV1A64_OFFSET,
            len: 0,
            err: None,
            section: section.into(),
        }
    }

    /// The hash and the byte count, or the first failure.
    ///
    /// # Errors
    ///
    /// The first failure a visit reported.
    pub fn finish(self) -> Result<(u64, u64), VisitError> {
        match self.err {
            Some(e) => Err(e),
            None => Ok((self.h, self.len)),
        }
    }
}

impl Visitor for Hasher {
    fn loading(&self) -> bool {
        false
    }
    fn error(&self) -> Option<&VisitError> {
        self.err.as_ref()
    }
    fn fail(&mut self, code: ResultCode, why: String) {
        record(&mut self.err, code, why);
    }
    fn section(&self) -> &str {
        &self.section
    }
    fn raw(&mut self, buf: &mut [u8]) {
        if self.err.is_none() {
            self.h = fnv1a64(self.h, buf);
            self.len += buf.len() as u64;
        }
    }
    fn rest(&mut self, buf: &mut Vec<u8>) {
        if self.err.is_none() {
            self.h = fnv1a64(self.h, buf);
            self.len += buf.len() as u64;
        }
    }
}

/// Counts the bytes a save would write, and fails where it would.
#[derive(Clone, Debug, Default)]
pub struct Sizer {
    len: usize,
    err: Option<VisitError>,
    section: String,
}

impl Sizer {
    /// A sizer for section `section`.
    #[must_use]
    pub fn new(section: &str) -> Sizer {
        Sizer {
            len: 0,
            err: None,
            section: section.into(),
        }
    }

    /// The byte count, or the first failure.
    ///
    /// # Errors
    ///
    /// The first failure a visit reported.
    pub fn finish(self) -> Result<usize, VisitError> {
        match self.err {
            Some(e) => Err(e),
            None => Ok(self.len),
        }
    }
}

impl Visitor for Sizer {
    fn loading(&self) -> bool {
        false
    }
    fn error(&self) -> Option<&VisitError> {
        self.err.as_ref()
    }
    fn fail(&mut self, code: ResultCode, why: String) {
        record(&mut self.err, code, why);
    }
    fn section(&self) -> &str {
        &self.section
    }
    fn raw(&mut self, buf: &mut [u8]) {
        self.len += buf.len();
    }
    fn rest(&mut self, buf: &mut Vec<u8>) {
        self.len += buf.len();
    }
}

/// Saves one model into a fresh buffer.
///
/// # Errors
///
/// The first failure the visit reported.
pub fn save<T: Visit + ?Sized>(section: &str, model: &mut T) -> Result<Vec<u8>, VisitError> {
    let mut s = Saver::new(section);
    model.visit(&mut s);
    s.finish()
}

/// Loads one model from `input`, requiring the visit to consume it exactly (the registry's rule).
///
/// # Errors
///
/// The first failure the visit reported, or "… of its … bytes were not read" when bytes are left over.
pub fn load<T: Visit + ?Sized>(section: &str, model: &mut T, input: &[u8]) -> Result<(), VisitError> {
    let mut l = Loader::new(section, input);
    model.visit(&mut l);
    if let Some(e) = l.err {
        return Err(e);
    }
    if l.pos != input.len() {
        return Err(VisitError {
            code: ResultCode::ErrFormat,
            why: format!(
                "loading {}: {} of its {} bytes were not read -- the visit and the section disagree",
                section,
                input.len() - l.pos,
                input.len()
            ),
        });
    }
    Ok(())
}

/// The FNV-1a-64 and length of what saving `model` would write.
///
/// # Errors
///
/// The first failure the visit reported.
pub fn hash<T: Visit + ?Sized>(section: &str, model: &mut T) -> Result<(u64, u64), VisitError> {
    let mut h = Hasher::new(section);
    model.visit(&mut h);
    h.finish()
}
