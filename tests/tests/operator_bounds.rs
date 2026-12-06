// SPDX-License-Identifier: MPL-2.0

//! The apps' bounds on what a person gives the emulated operator, held equal to the operator's (`ngfxe-ipnet`). The
//! app layer cannot reach the network's, so `ngfxe-app-model` keeps copies that the page's protocol and `ngfxe run`
//! check a file against: a Java app offered over the air, and a multimedia message's picture with room for its text.

/// A Java app's descriptor and archive: the operator's server takes what the app takes.
#[test]
fn a_suites_bounds_are_the_operators() {
    assert_eq!(ngfxe_app_model::ota::JAD_MAX, ngfxe_ipnet::apps::JAD_MAX);
    assert_eq!(ngfxe_app_model::ota::JAR_MAX, ngfxe_ipnet::apps::JAR_MAX);
}

/// A multimedia message's picture: the MMSC takes a message with the largest picture the app takes and its text.
#[test]
fn a_picture_the_app_takes_fits_a_message_the_mmsc_takes() {
    // the MMSC refuses a message whose parts' octets pass its bound less this (`Mmsc::deliver`)
    let mmsc_room = 4_096;
    assert!(
        ngfxe_app_model::mms::PICTURE_MAX <= ngfxe_ipnet::mms::MESSAGE_MAX - mmsc_room,
        "a picture of {} octets: the MMSC takes {} at most",
        ngfxe_app_model::mms::PICTURE_MAX,
        ngfxe_ipnet::mms::MESSAGE_MAX - mmsc_room
    );
}
