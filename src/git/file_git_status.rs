use gix::{
    diff::index::Change,
    dir::entry::Status as DirEntryStatus,
    status::{
        Item,
        index_worktree,
        index_worktree::iter::Summary,
    },
};

/// The git status of a file
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileGitStatus {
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

impl FileGitStatus {
    pub fn from_item(item: &Item) -> Option<Self> {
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
    pub fn rank(self) -> u8 {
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
