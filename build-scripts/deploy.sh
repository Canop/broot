#!/usr/bin/env bash
#
# Build the release, rsync it into the download directory on the server, tag it,
# create the GitHub release as a draft (github-release.sh), then deploy the
# website.
#
# Nothing goes through ~/dev/www/dystroy: that tree is a per-machine mirror of
# the whole site, so pushing it from one machine republishes stale copies of
# whatever another machine deployed. Each project sends its own subtree.
#
# Machine-specific settings live in build-scripts/_local.sh (gitignored):
#   BROOT_DEPLOY_TARGET  (required) rsync destination of the download directory

source "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/_common.sh"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

[[ -n ${BROOT_DEPLOY_TARGET:-} ]] || die "BROOT_DEPLOY_TARGET is not set — configure it in build-scripts/_local.sh"
# A mistyped destination would spray the binaries over the site itself.
[[ $BROOT_DEPLOY_TARGET == *:*/broot/download ]] \
    || die "BROOT_DEPLOY_TARGET should end in /broot/download, got '$BROOT_DEPLOY_TARGET'"
need_gh

# build the release zip, the build/ directory, and dist/
"$here/release.sh"

version=$(broot_version)

# Legacy download paths, still used by third-party install scripts. They're
# added after packaging, so they're in neither the zip nor dist/.
ln -s x86_64-unknown-linux-gnu build/x86_64-linux
mkdir build/x86_64-unknown-linux-gnu.2.28
cp build/x86_64-unknown-linux-gnu/broot build/x86_64-unknown-linux-gnu.2.28/

h1 "Deploying $version to $BROOT_DEPLOY_TARGET"
# Everything must be world-readable to be served; -a then carries the modes over.
# rsync's --chmod=D...,F... syntax isn't an option: macOS ships openrsync, which
# only takes a plain mode.
chmod -R a+rX build "broot_$version.zip"
# No --delete: the zips of previous versions stay downloadable.
rsync -av build/ "$BROOT_DEPLOY_TARGET/"
rsync -av "broot_$version.zip" "$BROOT_DEPLOY_TARGET/"
ok "deployed $version"

h2 "Tagging the release"
push_release_tag

# A draft, to be reviewed and published in GitHub's interface. A failure there
# doesn't hold back the website.
if ! "$here/github-release.sh"; then
    warn "the GitHub release failed — once fixed, run ./build-scripts/github-release.sh"
fi

# Last: the site must never describe a version whose binaries aren't up yet.
h2 "Deploying the website"
"$here/../website/deploy.sh"
ok "website deployed"
