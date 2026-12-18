// SPDX-License-Identifier: MPL-2.0

//! The `lcd` and `lcd.te` sections. The `lcd` visit is hand-written: it re-derives the command's table entry from its
//! opcode in the middle of the field list.
//!
//! The panel is wiring and the visible window's four numbers are build facts. Then come the controller RAM whole
//! (17,424 little-endian `u16`s), the decoder mid-command, the address window and the RAMWR cursor, the read FIFO with
//! its stale bytes, every mode the glass follows, the reset line and the counters.
//!
//! The visible window is saved as the facts of the board that saved it, and a load reads it without holding it to this
//! board's: the RAM is whole, so the view is only which of its cells the glass shows, and no state hangs on it. A
//! snapshot of an earlier version, saved when the colour phones showed the 128 × 128 frame window, restores on today's
//! glass and shows the glass at once. A saved window that does not fit the RAM is refused.
//!
//! A loaded pixel-buffer fill or FIFO tail that would index past its buffer, a state the model never produces, is
//! refused.

use alloc::format;

use ngfxe_emu_core::ResultCode;
use ngfxe_emu_state::{Skip, Visit, Visitor};

use crate::cmds::cmd_spec_in;
use crate::geometry::{COLMOD_8BPP, COLMOD_16BPP, RAM_H, RAM_W};
use crate::lcd::Lcd;

/// The visible window's four fields, in their order, with what the saving board's facts say of each.
const VIEW_FIELDS: [(&str, &str); 4] = [
    ("l->view.org_row", "the visible window's first row"),
    ("l->view.org_col", "the visible window's first column"),
    ("l->view.rows", "the visible window's rows"),
    ("l->view.cols", "the visible window's columns"),
];

/// The visible window: saved as the board's facts; loaded as the window the snapshot was saved with, which need not be
/// this board's and is kept only to be checked: a window that does not fit the RAM is refused.
fn visit_view(l: &Lcd, v: &mut dyn Visitor) {
    let view = *l.view();
    let live = [view.org_row, view.org_col, view.rows, view.cols].map(u64::from);
    if !v.loading() {
        for ((field, what), value) in VIEW_FIELDS.into_iter().zip(live) {
            v.field(field);
            v.fact(value, what);
        }
        return;
    }
    let mut saved = [0u64; 4];
    for ((field, _), value) in VIEW_FIELDS.into_iter().zip(saved.iter_mut()) {
        v.field(field);
        v.u64(value);
    }
    let [org_row, org_col, rows, cols] = saved;
    let fits = |org: u64, n: u64, ram: u16| n > 0 && org.checked_add(n).is_some_and(|end| end <= u64::from(ram));
    if v.ok() && !(fits(org_row, rows, RAM_H) && fits(org_col, cols, RAM_W)) {
        let why = format!(
            "section {}: the visible window {rows} x {cols} from row {org_row}, column {org_col} does not fit the \
             controller's {RAM_H} x {RAM_W} cells",
            v.section()
        );
        v.fail(ResultCode::ErrFormat, why);
    }
}

/// The `lcd` section's version.
pub const STATE_VERSION: u32 = 1;
/// The display's section leaf (`lcd` on the UPP node, a flat name its format keeps).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("lcd", STATE_VERSION);

impl Visit for Lcd {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.skip(Skip::Wiring); // panel
        visit_view(self, v);
        v.field("l->ram");
        v.u16s(self.ram_mut());
        v.field("l->fb_generation");
        v.u64(&mut self.fb_generation);

        v.skip(Skip::Derived); // cur
        v.field("l->cur_op");
        v.u8(&mut self.cur_op);
        v.field("l->have_cmd");
        v.bool(&mut self.have_cmd);
        v.field("l->param_ix");
        v.u16(&mut self.param_ix);
        if v.loading() && v.ok() {
            let cur = if self.have_cmd {
                cmd_spec_in(self.panel().cmds, self.cur_op)
            } else {
                None
            };
            self.set_current(cur);
        }

        v.field("l->col_start");
        v.u8(&mut self.col_start);
        v.field("l->col_end");
        v.u8(&mut self.col_end);
        v.field("l->page_start");
        v.u8(&mut self.page_start);
        v.field("l->page_end");
        v.u8(&mut self.page_end);
        v.field("l->wr_page");
        v.u16(&mut self.wr_page);
        v.field("l->wr_col");
        v.u16(&mut self.wr_col);
        v.field("l->pix_buf");
        v.bytes(&mut self.pix_buf);
        v.field("l->pix_n");
        v.u8(&mut self.pix_n);
        v.field("l->rd_q");
        v.bytes(&mut self.rd_q);
        v.field("l->rd_head");
        v.u8(&mut self.rd_head);
        v.field("l->rd_tail");
        v.u8(&mut self.rd_tail);
        v.field("l->rd_open");
        v.bool(&mut self.rd_open);
        v.field("l->rd_last");
        v.u8(&mut self.rd_last);

        v.field("l->colmod");
        v.u8(&mut self.colmod);
        v.field("l->madctl");
        v.u8(&mut self.madctl);
        v.field("l->contrast");
        v.u8(&mut self.contrast);
        v.field("l->gamma");
        v.u8(&mut self.gamma);
        v.field("l->vscr_tfa");
        v.u8(&mut self.vscr_tfa);
        v.field("l->vscr_vsa");
        v.u8(&mut self.vscr_vsa);
        v.field("l->vscr_bfa");
        v.u8(&mut self.vscr_bfa);
        v.field("l->sleep_out");
        v.bool(&mut self.sleep_out);
        v.field("l->display_on");
        v.bool(&mut self.display_on);
        v.field("l->booster_on");
        v.bool(&mut self.booster_on);
        v.field("l->inverted");
        v.bool(&mut self.inverted);
        v.field("l->all_pixels_on");
        v.bool(&mut self.all_pixels_on);
        v.field("l->partial_mode");
        v.bool(&mut self.partial_mode);
        v.field("l->idle_mode");
        v.bool(&mut self.idle_mode);
        v.field("l->ptl_start");
        v.u8(&mut self.ptl_start);
        v.field("l->ptl_end");
        v.u8(&mut self.ptl_end);
        v.field("l->reset_pin");
        v.bool(&mut self.reset_pin);

        v.field("l->n_cmds");
        v.u64(&mut self.n_cmds);
        v.field("l->n_params");
        v.u64(&mut self.n_params);
        v.field("l->n_unknown_cmds");
        v.u64(&mut self.n_unknown_cmds);
        v.field("l->n_orphan_params");
        v.u64(&mut self.n_orphan_params);
        v.field("l->n_param_overrun");
        v.u64(&mut self.n_param_overrun);
        v.field("l->n_starved_reads");
        v.u64(&mut self.n_starved_reads);
        v.field("l->n_repeat_reads");
        v.u64(&mut self.n_repeat_reads);
        v.field("l->n_pixels");
        v.u64(&mut self.n_pixels);
        v.field("l->n_pixels_dropped");
        v.u64(&mut self.n_pixels_dropped);

        if v.loading() && v.ok() {
            // The pixel path writes pix_buf[pix_n] before it checks the count, and the read path reads rd_q[rd_head]
            // below rd_tail: a state that would index past its buffer is refused here.
            let pix_max = match self.colmod {
                COLMOD_8BPP => 0,
                COLMOD_16BPP => 1,
                _ => 2,
            };
            if self.pix_n > pix_max || usize::from(self.rd_tail) > self.rd_q.len() {
                let why = format!(
                    "section {}: pix_n {} (COLMOD 0x{:02X}) or rd_tail {} indexes past its buffer",
                    v.section(),
                    self.pix_n,
                    self.colmod,
                    self.rd_tail
                );
                v.fail(ResultCode::ErrFormat, why);
            }
        }
    }
}

/// The `lcd.te` section's version.
pub const TE_STATE_VERSION: u32 = 1;
/// The tearing line's section: TEON's state, which only the parallel panels' table sets. It is kept out of `lcd`, whose
/// layout every serial panel's snapshot shares; a node with a parallel panel registers it ([`LcdTe`]).
pub const TE_SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("lcd.te", TE_STATE_VERSION);

/// The panel's tearing-line state as the `lcd.te` section visits it.
#[derive(Debug)]
pub struct LcdTe<'a>(pub &'a mut Lcd);

impl Visit for LcdTe<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("l->te_on");
        v.bool(&mut self.0.te_on);
        v.field("l->te_mode");
        v.u8(&mut self.0.te_mode);
    }
}
