<!-- SPDX-License-Identifier: MPL-2.0 -->

# Releasing ngfxe

The maintainers' order of work for a release, from the commit to a checked release.

A release is a tag, `vX.Y.Z`, on a commit of `main`. Pushing the tag starts
[`release.yml`](../../.github/workflows/release.yml), which builds what the change since the previous release touched,
makes the GitHub Release and deploys to prod.

Every release carries the programs for Windows and the Android app.

The product has one version, the tag's, which `cargo xtask release version` reads. The tagged commit's own version
numbers must equal it. Nothing compares the two, so step 3 of [Before tagging](#before-tagging) does.

## Before tagging

1. The commit is on `main`, and dev has built and deployed its app.

   A release never builds the app. It takes the build dev made and deployed of this commit, or of an older one with
   the app unchanged since, while:

   - that build is kept (90 days);
   - its run is among dev's newest 100 on `main` (the walk's bound).

   Every release needs one, since it builds the Android app over it. Without one it stops at its plan and says the way
   through (`deploy/release/dev-build.mjs`).

   Such a release cannot be made from an older commit whose build has expired, or whose run is no longer among those.
   In that case, run dev by hand with `app: rebuild` (it builds and deploys `main`'s head), then tag `main`'s head.

2. The gate's long tier passes on it: `cargo xtask validate --tier long` ([the gate](../../CONTRIBUTING.md#the-gate)).

   [Setup](../../CONTRIBUTING.md#setup) names the data folders the firmware tiers need, the long tier among them.

   On Windows the gate leaves out the Android app's steps. Run them on a Mac or Linux, where
   `cargo xtask android setup` has fetched the tools: `cargo xtask android test`. It alone finds a call in the app's Java
   half that Android 10 does not have. GitHub's runner builds the app without that look.

   The [counts](../decisions.md#counts) that lay out the desktop app and the Android app must still fit their source. The
   row `counts-fit` fails where a busy function has lost its counts (one with 1 % of the counted work) or less than 95 %
   of the work fits. It looks at the desktop's on Windows, and at Android's on a Mac or Linux with the Android app's
   tools. `cargo xtask counts check --built` is the row alone. The release's own builds (`--counts-required`) fail for
   the same, and for a missing file: the Android app is never released without `data/counts/android.counts`, nor the
   desktop app without `data/counts/machine.counts`. Then make them anew, on the commit the release will be made of:

   - both need the phones' images in `NGFXE_CACHE` (all of Android's are in ngfxe's registry: `ngfxe images fetch`) and
     `rustup component add llvm-tools`;
   - the desktop's on Windows: `cargo xtask counts make`, about half an hour on eight cores;
   - Android's on a Mac, with a virtual device of 64-bit ARM running and `adb` on the `PATH`:
     `cargo xtask counts make --android emulator-5554`, about a quarter of an hour on an Apple M2.

   The command replaces the file. Commit it, then run the row once more.

   Some of the gate can only run on Windows. What of that needs no phone's image also runs on GitHub's Windows machines,
   started by hand on any branch: the tests of the crates that talk to the system, and the rows `desktop-studio` and
   `desktop-update` ([`windows.yml`](../../.github/workflows/windows.yml)).

   ```sh
   gh workflow run windows.yml --ref main
   ```

3. The version and the changelog are in the commit the tag will point at, never after.

   The release's version is:

   - `Cargo.toml`'s workspace version;
   - the gateway chart's `version` and `appVersion` (`deploy/charts/ngfxe-gateway/Chart.yaml`, which packaging sets
     anyway);
   - the version of the web workspace's packages (each `package.json`, and `package-lock.json` with them).

   `CHANGELOG.md`'s section for it carries its date.

4. The programs list and download every flash image of ngfxe's public registry.

   On Windows, from the commit the tag will point at:

   ```sh
   cargo xtask desktop --bundle --version X.Y.Z
   cargo xtask release images --zip target/desktop-packages/ngfxe-windows-x64-portable.zip
   ```

   The second reads the registry's index and its parts itself. It then holds `ngfxe.exe` and the desktop app of that
   zip to what it read: each image listed, none besides, each downloaded.

   - It works in a scratch folder and starts no phone. The app runs on a desktop of its own, so no window shows.
   - It downloads every image twice from the public address, so the gate does not run it.

5. The environment `android` holds the key that signs the Android app, in two secrets:

   - `NGFXE_ANDROID_KEY`: the key's file (PKCS #12) in base64;
   - `NGFXE_ANDROID_KEY_PASSWORD`: its password.

   `v*` tags alone may use that environment. The key's owner files the two once, by ngfxe's hosting. A release without
   them stops in its first minutes, at `android key`, with nothing built or published.

   The key's certificate is [`deploy/android/release.pem`](../../deploy/android/release.pem), and a file signed with any
   other key is refused. Android takes an update only from the same key, so a lost key means that no installed app can be
   updated. Its owner keeps a copy outside GitHub, which never gives a secret back. A fork signs with a key of its own and
   puts that one's certificate there.

6. The repository's switches:

   - the variables `NGFXE_ACTIONS` and `NGFXE_PUBLISH` both `on` (without them the workflow runs nothing);
   - release immutability off. The workflow makes the Release, or edits the one its tag has already, and then
     uploads its files. An immutable Release would refuse them once published.

7. The programs build on GitHub.

   This shows, before the tag, that GitHub's runner can still build the Android app: it takes Google's tools from the
   Android SDK in the runner's image, which GitHub renews. It also builds the desktop programs, which then need not be
   built after the tag. GitHub takes the better part of an hour for them. Started on `main` once the commit the tag will
   point at is pushed, that hour runs before the tag:

   ```sh
   gh workflow run desktop.yml --ref main
   ```

   It waits for dev's build of the commit, then builds the programs at the version `Cargo.toml` names. It publishes
   nothing. The release builds the Android app again and signs it. It takes the desktop files where they are of the
   tagged commit, at the tag's version and over the app build it ships, each as that run made it, and waits for a run
   that still goes. Otherwise it builds them itself, and says why (`deploy/release/desktop-ahead.mjs`).

   - The run is kept a week. After a new commit, or a failure, start a new one: a re-run's files stand beside the first
     ones, and the release takes neither.
   - Tag once its job `plan` has begun. It refuses a version whose tag is there.
   - Its artifact `desktop` holds the very files the release will attach, so step 4 can be done on them.
   - Where its `android app` says that the runner's SDK lacks a tool or has other files, GitHub's image has moved on. Move
     the row in `deploy/android/tools.toml` to a version the image has, and set the tools up with it.

8. The issues this release finishes are in the milestone *Next release*.

   An issue goes there once its work is on `main` and the public app will have it. A phone the public app hides (its
   family's flag, `models.early` or `models.next`, off in `deploy/env/prod.json`,
   [feature flags](../reference/flags.md)) stays out. This does it, for one issue or several:

   ```sh
   cargo xtask release note-fixed 114
   cargo xtask release note-fixed 114 --go
   ```

   The first shows what it would do, the second does it. Somebody else's report also gets the comment "Fixed, comes
   with the next release."

## Tagging

Only the maintainers push `v*` tags. A ruleset lets no one else make them.

The tag is annotated, plain SemVer (no pre-release, no build metadata), and points at the commit above.

Push that tag alone:

```sh
git tag -a vX.Y.Z -m "ngfxe X.Y.Z" COMMIT
git push origin vX.Y.Z
```

`site-v*` tags are not releases. They deploy [the landing page alone](#the-landing-page-alone).

## What the workflow does

Its jobs, in the order they wait on each other:

1. `tools` builds xtask once. It reads:

   - the version (`cargo xtask release version`);
   - the release just below that version (`release previous`);
   - the desktop files the release attaches, each program's portable zip (`release downloads`).

   It stops the release where the runner's Android SDK cannot build the app (step 7 of
   [Before tagging](#before-tagging)). `android key` stops it where the app's signing key is missing (step 5). Until
   both are through, no job but `tools on windows` starts.

   `plan`, `app catalogue` and `desktop update manifest`, which hold a token or a key, run that build and compile
   nothing. The same goes for `android sign`. The build jobs that run xtask (`gateway`, `app site`, `android app` and
   `desktop`), which hold only the assets' read key, compile no xtask of their own. `desktop` runs the build of
   `tools on windows`, a job that builds xtask once for Windows, the others that of `tools`. `desktop built ahead` holds
   a token too, and runs no xtask.

2. `plan` works out what the change since that release touched (`cargo xtask affected`). For a first release, that is
   everything. It also finds dev's build of the app (step 1 of [Before tagging](#before-tagging)) and writes the
   Release's notes.

3. The gateway:

   1. `gateway` builds and tests it from the tag.
   2. `gateway publish` publishes its image and its chart to GHCR at the version. Where the gateway is untouched, it
      tags the previous release's image anew and repackages its chart.
   3. `gateway landed` waits, ten minutes at most, for prod's deployment to run that image.

4. The app:

   1. `app from dev` takes dev's build.
   2. `app site` renders prod's files over it.

   `app catalogue` writes prod's images manifest and its signed registry index.

5. The site: `site-build` builds it from the tag for prod.

6. The desktop programs:

   1. `desktop built ahead` looks for the ones built before the tag (step 7 of [Before tagging](#before-tagging)).
   2. `desktop` hands those on, or builds them on Windows from dev's app build (up to two hours).
   3. `desktop update manifest` makes their signed update manifest, what the programs check an update against.

   Where the change leaves them untouched and the release below has every file this one attaches, they are not built.
   That release's files are attached again, with an update manifest made for this version.

7. The Android app, built anew in every release:

   1. `android app` builds its file from the tag and dev's app build, unsigned.
   2. `android sign` signs it with the project's key, holds it to the project's certificate and checks it as a release's
      file (`cargo xtask android check --signed`). It does nothing else.

8. `github release` runs once:

   - every deployable the plan says the change touched was built;
   - the gateway landed;
   - the catalogue and the update manifest were made;
   - the Android app was signed.

   It looks first that every file a release has is there (`cargo xtask release files`, `deploy/release/complete.mjs`),
   and makes no Release where one is missing. Then it makes the Release *ngfxe X.Y.Z* as a draft (or edits the one its tag
   has), with its notes, and uploads the files. It publishes the Release once GitHub has each of them, by its size and its
   SHA-256.

9. Once the Release is out:

   1. `app deploy` deploys the app to prod's app Worker.
   2. `site deploy` deploys the landing page to prod's site Worker, with its schemas under `/schemas/`.

   Either runs only where the change touched it. They come last because their links lead to the Release's files.

Notes:

- Jobs that hold a deployment's secret run in the `release` environment, whose secrets reach `v*` and `site-v*` tags
  alone. Where that environment names reviewers, these jobs wait for one of them.
- `gateway publish` (held by the publish guard) and `github release` run outside `release`, with the run's own token.
  So a reviewer of `release` never holds the gateway back.

### When a job fails

A job that failed fails the run. The Release is not made, and the app and the landing page stay as they are, unless it
was one of the last two jobs. But where the plan leaves the desktop programs unbuilt
(step 6 above), a failed `tools on windows` does not stop the Release. A re-run checks out the tagged commit again, so
it serves only a cause outside that commit (a service, a setting).

- Where `github release` itself fails after making it, the Release stays a draft, which nobody else sees, until that
  job's re-run uploads the files and publishes it.
- Where the Release is out and `app deploy` or `site deploy` failed, people get the new programs, and prod keeps the app
  or the page it had. Both go on working beside the new release: the links lead to its files, and the gateway has served
  that app since it landed. Nothing has to be taken back. Run the failed job again, as below. Where that cannot help, the
  next patch brings the app. The landing page can go out before it, [alone](#the-landing-page-alone).
- Where the cause is outside the tagged commit, run the failed jobs again once it is fixed, with *Re-run failed jobs*.
  - Do it within a week. The xtask build the jobs share is kept seven days.
  - Never re-run the whole run. It would publish the gateway's image again at the same version, with another digest.
- Do not withdraw a published Release, and do not take a file out of it. The links would lead to the release before it,
  or to nothing. What is wrong with it is mended in the next patch.
- Where the cause is in the tagged commit itself, it is fixed on `main` and released under the next patch's tag,
  `vX.Y.(Z+1)`. Until then prod keeps what this run deployed.

## The landing page alone

Between two releases, a tag `site-v*` deploys prod's landing page from a commit of `main`. Nothing else of prod changes:
not the app, the gateway or the catalogue. No GitHub Release is made, and the latest one stays the latest. Pushing the
tag starts [`site.yml`](../../.github/workflows/site.yml), and never `release.yml`, which `v*` tags alone start.

1. The page is right on dev. Dev builds and deploys it from every push to `main` that touches it.
2. The commit is the head of a push to `main`, and its runs there are green, dev's among them.
3. Tag it, and push that tag alone. Name it after the newest release, with a number from the second on
   (`site-vX.Y.Z-2`). Only the maintainers can push it, as with `v*`:

   ```sh
   git tag -a site-vX.Y.Z -m "ngfxe.com after X.Y.Z" COMMIT
   git push origin site-vX.Y.Z
   ```

Its jobs wait on each other:

1. *A green commit of main* (`checked`) stops the run where step 2 doesn't hold, and says why
   (`deploy/release/main-green.mjs`).
2. `site-build` and `site deploy` are the release's own two jobs, step for step. `cargo xtask deploy check` fails where
   they differ.

It waits for a release that still runs, and a release waits for it. Where it fails, prod keeps the page it had.

To check it, open [ngfxe.com](https://ngfxe.com) in a browser that holds no cookie of the site, and follow its download
links.

To go back, revert the page's change on `main` and tag that commit as above. Any later release deploys the page of its
own commit where the page changed since the release before it.

## Checking the release

- Every job that ran succeeded. The ones skipped are those the plan found untouched.
- The Release has its notes and its files: each portable zip, `ngfxe-update.json` and its `.sig`, and
  `ngfxe-android.apk`. GitHub shows each file's SHA-256 beside it.
- An Android device that has the version before offers the new one (*Check now* in the *Settings* menu), and the file
  installs over it.
- From a browser that holds no cookie of the site:
  - [ngfxe.com](https://ngfxe.com) and the app open;
  - `app.ngfxe.com/try/6220` runs a phone;
  - `https://ngfxe.com/schemas/ngfxe.registry-1.schema.json` answers as JSON Schema to a page of any origin.
- These two download:
  - `https://github.com/defteame/ngfxe/releases/latest/download/ngfxe-windows-x64-portable.zip`;
  - `https://github.com/defteame/ngfxe/releases/latest/download/ngfxe-android.apk`.
- `cargo xtask release images --version X.Y.Z` passes on Windows: the programs of the zip the release attaches list and
  download every flash image of the public registry (step 4 of [Before tagging](#before-tagging) says how).
- Without logging in, `helm pull oci://ghcr.io/defteame/charts/ngfxe-gateway --version X.Y.Z` and
  `docker pull ghcr.io/defteame/ngfxe-gateway:X.Y.Z` work.
- The next push to `main` deploys dev as the next patch's build, `X.Y.(Z+1)-dev.N`.

## After the release

An issue is closed when a release has its change, not when the change reaches `main`. Once the Release is published:

```sh
cargo xtask release close --version X.Y.Z
cargo xtask release close --version X.Y.Z --go
```

The first shows the plan and writes nothing. The second:

1. renames the milestone *Next release* to `X.Y.Z`, and makes a new *Next release*;
2. closes each of its issues as completed. On somebody else's it then comments "Released in X.Y.Z." with the
   changelog's line. Our own get no comment;
3. closes the milestone.

It reads each issue before it writes. Where it stops halfway, run it again: it goes on from there, and never comments
twice.

It leaves an issue alone, and says so, where somebody opened it again after the release, where it was closed as not
planned, and where the public app hides its phone. It also names what doesn't fit together, for you to look at: an
issue that the commits name and the milestone doesn't hold, or that the milestone holds and the changelog doesn't name.
