// SPDX-License-Identifier: MPL-2.0

//! Display parts (L6).

use crate::digest::{DigestRecord, DigestWriter, digest_fields, digest_record};
use crate::fact::{Fact, FactValue};
use crate::part::ModelKey;

/// A width × height in cells (pixels).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CellSize {
    /// Columns.
    pub w: u16,
    /// Rows.
    pub h: u16,
}

impl FactValue for CellSize {}

/// A display module, named for its controller's behaviour.
#[derive(Clone, Copy, Debug)]
pub struct PanelPart {
    /// The name `--lcd` takes and the display model's catalogue uses (`"lds172"`); it must not change.
    pub id: &'static str,
    /// A one-line title.
    pub title: &'static str,
    /// Its display model.
    pub model: Fact<ModelKey>,
    /// The controller's RAM, in cells.
    pub ram: Fact<CellSize>,
}

/// The part of a display controller's RAM the glass shows: `rows` × `cols` cells from (`org_row`, `org_col`). It is
/// line-neutral, so a reader takes any display's screen from its [`Role::Display`](crate::part::Role::Display).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LcdView {
    /// Controller row of visible row 0.
    pub org_row: u16,
    /// Controller column of visible column 0.
    pub org_col: u16,
    /// Visible rows.
    pub rows: u16,
    /// Visible columns.
    pub cols: u16,
}

impl FactValue for LcdView {}

// The machine digest's entries (`crate::digest`).

impl DigestRecord for CellSize {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        let CellSize { w: cols, h: rows } = self;
        w.field("w", cols);
        w.field("h", rows);
    }
}

digest_fields!(PanelPart { id => "id", model => "model", ram => "ram" } skip { title });

digest_fields!(LcdView { org_row => "org-row", org_col => "org-col", rows => "rows", cols => "cols" });

digest_record!(CellSize);
