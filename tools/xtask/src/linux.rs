// SPDX-License-Identifier: MPL-2.0

//! Linux and fuzzing (the usage's section of that name): the Linux leg in Docker, the default tier's (`docker`), and
//! every cargo-fuzz target for a while, the long tier's smoke (`fuzz`); with them the Docker engine as xtask drives it
//! (`engine`), which the hosted site's builds and trials run through too.

pub(crate) mod docker;
pub(crate) mod engine;
pub(crate) mod fuzz;
