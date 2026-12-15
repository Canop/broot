# _common.sh — shared helpers for broot's build/release/deploy scripts.
#
# Source it near the top of a script:
#   source "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/_common.sh"
# It enables strict mode and an error trap for the sourcing script.
#
# This file is not meant to be run directly.

set -Eeuo pipefail

# --- error reporting ---------------------------------------------------------
_broot_on_err() {
    local code=$?
    printf '\n%s✗ failed (exit %d)%s at %s:%s\n    %s\n' \
        "${_c_err:-}" "$code" "${_c_reset:-}" \
        "${BASH_SOURCE[1]:-?}" "${BASH_LINENO[0]:-?}" "$BASH_COMMAND" >&2
    exit "$code"
}
trap _broot_on_err ERR

# Resolve all relative paths against the repo root. This file lives in
# build-scripts/, so the root is its parent directory.
cd "$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

# --- decorations (only when writing to a terminal, and NO_COLOR unset) -------
if [[ -t 1 && -z "${NO_COLOR:-}" ]]; then
    _c_reset=$'\033[0m'; _c_h1=$'\033[1;97;44m'; _c_h2=$'\033[97;44m'
    _c_ok=$'\033[32m'; _c_warn=$'\033[33m'; _c_err=$'\033[31m'
else
    _c_reset=; _c_h1=; _c_h2=; _c_ok=; _c_warn=; _c_err=
fi
h1()   { printf '\n%s %s %s\n' "$_c_h1" "$*" "$_c_reset"; }
h2()   { printf '\n%s %s %s\n' "$_c_h2" "$*" "$_c_reset"; }
info() { printf '    %s\n' "$*"; }
ok()   { printf '    %s✓%s %s\n' "$_c_ok" "$_c_reset" "$*"; }
warn() { printf '%s⚠ %s%s\n' "$_c_warn" "$*" "$_c_reset" >&2; }
die()  { printf '%s✗ %s%s\n' "$_c_err" "$*" "$_c_reset" >&2; exit 1; }

# --- tool detection ----------------------------------------------------------
have() { command -v "$1" >/dev/null 2>&1; }
need() { # need <tool> [install hint]
    have "$1" && return 0
    die "required tool '$1' not found${2:+ — $2}"
}

# --- facts about the project / host ------------------------------------------
# First matching line only, without piping into head (which would close the
# pipe early and, under pipefail, abort the script on SIGPIPE).
broot_version() {
    local v
    v=$(sed -n 's/^version = "\([^"]*\)".*/\1/p' Cargo.toml)
    printf '%s\n' "${v%%$'\n'*}"
}
host_target() {
    local t
    t=$(rustc -vV | sed -n 's/^host: //p')
    printf '%s\n' "${t%%$'\n'*}"
}
host_os() { uname -s; }

# --- portability helpers -----------------------------------------------------
sed_inplace() { # sed_inplace <expr> <file>   (GNU vs BSD/macOS in-place syntax)
    if sed --version >/dev/null 2>&1; then
        sed -i "$1" "$2"
    else
        sed -i '' "$1" "$2"
    fi
}
safe_wipe() { # remove the *contents* of a directory, refusing dangerous targets
    local dir=${1:-}
    [[ -n "$dir" ]] || die "safe_wipe: refusing to wipe an empty path"
    [[ "$dir" != "/" && "$dir" != "$HOME" ]] || die "safe_wipe: refusing to wipe '$dir'"
    [[ -d "$dir" ]] && rm -rf "${dir:?}"/*
    return 0
}

# Ensure a container engine (for cross / dockerized zig) is running and select
# it for cross. cross defaults to docker even when its daemon is down, then
# silently falls back to a host build — this makes that a clear, early error.
ensure_container_engine() {
    if [[ -n ${CROSS_CONTAINER_ENGINE:-} ]]; then
        "$CROSS_CONTAINER_ENGINE" info >/dev/null 2>&1 || \
            die "container engine '$CROSS_CONTAINER_ENGINE' isn't running — start it, then retry"
        return 0
    fi
    local eng
    for eng in docker podman; do
        if have "$eng" && "$eng" info >/dev/null 2>&1; then
            export CROSS_CONTAINER_ENGINE="$eng"
            info "container engine: $eng"
            return 0
        fi
    done
    die "no running container engine — start Docker Desktop / colima, or 'podman machine start' (first time: 'podman machine init')"
}

# --- release staging (optional multi-host builds via a shared server) ---------
# When BROOT_STAGE_HOST is set (see _local.sh), build-all-targets.sh pushes its
# build/ to <host>:<BROOT_STAGE_DIR>/<id>/ and release.sh fetches the union from
# there. <id> ties every artifact to one commit. When unset, builds stay local.
staging_configured() { [[ -n ${BROOT_STAGE_HOST:-} ]]; }

tree_is_clean() { git diff --quiet HEAD 2>/dev/null; }

release_tag() { printf 'v%s\n' "$(broot_version)"; }

BROOT_GITHUB_REPO=Canop/broot

# Die unless gh is installed and logged in to github.com.
need_gh() {
    need gh "see https://cli.github.com"
    gh auth status --hostname github.com >/dev/null 2>&1 \
        || die "gh isn't logged in to github.com — run 'gh auth login'"
}

# The commit the tag points at on origin, peeled; empty when there's no such tag.
remote_tag_commit() { # remote_tag_commit <tag>
    local refs peeled
    refs=$(git ls-remote --tags origin "refs/tags/$1" "refs/tags/$1^{}") \
        || die "couldn't query the tags of origin"
    peeled=$(sed -n 's/[[:space:]].*\^{}$//p' <<< "$refs")
    if [[ -n $peeled ]]; then
        printf '%s\n' "$peeled"
    else
        sed -n 's/[[:space:]].*//p' <<< "$refs"
    fi
}

fetch_release_branch() { git fetch --quiet origin "$BROOT_RELEASE_BRANCH"; }

# Whether HEAD is exactly origin/<release branch> as last fetched: neither
# unpushed nor behind.
head_is_published() {
    [[ $(git rev-parse HEAD) == $(git rev-parse "origin/$BROOT_RELEASE_BRANCH") ]]
}

# Die unless the release can be tied to what's on origin: HEAD pushed and up to
# date, and no release tag already pointing elsewhere.
check_release_source() {
    local head origin tag tagged
    head=$(git rev-parse HEAD)
    fetch_release_branch || die "couldn't fetch origin/$BROOT_RELEASE_BRANCH"
    if ! head_is_published; then
        origin=$(git rev-parse "origin/$BROOT_RELEASE_BRANCH")
        if git merge-base --is-ancestor "$origin" HEAD; then
            die "HEAD ${head:0:10} isn't pushed to origin/$BROOT_RELEASE_BRANCH — push it first"
        elif git merge-base --is-ancestor HEAD "$origin"; then
            die "HEAD ${head:0:10} is behind origin/$BROOT_RELEASE_BRANCH (${origin:0:10}) — pull first"
        else
            die "HEAD ${head:0:10} and origin/$BROOT_RELEASE_BRANCH (${origin:0:10}) have diverged"
        fi
    fi
    tag=$(release_tag)
    tagged=$(remote_tag_commit "$tag")
    if [[ -n $tagged && $tagged != "$head" ]]; then
        die "tag $tag already exists on origin at ${tagged:0:10}, not at HEAD ${head:0:10}"
    fi
    ok "HEAD ${head:0:10} is origin/$BROOT_RELEASE_BRANCH${tagged:+, already tagged $tag}"
}

# Create the release tag on HEAD and push it, unless origin already has it there.
push_release_tag() {
    local tag head local_tagged
    tag=$(release_tag)
    head=$(git rev-parse HEAD)
    if [[ $(remote_tag_commit "$tag") == "$head" ]]; then
        ok "tag $tag already on origin"
        return 0
    fi
    local_tagged=$(git rev-parse -q --verify "refs/tags/$tag^{commit}" || true)
    if [[ -z $local_tagged ]]; then
        git tag "$tag" HEAD
    elif [[ $local_tagged != "$head" ]]; then
        die "local tag $tag points at ${local_tagged:0:10}, not at HEAD ${head:0:10}"
    fi
    local attempt
    for attempt in 1 2 3; do
        if git push --quiet origin "refs/tags/$tag"; then
            ok "tag $tag created and pushed"
            return 0
        fi
        if [[ $(remote_tag_commit "$tag") == "$head" ]]; then
            ok "tag $tag is on origin despite the push error"
            return 0
        fi
        [[ $attempt -lt 3 ]] || break
        warn "pushing tag $tag failed, retrying in $((attempt * 10))s"
        sleep $((attempt * 10))
    done
    die "couldn't push tag $tag — once GitHub is fine, re-run deploy.sh or push it by hand"
}

# The body of the CHANGELOG.md section of a version, without its heading.
changelog_notes() { # changelog_notes <version>
    awk -v h="### v$1" '
        $0 == h || index($0, h " ") == 1 { on = 1; next }
        on && (/^### / || /^<a name=/) { exit }
        on { print }
    ' CHANGELOG.md
}

# Ask a yes/no question on the terminal, defaulting to no. With no terminal to
# ask on (cron, CI) the answer is no, unless BROOT_YES is set.
confirm() { # confirm <question>
    local reply
    if [[ -n ${BROOT_YES:-} ]]; then
        info "$1 — assuming yes (BROOT_YES is set)"
        return 0
    fi
    printf '    %s [y/N] ' "$1"
    { read -r reply </dev/tty; } 2>/dev/null || reply=n
    case $reply in [yY] | [yY][eE][sS]) return 0 ;; *) return 1 ;; esac
}

# <version>-<short commit>, e.g. 1.58.0-0717a94ab2. The abbreviation has a fixed
# length: `git rev-parse --short` derives it from the clone's object count, so two
# machines can name the same commit differently and stage into separate dirs.
release_id() {
    local sha
    sha=$(git rev-parse HEAD)
    printf '%s-%s\n' "$(broot_version)" "${sha:0:10}"
}

# Date of HEAD (YYYY/MM/DD) — used for the man page so both hosts, and re-runs,
# produce identical metadata for a given commit.
commit_date() { git show -s --format=%cd --date=format:'%Y/%m/%d' HEAD; }

stage_push() { # stage_push <local-dir>  -> pushes its contents into <dir>/<id>/
    local dir=$1 id dest
    id=$(release_id)
    dest="$BROOT_STAGE_DIR/$id"
    ssh "$BROOT_STAGE_HOST" "mkdir -p '$dest'"
    rsync -az "$dir"/ "$BROOT_STAGE_HOST:$dest/"
}

# Prints yes or no; fails when the server can't be reached.
stage_has_release() {
    ssh "$BROOT_STAGE_HOST" \
        "if test -d '$BROOT_STAGE_DIR/$(release_id)'; then echo yes; else echo no; fi"
}

stage_fetch() { # stage_fetch <local-dir>  <- pulls <dir>/<id>/ into it
    local dir=$1 id
    id=$(release_id)
    rsync -az "$BROOT_STAGE_HOST:$BROOT_STAGE_DIR/$id/" "$dir"/
}

# A build staged from a dirty tree doesn't match its commit, so the host that
# staged it says so in a marker file. It sits *beside* the staging dir, not in
# it, so it never travels into build/ or the release zip.
stage_dirty_marker() { printf '%s/%s.dirty\n' "$BROOT_STAGE_DIR" "$(release_id)"; }

stage_mark_dirty() {
    local line
    line="$(date -u +%Y-%m-%dT%H:%M:%SZ) $(hostname) $(host_os)"
    ssh "$BROOT_STAGE_HOST" \
        "mkdir -p '$BROOT_STAGE_DIR' && echo '$line' >> '$(stage_dirty_marker)'"
}

# One line per host that staged uncommitted work for this id; empty if none.
stage_dirty_report() {
    ssh "$BROOT_STAGE_HOST" "cat '$(stage_dirty_marker)' 2>/dev/null" 2>/dev/null || true
}

# --- machine-local overrides (gitignored): staging + deploy paths -------------
_broot_common_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
[[ -f "$_broot_common_dir/_local.sh" ]] && source "$_broot_common_dir/_local.sh"
: "${BROOT_STAGE_HOST:=}"
: "${BROOT_STAGE_DIR:=broot-staging}"
: "${BROOT_RELEASE_BRANCH:=main}"
