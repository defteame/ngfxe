// SPDX-License-Identifier: MPL-2.0

//! The apps' bounds on what a person gives the emulated operator, held equal to the operator's (`ngfxe-ipnet`). The
//! app layer cannot reach the network's, so `ngfxe-app-model` keeps copies that the page's protocol and `ngfxe run`
//! check a file against: a Java app offered over the air, a multimedia message's picture with room for its text, a mail's
//! files, and the contacts and calendar files for the Sync service.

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

/// The phone's mailbox, as the app says it to be typed: the mail service's.
#[test]
fn the_mailbox_the_app_names_is_the_services() {
    use ngfxe_app_model::mail::{ADDRESS, SERVER, USER};
    use ngfxe_ipnet::mail::{HOST, LOGIN, MAILBOX};
    assert_eq!((ADDRESS, SERVER, USER), (MAILBOX, HOST, LOGIN));
}

/// A mail's files: the mail service takes a mail with as much attached as the app takes, and its text.
#[test]
fn a_file_the_app_takes_fits_a_mail_the_service_takes() {
    // base64 writes 57 octets as a line of 78 (RFC 2045, 6.8), and the header and the text have the rest
    let written = ngfxe_app_model::mail::FILES_MAX.div_ceil(57) * 78;
    let room = 4_096;
    assert!(
        written + room <= ngfxe_ipnet::mail::MESSAGE_MAX,
        "files of {written} octets as written: the service takes {} at most",
        ngfxe_ipnet::mail::MESSAGE_MAX
    );
}

/// The mailbox a phone's folder keeps is one the mail service takes back.
#[test]
fn the_kept_mailbox_fits_the_service() {
    use ngfxe_app_model::mailbox::{MAIL_MAX, MAILS_MAX, OCTETS_MAX};
    use ngfxe_ipnet::mail::{BOX_MAX, BOX_OCTETS, MESSAGE_MAX};
    assert_eq!((MAILS_MAX, OCTETS_MAX, MAIL_MAX), (BOX_MAX, BOX_OCTETS, MESSAGE_MAX));
}

/// The files of contacts and calendar entries: the app takes as many octets as the Sync service keeps.
#[test]
fn the_files_the_app_takes_are_what_the_sync_service_keeps() {
    assert_eq!(ngfxe_app_model::sync::FILES_MAX, ngfxe_ipnet::sync::OCTETS_MAX);
}
