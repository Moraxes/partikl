//! Siatka punktów na torusie do wyszukiwania sąsiadów w promieniu.

use crate::torus::Torus;

/// Najwięcej komórek siatki (większy świat dostaje większe komórki).
const MAX_CELLS: usize = 1 << 22;

/// Punkty posortowane po komórkach (counting sort).
pub struct Grid {
  torus: Torus,
  dims: [usize; 2],
  /// `start[c]..start[c + 1]` to punkty komórki `c` w `items`.
  start: Vec<u32>,
  /// (indeks punktu, pozycja)
  items: Vec<(u32, [f64; 2])>,
}

impl Grid {
  /// Komórki o boku co najmniej `min_cell` (promień typowych zapytań).
  pub fn new(torus: Torus, points: &[[f64; 2]], min_cell: f64) -> Self {
    assert!(min_cell > 0.0);
    let side = min_cell.max((torus.area() / MAX_CELLS as f64).sqrt());
    let dims: [usize; 2] =
      std::array::from_fn(|k| ((torus.size[k] / side).floor() as usize).max(1));
    let mut grid = Grid {
      torus,
      dims,
      start: vec![0; dims[0] * dims[1] + 1],
      items: vec![(0, [0.0; 2]); points.len()],
    };
    let cells: Vec<usize> = points.iter().map(|&p| grid.cell_index(p)).collect();
    for &c in &cells {
      grid.start[c + 1] += 1;
    }
    for c in 1..grid.start.len() {
      grid.start[c] += grid.start[c - 1];
    }
    let mut next = grid.start.clone();
    for (i, (&c, &p)) in cells.iter().zip(points).enumerate() {
      grid.items[next[c] as usize] = (i as u32, p);
      next[c] += 1;
    }
    grid
  }

  fn cell(&self, p: [f64; 2]) -> [usize; 2] {
    let p = self.torus.wrap(p);
    std::array::from_fn(|k| {
      let f = (p[k] / self.torus.size[k] + 0.5) * self.dims[k] as f64;
      (f as usize).min(self.dims[k] - 1)
    })
  }

  fn cell_index(&self, p: [f64; 2]) -> usize {
    let [x, y] = self.cell(p);
    y * self.dims[0] + x
  }

  /// Zakres komórek na osi `k` pokrywający `center ± radius`, każda najwyżej raz.
  fn axis(&self, k: usize, center: usize, radius: f64) -> impl Iterator<Item = usize> + use<> {
    let n = self.dims[k];
    let reach = (radius / (self.torus.size[k] / n as f64)).ceil() as usize;
    let (first, count) = if 2 * reach + 1 >= n {
      (0, n)
    } else {
      ((center + n - reach) % n, 2 * reach + 1)
    };
    (first..first + count).map(move |c| c % n)
  }

  /// `f(j, delta, dist2)` dla każdego punktu w odległości najwyżej `radius` od `p` (po torusie,
  /// także dla punktu leżącego w `p`); `delta` wskazuje od `p` do punktu `j`.
  pub fn for_each_within(&self, p: [f64; 2], radius: f64, mut f: impl FnMut(usize, [f64; 2], f64)) {
    let [cx, cy] = self.cell(p);
    for y in self.axis(1, cy, radius) {
      for x in self.axis(0, cx, radius) {
        let c = y * self.dims[0] + x;
        for &(j, q) in &self.items[self.start[c] as usize..self.start[c + 1] as usize] {
          let d = self.torus.delta(p, q);
          let d2 = d[0] * d[0] + d[1] * d[1];
          if d2 <= radius * radius {
            f(j as usize, d, d2);
          }
        }
      }
    }
  }
}

#[cfg(test)]
mod tests;
