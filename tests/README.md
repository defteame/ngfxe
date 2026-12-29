<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-tests

The trials: tests that span crates or need firmware, from goldens, scenarios and snapshots to the host-link, replay,
A/B, DSP, translator, web, desktop and content trials and the tools' corpus and archive trials. A `dev` package, never
shipped. The goldens are the machine's regression baselines: hashes and verdicts, never firmware bytes, changed only by
a [golden move](../CONTRIBUTING.md#golden-moves).

| Folder | Holds |
|---|---|
| `golden/` | the goldens: JSON verdicts, the tools' hash-only TSVs, the LLE trials' and the snapshot schema's |
| `golden/moves/` | one `<yyyy-mm-dd>-<slug>.moves` file per golden move, which the A/B holds it to |
| `golden/scenarios/` | the scenario goldens' shards (below) |
| `midlets/` | the test MIDlets (`cargo xtask midlets`) and the CLDC and MIDP declarations they compile against |
| `media/` | the media files the trials put on a phone, each made here, how written beside it |
| `scenarios/` | the scenarios, the menu sets' scripts, the builds' menu and landmark sets, a canned internet |
| `src/` | the library `ngfxe_tests`: the build table, dies and loud skips, the rigs, shared helpers |
| `tests/` | the trials, one binary per file |

## The builds a trial runs on

A trial names no build. It takes the table `ngfxe_tests::builds()` (`ngfxe-trial-builds`), runs on `trialled()` (the
verified and bring-up builds) and narrows by capability (`lle()`, `camera()`, `menus(..)`, `having(..)`, `selected()`
for `NGFXE_BUILDS`, …). A build's die comes from `ngfxe_tests::die`: the newest factory revision in `NGFXE_CACHE`.
`build_table.rs` pins the table in `golden/build-table.tsv`. A build id is written out only where the id is the pin.
To add a build, follow [its steps](../tools/testkits/ngfxe-trial-builds/README.md).

## The machine a trial runs

The rig (`ngfxe_tests::rig`) builds the machine `ngfxe run` would, in any `--dsp` mode, each option a field named after
its flag. `Rig::lle()` is `ngfxe run --dsp lle --net off --wdt-permissive`, `Rig::of(dsp)` the same in another mode,
`Rig::on_air(..)` the LLE machine on the default cell and `Rig::plain()` `ngfxe run --no-landmarks`. `lle_rig.rs` holds
each rig to its command line. `BareRig` runs the DSP sides on a bare bus.

## What the trials share

Helpers that two trials need live in `ngfxe_tests`, which the lab uses too. A trial's scratch folder is the test kit's
`TempDir`: removed on a pass, kept with its path printed on a failure or when its `NGFXE_…_KEEP` switch is on. Each
`NGFXE_*` knob is described in the module docs of the file that reads it. No source compiles another package's file by
`#[path]`.

## Loud skips

A trial without its input says why and does not pass; with `NGFXE_REQUIRE_CORPUS` set it fails. Rust has no skipped
status, so there are two forms:

- Without the corpus, a data root, a die or anything named at run time (a build, a file, an input): a `libtest-mimic`
  trial (`harness = false`) through `ngfxe_testkit::trial` (`absent`, `root_trial`, `on_die`), ignored with the reason
  in its name, which nextest and libtest count as skipped.
- Without a host tool (Node, a browser, WebView2, openssl, a camera, a CPU feature): a fixed-name `#[test]` that a
  `cargo xtask validate` step runs; `ngfxe_testkit::trial::skip` (`ngfxe_tests::skip::skip`) prints `SKIP <test>: <why>`
  into the step's log and the test returns early, which libtest reports `ok`.

`validate` reads these two forms and no other. A step with a test left out in the second form counts as skipped, not as
passed, and its line names the test and why; so does a step whose trials were all left out in the first form. A step
with some trials left out in the first form says how many, or counts as skipped too. A scenario tier that had no die
for a build counts as skipped and names the build.

The `--ignored` tests over a build's die or a person's package (web, desktop, session, replay, content) take the second
form too, so `check-scopes` can tie each to its validate row by name (`ngfxe_testkit::trial::root_or_skip` for a file
under a data root). Their die (`ngfxe_tests::die_or_skip`) is the build's reference die from `ngfxe factory`'s cache,
else the die laid from the installer alone (`<build>-bare`: `ngfxe factory build --no-product-file`); the log says which.
Only the tests of a person's package need a product file (`.pm`). Trials that call
`ngfxe_testkit::corpus::die_or_why` directly (the snapshot plans, the A/B) take the reference die only.

In the apps' end-to-end suites a `SKIP` line fails its step. `NGFXE_ALLOW_SKIPS` names a row that may skip in full
(`<binary>::<test>`), there and in any other step; the step then passes and its line lists each skip it allowed. A host
without Firefox, for example, runs:

```sh
NGFXE_ALLOW_SKIPS=web_app::the_app_starts_and_boots_the_die_to_idle_in_firefox cargo xtask validate --tier default
```

## The scenario goldens' shards

`golden/scenarios/<family>/<menus>.json` holds a menu set's checkpoints: those its builds share under `*`, a build's
under its id, each build's die in `_dies`. A build in bring-up has `golden/scenarios/<family>/bringup/<build>.json`.
The runner reads the shards as one golden (`ngfxe_scenarios::shards`); `ngfxe scenario accept` writes them back
canonical.

## The trials

Each trial's module docs say what it holds; `cargo xtask validate --tier <tier> --list` lists a tier's steps. A few:

| Trial | Holds | Tier |
|---|---|---|
| `golden_trials.rs` | the golden checkers on `ngfxe run`: boot guard and progress, the boot-order trace, keys | default |
| `scenarios.rs` | the scenario engine without firmware: scripts parse, goldens written back byte for byte | every |
| `snapshot_plans.rs` | a restored machine is the saved one, byte for byte | long |
| `factory.rs` | the die factory against the recorded dies, keys and inputs; whole dies in the long tier | every, long |
| `parity_ab.rs` | `ngfxe-ab`'s negative controls on a real die | default |
| `section_shapes.rs` | every section a registered board saves, against `golden/schema/shapes.tsv` | every |
| `camera_settings.rs` | every phone with a camera opens with every setting its page has for it, on images made in code | every |
| `hostlink_tools.rs` | gnokii and Gammu on the FBUS cable, in their Docker kit | long |
| `virtual_pc.rs` | the virtual PC: its links, gnokii's identify, infrared and OBEX, the replay log | default |
| `cable_serial.rs` | the cable as a serial port: Nokia PC Suite's opening, the modem's answers and the way back to FBUS | default |
| `internet_row.rs` | every build's internet on each DSP it offers: a canned page in both content settings, and a Java app over the air from the operator and from a site in both settings, and a Java app's own connections (http://, socket://, datagram://) to the canned echo with the relay on, on the packet data the apps give the phone, each within its measured end and 2 guest seconds (the app's own connections 11) | default |
| `tiku_load.rs` | the real-time suite's rows on the 6230 with no timing: the heavy load's eight scenes each to its end with its counts in its cells, two clips, a large JPEG zoomed, a call ringing with the vibra and the light, a photo taken | default |

## The DSP's checks

A failure names its check and clause. A clause not yet met is pinned as measured: the trial asserts the measured value,
and a change that moves a pin moves it with its reason. `dsp_image.rs` holds the DSP image and its tooling; the step
`differential-heavy` runs the core against the N-version reference over 10⁸ compared boundaries at its default scale.

The checks run on the six builds whose pins the build table carries (family A's RH-20 04.08 and 06.34, family B's RM-37
03.10, 04.10, 04.20 and 04.40) unless a row says otherwise. *Every LLE build* is each verified or bring-up build of the
table. *The first DSP generation* is those without NPL-5, RH-37 and RM-30, whose DSP is a later one.

| Check | Holds | Where |
|---|---|---|
| LLE boot and device sync | the MCU's unmodified boot releases the DSP once; its registration reaches a ready MCU, which answers and sends the device sync; the DSP reaches `main`'s first `IDLE`, every access decoded | `lle_machine.rs` |
| Liveness | 200 guest seconds, permissive watchdog: no reset or DSP stop, the phone powered, a `PN_ALIVE` probe answered by the DSP; in `lle_liveness.rs` (every LLE build) also every m2d record taken, no MIDI-player loop; starvations recorded, not asserted | `lle_liveness.rs`, `lle_runs liveness` |
| STI trace | from power-on past the MCU's first band scan, the DSP's STI writes and the decoder's reading, recorded, not required; any message must decode well-formed; the decoder's negative control | `lle_runs sti` |
| Determinism | two runs to 400 M steps (or the DSP's stop) byte-identical; three saves of the first, each restored and run to the same end; each save's round trip exact; the same on Linux is not run | `lle_runs determinism` |
| Replay on the reference | on every LLE build, the machine's DSP traced from power-on to `main`'s first idle and replayed on the independent reference (`ngfxe-c55x-ref`) with 0 divergences; the traced machine byte-identical to an untraced one at the trace's end | `c55x_replay.rs` (`replay machine`) |
| Soak under `Shadow` | 30 minutes, the HLE predicting beside the Lead3: the comparator's table at 200 s held to `lle_shadow six`'s pins; at 30 minutes every predicted class paired, none missing, outside a window or extra, no field mismatched (the song's end, unpredicted, stays pending); the calibration race's controls (`F2/03 → F2/04`) | `lle_soak shadow`, `lle_soak calibration`, `lle_shadow six` |
| Wake-ups | in both soaks, the registered wake-ups and their cadence, recorded against the DSP's RET writes and, in `Shadow`, the HLE's registrations | `lle_soak.rs` |
| Soak in LLE mode | 30 minutes, strict watchdog: no reset, 0 starvations, the phone powered at every sample, no DSP stop, every probe answered, every m2d record taken, the DSP's crash records in the API RAM zero; its first clause at 200 guest seconds | `lle_soak lle` |
| A `shadow` run is the `lle` run | sections byte-identical at 16 points of a 400 M-step boot; negative control: the `shadow` slot writes one API RAM byte, and the next comparison names the section | `lle_soak same` |
| Batch exact | the machine identical with and without the DSP-only batch and with and without run-ahead, over family B's first three idle band scans (468 M to 2,010 M steps); in the default tier, at 16 points from a fork before the batch's stretch | `lle_batch.rs` |
| Sound dialogues in `Shadow` | `F3`, `E8` and `E9` over the tones' flow and, on family A, the recorder's and voice tag's: the `E8` and `E9` classes with no field mismatched, none outside a window, missing or extra, the final pending counts pinned as measured; on `F3`, every m2d record taken and one `F3/02` from the DSP per set-up, each paired with HLE mode's | `lle_sound dialogues` |
| Tones | every `F3/00` tone within one analysis bin of the record's; the start-up tune's and Gallery tone's note onsets against the MIDI file's event times, per instrument after a fitted tempo and latency: every timed note within 10 ms, at least 8 timed. Pinned as measured: not met for the start-up tune on any build, met for the Gallery tone on family B | `lle_sound tones` |
| Codec path | rate and format recorded (8,000 frames a second, five 16-bit words a frame each way, the earpiece's to the mixer at 16 kHz); the mixer's output rate and rendered count as HLE mode's on the same die | `lle_sound codec` |
| AMR codec | on family A, the phone's AMR encoder and decoder bit for bit against the 3GPP reference on the TS 26.074 sequences T00–T20 and T22. Pinned as measured: MR475's encoder, called in phases, leaves the reference from the fourth to the twelfth frame of every sequence | `dsp_amr.rs` (`--ignored`) |
| Noisy channel | on RM-37 03.10, at each preset raw bit-error rate: the xCCH blocks' error rate against the air the DSP heard, beside the reference decoder's, and the reported RXQUAL, in preset bands | `lle_ladder.rs` |
| Scenarios | on both machines of every LLE build, `boot-idle`, `sms-in` and `sms-out` by the scripted user: every checkpoint on its golden hash, every log pattern matched, no reset | `lle_ladder.rs` |
| Uplink | on every LLE build, every block the MCU hands the DSP (`SEND_BLOCK`, the SDCCH and its SACCH) reaches the network as exactly that block | `lle_ladder.rs` |
| `Shadow` over the air | on the first DSP generation, through the registration and a short message: the radio-independent classes paired, no field mismatched, none missing or outside its window; radio classes printed, not checked | `lle_ladder.rs` |
| Battery sample | on every LLE build, the UEM's Tx-synchronised battery sample: a burst takes an armed sample | `lle_ladder.rs` |
| GPRS attach | on the six, NHL-4JX 05.41, NPL-5 03.17, RH-37 06.22 and RM-30 03.52 and 05.22, the SGSN's ATTACH REQUEST, ATTACH ACCEPT and ATTACH COMPLETE, the contention resolved, the polls answered, both TBFs ended | `lle_gprs.rs` |
| Volume | on every LLE build, each sound leaves the power chip at the code its board's references name at the defaults; a call's volume key moves its code a step; the loudest profile's key tone plays louder by its code's gain, within 1 dB | `volume_trial.rs` |
| Web LLE boot | the web build's LLE module boots RH-20 04.08 and RM-37 04.40 with the cell on the air, past the device sync, start-up tune and registration to the idle screen, to the native LLE run's folds, under Node and in headless Chrome | `web_core.rs` (`the_lle_module_boots_to_the_native_lle_folds`) |

The long tier runs most checks in the steps `lle-liveness-determinism`, `lle-soaks`, `long-lle-batch`, `lle-sound`,
`volume`, `dsp-amr`, `lle-ladder` and `lle-gprs`, plus the long legs of `lle_shadow`, `lle_codecs` and `lle_speech`. The default
tier runs `lle_machine`, `lle_liveness`, `lle_runs sti`, `replay machine` and `lle_batch`'s default leg among its
firmware trials, and `web_core` in the step `web-core`.

## Credits

Some trials hold ngfxe to other programs and data, all kept outside the repository:
[gnokii](https://github.com/pkot/gnokii) and [Gammu](https://github.com/gammu/gammu) (GPL-2.0), run in their Docker kit
(`hostlink_tools.rs`); [Unicorn](https://www.unicorn-engine.org) 2 (GPL-2.0), run as a separate program through its
Python package as the TIKU and WD2 boot trials' ARM reference (`src/tiku/arm_ref.py`); the
[SingleStepTests/ARM7TDMI](https://github.com/SingleStepTests/ARM7TDMI) vectors (MIT), through the test kit; and 3GPP's
speech codec test sequences (GSM 46.010 and 46.054, AMR 26.074), which the DSP's decoders are held to.
