//! Równoległe mapowanie po indeksach (wątki z biblioteki standardowej).

use std::sync::atomic::{AtomicUsize, Ordering};

/// Liczba wątków roboczych.
pub fn threads() -> usize {
  std::thread::available_parallelism().map_or(4, |n| n.get())
}

/// `(0..n).map(f)` na wielu wątkach; wynik w kolejności indeksów. Praca rozdawana blokami, więc
/// nierówny koszt elementów (gęste jądra) nie zostawia wątków bez zajęcia.
pub fn par_map<R: Send>(n: usize, f: impl Fn(usize) -> R + Sync) -> Vec<R> {
  let threads = threads();
  let block = (n / (threads * 16)).max(1);
  if n <= block || threads == 1 {
    return (0..n).map(f).collect();
  }
  let next = AtomicUsize::new(0);
  let mut blocks: Vec<(usize, Vec<R>)> = std::thread::scope(|scope| {
    let workers: Vec<_> = (0..threads)
      .map(|_| {
        scope.spawn(|| {
          let mut done = Vec::new();
          loop {
            let from = next.fetch_add(block, Ordering::Relaxed);
            if from >= n {
              return done;
            }
            let to = (from + block).min(n);
            done.push((from, (from..to).map(&f).collect()));
          }
        })
      })
      .collect();
    workers
      .into_iter()
      .flat_map(|w| w.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
      .collect()
  });
  blocks.sort_unstable_by_key(|(from, _)| *from);
  blocks.into_iter().flat_map(|(_, rows)| rows).collect()
}
