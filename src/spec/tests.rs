use rand::SeedableRng;
use rand::rngs::StdRng;

use super::*;

fn spec_with(offsets: Vec<f32>) -> ParticleSpec {
  ParticleSpec {
    frequency_offsets: offsets,
    ..ParticleSpec::default()
  }
}

/// Bez zapisanych odchyleń (albo o złej długości) gatunki są ułożone liniowo od −½ do ½.
#[test]
fn missing_offsets_fall_back_to_linear_layout() {
  assert_eq!(
    spec_with(vec![]).flat_frequency_offsets(3),
    [-0.5, 0.0, 0.5]
  );
  assert_eq!(
    spec_with(vec![0.1, 0.2]).flat_frequency_offsets(3),
    [-0.5, 0.0, 0.5]
  );
  assert_eq!(spec_with(vec![]).flat_frequency_offsets(1), [0.0]);
}

#[test]
fn stored_offsets_are_used_when_length_matches() {
  assert_eq!(
    spec_with(vec![0.3, -0.2, 0.05]).flat_frequency_offsets(3),
    [0.3, -0.2, 0.05]
  );
}

/// Losowe odchylenia: w [−½, ½], a ostatnie to średnia pozostałych (więc i średnia wszystkich).
#[test]
fn random_offsets_end_with_the_mean_of_the_others() {
  let mut rng = StdRng::seed_from_u64(7);
  for types in [2, 3, 8, 64] {
    let offsets = random_frequency_offsets(types, &mut rng);
    assert_eq!(offsets.len(), types);
    assert!(offsets.iter().all(|o| (-0.5..=0.5).contains(o)));
    let (last, rest) = offsets.split_last().unwrap();
    let mean = rest.iter().sum::<f32>() / rest.len() as f32;
    assert!((last - mean).abs() < 1e-6, "T = {types}: {last} vs {mean}");
    let all = offsets.iter().sum::<f32>() / types as f32;
    assert!((all - last).abs() < 1e-5, "średnia wszystkich ≠ ostatni");
  }
}

#[test]
fn random_offsets_are_not_the_linear_layout() {
  let offsets = random_frequency_offsets(8, &mut StdRng::seed_from_u64(1));
  assert_ne!(offsets, spec_with(vec![]).flat_frequency_offsets(8));
}

#[test]
fn random_offsets_for_fewer_than_two_types_are_zero() {
  let mut rng = StdRng::seed_from_u64(1);
  assert_eq!(random_frequency_offsets(1, &mut rng), [0.0]);
  assert!(random_frequency_offsets(0, &mut rng).is_empty());
}

/// Bez zapisanych par (albo o złej długości) każda para jest neutralna: J = K = 1, α = 0.
#[test]
fn missing_phase_pairs_are_neutral() {
  let neutral = vec![[1.0, 1.0, 0.0, 0.0]; 9];
  assert_eq!(ParticleSpec::default().flat_phase_pairs(3), neutral);
  let wrong_length = ParticleSpec {
    phase_pairs: vec![PhasePair::default(); 4],
    ..ParticleSpec::default()
  };
  assert_eq!(wrong_length.flat_phase_pairs(3), neutral);
}

/// Zapisane pary trafiają do bufora w kolejności `[a * T + b]` jako (J, K, α, 0).
#[test]
fn stored_phase_pairs_are_flattened_in_order() {
  let pairs: Vec<PhasePair> = (0..4)
    .map(|i| PhasePair {
      j: i as f32,
      k: -(i as f32),
      lag: i as f32 / 4.0,
    })
    .collect();
  let spec = ParticleSpec {
    phase_pairs: pairs,
    ..ParticleSpec::default()
  };
  assert_eq!(
    spec.flat_phase_pairs(2),
    [
      [0.0, 0.0, 0.0, 0.0],
      [1.0, -1.0, 0.25, 0.0],
      [2.0, -2.0, 0.5, 0.0],
      [3.0, -3.0, 0.75, 0.0],
    ]
  );
}

/// Losowe pary: T² par w zakresach, a przesunięcia nie są antysymetryczne (interakcja niesymetryczna).
#[test]
fn random_phase_pairs_are_in_range_and_asymmetric() {
  let mut rng = StdRng::seed_from_u64(3);
  for types in [1, 2, 5, 16] {
    let pairs = random_phase_pairs(types, &mut rng);
    assert_eq!(pairs.len(), types * types);
    assert!(pairs.iter().all(|p| (-1.0..=1.0).contains(&p.j)));
    assert!(pairs.iter().all(|p| (-1.0..=1.0).contains(&p.k)));
    assert!(pairs.iter().all(|p| (0.0..1.0).contains(&p.lag)));
  }
  let pairs = random_phase_pairs(4, &mut rng);
  assert!(
    (0..4).any(|a| (0..4)
      .any(|b| { a != b && (pairs[a * 4 + b].lag + pairs[b * 4 + a].lag).rem_euclid(1.0) > 0.01 })),
    "α_ab ≠ −α_ba dla jakiejś pary"
  );
}
