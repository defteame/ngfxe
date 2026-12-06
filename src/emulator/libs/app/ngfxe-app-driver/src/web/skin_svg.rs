// SPDX-License-Identifier: MPL-2.0

//! A view's outlines imported from an SVG drawing and exported to one, for the page's editor (`Command::SkinImportSvg`,
//! `Command::SkinExportSvg`): both hosts' rule (`ngfxe_app_shell::skinsvg`), names held to the running phone's board's
//! face where the request names no board and the package names it. Answered at once (`super::run`): they read no
//! storage and never wait behind a request.

use ngfxe_app_proto::protocol::Event;
use ngfxe_app_shell::skinsvg;

use super::{Shared, answer_to};

/// The drawing `svg` imported into the view `view` of `manifest`, answered to the request `req`: the manifest as the
/// import leaves it and its report, or its failure.
pub(super) fn import(
    w: &Shared,
    (manifest, view, svg): (&str, &str, &str),
    size: [u16; 2],
    board: Option<&str>,
    req: Option<u32>,
) {
    let running = w.borrow().running_board.clone();
    let e = match skinsvg::imported(manifest, view, svg, size, board, running.as_deref()) {
        Ok(i) => Event::SkinSvgImported(Box::new(i)),
        Err(message) => Event::Failed { message },
    };
    answer_to(w, req, e);
}

/// The view `view` of `manifest` exported as an SVG drawing, answered to the request `req`.
pub(super) fn export(w: &Shared, manifest: &str, view: &str, size: [u16; 2], req: Option<u32>) {
    let e = match skinsvg::exported(manifest, view, size) {
        Ok(x) => Event::SkinSvgExported(Box::new(x)),
        Err(message) => Event::Failed { message },
    };
    answer_to(w, req, e);
}
