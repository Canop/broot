mod comparison_base;
mod diff;
mod file_git_status;
mod file_git_statuses;
mod git_error;
mod ignore;
mod line_marks;
mod line_stats;
mod merge_base;
mod tracked_change;
mod tree_git_status;
mod work_tree_comparison;

pub use {
    comparison_base::ComparisonBase,
    diff::{
        DiffLine,
        DiffLineKind,
        FileDiff,
        FileDiffContent,
        Hunk,
    },
    file_git_status::FileGitStatus,
    file_git_statuses::FileGitStatuses,
    git_error::GitError,
    ignore::{
        IgnoreChain,
        Ignorer,
    },
    line_marks::{
        LineMark,
        LineMarks,
    },
    line_stats::LineStats,
    merge_base::MergeBase,
    tree_git_status::TreeGitStatus,
    work_tree_comparison::WorkTreeComparison,
};

use std::path::{
    Path,
    PathBuf,
};

/// Find the git repository containing the given path (a file or a directory)
pub fn discover(path: &Path) -> Result<gix::Repository, GitError> {
    let dir = if path.is_dir() {
        path
    } else {
        path.parent().ok_or(GitError::NotARepository)?
    };
    Ok(gix::discover(dir)?)
}

/// Return the root of the working directory of the git repository
/// containing the given path, if any
pub fn workdir(path: &Path) -> Option<PathBuf> {
    match discover(path) {
        Ok(repo) => repo.workdir().map(Path::to_path_buf),
        Err(GitError::NotARepository) => None,
        Err(e) => {
            warn!("can't open the git repository of {path:?}: {e}");
            None
        }
    }
}

/// return the closest parent (or self) containing a .git file
pub fn closest_repo_dir(mut path: &Path) -> Option<PathBuf> {
    loop {
        let c = path.join(".git");
        if c.exists() {
            return Some(path.to_path_buf());
        }
        path = match path.parent() {
            Some(path) => path,
            None => {
                return None;
            }
        };
    }
}
