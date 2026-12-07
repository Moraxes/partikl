use super::*;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn temp_rules(name: &str, source: &str) -> PathBuf {
  let path = std::env::temp_dir().join(format!("partikl-rules-{}-{name}.wesl", std::process::id()));
  std::fs::write(&path, source).unwrap();
  path
}

fn setup() -> (ParticleSpec, Vec<GpuParticle>) {
  let mut rng = StdRng::seed_from_u64(90);
  (spec(&mut rng, 3), random_particles(&mut rng, 800, 3))
}

/// Moduł reguł z pliku to ten sam kod co wbudowany: wynik bit w bit taki sam (tryb deterministyczny).
#[test]
fn rules_from_a_file_match_the_builtin_ones() {
  let (spec, particles) = setup();
  let options = SimOptions::default();
  let Some(mut builtin) = Harness::new(options.clone(), spec.clone(), particles.clone(), WORLD)
  else {
    return;
  };
  builtin.set_deterministic(true);
  let expected = builtin.run(3);
  // Harness trzyma blokadę GPU: drugi można utworzyć dopiero po zwolnieniu pierwszego.
  drop(builtin);

  let path = temp_rules("copy", include_str!("../shaders/rules/default_rules.wesl"));
  let mut from_file = Harness::new(options, spec, particles, WORLD).unwrap();
  from_file.set_deterministic(true);
  from_file.set_rules(RuleSource::File(path));
  assert_eq!(from_file.run(3), expected);
}

/// `boids.wesl` to wbudowane reguły bez zachowania fazy i bez pól modelu (silnik bez
/// `HAS_MODEL`): przy zerowych parametrach faz (domyślnych) ruch jest ten sam. Nie bit w bit:
/// inny kod shadera kompiluje się z innym łączeniem działań (różnice na ostatnim bicie f32), więc
/// po kilku krokach porównanie z tolerancją zaokrągleń.
#[test]
fn boids_match_the_builtin_rules_without_phase() {
  let (spec, particles) = setup();
  assert_eq!(spec.params.phase_attraction, 0.0);
  let options = SimOptions::default();
  let Some(mut builtin) = Harness::new(options.clone(), spec.clone(), particles.clone(), WORLD)
  else {
    return;
  };
  builtin.set_deterministic(true);
  let expected = builtin.run(3);
  drop(builtin);

  let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/gpu/shaders/rules/boids.wesl");
  let mut boids =
    Harness::with_rules(RuleSource::File(path), options, spec, particles, WORLD).unwrap();
  boids.set_deterministic(true);
  let actual = boids.run(3);
  assert_eq!(actual.len(), expected.len());
  for (a, e) in actual.iter().zip(&expected) {
    assert_eq!((a.id, a.species), (e.id, e.species));
    let close = |x: [f32; 2], y: [f32; 2]| (Vec2::from(x) - Vec2::from(y)).length() < 1e-3;
    assert!(close(a.pos, e.pos) && close(a.vel, e.vel), "{a:?} != {e:?}");
  }
  assert_eq!(
    boids.world().resource::<GpuSim>().model_stride,
    0,
    "boidy bez pól modelu"
  );
}

/// Zmiana pliku reguł w trakcie działania przeładowuje moduł: reguły bez ruchu (wbudowane z
/// wyłączonym krokiem pozycji) nic nie poruszają, po zapisie pełnych reguł cząstki się ruszają.
#[test]
fn saving_the_rules_file_reloads_the_module() {
  let builtin = include_str!("../shaders/rules/default_rules.wesl");
  let frozen = builtin.replace(
    "return motion::step(self_p, overlap::damp(force, accum.overlap), overlap::correction(accum.overlap));",
    "return self_p;",
  );
  assert_ne!(frozen, builtin, "podmiana w źródle reguł nie zadziałała");
  let (spec, particles) = setup();
  let path = temp_rules("watched", &frozen);
  let Some(mut harness) = Harness::with_rules(
    RuleSource::File(path.clone()),
    SimOptions::default(),
    spec,
    particles.clone(),
    WORLD,
  ) else {
    return;
  };
  let still = harness.run(1);
  assert!(
    still.iter().zip(&particles).all(|(a, b)| a.pos == b.pos),
    "zamrożone reguły nie poruszają cząstek"
  );

  std::fs::write(&path, builtin).unwrap();
  // Plik jest sprawdzany co pół sekundy.
  let deadline = Instant::now() + Duration::from_secs(30);
  loop {
    assert!(Instant::now() < deadline, "moduł nie przeładował się");
    std::thread::sleep(Duration::from_millis(100));
    harness.update();
    if harness
      .run(1)
      .iter()
      .zip(&particles)
      .any(|(a, b)| a.pos != b.pos)
    {
      break;
    }
  }
}

/// Zmiana pól modelu w pliku w trakcie działania jest odrzucona (bufory mają rozmiar ze startu):
/// zostaje poprzedni moduł.
#[test]
fn changing_model_fields_at_runtime_is_refused() {
  let (spec, particles) = setup();
  let Some(mut harness) = Harness::new(SimOptions::default(), spec, particles, WORLD) else {
    return;
  };
  let before = harness.run(1);
  let path = temp_rules(
    "fields",
    include_str!("../shaders/rules/diagnostic_rules.wesl"),
  );
  harness.set_rules(RuleSource::File(path));
  harness.update();
  // Gdyby moduł zmienił się na diagnostyczny, cząstki przestałyby się ruszać.
  let after = harness.run(1);
  assert!(after.iter().zip(&before).any(|(a, b)| a.pos != b.pos));
}

/// Plik, którego nie da się wczytać, zostawia poprzedni moduł (błąd tylko w logu).
#[test]
fn unreadable_rules_file_keeps_the_previous_module() {
  let (spec, particles) = setup();
  let Some(mut harness) = Harness::new(SimOptions::default(), spec, particles, WORLD) else {
    return;
  };
  let before = harness.run(1);
  harness.set_rules(RuleSource::File(
    std::env::temp_dir().join("partikl-rules-does-not-exist.wesl"),
  ));
  harness.update();
  assert_eq!(harness.run(0), before);
}

#[test]
fn missing_rules_file_is_a_load_error() {
  let error = RuleSource::File(std::env::temp_dir().join("partikl-rules-nope.wesl"))
    .read()
    .expect_err("brak pliku");
  assert!(error.to_string().contains("partikl-rules-nope"));
}
