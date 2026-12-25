use {
    super::tracked_change::TrackedChange,
    gix::{
        Repository,
        bstr::{
            BStr,
            BString,
        },
        diff::{
            blob::{
                DiffLineStats,
                pipeline::{
                    Mode,
                    WorktreeRoots,
                },
            },
            index::Change,
        },
        dir::{
            entry::Status as DirEntryStatus,
            walk::{
                CollapsedEntriesEmissionMode,
                EmissionMode,
            },
        },
        object::tree::EntryKind,
        status::{
            Item,
            Submodule,
            UntrackedFiles,
            index_worktree,
            index_worktree::iter::Summary,
        },
    },
    rustc_hash::FxHashMap,
    std::{
        collections::hash_map::Entry,
        path::{
            Path,
            PathBuf,
        },
    },
};

/// The git status of a file
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineGitStatus {
    /// untracked
    New,
    /// staged, absent from HEAD
    Added,
    /// staged modification, worktree identical to the index
    Staged,
    /// modified in the worktree (staged or not)
    Modified,
    /// staged rename
    Renamed,
    Conflicted,
    Ignored,
    Other,
}

impl LineGitStatus {
    fn from_item(item: &Item) -> Option<Self> {
        match item {
            Item::IndexWorktree(item) => Self::from_index_worktree_item(item),
            Item::TreeIndex(change) => Some(match change {
                Change::Addition { .. } => Self::Added,
                Change::Modification { .. } => Self::Staged,
                Change::Rewrite { .. } => Self::Renamed,
                Change::Deletion { .. } => return None,
            }),
        }
    }
    fn from_index_worktree_item(item: &index_worktree::Item) -> Option<Self> {
        if let index_worktree::Item::DirectoryContents { entry, .. } = item {
            if let DirEntryStatus::Ignored(_) = entry.status {
                return Some(Self::Ignored);
            }
        }
        Some(match item.summary()? {
            Summary::Added | Summary::IntentToAdd => Self::New,
            Summary::Modified => Self::Modified,
            Summary::Conflict => Self::Conflicted,
            Summary::Removed => return None,
            _ => Self::Other,
        })
    }
    /// Return the letter showing the status in the git column
    pub fn letter(self) -> char {
        match self {
            Self::New => 'N',
            Self::Added => 'A',
            Self::Staged => 'S',
            Self::Modified => 'M',
            Self::Renamed => 'R',
            Self::Conflicted => 'C',
            Self::Ignored => 'I',
            Self::Other => '?',
        }
    }
    /// Return whether the file has changes since the last commit
    pub fn has_diff(self) -> bool {
        matches!(
            self,
            Self::Modified | Self::Staged | Self::Conflicted | Self::Added | Self::Renamed
        )
    }
    /// Return the precedence of the status, used when a path has both a
    /// HEAD->index and an index->worktree change
    fn rank(self) -> u8 {
        match self {
            Self::Conflicted => 7,
            Self::Modified => 6,
            Self::Renamed => 5,
            Self::New => 4,
            Self::Staged | Self::Added => 3,
            Self::Ignored => 2,
            Self::Other => 1,
        }
    }
}

/// As a git repo can't tell whether a path has a status, this computer
/// looks at all the statuses of the repo and build a map path->status
/// which can then be efficiently queried
pub struct LineStatusComputer {
    interesting_statuses: FxHashMap<PathBuf, LineGitStatus>,
}
impl LineStatusComputer {
    /// Build the map of the statuses of the files of the tree rooted at `root`
    pub fn from_root(root: &Path) -> Option<Self> {
        let repo = super::discover(root)?;
        Self::from(&repo, root)
    }
    fn from(
        repo: &Repository,
        root: &Path,
    ) -> Option<Self> {
        let workdir = repo.workdir()?;
        let items = repo
            .status(gix::progress::Discard)
            .ok()?
            // untracked directories are reported as a whole, and their content too
            .untracked_files(UntrackedFiles::Collapsed)
            // we only need to know whether a submodule is dirty
            .index_worktree_submodules(Submodule::AsConfigured { check_dirty: true })
            .dirwalk_options(|o| {
                o.emit_ignored(Some(EmissionMode::Matching))
                    .emit_collapsed(Some(CollapsedEntriesEmissionMode::All))
            })
            .into_iter(pathspecs(workdir, root))
            .ok()?;
        let mut interesting_statuses: FxHashMap<PathBuf, LineGitStatus> = FxHashMap::default();
        for item in items {
            let item = match item {
                Ok(item) => item,
                Err(e) => {
                    debug!("git status item error: {e:?}");
                    continue;
                }
            };
            let Some(status) = LineGitStatus::from_item(&item) else {
                continue;
            };
            let path = workdir.join(gix::path::from_bstr(item.location()));
            match interesting_statuses.entry(path) {
                Entry::Vacant(e) => {
                    e.insert(status);
                }
                Entry::Occupied(mut e) => {
                    if status.rank() > e.get().rank() {
                        e.insert(status);
                    }
                }
            }
        }
        Some(Self {
            interesting_statuses,
        })
    }
    pub fn line_status(
        &self,
        path: &Path,
    ) -> Option<LineGitStatus> {
        self.interesting_statuses.get(path).copied()
    }
    pub fn is_interesting(
        &self,
        path: &Path,
    ) -> bool {
        self.interesting_statuses.contains_key(path)
    }
}

/// Return the pathspec limiting the status to the tree root, when
/// it's not the repository root. The `top` magic signature makes the
/// path relative to the repository root, not to the process cwd.
fn pathspecs(
    workdir: &Path,
    root: &Path,
) -> Vec<BString> {
    root.strip_prefix(workdir)
        .ok()
        .filter(|rel| !rel.as_os_str().is_empty())
        .map(|rel| {
            let mut spec = BString::from(":(top)");
            spec.extend_from_slice(&gix::path::to_unix_separators_on_windows(
                gix::path::into_bstr(rel),
            ));
            spec
        })
        .into_iter()
        .collect()
}

#[derive(Debug, Clone)]
pub struct TreeGitStatus {
    pub current_branch_name: Option<String>,
    pub insertions: usize,
    pub deletions: usize,
    /// commits of HEAD not in the upstream branch (0 when there's no upstream)
    pub ahead: usize,
    /// commits of the upstream branch not in HEAD (0 when there's no upstream)
    pub behind: usize,
}

impl TreeGitStatus {
    pub fn from(repo: &Repository) -> Option<Self> {
        let current_branch_name = match repo.head_name() {
            Ok(Some(name)) => Some(name.shorten().to_string()),
            Ok(None) => repo.head_id().ok().map(|id| id.shorten_or_id().to_string()),
            Err(e) => {
                debug!("get head failed : {e:?}");
                None
            }
        };
        let (insertions, deletions) = match head_to_workdir_stats(repo) {
            Ok(stats) => stats,
            Err(e) => {
                debug!("get diff stats failed : {e:?}");
                return None;
            }
        };
        let (ahead, behind) = ahead_behind(repo).unwrap_or((0, 0));
        Some(Self {
            current_branch_name,
            insertions,
            deletions,
            ahead,
            behind,
        })
    }
}

/// Count the commits of HEAD which aren't in the upstream branch, and
/// the commits of the upstream branch which aren't in HEAD.
/// None when there's no upstream branch.
fn ahead_behind(repo: &Repository) -> Option<(usize, usize)> {
    let head_ref = repo.head_ref().ok()??;
    let upstream_name = head_ref
        .remote_tracking_ref_name(gix::remote::Direction::Fetch)?
        .ok()?;
    let upstream_id = repo
        .find_reference(upstream_name.as_ref())
        .ok()?
        .into_fully_peeled_id()
        .ok()?
        .detach();
    let head_id = repo.head_id().ok()?.detach();
    if head_id == upstream_id {
        return Some((0, 0));
    }
    let count = |from, hidden| -> Option<usize> {
        let walk = repo.rev_walk([from]).with_hidden([hidden]).all().ok()?;
        Some(walk.filter(Result::is_ok).count())
    };
    Some((count(head_id, upstream_id)?, count(upstream_id, head_id)?))
}

/// Return the changes of the tracked files between HEAD and the worktree, by
/// path relative to the worktree root
fn tracked_changes(
    repo: &Repository
) -> Result<FxHashMap<BString, TrackedChange>, Box<dyn std::error::Error>> {
    let items = repo
        .status(gix::progress::Discard)?
        .untracked_files(UntrackedFiles::None)
        .into_iter(Vec::<BString>::new())?;
    let mut changes: FxHashMap<BString, TrackedChange> = FxHashMap::default();
    // the two items of a file changed in both the index and the worktree
    // come in any order
    for item in items {
        let item = item?;
        let path = item.location().to_owned();
        match &item {
            Item::TreeIndex(change) => {
                let change = TrackedChange::from_tree_index(change);
                match changes.entry(path) {
                    Entry::Vacant(e) => {
                        e.insert(change);
                    }
                    Entry::Occupied(mut e) => e.get_mut().head_id = change.head_id,
                }
            }
            Item::IndexWorktree(item) => {
                let Some(change) = TrackedChange::from_index_worktree(item) else {
                    continue;
                };
                match changes.entry(path) {
                    Entry::Vacant(e) => {
                        e.insert(change);
                    }
                    Entry::Occupied(mut e) => e.get_mut().is_deleted = change.is_deleted,
                }
            }
        }
    }
    Ok(changes)
}

/// Count the lines inserted and deleted in the worktree compared to HEAD
fn head_to_workdir_stats(repo: &Repository) -> Result<(usize, usize), Box<dyn std::error::Error>> {
    let Some(workdir) = repo.workdir() else {
        return Ok((0, 0));
    };
    let null = repo.object_hash().null();
    // the resources of this cache are read from the worktree
    let mut wt_cache = repo.diff_resource_cache(
        Mode::ToGit,
        WorktreeRoots {
            old_root: None,
            new_root: Some(workdir.to_path_buf()),
        },
    )?;
    // the resources of this cache are read from the object database
    let mut odb_cache = repo.diff_resource_cache(Mode::ToGit, WorktreeRoots::default())?;
    let mut insertions = 0;
    let mut deletions = 0;
    for (rela_path, change) in tracked_changes(repo)? {
        if change.is_deleted && change.head_id.is_none() {
            continue; // added in the index then deleted in the worktree
        }
        let Some(kind) = change.entry_mode.to_tree_entry_mode().map(|m| m.kind()) else {
            continue;
        };
        if !matches!(
            kind,
            EntryKind::Blob | EntryKind::BlobExecutable | EntryKind::Link
        ) {
            continue; // submodules
        }
        let cache = if change.is_deleted {
            &mut odb_cache
        } else {
            &mut wt_cache
        };
        let old_id = change.head_id.unwrap_or(null);
        match line_counts(cache, old_id, null, kind, rela_path.as_ref(), repo) {
            Ok(Some(stats)) => {
                insertions += stats.insertions as usize;
                deletions += stats.removals as usize;
            }
            Ok(None) => {} // binary
            Err(e) => {
                debug!("diff failed for {rela_path}: {e:?}");
            }
        }
    }
    Ok((insertions, deletions))
}

/// Diff the two versions of a file, identified by their object id, a null id
/// meaning either the worktree file if the cache has a worktree root for
/// this side, or a missing file otherwise.
fn line_counts(
    cache: &mut gix::diff::blob::Platform,
    old_id: gix::ObjectId,
    new_id: gix::ObjectId,
    kind: EntryKind,
    rela_path: &BStr,
    repo: &Repository,
) -> Result<Option<DiffLineStats>, Box<dyn std::error::Error>> {
    use gix::diff::blob::ResourceKind::*;
    cache.set_resource(old_id, kind, rela_path, OldOrSource, repo)?;
    cache.set_resource(new_id, kind, rela_path, NewOrDestination, repo)?;
    let mut platform = gix::object::blob::diff::Platform {
        resource_cache: cache,
    };
    Ok(platform.line_counts()?)
}
