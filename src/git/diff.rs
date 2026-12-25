use {
    super::LineStats,
    crate::syntactic::printable_line,
    gix::diff::blob::{
        Diff,
        InternedInput,
    },
    std::{
        ops::Range,
        path::PathBuf,
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLineKind {
    Context,
    Added,
    Removed,
}

/// A line of a diff hunk
#[derive(Debug, Clone)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    /// the number of the line in the old version (none for an added line)
    pub old_number: Option<usize>,
    /// the number of the line in the new version (none for a removed line)
    pub new_number: Option<usize>,
    pub content: String,
}

/// A group of changes, with the unchanged lines around them
#[derive(Debug, Clone)]
pub struct Hunk {
    pub old_start: usize,
    pub old_len: usize,
    pub new_start: usize,
    pub new_len: usize,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone)]
pub enum FileDiffContent {
    Text(Vec<Hunk>),
    Binary,
    Unchanged,
}

/// The changes of one file between two versions
#[derive(Debug, Clone)]
pub struct FileDiff {
    pub path: PathBuf,
    /// path in the old version, relative to the worktree root, when the
    /// file was renamed
    pub source_path: Option<PathBuf>,
    pub content: FileDiffContent,
    pub line_stats: LineStats,
}

/// Build the hunks of a diff, each change surrounded by `context` unchanged
/// lines, changes closer than that being grouped in the same hunk
pub fn hunks(
    diff: &Diff,
    input: &InternedInput<&[u8]>,
    context: usize,
) -> Vec<Hunk> {
    let text =
        |line: &[u8]| -> String { printable_line(&String::from_utf8_lossy(line)).into_owned() };
    let before_text = |idx: usize| text(input.interner[input.before[idx]]);
    let after_text = |idx: usize| text(input.interner[input.after[idx]]);
    let mut hunks = Vec::new();
    let mut hunk = HunkBuilder::default();
    // indexes of the first lines after the previous change
    let mut done_before = 0;
    let mut done_after = 0;
    for change in diff.hunks() {
        let b: Range<usize> = change.before.start as usize..change.before.end as usize;
        let a: Range<usize> = change.after.start as usize..change.after.end as usize;
        let gap = b.start - done_before; // unchanged lines since the previous change
        if hunk.is_empty() || gap > 2 * context {
            if !hunk.is_empty() {
                for i in 0..context.min(gap) {
                    hunk.push_context(done_before + i, done_after + i, before_text(done_before + i));
                }
                hunks.push(hunk.build());
            }
            let ctx = context.min(gap);
            for i in (b.start - ctx)..b.start {
                hunk.push_context(i, a.start - (b.start - i), before_text(i));
            }
        } else {
            // the changes are close: all the lines between them are context
            for i in 0..gap {
                hunk.push_context(done_before + i, done_after + i, before_text(done_before + i));
            }
        }
        for i in b.clone() {
            hunk.push_removed(i, before_text(i));
        }
        for i in a.clone() {
            hunk.push_added(i, after_text(i));
        }
        done_before = b.end;
        done_after = a.end;
    }
    if !hunk.is_empty() {
        let gap = input.before.len() - done_before;
        for i in 0..context.min(gap) {
            hunk.push_context(done_before + i, done_after + i, before_text(done_before + i));
        }
        hunks.push(hunk.build());
    }
    hunks
}

#[derive(Default)]
struct HunkBuilder {
    lines: Vec<DiffLine>,
}

impl HunkBuilder {
    fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
    /// Push an unchanged line, given its 0-based indexes in both versions
    fn push_context(
        &mut self,
        old_idx: usize,
        new_idx: usize,
        content: String,
    ) {
        self.lines.push(DiffLine {
            kind: DiffLineKind::Context,
            old_number: Some(old_idx + 1),
            new_number: Some(new_idx + 1),
            content,
        });
    }
    fn push_removed(
        &mut self,
        old_idx: usize,
        content: String,
    ) {
        self.lines.push(DiffLine {
            kind: DiffLineKind::Removed,
            old_number: Some(old_idx + 1),
            new_number: None,
            content,
        });
    }
    fn push_added(
        &mut self,
        new_idx: usize,
        content: String,
    ) {
        self.lines.push(DiffLine {
            kind: DiffLineKind::Added,
            old_number: None,
            new_number: Some(new_idx + 1),
            content,
        });
    }
    /// Return the hunk made of the pushed lines, leaving the builder empty
    fn build(&mut self) -> Hunk {
        let lines = std::mem::take(&mut self.lines);
        let old_numbers = lines.iter().filter_map(|l| l.old_number);
        let new_numbers = lines.iter().filter_map(|l| l.new_number);
        Hunk {
            old_start: old_numbers.clone().next().unwrap_or(0),
            old_len: old_numbers.count(),
            new_start: new_numbers.clone().next().unwrap_or(0),
            new_len: new_numbers.count(),
            lines,
        }
    }
}
