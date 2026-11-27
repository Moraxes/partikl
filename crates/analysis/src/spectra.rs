//! Sprawdziany globalne: funkcja rozkładu radialnego g(r) i czynnik struktury S(k) (plan, 3.8).

use std::f64::consts::{PI, TAU};

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

use crate::grid::Grid;
use crate::par::{par_map, threads};
use crate::torus::Torus;

/// Komórek siatki sąsiadów na `r_max` (mniejsze komórki to mniej kandydatów spoza koła).
const CELLS_PER_RADIUS: f64 = 3.0;

/// Pik g(r) musi wystawać ponad 1 co najmniej o tyle.
const PEAK_EXCESS: f64 = 0.2;
/// Pik g(r) musi też wystawać ponad 1 o tyle odchyleń szumu (z poprawką na rzadkie koszyki).
const PEAK_SIGMAS: f64 = 4.0;
/// Maksimum jest potwierdzone, gdy g spada za nim o taką część nadwyżki piku ponad 1.
const PEAK_DROP: f64 = 0.25;
/// Minimum jest potwierdzone, gdy g rośnie za nim co najmniej o tyle.
const MIN_RISE: f64 = 0.2;
/// Spadek i wzrost g odróżnialny od szumu: tyle odchyleń.
const TURN_SIGMAS: f64 = 3.0;
/// Koszyki nie wyższe od najniższego o więcej niż tyle należą do dna minimum.
const FLOOR_TOLERANCE: f64 = 0.05;

/// Rząd B-sklejanej przypisującej punkt do rastra (kubiczna: 4 węzły na oś).
const SPLINE_ORDER: i32 = 4;

/// g(r) w koszykach `[i·dr, (i+1)·dr)`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rdf {
  /// Środki koszyków.
  pub r: Vec<f64>,
  /// Liczba punktów `b` w pierścieniu wokół punktu `a`, w stosunku do rozmieszczenia losowego o tej
  /// samej gęstości.
  pub g: Vec<f64>,
  /// Przybliżone odchylenie standardowe `g` w koszyku dla rozmieszczenia losowego (szum liczby par);
  /// nieskończone, gdy nie ma żadnej pary punktów. Pusty wektor znaczy „bez szumu”.
  pub noise: Vec<f64>,
}

/// g_AB(r): wokół punktów `a` liczone punkty `b`. `same`: `a` i `b` to ten sam zbiór w tej samej
/// kolejności (bez par punktu z sobą; różne punkty w jednym miejscu się liczą). `r_max` mniejsze niż
/// połowa krótszego boku świata.
///
/// `g[i] = pary_i / (|a| · ρ · π(r₁² − r₀²))`, gdzie ρ to liczba punktów `b` (przy `same` o jeden
/// mniej) przez pole świata. Dla pustych zbiorów `g` jest zerowe.
pub fn rdf(
  torus: Torus,
  a: &[[f64; 2]],
  b: &[[f64; 2]],
  same: bool,
  r_max: f64,
  bins: usize,
) -> Rdf {
  let half = 0.5 * torus.size[0].min(torus.size[1]);
  assert!(
    r_max > 0.0 && r_max < half,
    "r_max {r_max} poza (0, {half})"
  );
  assert!(bins > 0, "brak koszyków");
  assert!(
    !same || a.len() == b.len(),
    "same: zbiory {} i {} punktów",
    a.len(),
    b.len()
  );
  let dr = r_max / bins as f64;
  let grid = Grid::new(torus, b, r_max / CELLS_PER_RADIUS);

  // Histogram na blok punktów, nie na punkt.
  let block = a.len().div_ceil(threads() * 16).max(1);
  let partial = par_map(a.len().div_ceil(block), |c| {
    let first = c * block;
    let mut count = vec![0u64; bins];
    for (i, &p) in a.iter().enumerate().skip(first).take(block) {
      grid.for_each_within(p, r_max, |j, _, d2| {
        let bin = (d2.sqrt() / dr) as usize;
        if bin < bins && !(same && i == j) {
          count[bin] += 1;
        }
      });
    }
    count
  });

  let others = b.len().saturating_sub(usize::from(same));
  let density = others as f64 / torus.area();
  // Przy `same` każda para liczy się dwa razy, więc niezależnych zdarzeń jest o połowę mniej.
  let repeats = if same { 2.0 } else { 1.0 };
  let mut out = Rdf::default();
  for i in 0..bins {
    let (r0, r1) = (i as f64 * dr, (i + 1) as f64 * dr);
    let expected = a.len() as f64 * density * PI * (r1 * r1 - r0 * r0);
    let count: u64 = partial.iter().map(|h| h[i]).sum();
    out.r.push(0.5 * (r0 + r1));
    if expected > 0.0 {
      out.g.push(count as f64 / expected);
      out.noise.push((repeats / expected).sqrt());
    } else {
      out.g.push(0.0);
      out.noise.push(f64::INFINITY);
    }
  }
  out
}

fn noise_at(rdf: &Rdf, i: usize) -> f64 {
  rdf.noise.get(i).copied().unwrap_or(0.0)
}

/// Próg zmiany g w koszyku `i` przy wartości `g` odróżnialnej od szumu (wariancja Poissona rośnie
/// z liczbą par).
fn turn_noise(rdf: &Rdf, i: usize, g: f64) -> f64 {
  TURN_SIGMAS * noise_at(rdf, i) * g.max(1.0).sqrt()
}

/// Koszyk pierwszego piku (zob. `first_peak`).
fn peak_bin(rdf: &Rdf) -> Option<usize> {
  let g = &rdf.g;
  let start = (0..g.len()).find(|&i| {
    let z = PEAK_SIGMAS * noise_at(rdf, i);
    // Człon z `z²` chroni rzadkie koszyki, gdzie jedna para daje wielkie g.
    g[i] - 1.0 > PEAK_EXCESS.max(z * (1.0 + z / 3.0))
  })?;
  let mut top = start;
  for i in start + 1..g.len() {
    if g[i] > g[top] {
      top = i;
      continue;
    }
    let excess = g[top] - 1.0;
    let drop = (PEAK_DROP * excess).max(turn_noise(rdf, top, g[top]).min(0.5 * excess));
    if g[top] - g[i] > drop {
      return Some(top);
    }
  }
  None
}

/// Pierwszy pik g(r): jego `r`; `None`, gdy nie ma wyraźnego maksimum powyżej 1.
///
/// Wyraźne: g wystaje ponad 1 o co najmniej 0,2 i ponad szum koszyka, a za maksimum spada o co
/// najmniej ćwierć tej nadwyżki (maksimum, za którym g nie spadło przed `r_max`, się nie liczy).
/// Maksimum w pierwszym koszyku (g malejące od zera, np. cząstki wewnątrz jąder) jest pikiem.
/// Dokładność: bok koszyka.
pub fn first_peak(rdf: &Rdf) -> Option<f64> {
  peak_bin(rdf).map(|i| rdf.r[i])
}

/// Pierwsze minimum za pierwszym pikiem (naturalny promień sąsiedztwa).
///
/// Minimum jest potwierdzone, gdy g rośnie za nim o co najmniej 0,2 i ponad szum; `None`, gdy nie
/// ma piku albo g już nie rośnie przed `r_max`. Płaskie dno (np. puste koszyki między powłokami
/// siatki) daje środek dna.
pub fn first_minimum(rdf: &Rdf) -> Option<f64> {
  let top = peak_bin(rdf)?;
  let g = &rdf.g;
  let mut low = top;
  for i in top + 1..g.len() {
    if g[i] < g[low] {
      low = i;
      continue;
    }
    if g[i] - g[low] > MIN_RISE.max(turn_noise(rdf, i, g[i])) {
      let floor = |&j: &usize| g[j] <= g[low] + FLOOR_TOLERANCE;
      let first = (top + 1..i).find(floor)?;
      let last = (top + 1..i).rfind(floor)?;
      return Some(0.5 * (rdf.r[first] + rdf.r[last]));
    }
  }
  None
}

/// Pik S(k).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Peak {
  /// Wektor falowy (1/j). Z pary `±k` ten z `k_x > 0` albo `k_x = 0` i `k_y > 0`.
  pub k: [f64; 2],
  pub s: f64,
}

/// Czynnik struktury S(k) = |Σ e^{−ik·r}|² / N, z FFT rastra gęstości. Wektory k zgodne
/// z okresowością torusa: `k = 2π·(m_x/L_x, m_y/L_y)`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StructureFactor {
  /// Średnia po pierścieniach |k|: środki koszyków o szerokości `2π / krótszy bok świata`
  /// (grubszy z dwóch odstępów modów). Tylko koszyki z co najmniej jednym modem.
  pub k: Vec<f64>,
  /// S w koszykach.
  pub s: Vec<f64>,
  /// Najsilniejsze lokalne maksima w płaszczyźnie k (bez k = 0), malejąco; para `±k` raz.
  pub peaks: Vec<Peak>,
}

/// Najmniejsza liczba nie mniejsza niż `n` o czynnikach 2, 3 i 5 (szybkie FFT).
fn fft_size(n: usize) -> usize {
  (n.max(1)..)
    .find(|&n| {
      let mut rest = n;
      for p in [2, 3, 5] {
        while rest % p == 0 {
          rest /= p;
        }
      }
      rest == 1
    })
    .expect("zakres bez końca")
}

/// Wagi kubicznej B-sklejanej dla węzłów `i−1 ..= i+2`, gdy punkt leży w `i + f`, `f ∈ [0, 1)`.
fn spline(f: f64) -> [f64; 4] {
  let (f2, f3) = (f * f, f * f * f);
  let g = 1.0 - f;
  [
    g * g * g / 6.0,
    (3.0 * f3 - 6.0 * f2 + 4.0) / 6.0,
    (-3.0 * f3 + 3.0 * f2 + 3.0 * f + 1.0) / 6.0,
    f3 / 6.0,
  ]
}

/// Raster gęstości `dims` (wierszami, okresowy): każdy punkt rozłożony na 4×4 węzły.
fn raster(torus: Torus, points: &[[f64; 2]], dims: [usize; 2]) -> Vec<Complex<f64>> {
  let mut cells = vec![Complex::new(0.0, 0.0); dims[0] * dims[1]];
  for &p in points {
    let p = torus.wrap(p);
    let [(xs, wx), (ys, wy)] = std::array::from_fn(|k| {
      let u = (p[k] / torus.size[k] + 0.5) * dims[k] as f64;
      let i = u.floor();
      let n = dims[k] as i64;
      let nodes: [usize; 4] = std::array::from_fn(|o| (i as i64 + o as i64 - 1).rem_euclid(n) as _);
      (nodes, spline(u - i))
    });
    for (y, wy) in ys.into_iter().zip(wy) {
      for (x, wx) in xs.into_iter().zip(wx) {
        cells[y * dims[0] + x].re += wx * wy;
      }
    }
  }
  cells
}

/// Transformata okna przypisania na jednej osi dla modu `m` rastra o `n` komórkach:
/// `sinc(π·m/n)^4`.
fn window(m: i64, n: usize) -> f64 {
  if m == 0 {
    return 1.0;
  }
  let x = PI * m as f64 / n as f64;
  (x.sin() / x).powi(SPLINE_ORDER)
}

/// FFT wszystkich wierszy rastra, wiersze podzielone między wątki.
fn fft_rows(cells: &mut [Complex<f64>], fft: &dyn Fft<f64>) {
  let width = fft.len();
  let block = (cells.len() / width).div_ceil(threads()) * width;
  std::thread::scope(|scope| {
    for rows in cells.chunks_mut(block) {
      scope.spawn(move || fft.process(rows));
    }
  });
}

/// `cell`: bok komórki rastra; `k_max`: największe |k|; `peaks`: ile maksimów zwrócić.
///
/// `cell` to górne ograniczenie: liczba komórek na osi jest zaokrąglana w górę do wygodnej dla FFT.
/// `k_max · cell ≤ π` (granica Nyquista). Błąd rastra rośnie z `k · cell`: przy `k · cell ≤ π/2`
/// amplituda ma błąd względny rzędu 1% lub mniejszy, przy samej granicy Nyquista wynik jest już tylko
/// orientacyjny. Dla pustego zbioru wynik jest pusty.
///
/// Korekcja okna: punkt jest rozkładany na raster kubiczną B-sklejaną (4×4 węzły), więc FFT rastra
/// to (w przybliżeniu, bez aliasów) suma `Σ e^{−ik·r}` pomnożona przez transformatę tej sklejanej,
/// `W(k) = Π_oś sinc(k·h/2)^4` (`h` to bok komórki na osi). Stąd `S(k) = |FFT(k)|² / (N · W(k)²)`.
/// Wysoki rząd sklejanej tłumi aliasy (obrazy `k + 2π·n/h`).
pub fn structure_factor(
  torus: Torus,
  points: &[[f64; 2]],
  cell: f64,
  k_max: f64,
  peaks: usize,
) -> StructureFactor {
  assert!(cell > 0.0 && k_max > 0.0, "cell {cell}, k_max {k_max}");
  assert!(
    k_max * cell <= PI,
    "k_max {k_max} powyżej granicy Nyquista rastra {cell}"
  );
  if points.is_empty() {
    return StructureFactor::default();
  }
  let dims: [usize; 2] = std::array::from_fn(|k| fft_size((torus.size[k] / cell).ceil() as usize));
  let step: [f64; 2] = std::array::from_fn(|k| TAU / torus.size[k]);
  // Liczone mody |m| ≤ reach: o jeden dalej niż `k_max` (sąsiedzi maksimów), poniżej Nyquista.
  let reach: [i64; 2] =
    std::array::from_fn(|k| ((k_max / step[k]) as usize + 1).min((dims[k] - 1) / 2) as i64);

  let mut planner = FftPlanner::<f64>::new();
  let along_x = planner.plan_fft_forward(dims[0]);
  let along_y = planner.plan_fft_forward(dims[1]);
  let mut cells = raster(torus, points, dims);
  fft_rows(&mut cells, along_x.as_ref());
  // Raster jest rzeczywisty, więc S(−k) = S(k): wystarczą kolumny `m_x ≥ 0` w zasięgu.
  let n = points.len() as f64;
  let columns: Vec<Vec<f64>> = par_map(reach[0] as usize + 1, |mx| {
    let mut column: Vec<_> = cells.chunks_exact(dims[0]).map(|row| row[mx]).collect();
    along_y.process(&mut column);
    let wx = window(mx as i64, dims[0]);
    (-reach[1]..=reach[1])
      .map(|my| {
        let w = wx * window(my, dims[1]);
        column[my.rem_euclid(dims[1] as i64) as usize].norm_sqr() / (n * w * w)
      })
      .collect()
  });

  // Reprezentant pary ±m.
  let half = |m: [i64; 2]| {
    if m[0] < 0 || (m[0] == 0 && m[1] < 0) {
      [-m[0], -m[1]]
    } else {
      m
    }
  };
  let value = |m: [i64; 2]| {
    (m[0] <= reach[0] && m[1].abs() <= reach[1])
      .then(|| columns[m[0] as usize][(m[1] + reach[1]) as usize])
  };

  let width = step[0].max(step[1]);
  // (suma S, liczba modów) w koszyku |k|.
  let mut rings = vec![(0.0, 0u64); (k_max / width) as usize + 1];
  let mut found = Vec::new();
  for mx in 0..=reach[0] {
    for my in -reach[1]..=reach[1] {
      if mx == 0 && my <= 0 {
        continue;
      }
      let k = [mx as f64 * step[0], my as f64 * step[1]];
      let length = k[0].hypot(k[1]);
      // Zapas na zaokrąglenia dla modów dokładnie na `k_max`.
      if length > k_max * (1.0 + 1e-12) {
        continue;
      }
      let s = columns[mx as usize][(my + reach[1]) as usize];
      let ring = ((length / width) as usize).min(rings.len() - 1);
      rings[ring].0 += s;
      rings[ring].1 += 1;
      // Maksimum wśród ośmiu sąsiadów (bez k = 0); z równych wygrywa najmniejszy reprezentant.
      let is_peak = (-1..=1).all(|dx| {
        (-1..=1).all(|dy| {
          let other = half([mx + dx, my + dy]);
          other == [0, 0] || value(other).is_none_or(|v| v < s || (v == s && other >= [mx, my]))
        })
      });
      if is_peak {
        found.push(Peak { k, s });
      }
    }
  }
  found.sort_by(|a, b| b.s.total_cmp(&a.s));
  found.truncate(peaks);

  let mut out = StructureFactor {
    peaks: found,
    ..StructureFactor::default()
  };
  for (i, (sum, count)) in rings.into_iter().enumerate() {
    if count > 0 {
      out.k.push((i as f64 + 0.5) * width);
      out.s.push(sum / count as f64);
    }
  }
  out
}

#[cfg(test)]
mod tests;
