/// The number of lines inserted and deleted, in a file or a whole repository
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LineStats {
    pub insertions: usize,
    pub deletions: usize,
}
