use rayon::prelude::*;

/// Shares the work with the calculation threads when already on one of them.
/// Other threads do it alone: calculations recurse deeper than the stack of a default rayon thread.
pub(crate) fn map<T: Sync, R: Send>(items: &[T], run: impl Fn(&T) -> R + Sync) -> Vec<R> {
    if items.len() > 1 && rayon::current_thread_index().is_some() {
        return items.par_iter().map(&run).collect();
    }
    items.iter().map(run).collect()
}

pub(crate) fn join<A: Send, B: Send>(a: impl FnOnce() -> A + Send, b: impl FnOnce() -> B + Send) -> (A, B) {
    if rayon::current_thread_index().is_some() { rayon::join(a, b) } else { (a(), b()) }
}
