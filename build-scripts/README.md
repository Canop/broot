# build-scripts

These scripts are only useful for building the distributed broot binaries hosted
on the deployment server. If you just want to install or build broot for
yourself, you don't need anything here — see <https://dystroy.org/broot/install>.

They may be run from anywhere; each resolves paths against the repo root.

## Building a release

No single machine can build every target (macOS needs a Mac, `armv7-musl` needs
Linux), so a release is built on both and assembled through a staging server.

1. Commit and push, then on **each** machine (Mac and Linux):

       ./build-scripts/build-all-targets.sh

   Builds this host's targets and pushes `build/` to the staging server, keyed by
   `<version>-<commit>`. Targets already staged under that key are skipped, so a
   re-run after a failure only builds what's missing; `--force` rebuilds them all.
   Any new commit changes the key, so everything is rebuilt. It warns when
   HEAD isn't `origin/main`.

2. On one machine, assemble and package:

       ./build-scripts/release.sh

   Refuses to go on unless HEAD is exactly `origin/main` (not unpushed, not
   behind) and no `v<version>` tag exists on origin at another commit. Then
   fetches the staged artifacts, checks every target is present, verifies each
   binary, and produces `broot_<version>.zip` and `dist/`, the files of the
   GitHub release (see [The archives](#the-archives)).

   `--dry-run` packages without committing to a release, to inspect `dist/`:
   it neither stops nor asks, but lists at the end everything a real release
   would stop on or ask about (exiting with 1 if it would stop).

3. Publish:

       ./build-scripts/deploy.sh

   rsyncs `build/` and the zip straight into the download directory on the
   server. Nothing goes through `~/dev/www/dystroy`: that tree mirrors the whole
   site on each machine, so pushing it from one machine republishes its stale
   copy of everything the other machines deployed. Previous zips are left in
   place, so old versions stay downloadable.

   It then creates and pushes the `v<version>` tag on HEAD (retrying when GitHub
   fails transiently), runs `github-release.sh`, and runs `website/deploy.sh`,
   last, so the site never describes a version whose binaries aren't online yet.

   `github-release.sh` creates the GitHub release from that tag as a **draft**,
   with the files of `dist/` and the version's `CHANGELOG.md` section as notes;
   when the release already exists, its files are replaced instead. If it fails,
   `deploy.sh` warns and goes on with the website: fix the cause, then run
   `./build-scripts/github-release.sh` alone. It refuses a dry run's `dist/`.

   Both need `gh`, logged in to github.com (`gh auth login`); `deploy.sh` checks
   it before building.

4. Review the draft on GitHub, edit its notes if needed, and publish it.

Staging and deploy settings come from `build-scripts/_local.sh` (see below).
Without staging, `release.sh` only accepts a local build in a dry run, as no
host builds every target, and `deploy.sh` won't run without `BROOT_DEPLOY_TARGET`.

A dirty tree doesn't block either step, but both ask first: `build-all-targets.sh`
offers to stage it anyway (recorded in a `<version>-<commit>.dirty` marker beside
the staging dir, and already-staged targets are then rebuilt rather than reused),
and `release.sh` reports every host that staged uncommitted work before packaging.
Set `BROOT_YES=1` to answer yes to all of it without a terminal.

## The archives

`broot_<version>.zip` holds the contents of `build/`, with no wrapping directory:

    aarch64-apple-darwin/broot       one directory per triple
    x86_64-pc-windows-gnu/broot.exe
    ...
    completion/                      shell completion scripts
    default-conf/
    resources/                       the vscode-icon font
    broot.1                          man page
    CHANGELOG.md
    README.md
    install.md
    version                          read by the website to show the current version

`dist/` holds exactly the files of the GitHub release: that zip, one archive per
target, and `sha256sums`. Each per-target archive is a `.tar.gz` (a `.zip` for
Windows) unpacking to a single directory:

    broot-v<version>-<triple>/
        broot                        broot.exe on Windows
        broot.1
        completion/
        CHANGELOG.md
        LICENSE
        README.md

On the server, `deploy.sh` also publishes two legacy paths used by third-party
install scripts, outside the zip and `dist/`: `x86_64-linux`, a link to
`x86_64-unknown-linux-gnu`, and `x86_64-unknown-linux-gnu.2.28`, a copy of it.

## Targets

The release matrix lives in `_targets.sh`. The linux gnu targets carry a glibc
suffix (e.g. `x86_64-unknown-linux-gnu.2.28`): cargo-zigbuild links them against
glibc 2.28, so they run on RHEL 8 and every more recent distribution. The suffix
is dropped from the `build/` and archive paths, and every gnu binary is checked
not to require a more recent glibc.

Which host builds a target that both can build (Windows, and every zig or ndk
target) depends on the order of the runs: the first to stage it wins, and the
others skip it, unless they run with `--force` or from a dirty tree, or both run
at the same time, in which case the last to push overwrites it. Set the host
column of a row to pin it to one OS.

## Machine-local config (`_local.sh`)

`build-scripts/_local.sh` holds per-machine settings and is **gitignored**, so it
never travels through git — **recreate it on each machine** that builds or deploys.
It's sourced by `_common.sh`.

| Variable | Used by | Required | Meaning |
|----------|---------|----------|---------|
| `BROOT_STAGE_HOST` | build-all-targets.sh, release.sh | for staged releases | ssh host every machine can reach; enables push/fetch of a multi-host release. Unset ⇒ single-host local builds. |
| `BROOT_STAGE_DIR` | build-all-targets.sh, release.sh | no — default `broot-staging` | staging dir on the server, relative to your ssh login home (or absolute, with a leading `/`). |
| `BROOT_RELEASE_BRANCH` | build-all-targets.sh, release.sh | no — default `main` | branch of origin the released commit must be. |
| `BROOT_DEPLOY_TARGET` | deploy.sh | yes, to deploy | rsync destination of the download dir, e.g. `dys@dystroy.org:prod/www.dystroy.org/broot/download`. Must end in `/broot/download`. |
| `BROOT_VM_SHARED` | win-deploy.sh | no — default `~/dev/storage/vm/shared` | folder shared with the Windows VM. |
| `BROOT_PUB_DIR` | termux-deploy.sh | no — default `$BROOT_WWW_DIR/pub` | destination for the Android/Termux binary. |
| `BROOT_WWW_DIR` | termux-deploy.sh | no — default `~/dev/www/dystroy` | local mirror of the site, still used to publish the Termux binary into its `pub/` dir. |

Set only what a machine actually needs (e.g. `BROOT_VM_SHARED` only where you run
`win-deploy.sh`). A full example:

```bash
# build-scripts/_local.sh  — per machine, gitignored

# Staged multi-host release builds (set on both the Mac and the Linux box):
BROOT_STAGE_HOST=dystroy.org
BROOT_STAGE_DIR=staging/broot-staging        # relative to ssh home, or absolute

# Publishing, on whichever machine runs deploy.sh:
BROOT_DEPLOY_TARGET="dys@dystroy.org:prod/www.dystroy.org/broot/download"

# Only if you use these on this machine:
BROOT_WWW_DIR="$HOME/dev/www/dystroy"              # termux-deploy.sh
# BROOT_VM_SHARED="$HOME/dev/storage/vm/shared"    # win-deploy.sh
# BROOT_PUB_DIR="$BROOT_WWW_DIR/pub"               # termux-deploy.sh
```

## Other scripts

- `build-target.sh <filter>` — build one target (`--list` to see them), e.g.
  `./build-scripts/build-target.sh aarch64-apple-darwin`
- `github-release.sh` — create or update the draft GitHub release from `dist/`;
  run by `deploy.sh`, run it alone after fixing a failure there
- `build.sh` — quick local `cargo build --release --features clipboard,sixel`
- `win-deploy.sh`, `termux-deploy.sh` — build and push a single Windows / Android binary
- `fix-win-toolchain.sh` — Linux-only mingw fixup (unused with the current setup)
- `_common.sh`, `_targets.sh` — sourced libraries, not run directly
