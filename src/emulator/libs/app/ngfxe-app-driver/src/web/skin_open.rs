// SPDX-License-Identifier: MPL-2.0

//! A skin opened for the page's editor (`Command::SkinOpen`): both hosts' rule (`ngfxe_app_shell::skinedit::opened`)
//! over the imported skins this core read, served in the library's turn so an import or a save the page asked first is
//! there.

use std::rc::Rc;

use ngfxe_app_proto::protocol::Event;
use ngfxe_app_shell::skinedit;

use super::{Shared, answer, failed};

/// The package `id` opened, answered to the request being served: its manifest's canonical text and its files, or its
/// failure (no package of that id).
pub(super) fn open(w: &Shared, id: &str) {
    let installed = Rc::clone(&w.borrow().skins);
    match skinedit::opened(id, &installed.packages) {
        Ok(o) => answer(
            w,
            Event::SkinDoc {
                package: id.to_owned(),
                manifest: o.manifest,
                files: o.files,
                builtin: o.builtin,
            },
        ),
        Err(message) => failed(w, message),
    }
}
