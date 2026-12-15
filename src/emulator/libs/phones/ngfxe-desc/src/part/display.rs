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
    /// How its glass looks, on a monochrome module: its cells' shape, the glass round them and its colours. `None`: a
    /// colour panel, whose square pixels show the controller's own colours, or a look not recorded. An app paints by
    /// it; the machine never reads it.
    pub glass: Option<GlassLook>,
}

/// How a monochrome glass looks to a person: the shape of its cells, how far it goes on round them, and the colours of
/// a clear and a dark one by the room's light alone and with the phone's own light behind it. A reflective glass is
/// never black: unlit, its ground shows the room's light, and its own light adds to that.
#[derive(Clone, Copy, Debug)]
pub struct GlassLook {
    /// From one cell to the next, `[across, down]`, in micrometres.
    pub pitch_um: Fact<[u16; 2]>,
    /// The glass round the cells that the phone's window shows, `[left, top, right, bottom]`, in micrometres: the cells
    /// never reach the window's edge.
    pub round_um: Fact<[u16; 4]>,
    /// Its colours by the room's light, the phone's own light off.
    pub unlit: Fact<GlassColours>,
    /// Its colours with the phone's own light at full.
    pub lit: Fact<GlassColours>,
    /// What shows in it from near.
    pub detail: GlassDetail,
}

/// What a person sees in a monochrome glass from near: the clear lines between its cells, the shadow the dark ones cast
/// on the reflector a little behind them, and the reflector's grain. They are the glass's own, so two phones whose
/// modules answer alike may differ in them: two parts with one display model.
#[derive(Clone, Copy, Debug)]
pub struct GlassDetail {
    /// The clear line between one cell and the next, `[across, down]`, in micrometres: a part of the pitch.
    pub line_um: Fact<[u16; 2]>,
    /// The dark cells' shadow.
    pub shadow: Fact<GlassShadow>,
    /// The reflector's grain.
    pub grain: Fact<GlassGrain>,
    /// How much of the phone's own light falls through the cells as the room's does, percent: the shadow and the grain
    /// show in it, and in none of the rest, which comes evenly from behind the cells and isn't seen in the lines beside a
    /// dark one.
    pub own_light_pct: Fact<u8>,
    /// How much darker a clear cell is than the glass round the cells while the phone shows a picture, per mille: the
    /// field of cells can just be told from the glass.
    pub clear_permille: Fact<u16>,
}

/// The shadow a dark cell casts on the reflector behind it, in the light that falls through the cells.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GlassShadow {
    /// How far it lies beside its cell, `[to the right, down]`, in micrometres.
    pub offset_um: [u16; 2],
    /// How soft its edge is: the standard deviation of its blur, in micrometres.
    pub blur_um: u16,
    /// How much of that light the cell keeps from the reflector, percent.
    pub dark_pct: u8,
}

impl FactValue for GlassShadow {}

/// The grain of a glass's reflector: its light a little uneven, always at the same places.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GlassGrain {
    /// The size of its spots: the standard deviation of their blur, in micrometres.
    pub size_um: u16,
    /// How uneven it is: the standard deviation of its light over places smaller than a spot, per mille.
    pub permille: u16,
}

impl FactValue for GlassGrain {}

/// The two colours of a monochrome glass, in sRGB.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GlassColours {
    /// A clear cell's, and the glass's round the cells.
    pub ground: [u8; 3],
    /// A dark cell's.
    pub ink: [u8; 3],
}

impl FactValue for GlassColours {}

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

digest_fields!(PanelPart { id => "id", model => "model", ram => "ram" } skip { title, glass });

digest_fields!(LcdView { org_row => "org-row", org_col => "org-col", rows => "rows", cols => "cols" });

digest_record!(CellSize);
