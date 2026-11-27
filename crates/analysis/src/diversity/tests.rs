use super::*;
use crate::params::Params;
use crate::pipeline::analyze;
use crate::snapshot::Snapshot;
use crate::synth::{self, STEP, Scene};

fn run(scene: &Scene) -> (Snapshot, Analysis) {
  let params = Params::default();
  let snapshot = scene.snapshot(STEP, &params);
  let analysis = analyze(&snapshot, &scene.history(STEP, &params), &params);
  (snapshot, analysis)
}

#[test]
fn hill_numbers_of_the_plan_example() {
  let mut counts = vec![90u64];
  counts.extend([1; 10]);
  let (richness, effective) = hill_numbers(&counts);
  assert_eq!(richness, 11);
  assert!((effective - 1.7).abs() < 0.1, "{effective}");
  let (r, e) = hill_numbers(&[5, 5, 5, 5, 0]);
  assert_eq!(r, 4);
  assert!((e - 4.0).abs() < 1e-9);
  assert_eq!(hill_numbers(&[]), (0, 0.0));
  assert_eq!(hill_numbers(&[7]), (1, 1.0));
}

#[test]
fn morphotype_hill_counts_equal_hashes() {
  let (r, e) = morphotype_hill(&[3, 1, 3, 2, 3, 3]);
  assert_eq!(r, 3);
  assert!(e > 1.0 && e < 3.0);
}

#[test]
fn jacobi_matches_known_eigenvalues() {
  let mut l = jacobi_eigenvalues(&[2.0, 1.0, 1.0, 2.0], 2);
  l.sort_by(f64::total_cmp);
  assert!((l[0] - 1.0).abs() < 1e-12 && (l[1] - 3.0).abs() < 1e-12);

  // Macierz symetryczna 6×6: ślad i norma Frobeniusa są niezmiennikami.
  let n = 6;
  let mut m = vec![0.0; n * n];
  let mut x = 0.37f64;
  for i in 0..n {
    for j in i..n {
      x = (x * 7.31 + 0.11).fract();
      m[i * n + j] = x - 0.5;
      m[j * n + i] = x - 0.5;
    }
  }
  let l = jacobi_eigenvalues(&m, n);
  let trace: f64 = (0..n).map(|i| m[i * n + i]).sum();
  let frob: f64 = m.iter().map(|v| v * v).sum();
  assert!((l.iter().sum::<f64>() - trace).abs() < 1e-12);
  assert!((l.iter().map(|v| v * v).sum::<f64>() - frob).abs() < 1e-12);
  // Diagonalna: wartości własne to przekątna.
  let mut d = jacobi_eigenvalues(&[3.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 2.0], 3);
  d.sort_by(f64::total_cmp);
  assert_eq!(d, [-1.0, 2.0, 3.0]);
}

#[test]
fn vendi_identical_rows_give_one() {
  let rows = vec![vec![1.0, 2.0, 3.0]; 10];
  assert!((vendi(&rows) - 1.0).abs() < 1e-9);
  assert_eq!(vendi(&[]), 0.0);
}

#[test]
fn vendi_distant_rows_give_n() {
  // Wzajemnie ortogonalne (jedynki na przekątnej).
  let n = 10;
  let rows: Vec<Vec<f64>> = (0..n)
    .map(|i| (0..n).map(|j| f64::from(i == j)).collect())
    .collect();
  let v = vendi(&rows);
  assert!((v - n as f64).abs() < 1e-3, "{v}");

  // Odległe punkty w kilku wymiarach.
  let mut x = 0.5f64;
  let rows: Vec<Vec<f64>> = (0..12)
    .map(|_| {
      (0..8)
        .map(|_| {
          x = (x * 9.17 + 0.31).fract();
          x * 100.0
        })
        .collect()
    })
    .collect();
  let v = vendi(&rows);
  assert!(v > 11.0 && v <= 12.0 + 1e-9, "{v}");
}

#[test]
fn vendi_two_clusters_is_between_one_and_two() {
  let mut rows = vec![vec![0.0, 0.0]; 5];
  rows.extend(vec![vec![1.0, 1.0]; 5]);
  let v = vendi(&rows);
  assert!(v > 1.5 && v < 2.0, "{v}");
  // Nieczuły na przesunięcie i skalę kolumn (standaryzacja).
  let scaled: Vec<Vec<f64>> = rows
    .iter()
    .map(|r| vec![r[0] * 50.0 + 3.0, r[1] * 0.01])
    .collect();
  assert!((vendi(&scaled) - v).abs() < 1e-9);
}

#[test]
fn wl_hash_ignores_numbering_but_sees_shape() {
  let path = |order: [u32; 4]| -> Vec<Vec<u32>> {
    let mut adj = vec![Vec::new(); 4];
    for w in order.windows(2) {
      adj[w[0] as usize].push(w[1]);
      adj[w[1] as usize].push(w[0]);
    }
    adj
  };
  let labels = [0, 1, 0, 1];
  let a = wl_hash(&labels, &path([0, 1, 2, 3]), 3);
  // Ta sama ścieżka A-B-A-B z wierzchołkami podanymi od drugiego końca.
  let b = wl_hash(&[1, 0, 1, 0], &path([3, 2, 1, 0]), 3);
  assert_eq!(a, b);
  // Gwiazda o tych samych czterech etykietach to inny graf.
  let star = vec![vec![1, 2, 3], vec![0], vec![0], vec![0]];
  assert_ne!(a, wl_hash(&labels, &star, 3));
  // Inne etykiety, ten sam kształt.
  assert_ne!(a, wl_hash(&[0, 0, 0, 0], &path([0, 1, 2, 3]), 3));
}

#[test]
fn propensity_of_a_chain() {
  let scene = synth::chain();
  let (snapshot, a) = run(&scene);
  let p = propensity(&[&a], snapshot.len(), 20, 7);
  assert_eq!(p.structures, 1);
  let share = f64::from(a.structures[0].particles) / snapshot.len() as f64;
  assert!((p.phi_bound - share).abs() < 1e-12);
  assert!((p.phi_objects - share).abs() < 1e-12);
  assert!((p.s_max_fraction - share).abs() < 1e-12);
  assert!((p.mean_size_weighted - f64::from(a.structures[0].particles)).abs() < 1e-9);
  assert_eq!(p.multispecies_fraction, 1.0);
  // A-B-A-B: każda krawędź łączy różne gatunki.
  let r = p.assortativity.unwrap();
  assert_eq!(r.edges, 11);
  assert!(r.r < -0.9, "{r:?}");
  assert!(r.z < -2.0, "{r:?}");
  // Ziarno losowania ustala wynik.
  assert_eq!(p, propensity(&[&a], snapshot.len(), 20, 7));
  // Zbyt wysoki próg odrzuca wszystko.
  let none = propensity(&[&a], snapshot.len(), 100_000, 7);
  assert_eq!(none.structures, 0);
  assert_eq!(none.phi_bound, 0.0);
  assert!(none.assortativity.is_none());
}

#[test]
fn propensity_requires_persistence() {
  let (s1, chain) = run(&synth::chain());
  let (_, lattice) = run(&synth::triangular_lattice());
  let same = propensity(&[&chain, &chain], s1.len(), 20, 1);
  assert_eq!(same.structures, 1);
  // Struktury ostatniej analizy bez poprzedniczki w oknie nie są trwałe.
  let fresh = propensity(&[&lattice, &chain], s1.len(), 20, 1);
  assert_eq!(fresh.structures, 0);
  assert_eq!(persistent(&[&lattice, &chain]), [false]);
  assert_eq!(propensity(&[], 10, 1, 1), Propensity::default());
}

#[test]
fn assortativity_of_a_single_species_is_undefined() {
  let (_, flock) = run(&synth::flock());
  let selected = vec![true; flock.structures.len()];
  assert!(assortativity(&flock, &selected, 3, 50).is_none());
}
