// SPDX-License-Identifier: MPL-2.0

//! The operator's mail service on the network: a mail for the phone dated by the network's clock, a mail the phone
//! sent handed to the host, and no service unless the cell offers it.

use super::*;

use ngfxe_bts::Network as _;
use ngfxe_emu_core::mms::{MmsMessage, MmsPart};
use ngfxe_ipnet::mail::{MAILBOX, PORT_SMTP};
use ngfxe_ipnet::tcp::{Conn, State};
use ngfxe_vnet::NetSection;

fn cell() -> VnetCell {
    VnetCell {
        gprs: true,
        internet: ngfxe_emu_core::net_options::Internet::Operator,
        mail: true,
        ..VnetCell::default()
    }
}

fn lunch() -> MmsMessage {
    MmsMessage {
        from: String::from("ann@example.org"),
        subject: String::from("Lunch"),
        parts: vec![MmsPart {
            content_type: String::from("text/plain; charset=utf-8"),
            name: String::new(),
            data: b"At one?".to_vec(),
        }],
        ..MmsMessage::default()
    }
}

/// The mail lies in the box with its `Date` by the network's clock: at the default cell's epoch, 2026-01-01.
#[test]
fn test_mail_in_is_dated_by_the_network() {
    let mut n = Vnet::new(&NetConfig::new(cell(), 26_000_000));
    assert_eq!(n.mail_in(&lunch()), Ok(1));
    let inbox = &n.user_plane.ip.mail().unwrap().inbox;
    assert_eq!(inbox.len(), 1);
    let raw = String::from_utf8(inbox[0].raw.clone()).unwrap();
    assert!(raw.starts_with("Date: Thu, 1 Jan 2026 "), "{raw}");
    assert!(raw.contains("Subject: Lunch\r\n") && raw.contains(MAILBOX), "{raw}");
}

/// A mail the phone sends comes to the host once, with its text decoded and the recipients the phone named.
#[test]
fn test_mail_sent_comes_to_the_host() {
    let mut n = Vnet::new(&NetConfig::new(cell(), 26_000_000));
    let svc = n.user_plane.ip.mail_mut().unwrap();
    svc.open(0, PORT_SMTP);
    let mut c = Conn {
        state: State::Established,
        lport: PORT_SMTP,
        ..Conn::default()
    };
    c.recv = b"HELO phone\r\nMAIL FROM:<phone@operator>\r\nRCPT TO:<ann@example.org>\r\nDATA\r\n\
        Subject: Re: Lunch\r\nContent-Type: text/plain; charset=iso-8859-1\r\n\r\nCaf\xE9\r\n.\r\n"
        .to_vec();
    svc.serve(0, &mut c);
    let sent = n.mail_sent();
    assert_eq!(sent.len(), 1);
    let m = &sent[0];
    assert_eq!((m.id, m.from.as_str(), m.subject.as_str()), (1, MAILBOX, "Re: Lunch"));
    assert_eq!(m.to, [String::from("ann@example.org")]);
    assert_eq!(m.parts[0].data, "Café\r\n".as_bytes());
    assert!(n.mail_sent().is_empty());
}

/// The mailbox a host keeps: told where it changed, and back at the next start's service, whose numbers go on.
#[test]
fn test_the_mailbox_is_kept_between_two_starts() {
    let start = || Vnet::new(&NetConfig::new(cell(), 26_000_000));
    let mut n = start();
    n.mail_in(&lunch()).unwrap();
    let kept = n.mailbox().unwrap();
    assert_eq!((kept.mails.len(), kept.next), (1, kept.mails[0].number + 1));
    assert_eq!(n.mailbox(), None);
    let mut n = start();
    n.mailbox_back(&kept).unwrap();
    assert_eq!(n.mail_in(&lunch()), Ok(1));
    let inbox = &n.user_plane.ip.mail().unwrap().inbox;
    assert_eq!(
        inbox.iter().map(|h| h.uid).collect::<Vec<_>>(),
        [kept.next - 1, kept.next]
    );
}

/// A snapshot of a version without the mail and Sync services has no sections for them: the mailbox is empty then, and
/// the Sync service, there as the phone was started with it, keeps nothing and knows no phone, whatever the two held
/// before the load.
#[test]
fn a_snapshot_without_mail_and_sync_opens_with_a_new_networks() {
    let start = || Vnet::new(&NetConfig::new(VnetCell { sync: true, ..cell() }, 26_000_000));
    let keys = |n: &Vnet| -> Vec<u8> {
        let later = |s: &NetSection| matches!(s, NetSection::Mail | NetSection::Sync);
        n.sections().filter(later).map(NetSection::key).collect()
    };
    let (mut saved, mut n, new) = (start(), start(), start());
    assert_eq!(keys(&n).len(), 2);
    assert!(keys(&n).iter().all(|&k| n.may_lack(k)));
    n.mail_in(&lunch()).unwrap();
    let ann = b"BEGIN:VCARD\r\nVERSION:2.1\r\nN:Ann\r\nTEL:5551234\r\nEND:VCARD\r\n".to_vec();
    let entry = ngfxe_emu_core::sync::SyncEntry {
        content_type: String::from("text/x-vcard"),
        data: ann,
    };
    assert_eq!(n.user_plane.ip.sync_mut().unwrap().put(&[entry], false), Ok(1));
    let ip = |n: &Vnet| (n.user_plane.ip.mail().cloned(), n.user_plane.ip.sync().cloned());
    assert_ne!(ip(&n), ip(&new));
    let net = ngfxe_emu_state::save(ngfxe_vnet::SECTION.name, &mut saved).unwrap();
    ngfxe_emu_state::load(ngfxe_vnet::SECTION.name, &mut n, &net).unwrap();
    assert_eq!(ip(&n), ip(&new));
    assert!(n.user_plane.ip.mail().unwrap().inbox.is_empty());
    let sync = n.user_plane.ip.sync().unwrap();
    assert!(sync.service.stores.iter().all(|s| s.entries.is_empty()));
    assert_eq!(sync.stage(), ngfxe_emu_core::sync::SyncStage::None);
}

/// Without the option, GPRS or the operator's internet there is no mail service: a mail is refused with a reason.
#[test]
fn test_no_mail_without_the_option() {
    for c in [
        VnetCell { mail: false, ..cell() },
        VnetCell { gprs: false, ..cell() },
        VnetCell {
            internet: ngfxe_emu_core::net_options::Internet::Off,
            ..cell()
        },
    ] {
        let mut n = Vnet::new(&NetConfig::new(c, 26_000_000));
        assert!(n.user_plane.ip.mail().is_none());
        assert!(n.mail_in(&lunch()).unwrap_err().contains("no mail service"));
        assert!(n.mail_sent().is_empty());
        assert!(n.mailbox().is_none());
        let none = ngfxe_emu_core::mailbox::Mailbox::default();
        assert!(n.mailbox_back(&none).unwrap_err().contains("no mail service"));
    }
}
