<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fmt-pm

Permanent memory: the `.pm` text, the PMM reader and the FileManager reader, where a phone's own data is held back
(every `.pm` value is sensitive and released only where a policy reveals it). A `fw-formats` library (`no_std`,
bounded: hostile bytes give findings, never a panic).

Its reading shares no code with the PMM writer (`ngfxe-fw-write`): the format is implemented twice from its
description. The tests build their stores in code (`tests/formats.rs`); `ngfxe-tests`' trial `pm_readings` reads the
corpus's `.pm` files and images.
