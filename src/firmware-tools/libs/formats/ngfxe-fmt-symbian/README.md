<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fmt-symbian

Symbian images: what a BB5 package's Symbian partitions are, listed (core and extension ROMs, ROFS and ROFx, and the
version files read into the image's summary), and an EKA1 executable's image header with its exports and its DLL
reference table (`image`). The header before each image of a DCT-4 communicator's application processor, stored or
deflated (`ape`). And the files the system keeps its own data in: permanent file stores (`store`), the databases
in them (`database`) and their compressed text (`scsu`). A `fw-formats` library (`no_std`, bounded).

A file's bytes are a window of the image. A file outside it (a paged ROM's compressed part, a file a ROFx takes from
its core) keeps its name and length, and the outcome names the gap; no file of a tree is decompressed. A caller may give the
formats a layout rule (`formats_with`): a ROM its node holds in pieces (a WD2 core's flash space, die 1 after die 0) is
walked through them, and an extension ROM the rule finds inside a node is read there. The tests build their
images in code (`tests/formats.rs`, `tests/hostile.rs`); the BB5 corpus's real images are `ngfxe-tests`' trial
`bb5_corpus`.

## Credits

The layouts follow Symbian's `e32rom.h` and `rofs.h`, published under the Eclipse Public License 1.0 (EPL-1.0) with
[the Symbian kernel's source](https://github.com/SymbianSource/oss.FCL.sf.os.kernelhwsrv), and for EKA1 Nokia's S60
1.2 SDK (facts only); the code is written anew and checked on the images. The stores and the databases are as the files of
a 7610 and a 6600 have them; the compressed text is the Unicode Consortium's Technical Standard 6.
