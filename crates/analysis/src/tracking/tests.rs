use std::ops::Range;

use super::*;
use crate::cores::find_cores;
use crate::synth::{self, STEP};

fn ids(range: Range<u32>) -> Vec<u32> {
  range.collect()
}

fn run(prev: &[Vec<u32>], next: &[Vec<u32>]) -> Tracking {
  let a: Vec<&[u32]> = prev.iter().map(Vec::as_slice).collect();
  let b: Vec<&[u32]> = next.iter().map(Vec::as_slice).collect();
  match_members(&a, &b, 0.5)
}

/// Dopasowanie jest wzajemnie jednoznaczne.
fn assert_one_to_one(t: &Tracking) {
  for (p, n) in t.forward.iter().enumerate() {
    if let Some(n) = n {
      assert_eq!(t.backward[*n as usize], Some(p as u32));
    } else {
      assert_eq!(t.jaccard[p], 0.0);
    }
  }
  assert_eq!(
    t.forward.iter().flatten().count(),
    t.backward.iter().flatten().count()
  );
}

#[test]
fn same_groups_in_other_order() {
  let t = run(&[ids(0..10), ids(10..20)], &[ids(10..21), ids(0..9)]);
  assert_one_to_one(&t);
  assert_eq!(t.forward, [Some(1), Some(0)]);
  assert_eq!(t.jaccard, [0.9, 10.0 / 11.0]);
  assert!(t.events.is_empty(), "{:?}", t.events);
}

#[test]
fn birth_and_death() {
  let t = run(&[ids(0..10), ids(10..20)], &[ids(0..10), ids(30..40)]);
  assert_one_to_one(&t);
  assert_eq!(t.forward, [Some(0), None]);
  assert_eq!(
    t.events,
    [Event::Birth { next: 1 }, Event::Death { prev: 1 }]
  );
}

#[test]
fn empty_sides() {
  assert_eq!(run(&[], &[]), Tracking::default());
  assert_eq!(run(&[], &[ids(0..3)]).events, [Event::Birth { next: 0 }]);
  assert_eq!(run(&[ids(0..3)], &[]).events, [Event::Death { prev: 0 }]);
}

#[test]
fn threshold_is_inclusive() {
  // J = 10 / 20.
  let t = run(&[ids(0..10)], &[ids(0..20)]);
  assert_eq!(t.forward, [Some(0)]);
  assert_eq!(t.jaccard, [0.5]);
  assert!(t.events.is_empty());
  // J = 10 / 21: za mało, to inna grupa.
  let t = run(&[ids(0..10)], &[ids(0..21)]);
  assert_eq!(
    t.events,
    [Event::Birth { next: 0 }, Event::Death { prev: 0 }]
  );
}

#[test]
fn greedy_takes_the_best_pair_first() {
  // Przy niskim progu obie poprzedniczki pasują do `next[0]`; wygrywa większe J.
  let prev = [ids(0..4), ids(4..20)];
  let next = [ids(0..20), ids(20..22)];
  let a: Vec<&[u32]> = prev.iter().map(Vec::as_slice).collect();
  let b: Vec<&[u32]> = next.iter().map(Vec::as_slice).collect();
  let t = match_members(&a, &b, 0.1);
  assert_one_to_one(&t);
  assert_eq!(t.forward, [None, Some(0)]);
  assert_eq!(
    t.events,
    [
      Event::Merge {
        from: vec![0, 1],
        into: 0
      },
      Event::Birth { next: 1 },
    ]
  );
}

#[test]
fn merge() {
  let t = run(
    &[ids(0..30), ids(30..40), ids(40..50)],
    &[ids(0..40), ids(40..50)],
  );
  assert_one_to_one(&t);
  assert_eq!(t.forward, [Some(0), None, Some(1)]);
  assert_eq!(
    t.events,
    [Event::Merge {
      from: vec![0, 1],
      into: 0
    }]
  );
}

#[test]
fn merge_of_three_without_a_pair() {
  let t = run(&[ids(0..10), ids(10..20), ids(20..30)], &[ids(0..30)]);
  assert_eq!(t.forward, [None; 3]);
  assert_eq!(
    t.events,
    [Event::Merge {
      from: vec![0, 1, 2],
      into: 0
    }]
  );
}

#[test]
fn split() {
  let t = run(&[ids(0..40)], &[ids(0..10), ids(10..40)]);
  assert_one_to_one(&t);
  assert_eq!(t.forward, [Some(1)]);
  assert_eq!(
    t.events,
    [Event::Split {
      from: 0,
      into: vec![0, 1]
    }]
  );
  // Równe połowy: para z pierwszą, bez narodzin drugiej.
  let t = run(&[ids(0..40)], &[ids(0..20), ids(20..40)]);
  assert_eq!(t.forward, [Some(0)]);
  assert_eq!(t.events.len(), 1);
}

#[test]
fn exact_half_is_not_a_majority() {
  // `next[1]` ma tylko połowę członków z `prev[0]`.
  let t = run(&[ids(0..20)], &[ids(0..14), ids(14..26)]);
  assert_eq!(t.events, [Event::Birth { next: 1 }]);
}

const TORUS: Torus = Torus {
  size: [200.0, 100.0],
};

fn core(members: Range<u32>, center: [f64; 2], vel: [f64; 2]) -> Core {
  Core {
    members: members.collect(),
    center,
    vel,
    composition: vec![0],
    radius: 2.0,
  }
}

#[test]
fn full_exchange_is_matched_by_predicted_position() {
  let params = Params::default();
  // Przez szew: 95 + 40·0,5 = 115, czyli −85.
  let prev = [core(0..20, [95.0, 0.0], [40.0, 0.0])];
  let next = [
    core(100..120, [95.0, 0.0], [40.0, 0.0]),
    core(200..220, [-84.0, 1.0], [40.0, 0.0]),
  ];
  let t = match_cores(&prev, &next, 0.5, TORUS, &params);
  assert_one_to_one(&t);
  assert_eq!(t.forward, [Some(1)]);
  assert_eq!(t.jaccard, [0.0]);
  assert_eq!(t.events, [Event::Birth { next: 0 }]);
  // Poza promieniem `eps + radius`: inne jądro.
  let next = [core(200..220, [-77.5, 0.0], [0.0; 2])];
  let t = match_cores(&prev, &next, 0.5, TORUS, &params);
  assert_eq!(
    t.events,
    [Event::Birth { next: 0 }, Event::Death { prev: 0 }]
  );
}

#[test]
fn members_take_precedence_over_position() {
  let params = Params::default();
  let prev = [
    core(0..20, [0.0; 2], [0.0; 2]),
    core(20..40, [50.0, 0.0], [0.0; 2]),
  ];
  // Jądra zamieniły się miejscami; decydują członkowie.
  let next = [
    core(0..20, [50.0, 0.0], [0.0; 2]),
    core(20..40, [0.0; 2], [0.0; 2]),
  ];
  let t = match_cores(&prev, &next, 0.0, TORUS, &params);
  assert_eq!(t.forward, [Some(0), Some(1)]);
  assert_eq!(t.jaccard, [1.0, 1.0]);
  assert!(t.events.is_empty());
}

#[test]
fn fast_growth_keeps_identity_with_actual_jaccard() {
  let params = Params::default();
  let prev = [core(0..10, [0.0; 2], [0.0; 2])];
  let next = [core(0..40, [1.0, 0.0], [0.0; 2])];
  let t = match_cores(&prev, &next, 0.25, TORUS, &params);
  assert_eq!(t.forward, [Some(0)]);
  assert_eq!(t.jaccard, [0.25]);
  assert!(t.events.is_empty());
}

#[test]
fn merged_core_is_not_matched_to_a_newcomer() {
  let params = Params::default();
  let prev = [
    core(0..30, [0.0; 2], [0.0; 2]),
    core(30..40, [20.0, 0.0], [0.0; 2]),
  ];
  // Druga wpadła w pierwszą, a w jej miejscu powstała nowa.
  let next = [
    core(0..40, [0.0; 2], [0.0; 2]),
    core(50..60, [20.0, 0.0], [0.0; 2]),
  ];
  let t = match_cores(&prev, &next, 0.0, TORUS, &params);
  assert_eq!(t.forward, [Some(0), None]);
  assert_eq!(
    t.events,
    [
      Event::Merge {
        from: vec![0, 1],
        into: 0
      },
      Event::Birth { next: 1 },
    ]
  );
}

#[test]
fn synthetic_flock_and_vortex_are_followed() {
  let params = Params::default();
  for (scene, steps) in [(synth::flock(), 10), (synth::vortex(), 20)] {
    let a = scene.snapshot(STEP, &params);
    let b = scene.snapshot(STEP + steps, &params);
    let (x, y) = (find_cores(&a, &params), find_cores(&b, &params));
    let elapsed = steps as f64 * params.dt;
    let t = match_cores(&x.cores, &y.cores, elapsed, a.torus(), &params);
    assert_one_to_one(&t);
    assert!(t.events.is_empty(), "{:?}", t.events);
    assert!(t.jaccard.iter().all(|&j| j > 0.8), "{:?}", t.jaccard);

    // Całkowita wymiana członków (id przesunięte poza dotychczasowe): zostaje położenie.
    let mut other = y.cores.clone();
    for c in &mut other {
      for id in &mut c.members {
        *id += a.len() as u32;
      }
    }
    let moved = match_cores(&x.cores, &other, elapsed, a.torus(), &params);
    assert_eq!(moved.forward, t.forward);
    assert!(moved.events.is_empty(), "{:?}", moved.events);
  }
}
