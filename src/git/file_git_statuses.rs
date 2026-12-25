use {
    super::{
        FileGitStatus,
        GitError,
        MergeBase,
        WorkTreeComparison,
    },
    rustc_hash::FxHashMap,
    std::path::{
        Path,
        PathBuf,
    },
};

/// The git statuses of the files of a tree, by absolute path.
///
/// As a git repo can't tell whether a path has a status, all the statuses
/// are read at once, to be then efficiently queried.
pub struct FileGitStatuses {
    statuses: FxHashMap<PathBuf, FileGitStatus>,
}

impl FileGitStatuses {
    /// Read the statuses of the files of the tree rooted at `root`,
    /// compared to the merge base or, when there's none, to HEAD
    pub fn from_root(
        root: &Path,
        merge_base: Option<&MergeBase>,
    ) -> Option<Self> {
        let statuses = WorkTreeComparison::at(root, merge_base)
            .and_then(|comparison| comparison.file_statuses(root));
        match statuses {
            Ok(statuses) => Some(Self { statuses }),
            Err(GitError::NotARepository | GitError::BareRepository) => None,
            Err(e) => {
                warn!("can't compute the git statuses of {root:?}: {e}");
                None
            }
        }
    }
    pub fn get(
        &self,
        path: &Path,
    ) -> Option<FileGitStatus> {
        self.statuses.get(path).copied()
    }
    pub fn contains(
        &self,
        path: &Path,
    ) -> bool {
        self.statuses.contains_key(path)
    }
}
