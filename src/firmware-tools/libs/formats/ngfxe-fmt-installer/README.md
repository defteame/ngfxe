<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fmt-installer

Installer formats: the installers Nokia shipped its data packages in, read as data and never run, down to the files of
an InstallShield set. A `fw-formats` library (`no_std`; every parser bounded, hostile input a typed error).

A path through a launcher reads `pkg.exe!/@overlay!/Disk1/@is/<folder>/<file>`. The tests build their installers in
code (`tests/formats.rs`, `tests/hostile.rs`); `tests/corpus.rs` walks every real installer where the firmware library
and the corpus are.

## Credits

Written from the files themselves. Two readers of these formats were read for facts and none of their code is used:
[unshield](https://github.com/twogood/unshield) (MIT), for the InstallShield cabinets' versions and split files, and
[libmspack](https://github.com/kyz/libmspack) (LGPL-2.1), for the cabinet checksum [R].
