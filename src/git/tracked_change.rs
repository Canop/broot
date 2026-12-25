use gix::{
    ObjectId,
    diff::index::Change,
    index::entry::Mode,
    status::{
        index_worktree,
        index_worktree::iter::Summary,
    },
};

/// A change of a tracked file between the base tree and the worktree
pub struct TrackedChange {
    /// none when the file is not in the base tree
    pub base_blob_id: Option<ObjectId>,
    /// what git tracks at this path: file, executable, symlink, or submodule
    pub entry_mode: Mode,
    pub is_deleted: bool,
}

impl TrackedChange {
    pub fn from_tree_index(change: &Change) -> Self {
        let (base_blob_id, &entry_mode, is_deleted) = match change {
            Change::Addition { entry_mode, .. } => (None, entry_mode, false),
            Change::Deletion { id, entry_mode, .. } => (Some(id), entry_mode, true),
            Change::Modification {
                previous_id,
                entry_mode,
                ..
            } => (Some(previous_id), entry_mode, false),
            Change::Rewrite {
                source_id,
                entry_mode,
                ..
            } => (Some(source_id), entry_mode, false),
        };
        Self {
            base_blob_id: base_blob_id.map(|id| id.clone().into_owned()),
            entry_mode,
            is_deleted,
        }
    }
    /// Build the change of a file, assuming its index entry is the same as
    /// in the base tree
    pub fn from_index_worktree(item: &index_worktree::Item) -> Option<Self> {
        let index_worktree::Item::Modification { entry, .. } = item else {
            return None;
        };
        let (base_blob_id, is_deleted) = match item.summary()? {
            Summary::Modified => (Some(entry.id), false),
            Summary::Removed => (Some(entry.id), true),
            Summary::IntentToAdd => (None, false),
            _ => return None,
        };
        Some(Self {
            base_blob_id,
            entry_mode: entry.mode,
            is_deleted,
        })
    }
}
