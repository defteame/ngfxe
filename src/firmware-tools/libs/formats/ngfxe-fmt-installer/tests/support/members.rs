// SPDX-License-Identifier: MPL-2.0

//! A member resolver over named in-memory files, the way the VFS binds a set format to a directory: `SameDir`
//! members are the directory's own, `SiblingDirs` members sit in sibling directories.

#![allow(dead_code)]

use ngfxe_bytes::{Memory, Source};
use ngfxe_fw_core::entry::{MemberId, Name};
use ngfxe_fw_core::format::{MemberResolver, MemberScope};
use ngfxe_fw_core::{Error, OpCtx};

/// Files in a directory (`same`) and in its sibling directories (`siblings`).
pub(crate) struct Members {
    files: Vec<(String, Source, bool)>,
}

impl Members {
    pub(crate) fn new(same: Vec<(String, Vec<u8>)>, siblings: Vec<(String, Vec<u8>)>) -> Self {
        let mut files: Vec<(String, Source, bool)> =
            same.into_iter().map(|(n, b)| (n, Memory::source(b), true)).collect();
        files.extend(siblings.into_iter().map(|(n, b)| (n, Memory::source(b), false)));
        Members { files }
    }

    fn in_scope(&self, i: usize, scope: MemberScope) -> bool {
        match scope {
            MemberScope::SameDir => self.files[i].2,
            MemberScope::SiblingDirs => !self.files[i].2,
            MemberScope::ParentArchive => false,
        }
    }
}

impl MemberResolver for Members {
    fn find(&self, name: &str, scope: MemberScope) -> Option<MemberId> {
        (0..self.files.len())
            .find(|&i| self.in_scope(i, scope) && self.files[i].0.eq_ignore_ascii_case(name))
            .map(|i| MemberId(i as u32))
    }

    fn list(&self, _pattern: &str, _scope: MemberScope) -> Vec<MemberId> {
        Vec::new()
    }

    fn name(&self, m: MemberId) -> Option<Name> {
        self.files.get(m.0 as usize).map(|f| Name::utf8(&f.0))
    }

    fn open(&self, m: MemberId, _ctx: &OpCtx<'_>) -> Result<Source, Error> {
        self.files.get(m.0 as usize).map(|f| f.1.clone()).ok_or(Error::NotFound)
    }
}
