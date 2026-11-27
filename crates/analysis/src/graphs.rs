//! Grafy bliskości jąder na torusie: Delaunay ⊇ Gabriel ⊇ RNG (plan, 3.4).
//!
//! - Delaunay z kopiami punktów leżących przy krawędziach świata (obrazy okresowe).
//! - Gabriel: krawędź `pq`, gdy żaden inny punkt nie leży w domkniętym kole o średnicy `pq`
//!   (punkt na okręgu blokuje, z tolerancją numeryczną: przekątne kwadratu odpadają).
//! - RNG: krawędź `pq`, gdy żaden punkt `r` nie ma `max(|pr|, |qr|) < |pq|`.
//! - Wszystkie obcięte do `max_len` (mniejszego niż połowa krótszego boku świata).
//! - Wejścia zdegenerowane (mniej niż 3 punkty, punkty współliniowe) dają poprawne grafy i dalej
//!   `rng ⊆ gabriel ⊆ delaunay`.
//!
//! Gabriel i RNG nie zależą od triangulacji: punkt blokujący krawędź `pq` leży od `p` nie dalej niż
//! `q`, więc wystarczy sprawdzić sąsiadów `p` z siatki. Punkt pokrywający się z końcem krawędzi jej
//! nie blokuje. Delaunay to krawędzie triangulacji uzupełnione o krawędzie Gabriela (należą do
//! każdej triangulacji Delaunaya; triangulacja może je zgubić tylko przez błędy numeryczne). Przy
//! punktach współokręgowych o wyborze przekątnej decyduje numer punktu.

use delaunator::{EMPTY, Point, next_halfedge, triangulate};

use crate::grid::Grid;
use crate::par::par_map;
use crate::torus::Torus;
use crate::types::{Edge, Graphs};

/// Względna tolerancja porównań w kryteriach Gabriela i RNG (w jednostkach `|pq|²`): w Gabrielu
/// punkt tuż za okręgiem jeszcze blokuje, w RNG remis odległości jeszcze nie blokuje.
const TIE: f64 = 1e-9;
/// Punkt, którego kwadrat odległości od końca krawędzi to najwyżej ten ułamek `|pq|²`, pokrywa się
/// z tym końcem.
const SAME2: f64 = 1e-18;
/// Zaburzenie położeń przed triangulacją (ułamek krótszego boku świata). Zależy tylko od numeru
/// punktu, więc wszystkie obrazy punktu przesuwają się tak samo i triangulacja punktów
/// współokręgowych (siatka kwadratowa) albo pokrywających się jest okresowa.
const JITTER: f64 = 1e-9;

/// Grafy na punktach (środkach jąder); indeksy krawędzi to indeksy w `points`.
///
/// Panikuje, gdy `max_len` nie jest mniejsze niż połowa krótszego boku świata. Dla `max_len <= 0`
/// grafy są puste.
pub fn build_graphs(points: &[[f64; 2]], torus: Torus, max_len: f64) -> Graphs {
  let half = 0.5 * torus.size[0].min(torus.size[1]);
  assert!(
    max_len < half,
    "max_len {max_len} nie jest mniejsze niż połowa boku świata {half}"
  );
  if points.len() < 2 || max_len <= 0.0 {
    return Graphs::default();
  }
  let (gabriel, rng) = proximity(points, torus, max_len);
  let mut delaunay = delaunay(points, torus, max_len);
  delaunay.extend_from_slice(&gabriel);
  delaunay.sort_unstable_by_key(|e| (e.a, e.b));
  delaunay.dedup_by_key(|e| (e.a, e.b));
  Graphs {
    delaunay,
    gabriel,
    rng,
  }
}

/// Krawędź między punktami `a < b` przez najbliższy obraz.
fn edge(points: &[[f64; 2]], torus: Torus, a: usize, b: usize) -> Edge {
  Edge {
    a: a as u32,
    b: b as u32,
    image: torus.image(points[a], points[b]),
    dist: torus.dist(points[a], points[b]),
  }
}

/// Sąsiad punktu: numer, najkrótsze przesunięcie do niego i kwadrat jego długości.
struct Near {
  j: usize,
  d: [f64; 2],
  d2: f64,
}

/// Czy `r` leży w domkniętym kole o średnicy `pq` (przesunięcia względem `p`) i nie pokrywa się
/// z żadnym z końców. Z twierdzenia Talesa: `(r − p)·(r − q) <= 0`.
fn in_diameter_disc(q: &Near, r: &Near) -> bool {
  let from_q = [r.d[0] - q.d[0], r.d[1] - q.d[1]];
  let same = SAME2 * q.d2;
  r.d[0] * from_q[0] + r.d[1] * from_q[1] <= TIE * q.d2
    && r.d2 > same
    && from_q[0] * from_q[0] + from_q[1] * from_q[1] > same
}

/// Krawędzie Gabriela i RNG (podzbiór), obie rosnąco po `(a, b)`.
fn proximity(points: &[[f64; 2]], torus: Torus, max_len: f64) -> (Vec<Edge>, Vec<Edge>) {
  // Komórki odrobinę większe od promienia zapytań: wystarcza otoczenie 3×3.
  let grid = Grid::new(torus, points, 1.001 * max_len);
  let max2 = max_len * max_len;
  // (krawędź Gabriela, czy należy też do RNG) według mniejszego końca.
  let found: Vec<Vec<(Edge, bool)>> = par_map(points.len(), |a| {
    let mut near = Vec::new();
    // Zapas promienia na punkty blokujące tuż za okręgiem przy `|pq| = max_len`.
    grid.for_each_within(points[a], (1.0 + 1e-6) * max_len, |j, d, d2| {
      if j != a {
        near.push(Near { j, d, d2 });
      }
    });
    // Najbliżsi najpierw: zwykle to oni blokują, więc sprawdzanie kończy się szybko.
    near.sort_unstable_by(|x, y| x.d2.total_cmp(&y.d2));
    let mut edges: Vec<(Edge, bool)> = near
      .iter()
      .filter(|q| q.j > a && q.d2 <= max2)
      .filter_map(|q| {
        let reach = (1.0 + 2.0 * TIE) * q.d2;
        let blockers = || {
          near
            .iter()
            .take_while(move |r| r.d2 <= reach)
            .filter(|r| r.j != q.j)
        };
        if blockers().any(|r| in_diameter_disc(q, r)) {
          return None;
        }
        // Odległość `qr` po torusie: przy `3·max_len` większym od boku świata `r` bywa blisko `p`
        // i `q` przez różne obrazy.
        let closer = (1.0 - TIE) * q.d2;
        let in_lune =
          blockers().any(|r| r.d2 < closer && torus.dist2(points[q.j], points[r.j]) < closer);
        Some((edge(points, torus, a, q.j), !in_lune))
      })
      .collect();
    edges.sort_unstable_by_key(|(e, _)| e.b);
    edges
  });
  let gabriel = found.iter().flatten().map(|&(e, _)| e).collect();
  let rng = found
    .iter()
    .flatten()
    .filter(|(_, relative)| *relative)
    .map(|&(e, _)| e)
    .collect();
  (gabriel, rng)
}

/// Deterministyczne zaburzenie punktu `i`: obie składowe w `[-0.5, 0.5)` (SplitMix64).
fn jitter(i: usize) -> [f64; 2] {
  std::array::from_fn(|k| {
    let mut z = (2 * i + k + 1) as u64;
    z = z.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64 - 0.5
  })
}

/// Krawędzie triangulacji Delaunaya na torusie, najwyżej `max_len`, w dowolnej kolejności.
///
/// Triangulowane są punkty świata i ich kopie w pasie wokół niego. Zbyt wąski pas (pustki bez
/// punktów) daje fałszywe krawędzie, więc jest poszerzany, aż każda krótka krawędź należy do
/// trójkąta, którego okrąg opisany mieści się w pokrytym obszarze (a więc jest pusty na całym
/// torusie).
fn delaunay(points: &[[f64; 2]], torus: Torus, max_len: f64) -> Vec<Edge> {
  let scale = JITTER * torus.size[0].min(torus.size[1]);
  let primary: Vec<[f64; 2]> = points
    .iter()
    .enumerate()
    .map(|(i, &p)| {
      let (p, j) = (torus.wrap(p), jitter(i));
      [p[0] + scale * j[0], p[1] + scale * j[1]]
    })
    .collect();
  // Pusty okrąg na torusie ma promień najwyżej pół przekątnej świata, więc pas szerokości
  // przekątnej wystarcza zawsze.
  let full = 1.001 * torus.size[0].hypot(torus.size[1]);
  let spacing = (torus.area() / points.len() as f64).sqrt();
  let mut margin = max_len.max(3.0 * spacing).min(full);
  loop {
    let complete = margin >= full;
    if let Some(edges) = delaunay_within(points, &primary, torus, max_len, margin, complete) {
      return edges;
    }
    margin = (2.0 * margin).min(full);
  }
}

/// Jedna próba z pasem szerokości `margin`; `None`, gdy pas okazał się za wąski. Przy `complete`
/// pas na pewno wystarcza i wynik jest zawsze.
fn delaunay_within(
  points: &[[f64; 2]],
  primary: &[[f64; 2]],
  torus: Torus,
  max_len: f64,
  margin: f64,
  complete: bool,
) -> Option<Vec<Edge>> {
  let n = primary.len();
  let [w, h] = torus.size;
  let bound = [0.5 * w + margin, 0.5 * h + margin];
  let reach: [i32; 2] = std::array::from_fn(|k| (margin / torus.size[k]).ceil() as i32);
  // Najpierw punkty świata (numery 0..n), potem kopie; `origin` to numer punktu wejściowego.
  let mut copies: Vec<Point> = primary.iter().map(|&p| p.into()).collect();
  let mut origin: Vec<usize> = (0..n).collect();
  for (i, p) in primary.iter().enumerate() {
    for ky in -reach[1]..=reach[1] {
      let y = p[1] + f64::from(ky) * h;
      if y.abs() > bound[1] {
        continue;
      }
      for kx in -reach[0]..=reach[0] {
        let x = p[0] + f64::from(kx) * w;
        if (kx, ky) != (0, 0) && x.abs() <= bound[0] {
          copies.push(Point { x, y });
          origin.push(i);
        }
      }
    }
  }
  let triangulation = triangulate(&copies);
  // Kopie współliniowe: triangulacja nie ma trójkątów.
  if triangulation.is_empty() && !complete {
    return None;
  }
  // Czy okrąg opisany trójkąta leży w obszarze, z którego wzięto wszystkie kopie.
  let covered: Vec<bool> = triangulation
    .triangles
    .as_chunks::<3>()
    .0
    .iter()
    .map(|t| {
      let [a, b, c] = [&copies[t[0]], &copies[t[1]], &copies[t[2]]];
      let (center, radius) = circumcircle([a.x, a.y], [b.x, b.y], [c.x, c.y]);
      // Dla zdegenerowanego trójkąta (NaN, nieskończoność) fałsz.
      (0..2).all(|k| center[k].abs() + radius < bound[k] - 1e-6 * margin)
    })
    .collect();

  let max2 = max_len * max_len;
  let half = 0.5 * w.min(h);
  let mut edges = Vec::new();
  for e in 0..triangulation.triangles.len() {
    let twin = triangulation.halfedges[e];
    if twin != EMPTY && twin < e {
      continue;
    }
    let u = triangulation.triangles[e];
    let v = triangulation.triangles[next_halfedge(e)];
    // Każdą krawędź torusa bierzemy raz: od kopii w świecie końca o mniejszym numerze.
    let (low, high) = if origin[u] < origin[v] {
      (u, v)
    } else {
      (v, u)
    };
    let (a, b) = (origin[low], origin[high]);
    if low >= n || a == b {
      continue;
    }
    // Pierwszy warunek odrzuca krawędź idącą przez dalszy obraz.
    let d = [
      copies[high].x - copies[low].x,
      copies[high].y - copies[low].y,
    ];
    if d[0] * d[0] + d[1] * d[1] > half * half || torus.dist2(points[a], points[b]) > max2 {
      continue;
    }
    if !(complete || covered[e / 3] || (twin != EMPTY && covered[twin / 3])) {
      return None;
    }
    edges.push(edge(points, torus, a, b));
  }
  Some(edges)
}

/// Środek i promień okręgu przez trzy punkty.
fn circumcircle(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> ([f64; 2], f64) {
  let d = [b[0] - a[0], b[1] - a[1]];
  let e = [c[0] - a[0], c[1] - a[1]];
  let dd = d[0] * d[0] + d[1] * d[1];
  let ee = e[0] * e[0] + e[1] * e[1];
  let inv = 0.5 / (d[0] * e[1] - d[1] * e[0]);
  let x = (e[1] * dd - d[1] * ee) * inv;
  let y = (d[0] * ee - e[0] * dd) * inv;
  ([a[0] + x, a[1] + y], x.hypot(y))
}

#[cfg(test)]
mod tests;
