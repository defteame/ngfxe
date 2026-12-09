<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fmt-fat

FAT12 and FAT16 volumes read: the folders and files with their long names, attributes and times, each file's clusters and
bytes. A `fw-formats` library (`no_std`, over a volume's bytes, whatever flash store they came from) that writes nothing
and reads no FAT32.

A volume is hostile until read. A cluster chain that loops, leaves the volume or meets a free cluster ends there, and the
file says it is short; folders are read to a caller's depth and count; a long name counts only when its parts are in order
and carry its short name's checksum.

## Sources

Microsoft's FAT specification of August 2005 (volumes, directory entries, long names), read for facts.
