use {
    super::{
        DiffLineKind,
        FileDiffContent,
        Hunk,
        diff_worktree_vs_head,
    },
    crate::app::LineNumber,
    rustc_hash::FxHashMap,
    std::path::Path,
};

/// How a line of the current version of a file differs from the last commit
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineMark {
    Added,
    Modified,
    /// lines were removed after this one
    DeletedBelow,
    /// lines were removed before this one, which is the first one
    DeletedAbove,
}

impl LineMark {
    pub fn as_char(self) -> char {
        match self {
            Self::Added => '+',
            Self::Modified => '~',
            Self::DeletedBelow => '_',
            Self::DeletedAbove => '‾',
        }
    }
}

/// The marks of the lines of a file changed since the last commit
#[derive(Debug, Clone, Default)]
pub struct LineMarks {
    marks: FxHashMap<LineNumber, LineMark>,
}

impl LineMarks {
    /// Compute the marks of the file, or None when it has no
    /// textual change or the diff can't be computed
    pub fn of_file(path: &Path) -> Option<Self> {
        let diff = match diff_worktree_vs_head(path, 0) {
            Ok(diff) => diff,
            Err(e) => {
                warn!("can't diff {path:?}: {e}");
                return None;
            }
        };
        let FileDiffContent::Text(hunks) = &diff.content else {
            return None;
        };
        let marks = Self::from_hunks(hunks);
        if marks.marks.is_empty() { None } else { Some(marks) }
    }
    /// Compute the marks from hunks built without context
    pub fn from_hunks(hunks: &[Hunk]) -> Self {
        let mut marks = FxHashMap::default();
        // count of added lines minus count of removed lines, in the previous hunks
        let mut offset: isize = 0;
        for hunk in hunks {
            let removed = hunk
                .lines
                .iter()
                .filter(|line| line.kind == DiffLineKind::Removed)
                .count();
            let added: Vec<LineNumber> = hunk
                .lines
                .iter()
                .filter(|line| line.kind == DiffLineKind::Added)
                .filter_map(|line| line.new_number)
                .collect();
            if added.is_empty() {
                if removed > 0 {
                    // number of the line before the removed ones
                    let before = (hunk.old_start as isize - 1 + offset).max(0) as usize;
                    let (number, mark) = if before == 0 {
                        (1, LineMark::DeletedAbove)
                    } else {
                        (before, LineMark::DeletedBelow)
                    };
                    marks.entry(number).or_insert(mark);
                }
            } else {
                for (i, &number) in added.iter().enumerate() {
                    let mark = if i < removed {
                        LineMark::Modified
                    } else {
                        LineMark::Added
                    };
                    marks.insert(number, mark);
                }
            }
            offset += added.len() as isize - removed as isize;
        }
        Self { marks }
    }
    pub fn get(
        &self,
        number: LineNumber,
    ) -> Option<LineMark> {
        self.marks.get(&number).copied()
    }
}

#[cfg(test)]
mod tests {
    use {
        super::*,
        crate::git::DiffLine,
    };

    /// a hunk without context, removing the given old lines
    /// then adding the given new lines
    fn hunk(
        old: std::ops::Range<usize>,
        new: std::ops::Range<usize>,
    ) -> Hunk {
        let mut lines = Vec::new();
        for n in old.clone() {
            lines.push(DiffLine {
                kind: DiffLineKind::Removed,
                old_number: Some(n),
                new_number: None,
                content: String::new(),
            });
        }
        for n in new.clone() {
            lines.push(DiffLine {
                kind: DiffLineKind::Added,
                old_number: None,
                new_number: Some(n),
                content: String::new(),
            });
        }
        Hunk {
            old_start: if old.is_empty() { 0 } else { old.start },
            old_len: old.len(),
            new_start: if new.is_empty() { 0 } else { new.start },
            new_len: new.len(),
            lines,
        }
    }

    fn marks_string(
        marks: &LineMarks,
        count: usize,
    ) -> String {
        (1..=count)
            .map(|n| marks.get(n).map_or('.', LineMark::as_char))
            .collect()
    }

    #[test]
    fn line_marks() {
        // old lines 1 and 2 removed: the file starts at old line 3
        // old line 5 replaced by 3 lines (new 3..6)
        // old lines 8 to 10 replaced by 1 line (new 8)
        // old line 12 removed, after new line 9 (old line 11)
        // 2 lines added after old line 13 (new 10)
        let hunks = vec![
            hunk(1..3, 0..0),
            hunk(5..6, 3..6),
            hunk(8..11, 8..9),
            hunk(12..13, 0..0),
            hunk(0..0, 11..13),
        ];
        let marks = LineMarks::from_hunks(&hunks);
        assert_eq!(marks_string(&marks, 13), "‾.~++..~_.++.");
    }

    #[test]
    fn removal_on_a_marked_line() {
        // old line 2 replaced by new line 2, then old line 3 removed
        // after new line 2, which keeps its mark
        let hunks = vec![hunk(2..3, 2..3), hunk(3..4, 0..0)];
        let marks = LineMarks::from_hunks(&hunks);
        assert_eq!(marks_string(&marks, 3), ".~.");
    }
}
