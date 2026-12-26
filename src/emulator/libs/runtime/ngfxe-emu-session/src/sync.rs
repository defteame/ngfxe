// SPDX-License-Identifier: MPL-2.0

//! What passes between the host and the operator's Sync service, converted between the framework's form
//! (`ngfxe_emu_core::sync`) and the protocol's ([`SyncEntry`], [`SyncReport`]). Both conversions are pure, so a replay
//! converts the same.

use alloc::vec::Vec;

use ngfxe_emu_core::sync as core_sync;
use ngfxe_emu_proto::payload::{SyncCounts, SyncEntry, SyncReport, SyncStage, SyncStore};

/// Entries for the phone, as the node takes them.
#[must_use]
pub(crate) fn entries(all: &[SyncEntry]) -> Vec<core_sync::SyncEntry> {
    all.iter()
        .map(|e| core_sync::SyncEntry {
            content_type: e.content_type.clone(),
            data: e.data.clone(),
        })
        .collect()
}

/// The service's report, as the session's event carries it.
#[must_use]
pub(crate) fn report(r: core_sync::SyncReport) -> SyncReport {
    let entries = |all: Vec<core_sync::SyncEntry>| -> Vec<SyncEntry> {
        let one = |e: core_sync::SyncEntry| SyncEntry {
            content_type: e.content_type,
            data: e.data,
        };
        all.into_iter().map(one).collect()
    };
    SyncReport {
        stage: match r.stage {
            core_sync::SyncStage::None => SyncStage::None,
            core_sync::SyncStage::Running => SyncStage::Running,
            core_sync::SyncStage::Done => SyncStage::Done,
            core_sync::SyncStage::Ended => SyncStage::Ended,
            core_sync::SyncStage::Silent => SyncStage::Silent,
        },
        counts: r
            .counts
            .into_iter()
            .map(|c| SyncCounts {
                store: match c.store {
                    core_sync::SyncStore::Contacts => SyncStore::Contacts,
                    core_sync::SyncStore::Calendar => SyncStore::Calendar,
                    core_sync::SyncStore::Notes => SyncStore::Notes,
                },
                added: c.added,
                changed: c.changed,
                deleted: c.deleted,
                sent: c.sent,
                refused: c.refused,
            })
            .collect(),
        entries: r.entries.map(entries),
        unsure: r.unsure,
        refused: entries(r.refused),
        short: r.short,
    }
}
