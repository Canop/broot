use {
    super::GitError,
    gix::{
        ObjectId,
        Repository,
    },
    std::path::Path,
};

/// The commit where HEAD diverged from another revision
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MergeBase {
    /// the other revision (branch, tag, commit...), as given by the user
    pub revision: String,
    pub commit_id: ObjectId,
}

impl MergeBase {
    /// Find the merge base of HEAD and the revision in the repository
    pub fn resolve(
        repo: &Repository,
        revision: &str,
    ) -> Result<Self, GitError> {
        let revision_id = repo
            .rev_parse_single(format!("{revision}^{{commit}}").as_str())
            .map_err(|source| GitError::RevisionNotFound {
                revision: revision.to_string(),
                source: Box::new(source),
            })?;
        let head_id = repo.head_id().map_err(Box::new)?;
        let commit_id = repo
            .merge_base(head_id, revision_id)
            .map_err(|source| GitError::MergeBase {
                revision: revision.to_string(),
                source: Box::new(source),
            })?
            .detach();
        Ok(Self {
            revision: revision.to_string(),
            commit_id,
        })
    }

    /// Find the merge base of HEAD and the revision in the repository
    /// containing the path. Return None when there's no repository.
    pub fn resolve_at(
        path: &Path,
        revision: &str,
    ) -> Result<Option<Self>, GitError> {
        match super::discover(path) {
            Ok(repo) => Self::resolve(&repo, revision).map(Some),
            Err(GitError::NotARepository) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use {
        super::*,
        crate::git::{
            ComparisonBase,
            FileDiffContent,
            FileGitStatus,
            LineStats,
            WorkTreeComparison,
        },
        gix::objs::{
            Tree,
            tree::{
                Entry,
                EntryKind,
            },
        },
        std::fs,
    };

    /// Commit the files (sorted by name) on a branch
    fn commit(
        repo: &Repository,
        branch: &str,
        parent: Option<ObjectId>,
        files: &[(&str, &str)],
    ) -> ObjectId {
        let entries = files
            .iter()
            .map(|(name, content)| Entry {
                mode: EntryKind::Blob.into(),
                filename: (*name).into(),
                oid: repo.write_blob(content).unwrap().detach(),
            })
            .collect();
        let tree_id = repo.write_object(Tree { entries }).unwrap();
        let signature = gix::actor::SignatureRef {
            name: "test".into(),
            email: "test".into(),
            time: "0 +0000",
        };
        let reference = format!("refs/heads/{branch}");
        repo.commit_as(signature, signature, reference, "test", tree_id, parent)
            .unwrap()
            .detach()
    }

    /// Check out a commit of the dev branch
    fn checkout_dev(
        repo: &Repository,
        commit_id: ObjectId,
        files: &[(&str, &str)],
    ) {
        fs::write(repo.git_dir().join("HEAD"), "ref: refs/heads/dev\n").unwrap();
        let tree_id = repo.find_commit(commit_id).unwrap().tree_id().unwrap();
        let mut index = repo.index_from_tree(&tree_id).unwrap();
        index.write(gix::index::write::Options::default()).unwrap();
        for (name, content) in files {
            fs::write(repo.workdir().unwrap().join(name), content).unwrap();
        }
    }

    #[test]
    fn diff_renamed_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let repo = gix::init(&root).unwrap();
        // the local configuration prevails over the one of the user
        fs::write(repo.git_dir().join("config"), "[diff]\n\trenames = true\n").unwrap();
        let content = "1\n2\n3\n4\n5\n6\n";
        let fork_id = commit(
            &repo,
            "main",
            None,
            &[("moved", content), ("old", "a\nb\n")],
        );
        let dev = [("fresh", "x\n"), ("moved2", content), ("new", "a\nb\n")];
        let dev_id = commit(&repo, "dev", Some(fork_id), &dev);
        checkout_dev(&repo, dev_id, &dev);
        fs::write(root.join("moved2"), format!("{content}7\n")).unwrap();

        let merge_base = MergeBase::resolve_at(&root, "main").unwrap().unwrap();
        let base = ComparisonBase::MergeBase(merge_base);
        let comparison = WorkTreeComparison::at(&root, &base).unwrap();
        let diff = |name: &str| comparison.file_diff(&root.join(name), 3).unwrap();
        let stats = |insertions, deletions| LineStats {
            insertions,
            deletions,
        };
        let moved = diff("moved2");
        assert_eq!(moved.source_path.as_deref(), Some(Path::new("moved")));
        assert_eq!(moved.line_stats, stats(1, 0));
        let new = diff("new");
        assert_eq!(new.source_path.as_deref(), Some(Path::new("old")));
        assert!(matches!(new.content, FileDiffContent::Unchanged));
        let fresh = diff("fresh");
        assert_eq!(fresh.source_path, None);
        assert_eq!(fresh.line_stats, stats(1, 0));
    }

    #[test]
    fn undone_change_has_no_status() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let repo = gix::init(&root).unwrap();
        let fork = [("changed", "1\n"), ("undone", "1\n")];
        let fork_id = commit(&repo, "main", None, &fork);
        let dev = [("changed", "2\n"), ("undone", "1\n2\n")];
        let dev_id = commit(&repo, "dev", Some(fork_id), &dev);
        checkout_dev(&repo, dev_id, &[("changed", "3\n"), ("undone", "1\n")]);

        let merge_base = MergeBase::resolve_at(&root, "main").unwrap().unwrap();
        let base = ComparisonBase::MergeBase(merge_base);
        let status = |base: &ComparisonBase, name: &str| {
            let comparison = WorkTreeComparison::at(&root, base).unwrap();
            let statuses = comparison.file_statuses(&root).unwrap();
            statuses.get(&root.join(name)).copied()
        };
        assert_eq!(status(&base, "changed"), Some(FileGitStatus::Modified));
        assert_eq!(status(&base, "undone"), None);
        assert_eq!(status(&ComparisonBase::Head, "undone"), Some(FileGitStatus::Modified));
    }

    #[test]
    fn compare_to_diverged_branch() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let repo = gix::init(&root).unwrap();
        let fork = [("a", "1\n"), ("b", "1\n"), ("same", "1\n")];
        let fork_id = commit(&repo, "main", None, &fork);
        let dev = [
            ("a", "1\n2\n"),
            ("b", "1\n"),
            ("new", "1\n"),
            ("same", "1\n"),
        ];
        let dev_id = commit(&repo, "dev", Some(fork_id), &dev);
        // main goes on after the divergence
        let main = [("a", "1\n"), ("b", "1\n"), ("same", "main\n")];
        commit(&repo, "main", Some(fork_id), &main);
        // dev is checked out, with uncommitted changes in b and new
        checkout_dev(&repo, dev_id, &dev);
        fs::write(root.join("b"), "changed\n").unwrap();
        fs::write(root.join("new"), "1\n2\n").unwrap();

        let merge_base = MergeBase::resolve_at(&root, "main").unwrap().unwrap();
        assert_eq!(merge_base.commit_id, fork_id);
        let base = ComparisonBase::MergeBase(merge_base);
        let to_base = WorkTreeComparison::at(&root, &base).unwrap();
        let statuses = to_base.file_statuses(&root).unwrap();
        assert_eq!(statuses.len(), 3);
        assert_eq!(statuses[&root.join("a")], FileGitStatus::Modified);
        assert_eq!(statuses[&root.join("b")], FileGitStatus::Modified);
        assert_eq!(statuses[&root.join("new")], FileGitStatus::Added);
        let expected = LineStats {
            insertions: 4,
            deletions: 1,
        };
        assert_eq!(to_base.line_stats().unwrap(), expected);
        let diff = to_base.file_diff(&root.join("same"), 3).unwrap();
        assert!(matches!(diff.content, FileDiffContent::Unchanged));

        let to_head = WorkTreeComparison::at(&root, &ComparisonBase::Head).unwrap();
        let statuses = to_head.file_statuses(&root).unwrap();
        assert_eq!(statuses.len(), 2);
        assert_eq!(statuses[&root.join("new")], FileGitStatus::Modified);

        assert!(matches!(
            MergeBase::resolve_at(&root, "missing"),
            Err(GitError::RevisionNotFound { .. }),
        ));
    }
}
