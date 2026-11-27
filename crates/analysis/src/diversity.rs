//! Skłonność do tworzenia struktur i różnorodność (plan, 3.11 i etap 3, punkty 3 i 4): hash
//! Weisfeilera–Lehmana, liczby Hilla, Vendi score, asortatywność gatunków i miary skłonności.

use rand::prelude::*;

use crate::pipeline::{Analysis, StructureKind};
use crate::tracking::match_members;
use crate::types::{CoreClass, Edge};

/// Próg Jaccarda uznający strukturę z sąsiednich migawek za tę samą (plan, sekcja 7).
pub const JACCARD_MIN: f64 = 0.5;
/// Ile razy tasujemy gatunki w obrębie struktur przy z-score asortatywności.
pub const SHUFFLES: usize = 200;
/// Najwięcej wierszy brane do Vendi; więcej jest równomiernie przerzedzane (Jacobi to O(n³)).
pub const VENDI_MAX_ROWS: usize = 400;
/// Szerokość jądra RBF Vendi w odchyleniach standardowych cech.
pub const VENDI_BANDWIDTH: f64 = 1.0;

// ---------------------------------------------------------------------------------------------
// Hash Weisfeilera–Lehmana
// ---------------------------------------------------------------------------------------------

/// Mieszanie 64-bitowe (finalizator splitmix64); własne, więc wynik nie zależy od wersji std.
fn mix(h: u64, x: u64) -> u64 {
  let mut z = (h ^ x.wrapping_mul(0x9e37_79b9_7f4a_7c15)).wrapping_add(0x9e37_79b9_7f4a_7c15);
  z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
  z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
  z ^ (z >> 31)
}

/// Hash Weisfeilera–Lehmana grafu: `labels[i]` to etykieta startowa wierzchołka, `adjacency[i]`
/// jego sąsiedzi. W każdej z `iterations` rund etykieta zastępowana jest skrótem własnej etykiety
/// i posortowanych etykiet sąsiadów; wynik to skrót posortowanego zbioru końcowych etykiet. Nie
/// zależy od numeracji wierzchołków.
pub fn wl_hash(labels: &[u64], adjacency: &[Vec<u32>], iterations: usize) -> u64 {
  assert_eq!(labels.len(), adjacency.len());
  let mut cur = labels.to_vec();
  let mut scratch: Vec<u64> = Vec::new();
  for _ in 0..iterations {
    let next: Vec<u64> = (0..cur.len())
      .map(|i| {
        scratch.clear();
        scratch.extend(adjacency[i].iter().map(|&j| cur[j as usize]));
        scratch.sort_unstable();
        scratch.iter().fold(mix(0x57, cur[i]), |h, &x| mix(h, x))
      })
      .collect();
    cur = next;
  }
  cur.sort_unstable();
  cur
    .iter()
    .fold(mix(0x3d, cur.len() as u64), |h, &x| mix(h, x))
}

// ---------------------------------------------------------------------------------------------
// Liczby Hilla i Vendi
// ---------------------------------------------------------------------------------------------

/// Liczby Hilla rzędów 0 i 1: bogactwo (liczba niezerowych typów) i `exp(H)`, efektywna liczba
/// typów (H to entropia Shannona w nitach). Puste wejście daje `(0, 0.0)`.
pub fn hill_numbers(counts: &[u64]) -> (usize, f64) {
  let total: u64 = counts.iter().sum();
  if total == 0 {
    return (0, 0.0);
  }
  let total = total as f64;
  let mut entropy = 0.0;
  let mut richness = 0;
  for &c in counts.iter().filter(|&&c| c > 0) {
    let p = c as f64 / total;
    entropy -= p * p.ln();
    richness += 1;
  }
  (richness, entropy.exp())
}

/// Wartości własne macierzy symetrycznej `n×n` (wiersz po wierszu) metodą cyklicznego Jacobiego.
/// Zwraca je w dowolnej kolejności. Koszt O(n³) na przemiatanie, zwykle 6–10 przemiatań.
pub fn jacobi_eigenvalues(matrix: &[f64], n: usize) -> Vec<f64> {
  assert_eq!(matrix.len(), n * n);
  let mut a = matrix.to_vec();
  let norm: f64 = a.iter().map(|x| x * x).sum::<f64>().sqrt();
  for _sweep in 0..60 {
    let mut off = 0.0;
    for p in 0..n {
      for q in p + 1..n {
        off += a[p * n + q] * a[p * n + q];
      }
    }
    if off.sqrt() <= 1e-14 * norm {
      break;
    }
    for p in 0..n {
      for q in p + 1..n {
        let apq = a[p * n + q];
        if apq.abs() < 1e-300 {
          continue;
        }
        let theta = (a[q * n + q] - a[p * n + p]) / (2.0 * apq);
        let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
        let c = 1.0 / (t * t + 1.0).sqrt();
        let s = t * c;
        // Obrót A ← Jᵀ A J w płaszczyźnie (p, q): najpierw kolumny, potem wiersze.
        for k in 0..n {
          let (akp, akq) = (a[k * n + p], a[k * n + q]);
          a[k * n + p] = c * akp - s * akq;
          a[k * n + q] = s * akp + c * akq;
        }
        for k in 0..n {
          let (apk, aqk) = (a[p * n + k], a[q * n + k]);
          a[p * n + k] = c * apk - s * aqk;
          a[q * n + k] = s * apk + c * aqk;
        }
      }
    }
  }
  (0..n).map(|i| a[i * n + i]).collect()
}

/// Vendi score z szerokością jądra `VENDI_BANDWIDTH`; patrz `vendi_with`.
pub fn vendi(features: &[Vec<f64>]) -> f64 {
  vendi_with(features, VENDI_BANDWIDTH)
}

/// Vendi score: efektywna liczba wyraźnie różnych wierszy `features` (obiekty × cechy).
///
/// Kolumny standaryzowane (z-score; kolumna stała staje się zerem), jądro podobieństwa to RBF
/// `exp(−|x−y|²/(2σ²))` z `σ = bandwidth` w odchyleniach standardowych (kosinusowe odpada:
/// identyczne wiersze po standaryzacji to wektory zerowe, a ortogonalność nie daje wtedy
/// podobieństwa 0). Wynik to `exp(−Σλ ln λ)` dla wartości własnych `λ` macierzy `K/n` (suma = 1).
/// Dla `n` identycznych wierszy 1, dla `n` wzajemnie odległych `n`. Wiersze powyżej
/// `VENDI_MAX_ROWS` są równomiernie przerzedzane. Puste wejście daje 0.
pub fn vendi_with(features: &[Vec<f64>], bandwidth: f64) -> f64 {
  let total = features.len();
  if total == 0 {
    return 0.0;
  }
  let stride = total.div_ceil(VENDI_MAX_ROWS);
  let rows: Vec<&Vec<f64>> = features.iter().step_by(stride).collect();
  let n = rows.len();
  let dims = rows[0].len();
  assert!(rows.iter().all(|r| r.len() == dims), "różna liczba cech");
  let mut z = vec![vec![0.0; dims]; n];
  for k in 0..dims {
    let mean = rows.iter().map(|r| r[k]).sum::<f64>() / n as f64;
    let var = rows.iter().map(|r| (r[k] - mean).powi(2)).sum::<f64>() / n as f64;
    let sd = var.sqrt();
    // Kolumna praktycznie stała (z dokładnością do zaokrągleń) nic nie wnosi.
    if sd > 1e-12 * mean.abs().max(1.0) {
      for (i, r) in rows.iter().enumerate() {
        z[i][k] = (r[k] - mean) / sd;
      }
    }
  }
  let mut kernel = vec![0.0; n * n];
  for i in 0..n {
    kernel[i * n + i] = 1.0 / n as f64;
    for j in i + 1..n {
      let d2: f64 = z[i].iter().zip(&z[j]).map(|(a, b)| (a - b) * (a - b)).sum();
      let k = (-d2 / (2.0 * bandwidth * bandwidth)).exp() / n as f64;
      kernel[i * n + j] = k;
      kernel[j * n + i] = k;
    }
  }
  let mut entropy = 0.0;
  for l in jacobi_eigenvalues(&kernel, n) {
    if l > 1e-12 {
      entropy -= l * l.ln();
    }
  }
  entropy.exp()
}

/// Liczby Hilla po morfotypach: `hashes` to hashe WL struktur (np. tylko trwałych).
pub fn morphotype_hill(hashes: &[u64]) -> (usize, f64) {
  let mut sorted = hashes.to_vec();
  sorted.sort_unstable();
  let mut counts: Vec<u64> = Vec::new();
  let mut prev = None;
  for h in sorted {
    if prev == Some(h) {
      if let Some(last) = counts.last_mut() {
        *last += 1;
      }
    } else {
      counts.push(1);
      prev = Some(h);
    }
  }
  hill_numbers(&counts)
}

// ---------------------------------------------------------------------------------------------
// Skłonność do tworzenia struktur
// ---------------------------------------------------------------------------------------------

/// Asortatywność gatunków po krawędziach RNG wewnątrz struktur.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Assortativity {
  /// Współczynnik Newmana dla dyskretnej cechy: +1 łączą się te same gatunki, −1 różne.
  pub r: f64,
  /// z-score względem losowego przetasowania gatunków jąder w obrębie każdej struktury.
  pub z: f64,
  /// Liczba krawędzi.
  pub edges: usize,
}

/// Skłonność do tworzenia struktur w oknie analiz.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Propensity {
  /// Struktur branych pod uwagę: trwałych (patrz `propensity`) i o liczności co najmniej `s_min`.
  pub structures: usize,
  /// φ_bound: udział cząstek w tych strukturach (wszystkie rodzaje).
  pub phi_bound: f64,
  /// φ_bound tylko dla obiektów (bez faz).
  pub phi_objects: f64,
  /// ⟨s⟩_w = Σs² / Σs po tych strukturach (liczności w cząstkach); 0 bez struktur.
  pub mean_size_weighted: f64,
  /// s_max / N.
  pub s_max_fraction: f64,
  /// Udział obiektów (wśród branych pod uwagę), w których jądra mają co najmniej dwa różne
  /// gatunki dominujące; 0 bez obiektów.
  pub multispecies_fraction: f64,
  /// `None`, gdy brak krawędzi albo wszystkie jądra jednego gatunku.
  pub assortativity: Option<Assortativity>,
}

/// Które struktury ostatniej analizy są trwałe: dają się prześledzić (Jaccard po id cząstek,
/// `JACCARD_MIN`) przez wszystkie wcześniejsze analizy okna. Jedna analiza: wszystkie.
pub fn persistent(analyses: &[&Analysis]) -> Vec<bool> {
  let Some(first) = analyses.first() else {
    return Vec::new();
  };
  let ids = |a: &Analysis| -> Vec<Vec<u32>> {
    a.structures
      .iter()
      .map(|s| {
        let mut v: Vec<u32> = s
          .cores
          .iter()
          .flat_map(|&c| a.cores.cores[c as usize].members.iter().copied())
          .collect();
        v.sort_unstable();
        v
      })
      .collect()
  };
  let mut alive = vec![true; first.structures.len()];
  let mut prev_ids = ids(first);
  for a in &analyses[1..] {
    let next_ids = ids(a);
    let p: Vec<&[u32]> = prev_ids.iter().map(Vec::as_slice).collect();
    let n: Vec<&[u32]> = next_ids.iter().map(Vec::as_slice).collect();
    let tracking = match_members(&p, &n, JACCARD_MIN);
    alive = tracking
      .backward
      .iter()
      .map(|b| b.is_some_and(|p| alive[p as usize]))
      .collect();
    prev_ids = next_ids;
  }
  alive
}

/// Struktura, do której należy jądro (z klas jąder), albo `None`.
fn structure_of(class: CoreClass) -> Option<usize> {
  match class {
    CoreClass::Object(s) | CoreClass::Grain(s) | CoreClass::Phase(s) => Some(s as usize),
    CoreClass::Isolated | CoreClass::Boundary => None,
  }
}

/// Skłonność liczona na ostatniej z `analyses` (kolejne migawki okna, najstarsza pierwsza),
/// `snapshot_len` to liczba cząstek N. Brane są struktury trwałe w sensie `persistent` o liczności
/// (cząstek) co najmniej `s_min`. `seed` ustala tasowania w asortatywności.
pub fn propensity(
  analyses: &[&Analysis],
  snapshot_len: usize,
  s_min: usize,
  seed: u64,
) -> Propensity {
  let Some(last) = analyses.last() else {
    return Propensity::default();
  };
  let alive = persistent(analyses);
  let selected: Vec<bool> = last
    .structures
    .iter()
    .zip(&alive)
    .map(|(s, &a)| a && s.particles as usize >= s_min)
    .collect();
  let n = snapshot_len.max(1) as f64;
  let (mut sum, mut sum2, mut s_max, mut count) = (0.0, 0.0, 0.0f64, 0);
  let (mut in_objects, mut objects, mut multi) = (0.0, 0u32, 0u32);
  for (s, _) in last.structures.iter().zip(&selected).filter(|(_, k)| **k) {
    let size = f64::from(s.particles);
    count += 1;
    sum += size;
    sum2 += size * size;
    s_max = s_max.max(size);
    if s.kind == StructureKind::Object {
      objects += 1;
      in_objects += size;
      let mut seen = std::collections::BTreeSet::new();
      for &c in &s.cores {
        seen.insert(last.cores.cores[c as usize].dominant_species());
      }
      if seen.len() >= 2 {
        multi += 1;
      }
    }
  }
  Propensity {
    structures: count,
    phi_bound: sum / n,
    phi_objects: in_objects / n,
    mean_size_weighted: if sum > 0.0 { sum2 / sum } else { 0.0 },
    s_max_fraction: s_max / n,
    multispecies_fraction: if objects > 0 {
      f64::from(multi) / f64::from(objects)
    } else {
      0.0
    },
    assortativity: assortativity(last, &selected, seed, SHUFFLES),
  }
}

/// Współczynnik Newmana dla gatunków końców krawędzi (każda krawędź liczona w obu kierunkach).
fn newman_r(edges: &[(u32, u32)], species: &[u32], types: usize) -> Option<f64> {
  let mut e = vec![0.0; types * types];
  for &(a, b) in edges {
    let (x, y) = (species[a as usize] as usize, species[b as usize] as usize);
    e[x * types + y] += 1.0;
    e[y * types + x] += 1.0;
  }
  let total = 2.0 * edges.len() as f64;
  if total == 0.0 {
    return None;
  }
  let trace: f64 = (0..types).map(|i| e[i * types + i]).sum::<f64>() / total;
  let sq: f64 = (0..types)
    .map(|i| {
      let a = (0..types).map(|j| e[i * types + j]).sum::<f64>() / total;
      a * a
    })
    .sum();
  (1.0 - sq > 1e-12).then(|| (trace - sq) / (1.0 - sq))
}

/// Asortatywność gatunków dominujących jąder po krawędziach RNG, które łączą jądra jednej
/// struktury z `selected` (maska po indeksach `analysis.structures`). z-score względem `shuffles`
/// losowych przetasowań gatunków jąder w obrębie każdej struktury (`seed` ustala losowanie);
/// odchylenie zerowe daje z = 0. `None` bez krawędzi albo przy jednym gatunku.
pub fn assortativity(
  analysis: &Analysis,
  selected: &[bool],
  seed: u64,
  shuffles: usize,
) -> Option<Assortativity> {
  let cores = &analysis.cores.cores;
  let of = |c: u32| structure_of(analysis.classes[c as usize]).filter(|&s| selected[s]);
  let edges: Vec<(u32, u32)> = analysis
    .graphs
    .rng
    .iter()
    .filter(|e: &&Edge| {
      let (a, b) = (of(e.a), of(e.b));
      a.is_some() && a == b
    })
    .map(|e| (e.a, e.b))
    .collect();
  let types = cores.first().map_or(0, |c| c.composition.len());
  let mut species: Vec<u32> = cores.iter().map(|c| c.dominant_species()).collect();
  let r = newman_r(&edges, &species, types)?;
  // Jądra do tasowania: grupy po strukturach.
  let mut groups: Vec<Vec<u32>> = vec![Vec::new(); analysis.structures.len()];
  for c in 0..cores.len() as u32 {
    if let Some(s) = of(c) {
      groups[s].push(c);
    }
  }
  groups.retain(|g| g.len() >= 2);
  let mut rng = StdRng::seed_from_u64(seed);
  let mut samples = Vec::with_capacity(shuffles);
  for _ in 0..shuffles {
    for g in &groups {
      let mut values: Vec<u32> = g.iter().map(|&c| species[c as usize]).collect();
      values.shuffle(&mut rng);
      for (&c, v) in g.iter().zip(values) {
        species[c as usize] = v;
      }
    }
    if let Some(x) = newman_r(&edges, &species, types) {
      samples.push(x);
    }
  }
  let m = samples.len().max(1) as f64;
  let mean = samples.iter().sum::<f64>() / m;
  let sd = (samples.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / m).sqrt();
  Some(Assortativity {
    r,
    z: if sd > 1e-12 { (r - mean) / sd } else { 0.0 },
    edges: edges.len(),
  })
}

#[cfg(test)]
mod tests;
