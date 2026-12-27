use {
    super::{
        ComparisonBase,
        DiffLineKind,
        FileDiff,
        FileDiffContent,
        FileGitStatus,
        GitError,
        LineStats,
        diff::hunks,
        tracked_change::TrackedChange,
    },
    gix::{
        ObjectId,
        Repository,
        bstr::{
            BStr,
            BString,
        },
        diff::blob::{
            DiffLineStats,
            ResourceKind,
            pipeline::{
                Mode,
                WorktreeRoots,
            },
            platform::prepare_diff::Operation,
        },
        diff::index::ChangeRef,
        dir::walk::{
            CollapsedEntriesEmissionMode,
            EmissionMode,
        },
        object::tree::EntryKind,
        progress::Discard,
        status::{
            Item,
            Submodule,
            UntrackedFiles,
            tree_index::TrackRenames,
        },
    },
    rustc_hash::FxHashMap,
    std::{
        collections::hash_map::Entry,
        convert::Infallible,
        ops::ControlFlow,
        path::{
            Path,
            PathBuf,
        },
    },
};

/// The version, in the base tree, of a file renamed since
struct RenameSource {
    rela_path: BString,
    blob_id: ObjectId,
    kind: EntryKind,
}

/// A comparison of the worktree of a repository to a base tree
pub struct WorkTreeComparison {
    repo: Repository,
    workdir: PathBuf,
    base_tree_id: ObjectId,
    base_is_head: bool,
}

impl WorkTreeComparison {
    /// Compare the worktree to the base
    pub fn new(
        repo: Repository,
        base: &ComparisonBase,
    ) -> Result<Self, GitError> {
        let workdir = repo
            .workdir()
            .ok_or(GitError::BareRepository)?
            .to_path_buf();
        let base_tree_id = match base {
            // the tree is empty when the branch has no commit yet
            ComparisonBase::Head => repo.head_tree_id_or_empty().map_err(Box::new)?.detach(),
            ComparisonBase::MergeBase(mb) => repo.find_commit(mb.commit_id)?.tree_id()?.detach(),
        };
        Ok(Self {
            repo,
            workdir,
            base_tree_id,
            base_is_head: matches!(base, ComparisonBase::Head),
        })
    }

    /// Compare the worktree containing the path to the base
    pub fn at(
        path: &Path,
        base: &ComparisonBase,
    ) -> Result<Self, GitError> {
        Self::new(super::discover(path)?, base)
    }

    /// Return the statuses of the files of the tree rooted at `root`, by
    /// absolute path
    pub fn file_statuses(
        &self,
        root: &Path,
    ) -> Result<FxHashMap<PathBuf, FileGitStatus>, GitError> {
        let items = self
            .status()?
            // untracked directories are reported as a whole, and their content too
            .untracked_files(UntrackedFiles::Collapsed)
            // we only need to know whether a submodule is dirty
            .index_worktree_submodules(Submodule::AsConfigured { check_dirty: true })
            .dirwalk_options(|o| {
                o.emit_ignored(Some(EmissionMode::Matching))
                    .emit_collapsed(Some(CollapsedEntriesEmissionMode::All))
            })
            .into_iter(self.pathspecs(root))
            .map_err(Box::new)?;
        let mut statuses: FxHashMap<PathBuf, FileGitStatus> = FxHashMap::default();
        // files whose unstaged changes may undo the committed or staged ones
        let mut maybe_undone = Vec::new();
        let mut error_count = 0;
        let mut first_error = None;
        for item in items {
            let item = match item {
                Ok(item) => item,
                Err(e) => {
                    debug!("git status item error: {e:?}");
                    error_count += 1;
                    first_error.get_or_insert(e);
                    continue;
                }
            };
            let Some(status) = FileGitStatus::from_item(&item) else {
                continue;
            };
            let status = if self.base_is_head {
                status
            } else {
                status.ignoring_staging()
            };
            let path = self.workdir.join(gix::path::from_bstr(item.location()));
            match statuses.entry(path) {
                Entry::Vacant(e) => {
                    e.insert(status);
                }
                Entry::Occupied(mut e) => {
                    let old_status = *e.get();
                    let is_better = if self.base_is_head {
                        status.rank() > old_status.rank()
                    } else {
                        status.rank_ignoring_staging() > old_status.rank_ignoring_staging()
                    };
                    if is_better {
                        e.insert(status);
                    }
                    if !self.base_is_head && *e.get() == FileGitStatus::Modified {
                        maybe_undone.push(item.location().to_owned());
                    }
                }
            }
        }
        if let Some(e) = first_error {
            warn!("{error_count} git status items skipped in {root:?}, first error: {e}");
        }
        if !maybe_undone.is_empty() {
            match self.identical_to_base(maybe_undone) {
                Ok(paths) => {
                    for path in paths {
                        statuses.remove(&path);
                    }
                }
                Err(e) => warn!("can't look for undone changes: {e}"),
            }
        }
        Ok(statuses)
    }

    /// Return the absolute paths of the files which are the same in the
    /// worktree as in the base tree, among the given relative paths
    fn identical_to_base(
        &self,
        rela_paths: Vec<BString>,
    ) -> Result<Vec<PathBuf>, GitError> {
        // the files are hashed by building objects, which must not be written on disk
        let repo = self.repo.clone().with_object_memory();
        let (mut pipeline, index) = repo.filter_pipeline(None).map_err(Box::new)?;
        let base_tree = self.repo.find_tree(self.base_tree_id)?;
        let mut identical = Vec::new();
        for rela_path in rela_paths {
            let path = gix::path::from_bstring(rela_path.clone());
            let Some(entry) = base_tree.lookup_entry_by_path(&path)? else {
                continue;
            };
            let object = pipeline
                .worktree_file_to_object(rela_path.as_ref(), &index)
                .map_err(Box::new)?;
            if object.is_some_and(|(id, kind, _)| {
                id == entry.object_id() && kind == entry.mode().kind()
            }) {
                identical.push(self.workdir.join(path));
            }
        }
        Ok(identical)
    }

    /// Count the lines inserted and deleted in the tracked files
    pub fn line_stats(&self) -> Result<LineStats, GitError> {
        // the resources of this cache are read from the worktree
        let mut wt_cache = self
            .repo
            .diff_resource_cache(Mode::ToGit, self.worktree_roots())
            .map_err(Box::new)?;
        // the resources of this cache are read from the object database
        let mut odb_cache = self
            .repo
            .diff_resource_cache(Mode::ToGit, WorktreeRoots::default())
            .map_err(Box::new)?;
        let mut line_stats = LineStats::default();
        let mut error_count = 0;
        let mut first_error = None;
        for (rela_path, change) in self.tracked_changes()? {
            if change.is_deleted && change.base_blob_id.is_none() {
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
            match self.line_counts(cache, change.base_blob_id, kind, rela_path.as_ref()) {
                Ok(Some(stats)) => {
                    line_stats.insertions += stats.insertions as usize;
                    line_stats.deletions += stats.removals as usize;
                }
                Ok(None) => {} // binary
                Err(e) => {
                    debug!("diff failed for {rela_path}: {e:?}");
                    error_count += 1;
                    first_error.get_or_insert((rela_path, e));
                }
            }
        }
        if let Some((rela_path, e)) = first_error {
            warn!("{error_count} files not counted, first error on {rela_path}: {e}");
        }
        Ok(line_stats)
    }

    /// Compute the changes of a file, given its absolute path.
    /// `context` is the number of unchanged lines kept around the changes.
    pub fn file_diff(
        &self,
        path: &Path,
        context: usize,
    ) -> Result<FileDiff, GitError> {
        let rela_path = path.strip_prefix(&self.workdir)?;
        let rela_bstr = gix::path::to_unix_separators_on_windows(gix::path::into_bstr(rela_path));
        let null = self.repo.object_hash().null();
        let base_tree = self.repo.find_tree(self.base_tree_id)?;
        let base_entry = base_tree.lookup_entry_by_path(rela_path)?;
        let rename_source = if base_entry.is_none() {
            self.rename_source(rela_bstr.as_ref()).unwrap_or_else(|e| {
                warn!("can't look for the source of {rela_path:?}: {e}");
                None
            })
        } else {
            None
        };
        let (old_path, old_id, old_kind) = match (&base_entry, &rename_source) {
            (Some(entry), _) => (rela_bstr.as_ref(), entry.object_id(), entry.mode().kind()),
            (None, Some(source)) => (source.rela_path.as_ref(), source.blob_id, source.kind),
            // not in the base tree: everything is added
            (None, None) => (rela_bstr.as_ref(), null, EntryKind::Blob),
        };
        let mut cache = self
            .repo
            .diff_resource_cache(Mode::ToWorktreeAndBinaryToText, self.worktree_roots())
            .map_err(Box::new)?;
        cache
            .set_resource(
                old_id,
                old_kind,
                old_path,
                ResourceKind::OldOrSource,
                &self.repo,
            )
            .map_err(Box::new)?;
        cache
            .set_resource(
                null,
                EntryKind::Blob,
                rela_bstr.as_ref(),
                ResourceKind::NewOrDestination,
                &self.repo,
            )
            .map_err(Box::new)?;
        cache.options.skip_internal_diff_if_external_is_configured = false;
        let prep = cache.prepare_diff()?;
        let content = match prep.operation {
            Operation::InternalDiff { algorithm } => {
                let input = prep.interned_input();
                let diff = gix::diff::blob::diff_with_slider_heuristics(algorithm, &input);
                let hunks = hunks(&diff, &input, context);
                if hunks.is_empty() {
                    FileDiffContent::Unchanged
                } else {
                    FileDiffContent::Text(hunks)
                }
            }
            Operation::SourceOrDestinationIsBinary => FileDiffContent::Binary,
            Operation::ExternalCommand { .. } => {
                return Err(GitError::UnexpectedExternalDiff);
            }
        };
        let mut line_stats = LineStats::default();
        if let FileDiffContent::Text(hunks) = &content {
            for line in hunks.iter().flat_map(|hunk| &hunk.lines) {
                match line.kind {
                    DiffLineKind::Added => line_stats.insertions += 1,
                    DiffLineKind::Removed => line_stats.deletions += 1,
                    DiffLineKind::Context => {}
                }
            }
        }
        Ok(FileDiff {
            path: path.to_path_buf(),
            source_path: rename_source.map(|source| gix::path::from_bstring(source.rela_path)),
            content,
            line_stats,
        })
    }

    /// Find the file of the base tree which was renamed, in the index, to
    /// the given path. Return None when the file isn't a renamed one.
    fn rename_source(
        &self,
        rela_path: &BStr,
    ) -> Result<Option<RenameSource>, GitError> {
        let index = self.repo.index_or_empty().map_err(Box::new)?;
        if index.entry_by_path(rela_path).is_none() {
            return Ok(None);
        }
        let mut source = None;
        self.repo
            .tree_index_status(
                &self.base_tree_id,
                &index,
                None,
                TrackRenames::AsConfigured,
                |change, _, _| {
                    if let ChangeRef::Rewrite {
                        source_location,
                        source_entry_mode,
                        source_id,
                        location,
                        ..
                    } = change
                    {
                        if location.as_ref() == rela_path {
                            source =
                                source_entry_mode
                                    .to_tree_entry_mode()
                                    .map(|mode| RenameSource {
                                        rela_path: source_location.into_owned(),
                                        blob_id: source_id.into_owned(),
                                        kind: mode.kind(),
                                    });
                            return Ok(ControlFlow::Break(()));
                        }
                    }
                    Ok::<_, Infallible>(ControlFlow::Continue(()))
                },
            )
            .map_err(Box::new)?;
        Ok(source)
    }

    /// Prepare a git status of the worktree and index against the base tree
    fn status(&self) -> Result<gix::status::Platform<'_, Discard>, GitError> {
        let platform = self.repo.status(Discard).map_err(Box::new)?;
        Ok(platform.head_tree(self.base_tree_id))
    }

    /// Return the pathspec limiting the status to the tree root, when
    /// it's not the repository root. The `top` magic signature makes the
    /// path relative to the repository root, not to the process cwd.
    fn pathspecs(
        &self,
        root: &Path,
    ) -> Vec<BString> {
        root.strip_prefix(&self.workdir)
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

    /// Return the changes of the tracked files, by path relative to the
    /// worktree root
    fn tracked_changes(&self) -> Result<FxHashMap<BString, TrackedChange>, GitError> {
        let items = self
            .status()?
            .untracked_files(UntrackedFiles::None)
            .into_iter(Vec::<BString>::new())
            .map_err(Box::new)?;
        let mut changes: FxHashMap<BString, TrackedChange> = FxHashMap::default();
        let mut error_count = 0;
        let mut first_error = None;
        // the two items of a file changed in both the index and the worktree
        // come in any order
        for item in items {
            let item = match item {
                Ok(item) => item,
                Err(e) => {
                    debug!("git status item error: {e:?}");
                    error_count += 1;
                    first_error.get_or_insert(e);
                    continue;
                }
            };
            let path = item.location().to_owned();
            match &item {
                Item::TreeIndex(change) => {
                    let change = TrackedChange::from_tree_index(change);
                    match changes.entry(path) {
                        Entry::Vacant(e) => {
                            e.insert(change);
                        }
                        Entry::Occupied(mut e) => e.get_mut().base_blob_id = change.base_blob_id,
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
        if let Some(e) = first_error {
            warn!("{error_count} git changes skipped, first error: {e}");
        }
        Ok(changes)
    }

    /// Return the roots making a diff cache read the new version of the
    /// files from the worktree
    fn worktree_roots(&self) -> WorktreeRoots {
        WorktreeRoots {
            old_root: None,
            new_root: Some(self.workdir.clone()),
        }
    }

    /// Count the line changes between a base blob, or a missing file, and
    /// the worktree file if the cache has a worktree root, or a missing
    /// file otherwise. Return None for a binary file.
    fn line_counts(
        &self,
        cache: &mut gix::diff::blob::Platform,
        base_blob_id: Option<ObjectId>,
        kind: EntryKind,
        rela_path: &BStr,
    ) -> Result<Option<DiffLineStats>, GitError> {
        let null = self.repo.object_hash().null();
        let old_id = base_blob_id.unwrap_or(null);
        // the cache would otherwise keep the content of all the files
        cache.clear_resource_cache_keep_allocation();
        cache
            .set_resource(
                old_id,
                kind,
                rela_path,
                ResourceKind::OldOrSource,
                &self.repo,
            )
            .map_err(Box::new)?;
        cache
            .set_resource(
                null,
                kind,
                rela_path,
                ResourceKind::NewOrDestination,
                &self.repo,
            )
            .map_err(Box::new)?;
        let mut platform = gix::object::blob::diff::Platform {
            resource_cache: cache,
        };
        Ok(platform.line_counts()?)
    }
}
