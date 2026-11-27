//! Porządek lokalny: ψₙ, dopasowanie do wzorców, ziarna i granice (plan, 3.7).
//!
//! Kąty: θ krawędzi do sąsiada liczony przeciwnie do zegara od osi x; orientacja `arg ψₙ / n`
//! w `[0, 2π/n)`. Wzorzec to idealna gwiazda: `n` sąsiadów co 2π/n, pierwszy na kącie 0 przed
//! obrotem. Wektory do sąsiadów dzieli się przez ich średnią długość (nie rzutuje na okrąg
//! jednostkowy), więc RMSD wlicza też rozrzut odległości; jednostką RMSD jest średnia odległość
//! sąsiada.

use std::f64::consts::TAU;

use crate::par::par_map;
use crate::params::Params;
use crate::torus::Torus;
use crate::types::{Core, Edge, NONE};
use crate::union_find::{UnionFind, Winding};

/// Rzędy symetrii: łańcuch, plaster miodu, siatka kwadratowa, siatka trójkątna.
pub const ORDERS: [u32; 4] = [2, 3, 4, 6];

/// Wzorzec otoczenia dopasowany do sąsiadów jądra.
#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
  /// Symetria wzorca (z `ORDERS`).
  pub n: u32,
  /// Odchylenie po najlepszym obrocie, w jednostkach średniej odległości sąsiada.
  pub rmsd: f64,
  /// Obrót wzorca w `[0, 2π/n)`, radiany, przeciwnie do zegara od osi x.
  pub orientation: f64,
  /// Liczba sąsiadów każdego gatunku (dominującego w sąsiednim jądrze).
  pub neighbour_species: Vec<u32>,
}

/// Porządek otoczenia jądra.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CoreOrder {
  /// Liczba sąsiadów w grafie.
  pub neighbours: u32,
  /// ψₙ = (1/k)·Σ e^{inθ} dla `n` z `ORDERS`, jako `[re, im]`; zero bez sąsiadów.
  pub psi: [[f64; 2]; 4],
  /// Najlepszy wzorzec z RMSD do `params.pattern_rmsd_max`.
  pub pattern: Option<Pattern>,
}

impl CoreOrder {
  /// |ψₙ| i orientacja `arg ψₙ / n` w `[0, 2π/n)` dla `n` z `ORDERS`.
  pub fn psi_polar(&self, n: u32) -> (f64, f64) {
    let i = ORDERS
      .iter()
      .position(|&o| o == n)
      .unwrap_or_else(|| panic!("n = {n} spoza ORDERS"));
    let [re, im] = self.psi[i];
    let period = TAU / f64::from(n);
    (
      re.hypot(im),
      (im.atan2(re) / f64::from(n)).rem_euclid(period),
    )
  }
}

/// Wektory do sąsiadów (od jądra) w układzie CSR: `starts[i]..starts[i + 1]` w `vectors`/`ids`.
struct Neighbours {
  starts: Vec<usize>,
  vectors: Vec<[f64; 2]>,
  ids: Vec<u32>,
}

fn neighbours(cores: &[Core], edges: &[Edge], torus: Torus) -> Neighbours {
  let mut starts = vec![0usize; cores.len() + 1];
  for e in edges {
    starts[e.a as usize + 1] += 1;
    starts[e.b as usize + 1] += 1;
  }
  for i in 0..cores.len() {
    starts[i + 1] += starts[i];
  }
  let mut fill = starts.clone();
  let mut vectors = vec![[0.0; 2]; starts[cores.len()]];
  let mut ids = vec![0u32; vectors.len()];
  for e in edges {
    let (a, b) = (e.a as usize, e.b as usize);
    // Kierunek od `a` do `b` przez obraz krawędzi; od `b` do `a` jest przeciwny.
    let d = torus.delta_through(cores[a].center, cores[b].center, e.image);
    vectors[fill[a]] = d;
    ids[fill[a]] = e.b;
    fill[a] += 1;
    vectors[fill[b]] = [-d[0], -d[1]];
    ids[fill[b]] = e.a;
    fill[b] += 1;
  }
  Neighbours {
    starts,
    vectors,
    ids,
  }
}

/// Najlepsze dopasowanie `vectors` do gwiazdy z `n = vectors.len()` ramionami: (RMSD, obrót).
///
/// Sąsiedzi posortowani po kącie przyporządkowują się ramionom cyklicznie; sprawdzane jest każde
/// przesunięcie cykliczne, a dla niego obrót z Kabscha: `atan2(Σ q×p, Σ q·p)`, gdzie `q` to ramię,
/// `p` sąsiad podzielony przez średnią odległość. Odbicia nie trzeba sprawdzać (gwiazda jest
/// symetryczna, a sortowanie zachowuje zwrot kątów).
fn match_star(vectors: &[[f64; 2]]) -> Option<(f64, f64)> {
  let n = vectors.len();
  let mean = vectors.iter().map(|v| v[0].hypot(v[1])).sum::<f64>() / n as f64;
  if mean.partial_cmp(&1e-12) != Some(std::cmp::Ordering::Greater) {
    return None;
  }
  let mut p: Vec<(f64, [f64; 2])> = vectors
    .iter()
    .map(|v| (v[1].atan2(v[0]), [v[0] / mean, v[1] / mean]))
    .collect();
  p.sort_unstable_by(|x, y| x.0.total_cmp(&y.0));
  let norm2: f64 = p.iter().map(|(_, v)| v[0] * v[0] + v[1] * v[1]).sum();
  let arms: Vec<[f64; 2]> = (0..n)
    .map(|k| {
      let (s, c) = (TAU * k as f64 / n as f64).sin_cos();
      [c, s]
    })
    .collect();
  let mut best: Option<(f64, f64)> = None;
  for shift in 0..n {
    let (mut dot, mut cross) = (0.0, 0.0);
    for (j, (_, v)) in p.iter().enumerate() {
      let q = arms[(j + shift) % n];
      dot += q[0] * v[0] + q[1] * v[1];
      cross += q[0] * v[1] - q[1] * v[0];
    }
    let rmsd2 = (norm2 + n as f64 - 2.0 * dot.hypot(cross)) / n as f64;
    let rmsd = rmsd2.max(0.0).sqrt();
    if best.is_none_or(|(r, _)| rmsd < r) {
      best = Some((rmsd, cross.atan2(dot)));
    }
  }
  best
}

/// ψₙ i wzorce wszystkich jąder; sąsiedzi z krawędzi `edges` (graf Gabriela).
pub fn core_orders(
  cores: &[Core],
  edges: &[Edge],
  torus: Torus,
  params: &Params,
) -> Vec<CoreOrder> {
  let nb = neighbours(cores, edges, torus);
  par_map(cores.len(), |i| {
    let range = nb.starts[i]..nb.starts[i + 1];
    let vectors = &nb.vectors[range.clone()];
    let k = vectors.len();
    let mut order = CoreOrder {
      neighbours: k as u32,
      ..CoreOrder::default()
    };
    if k == 0 {
      return order;
    }
    for (slot, &n) in order.psi.iter_mut().zip(&ORDERS) {
      let (mut re, mut im) = (0.0, 0.0);
      for v in vectors {
        let (s, c) = (f64::from(n) * v[1].atan2(v[0])).sin_cos();
        re += c;
        im += s;
      }
      *slot = [re / k as f64, im / k as f64];
    }
    // Wzorzec ma tyle ramion co sąsiadów, więc kandydat jest co najwyżej jeden.
    if let Some(&n) = ORDERS.iter().find(|&&n| n as usize == k)
      && let Some((rmsd, angle)) = match_star(vectors)
      && rmsd <= params.pattern_rmsd_max
    {
      let mut species = vec![0u32; cores[i].composition.len()];
      for &j in &nb.ids[range] {
        let neighbour = &cores[j as usize];
        if neighbour.composition.is_empty() {
          continue;
        }
        if let Some(c) = species.get_mut(neighbour.dominant_species() as usize) {
          *c += 1;
        }
      }
      order.pattern = Some(Pattern {
        n,
        rmsd,
        orientation: angle.rem_euclid(TAU / f64::from(n)),
        neighbour_species: species,
      });
    }
    order
  })
}

/// Ziarno: spójny obszar siatki o jednym wzorcu i orientacji.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grain {
  /// Jądra rosnąco.
  pub cores: Vec<u32>,
  /// Symetria: 3, 4 albo 6 (łańcuchy, `n = 2`, nie tworzą ziaren).
  pub n: u32,
  /// Średnia orientacja w `[0, 2π/n)` (średnia kołowa z okresem 2π/n).
  pub orientation: f64,
  /// Stała sieci: mediana długości krawędzi wewnątrz ziarna.
  pub spacing: f64,
  pub winding: Winding,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GrainSet {
  /// `grain_of[jądro]`: indeks ziarna albo `NONE`.
  pub grain_of: Vec<u32>,
  /// Rosnąco po najmniejszym jądrze.
  pub grains: Vec<Grain>,
}

/// Symetria i orientacja jądra, jeśli nadaje się do ziarna: wzorzec `n ∈ {3, 4, 6}` i
/// `|ψₙ| ≥ params.psi_min`. Orientacja to orientacja wzorca (Kabsch).
fn grain_key(order: &CoreOrder, params: &Params) -> Option<(u32, f64)> {
  let p = order.pattern.as_ref()?;
  (p.n != 2 && order.psi_polar(p.n).0 >= params.psi_min).then_some((p.n, p.orientation))
}

/// Ziarna: krawędź łączy dwa jądra, gdy oba pasują do tego samego `n ∈ {3, 4, 6}` z
/// `|ψₙ| ≥ params.psi_min`, a orientacje różnią się (modulo `2π/n`) najwyżej o
/// `params.orientation_tolerance`; składowe od `params.grain_min_cores` jąder.
pub fn find_grains(
  edges: &[Edge],
  orders: &[CoreOrder],
  torus: Torus,
  params: &Params,
) -> GrainSet {
  let _ = torus;
  let keys: Vec<Option<(u32, f64)>> = orders.iter().map(|o| grain_key(o, params)).collect();
  let mut uf = UnionFind::new(orders.len());
  let mut accepted: Vec<&Edge> = Vec::new();
  for e in edges {
    let (Some((na, oa)), Some((nb, ob))) = (keys[e.a as usize], keys[e.b as usize]) else {
      continue;
    };
    if na != nb {
      continue;
    }
    let period = TAU / f64::from(na);
    let d = (oa - ob).rem_euclid(period);
    if d.min(period - d) <= params.orientation_tolerance {
      uf.union(e.a as usize, e.b as usize, e.image);
      accepted.push(e);
    }
  }
  // Długości przyjętych krawędzi każdej składowej (po korzeniu).
  let mut lengths: Vec<Vec<f64>> = vec![Vec::new(); orders.len()];
  for e in accepted {
    lengths[uf.find(e.a as usize).0].push(e.dist);
  }
  let mut set = GrainSet {
    grain_of: vec![NONE; orders.len()],
    grains: Vec::new(),
  };
  for comp in uf.components() {
    if comp.members.len() < params.grain_min_cores.max(1) {
      continue;
    }
    let Some((n, _)) = keys[comp.members[0] as usize] else {
      continue;
    };
    // Średnia kołowa kąta pomnożonego przez `n` (okres 2π/n staje się okresem 2π).
    let (mut s, mut c) = (0.0, 0.0);
    for &m in &comp.members {
      let (si, co) = (f64::from(n) * keys[m as usize].map_or(0.0, |k| k.1)).sin_cos();
      s += si;
      c += co;
    }
    let orientation = (s.atan2(c) / f64::from(n)).rem_euclid(TAU / f64::from(n));
    let root = uf.find(comp.members[0] as usize).0;
    let mut d = std::mem::take(&mut lengths[root]);
    d.sort_unstable_by(f64::total_cmp);
    let spacing = match d.len() {
      0 => 0.0,
      l if l % 2 == 1 => d[l / 2],
      l => 0.5 * (d[l / 2 - 1] + d[l / 2]),
    };
    let index = set.grains.len() as u32;
    for &m in &comp.members {
      set.grain_of[m as usize] = index;
    }
    set.grains.push(Grain {
      cores: comp.members,
      n,
      orientation,
      spacing,
      winding: comp.winding,
    });
  }
  set
}

/// Jądra spoza ziaren, które graniczą z jakimś ziarnem w grafie (rosnąco): granice ziaren, brzegi
/// siatki, defekty. Pipeline uznaje je za klasę `Boundary`.
pub fn boundary_cores(edges: &[Edge], grains: &GrainSet) -> Vec<u32> {
  let mut out: Vec<u32> = Vec::new();
  for e in edges {
    let (ga, gb) = (grains.grain_of[e.a as usize], grains.grain_of[e.b as usize]);
    if ga == NONE && gb != NONE {
      out.push(e.a);
    } else if gb == NONE && ga != NONE {
      out.push(e.b);
    }
  }
  out.sort_unstable();
  out.dedup();
  out
}

#[cfg(test)]
mod tests;
