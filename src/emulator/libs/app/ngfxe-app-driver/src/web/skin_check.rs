// SPDX-License-Identifier: MPL-2.0

//! A skin package's manifest checked for the page's editor (`Command::SkinCheck`): both hosts' rule
//! (`ngfxe_app_shell::skincheck`), its views' rows against the running phone's board where the request names none.
//! Answered at once (`super::run`): a check reads no storage and never waits behind a request.

use ngfxe_app_proto::protocol::Event;
use ngfxe_app_shell::skincheck;

use super::{Shared, answer_to};

/// The manifest `manifest` checked, answered to the request `req`: its findings and rows, or its failure (a board that
/// is not registered).
pub(super) fn check(w: &Shared, manifest: &str, board: Option<&str>, req: Option<u32>) {
    let running = w.borrow().running_board.clone();
    let e = match skincheck::checked(manifest, board, running.as_deref()) {
        Ok(c) => Event::SkinChecked(Box::new(c)),
        Err(message) => Event::Failed { message },
    };
    answer_to(w, req, e);
}
