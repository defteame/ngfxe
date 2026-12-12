// SPDX-License-Identifier: MPL-2.0

//! The models the apps hold back until they are verified at real time (`ngfxe_catalogue::held::HELD_FROM_APPS`): each
//! is built in and modelled, so the command line and the gate run it, and the support table (what Home lists, the
//! quick guide names, the desktop's chooser offers and `gen ts` writes for the page) leaves it out.

use ngfxe_catalogue::CATALOGUE;
use ngfxe_catalogue::held::{HELD_FROM_APPS, held_from_apps};
use ngfxe_catalogue::support::table;

#[test]
fn a_model_the_apps_hold_back_runs_but_reaches_no_table() {
    let t = table();
    assert!(!HELD_FROM_APPS.is_empty());
    for h in HELD_FROM_APPS {
        let p = CATALOGUE
            .products()
            .find(|p| p.designator == h.product)
            .unwrap_or_else(|| panic!("{}: built in", h.product));
        assert_eq!(p.model_name(), h.model);
        assert!(
            p.boards.iter().any(|b| CATALOGUE.modelled(b).is_ok()),
            "{}: a board this build models",
            h.product
        );
        assert!(
            !t.models.iter().any(|m| m.product == h.product),
            "{}: in the table",
            h.product
        );
        assert!(held_from_apps(h.product));
    }
    // a model the table offers is not held back
    assert!(t.models.iter().all(|m| !held_from_apps(&m.product)));
    assert!(!held_from_apps("RH-20"));
}
