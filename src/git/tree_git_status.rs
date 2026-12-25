use {
    super::{
        GitError,
        LineStats,
        WorkTreeComparison,
        closest_repo_dir,
    },
    crate::task_sync::{
        Computation,
        ComputationResult,
        Dam,
    },
    gix::Repository,
    once_cell::sync::Lazy,
    rustc_hash::FxHashMap,
    std::{
        path::{
            Path,
            PathBuf,
        },
        sync::Mutex,
    },
    termimad::crossbeam::channel::bounded,
};

/// The computations, finished or in progress, by repository path
static CACHE: Lazy<Mutex<FxHashMap<PathBuf, Computation<TreeGitStatus>>>> =
    Lazy::new(|| Mutex::new(FxHashMap::default()));

#[derive(Debug, Clone)]
pub struct TreeGitStatus {
    pub current_branch_name: Option<String>,
    pub line_stats: LineStats,
    /// commits of HEAD not in the upstream branch (0 when there's no upstream)
    pub ahead: usize,
    /// commits of the upstream branch not in HEAD (0 when there's no upstream)
    pub behind: usize,
}

impl TreeGitStatus {
    /// Return the status of the repository containing the given path,
    /// from the cache or by launching or joining a computation.
    ///
    /// Return as soon as the dam has an event: the computation then goes
    /// on in background and its result is available for following calls.
    #[allow(clippy::missing_panics_doc)] // panics if the mutex is poisoned (in which case it's better)
    pub fn of_dir(
        path: &Path,
        dam: &mut Dam,
    ) -> ComputationResult<Self> {
        match closest_repo_dir(path) {
            None => ComputationResult::None,
            Some(repo_path) => {
                let comp = CACHE.lock().unwrap().get(&repo_path).map(|c| (*c).clone());
                match comp {
                    Some(Computation::Finished(comp_res)) => {
                        // already computed
                        comp_res
                    }
                    Some(Computation::InProgress(comp_receiver)) => {
                        // computation in progress
                        // We do a select! to wait for either the dam
                        // or the receiver
                        debug!("start select on in progress computation");
                        dam.select(comp_receiver)
                    }
                    None => {
                        // not yet started. We launch the computation and store
                        // the receiver immediately.
                        // We use the dam to return from this function when
                        // needed (while letting the underlying thread finish
                        // the job)
                        //
                        // note: must also update the CACHE entry at end
                        let (s, r) = bounded(1);
                        CACHE
                            .lock()
                            .unwrap()
                            .insert(repo_path.clone(), Computation::InProgress(r));
                        dam.try_compute(move || {
                            let comp_res = Self::compute(&repo_path);
                            CACHE
                                .lock()
                                .unwrap()
                                .insert(repo_path.clone(), Computation::Finished(comp_res.clone()));
                            if let Err(e) = s.send(comp_res.clone()) {
                                debug!("error while sending comp result: {e:?}");
                            }
                            comp_res
                        })
                    }
                }
            }
        }
    }

    /// Forget all computations, finished or in progress.
    /// Limit: we may receive in cache the result of a computation
    /// which started before the clear (if this is a problem we could
    /// store a cleaning counter alongside the cache to prevent insertions)
    #[allow(clippy::missing_panics_doc)] // panics if the mutex is poisoned (in which case it's better)
    pub fn clear_cache() {
        CACHE.lock().unwrap().clear();
    }

    fn compute(repo_path: &Path) -> ComputationResult<Self> {
        match gix::open(repo_path) {
            Ok(git_repo) => {
                let tree_git_status = time!(Self::from(&git_repo));
                match tree_git_status {
                    Some(gs) => ComputationResult::Done(gs),
                    None => ComputationResult::None,
                }
            }
            Err(e) => {
                debug!("failed to open repo: {e:?}");
                ComputationResult::None
            }
        }
    }

    fn from(repo: &Repository) -> Option<Self> {
        let current_branch_name = match repo.head_name() {
            Ok(Some(name)) => Some(name.shorten().to_string()),
            Ok(None) => repo.head_id().ok().map(|id| id.shorten_or_id().to_string()),
            Err(e) => {
                debug!("get head failed : {e:?}");
                None
            }
        };
        let line_stats = WorkTreeComparison::with_head(repo.clone())
            .and_then(|comparison| comparison.line_stats());
        let line_stats = match line_stats {
            Ok(line_stats) => line_stats,
            Err(GitError::BareRepository) => LineStats::default(),
            Err(e) => {
                warn!("can't count the changed lines: {e}");
                return None;
            }
        };
        let (ahead, behind) = ahead_behind(repo).unwrap_or((0, 0));
        Some(Self {
            current_branch_name,
            line_stats,
            ahead,
            behind,
        })
    }
}

/// Count the commits of HEAD which aren't in the upstream branch, and
/// the commits of the upstream branch which aren't in HEAD.
/// None when there's no upstream branch.
fn ahead_behind(repo: &Repository) -> Option<(usize, usize)> {
    let head_ref = repo.head_ref().ok()??;
    let upstream_name = head_ref
        .remote_tracking_ref_name(gix::remote::Direction::Fetch)?
        .ok()?;
    let upstream_id = repo
        .find_reference(upstream_name.as_ref())
        .ok()?
        .into_fully_peeled_id()
        .ok()?
        .detach();
    let head_id = repo.head_id().ok()?.detach();
    if head_id == upstream_id {
        return Some((0, 0));
    }
    let count = |from, hidden| -> Option<usize> {
        let walk = repo.rev_walk([from]).with_hidden([hidden]).all().ok()?;
        Some(walk.filter(Result::is_ok).count())
    };
    Some((count(head_id, upstream_id)?, count(upstream_id, head_id)?))
}
