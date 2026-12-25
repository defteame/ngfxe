// SPDX-License-Identifier: MPL-2.0

//! What the apps' operator network gives a phone beyond its defaults (`ngfxe_catalogue::network::NETWORKS`).

use ngfxe_catalogue::network::{NETWORKS, network_of};
use ngfxe_desc::FamilyStatus;

/// The table has a line for every phone of the families being brought up, in the catalogue's order, and each has its
/// packet data in CS-4 on one to four timeslots. A phone of a released family has none: its kept states and recorded
/// runs were made with the network's defaults.
#[test]
fn the_phones_in_bring_up_have_more_than_the_defaults() {
    let families = [&ngfxe_products_tiku::FAMILY, &ngfxe_products_wd2::FAMILY];
    assert!(families.iter().all(|f| f.status == FamilyStatus::Bringup));
    let phones: Vec<&str> = families
        .iter()
        .flat_map(|f| f.products.iter().map(|p| p.designator))
        .collect();
    let listed: Vec<&str> = NETWORKS.iter().map(|n| n.product).collect();
    assert_eq!(listed, phones);
    for p in phones {
        let n = network_of(p).expect("a line");
        assert_eq!(n.coding, 4, "{p}");
        assert!((1..=4).contains(&n.slots), "{p}");
    }
    for p in ngfxe_products_upp::FAMILY.products {
        assert_eq!(network_of(p.designator), None, "{}", p.designator);
    }
}
