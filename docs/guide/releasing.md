<!-- SPDX-License-Identifier: MPL-2.0 -->

# Releasing ngfxe

A release is a tag, `vX.Y.Z`, on a commit of `main`. The product has one version, the tag's (`cargo xtask release
version` reads it), which the tagged commit's own version numbers must equal: nothing compares the two, so step 3
below does. Pushing the tag starts [`release.yml`](../../.github/workflows/release.yml), which builds what the change
since the previous release touched, deploys it to prod and makes the GitHub Release. This page is the maintainers'
order of work, from the commit to a checked release.

## Before tagging

1. The commit is on `main`, and dev has built and deployed its app. A release never builds the app: it takes the
   build dev made and deployed of this commit, or of an older one with the app unchanged since, while that build is
   kept (90 days) and its run is among dev's newest 100 on `main` (the walk's bound). Without one it stops at its plan
   and says the way through (`deploy/release/dev-build.mjs`). An older commit whose build has expired, or whose run is
   no longer among those, cannot be released as itself: run dev by hand with `app: rebuild` (it builds and deploys
   `main`'s head), then tag `main`'s head.
2. The gate's long tier passes on it: `cargo xtask validate --tier long` ([the gate](../../CONTRIBUTING.md#the-gate)).
3. The version and the changelog, in the commit the tag will point at, never after: the release's version is
   `Cargo.toml`'s workspace version, the gateway chart's `version` and `appVersion`
   (`deploy/charts/ngfxe-gateway/Chart.yaml`, which packaging sets anyway) and the web workspace's packages' (each
   `package.json`, and `package-lock.json` with them); `CHANGELOG.md`'s section for it carries its date.
4. The repository's switches: the variables `NGFXE_ACTIONS` and `NGFXE_PUBLISH` both `on` (without them the
   workflow runs nothing), and release immutability off: the workflow makes the Release, or edits the one its tag has
   already, and then uploads its files, which an immutable Release would refuse once published.

## Tagging

Only the maintainers push `v*` tags: a ruleset lets no one else make them. The tag is annotated, plain SemVer (no
pre-release, no build metadata) and points at the commit above; push that tag alone:

```sh
git tag -a vX.Y.Z -m "ngfxe X.Y.Z" COMMIT
git push origin vX.Y.Z
```

## What the workflow does

Its jobs, in the order they wait on each other. Jobs that hold a deployment's secret run in the `release` environment,
whose secrets reach `v*` tags alone, and wait for one of its reviewers where it names any. `gateway publish` (held by
the publish guard) and `github release` run outside it with the run's own token, so a reviewer of `release` never holds
the gateway back.

1. `tools` builds xtask once and reads the version (`cargo xtask release version`), the release just below it
   (`release previous`) and the files the release attaches (`release downloads`: each desktop program's portable zip).
   `plan`, `app catalogue` and `desktop update manifest`, which hold a token or a key, run that build and compile
   nothing; the build jobs that run xtask (`gateway`, `app site` and `desktop`), which hold only the assets' read
   key, compile their own.
2. `plan` works out what the change since that release touched (`cargo xtask affected`; for a first release,
   everything), finds dev's build of the app (above) and writes the Release's notes.
3. The gateway: built and tested from the tag (`gateway`), then its image and its chart published to GHCR at the
   version (`gateway publish`; where the gateway is untouched, the previous release's image tagged anew and its chart
   repackaged), then `gateway landed` waits, ten minutes at most, for prod's deployment to run that image.
4. The app: dev's build (`app from dev`), prod's files rendered over it (`app site`), deployed to prod's app Worker
   (`app deploy`); `app catalogue` writes prod's images manifest and its signed registry index.
5. The site: built from the tag for prod (`site-build`) and deployed to prod's site Worker (`site deploy`), its
   schemas under `/schemas/`.
6. The desktop programs: built on Windows from dev's app build (`desktop`, up to two hours), then their signed
   update manifest (`desktop update manifest`), what the programs check an update against. Where the change leaves
   them untouched and the release below has every file this one attaches, they are not built: that release's files
   are attached again, with an update manifest made for this version.
7. `github release`, last: once every deployable the plan says the change touched was built and deployed, the
   gateway landed, and the catalogue and the update manifest were made. It makes the Release *ngfxe X.Y.Z* (or edits
   the one its tag has), with its notes, and uploads the desktop programs' zips and their signed update manifest.

A job that failed fails the run, and the Release is not made; where `github release` itself fails after making it, the
Release stands without all its files until that job's re-run uploads them. A re-run checks out the tagged commit
again, so it serves only a cause outside that commit (a service, a setting): once it is fixed, run the failed jobs
again (*Re-run failed jobs*, within a day: the xtask build the jobs share is kept one day), never the whole run, which
would publish the gateway's image again at the same version with another digest. A cause in the tagged commit itself
is fixed on `main` and released under the next patch's tag, `vX.Y.(Z+1)`; until then prod keeps what this run
deployed.

## Checking the release

- Every job that ran succeeded; the ones skipped are those the plan found untouched.
- The Release has its notes and its files: each portable zip, `ngfxe-update.json` and its `.sig`; GitHub shows each
  file's SHA-256 beside it.
- From a browser that holds no cookie of the site: [ngfxe.com](https://ngfxe.com) and the app open, and
  `app.ngfxe.com/try/6220` runs a phone; `https://ngfxe.com/schemas/ngfxe.registry-1.schema.json` answers as JSON
  Schema to a page of any origin.
- `https://github.com/defteame/ngfxe/releases/latest/download/ngfxe-windows-x64-portable.zip` downloads.
- Without logging in: `helm pull oci://ghcr.io/defteame/charts/ngfxe-gateway --version X.Y.Z` and
  `docker pull ghcr.io/defteame/ngfxe-gateway:X.Y.Z` work.
- The next push to `main` deploys dev as the next patch's build, `X.Y.(Z+1)-dev.N`.
