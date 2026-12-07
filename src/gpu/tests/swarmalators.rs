use super::*;
use crate::gpu::headless::Offscreen;
use std::path::PathBuf;

/// Liczba cząstek testów fizyki faz (skala, na której liczy się zachowanie).
const N: usize = 100_000;
/// Bok komórki lokalnego parametru porządku (mniej niż `vision_radius`, więc w komórce sąsiedzi).
const ORDER_CELL: f32 = 20.0;

fn rules() -> RuleSource {
  RuleSource::File(
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/gpu/shaders/rules/swarmalators.wesl"),
  )
}

/// Bez sił z macierzy (cząstki prawie stoją), sprzężenie faz `coupling` i częstość własna `omega`.
fn phase_spec(coupling: f32, omega: f32) -> ParticleSpec {
  let mut spec = zero_forces(spec(&mut StdRng::seed_from_u64(5), 3));
  spec.params.phase_coupling = coupling;
  spec.params.natural_frequency = omega;
  spec
}

fn harness(spec: ParticleSpec) -> Option<Harness> {
  let particles = random_particles(&mut StdRng::seed_from_u64(6), N, 3);
  Harness::with_rules(rules(), SimOptions::default(), spec, particles, WORLD)
}

/// Lokalny parametr porządku: średnia po komórkach `ORDER_CELL` (ważona liczbą cząstek) z
/// |⟨e^{2πiθ}⟩| w komórce. Przy losowych fazach ok. 1/√n komórki, przy synchronizacji bliski 1.
fn local_order(state: &[GpuParticle], phases: &[f32]) -> f32 {
  let cols = (WORLD.x / ORDER_CELL).ceil() as usize;
  let rows = (WORLD.y / ORDER_CELL).ceil() as usize;
  let mut sums = vec![(0.0f64, 0.0f64, 0u32); cols * rows];
  for (p, &phase) in state.iter().zip(phases) {
    let x = (((p.pos[0] + WORLD.x / 2.0) / ORDER_CELL) as usize).min(cols - 1);
    let y = (((p.pos[1] + WORLD.y / 2.0) / ORDER_CELL) as usize).min(rows - 1);
    let angle = std::f64::consts::TAU * phase as f64;
    let cell = &mut sums[y * cols + x];
    cell.0 += angle.cos();
    cell.1 += angle.sin();
    cell.2 += 1;
  }
  let total: f64 = sums.iter().map(|(c, s, _)| c.hypot(*s)).sum();
  (total / state.len() as f64) as f32
}

/// Faza startuje losowo z [0, 1) (`init=random`), a nie od zera.
#[test]
fn phases_start_random() {
  let Some(mut harness) = harness(phase_spec(0.0, 0.0)) else {
    return;
  };
  let (_, phases) = harness.run_with_model::<f32>(0);
  assert_eq!(phases.len(), N);
  assert!(phases.iter().all(|p| (0.0..1.0).contains(p)));
  let mean = phases.iter().sum::<f32>() / N as f32;
  let (low, high) = (
    phases.iter().filter(|&&p| p < 0.1).count(),
    phases.iter().filter(|&&p| p > 0.9).count(),
  );
  assert!(
    (0.4..0.6).contains(&mean) && low > N / 20 && high > N / 20,
    "fazy nie są rozłożone na [0, 1): średnia {mean}, <0.1: {low}, >0.9: {high}"
  );
}

/// Bez sprzężenia faza biegnie z częstością własną: po 1 s przy ω = 0.25 obr/s przesuwa się o 1/4.
#[test]
fn phase_advances_with_natural_frequency() {
  let Some(mut harness) = harness(phase_spec(0.0, 0.25)) else {
    return;
  };
  let (_, before) = harness.run_with_model::<f32>(0);
  let steps = (1.0 / DELTA_TIME).round() as u64;
  let (_, after) = harness.run_with_model::<f32>(steps);
  for (i, (a, b)) in after.iter().zip(&before).enumerate() {
    let shift = (a - b).rem_euclid(1.0);
    assert!(
      (shift - 0.25).abs() < 1e-3,
      "cząstka {i}: przesunięcie fazy {shift}, oczekiwane 0.25"
    );
  }
}

/// Dodatnie sprzężenie synchronizuje sąsiadów (lokalny porządek rośnie wyraźnie), ujemne nie.
#[test]
fn coupling_sign_decides_local_synchrony() {
  let steps = 300;
  let mut orders = Vec::new();
  for coupling in [5.0, -5.0] {
    let Some(mut harness) = harness(phase_spec(coupling, 0.0)) else {
      return;
    };
    let (state, phases) = harness.run_with_model::<f32>(0);
    let start = local_order(&state, &phases);
    let (state, phases) = harness.run_with_model::<f32>(steps);
    assert_invariants(&state, WORLD, "swarmalatory");
    orders.push((coupling, start, local_order(&state, &phases)));
    drop(harness);
  }
  let [(_, sync_start, sync_end), (_, async_start, async_end)] = orders[..] else {
    unreachable!()
  };
  assert!(
    sync_start < 0.2 && async_start < 0.2,
    "losowe fazy na starcie powinny dać niski porządek: {orders:?}"
  );
  assert!(
    sync_end > 0.7,
    "K > 0 powinno zsynchronizować sąsiadów: {orders:?}"
  );
  assert!(
    async_end < 0.2,
    "K < 0 nie powinno synchronizować: {orders:?}"
  );
}

/// Losowanie faz (P, R) daje od nowa losowe fazy i nowe parametry faz, bez ruszania pozycji
/// cząstek i macierzy: po synchronizacji (wszystkie fazy zero) fazy znów pokrywają [0, 1).
#[test]
fn reroll_phases_randomizes_phases_and_keeps_particles() {
  let Some(mut harness) = harness(phase_spec(0.0, 0.0)) else {
    return;
  };
  harness.set_model(vec![0.0f32; N]);
  let (before, zeros) = harness.run_with_model::<f32>(0);
  assert!(zeros.iter().all(|&p| p == 0.0));
  let epoch = harness.world().resource::<GpuSim>().state_epoch;
  let spec = harness.world().resource::<ParticleSpec>().clone();
  harness.world().write_message(RerollPhases);
  let (after, phases) = harness.run_with_model::<f32>(0);
  assert_eq!(after, before, "pozycje cząstek bez zmian");
  assert_eq!(harness.world().resource::<GpuSim>().state_epoch, epoch);
  let rolled = harness.world().resource::<ParticleSpec>();
  assert_eq!(rolled.flat_matrix(), spec.flat_matrix());
  assert_ne!(
    (rolled.params.phase_attraction, rolled.params.phase_coupling),
    (spec.params.phase_attraction, spec.params.phase_coupling)
  );
  let low = phases.iter().filter(|&&p| p < 0.25).count();
  let high = phases.iter().filter(|&&p| p >= 0.75).count();
  assert!(
    phases.iter().all(|p| (0.0..1.0).contains(p)) && low > N / 8 && high > N / 8,
    "fazy po losowaniu nie pokrywają [0, 1): <0.25: {low}, >=0.75: {high}"
  );
}

/// Z `//@hue` cząstki mają kolor z fazy: na obrazie są odcienie z całego koła barw, choć
/// gatunek jest jeden (paleta testowa jest biała).
#[test]
fn hue_comes_from_phase() {
  let world = Vec2::new(200.0, 120.0);
  let particles = initial_particles(2_000, 1, world, &mut StdRng::seed_from_u64(8));
  let spec = zero_forces(spec(&mut StdRng::seed_from_u64(1), 1));
  let size = (world * 2.0).as_uvec2();
  let Some(mut harness) = Harness::with_rules_render(
    rules(),
    SimOptions::default(),
    spec,
    particles,
    world,
    Offscreen {
      size,
      quality: RenderQuality::default(),
      app_colors: false,
      real_time: false,
    },
  ) else {
    return;
  };
  for _ in 0..6 {
    harness.update();
  }
  let pixels = harness.target_pixels();
  // Odcienie wyraźnie kolorowych pikseli w 12 przedziałach koła barw.
  let mut bins = [0u32; 12];
  for px in pixels.as_chunks::<4>().0 {
    let c = Vec3::new(px[0] as f32, px[1] as f32, px[2] as f32) / 255.0;
    let color = Color::srgb(c.x, c.y, c.z);
    let hsv = Hsva::from(color);
    if hsv.value > 0.3 && hsv.saturation > 0.3 {
      bins[((hsv.hue / 30.0) as usize).min(11)] += 1;
    }
  }
  assert!(
    bins.iter().filter(|&&b| b > 20).count() >= 10,
    "za mało odcieni na obrazie: {bins:?}"
  );
}

/// Bufor modelu: losowe są tylko pola `init=random`, reszta słów to zero.
#[test]
fn model_words_randomize_only_marked_fields() {
  let schema =
    RuleSchema::parse("//@field n: u32\n//@field phase: f32 shared init=random\n//@field v: vec2f")
      .unwrap();
  // u32 (słowo 0), phase (1), vec2f (2..4): 4 słowa na cząstkę.
  let words = model_words(1000, &schema, &mut StdRng::seed_from_u64(3));
  assert_eq!(words.len(), 4000);
  let phases: Vec<f32> = words
    .as_chunks::<4>()
    .0
    .iter()
    .map(|w| f32::from_bits(w[1]))
    .collect();
  assert!(phases.iter().all(|p| (0.0..1.0).contains(p)));
  assert!(phases.iter().any(|&p| p > 0.5) && phases.iter().any(|&p| p < 0.5));
  assert!(
    words
      .as_chunks::<4>()
      .0
      .iter()
      .all(|w| w[0] == 0 && w[2] == 0 && w[3] == 0)
  );
  assert_eq!(
    model_words(5, &RuleSchema::default(), &mut StdRng::seed_from_u64(3)),
    [0]
  );
}

/// Klatki nastaw swarmalatorów do obejrzenia (bez okna): świat i obraz jak ekran aplikacji
/// (1512×982), 100k cząstek, kolory z fazy. Dla każdej nastawy i macierzy (z aplikacji, ziarno 1,
/// oraz jednolite przyciąganie) obraz PPM po `SWARM_SECONDS` (20) sekundach symulacji.
///
/// `SWARM_OUT=/tmp/swarm gate-run --resource cargo --resource gpu -- cargo test --release swarmalator_frames -- --ignored --nocapture`
#[test]
#[ignore]
fn swarmalator_frames() {
  use std::io::Write as _;
  let Ok(out) = std::env::var("SWARM_OUT") else {
    eprintln!("SWARM_OUT nie ustawione, pomijam");
    return;
  };
  let out = PathBuf::from(out);
  std::fs::create_dir_all(&out).unwrap();
  let seconds: u64 = std::env::var("SWARM_SECONDS").map_or(20, |s| s.parse().unwrap());
  let size = UVec2::new(1512, 982);
  let world = size.as_vec2();
  // (nazwa, J, K, rozrzut ω)
  let presets = [
    ("sync", 1.0, 1.0, 0.0),
    ("async", 1.0, -1.0, 0.0),
    ("phase_wave", 1.0, 0.0, 0.0),
    ("splintered", 1.0, -0.1, 0.0),
    ("active", 1.0, -0.75, 0.5),
  ];
  let types = 3;
  let app = crate::loading::generate_particle_spec(&mut StdRng::seed_from_u64(1), types);
  let mut uniform = app.clone();
  for row in &mut uniform.interactions {
    row.force_coeffs.iter_mut().for_each(|c| *c = 300.0);
  }
  for (matrix, base) in [("app", &app), ("uniform", &uniform)] {
    for (name, j, k, spread) in presets {
      let mut spec = base.clone();
      spec.params.phase_attraction = j;
      spec.params.phase_coupling = k;
      spec.params.frequency_spread = spread;
      let particles = initial_particles(100_000, types, world, &mut StdRng::seed_from_u64(2));
      let Some(mut harness) = Harness::with_rules_render(
        rules(),
        SimOptions::default(),
        spec,
        particles,
        world,
        Offscreen {
          size,
          quality: RenderQuality::default(),
          app_colors: true,
          real_time: false,
        },
      ) else {
        eprintln!("brak GPU, pomijam");
        return;
      };
      for _ in 0..6 {
        harness.update();
      }
      harness.step(seconds * (1.0 / DELTA_TIME).round() as u64);
      let pixels = harness.target_pixels();
      let path = out.join(format!("{matrix}-{name}.ppm"));
      let mut file = std::fs::File::create(&path).unwrap();
      write!(file, "P6\n{} {}\n255\n", size.x, size.y).unwrap();
      let rgb: Vec<u8> = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|px| [px[0], px[1], px[2]])
        .collect();
      file.write_all(&rgb).unwrap();
      eprintln!("{}", path.display());
    }
  }
}
