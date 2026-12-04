//! Spreading independent jobs over every core

use std::{
    sync::{Mutex, OnceLock, atomic::AtomicUsize, atomic::Ordering},
    thread,
};

/// How many jobs run at once, every core unless [`set_jobs`] says otherwise
static JOBS: OnceLock<usize> = OnceLock::new();

/// Caps how many jobs run at once.
///
/// Each job holds a whole state graph (about 800 bytes a state), so on a machine with more cores
/// than memory the largest sweeps need fewer jobs than cores. Only the first call has any effect.
pub fn set_jobs(jobs: usize) {
    let _ = JOBS.set(jobs.max(1));
}

/// How many jobs run at once
pub(super) fn worker_count() -> usize {
    JOBS.get()
        .copied()
        .unwrap_or_else(|| thread::available_parallelism().map_or(1, std::num::NonZero::get))
}

/// Maps `f` over `jobs` on every core, keeping the order of `jobs`. Reports progress on stderr.
pub(super) fn parallel_map<T: Send, R: Send>(jobs: Vec<T>, f: impl Fn(T) -> R + Sync) -> Vec<R> {
    let total = jobs.len();
    let queue = Mutex::new(jobs.into_iter().enumerate());
    let results = Mutex::new(Vec::with_capacity(total));
    let done = AtomicUsize::new(0);
    let workers = worker_count();

    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    // take the lock only long enough to pull the next job
                    let next = queue.lock().expect("poisoned").next();
                    let Some((i, job)) = next else { break };
                    let result = f(job);
                    results.lock().expect("poisoned").push((i, result));
                    let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                    eprint!("\r{n}/{total}");
                }
            });
        }
    });
    eprintln!();

    let mut results = results.into_inner().expect("poisoned");
    results.sort_unstable_by_key(|&(i, _)| i);
    results.into_iter().map(|(_, r)| r).collect()
}
