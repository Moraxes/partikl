use super::*;
use rand::prelude::*;
use std::time::Instant;

const A: f64 = 22.0;

fn random_points(rng: &mut StdRng, torus: Torus, n: usize) -> Vec<[f64; 2]> {
  (0..n)
    .map(|_| std::array::from_fn(|k| (rng.random::<f64>() - 0.5) * torus.size[k]))
    .collect()
}

/// Siatka trójkątna o stałej `A` domykająca się na torusie `nx × ny` (ny parzyste).
fn lattice_torus(nx: usize, ny: usize) -> (Torus, Vec<[f64; 2]>) {
  let row = A * 3f64.sqrt() / 2.0;
  let torus = Torus {
    size: [nx as f64 * A, ny as f64 * row],
  };
  let points = (0..ny)
    .flat_map(|j| {
      (0..nx).map(move |i| {
        [
          (i as f64 + 0.5 * (j % 2) as f64) * A - 0.5 * nx as f64 * A,
          j as f64 * row - 0.5 * ny as f64 * row,
        ]
      })
    })
    .collect();
  (torus, points)
}

/// Kąt wektora modulo 180° (para ±k), w stopniach.
fn axis_angle(k: [f64; 2]) -> f64 {
  k[1].atan2(k[0]).to_degrees().rem_euclid(180.0)
}

fn angle_gap(a: f64, b: f64) -> f64 {
  let d = (a - b).rem_euclid(180.0);
  d.min(180.0 - d)
}

/// S(k) wprost z definicji.
fn direct(points: &[[f64; 2]], k: [f64; 2]) -> f64 {
  let (re, im) = points.iter().fold((0.0, 0.0), |(re, im), p| {
    let (s, c) = (k[0] * p[0] + k[1] * p[1]).sin_cos();
    (re + c, im - s)
  });
  (re * re + im * im) / points.len() as f64
}

#[test]
fn rdf_normalization_is_exact() {
  let torus = Torus {
    size: [100.0, 80.0],
  };
  // Dwie pary w odległości 5 i 2 (ta druga przez szew), reszta daleko.
  let points = [[-49.0, 0.0], [49.0, 0.0], [10.0, 10.0], [15.0, 10.0]];
  let got = rdf(torus, &points, &points, true, 20.0, 10);
  let ring = |i: usize| PI * (((i + 1) * (i + 1) - i * i) as f64 * 4.0);
  let density = 3.0 / torus.area();
  // Każda para jest policzona z obu stron: 2 pary zliczeń na koszyk.
  for (i, want_pairs) in [(1, 2.0), (2, 2.0)] {
    let want = want_pairs / (4.0 * density * ring(i));
    assert!(
      (got.g[i] - want).abs() < 1e-12,
      "{i}: {} vs {want}",
      got.g[i]
    );
  }
  assert!(got.g.iter().filter(|&&g| g > 0.0).count() == 2);
  assert!((got.r[0] - 1.0).abs() < 1e-12);

  // g_AB: wokół `a` liczone `b`, N_b bez odejmowania.
  let (a, b) = ([[0.0, 0.0]], [[3.0, 0.0], [0.0, -3.5], [30.0, 30.0]]);
  let got = rdf(torus, &a, &b, false, 20.0, 10);
  let want = 2.0 / (3.0 / torus.area() * ring(1));
  assert!((got.g[1] - want).abs() < 1e-12, "{} vs {want}", got.g[1]);
  assert_eq!(got.g.iter().filter(|&&g| g > 0.0).count(), 1);
}

#[test]
fn rdf_of_random_points_is_one() {
  let mut rng = StdRng::seed_from_u64(1);
  let torus = Torus {
    size: [1000.0, 800.0],
  };
  let a = random_points(&mut rng, torus, 20_000);
  let b = random_points(&mut rng, torus, 15_000);
  for (got, name) in [
    (rdf(torus, &a, &a, true, 100.0, 50), "same"),
    (rdf(torus, &a, &b, false, 100.0, 50), "AB"),
  ] {
    for i in 0..got.g.len() {
      assert!(
        (got.g[i] - 1.0).abs() < 5.0 * got.noise[i],
        "{name} r={}: {} (szum {})",
        got.r[i],
        got.g[i],
        got.noise[i]
      );
    }
    let mean = got.g.iter().sum::<f64>() / got.g.len() as f64;
    assert!((mean - 1.0).abs() < 0.01, "{name}: średnia {mean}");
    assert_eq!(first_peak(&got), None, "{name}");
    assert_eq!(first_minimum(&got), None, "{name}");
  }
}

#[test]
fn sparse_random_points_have_no_peak() {
  // Mało punktów: szum liczby par jest duży, a piku nadal ma nie być.
  let torus = Torus {
    size: [1000.0, 800.0],
  };
  for seed in 0..50 {
    let mut rng = StdRng::seed_from_u64(seed);
    let n = [30, 100, 400][seed as usize % 3];
    let points = random_points(&mut rng, torus, n);
    let got = rdf(torus, &points, &points, true, 200.0, 100);
    assert_eq!(first_peak(&got), None, "seed {seed}, n {n}: {:?}", got.g);
  }
}

#[test]
fn rdf_of_lattice_peaks_at_shells() {
  let (torus, points) = lattice_torus(20, 18);
  // Poniżej √7·a, następnej powłoki.
  let (r_max, bins) = (55.0, 92);
  let got = rdf(torus, &points, &points, true, r_max, bins);
  let dr = r_max / bins as f64;
  // Sześciu sąsiadów w a, √3·a i 2a; nic poza powłokami.
  let shells = [A, 3f64.sqrt() * A, 2.0 * A];
  let density = (points.len() - 1) as f64 / torus.area();
  for i in 0..bins {
    let (r0, r1) = (i as f64 * dr, (i + 1) as f64 * dr);
    let in_shell = shells.iter().filter(|&&s| r0 <= s && s < r1).count();
    let want = 6.0 * in_shell as f64 / (density * PI * (r1 * r1 - r0 * r0));
    assert!(
      (got.g[i] - want).abs() < 1e-9 * want.max(1.0),
      "r={}: {} vs {want}",
      got.r[i],
      got.g[i]
    );
  }
  let peak = first_peak(&got).unwrap();
  assert!((peak - A).abs() < dr, "pik {peak}");
  let minimum = first_minimum(&got).unwrap();
  // Puste koszyki między a i √3·a: środek dna.
  assert!(
    (minimum - 0.5 * (A + 3f64.sqrt() * A)).abs() < 2.0 * dr,
    "minimum {minimum}"
  );
}

#[test]
fn peak_and_minimum_of_liquid_like_curve() {
  // Garby gasnące do 1: pik 2,5 w r = 10,5, minimum 0,6 w r = 15,5, drugi pik 1,4 w r = 20,5.
  let bump = |r: f64, c: f64, h: f64| h * (-(r - c).powi(2) / 8.0).exp();
  let r: Vec<f64> = (0..40).map(|i| 0.5 + i as f64).collect();
  let g: Vec<f64> = r
    .iter()
    .map(|&r| 1.0 + bump(r, 10.5, 1.5) + bump(r, 20.5, 0.4) - bump(r, 15.5, 0.4))
    .collect();
  let rdf = Rdf {
    r,
    g,
    noise: Vec::new(),
  };
  assert_eq!(first_peak(&rdf), Some(10.5));
  let minimum = first_minimum(&rdf).unwrap();
  assert!((minimum - 15.5).abs() <= 1.0, "minimum {minimum}");
  // Bez spadku przed końcem nie ma wyraźnego piku ani minimum.
  let rising = Rdf {
    r: (0..10).map(f64::from).collect(),
    g: (0..10).map(|i| 1.0 + 0.3 * f64::from(i)).collect(),
    noise: Vec::new(),
  };
  assert_eq!(first_peak(&rising), None);
  assert_eq!(first_minimum(&Rdf::default()), None);
}

#[test]
fn structure_factor_of_random_points_is_one() {
  let mut rng = StdRng::seed_from_u64(2);
  let torus = Torus {
    size: [1000.0, 800.0],
  };
  let points = random_points(&mut rng, torus, 20_000);
  let got = structure_factor(torus, &points, 2.0, 1.0, 10);
  assert!(got.k.len() > 100);
  let width = TAU / 800.0;
  for (k, s) in got.k.iter().zip(&got.s) {
    // Pierścień ma ok. 2π·k·Δk / (Δk_x·Δk_y) modów, o połowę mniej bez kopii ±k; średnia z M modów
    // ma szum 1/√M.
    let modes = PI * k * width / (TAU / 1000.0 * TAU / 800.0);
    assert!(
      (s - 1.0).abs() < 6.0 / modes.sqrt() + 0.01,
      "k={k}: S={s}, modów ≈ {modes}"
    );
  }
  let mean = got.s.iter().sum::<f64>() / got.s.len() as f64;
  assert!((mean - 1.0).abs() < 0.02, "średnia {mean}");
  // Pojedynczy mod to wykładniczy rozkład o średniej 1; najwyższy z ok. 10⁵ ma ok. ln(10⁵) ≈ 12.
  assert_eq!(got.peaks.len(), 10);
  assert!(got.peaks[0].s < 20.0, "pik {:?}", got.peaks[0]);
}

#[test]
fn structure_factor_of_lattice_has_three_pairs_of_peaks() {
  let (torus, points) = lattice_torus(20, 18);
  let n = points.len() as f64;
  let k1 = 4.0 * PI / (3f64.sqrt() * A);
  let got = structure_factor(torus, &points, 2.0, 0.45, 6);
  // Trzy pary ±k o S = N (porządek idealny) na sześciokącie o promieniu k1.
  for peak in &got.peaks[..3] {
    let length = peak.k[0].hypot(peak.k[1]);
    assert!((length - k1).abs() < 1e-9, "|k| = {length}, k1 = {k1}");
    assert!(
      (peak.s / n - 1.0).abs() < 0.01,
      "S = {} dla N = {n}",
      peak.s
    );
  }
  let mut angles: Vec<f64> = got.peaks[..3]
    .iter()
    .map(|p| axis_angle(p.k).round())
    .collect();
  angles.sort_by(f64::total_cmp);
  assert_eq!(angles, [30.0, 90.0, 150.0]);
  // Para ±k tylko raz: reprezentant z k_x > 0 albo k_x = 0, k_y > 0.
  assert!(got.peaks[..3].iter().all(|p| p.k[0] > 0.0 || p.k[1] > 0.0));
  // Reszta w zasięgu k_max to zero (siatka idealna, bez szumu).
  assert!(got.peaks[3..].iter().all(|p| p.s < 1e-3), "{:?}", got.peaks);
}

#[test]
fn structure_factor_matches_direct_sum() {
  let mut rng = StdRng::seed_from_u64(3);
  let torus = Torus {
    size: [300.0, 200.0],
  };
  // Gaz plus skupiska; część punktów poza `[-w/2, w/2)`, które świat zawija.
  let mut points = random_points(&mut rng, torus, 300);
  for _ in 0..200 {
    let c = [
      rng.random_range(-100.0..100.0),
      rng.random_range(-60.0..60.0),
    ];
    points.push([
      c[0] + rng.random_range(-8.0..8.0) + torus.size[0],
      c[1] + rng.random_range(-8.0..8.0) - torus.size[1],
    ]);
  }
  let (cell, k_max) = (2.0, 0.6);
  let got = structure_factor(torus, &points, cell, k_max, 50);
  assert_eq!(got.peaks.len(), 50);
  for p in &got.peaks {
    let want = direct(&points, p.k);
    assert!(
      (p.s - want).abs() < 0.02 * want,
      "k={:?}: {} vs {want}",
      p.k,
      p.s
    );
  }
  // Średnie po pierścieniach: ta sama suma po wszystkich modach koszyka.
  let (step, width) = ([TAU / 300.0, TAU / 200.0], TAU / 200.0);
  let mut rings = vec![(0.0, 0.0); got.k.len()];
  let mut index = std::collections::BTreeMap::<usize, usize>::new();
  for (i, k) in got.k.iter().enumerate() {
    index.insert((k / width) as usize, i);
  }
  for mx in 0..=(k_max / step[0]) as i64 {
    for my in -((k_max / step[1]) as i64)..=((k_max / step[1]) as i64) {
      let k = [mx as f64 * step[0], my as f64 * step[1]];
      let length = k[0].hypot(k[1]);
      if (mx == 0 && my <= 0) || length > k_max {
        continue;
      }
      let i = index[&((length / width) as usize)];
      rings[i].0 += direct(&points, k);
      rings[i].1 += 1.0;
    }
  }
  for (i, s) in got.s.iter().enumerate() {
    let want = rings[i].0 / rings[i].1;
    assert!(
      (s - want).abs() < 0.02 * want,
      "k={}: {s} vs {want}",
      got.k[i]
    );
  }
  // Przesunięcie całości po torusie nie zmienia S.
  let shifted: Vec<[f64; 2]> = points.iter().map(|p| [p[0] + 37.3, p[1] - 11.9]).collect();
  let again = structure_factor(torus, &shifted, cell, k_max, 50);
  for (a, b) in got.s.iter().zip(&again.s) {
    assert!((a - b).abs() < 1e-3 * a.max(1.0), "{a} vs {b}");
  }
}

#[test]
fn structure_factor_of_two_orientations_has_two_hexagons() {
  let mut rng = StdRng::seed_from_u64(4);
  let torus = Torus {
    size: [800.0, 400.0],
  };
  let tilt = 15f64.to_radians();
  let row = A * 3f64.sqrt() / 2.0;
  let mut points = Vec::new();
  // Dwa koliste płaty o promieniu 150: prawy obrócony o 15°.
  for (cx, angle) in [(-200.0, 0.0), (200.0, tilt)] {
    let (sin, cos) = f64::sin_cos(angle);
    for j in -15i32..=15 {
      for i in -15i32..=15 {
        let u = (f64::from(i) + 0.5 * f64::from(j.rem_euclid(2))) * A;
        let v = f64::from(j) * row;
        if u.hypot(v) <= 150.0 {
          let noise: [f64; 2] = std::array::from_fn(|_| rng.random_range(-0.5..0.5));
          points.push([
            cx + cos * u - sin * v + noise[0],
            sin * u + cos * v + noise[1],
          ]);
        }
      }
    }
  }
  let k1 = 4.0 * PI / (3f64.sqrt() * A);
  // Piki z ringu |k| ≈ k1; przy małych |k| są też maksima z kształtu płatów, więc bierzemy dużo.
  let got = structure_factor(torus, &points, 2.0, 0.45, 300);
  let ring: Vec<&Peak> = got
    .peaks
    .iter()
    .filter(|p| (p.k[0].hypot(p.k[1]) - k1).abs() < 0.03)
    .collect();
  // Dwie siatki: po trzy pary ±k, pierwsza o kierunkach 30°, 90°, 150°, druga obrócona o 15°.
  let (mut straight, mut rotated) = (0, 0);
  for p in &ring[..6] {
    let angle = axis_angle(p.k);
    let near = |base: f64| {
      [0.0, 60.0, 120.0]
        .iter()
        .any(|d| angle_gap(angle, base + d) < 4.0)
    };
    match (near(30.0), near(45.0)) {
      (true, false) => straight += 1,
      (false, true) => rotated += 1,
      _ => panic!("kąt {angle}° poza dwiema siatkami"),
    }
  }
  assert_eq!((straight, rotated), (3, 3), "{ring:?}");
  // Za nimi tylko listki boczne, dużo niższe.
  assert!(ring[6].s < 0.2 * ring[5].s, "{:?}", &ring[..8]);
}

/// Pomiar czasu: 100 tys. punktów, r_max = 100 poniżej ok. 1 s (release).
#[test]
#[ignore = "pomiar czasu; uruchamiać w release"]
fn timing_large() {
  let mut rng = StdRng::seed_from_u64(5);
  let torus = Torus {
    size: [3840.0, 2160.0],
  };
  let points = random_points(&mut rng, torus, 100_000);
  let start = Instant::now();
  let got = rdf(torus, &points, &points, true, 100.0, 200);
  let rdf_time = start.elapsed();
  println!("rdf 100k losowych: {rdf_time:?}, g[100] = {}", got.g[100]);

  // Skupiska: 20 gęstych gromad po 2500 punktów, reszta gaz (pary rosną kwadratowo w gromadzie).
  let mut clustered = random_points(&mut rng, torus, 50_000);
  for _ in 0..20 {
    let c = random_points(&mut rng, torus, 1)[0];
    for _ in 0..2500 {
      clustered.push([
        c[0] + rng.random_range(-6.0..6.0),
        c[1] + rng.random_range(-6.0..6.0),
      ]);
    }
  }
  let start = Instant::now();
  let got = rdf(torus, &clustered, &clustered, true, 100.0, 200);
  println!(
    "rdf 100k ze skupiskami: {:?}, g[0] = {}",
    start.elapsed(),
    got.g[0]
  );

  let start = Instant::now();
  let sf = structure_factor(torus, &points, 2.0, 1.0, 10);
  let sf_time = start.elapsed();
  println!(
    "S(k) 100k, cell 2, k_max 1: {sf_time:?}, modów w koszykach: {}",
    sf.k.len()
  );
  assert!(rdf_time.as_secs_f64() < 1.0, "rdf {rdf_time:?}");
}
