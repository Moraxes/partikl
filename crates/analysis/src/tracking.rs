//! Śledzenie grup w czasie: indeks Jaccarda po id członków (plan, 3.10).
//!
//! „Większość” to ściśle ponad połowa. Grupa biorąca udział w połączeniu albo podziale nie dostaje
//! narodzin ani zaniku, nawet bez pary: jej pochodzenie albo los opisuje tamto zdarzenie.

use crate::grid::Grid;
use crate::params::Params;
use crate::torus::Torus;
use crate::types::{Core, NONE};

/// Zdarzenie między dwiema migawkami; liczby to indeksy grup w odpowiedniej migawce.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
  /// Nowa grupa, bez poprzedniczki.
  Birth { next: u32 },
  /// Grupa bez następczyni.
  Death { prev: u32 },
  /// Kilka grup (co najmniej dwie, większość członków każdej) w jednej.
  Merge { from: Vec<u32>, into: u32 },
  /// Jedna grupa w kilku (co najmniej dwie, większość członków każdej pochodzi z niej).
  Split { from: u32, into: Vec<u32> },
}

/// Dopasowanie grup dwóch migawek. Dopasowanie jest wzajemnie jednoznaczne.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tracking {
  /// `forward[prev]`: ta sama grupa w następnej migawce.
  pub forward: Vec<Option<u32>>,
  /// `backward[next]`: ta sama grupa w poprzedniej.
  pub backward: Vec<Option<u32>>,
  /// `jaccard[prev]`: indeks Jaccarda dopasowanej pary (0 bez pary).
  pub jaccard: Vec<f64>,
  /// Połączenia (po `into`), podziały (po `from`), narodziny, zaniki.
  pub events: Vec<Event>,
}

impl Tracking {
  fn unmatched(prev: usize, next: usize) -> Tracking {
    Tracking {
      forward: vec![None; prev],
      backward: vec![None; next],
      jaccard: vec![0.0; prev],
      events: Vec::new(),
    }
  }

  fn pair(&mut self, prev: u32, next: u32, jaccard: f64) {
    self.forward[prev as usize] = Some(next);
    self.backward[next as usize] = Some(prev);
    self.jaccard[prev as usize] = jaccard;
  }

  fn is_free(&self, prev: u32, next: u32) -> bool {
    self.forward[prev as usize].is_none() && self.backward[next as usize].is_none()
  }

  /// Dopisuje narodziny i zaniki grup bez pary, które nie biorą udziału w połączeniu ani podziale.
  fn finish(mut self) -> Tracking {
    let (died, born) = involved(&self.events, self.forward.len(), self.backward.len());
    for (next, pair) in self.backward.iter().enumerate() {
      if pair.is_none() && !born[next] {
        self.events.push(Event::Birth { next: next as u32 });
      }
    }
    for (prev, pair) in self.forward.iter().enumerate() {
      if pair.is_none() && !died[prev] {
        self.events.push(Event::Death { prev: prev as u32 });
      }
    }
    self
  }
}

/// Które grupy poprzedniej i następnej migawki biorą udział w połączeniu albo podziale.
fn involved(events: &[Event], prev: usize, next: usize) -> (Vec<bool>, Vec<bool>) {
  let (mut a, mut b) = (vec![false; prev], vec![false; next]);
  for event in events {
    match event {
      Event::Merge { from, into } => {
        from.iter().for_each(|&p| a[p as usize] = true);
        b[*into as usize] = true;
      }
      Event::Split { from, into } => {
        a[*from as usize] = true;
        into.iter().for_each(|&n| b[n as usize] = true);
      }
      Event::Birth { .. } | Event::Death { .. } => {}
    }
  }
  (a, b)
}

/// Niepuste przecięcie pary grup.
#[derive(Clone, Copy, Debug)]
struct Overlap {
  prev: u32,
  next: u32,
  shared: usize,
}

/// Wszystkie niepuste przecięcia, rosnąco po `(prev, next)`.
fn overlaps(prev: &[&[u32]], next: &[&[u32]]) -> Vec<Overlap> {
  let ids = next.iter().filter_map(|g| g.last()).max();
  let mut group = vec![NONE; ids.map_or(0, |&m| m as usize + 1)];
  for (g, members) in next.iter().enumerate() {
    for &id in *members {
      group[id as usize] = g as u32;
    }
  }
  let mut out = Vec::new();
  let mut hits: Vec<u32> = Vec::new();
  for (p, members) in prev.iter().enumerate() {
    hits.clear();
    hits.extend(
      members
        .iter()
        .filter_map(|&id| group.get(id as usize).copied())
        .filter(|&g| g != NONE),
    );
    hits.sort_unstable();
    out.extend(hits.chunk_by(|a, b| a == b).map(|run| Overlap {
      prev: p as u32,
      next: run[0],
      shared: run.len(),
    }));
  }
  out
}

/// Pary po zbiorach id (zachłannie od największego J) oraz połączenia i podziały; jeszcze bez
/// narodzin i zaników.
fn by_members(prev: &[&[u32]], next: &[&[u32]], threshold: f64) -> Tracking {
  let overlaps = overlaps(prev, next);
  let mut tracking = Tracking::unmatched(prev.len(), next.len());

  let mut candidates: Vec<(f64, u32, u32)> = overlaps
    .iter()
    .map(|o| {
      let union = prev[o.prev as usize].len() + next[o.next as usize].len() - o.shared;
      (o.shared as f64 / union as f64, o.prev, o.next)
    })
    .filter(|c| c.0 >= threshold)
    .collect();
  candidates.sort_by(|a, b| b.0.total_cmp(&a.0).then((a.1, a.2).cmp(&(b.1, b.2))));
  for (jaccard, p, n) in candidates {
    if tracking.is_free(p, n) {
      tracking.pair(p, n, jaccard);
    }
  }

  // `sources[next]`: grupy, których większość trafiła do niej; `products[prev]`: grupy, których
  // większość pochodzi z niej.
  let mut sources = vec![Vec::new(); next.len()];
  let mut products = vec![Vec::new(); prev.len()];
  for o in &overlaps {
    if 2 * o.shared > prev[o.prev as usize].len() {
      sources[o.next as usize].push(o.prev);
    }
    if 2 * o.shared > next[o.next as usize].len() {
      products[o.prev as usize].push(o.next);
    }
  }
  for (into, from) in sources.into_iter().enumerate() {
    if from.len() >= 2 {
      tracking.events.push(Event::Merge {
        from,
        into: into as u32,
      });
    }
  }
  for (from, into) in products.into_iter().enumerate() {
    if into.len() >= 2 {
      tracking.events.push(Event::Split {
        from: from as u32,
        into,
      });
    }
  }
  tracking
}

/// Dopasowanie po zbiorach id (listy rosnące, w obrębie migawki rozłączne): para od progu
/// `threshold` (i co najmniej jednego wspólnego członka).
pub fn match_members(prev: &[&[u32]], next: &[&[u32]], threshold: f64) -> Tracking {
  by_members(prev, next, threshold).finish()
}

/// Jak `match_members` dla jąder (próg `params.jaccard_min`); niedopasowane przy szybkiej wymianie
/// członków dopasowuje też po położeniu przewidzianym z prędkości (`center + vel·elapsed`,
/// w promieniu `eps` plus promień poprzedniego jądra), od najbliższej pary. Jądra biorące udział
/// w połączeniu albo podziale nie są dopasowywane po położeniu. `jaccard` takiej pary to faktyczny
/// indeks (poniżej progu, także 0).
pub fn match_cores(
  prev: &[Core],
  next: &[Core],
  elapsed_secs: f64,
  torus: Torus,
  params: &Params,
) -> Tracking {
  fn members(cores: &[Core]) -> Vec<&[u32]> {
    cores.iter().map(|c| c.members.as_slice()).collect()
  }
  let (a, b) = (members(prev), members(next));
  let mut tracking = by_members(&a, &b, params.jaccard_min);

  let (busy_prev, busy_next) = involved(&tracking.events, prev.len(), next.len());
  let free: Vec<u32> = (0..next.len() as u32)
    .filter(|&n| tracking.backward[n as usize].is_none() && !busy_next[n as usize])
    .collect();
  let centers: Vec<[f64; 2]> = free.iter().map(|&n| next[n as usize].center).collect();
  if !centers.is_empty() {
    let grid = Grid::new(torus, &centers, 4.0 * params.eps);
    // (kwadrat odległości od przewidzianego położenia, prev, next)
    let mut candidates: Vec<(f64, u32, u32)> = Vec::new();
    for (p, core) in prev.iter().enumerate() {
      if tracking.forward[p].is_some() || busy_prev[p] {
        continue;
      }
      let predicted = std::array::from_fn(|k| core.center[k] + core.vel[k] * elapsed_secs);
      grid.for_each_within(predicted, params.eps + core.radius, |j, _, d2| {
        candidates.push((d2, p as u32, free[j]));
      });
    }
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))));
    for (_, p, n) in candidates {
      if tracking.is_free(p, n) {
        tracking.pair(p, n, jaccard(a[p as usize], b[n as usize]));
      }
    }
  }
  tracking.finish()
}

/// Indeks Jaccarda dwóch rosnących list.
fn jaccard(a: &[u32], b: &[u32]) -> f64 {
  let shared = a.iter().filter(|id| b.binary_search(id).is_ok()).count();
  let union = a.len() + b.len() - shared;
  if union == 0 {
    0.0
  } else {
    shared as f64 / union as f64
  }
}

#[cfg(test)]
mod tests;
