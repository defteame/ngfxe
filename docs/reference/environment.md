<!-- SPDX-License-Identifier: MPL-2.0 -->

# The gate's environment

Every `NGFXE_*` variable that the gate and the developer commands (`cargo xtask`) read, and every one they set for a
program they start. This page is for contributors.

For each variable, the table shows who reads it, what holds while it is unset, and what it says. An empty value counts
as unset, except for `NGFXE_JDK`, `NGFXE_PROGUARD`, `NGFXE_WASM_NOINLINE`, `NGFXE_FOR_OTHERS`, `NGFXE_DESKTOP_APP`,
`NGFXE_TEST_TMP` and `NGFXE_WEB_DIST`. `cargo xtask help` prints the same table under "Environment".

Two kinds of variable are not here:

- The data roots and the variables the programs share (`NGFXE_CORPUS`, `NGFXE_FIRMWARES`, `NGFXE_CACHE`, `NGFXE_JOBS`,
  `NGFXE_REQUIRE_CORPUS`, …): the programs read them, xtask too, by the host's one table, `ngfxe-host`'s `roots::ENV`.
  `cargo xtask help` prints it after this page's table. Three of the data roots, `NGFXE_CORPUS`, `NGFXE_FIRMWARES` and
  `NGFXE_CACHE`, are in [where things are kept](../guide/running-ngfxe.md#where-things-are-kept).
- A test's or a tool's own knob that xtask neither reads nor sets: the docs of its test or tool describe it, or its
  program's usage does (the [trials](../../tests/README.md), the
  [test kit](../../tools/testkits/ngfxe-testkit/README.md), the [fuzz smoke](../../tools/fuzz/ngfxe-fuzz/README.md),
  the lab and the bench). A few such knobs are named in no docs or usage.

<!-- @generated begin environment: `cargo xtask gen env` -->
| Variable | Read by | Set by | Unset | What it says |
|---|---|---|---|---|
| `NGFXE_AB_CACHE_GB` | xtask: parity ab | — | 12 | the cap on the bases the A/B keeps (`<cache>/ab`), in gigabytes |
| `NGFXE_ALLOW_SKIPS` | xtask: validate | — | none: a row of the apps' end-to-end suites that skips loudly fails its step, and any other step with a skip counts as skipped | the rows allowed to skip, each by its full name (`<binary>::<test>`, separated by commas or spaces; no wildcard) |
| `NGFXE_ANDROID_HOME` | xtask: android | — | `<target>/xtask-tools/android/` | the folder the Android app's tools are unpacked in (`android setup`; about 4 GB) |
| `NGFXE_ANDROID_KEY` | xtask: android sign | — | the command refuses and signs nothing | the Android app's signing key, a PKCS #12 file in base64: a secret of the release workflow's environment `android`, never a flag, never printed |
| `NGFXE_ANDROID_KEY_PASSWORD` | xtask: android sign | — | the command refuses and signs nothing | that key's password, kept and handed over the same way |
| `NGFXE_DOCKER_BUILDER` | xtask: gateway image, app local-trial | — | docker's own builder | a buildx builder of one's own (`--builder` wins) |
| `NGFXE_FUZZ_SECS` | xtask: fuzz | — | 30 | each cargo-fuzz target's seconds (`--secs` wins) |
| `NGFXE_FUZZ_TOOLCHAIN` | xtask: fuzz | — | nightly | the toolchain cargo-fuzz runs on natively |
| `NGFXE_GATE_TMP` | xtask: validate | — | beside the target directory (`<target>-tmp`), or `tmp` in it where it is in the checkout | the temporary folder of every program validate starts (`TMP`, `TEMP`, `TMPDIR`, `NGFXE_TEST_TMP`) |
| `NGFXE_GUI_PATH` | xtask: validate | — | the apps' end-to-end suites run where `gui-path` says the branch touches what they test | `always`: they run whatever it says |
| `NGFXE_IDENTIFIERS` | xtask: check-citations | — | none: the check's own kinds alone, and its note says so | a file of further words and patterns `check-citations` refuses, kept outside the repository: one a line, a literal or `re:` and a regular expression; a file it names that cannot be read fails the check |
| `NGFXE_JDK` | xtask: midlets, validate | — | a JDK unpacked under `<target>/xtask-tools/`, else `javac` on the path; with no JDK 8, the gate's `midlets` step skips loudly (a failure in the firmware profile) | a JDK 8's home, for the test MIDlets |
| `NGFXE_PARITY_AB` | xtask: validate | — | the default tier's A/B runs where the branch touches the parity path | `0`: the A/B step is off, whatever the profile |
| `NGFXE_PARITY_BASE` | xtask: parity-path, gui-path, validate | — | the merge base with main | the base the branch's range starts at |
| `NGFXE_PARITY_MOVES` | xtask: validate | — | the moves files the branch adds alone | one more moves file the gate's A/B takes |
| `NGFXE_PARITY_SCENARIO_MODE` | xtask: validate | — | the A/B's own | the gate's A/B's `--scenario-mode` (`record` when a move re-pins checkpoints) |
| `NGFXE_PROGUARD` | xtask: midlets, validate | — | ProGuard unpacked under `<target>/xtask-tools/`; without it, the gate's `midlets` step skips loudly (a failure in the firmware profile) | ProGuard (its folder or its jar), for the test MIDlets |
| `NGFXE_REGISTRY_KEY` | xtask: images catalogue, release update-manifest | — | the command refuses and writes no signed index or manifest | the publishing workflows' signing key: a workflow secret, never a flag, never printed |
| `NGFXE_REQUIRE_DOCKER` | xtask: docker, fuzz, phonetools | — | no answering Docker daemon is a loud skip | set: it is a failure |
| `NGFXE_SLOT` | xtask: the heavy-gate slot | — | the user's cache directory's `slot/` | the heavy-gate slot's directory |
| `NGFXE_SLOT_HELD` | xtask: the heavy-gate slot | the slot's holder, for every program it starts | a run that takes the slot waits in line | the process whose slot a run is within |
| `NGFXE_TAURI_CLI` | xtask: desktop | — | the target directory's tools, `PATH`, or installed on demand | cargo-tauri |
| `NGFXE_WASM_BINDGEN` | xtask: web, bench, xlat-web | — | the target directory's tools, `PATH`, or installed on demand | wasm-bindgen, at the pinned version |
| `NGFXE_WASM_OPT` | xtask: web, bench, xlat-web | — | a binaryen release under `<target>/xtask-tools/`, else `PATH` | wasm-opt |
| `NGFXE_WASM_NAMES` | xtask: web | — | a release's build | `1`: a named build for the profilers, the functions' names kept |
| `NGFXE_WASM_NOINLINE` | xtask: web | — | none | a pattern wasm-opt does not inline (`--no-inline=PATTERN`) |
| `NGFXE_UI_THEMES` | the app's and the studio's Vite builds | `web build` | the default theme alone | the UI themes built beside each page, from `--themes`, whatever the shell has |
| `NGFXE_UI_DIAG` | the app's Vite build | `web build` | the shape's own (the collector in the development shape alone) | `on`: the diagnostics collector beside the app's page in any shape, from `--diag`, whatever the shell has |
| `NGFXE_UI_SKINS` | the app's Vite build | `web build` | a page that asks its skins' files without a sum | the folder of the skin packages laid beside the page, whose sums it asks their files with |
| `NGFXE_FOR_OTHERS` | ngfxe-host, at build time | the builds for others | the repository's path is built in | set: a program built for others, which bakes no repository path in |
| `NGFXE_DESKTOP_APP` | the desktop programs' build scripts | `desktop` and the gate's desktop builds | the build fails | the page's folder the program embeds |
| `NGFXE_RELEASE` | ngfxe-update, at build time | `desktop --version`, `android build --version` | a developer's build, which never updates itself | the release's version the program knows itself by |
| `NGFXE_COUNTS_APART` | xtask, started as the compiler's wrapper | the builds laid out by the counts | xtask is itself | the folder where each crate's functions are kept whose counts do not fit |
| `NGFXE_TEST_TIME_SCALE` | the xlat-web browser trials (their own wait, the driver's slack) | npm check, from the host's load | 1: their own timers | how many times longer the web tests' own timers run on a host other runs load: 7.5 where a thread gets less than 0.95 of a core there |
| `NGFXE_TEST_TMP` | the end-to-end suites' and the web tests' scripts | validate: its temporary folder | the system's temporary folder | where the scripts make their downloads, browser profiles and scratch files |
| `NGFXE_BUILDS` | ngfxe-tests' per-build trials | validate | every build | the builds the per-build trial rows run on (`validate --builds`) |
| `NGFXE_GOLDEN_TRIALS` | ngfxe-tests' golden_trials | its step | its trials ignored | set: the golden trials run |
| `NGFXE_XLAT_LOCKSTEP` | ngfxe-tests' xlat_lockstep | its step | its trials ignored | set: the translator's lockstep trials run |
| `NGFXE_SNAPSHOT_PLANS` | ngfxe-tests' snapshot_plans | its step | its trials ignored | set: the snapshot plans run |
| `NGFXE_POC_LINK` | ngfxe-tests' poc_link | its step | its trials ignored | set: the PoC link's trials run |
| `NGFXE_AUDIT_STEPS` | ngfxe-tests' audit_boots | its step: 400M | 5 M | the sampled audit's steps of the boot |
| `NGFXE_AUDIT_FULL_STEPS` | ngfxe-tests' audit_boots | its step: 20M | 500 k | the full audit's steps |
| `NGFXE_BB5_FULL` | ngfxe-tests' bb5_corpus | the archive tier | its whole-collection trials ignored | set: they walk the whole BB5 collection |
| `NGFXE_SINGLESTEP_MAX` | ngfxe-testkit's SingleStepTests reader | the long tier: 0 | 2,000 vectors a file | the vectors a trial runs from each file, `0` all of them |
| `NGFXE_DIFF_SCALE` | ngfxe-c55x-kit's differential | its step: 2, unless the shell sets it | 1 | the heavy runs' multiplier |
| `NGFXE_WEB_DIST` | ngfxe-tests' web trials | their steps | the trial's own build | the web build's folder the trial serves |
| `NGFXE_GATEWAY_EXE` | ngfxe-tests' web_app | its step | the trial builds it | the gateway the step built |
| `NGFXE_SAME_CLI` | ngfxe-bench's same | its step | the trial fails without it | the ngfxe (with tiku) the step built, whose runs the bench's must equal |
| `NGFXE_DESKTOP_EXE` | ngfxe-tests' desktop_app | its step | the trial builds it | the desktop app the step built |
| `NGFXE_STUDIO_EXE` | ngfxe-tests' desktop_studio | its step | the trial builds it | the firmware studio the step built |
| `NGFXE_UPDATE_ZIPS` | ngfxe-tests' desktop_update | its step | the trial skips | the desktop app's portable zips of two releases the step built, `OLD.zip,NEW.zip`, each named by its version |
| `NGFXE_LINK_EXE` | ngfxe-tests' host-link trials | `phonetools`: the release build, or `--exe`'s | the trial's own binary as `ngfxe` | the `ngfxe` the trials run as the phone |
| `NGFXE_LINK_BUILDS` | ngfxe-tests' host-link trials | `phonetools`: `--build`'s, removed without it | every tested build | the builds they run on, a comma list |
| `NGFXE_LINK_KEEP` | ngfxe-tests' host-link trials | `phonetools`: `--keep`'s, removed without it | each run's files removed | the folder each run's files are kept in (the phone's log, a tool's transcript) |
| `NGFXE_S3_TRIAL` | ngfxe-images-publish's objects and ngfxe-cli's publish_s3 tests | `images s3-trial` | their trials skipped | the S3 stand-in's URL |
| `NGFXE_S3_TRIAL_KEY` | ngfxe-images-publish's objects and ngfxe-cli's publish_s3 tests | `images s3-trial` | their trials skipped | the stand-in's access key, made for the run |
| `NGFXE_S3_TRIAL_SECRET` | ngfxe-images-publish's objects and ngfxe-cli's publish_s3 tests | `images s3-trial` | their trials skipped | the stand-in's secret key, made for the run |
| `NGFXE_CENSUS_LIBRARY` | ngfxe-fw-census' kb_tables pair | `gen census --library` | every library's shard | the one library's shard written or checked |
| `NGFXE_PORT` | deploy/local's compose file | `app local-trial` | 8433 | the local stack's site port |
| `NGFXE_GW_PORT` | deploy/local's compose file | `app local-trial` | 8434 | the local stack's gateway port |
| `NGFXE_IMAGES_DIR` | deploy/local's compose file | `app local-trial` | ../ngfxe-images beside the checkout | the published images folder the local stack serves |
| `NGFXE_GW_ENV` | the gateway, in its containers | `gateway image`'s tests | the gateway's own | its environment (`local`, `prod`) |
| `NGFXE_GW_ORIGIN` | the gateway, in its containers | `gateway image`'s tests | the gateway's own | the origin it answers |
| `NGFXE_GW_INTERNET` | the gateway, in its containers | `gateway image`'s tests, `app local-trial` | the gateway's own | its internet: a canned folder (`canned:/…`) in the trials |
| `NGFXE_STORE_KEYS` | the app Worker's tests (`deploy/workers/app/worker.test.mjs`) | `deploy check` | their test of the files' bucket's keys skipped | the files' bucket's keys as the publisher names them, each with the path the app asks it by |
<!-- @generated end environment -->