// SPDX-License-Identifier: MPL-2.0

//! A PC with its infrared on ([`Pc::listen`]): the phone's files arrive though no job asked for them, the PC's jobs take
//! their turn, and a file that breaks off is told.

#[path = "support/air.rs"]
mod air;

use std::time::Duration;

use air::{Air, kept};
use ngfxe_pc::io::Task;
use ngfxe_pc::irda::{Peer, receive, send};
use ngfxe_pc::{Arrival, Job, Pc, Transport, Update};

const fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

/// `len` bytes, no two files the same.
fn bytes(len: u32, file: u32) -> Vec<u8> {
    (0..len).map(|i| (i * 7 + i / 256 + file) as u8).collect()
}

/// What happened, each in a word: a file that comes by itself, and the jobs' beginnings and ends.
fn story(ups: &[Update]) -> Vec<String> {
    let mut out: Vec<String> = ups
        .iter()
        .filter_map(|u| match u {
            Update::Arrival(Arrival::Coming { name, .. }) => Some(format!("{name} comes")),
            Update::Arrival(Arrival::Arrived { name, .. }) => Some(format!("{name} is there")),
            Update::Arrival(Arrival::Broken { name, why }) => Some(format!("{name}: {why}")),
            Update::Queued { id, .. } => Some(format!("{id} waits")),
            Update::Started { id, .. } => Some(format!("{id} begins")),
            Update::Finished { id, result } => {
                Some(format!("{id} {}", if result.is_ok() { "is done" } else { "failed" }))
            }
            _ => None,
        })
        .collect();
    out.dedup();
    out
}

#[test]
fn a_listening_pc_takes_the_phones_files_and_does_its_jobs() {
    let mut pc = Pc::new(Transport::Irda, Duration::ZERO, 5);
    assert!(!pc.present());
    pc.listen(true);
    assert!(pc.present());
    let mut air = Air::before(&mut pc);
    let (io, mut p) = air.phone();
    let (one, two, ours) = (bytes(60_000, 1), bytes(300, 2), bytes(5_000, 3));
    let phone = {
        let (one, two) = (one.clone(), two.clone());
        Task::new(async move {
            send(&mut p, &one, "Image001.jpg", None, secs(30), 65_535).await?;
            let got = receive(&mut p, secs(60), &mut kept).await?;
            p.sleep(secs(1)).await;
            send(&mut p, &two, "Tester Iris.vcf", None, secs(30), 65_535).await?;
            Ok::<_, ngfxe_pc::irda::Error>(got)
        })
    };
    let mut job = None;
    let to_phone = ours.clone();
    let got = air.run(&io, phone, secs(300), move |pc, ups, done| {
        // the person asks for a file to the phone while the picture comes
        if job.is_none() && ups.iter().any(|u| matches!(u, Update::Arrival(_))) {
            assert!(pc.active() && !pc.busy(), "the phone is busy with the PC");
            job = Some(pc.push(push_job("a.jar", to_phone.clone())).unwrap());
        }
        done && !pc.active()
    });
    let got = got.expect("the phone is done").expect("and well");
    assert_eq!(got.received.iter().map(|o| &o.body).collect::<Vec<_>>(), [&ours]);
    assert_eq!(
        story(&air.ups),
        [
            "Image001.jpg comes",
            "#1 waits",
            "Image001.jpg comes",
            "Image001.jpg is there",
            "#1 begins",
            "#1 is done",
            "Tester Iris.vcf comes",
            "Tester Iris.vcf is there",
        ]
    );
    let files: Vec<_> = air
        .ups
        .iter()
        .filter_map(|u| match u {
            Update::Arrival(Arrival::Arrived { mime, bytes, .. }) => Some((mime.as_deref(), bytes)),
            _ => None,
        })
        .collect();
    assert_eq!(files, [(Some("image/jpeg"), &one), (Some("text/x-vcard"), &two)]);
    let coming = air.ups.iter().find_map(|u| match u {
        Update::Arrival(Arrival::Coming { done, total, .. }) if *done > 0 => Some((*done, *total)),
        _ => None,
    });
    assert!(
        coming.is_some_and(|(done, total)| done < 60_000 && total == Some(60_000)),
        "{coming:?}"
    );
    assert_eq!(
        pc.deadline(),
        None,
        "it waits for the phone alone, however long that takes"
    );
}

#[test]
fn a_job_begins_at_once_while_the_phone_does_nothing_with_the_pc() {
    let mut pc = Pc::new(Transport::Irda, Duration::ZERO, 5);
    pc.listen(true);
    let mut air = Air::before(&mut pc);
    let (io, _) = air.phone();
    // nobody there for a minute
    let quiet = air.run(&io, Task::new(io.until(secs(60))), secs(90), |_, _, done| done);
    assert!(quiet.is_some() && air.ups.is_empty(), "{:?}", air.ups);
    let id = air.pc.push(push_job("a.jar", bytes(100, 1))).unwrap();
    let (_, mut p) = air.phone();
    let io = p.io().clone();
    let phone = Task::new(async move { receive(&mut p, secs(60), &mut kept).await });
    air.run(&io, phone, secs(100), |pc, _, _| !pc.busy());
    assert_eq!(story(&air.ups), [format!("{id} begins"), format!("{id} is done")]);
}

#[test]
fn a_file_that_breaks_off_is_told_and_the_next_one_arrives() {
    let mut pc = Pc::new(Transport::Irda, Duration::ZERO, 5);
    pc.listen(true);
    let mut air = Air::before(&mut pc);
    let coming =
        |ups: &[Update]| matches!(ups.last(), Some(Update::Arrival(Arrival::Coming { done, .. })) if *done > 0);
    // the phone goes away in the middle of it
    let sending = |mut p: Peer, name: &'static str| {
        Task::new(async move { send(&mut p, &bytes(60_000, 1), name, None, secs(30), 65_535).await })
    };
    let (io, p) = air.phone();
    assert!(
        air.run(&io, sending(p, "one.jpg"), secs(60), |_, ups, _| coming(ups))
            .is_none()
    );
    let (io, _) = air.phone();
    air.run(&io, Task::new(io.until(secs(120))), secs(30), |pc, _, _| !pc.active());
    // it goes back to an earlier moment in the middle of the next, and the one after comes whole
    let (io, p) = air.phone();
    assert!(
        air.run(&io, sending(p, "two.jpg"), secs(60), |_, ups, _| coming(ups))
            .is_none()
    );
    air.pc.restored("the phone went back to a snapshot");
    let (io, p) = air.phone();
    let sent = air.run(&io, sending(p, "three.jpg"), secs(60), |pc, _, done| {
        done && !pc.active()
    });
    assert!(sent.is_some_and(|r| r.is_ok()));
    // and the PC's own infrared goes off
    let (io, p) = air.phone();
    air.run(&io, sending(p, "four.jpg"), secs(60), |_, ups, _| coming(ups));
    air.pc.listen(false);
    assert!(!air.pc.present() && !air.pc.active());
    air.pc.drain(&mut air.ups);
    assert_eq!(
        story(&air.ups),
        [
            "one.jpg comes",
            "one.jpg: the phone is out of reach",
            "two.jpg comes",
            "two.jpg: the phone went back to a snapshot",
            "three.jpg comes",
            "three.jpg is there",
            "four.jpg comes",
            "four.jpg: the PC stopped listening",
        ]
    );
}

/// A push of `data` over infrared as `name`.
fn push_job(name: &str, data: Vec<u8>) -> Job {
    Job::ObexPush {
        on: Transport::Irda,
        name: String::from(name),
        mime: None,
        data,
        obex_max: 65_535,
        timeout: secs(60),
    }
}
