use gix::diff::blob::platform::{
    prepare_diff,
    set_resource,
};

/// A failure to read a git repository or to compare its content
#[derive(thiserror::Error, Debug)]
pub enum GitError {
    #[error("not in a git repository")]
    NotARepository,
    #[error("bare repository")]
    BareRepository,
    /// a repository may exist but can't be opened
    #[error(transparent)]
    Discover(Box<gix::discover::Error>),
    #[error("path out of the worktree")]
    PathOutOfWorktree(#[from] std::path::StripPrefixError),
    #[error("no commit found for `{revision}` in this repository")]
    RevisionNotFound {
        revision: String,
        source: Box<gix::revision::spec::parse::single::Error>,
    },
    #[error("can't compare HEAD to `{revision}`: {source}")]
    MergeBase {
        revision: String,
        source: Box<gix::repository::merge_base::Error>,
    },
    #[error(transparent)]
    HeadId(#[from] Box<gix::reference::head_id::Error>),
    #[error(transparent)]
    CommitTree(#[from] gix::objs::decode::Error),
    #[error(transparent)]
    HeadTree(#[from] Box<gix::reference::head_tree_id::Error>),
    #[error(transparent)]
    Status(#[from] Box<gix::status::Error>),
    #[error(transparent)]
    StatusIter(#[from] Box<gix::status::into_iter::Error>),
    #[error(transparent)]
    Index(#[from] Box<gix::worktree::open_index::Error>),
    #[error(transparent)]
    TreeIndex(#[from] Box<gix::status::tree_index::Error>),
    #[error(transparent)]
    FindTree(#[from] gix::object::find::existing::with_conversion::Error),
    #[error(transparent)]
    FindTreeEntry(#[from] gix::object::find::existing::Error),
    #[error(transparent)]
    FilterPipeline(#[from] Box<gix::repository::filter::pipeline::Error>),
    #[error(transparent)]
    HashFile(#[from] Box<gix::filter::pipeline::worktree_file_to_object::Error>),
    #[error(transparent)]
    DiffCache(#[from] Box<gix::repository::diff_resource_cache::Error>),
    #[error(transparent)]
    DiffResource(#[from] Box<set_resource::Error>),
    #[error(transparent)]
    PrepareDiff(#[from] prepare_diff::Error),
    #[error("unexpected external diff")]
    UnexpectedExternalDiff,
}

impl From<gix::discover::Error> for GitError {
    fn from(error: gix::discover::Error) -> Self {
        use gix::discover::{
            Error,
            upwards,
        };
        match error {
            Error::Discover(
                upwards::Error::NoGitRepository { .. }
                | upwards::Error::NoGitRepositoryWithinCeiling { .. }
                | upwards::Error::NoGitRepositoryWithinFs { .. },
            ) => Self::NotARepository,
            error => Self::Discover(Box::new(error)),
        }
    }
}
