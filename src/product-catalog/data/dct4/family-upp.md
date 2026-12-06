<!-- SPDX-License-Identifier: MPL-2.0 -->

# The `upp` family — the UPP line

The DCT-4 phones on Nokia's UPP line of main (modem) ASICs. Each product type's facts are in its folder; the family's
counts are in [the generation's table](README.md).

## The product types

Most are GSM phones; 25 are CDMA and 15 TDMA (two of them GSM too), and six are terminals or car phones. 171 have one
node, the UPP. Seven add an OMAP1510 application node (the 9500 and 9500b, the 9300, 9300b and 9300i, the 6620 and the
7710), and two the TMS320DA250 auxiliary DSP (the 3300 and the 3300b) [D: `index.yaml`]. The census read the whole
DCT-4 library (`census:dct4`).

## The chip

The node is an ARM7TDMI MCU (big-endian, no MMU) and one Lead3 DSP whose program is in the MCU image. The dies, each a
row of [the overview's main ASICs](../OVERVIEW.md#main-asics-and-application-processors) with the product types that
carry it:

- UPP8M, with 8 Mbit of internal RAM: v1.x, v2.x, v3.x (v3.5 also in a 173-ball package, the 3220's), v4.x and v6.x;
- UPP4M, 4 Mbit: v2 (printed UPP V2.3 and UPP4M V2.4), v3 and v4.3;
- UPP2M, 2 Mbit: v1.0 and v2.x;
- UPPCosto v1.3, a UPP with most of the radio on the die;
- StUF, the 9300 line's UPP8M v4.2 die and 64 Mbit flash die in one package;
- the die behind ASIC id 2293, and UPP dies no document read names.

A product type may carry two, where its die changed at a hardware id. Its PMICs are the UEM line: UEM, UEMK, UEMK_EDGE,
UEMEK, UEMC and UEMCLite. Its RF ICs are HAGAR, Mjoelner, HELGO73A, Helga, HELGO85/86, Hugin+ and Honi, and the CDMA and
TDMA sets. Its panels run from 84 × 48 monochrome to 640 × 320 colour.
