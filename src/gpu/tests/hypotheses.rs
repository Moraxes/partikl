//! Testy hipotez o łańcuchach (plan `docs/observability/plan.md`, etap 4, punkt 1): odstępy jąder
//! wzdłuż łańcuchów, rozkład sił wzdłuż ich krawędzi (napięcie czy martwa strefa) i test cięcia
//! (usunięcie środkowego jądra i pomiar, czy sąsiedzi przerwy się cofają).
//!
//! Łańcuch: obiekt bez nawinięcia z co najmniej 4 jądrami i anizotropią > 0,9. Napięcie krawędzi
//! A–B: składowa siły z macierzy na A od B wzdłuż kierunku do B, na jedną cząstkę A, uśredniona z
//! obu końców (dodatnia: jądra się przyciągają, łańcuch jest napięty; ok. 0: martwa strefa).
//!
//! `CHAIN_RUNS` macierze (domyślnie `random3_s33,random3_s44`), `STRUCT_STEPS` (4000), wynik na stdout
//! i w `.artifacts/<CHAIN_OUT>` (domyślnie `structures/chains`).
//! `gate-run --resource cargo --resource gpu -- cargo test --release --quiet chain_hypotheses -- --ignored --nocapture`

use std::fmt::Write as _;

use super::force_split::attach_forces;
use super::macro_stats::{Grid, artifacts_dir, env_list, env_setup, matrices};
use super::structures::APP_WORLD;
use super::structures::{Variant, run_with_history};
use super::*;
use partikl_analysis::descriptors::describe_structures;
use partikl_analysis::{Analysis, Params, Snapshot, StructureKind, Torus, analyze};

/// Indeksy struktur-łańcuchów.
fn chains(a: &Analysis, snapshot: &Snapshot) -> Vec<usize> {
  describe_structures(a, snapshot)
    .iter()
    .filter(|d| {
      d.kind == StructureKind::Object && d.cores >= 4 && d.anisotropy.is_some_and(|x| x > 0.9)
    })
    .map(|d| d.structure as usize)
    .collect()
}

/// Środek członków (id) w stanie po id, po torusie.
fn centroid(state: &[GpuParticle], ids: &[u32], torus: Torus) -> [f64; 2] {
  let points: Vec<[f64; 2]> = ids
    .iter()
    .map(|&id| state[id as usize].pos.map(f64::from))
    .collect();
  torus.compact_center(points).unwrap()
}

#[test]
#[ignore = "test hipotez: uruchamiany ręcznie"]
fn chain_hypotheses() {
  let runs = {
    let list = env_list("CHAIN_RUNS");
    if list.is_empty() {
      vec!["random3_s33".to_string(), "random3_s44".to_string()]
    } else {
      list
    }
  };
  let out = std::env::var("CHAIN_OUT").unwrap_or_else(|_| "structures/chains".into());
  let dir = artifacts_dir(&out);
  std::fs::create_dir_all(&dir).unwrap();
  let last: u64 = std::env::var("STRUCT_STEPS").map_or(4000, |s| s.parse().unwrap());
  let params = Params::default();
  let variant = Variant::from_env();
  let mut edges_csv = String::from("matrix,dist,tension,separation,cohesion,alignment\n");
  let mut report = String::new();
  for (k, (name, types, spec)) in matrices().into_iter().enumerate() {
    if !runs.contains(&name) {
      continue;
    }
    let (options, spec) = env_setup(spec);
    let mut rng = StdRng::seed_from_u64(1000 + k as u64);
    let Some(mut harness) = variant.harness(options.clone(), spec.clone(), types, &mut rng) else {
      return;
    };
    let (snapshot, history) =
      run_with_history(&mut harness, types, variant.world, 0, last, &params);
    let mut a = analyze(&snapshot, &history, &params);
    // Stan po id (do lustra sił i cięcia).
    let mut state: Vec<GpuParticle> = (0..snapshot.len())
      .map(|i| GpuParticle {
        pos: snapshot.pos[i],
        vel: snapshot.vel[i],
        species: snapshot.species[i],
        id: snapshot.id[i],
      })
      .collect();
    state.sort_by_key(|p| p.id);
    let torus = snapshot.torus();
    let with_forces = variant.world == APP_WORLD;
    if with_forces {
      attach_forces(&spec, &state, &Grid::new(&state), &mut a);
    }
    let chain_ids = chains(&a, &snapshot);
    // Krawędzie RNG wewnątrz łańcuchów: odstęp i siły.
    let mut dists = Vec::new();
    for e in &a.graphs.rng {
      let (ca, cb) = (a.classes[e.a as usize], a.classes[e.b as usize]);
      let in_chain = |c: partikl_analysis::CoreClass| match c {
        partikl_analysis::CoreClass::Object(s) => chain_ids.contains(&(s as usize)),
        _ => false,
      };
      if !(in_chain(ca) && ca == cb) {
        continue;
      }
      dists.push(e.dist);
      let bond = a.bonds.iter().find(|b| b.edge.a == e.a && b.edge.b == e.b);
      let Some(forces) = bond.and_then(|b| b.forces) else {
        writeln!(edges_csv, "{name},{:.3},,,,", e.dist).unwrap();
        continue;
      };
      let (pa, pb) = (
        a.cores.cores[e.a as usize].center,
        a.cores.cores[e.b as usize].center,
      );
      let d = torus.delta_through(pa, pb, e.image);
      let len = d[0].hypot(d[1]);
      let u = [d[0] / len, d[1] / len];
      let (na, nb) = (
        a.cores.cores[e.a as usize].members.len() as f64,
        a.cores.cores[e.b as usize].members.len() as f64,
      );
      // Składowa wzdłuż kierunku do drugiego końca, na cząstkę, średnia z obu końców.
      let along = |f_a: [f64; 2], f_b: [f64; 2]| {
        0.5 * ((f_a[0] * u[0] + f_a[1] * u[1]) / na - (f_b[0] * u[0] + f_b[1] * u[1]) / nb)
      };
      writeln!(
        edges_csv,
        "{name},{:.3},{:.3},{:.3},{:.3},{:.3}",
        e.dist,
        along(forces.on_a.matrix, forces.on_b.matrix),
        along(forces.on_a.separation, forces.on_b.separation),
        along(forces.on_a.cohesion, forces.on_b.cohesion),
        along(forces.on_a.alignment, forces.on_b.alignment),
      )
      .unwrap();
    }
    dists.sort_by(f64::total_cmp);
    let q = |p: f64| {
      dists
        .get(((dists.len().max(1) - 1) as f64 * p) as usize)
        .copied()
        .unwrap_or(f64::NAN)
    };
    writeln!(
      report,
      "{name}: łańcuchów {}, krawędzi {}, odstęp q10/q50/q90 {:.1}/{:.1}/{:.1}, poniżej 20: {:.0}%",
      chain_ids.len(),
      dists.len(),
      q(0.1),
      q(0.5),
      q(0.9),
      100.0 * dists.iter().filter(|&&d| d < 20.0).count() as f64 / dists.len().max(1) as f64
    )
    .unwrap();

    // Test cięcia: najdłuższy łańcuch, jądro środkowe o dwóch sąsiadach w RNG.
    let Some(&longest) = chain_ids
      .iter()
      .max_by_key(|&&s| a.structures[s].cores.len())
    else {
      continue;
    };
    let structure = &a.structures[longest];
    let neighbours = |c: u32| -> Vec<u32> {
      a.graphs
        .rng
        .iter()
        .filter_map(|e| {
          if e.a == c {
            Some(e.b)
          } else if e.b == c {
            Some(e.a)
          } else {
            None
          }
        })
        .filter(|n| structure.cores.binary_search(n).is_ok())
        .collect()
    };
    let center = torus
      .compact_center(
        structure
          .cores
          .iter()
          .map(|&c| a.cores.cores[c as usize].center),
      )
      .unwrap();
    let Some(&middle) = structure
      .cores
      .iter()
      .filter(|&&c| neighbours(c).len() == 2)
      .min_by(|&&x, &&y| {
        torus
          .dist(a.cores.cores[x as usize].center, center)
          .total_cmp(&torus.dist(a.cores.cores[y as usize].center, center))
      })
    else {
      continue;
    };
    let [n1, n2] = neighbours(middle)[..] else {
      continue;
    };
    let members = |c: u32| a.cores.cores[c as usize].members.clone();
    let (m1, m2) = (members(n1), members(n2));
    let gap = |state: &[GpuParticle], m1: &[u32], m2: &[u32]| {
      torus.dist(centroid(state, m1, torus), centroid(state, m2, torus))
    };
    let before = gap(&state, &m1, &m2);
    // Kontrola: bez cięcia.
    let control = harness.run(300);
    let control_gap = gap(&control, &m1, &m2);
    // Cięcie: bez cząstek środkowego jądra, nowe id ciągłe.
    let removed: std::collections::HashSet<u32> = members(middle).into_iter().collect();
    let mut remap = vec![u32::MAX; state.len()];
    let mut cut_state = Vec::new();
    for p in &state {
      if !removed.contains(&p.id) {
        remap[p.id as usize] = cut_state.len() as u32;
        cut_state.push(GpuParticle {
          id: cut_state.len() as u32,
          ..*p
        });
      }
    }
    drop(harness);
    let Some(mut cut) = Harness::new(options, spec, cut_state, variant.world) else {
      return;
    };
    if variant.no_sampling {
      cut.set_max_candidates(u32::MAX / 2);
    }
    let after = cut.run(300);
    let mapped = |m: &[u32]| m.iter().map(|&id| remap[id as usize]).collect::<Vec<_>>();
    let cut_gap = gap(&after, &mapped(&m1), &mapped(&m2));
    writeln!(
      report,
      "  cięcie łańcucha {} jąder: przerwa między sąsiadami usuniętego {:.1} → po 3 s {:.1} \
       (bez cięcia {:.1})",
      structure.cores.len(),
      before,
      cut_gap,
      control_gap
    )
    .unwrap();
  }
  print!("{report}");
  std::fs::write(dir.join("edges.csv"), edges_csv).unwrap();
  std::fs::write(dir.join("report.txt"), report).unwrap();
}
