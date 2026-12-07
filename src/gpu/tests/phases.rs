use super::*;
use crate::gpu::headless::Offscreen;
use std::path::PathBuf;

/// Liczba cząstek testów fizyki faz (skala, na której liczy się zachowanie).
const N: usize = 100_000;
/// Bok komórki lokalnego parametru porządku (mniej niż `vision_radius`, więc w komórce sąsiedzi).
const ORDER_CELL: f32 = 20.0;
/// Próg „wyraźnie dodatniego” ⟨cos Δθ⟩ bliskich sąsiadów po sortowaniu fazą (zmierzone po 10 s:
/// ok. 0.89 z `kernel=paper`, 0.93 z `shell`; na starcie ok. 0).
const PHASE_SORTED: f64 = 0.5;

fn rules() -> RuleSource {
  RuleSource::Builtin
}

/// Bez wyrównania i spójności stada: zostają siły macierzy, separacja i faza (stany z pracy
/// O'Keeffe'a).
fn without_flock(mut spec: ParticleSpec) -> ParticleSpec {
  spec.params.alignment_rate = 0.0;
  spec.params.cohesion_stiffness = 0.0;
  spec
}

/// Bez sił z macierzy (cząstki prawie stoją), sprzężenie faz `coupling` i częstość własna `omega`.
fn phase_spec(coupling: f32, omega: f32) -> ParticleSpec {
  let mut spec = without_flock(zero_forces(spec(&mut StdRng::seed_from_u64(5), 3)));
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
    assert_invariants(&state, WORLD, "fazy");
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

/// Świat jak ekran aplikacji (progi struktur kalibrowane przy nim).
const APP_WORLD: Vec2 = Vec2::new(1512.0, 982.0);
/// Promień „bliskich sąsiadów” w mierze sortowania faz.
const CLOSE: f32 = 10.0;

/// Jeden gatunek przyciągający się współczynnikiem 300, człon fazowy J = 2, bez sprzężenia faz
/// (K = 0): o ruchu decyduje różnica faz, a fazy się nie zmieniają.
fn phase_sorting_spec() -> ParticleSpec {
  let mut spec = without_flock(spec(&mut StdRng::seed_from_u64(5), 1));
  spec.interactions[0].force_coeffs[0] = 300.0;
  spec.params.phase_attraction = 2.0;
  spec.params.phase_coupling = 0.0;
  spec
}

fn app_world_harness(spec: ParticleSpec, kernel: &str) -> Option<Harness> {
  let particles = initial_particles(N, 1, APP_WORLD, &mut StdRng::seed_from_u64(6));
  let options = SimOptions::default().with("kernel", kernel);
  Harness::with_rules(rules(), options, spec, particles, APP_WORLD)
}

/// Średnie cos 2πΔθ po parach bliższych niż `CLOSE` (po torusie świata `world`) i liczba par.
fn close_pair_phase_alignment(state: &[GpuParticle], phases: &[f32], world: Vec2) -> (f64, usize) {
  let cols = (world.x / CLOSE).floor() as usize;
  let rows = (world.y / CLOSE).floor() as usize;
  let cell_of = |pos: [f32; 2]| {
    let x = (((pos[0] + world.x / 2.0) / world.x * cols as f32) as usize).min(cols - 1);
    let y = (((pos[1] + world.y / 2.0) / world.y * rows as f32) as usize).min(rows - 1);
    (x, y)
  };
  let mut cells = vec![Vec::new(); cols * rows];
  for (i, p) in state.iter().enumerate() {
    let (x, y) = cell_of(p.pos);
    cells[y * cols + x].push(i);
  }
  let (mut sum, mut pairs) = (0.0f64, 0usize);
  for (i, p) in state.iter().enumerate() {
    let (x, y) = cell_of(p.pos);
    for dy in [rows - 1, 0, 1] {
      for dx in [cols - 1, 0, 1] {
        for &j in &cells[(y + dy) % rows * cols + (x + dx) % cols] {
          if j <= i {
            continue;
          }
          let q = state[j].pos;
          let mut d = Vec2::new(q[0] - p.pos[0], q[1] - p.pos[1]);
          d.x -= world.x * (d.x / world.x).round();
          d.y -= world.y * (d.y / world.y).round();
          if d.length_squared() < CLOSE * CLOSE {
            sum += (std::f64::consts::TAU * (phases[j] - phases[i]) as f64).cos();
            pairs += 1;
          }
        }
      }
    }
  }
  (sum / pairs.max(1) as f64, pairs)
}

/// Faza sortuje położenie: przy J = 2 i K = 0 cząstki o podobnych fazach zbliżają się, więc bliscy
/// sąsiedzi (< 10) mają po ok. 10 s średnie cos Δθ wyraźnie dodatnie, a na starcie bliskie 0.
/// Sprawdzane dla `kernel=paper`; dla `shell` tylko raport (`--nocapture`).
#[test]
fn phase_term_sorts_neighbours_by_phase() {
  let steps = (10.0 / DELTA_TIME).round() as u64;
  for kernel in ["paper", "shell"] {
    let Some(mut harness) = app_world_harness(phase_sorting_spec(), kernel) else {
      return;
    };
    let (state, phases) = harness.run_with_model::<f32>(0);
    let (start, start_pairs) = close_pair_phase_alignment(&state, &phases, APP_WORLD);
    let (state, phases) = harness.run_with_model::<f32>(steps);
    assert_invariants(&state, APP_WORLD, kernel);
    let (end, end_pairs) = close_pair_phase_alignment(&state, &phases, APP_WORLD);
    eprintln!(
      "kernel={kernel}: ⟨cos Δθ⟩ bliskich par {start:.3} ({start_pairs} par) → {end:.3} ({end_pairs} par)"
    );
    if kernel == "paper" {
      assert!(
        start.abs() < 0.05,
        "losowe fazy na starcie: ⟨cos Δθ⟩ = {start}"
      );
      assert!(
        end > PHASE_SORTED,
        "kernel=paper: faza nie posortowała sąsiadów, ⟨cos Δθ⟩ = {end}"
      );
    }
    drop(harness);
  }
}

/// `kernel=paper` kompiluje się i przy macierzy z aplikacji, J = 1, K = −0.75 i rozrzucie
/// częstości (nastawa „aktywna”) zachowuje niezmienniki stanu.
#[test]
fn paper_kernel_keeps_invariants() {
  let mut spec = without_flock(crate::loading::generate_particle_spec(
    &mut StdRng::seed_from_u64(1),
    3,
  ));
  spec.params.phase_attraction = 1.0;
  spec.params.phase_coupling = -0.75;
  spec.params.frequency_spread = 0.5;
  let particles = initial_particles(N, 3, APP_WORLD, &mut StdRng::seed_from_u64(2));
  let options = SimOptions::default().with("kernel", "paper");
  let Some(mut harness) = Harness::with_rules(rules(), options, spec, particles, APP_WORLD) else {
    return;
  };
  for _ in 0..3 {
    let (state, phases) = harness.run_with_model::<f32>(100);
    assert_invariants(&state, APP_WORLD, "kernel=paper");
    assert!(phases.iter().all(|p| (0.0..1.0).contains(p)));
  }
}

/// Losowanie wartości faz (Y) daje od nowa losowe fazy, bez ruszania pozycji cząstek, macierzy
/// i parametrów faz: po synchronizacji (wszystkie fazy zero) fazy znów pokrywają [0, 1).
#[test]
fn reroll_phase_values_randomizes_phases_and_keeps_particles() {
  let Some(mut harness) = harness(phase_spec(0.0, 0.0)) else {
    return;
  };
  harness.set_model(vec![0.0f32; N]);
  let (before, zeros) = harness.run_with_model::<f32>(0);
  assert!(zeros.iter().all(|&p| p == 0.0));
  let epoch = harness.world().resource::<GpuSim>().state_epoch;
  let spec = harness.world().resource::<ParticleSpec>().clone();
  harness
    .world()
    .write_message(RerollPhaseValues { zero: false });
  let (after, phases) = harness.run_with_model::<f32>(0);
  assert_eq!(after, before, "pozycje cząstek bez zmian");
  assert_eq!(harness.world().resource::<GpuSim>().state_epoch, epoch);
  let rolled = harness.world().resource::<ParticleSpec>();
  assert_eq!(rolled.flat_matrix(), spec.flat_matrix());
  assert_eq!(rolled.params, spec.params, "parametry faz bez zmian");
  let low = phases.iter().filter(|&&p| p < 0.25).count();
  let high = phases.iter().filter(|&&p| p >= 0.75).count();
  assert!(
    phases.iter().all(|p| (0.0..1.0).contains(p)) && low > N / 8 && high > N / 8,
    "fazy po losowaniu nie pokrywają [0, 1): <0.25: {low}, >=0.75: {high}"
  );
}

/// Ctrl+Y: wszystkie fazy na zero, pozycje cząstek bez zmian.
#[test]
fn zero_phase_values_zero_every_phase_and_keep_particles() {
  let Some(mut harness) = harness(phase_spec(0.0, 0.0)) else {
    return;
  };
  let (before, phases) = harness.run_with_model::<f32>(0);
  assert!(phases.iter().any(|&p| p != 0.0), "fazy startują losowo");
  harness
    .world()
    .write_message(RerollPhaseValues { zero: true });
  let (after, phases) = harness.run_with_model::<f32>(0);
  assert_eq!(after, before, "pozycje cząstek bez zmian");
  assert!(phases.iter().all(|&p| p == 0.0));
}

/// Z `//@hue` kolor gatunku jest przesuwany fazą: cząstki jednego gatunku z różnymi fazami mają
/// różne kolory, a każdy kolor zostaje bliżej koloru własnego gatunku niż innych gatunków.
/// Jakościowo: bez wartości kolorów, tylko porównania.
#[test]
fn hue_shifts_species_colour_by_phase() {
  const TYPES: usize = 3;
  const PHASES: usize = 8;
  let world = Vec2::new(200.0, 120.0);
  // Nieruchome cząstki w siatce: wiersz to gatunek, kolumna to faza; środek cząstki to jej piksel.
  let mut particles = Vec::new();
  let mut phases = Vec::new();
  let mut cells = Vec::new();
  for species in 0..TYPES {
    for k in 0..PHASES {
      let pos = Vec2::new(-70.0 + 20.0 * k as f32, -30.0 + 30.0 * species as f32);
      particles.push(GpuParticle {
        pos: pos.to_array(),
        vel: [0.0, 0.0],
        species: species as u32,
        id: particles.len() as u32,
      });
      phases.push(k as f32 / PHASES as f32);
      cells.push((species, pos));
    }
  }
  let mut spec = without_flock(zero_forces(spec(&mut StdRng::seed_from_u64(1), TYPES)));
  // Bez separacji i rozsuwania cząstki stoją dokładnie pod swoimi pikselami.
  spec.params.separation_stiffness = 0.0;
  spec.params.repulsion_radius = 0.0;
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
      app_colors: true,
      real_time: false,
    },
  ) else {
    return;
  };
  // Gatunki o wyraźnie różnych odcieniach (losowa paleta aplikacji bywa wąska, np. 20° między
  // sąsiednimi), żeby test sprawdzał przesunięcie, a nie wąską paletę.
  let palette: Vec<Color> = [25.0, 145.0, 265.0]
    .map(|hue| Color::from(Oklcha::lch(0.7, 0.15, hue)))
    .to_vec();
  harness.set_colors(&palette);
  harness.set_model(phases);
  for _ in 0..6 {
    harness.update();
  }
  let pixels = harness.target_pixels();
  let pixel_color = |pos: Vec2| {
    let x = ((pos.x + world.x / 2.0) * 2.0) as u32;
    let y = ((world.y / 2.0 - pos.y) * 2.0) as u32;
    let i = ((y * size.x + x) * 4) as usize;
    let rgb = Vec3::new(pixels[i] as f32, pixels[i + 1] as f32, pixels[i + 2] as f32) / 255.0;
    Oklaba::from(Color::srgb(rgb.x, rgb.y, rgb.z).to_linear())
  };
  let distance =
    |a: Oklaba, b: Oklaba| Vec3::new(a.lightness - b.lightness, a.a - b.a, a.b - b.b).length();
  let palette: Vec<Oklaba> = palette
    .into_iter()
    .map(|c| Oklaba::from(c.to_linear()))
    .collect();
  let colors: Vec<(usize, Oklaba)> = cells
    .iter()
    .map(|&(s, pos)| (s, pixel_color(pos)))
    .collect();
  for species in 0..TYPES {
    let own: Vec<Oklaba> = colors
      .iter()
      .filter(|(s, _)| *s == species)
      .map(|(_, c)| *c)
      .collect();
    let spread = own
      .iter()
      .flat_map(|a| own.iter().map(move |b| distance(*a, *b)))
      .fold(0.0f32, f32::max);
    assert!(
      spread > 0.01,
      "gatunek {species}: fazy nie zmieniają koloru"
    );
    for color in own {
      let nearest = (0..TYPES)
        .min_by(|&a, &b| distance(color, palette[a]).total_cmp(&distance(color, palette[b])))
        .unwrap();
      assert_eq!(
        nearest, species,
        "kolor gatunku {species} bliższy gatunku {nearest}"
      );
    }
  }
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

/// Klatki nastaw faz do obejrzenia (bez okna): świat i obraz jak ekran aplikacji
/// (1512×982), 100k cząstek, kolory z fazy. Dla każdej nastawy i macierzy (z aplikacji, ziarno 1,
/// oraz jednolite przyciąganie) obraz PPM po `PHASE_SECONDS` (20) sekundach symulacji: wszystkie
/// nastawy z jądrem `shell` (`{macierz}-{nastawa}.ppm`) i sync, phase_wave, active z jądrem `paper`
/// (`{macierz}-paper-{nastawa}.ppm`).
///
/// Stado (wyrównanie i spójność) wyłączone, jak w pracy O'Keeffe'a.
///
/// `PHASE_OUT=.cache/frames gate-run --resource cargo --resource gpu -- cargo test --release phase_frames -- --ignored --nocapture`
#[test]
#[ignore]
fn phase_frames() {
  use std::io::Write as _;
  let Ok(out) = std::env::var("PHASE_OUT") else {
    eprintln!("PHASE_OUT nie ustawione, pomijam");
    return;
  };
  let out = PathBuf::from(out);
  std::fs::create_dir_all(&out).unwrap();
  let seconds: u64 = std::env::var("PHASE_SECONDS").map_or(20, |s| s.parse().unwrap());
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
  let runs = presets.iter().map(|&p| ("shell", p)).chain(
    presets
      .iter()
      .filter(|p| ["sync", "phase_wave", "active"].contains(&p.0))
      .map(|&p| ("paper", p)),
  );
  let runs: Vec<_> = runs.collect();
  for (matrix, base) in [("app", &app), ("uniform", &uniform)] {
    for &(kernel, (name, j, k, spread)) in &runs {
      let mut spec = without_flock(base.clone());
      spec.params.phase_attraction = j;
      spec.params.phase_coupling = k;
      spec.params.frequency_spread = spread;
      let particles = initial_particles(100_000, types, world, &mut StdRng::seed_from_u64(2));
      let Some(mut harness) = Harness::with_rules_render(
        rules(),
        SimOptions::default().with("kernel", kernel),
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
      let file_name = match kernel {
        "shell" => format!("{matrix}-{name}.ppm"),
        _ => format!("{matrix}-{kernel}-{name}.ppm"),
      };
      let path = out.join(file_name);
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
