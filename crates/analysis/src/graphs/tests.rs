use super::*;
use crate::synth;
use rand::prelude::*;
use std::collections::BTreeSet;

type Pairs = BTreeSet<(u32, u32)>;

fn pairs(edges: &[Edge]) -> Pairs {
  edges.iter().map(|e| (e.a, e.b)).collect()
}

fn degrees(edges: &[Edge], n: usize) -> Vec<u32> {
  let mut degree = vec![0; n];
  for e in edges {
    degree[e.a as usize] += 1;
    degree[e.b as usize] += 1;
  }
  degree
}

fn random_points(rng: &mut StdRng, torus: Torus, n: usize) -> Vec<[f64; 2]> {
  (0..n)
    .map(|_| std::array::from_fn(|k| (rng.random::<f64>() - 0.5) * torus.size[k]))
    .collect()
}

/// Środki jąder sceny.
fn centers(scene: &synth::Scene) -> Vec<[f64; 2]> {
  scene.truth.iter().map(|c| c.center).collect()
}

/// Krawędzie rosnąco po `(a, b)`, `a < b`, obraz i długość zgodne z torusem, zasięg, `dist`.
fn assert_edges_valid(edges: &[Edge], points: &[[f64; 2]], torus: Torus, max_len: f64) {
  for e in edges {
    assert!(e.a < e.b, "{e:?}");
    let (p, q) = (points[e.a as usize], points[e.b as usize]);
    let d = torus.delta_through(p, q, e.image);
    let shortest = torus.delta(p, q);
    assert!(
      (d[0] - shortest[0]).abs() < 1e-9 && (d[1] - shortest[1]).abs() < 1e-9,
      "obraz krawędzi {e:?}"
    );
    assert!((d[0].hypot(d[1]) - e.dist).abs() < 1e-9, "{e:?}");
    assert!(e.dist <= max_len, "{e:?}");
  }
  for w in edges.windows(2) {
    assert!((w[0].a, w[0].b) < (w[1].a, w[1].b), "kolejność {w:?}");
  }
}

/// Wszystkie krótkie pary `a < b` (dla naiwnych implementacji).
fn short_pairs(points: &[[f64; 2]], torus: Torus, max_len: f64) -> Vec<(usize, usize)> {
  let mut out = Vec::new();
  for a in 0..points.len() {
    for b in a + 1..points.len() {
      if torus.dist(points[a], points[b]) <= max_len {
        out.push((a, b));
      }
    }
  }
  out
}

/// Gabriel z definicji: żaden inny punkt (w żadnym obrazie) w domkniętym kole o średnicy `pq`.
fn naive_gabriel(points: &[[f64; 2]], torus: Torus, max_len: f64) -> Pairs {
  let mut out = Pairs::new();
  for (a, b) in short_pairs(points, torus, max_len) {
    let d = torus.delta(points[a], points[b]);
    let mid = [points[a][0] + 0.5 * d[0], points[a][1] + 0.5 * d[1]];
    let radius2 = 0.25 * (d[0] * d[0] + d[1] * d[1]);
    let blocked = (0..points.len())
      .filter(|&r| r != a && r != b)
      .any(|r| torus.dist2(mid, points[r]) <= radius2 * (1.0 + 1e-9));
    if !blocked {
      out.insert((a as u32, b as u32));
    }
  }
  out
}

/// RNG z definicji: żaden punkt nie jest bliżej obu końców niż one siebie.
fn naive_rng(points: &[[f64; 2]], torus: Torus, max_len: f64) -> Pairs {
  let mut out = Pairs::new();
  for (a, b) in short_pairs(points, torus, max_len) {
    let l2 = torus.dist2(points[a], points[b]);
    let blocked = (0..points.len())
      .filter(|&r| r != a && r != b)
      .any(|r| torus.dist2(points[a], points[r]) < l2 && torus.dist2(points[b], points[r]) < l2);
    if !blocked {
      out.insert((a as u32, b as u32));
    }
  }
  out
}

/// Delaunay z definicji: istnieje okrąg przez `a` i `b` bez żadnego punktu (we wszystkich
/// obrazach) w środku. Środek `mid + t·n` na symetralnej; każdy punkt daje półprostą dozwolonych
/// `t`, krawędź istnieje, gdy ich przecięcie jest niepuste. Dla punktów w położeniu ogólnym.
fn naive_delaunay(points: &[[f64; 2]], torus: Torus, max_len: f64) -> Pairs {
  let diagonal = torus.size[0].hypot(torus.size[1]);
  let tiles: [i32; 2] = std::array::from_fn(|k| (diagonal / torus.size[k]).ceil() as i32 + 1);
  let mut out = Pairs::new();
  for (a, b) in short_pairs(points, torus, max_len) {
    let d = torus.delta(points[a], points[b]);
    let l = d[0].hypot(d[1]);
    let mid = [points[a][0] + 0.5 * d[0], points[a][1] + 0.5 * d[1]];
    let normal = [-d[1] / l, d[0] / l];
    let target = torus.delta_through(points[a], points[b], torus.image(points[a], points[b]));
    let b_image = [points[a][0] + target[0], points[a][1] + target[1]];
    let (mut lo, mut hi) = (f64::NEG_INFINITY, f64::INFINITY);
    for (r, &p) in points.iter().enumerate() {
      for ky in -tiles[1]..=tiles[1] {
        for kx in -tiles[0]..=tiles[0] {
          let q = [
            p[0] + f64::from(kx) * torus.size[0],
            p[1] + f64::from(ky) * torus.size[1],
          ];
          let is_end = |e: [f64; 2]| (q[0] - e[0]).abs() < 1e-9 && (q[1] - e[1]).abs() < 1e-9;
          if r == a && is_end(points[a]) || r == b && is_end(b_image) {
            continue;
          }
          let m = [mid[0] - q[0], mid[1] - q[1]];
          let along = normal[0] * m[0] + normal[1] * m[1];
          let slack = m[0] * m[0] + m[1] * m[1] - 0.25 * l * l;
          // `slack + 2·t·along >= 0`
          if along.abs() < 1e-12 {
            if slack < 0.0 {
              hi = f64::NEG_INFINITY;
            }
          } else if along > 0.0 {
            lo = lo.max(-slack / (2.0 * along));
          } else {
            hi = hi.min(-slack / (2.0 * along));
          }
        }
      }
    }
    if lo < hi {
      out.insert((a as u32, b as u32));
    }
  }
  out
}

/// Budowa grafów i sprawdzenie wszystkiego, co wynika z definicji, na punktach w położeniu
/// ogólnym (bez remisów i powtórzeń).
fn check_generic(points: &[[f64; 2]], torus: Torus, max_len: f64) -> Graphs {
  let g = build_graphs(points, torus, max_len);
  for edges in [&g.delaunay, &g.gabriel, &g.rng] {
    assert_edges_valid(edges, points, torus, max_len);
  }
  assert_eq!(
    pairs(&g.gabriel),
    naive_gabriel(points, torus, max_len),
    "Gabriel"
  );
  assert_eq!(pairs(&g.rng), naive_rng(points, torus, max_len), "RNG");
  assert_eq!(
    pairs(&g.delaunay),
    naive_delaunay(points, torus, max_len),
    "Delaunay"
  );
  assert!(pairs(&g.rng).is_subset(&pairs(&g.gabriel)));
  assert!(pairs(&g.gabriel).is_subset(&pairs(&g.delaunay)));
  g
}

/// Jak `check_generic`, ale bez Delaunaya z definicji: punkty współokręgowe (łuk, pierścień) mają
/// wiele poprawnych triangulacji.
fn check_cocircular(points: &[[f64; 2]], torus: Torus, max_len: f64) -> Graphs {
  let g = check_inclusions(points, torus, max_len);
  assert_eq!(
    pairs(&g.gabriel),
    naive_gabriel(points, torus, max_len),
    "Gabriel"
  );
  assert_eq!(pairs(&g.rng), naive_rng(points, torus, max_len), "RNG");
  g
}

/// Tylko zawierania i poprawność krawędzi (dla wejść z remisami).
fn check_inclusions(points: &[[f64; 2]], torus: Torus, max_len: f64) -> Graphs {
  let g = build_graphs(points, torus, max_len);
  for edges in [&g.delaunay, &g.gabriel, &g.rng] {
    assert_edges_valid(edges, points, torus, max_len);
  }
  assert!(pairs(&g.rng).is_subset(&pairs(&g.gabriel)));
  assert!(pairs(&g.gabriel).is_subset(&pairs(&g.delaunay)));
  g
}

#[test]
fn matches_naive_on_random_points() {
  // (rozmiar świata, zasięg, liczba punktów): także świat niewiele większy od `2·max_len`,
  // gdzie punkt bywa blisko obu końców przez różne obrazy, i pustki bez punktów.
  let cases = [
    ([300.0, 200.0], 45.0, 150),
    ([300.0, 200.0], 45.0, 12),
    ([300.0, 200.0], 45.0, 4),
    ([95.0, 90.0], 44.0, 60),
    ([21.0, 20.5], 10.0, 40),
    ([21.0, 20.5], 10.0, 7),
    ([400.0, 60.0], 29.0, 25),
    ([60.0, 400.0], 29.0, 9),
    ([150.0, 150.0], 74.0, 30),
  ];
  for (seed, (size, max_len, n)) in cases.into_iter().enumerate() {
    let torus = Torus { size };
    for round in 0..4 {
      let mut rng = StdRng::seed_from_u64(100 * seed as u64 + round);
      let points = random_points(&mut rng, torus, n);
      check_generic(&points, torus, max_len);
    }
  }
}

#[test]
fn matches_naive_on_clustered_points() {
  // Skupiska z dużymi pustkami między nimi: okręgi opisane wykraczają daleko poza świat.
  let torus = Torus {
    size: [500.0, 300.0],
  };
  for seed in 0..4 {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut points = Vec::new();
    for center in [[-200.0, 100.0], [60.0, -80.0]] {
      for _ in 0..25 {
        points.push([
          center[0] + (rng.random::<f64>() - 0.5) * 80.0,
          center[1] + (rng.random::<f64>() - 0.5) * 80.0,
        ]);
      }
    }
    check_generic(&points, torus, 45.0);
  }
}

#[test]
fn delaunay_triangulates_the_torus() {
  // Triangulacja torusa o n wierzchołkach ma 3n krawędzi (Euler), jeśli wszystkie są krótkie.
  let torus = Torus {
    size: [100.0, 100.0],
  };
  for seed in 0..4 {
    let mut rng = StdRng::seed_from_u64(seed);
    let points = random_points(&mut rng, torus, 100);
    let g = check_generic(&points, torus, 49.0);
    assert_eq!(g.delaunay.len(), 300);
  }
}

#[test]
fn edges_cross_the_seam() {
  let torus = Torus {
    size: [400.0, 300.0],
  };
  let points = [[-199.0, 0.0], [199.0, 10.0], [0.0, 149.0], [3.0, -149.0]];
  let g = check_generic(&points, torus, 45.0);
  assert_eq!(pairs(&g.rng), Pairs::from([(0, 1), (2, 3)]));
  assert_eq!(g.rng[0].image, [-1, 0]);
  assert_eq!(g.rng[1].image, [0, 1]);
}

#[test]
fn translation_does_not_change_the_graphs() {
  let torus = Torus {
    size: [300.0, 200.0],
  };
  let mut rng = StdRng::seed_from_u64(9);
  let random = random_points(&mut rng, torus, 200);
  let lattice = square_lattice(10, 8, 20.0);
  let lattice_torus = Torus {
    size: [200.0, 160.0],
  };
  for (points, torus) in [(random, torus), (lattice, lattice_torus)] {
    let g = build_graphs(&points, torus, 45.0);
    for shift in [[137.3, -211.9], [-399.0, 250.5], [150.0, 100.0], [0.1, 0.0]] {
      let moved: Vec<[f64; 2]> = points
        .iter()
        .map(|p| torus.wrap([p[0] + shift[0], p[1] + shift[1]]))
        .collect();
      let h = build_graphs(&moved, torus, 45.0);
      assert_eq!(pairs(&g.delaunay), pairs(&h.delaunay), "Delaunay {shift:?}");
      assert_eq!(pairs(&g.gabriel), pairs(&h.gabriel), "Gabriel {shift:?}");
      assert_eq!(pairs(&g.rng), pairs(&h.rng), "RNG {shift:?}");
      for (x, y) in g.delaunay.iter().zip(&h.delaunay) {
        assert!((x.dist - y.dist).abs() < 1e-9);
      }
    }
  }
}

/// Siatka trójkątna `nx × ny` (`ny` parzyste) o odstępie `s`, wyśrodkowana na świecie.
fn triangular_lattice(nx: usize, ny: usize, s: f64) -> (Vec<[f64; 2]>, Torus) {
  let row = s * 3f64.sqrt() / 2.0;
  let torus = Torus {
    size: [nx as f64 * s, ny as f64 * row],
  };
  let points = (0..ny)
    .flat_map(|j| (0..nx).map(move |i| (i, j)))
    .map(|(i, j)| {
      [
        (i as f64 + 0.5 * (j % 2) as f64) * s - 0.5 * torus.size[0],
        j as f64 * row - 0.5 * torus.size[1],
      ]
    })
    .collect();
  (points, torus)
}

fn square_lattice(nx: usize, ny: usize, s: f64) -> Vec<[f64; 2]> {
  (0..ny)
    .flat_map(|j| (0..nx).map(move |i| (i, j)))
    .map(|(i, j)| {
      [
        i as f64 * s - 0.5 * nx as f64 * s,
        j as f64 * s - 0.5 * ny as f64 * s,
      ]
    })
    .collect()
}

#[test]
fn triangular_lattice_has_degree_six() {
  let (points, torus) = triangular_lattice(10, 8, 20.0);
  let n = points.len();
  // Zasięg obejmuje drugich sąsiadów (√3·s), ale Gabriel i Delaunay mają ich nie zawierać.
  let g = check_inclusions(&points, torus, 2.5 * 20.0);
  for edges in [&g.delaunay, &g.gabriel, &g.rng] {
    assert_eq!(degrees(edges, n), vec![6; n]);
    assert_eq!(edges.len(), 3 * n);
    assert!(edges.iter().all(|e| (e.dist - 20.0).abs() < 1e-9));
  }
}

#[test]
fn noisy_triangular_lattice_from_scene() {
  let scene = synth::triangular_lattice();
  let (points, torus) = (centers(&scene), Torus::new(scene.world));
  let n = points.len();
  let g = check_generic(&points, torus, 45.0);
  assert_eq!(degrees(&g.gabriel, n), vec![6; n]);
  assert_eq!(degrees(&g.delaunay, n), vec![6; n]);
  assert_eq!(g.delaunay.len(), 3 * n);
  assert_eq!(pairs(&g.gabriel), pairs(&g.delaunay));
}

#[test]
fn square_lattice_diagonals_are_not_gabriel() {
  let (nx, ny, s) = (10, 8, 20.0);
  let points = square_lattice(nx, ny, s);
  let torus = Torus {
    size: [nx as f64 * s, ny as f64 * s],
  };
  let n = points.len();
  let g = check_inclusions(&points, torus, 1.5 * s);
  for edges in [&g.gabriel, &g.rng] {
    assert_eq!(degrees(edges, n), vec![4; n]);
    assert!(edges.iter().all(|e| (e.dist - s).abs() < 1e-9));
  }
  // Delaunay ma w każdym kwadracie jedną z przekątnych, razem z bokami 3n krawędzi.
  assert_eq!(g.delaunay.len(), 3 * n);
  let diagonals = g
    .delaunay
    .iter()
    .filter(|e| (e.dist - s * 2f64.sqrt()).abs() < 1e-9)
    .count();
  assert_eq!(diagonals, n);
  // Z zasięgiem obejmującym dalsze pary Gabriel nadal ma tylko boki.
  let far = check_inclusions(&points, torus, 2.9 * s);
  assert_eq!(pairs(&far.gabriel), pairs(&g.gabriel));
}

fn path_pairs(n: usize) -> Pairs {
  (1..n as u32).map(|i| (i - 1, i)).collect()
}

#[test]
fn straight_chain_is_a_path() {
  let scene = synth::chain();
  let (points, torus) = (centers(&scene), Torus::new(scene.world));
  let g = check_generic(&points, torus, 45.0);
  // Drudzy sąsiedzi (44) są w zasięgu, ale środkowe jądro leży w kole Gabriela.
  assert_eq!(pairs(&g.rng), path_pairs(12));
  assert_eq!(pairs(&g.gabriel), path_pairs(12));
  assert_eq!(pairs(&g.delaunay), path_pairs(12));
}

#[test]
fn bent_chain_is_a_path() {
  let scene = synth::bent_chain();
  let (points, torus) = (centers(&scene), Torus::new(scene.world));
  let g = check_cocircular(&points, torus, 45.0);
  assert_eq!(pairs(&g.rng), path_pairs(14));
  assert_eq!(pairs(&g.gabriel), path_pairs(14));
  assert!(pairs(&g.delaunay).is_superset(&path_pairs(14)));
}

#[test]
fn winding_chain_is_a_cycle() {
  let scene = synth::winding_chain();
  let (points, torus) = (centers(&scene), Torus::new(scene.world));
  let n = points.len();
  let g = check_generic(&points, torus, 45.0);
  let cycle: Pairs = (0..n as u32)
    .map(|i| (i.min((i + 1) % n as u32), i.max((i + 1) % n as u32)))
    .collect();
  assert_eq!(pairs(&g.rng), cycle);
  assert_eq!(pairs(&g.gabriel), cycle);
  // Krawędź zamykająca idzie przez szew.
  let closing = g
    .rng
    .iter()
    .find(|e| (e.a, e.b) == (0, n as u32 - 1))
    .unwrap();
  assert_eq!(closing.image, [-1, 0]);
}

#[test]
fn ring_is_a_cycle() {
  let scene = synth::ring();
  let (points, torus) = (centers(&scene), Torus::new(scene.world));
  let n = points.len();
  let g = check_cocircular(&points, torus, 45.0);
  let cycle: Pairs = (0..n as u32)
    .map(|i| (i.min((i + 1) % n as u32), i.max((i + 1) % n as u32)))
    .collect();
  assert_eq!(pairs(&g.rng), cycle);
  assert_eq!(pairs(&g.gabriel), cycle);
  assert!(pairs(&g.delaunay).is_superset(&cycle));
}

#[test]
fn too_few_points() {
  let torus = Torus {
    size: [400.0, 300.0],
  };
  assert_eq!(build_graphs(&[], torus, 45.0), Graphs::default());
  assert_eq!(build_graphs(&[[1.0, 2.0]], torus, 45.0), Graphs::default());
  // Dwa punkty po obu stronach szwu: jedna krótka krawędź we wszystkich grafach.
  let g = build_graphs(&[[-199.0, 0.0], [199.0, 0.0]], torus, 45.0);
  assert_eq!(g.delaunay.len(), 1);
  assert_eq!(g.delaunay, g.gabriel);
  assert_eq!(g.gabriel, g.rng);
  assert_eq!(g.rng[0].image, [-1, 0]);
  assert!((g.rng[0].dist - 2.0).abs() < 1e-12);
  // Dwa punkty za daleko.
  assert_eq!(
    build_graphs(&[[0.0, 0.0], [100.0, 0.0]], torus, 45.0),
    Graphs::default()
  );
}

#[test]
fn collinear_points() {
  let torus = Torus {
    size: [400.0, 300.0],
  };
  // Trzy punkty: delaunator nie zwraca trójkątów, ale grafy mają ścieżkę.
  let three = [[0.0, 0.0], [10.0, 0.0], [20.0, 0.0]];
  let g = check_generic(&three, torus, 45.0);
  assert_eq!(pairs(&g.rng), path_pairs(3));
  assert_eq!(pairs(&g.delaunay), path_pairs(3));
  // Prosta ukośna w dowolnej kolejności numerów.
  let line: Vec<[f64; 2]> = [3, 0, 4, 1, 2, 5]
    .iter()
    .map(|&i| [f64::from(i) * 12.0 - 30.0, f64::from(i) * 5.0 - 10.0])
    .collect();
  let g = check_generic(&line, torus, 45.0);
  assert_eq!(g.rng.len(), 5);
  assert_eq!(g.gabriel.len(), 5);
  // Prosta pozioma przez cały świat (wszystkie kopie współliniowe, dopóki pas jest wąski).
  let around: Vec<[f64; 2]> = (0..8).map(|i| [f64::from(i) * 50.0 - 200.0, 7.0]).collect();
  let g = check_generic(&around, torus, 55.0);
  assert_eq!(g.rng.len(), 8);
  assert_eq!(g.delaunay.len(), 8);
}

#[test]
fn coincident_points() {
  let torus = Torus {
    size: [400.0, 300.0],
  };
  let points = [[0.0, 0.0], [0.0, 0.0], [30.0, 0.0], [30.0, 0.0]];
  let g = check_inclusions(&points, torus, 45.0);
  // Punkt pokrywający się z końcem nie blokuje: powtórzenia łączą się ze sobą i z resztą.
  assert_eq!(g.gabriel.len(), 6);
  assert_eq!(g.rng.len(), 6);
  assert_eq!(g.delaunay.len(), 6);
  assert!(g.rng.iter().any(|e| (e.a, e.b, e.dist) == (0, 1, 0.0)));
}

#[test]
fn points_on_the_world_boundary() {
  let torus = Torus {
    size: [200.0, 100.0],
  };
  let points = [
    [-100.0, -50.0],
    [-100.0, 0.0],
    [-100.0, 30.0],
    [100.0 - 1e-9, -50.0],
    [-70.0, -50.0],
    [-70.0, 21.0],
  ];
  // Punkty na brzegu świata (`-w/2`) i tuż przed przeciwnym: krawędzie przez szew.
  check_inclusions(&points, torus, 45.0);
  let g = check_generic(
    &[
      [-100.0, -50.0],
      [-100.0, 0.0],
      [-71.0, -49.0],
      [99.0, -20.0],
    ],
    torus,
    45.0,
  );
  assert!(!g.delaunay.is_empty());
}

#[test]
#[should_panic(expected = "połowa")]
fn range_must_be_below_half_the_world() {
  build_graphs(
    &[[0.0, 0.0], [1.0, 1.0]],
    Torus {
      size: [90.0, 200.0],
    },
    45.0,
  );
}

#[test]
#[ignore = "pomiar czasu"]
fn timing_of_large_input() {
  let torus = Torus {
    size: [4000.0, 2250.0],
  };
  let mut rng = StdRng::seed_from_u64(1);
  for n in [30_000, 50_000] {
    let points = random_points(&mut rng, torus, n);
    let start = std::time::Instant::now();
    let g = build_graphs(&points, torus, 45.0);
    let elapsed = start.elapsed().as_secs_f64();
    println!(
      "n = {n}: {elapsed:.3} s (Delaunay {}, Gabriel {}, RNG {})",
      g.delaunay.len(),
      g.gabriel.len(),
      g.rng.len()
    );
    assert!(elapsed < 0.2, "{elapsed} s");
  }
}
