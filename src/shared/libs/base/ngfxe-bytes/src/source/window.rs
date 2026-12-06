// SPDX-License-Identifier: MPL-2.0

//! [`Window`]: a byte range of a parent source, never copied.

use crate::{Cost, DriveCtx, Extent, IoError, ReadAt, Source};

/// `[start, start + len)` of a parent source. Never copies; forwards `as_slice`, extents and `drive`.
/// [`Window::sub`] collapses a window of a window onto the innermost parent, so read depth does not grow with nesting.
#[derive(Clone)]
pub struct Window {
    parent: Source,
    start: u64,
    len: u64,
}

impl core::fmt::Debug for Window {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Window")
            .field("start", &self.start)
            .field("len", &self.len)
            .finish_non_exhaustive()
    }
}

impl Window {
    /// The window `[start, start + len)` of `parent`.
    ///
    /// # Errors
    /// [`IoError::UnexpectedEof`] when the range does not lie inside `parent`.
    pub fn new(parent: Source, start: u64, len: u64) -> Result<Self, IoError> {
        let parent_len = parent.len();
        match start.checked_add(len) {
            Some(end) if end <= parent_len => Ok(Window { parent, start, len }),
            _ => Err(IoError::UnexpectedEof {
                offset: start,
                wanted: len,
                len: parent_len,
            }),
        }
    }

    /// The sub-window `[off, off + len)` of this window, over the same (innermost) parent.
    ///
    /// # Errors
    /// [`IoError::UnexpectedEof`] when the range does not lie inside this window.
    pub fn sub(&self, off: u64, len: u64) -> Result<Window, IoError> {
        match off.checked_add(len) {
            Some(end) if end <= self.len => Ok(Window {
                parent: self.parent.clone(),
                start: self.start.saturating_add(off),
                len,
            }),
            _ => Err(IoError::UnexpectedEof {
                offset: off,
                wanted: len,
                len: self.len,
            }),
        }
    }

    /// The parent source.
    #[must_use]
    pub fn parent(&self) -> &Source {
        &self.parent
    }

    /// Where the window starts in its parent.
    #[must_use]
    pub fn start(&self) -> u64 {
        self.start
    }
}

impl ReadAt for Window {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
        if off >= self.len {
            return Ok(0);
        }
        let room = self.len.saturating_sub(off);
        let n = usize::try_from(room).map_or(buf.len(), |r| r.min(buf.len()));
        let Some(dst) = buf.get_mut(..n) else {
            return Ok(0);
        };
        self.parent.read_at(self.start.saturating_add(off), dst)
    }

    fn as_slice(&self) -> Option<&[u8]> {
        let whole = self.parent.as_slice()?;
        let start = usize::try_from(self.start).ok()?;
        let end = usize::try_from(self.start.checked_add(self.len)?).ok()?;
        whole.get(start..end)
    }

    fn cost(&self) -> Cost {
        self.parent.cost()
    }

    fn extent_at(&self, off: u64) -> Extent {
        if off >= self.len {
            return Extent::Data { end: self.len };
        }
        let clip = |end: u64| end.saturating_sub(self.start).min(self.len);
        match self.parent.extent_at(self.start.saturating_add(off)) {
            Extent::Data { end } => Extent::Data { end: clip(end) },
            Extent::Hole { end, fill } => Extent::Hole { end: clip(end), fill },
        }
    }

    fn drive(&self, upto: u64, cx: &dyn DriveCtx) -> Result<(), IoError> {
        self.parent.drive(self.start.saturating_add(upto.min(self.len)), cx)
    }
}
