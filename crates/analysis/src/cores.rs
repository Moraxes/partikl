//! Jądra: DBSCAN na torusie, wszystkie gatunki naraz (plan, 3.2).
//!
//! - Cząstka rdzeniowa: co najmniej `min_pts` cząstek (razem z nią) w odległości `≤ eps`.
//! - Jądro: cząstki rdzeniowe połączone łańcuchem takich sąsiedztw plus brzegowe (nierdzeniowe
//!   w zasięgu rdzeniowej); brzegowa idzie do jądra najbliższej rdzeniowej (remis: mniejsze id).
//! - Wynik nie zależy od kolejności wierszy migawki ani od przesunięcia całego stanu po torusie.
//! - Hipergęste jądra (tysiące cząstek w `eps`): siatka o boku `≤ eps/√2`, gęsta komórka łączona
//!   hurtem, bez kosztu kwadratowego.
//! - Cząstka o nieskończonej albo nieliczbowej pozycji to gaz.
//!
//! Przebieg: sortowanie cząstek po komórkach, cząstki rdzeniowe, pary komórek połączone parą
//! rdzeniowych (union-find komórek z obrazami torusa), cząstki brzegowe, opisy jąder. Wszystko poza
//! union-find i zbieraniem wyników liczy się na wielu wątkach.

use std::ops::Range;

use crate::par::{par_map, threads};
use crate::params::Params;
use crate::snapshot::Snapshot;
use crate::torus::Torus;
use crate::types::{Core, CoreSet, NONE};
use crate::union_find::{UnionFind, Winding};

/// Względny zapas porównań prostokątów z `eps²`: oszacowaniami rozstrzygane są tylko przypadki
/// z dala od progu, resztę liczy `Torus::dist2` na punktach.
const MARGIN: f64 = 1e-9;
/// Tyle par punktów dwóch zbiorów sprawdza się wprost, bez dalszego dzielenia.
const BRUTE_PAIRS: usize = 64;
/// Najwięcej komórek na osi (chroni przed bezsensownym stosunkiem świata do `eps`).
const MAX_AXIS_CELLS: usize = 1 << 24;

/// Prostokąt otaczający punkty (współrzędne zawinięte).
#[derive(Clone, Copy, Debug)]
struct Bounds {
  lo: [f64; 2],
  hi: [f64; 2],
}

impl Bounds {
  const EMPTY: Bounds = Bounds {
    lo: [f64::INFINITY; 2],
    hi: [f64::NEG_INFINITY; 2],
  };

  fn point(p: [f64; 2]) -> Bounds {
    Bounds { lo: p, hi: p }
  }

  fn of(points: &[[f64; 2]]) -> Bounds {
    points.iter().fold(Bounds::EMPTY, |b, p| Bounds {
      lo: std::array::from_fn(|k| b.lo[k].min(p[k])),
      hi: std::array::from_fn(|k| b.hi[k].max(p[k])),
    })
  }

  /// Dolne i górne oszacowanie kwadratu odległości na płaszczyźnie (bez torusa) między punktami
  /// obu prostokątów; puste prostokąty (bez prędkości w metryce) dają zera.
  fn planar_range(&self, other: &Bounds) -> (f64, f64) {
    if self.lo[0] > self.hi[0] || other.lo[0] > other.hi[0] {
      return (0.0, 0.0);
    }
    let (mut near2, mut far2) = (0.0, 0.0);
    for k in 0..2 {
      let gap = (other.lo[k] - self.hi[k])
        .max(self.lo[k] - other.hi[k])
        .max(0.0);
      let span = (other.hi[k] - self.lo[k]).max(self.hi[k] - other.lo[k]);
      near2 += gap * gap;
      far2 += span * span;
    }
    (near2, far2)
  }

  /// Dolne i górne oszacowanie kwadratu odległości po torusie między punktami obu prostokątów.
  fn dist2_range(&self, other: &Bounds, torus: Torus) -> (f64, f64) {
    let (mut near2, mut far2) = (0.0, 0.0);
    for k in 0..2 {
      let s = torus.size[k];
      let d = 0.5 * ((other.lo[k] + other.hi[k]) - (self.lo[k] + self.hi[k]));
      let d = (d - (d / s).round() * s).abs();
      let half = 0.5 * ((self.hi[k] - self.lo[k]) + (other.hi[k] - other.lo[k]));
      let near = (d - half).max(0.0);
      let far = (d + half).min(0.5 * s);
      near2 += near * near;
      far2 += far * far;
    }
    (near2, far2)
  }
}

/// Zajęta komórka siatki; jej cząstki to ciągły odcinek posortowanych tablic, rdzeniowe z przodu.
#[derive(Clone, Copy, Debug)]
struct Cell {
  x: u32,
  y: u32,
  start: u32,
  len: u32,
  core_len: u32,
  bounds: Bounds,
  core_bounds: Bounds,
  /// Prostokąty przeskalowanych prędkości (wszystkich i rdzeniowych); puste bez prędkości.
  vel_bounds: Bounds,
  core_vel_bounds: Bounds,
}

impl Cell {
  fn points(&self) -> Range<usize> {
    self.start as usize..(self.start + self.len) as usize
  }

  fn core_points(&self) -> Range<usize> {
    self.start as usize..(self.start + self.core_len) as usize
  }
}

/// Wpis do sortowania: komórka w wierszu siatki, przegródka prędkości (0 bez prędkości w
/// metryce), id i wiersz migawki.
#[derive(Clone, Copy, Debug, Default)]
struct Entry {
  x: u32,
  v: u64,
  id: u32,
  row: u32,
}

/// Rzadka siatka: tylko zajęte komórki, posortowane po `(y, x)`.
struct Cells {
  torus: Torus,
  dims: [usize; 2],
  /// O ile komórek w każdą stronę sięga `eps`.
  reach: [usize; 2],
  cells: Vec<Cell>,
  /// `row_start[y]..row_start[y + 1]` to komórki wiersza `y`.
  row_start: Vec<u32>,
  /// Pozycje (zawinięte), id i wiersze migawki w kolejności komórek.
  pos: Vec<[f64; 2]>,
  id: Vec<u32>,
  row: Vec<u32>,
  /// Prędkości razy `velocity_tau` (jednostki długości) w kolejności komórek; puste, gdy metryka
  /// jest samym położeniem.
  vel: Vec<[f64; 2]>,
}

/// Zakresy (włącznie) komórek `center ± reach` na osi o `n` komórkach, każda najwyżej raz.
fn segments(center: usize, reach: usize, n: usize) -> impl Iterator<Item = (usize, usize)> {
  let parts = if 2 * reach + 1 >= n {
    [Some((0, n - 1)), None]
  } else {
    let lo = (center + n - reach) % n;
    let hi = lo + 2 * reach;
    if hi < n {
      [Some((lo, hi)), None]
    } else {
      [Some((lo, n - 1)), Some((0, hi - n))]
    }
  };
  parts.into_iter().flatten()
}

/// Sortuje każdy wiersz siatki po `(x, id)`; grupy wierszy na osobnych wątkach.
fn sort_rows(entries: &mut [Entry], starts: &[u32]) {
  let per_thread = entries.len() / threads() + 1;
  let rows = starts.len() - 1;
  std::thread::scope(|scope| {
    let mut rest = entries;
    let mut y = 0;
    while y < rows {
      let first = y;
      let base = starts[first] as usize;
      while y < rows && (starts[y] as usize - base) < per_thread {
        y += 1;
      }
      let (group, tail) = rest.split_at_mut(starts[y] as usize - base);
      rest = tail;
      if group.is_empty() {
        continue;
      }
      let starts = &starts[first..=y];
      scope.spawn(move || {
        for w in starts.windows(2) {
          group[w[0] as usize - base..w[1] as usize - base]
            .sort_unstable_by_key(|e| (e.x, e.v, e.id));
        }
      });
    }
  });
}

impl Cells {
  /// `wrapped[row]`: zawinięta pozycja wiersza migawki; `scaled_vel[row]`: prędkość razy
  /// `velocity_tau` (puste: metryka bez prędkości).
  fn new(
    torus: Torus,
    wrapped: &[[f64; 2]],
    scaled_vel: &[[f64; 2]],
    ids: &[u32],
    eps: f64,
  ) -> Cells {
    // Bok tuż poniżej eps/√2: przekątna komórki jest mniejsza niż eps. Z prędkością w metryce
    // komórka to kostka 4D (położenie i przeskalowana prędkość) o boku eps/2: jej przekątna też
    // jest mniejsza niż eps, więc cząstki jednej komórki są sąsiadami.
    let side = if scaled_vel.is_empty() {
      eps * std::f64::consts::FRAC_1_SQRT_2 * (1.0 - MARGIN)
    } else {
      0.5 * eps * (1.0 - MARGIN)
    };
    let dims: [usize; 2] = std::array::from_fn(|k| {
      let n = (torus.size[k] / side).ceil().max(1.0);
      assert!(
        n <= MAX_AXIS_CELLS as f64,
        "świat {:?} przy eps {eps}",
        torus.size
      );
      n as usize
    });
    let reach =
      std::array::from_fn(|k| (eps / (torus.size[k] / dims[k] as f64)).floor() as usize + 1);

    let place: Vec<Option<[u32; 2]>> = par_map(wrapped.len(), |row| {
      let p = wrapped[row];
      (p[0].is_finite() && p[1].is_finite()).then(|| {
        std::array::from_fn(|k| {
          let f = (p[k] / torus.size[k] + 0.5) * dims[k] as f64;
          (f as usize).min(dims[k] - 1) as u32
        })
      })
    });

    // Sortowanie przez zliczanie po wierszach siatki.
    let mut starts = vec![0u32; dims[1] + 1];
    for [_, y] in place.iter().flatten() {
      starts[*y as usize + 1] += 1;
    }
    for y in 1..starts.len() {
      starts[y] += starts[y - 1];
    }
    let count = starts[dims[1]] as usize;
    let mut entries = vec![Entry::default(); count];
    let mut next = starts.clone();
    for (row, (cell, &id)) in place.iter().zip(ids).enumerate() {
      if let Some([x, y]) = *cell {
        let slot = &mut next[y as usize];
        let v = scaled_vel.get(row).map_or(0, |u| {
          let bin = |c: f64| ((c / side).floor() as i64).clamp(-(1 << 30), 1 << 30) as i32 as u32;
          (u64::from(bin(u[0])) << 32) | u64::from(bin(u[1]))
        });
        entries[*slot as usize] = Entry {
          x,
          v,
          id,
          row: row as u32,
        };
        *slot += 1;
      }
    }
    sort_rows(&mut entries, &starts);

    let pos: Vec<[f64; 2]> = entries.iter().map(|e| wrapped[e.row as usize]).collect();
    let mut cells: Vec<Cell> = Vec::new();
    let mut row_start = Vec::with_capacity(dims[1] + 1);
    for y in 0..dims[1] {
      row_start.push(cells.len() as u32);
      let mut at = starts[y] as usize;
      for run in entries[at..starts[y + 1] as usize].chunk_by(|a, b| a.x == b.x && a.v == b.v) {
        cells.push(Cell {
          x: run[0].x,
          y: y as u32,
          start: at as u32,
          len: run.len() as u32,
          core_len: 0,
          bounds: Bounds::of(&pos[at..at + run.len()]),
          core_bounds: Bounds::EMPTY,
          vel_bounds: if scaled_vel.is_empty() {
            Bounds::EMPTY
          } else {
            Bounds::of(
              &run
                .iter()
                .map(|e| scaled_vel[e.row as usize])
                .collect::<Vec<_>>(),
            )
          },
          core_vel_bounds: Bounds::EMPTY,
        });
        at += run.len();
      }
    }
    row_start.push(cells.len() as u32);

    Cells {
      torus,
      dims,
      reach,
      cells,
      row_start,
      id: entries.iter().map(|e| e.id).collect(),
      row: entries.iter().map(|e| e.row).collect(),
      vel: if scaled_vel.is_empty() {
        Vec::new()
      } else {
        entries.iter().map(|e| scaled_vel[e.row as usize]).collect()
      },
      pos,
    }
  }

  /// Czy metryka uwzględnia prędkość (wtedy skróty po prostokątach komórek nie obowiązują: bliskie
  /// położenia nie gwarantują sąsiedztwa).
  fn with_velocity(&self) -> bool {
    !self.vel.is_empty()
  }

  /// Kwadrat odległości cząstek `i` i `j` (kolejność komórek): położenie po torusie plus
  /// różnica przeskalowanych prędkości.
  fn dist2(&self, i: usize, j: usize) -> f64 {
    let d = self.torus.dist2(self.pos[i], self.pos[j]);
    if self.vel.is_empty() {
      return d;
    }
    let (a, b) = (self.vel[i], self.vel[j]);
    d + (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
  }

  /// Zajęte komórki w zasięgu komórki `c` (razem z nią) o indeksach co najmniej `from`.
  fn neighbours(&self, c: usize, from: usize, out: &mut Vec<usize>) {
    out.clear();
    let cell = &self.cells[c];
    for (y0, y1) in segments(cell.y as usize, self.reach[1], self.dims[1]) {
      for y in y0..=y1 {
        let first = self.row_start[y] as usize;
        let end = self.row_start[y + 1] as usize;
        if end <= from || first == end {
          continue;
        }
        let row = &self.cells[first..end];
        for (x0, x1) in segments(cell.x as usize, self.reach[0], self.dims[0]) {
          let skip = row.partition_point(|d| (d.x as usize) < x0);
          for (i, d) in row.iter().enumerate().skip(skip) {
            if d.x as usize > x1 {
              break;
            }
            if first + i >= from {
              out.push(first + i);
            }
          }
        }
      }
    }
  }

  /// Czy cząstka `i` komórki `c` ma w promieniu `eps` co najmniej `min_pts` cząstek.
  fn is_core(&self, c: usize, i: usize, near: &[usize], eps2: f64, min_pts: usize) -> bool {
    if self.with_velocity() {
      // Cała własna komórka (kostka 4D) leży w zasięgu.
      let mut count = self.cells[c].len as usize;
      for &d in near {
        if count >= min_pts {
          return true;
        }
        if d == c {
          continue;
        }
        let cell = &self.cells[d];
        let (lo, hi) = Bounds::point(self.pos[i]).dist2_range(&cell.bounds, self.torus);
        let (vlo, vhi) = Bounds::point(self.vel[i]).planar_range(&cell.vel_bounds);
        if lo + vlo > eps2 * (1.0 + MARGIN) {
          continue;
        }
        if hi + vhi <= eps2 * (1.0 - MARGIN) {
          count += cell.len as usize;
          continue;
        }
        for j in cell.points() {
          if self.dist2(i, j) <= eps2 {
            count += 1;
            if count >= min_pts {
              return true;
            }
          }
        }
      }
      return count >= min_pts;
    }
    let p = self.pos[i];
    // Cała własna komórka leży w zasięgu.
    let mut count = self.cells[c].len as usize;
    for &d in near {
      if count >= min_pts {
        break;
      }
      if d == c {
        continue;
      }
      let cell = &self.cells[d];
      let (lo, hi) = Bounds::point(p).dist2_range(&cell.bounds, self.torus);
      if lo > eps2 * (1.0 + MARGIN) {
        continue;
      }
      if hi <= eps2 * (1.0 - MARGIN) {
        count += cell.len as usize;
        continue;
      }
      for &q in &self.pos[cell.points()] {
        if self.torus.dist2(p, q) <= eps2 {
          count += 1;
          if count >= min_pts {
            break;
          }
        }
      }
    }
    count >= min_pts
  }

  /// Wyznacza cząstki rdzeniowe i przestawia je na przód komórek.
  fn mark_cores(&mut self, eps2: f64, min_pts: usize) {
    let flags: Vec<Vec<bool>> = par_chunks(self.cells.len(), |range| {
      let mut near = Vec::new();
      let mut out = Vec::new();
      for c in range {
        let cell = &self.cells[c];
        if cell.len as usize >= min_pts {
          out.resize(out.len() + cell.len as usize, true);
          continue;
        }
        self.neighbours(c, 0, &mut near);
        out.extend(
          cell
            .points()
            .map(|i| self.is_core(c, i, &near, eps2, min_pts)),
        );
      }
      out
    });
    let flags: Vec<bool> = flags.into_iter().flatten().collect();
    for cell in &mut self.cells {
      let mut front = cell.start as usize;
      for i in cell.points() {
        if flags[i] {
          // Miejsca `front..i` to nierdzeniowe, więc zamiana nie rusza przejrzanych flag.
          self.pos.swap(front, i);
          self.id.swap(front, i);
          self.row.swap(front, i);
          if !self.vel.is_empty() {
            self.vel.swap(front, i);
          }
          front += 1;
        }
      }
      cell.core_len = (front - cell.start as usize) as u32;
      cell.core_bounds = Bounds::of(&self.pos[cell.core_points()]);
      if !self.vel.is_empty() {
        cell.core_vel_bounds = Bounds::of(&self.vel[cell.core_points()]);
      }
    }
  }

  /// Krawędzie między komórkami, których cząstki rdzeniowe sąsiadują: `(c, d, image)`.
  fn links(&self, eps2: f64) -> Vec<Vec<(u32, u32, [i32; 2])>> {
    par_chunks(self.cells.len(), |range| {
      let mut near = Vec::new();
      let mut out = Vec::new();
      for c in range {
        let a = &self.cells[c];
        if a.core_len == 0 {
          continue;
        }
        self.neighbours(c, c + 1, &mut near);
        for &d in &near {
          let b = &self.cells[d];
          if b.core_len == 0 {
            continue;
          }
          let (lo, hi) = a.core_bounds.dist2_range(&b.core_bounds, self.torus);
          let (vlo, vhi) = a.core_vel_bounds.planar_range(&b.core_vel_bounds);
          if lo + vlo > eps2 * (1.0 + MARGIN) {
            continue;
          }
          let (pa, pb) = (&self.pos[a.core_points()], &self.pos[b.core_points()]);
          let pair = if self.with_velocity() && hi + vhi <= eps2 * (1.0 - MARGIN) {
            Some((pa[0], pb[0]))
          } else if self.with_velocity() {
            a.core_points().find_map(|i| {
              b.core_points()
                .find(|&j| self.dist2(i, j) <= eps2)
                .map(|j| (self.pos[i], self.pos[j]))
            })
          } else if hi <= eps2 * (1.0 - MARGIN) {
            Some((pa[0], pb[0]))
          } else if pa.len() * pb.len() <= BRUTE_PAIRS {
            brute_pair(self.torus, pa, pb, eps2)
          } else {
            close_pair(self.torus, &mut pa.to_vec(), &mut pb.to_vec(), eps2)
          };
          if let Some((p, q)) = pair {
            out.push((c as u32, d as u32, self.torus.image(p, q)));
          }
        }
      }
      out
    })
  }

  /// Cząstki brzegowe: `(i, d, j)`, gdzie `j` to najbliższa cząstce `i` rdzeniowa (remis: mniejsze
  /// id), leżąca w komórce `d`.
  fn borders(&self, eps2: f64) -> Vec<Vec<(u32, u32, u32)>> {
    par_chunks(self.cells.len(), |range| {
      let mut near = Vec::new();
      let mut out = Vec::new();
      for c in range {
        let cell = &self.cells[c];
        if cell.core_len == cell.len {
          continue;
        }
        self.neighbours(c, 0, &mut near);
        for i in cell.core_points().end..cell.points().end {
          let p = self.pos[i];
          // (kwadrat odległości, id, komórka, cząstka)
          let mut best: Option<(f64, u32, usize, usize)> = None;
          for &d in &near {
            let other = &self.cells[d];
            if other.core_len == 0 {
              continue;
            }
            let limit = best.map_or(eps2, |b| b.0);
            let (lo, _) = Bounds::point(p).dist2_range(&other.core_bounds, self.torus);
            let vlo = if self.with_velocity() {
              Bounds::point(self.vel[i])
                .planar_range(&other.core_vel_bounds)
                .0
            } else {
              0.0
            };
            if lo + vlo > limit * (1.0 + MARGIN) {
              continue;
            }
            for j in other.core_points() {
              let d2 = self.dist2(i, j);
              if d2 <= eps2 && best.is_none_or(|b| (d2, self.id[j]) < (b.0, b.1)) {
                best = Some((d2, self.id[j], d, j));
              }
            }
          }
          if let Some((_, _, d, j)) = best {
            out.push((i as u32, d as u32, j as u32));
          }
        }
      }
      out
    })
  }
}

/// Dowolna para punktów (po jednym z każdego zbioru) w odległości `≤ eps`, sprawdzana wprost.
fn brute_pair(
  torus: Torus,
  a: &[[f64; 2]],
  b: &[[f64; 2]],
  eps2: f64,
) -> Option<([f64; 2], [f64; 2])> {
  a.iter().find_map(|&p| {
    b.iter()
      .find(|&&q| torus.dist2(p, q) <= eps2)
      .map(|&q| (p, q))
  })
}

/// Jak `brute_pair` dla dużych zbiorów: dzieli większy na połowy i odrzuca prostokąty dalsze niż
/// `eps`, więc dwie gęste komórki tuż poza zasięgiem nie kosztują iloczynu liczności. Przestawia
/// punkty.
fn close_pair(
  torus: Torus,
  a: &mut [[f64; 2]],
  b: &mut [[f64; 2]],
  eps2: f64,
) -> Option<([f64; 2], [f64; 2])> {
  let (lo, hi) = Bounds::of(a).dist2_range(&Bounds::of(b), torus);
  if lo > eps2 * (1.0 + MARGIN) {
    return None;
  }
  if hi <= eps2 * (1.0 - MARGIN) {
    return Some((a[0], b[0]));
  }
  if a.len() * b.len() <= BRUTE_PAIRS {
    return brute_pair(torus, a, b, eps2);
  }
  let split_a = a.len() >= b.len();
  let big: &mut [[f64; 2]] = if split_a { &mut *a } else { &mut *b };
  let bounds = Bounds::of(big);
  let axis = usize::from(bounds.hi[1] - bounds.lo[1] > bounds.hi[0] - bounds.lo[0]);
  let half = big.len() / 2;
  big.select_nth_unstable_by(half, |p, q| p[axis].total_cmp(&q[axis]));
  if split_a {
    let (left, right) = a.split_at_mut(half);
    close_pair(torus, left, b, eps2).or_else(|| close_pair(torus, right, b, eps2))
  } else {
    let (left, right) = b.split_at_mut(half);
    close_pair(torus, a, left, eps2).or_else(|| close_pair(torus, a, right, eps2))
  }
}

/// `f` na kolejnych kawałkach `0..n`, równolegle; wyniki w kolejności kawałków.
fn par_chunks<R: Send>(n: usize, f: impl Fn(Range<usize>) -> R + Sync) -> Vec<R> {
  let chunk = (n / (threads() * 16)).max(64);
  par_map(
    n.div_ceil(chunk),
    |i| f(i * chunk..((i + 1) * chunk).min(n)),
  )
}

/// Cząstka należąca do jądra.
#[derive(Clone, Copy, Debug)]
struct Member {
  /// Korzeń komórki w union-find.
  root: u32,
  /// Wiersz migawki.
  row: u32,
  /// Przesunięcie względem korzenia w obrazach świata.
  offset: [i32; 2],
}

/// Opis jądra z członków (`ids` rosnąco, więc sumy nie zależą od kolejności wierszy). Na osi,
/// wokół której jądro się nie zamyka, środek i promień liczone są z pozycji rozwiniętych po łańcuchu
/// sąsiedztw (także dłuższym niż pół świata); na osi nawiniętej ze średniej kołowej.
fn describe(
  snapshot: &Snapshot,
  wrapped: &[[f64; 2]],
  members: &[Option<Member>],
  ids: &[u32],
  winding: &Winding,
) -> Core {
  let torus = snapshot.torus();
  let member = |id: u32| members[id as usize].expect("członek jądra");
  let n = ids.len() as f64;
  let wound: [bool; 2] = std::array::from_fn(|k| winding.basis().iter().any(|v| v[k] != 0));
  let circular = (wound[0] || wound[1]).then(|| {
    let points: Vec<[f64; 2]> = ids
      .iter()
      .map(|&id| wrapped[member(id).row as usize])
      .collect();
    torus.circular_center(&points).expect("jądro niepuste")
  });
  let first = member(ids[0]).offset;
  let unwrapped = |id: u32, k: usize| {
    let m = member(id);
    wrapped[m.row as usize][k] + f64::from(m.offset[k] - first[k]) * torus.size[k]
  };

  let mut center = [0.0; 2];
  let mut spread = 0.0;
  for k in 0..2 {
    match circular.filter(|_| wound[k]) {
      Some(c) => {
        center[k] = c[k];
        for &id in ids {
          let d = wrapped[member(id).row as usize][k] - c[k];
          let d = d - (d / torus.size[k]).round() * torus.size[k];
          spread += d * d;
        }
      }
      None => {
        center[k] = ids.iter().map(|&id| unwrapped(id, k)).sum::<f64>() / n;
        for &id in ids {
          let d = unwrapped(id, k) - center[k];
          spread += d * d;
        }
      }
    }
  }

  let mut vel = [0.0; 2];
  let mut composition = vec![0; snapshot.types];
  for &id in ids {
    let row = member(id).row as usize;
    let v = snapshot.vel_f64(row);
    vel = [vel[0] + v[0], vel[1] + v[1]];
    composition[snapshot.species[row] as usize] += 1;
  }

  Core {
    members: ids.to_vec(),
    center: torus.wrap(center),
    vel: [vel[0] / n, vel[1] / n],
    composition,
    radius: (spread / n).sqrt(),
  }
}

/// Jądra migawki. Korzysta z `params.eps`, `params.velocity_tau` i progu
/// `params.effective_min_pts` (`min_pts` albo wielokrotność tła).
pub fn find_cores(snapshot: &Snapshot, params: &Params) -> CoreSet {
  let eps = params.eps;
  assert!(eps > 0.0 && eps.is_finite(), "eps {eps}");
  let n = snapshot.len();
  let torus = snapshot.torus();
  let eps2 = eps * eps;

  let wrapped: Vec<[f64; 2]> = par_map(n, |row| torus.wrap(snapshot.pos_f64(row)));
  let tau = params.velocity_tau;
  let scaled_vel: Vec<[f64; 2]> = if tau > 0.0 {
    par_map(n, |row| {
      let v = snapshot.vel_f64(row);
      let v = if v[0].is_finite() && v[1].is_finite() {
        v
      } else {
        [0.0; 2]
      };
      [v[0] * tau, v[1] * tau]
    })
  } else {
    Vec::new()
  };
  let mut grid = Cells::new(torus, &wrapped, &scaled_vel, &snapshot.id, eps);
  grid.mark_cores(eps2, params.effective_min_pts(n, torus.area()));

  let mut uf = UnionFind::new(grid.cells.len());
  for (a, b, image) in grid.links(eps2).into_iter().flatten() {
    uf.union(a as usize, b as usize, image);
  }
  let places: Vec<(usize, [i32; 2])> = (0..grid.cells.len()).map(|c| uf.find(c)).collect();

  // `members[id]`: przynależność cząstki (`None` to gaz).
  let mut members: Vec<Option<Member>> = vec![None; n];
  for (c, cell) in grid.cells.iter().enumerate() {
    let (root, offset) = places[c];
    for i in cell.core_points() {
      members[grid.id[i] as usize] = Some(Member {
        root: root as u32,
        row: grid.row[i],
        offset,
      });
    }
  }
  for (i, d, j) in grid.borders(eps2).into_iter().flatten() {
    let (i, d, j) = (i as usize, d as usize, j as usize);
    let (root, offset) = places[d];
    let image = torus.image(grid.pos[j], grid.pos[i]);
    members[grid.id[i] as usize] = Some(Member {
      root: root as u32,
      row: grid.row[i],
      offset: [offset[0] + image[0], offset[1] + image[1]],
    });
  }

  // Numery jąder w kolejności najmniejszego id członka.
  let mut core_of_root = vec![NONE; grid.cells.len()];
  let mut roots: Vec<usize> = Vec::new();
  let mut sizes: Vec<usize> = Vec::new();
  let mut labels = vec![NONE; n];
  for (id, member) in members.iter().enumerate() {
    let Some(member) = member else { continue };
    let root = member.root as usize;
    if core_of_root[root] == NONE {
      core_of_root[root] = roots.len() as u32;
      roots.push(root);
      sizes.push(0);
    }
    labels[id] = core_of_root[root];
    sizes[core_of_root[root] as usize] += 1;
  }

  // Id członków jądro po jądrze (w jądrze rosnąco).
  let mut starts = vec![0; roots.len() + 1];
  for (c, &size) in sizes.iter().enumerate() {
    starts[c + 1] = starts[c] + size;
  }
  let mut next = starts.clone();
  let mut ids = vec![0u32; starts[roots.len()]];
  for (id, &c) in labels.iter().enumerate() {
    if c != NONE {
      ids[next[c as usize]] = id as u32;
      next[c as usize] += 1;
    }
  }

  let windings: Vec<Winding> = roots.iter().map(|&r| uf.winding(r).clone()).collect();
  let cores = par_map(roots.len(), |c| {
    describe(
      snapshot,
      &wrapped,
      &members,
      &ids[starts[c]..starts[c + 1]],
      &windings[c],
    )
  });
  CoreSet { cores, labels }
}

#[cfg(test)]
mod tests;
