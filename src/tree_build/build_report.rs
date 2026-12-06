/// Information from the builder about the
/// tree operation
///
/// A file is counted at most once here
#[derive(Debug, Clone, Copy, Default)]
pub struct BuildReport {
    /// number of times a gitignore pattern excluded a file
    pub gitignored_count: usize,

    /// number of times a file was excluded because hidden
    /// (this count stays at zero if hidden files are displayed)
    pub hidden_count: usize,

    /// number of errors excluding a file
    pub error_count: usize,
}

impl std::ops::AddAssign for BuildReport {
    fn add_assign(
        &mut self,
        other: Self,
    ) {
        self.gitignored_count += other.gitignored_count;
        self.hidden_count += other.hidden_count;
        self.error_count += other.error_count;
    }
}
