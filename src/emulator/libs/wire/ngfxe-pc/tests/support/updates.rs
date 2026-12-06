// SPDX-License-Identifier: MPL-2.0

//! For the engine's tests: a job's result, read from the updates.

use ngfxe_pc::job::JobError;
use ngfxe_pc::{JobId, Outcome, Update};

/// The result job `id` finished with; a panic naming every update if it did not finish.
pub(crate) fn finished(ups: &[Update], id: JobId) -> &Result<Outcome, JobError> {
    ups.iter()
        .find_map(|u| match u {
            Update::Finished { id: i, result } if *i == id => Some(result),
            _ => None,
        })
        .unwrap_or_else(|| panic!("job {id} did not finish: {ups:?}"))
}
