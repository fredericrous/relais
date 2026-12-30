//! Reading or fetching many repositories side by side.

use super::spawn_worker;

/// How many repositories `list` fetches at once.
pub const PARALLEL: usize = 8;

/// `f` over `items` on up to [`PARALLEL`] threads, the results in
/// the items' order. Every git call costs a process, so the repositories
/// under a root are read side by side, as they are fetched.
pub fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    par_map_wide(items, PARALLEL, f)
}

/// [`par_map`] on up to `width` threads (at least one).
pub fn par_map_wide<T: Sync, R: Send>(
    items: &[T],
    width: usize,
    f: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: std::sync::Mutex<Vec<(usize, R)>> = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        let work = || loop {
            let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let Some(item) = items.get(index) else {
                break;
            };
            let mapped = f(item);
            results
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push((index, mapped));
        };
        let workers: Vec<_> = (0..width.max(1).min(items.len()))
            .map(|_| spawn_worker(scope, work))
            .collect();
        for worker in workers {
            worker
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        }
    });
    let mut results = results
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    results.sort_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}
