// SPDX-License-Identifier: MPL-2.0

//! Shared plumbing: a command's arguments read (`args`), reports, processes (every cargo xtask starts:
//! [`process::cargo`]), what is read once a process ([`tree::PerRoot`]), the git file sources and a pattern list matched
//! ([`tree::any_glob`]); and what most commands read: the lexer the checks read Rust with (`lex`), repo-policy.toml
//! (`policy`), the workspace as cargo resolves it (`workspace`), the clock's dates (`time`), the pinned tools
//! (`tools`) and the JSON Schemas the assets' records are held to (`schema`).

pub(crate) mod args;
pub(crate) mod disk;
pub(crate) mod env;
pub(crate) mod generated;
pub(crate) mod lex;
pub(crate) mod load;
pub(crate) mod policy;
pub(crate) mod preflight;
pub(crate) mod process;
pub(crate) mod ratchet;
pub(crate) mod report;
pub(crate) mod repos;
pub(crate) mod roots;
pub(crate) mod schema;
pub(crate) mod slot;
pub(crate) mod space;
pub(crate) mod time;
pub(crate) mod tools;
pub(crate) mod tree;
pub(crate) mod workspace;
