use super::MergeBase;

/// What the worktree is compared to
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub enum ComparisonBase {
    #[default]
    Head,
    MergeBase(MergeBase),
}
