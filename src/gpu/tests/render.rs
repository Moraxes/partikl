use super::*;

/// Cztery nieruchome cząstki narysowane do obrazu 2× świata; piksele RGBA8 od lewego górnego rogu.
fn render_still_particles(quality: RenderQuality) -> Option<(Vec<u8>, UVec2, Vec2, [Vec2; 4])> {
  let (mut harness, size, world, positions) = still_particles_harness(quality)?;
  // Kilka klatek: zasoby (siatka, materiał, pipeline) trafiają na GPU z opóźnieniem.
  for _ in 0..6 {
    harness.update();
  }
  let pixels = harness.target_pixels();
  assert_eq!(pixels.len(), (size.x * size.y * 4) as usize);
  Some((pixels, size, world, positions))
}

/// Harness rysujący cztery nieruchome cząstki (jedna w środku obrazu) do obrazu 2× świata.
fn still_particles_harness(quality: RenderQuality) -> Option<(Harness, UVec2, Vec2, [Vec2; 4])> {
  use crate::gpu::headless::Offscreen;
  let world = Vec2::new(200.0, 120.0);
  let positions = [
    Vec2::new(0.0, 0.0),
    Vec2::new(-50.3, 20.7),
    Vec2::new(60.1, -30.9),
    Vec2::new(-80.0, -40.0),
  ];
  let particles: Vec<GpuParticle> = positions
    .iter()
    .enumerate()
    .map(|(id, p)| GpuParticle {
      pos: p.to_array(),
      vel: [0.0, 0.0],
      species: 0,
      id: id as u32,
    })
    .collect();
  // Zerowe siły: cząstki stoją w miejscu.
  let spec = zero_forces(spec(&mut StdRng::seed_from_u64(1), 2));
  let size = (world * 2.0).as_uvec2();
  let harness = Harness::with_render(
    SimOptions::default(),
    spec,
    particles,
    world,
    Some(Offscreen {
      size,
      quality,
      app_colors: false,
      real_time: false,
    }),
  )?;
  Some((harness, size, world, positions))
}

/// Cząstki są rysowane tylko tam, gdzie leżą: na obrazie nie ma linii ani rozciągniętych
/// kształtów (błąd z `vertex_index` w `cb39173` rysował długie linie przez cały obraz).
fn assert_drawn_only_near_positions(quality: RenderQuality) {
  let Some((pixels, size, world, positions)) = render_still_particles(quality) else {
    return;
  };
  // Piksel obrazu (od lewego górnego rogu) -> pozycja w świecie (y do góry).
  let world_of = |x: u32, y: u32| {
    Vec2::new(
      (x as f32 + 0.5) / 2.0 - world.x / 2.0,
      world.y / 2.0 - (y as f32 + 0.5) / 2.0,
    )
  };
  let mut lit_near = [0u32; 4];
  for y in 0..size.y {
    for x in 0..size.x {
      let i = ((y * size.x + x) * 4) as usize;
      // Tło jest czarne z szumem dithering (±1/255), cząstka jest wyraźnie jaśniejsza.
      let lit = pixels[i..i + 3].iter().any(|&c| c > 40);
      let w = world_of(x, y);
      let nearest = positions
        .iter()
        .enumerate()
        .map(|(k, p)| (k, p.distance(w)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
      // Promień cząstki to 2 jednostki; z marginesem na krawędź i wygładzanie.
      if lit {
        assert!(
          nearest.1 < 3.5,
          "zapalony piksel ({x}, {y}) {w} jest {} od najbliższej cząstki",
          nearest.1
        );
        lit_near[nearest.0] += 1;
      }
    }
  }
  assert!(
    lit_near.iter().all(|&n| n > 0),
    "cząstka bez zapalonych pikseli: {lit_near:?}"
  );
}

#[test]
fn particles_are_drawn_only_near_their_positions() {
  assert_drawn_only_near_positions(RenderQuality::default());
}

#[test]
fn antialiased_particles_are_drawn_only_near_their_positions() {
  assert_drawn_only_near_positions(RenderQuality {
    analytic_aa: true,
    ..RenderQuality::default()
  });
}

/// Krawędź jest ostra (piksel albo jest cząstką, albo tłem) bez wygładzania i ma pośrednie
/// jasności z `analytic_aa`. MSAA prawie nie zmienia krawędzi elipsy (okrąg wycina `discard`).
#[test]
fn analytic_aa_smooths_the_edge_and_msaa_barely_does() {
  let intermediate = |quality| {
    render_still_particles(quality).map(|(pixels, ..)| {
      pixels
        .chunks(4)
        .filter(|p| (40..180).contains(&p[0]))
        .count()
    })
  };
  let base = RenderQuality::default();
  let (Some(sharp), Some(msaa), Some(smooth)) = (
    intermediate(base),
    intermediate(RenderQuality {
      msaa: Msaa::Sample4,
      ..base
    }),
    intermediate(RenderQuality {
      analytic_aa: true,
      ..base
    }),
  ) else {
    return;
  };
  assert_eq!(sharp, 0, "krawędź bez wygładzania ma pośrednie jasności");
  assert!(smooth > 0, "analityczne AA nie wygładziło krawędzi");
  // MSAA wygładza tylko miejsca, gdzie okrąg dotyka krawędzi quada (kilka pikseli na cząstkę),
  // a nie obwód elipsy.
  assert!(
    msaa * 10 < smooth,
    "MSAA wygładziło obwód elipsy: {msaa} pikseli wobec {smooth} z analitycznym AA"
  );
}

/// Zmiana jakości w trakcie działania (klawisze B i A) działa na obraz: HDR tonemapuje (biały
/// ok. 196 zamiast 255), analityczne AA daje pośrednie jasności na krawędzi.
#[test]
fn render_quality_switches_at_runtime() {
  let base = RenderQuality::default();
  let Some((mut harness, size, ..)) = still_particles_harness(base) else {
    return;
  };
  let frame = |harness: &mut Harness| {
    for _ in 0..4 {
      harness.update();
    }
    harness.target_pixels()
  };
  let centre = |p: &[u8]| p[((size.y / 2 * size.x + size.x / 2) * 4) as usize];
  let intermediate = |p: &[u8]| p.chunks(4).filter(|p| (40..180).contains(&p[0])).count();

  let ldr = frame(&mut harness);
  assert!(
    centre(&ldr) > 240,
    "LDR: biały powinien mieć 255, ma {}",
    centre(&ldr)
  );
  assert_eq!(intermediate(&ldr), 0);

  harness.set_quality(RenderQuality { hdr: true, ..base });
  let hdr = frame(&mut harness);
  assert!(
    centre(&hdr) < 230,
    "HDR: biały powinien być tonemapowany, ma {}",
    centre(&hdr)
  );

  harness.set_quality(base);
  assert!(centre(&frame(&mut harness)) > 240, "powrót do LDR");

  harness.set_quality(RenderQuality {
    analytic_aa: true,
    ..base
  });
  let smooth = frame(&mut harness);
  assert!(
    intermediate(&smooth) > 0,
    "analityczne AA nie wygładziło krawędzi po włączeniu w trakcie"
  );
  assert!(centre(&smooth) > 240);

  harness.set_quality(base);
  assert_eq!(
    intermediate(&frame(&mut harness)),
    0,
    "krawędź nadal wygładzona po wyłączeniu AA"
  );
}

/// Środek ciężkości zapalonych pikseli (współrzędna x świata) jednej cząstki ruchomej o `pos = (10, 0)`,
/// `vel = (400, 0)` (4 jednostki na takt), gdy ułamek taktu wynosi `alpha`.
fn interpolated_centroid_x(alpha: f64, substeps: u32) -> Option<f32> {
  use crate::gpu::headless::Offscreen;
  use std::time::Duration;
  let world = Vec2::new(200.0, 120.0);
  let particles = vec![GpuParticle {
    pos: [10.0, 0.0],
    vel: [400.0, 0.0],
    species: 0,
    id: 0,
  }];
  let spec = zero_forces(spec(&mut StdRng::seed_from_u64(1), 2));
  let size = (world * 2.0).as_uvec2();
  let offscreen = Offscreen {
    size,
    quality: RenderQuality::default(),
    app_colors: false,
    real_time: false,
  };
  let mut harness = Harness::with_render(
    SimOptions::default(),
    spec,
    particles,
    world,
    Some(offscreen),
  )?;
  harness.set_substeps(substeps);
  {
    let w = harness.world();
    w.insert_resource(RenderInterpolation(true));
    // Zegar stały tak wolny, że klatki testu nie kończą taktu; ułamek zadany ręcznie.
    let mut fixed = w.resource_mut::<Time<Fixed>>();
    fixed.set_timestep(Duration::from_secs(1000));
    let rest = fixed.overstep();
    fixed.discard_overstep(rest);
    fixed.accumulate_overstep(Duration::from_secs_f64(1000.0 * alpha));
  }
  for _ in 0..6 {
    harness.update();
  }
  let pixels = harness.target_pixels();
  let (mut sum, mut count) = (0.0f64, 0u32);
  for y in 0..size.y {
    for x in 0..size.x {
      let i = ((y * size.x + x) * 4) as usize;
      if pixels[i..i + 3].iter().any(|&c| c > 40) {
        sum += (x as f64 + 0.5) / 2.0 - world.x as f64 / 2.0;
        count += 1;
      }
    }
  }
  assert!(count > 0, "cząstka nie jest narysowana");
  Some((sum / count as f64) as f32)
}

#[test]
fn render_interpolates_between_last_and_pos_by_the_step_fraction() {
  let (Some(start), Some(half), Some(end)) = (
    interpolated_centroid_x(0.0, 1),
    interpolated_centroid_x(0.5, 1),
    interpolated_centroid_x(1.0, 1),
  ) else {
    return;
  };
  // Cząstka (promień 2) jest elipsą wokół środka, więc środek ciężkości = środek (z tolerancją na piksel).
  assert!((start - 6.0).abs() < 0.6, "alpha 0: {start}");
  assert!((half - 8.0).abs() < 0.6, "alpha 0.5: {half}");
  assert!((end - 10.0).abs() < 0.6, "alpha 1: {end}");
}

#[test]
fn interpolation_does_not_depend_on_k() {
  let Some(start) = interpolated_centroid_x(0.0, 2) else {
    return;
  };
  assert!((start - 6.0).abs() < 0.6, "alpha 0, K=2: {start}");
}

#[test]
fn interpolation_lag_scales_with_remaining_tick_and_vanishes_when_ticks_are_dropped() {
  assert!((interpolation_lag(0.25, false) - 0.75 * DELTA_TIME as f32).abs() < 1e-3);
  assert_eq!(interpolation_lag(1.0, false), 0.0);
  assert_eq!(interpolation_lag(0.25, true), 0.0);
}

/// W pauzie zegar stały biegnie dalej, ale cofnięcie rysowanej pozycji zostaje ostatnim sprzed
/// pauzy (inaczej szybkie cząstki drgają wzdłuż prędkości); po wznowieniu znów idzie za zegarem.
#[test]
fn pause_freezes_interpolation_lag() {
  use bevy::ecs::system::RunSystemOnce;
  use std::time::Duration;
  let mut w = World::new();
  w.insert_resource(RenderInterpolation(true));
  w.insert_resource(State::new(SimState::Running));
  w.insert_resource(StepBudget::default());
  let mut fixed = Time::<Fixed>::from_seconds(DELTA_TIME);
  fixed.accumulate_overstep(Duration::from_secs_f64(0.25 * DELTA_TIME));
  w.insert_resource(fixed);
  let mut materials = Assets::<ParticleMaterial>::default();
  let handle = materials.add(ParticleMaterial {
    particles: Handle::default(),
    colors: Handle::default(),
    params: RenderParams {
      radius: 1.0,
      velocity_threshold: 0.0,
      analytic_aa: 0.0,
      lag: 0.0,
      tick: DELTA_TIME as f32,
      motion_blur: 0,
      sample_lag: 0.0,
      sample_alpha: 1.0,
    },
    analytic_aa: false,
  });
  w.insert_resource(materials);
  let set_alpha = |w: &mut World, alpha: f64| {
    let mut fixed = w.resource_mut::<Time<Fixed>>();
    let rest = fixed.overstep();
    fixed.discard_overstep(rest);
    fixed.accumulate_overstep(Duration::from_secs_f64(alpha * DELTA_TIME));
  };
  let lag = |w: &World| {
    w.resource::<Assets<ParticleMaterial>>()
      .get(&handle)
      .unwrap()
      .params
      .lag
  };

  w.run_system_once(update_interpolation).unwrap();
  let running = lag(&w);
  assert!(
    (running - 0.75 * DELTA_TIME as f32).abs() < 1e-5,
    "{running}"
  );

  w.insert_resource(State::new(SimState::Paused));
  set_alpha(&mut w, 0.5);
  w.run_system_once(update_interpolation).unwrap();
  assert_eq!(lag(&w), running, "pauza zmieniła cofnięcie");

  w.insert_resource(State::new(SimState::Running));
  w.run_system_once(update_interpolation).unwrap();
  assert!(
    (lag(&w) - 0.5 * DELTA_TIME as f32).abs() < 1e-5,
    "{}",
    lag(&w)
  );
}

/// Dwie nakładające się cząstki różnych gatunków w tym samym punkcie dają ten sam piksel
/// niezależnie od kolejności w buforze stanu: o przykryciu decyduje `p.id`, nie indeks bufora.
#[test]
fn overlapping_particles_keep_order_regardless_of_buffer_order() {
  use crate::gpu::headless::Offscreen;
  let world = Vec2::new(200.0, 120.0);
  let size = (world * 2.0).as_uvec2();
  let a = GpuParticle {
    pos: [0.0, 0.0],
    vel: [0.0, 0.0],
    species: 0,
    id: 0,
  };
  let b = GpuParticle {
    pos: [0.0, 0.0],
    vel: [0.0, 0.0],
    species: 1,
    id: 1,
  };
  let separated = vec![
    a,
    GpuParticle {
      pos: [40.0, 0.0],
      ..b
    },
  ];
  let spec = zero_forces(spec(&mut StdRng::seed_from_u64(1), 2));
  let Some(mut harness) = Harness::with_render(
    SimOptions::default(),
    spec,
    separated,
    world,
    Some(Offscreen {
      size,
      quality: RenderQuality::default(),
      app_colors: true,
      real_time: false,
    }),
  ) else {
    return;
  };
  let pixel_at = |harness: &mut Harness, world_x: f32| -> [u8; 4] {
    for _ in 0..6 {
      harness.update();
    }
    let px = harness.target_pixels();
    let x = ((world_x + world.x / 2.0) * 2.0) as u32;
    let y = size.y / 2;
    let i = ((y * size.x + x) * 4) as usize;
    [px[i], px[i + 1], px[i + 2], px[i + 3]]
  };

  let color_a = pixel_at(&mut harness, 0.0);
  let color_b = pixel_at(&mut harness, 40.0);
  assert_ne!(
    color_a, color_b,
    "gatunki muszą mieć różne kolory, inaczej test nie odróżni kolejności"
  );

  harness.set_state(vec![a, b]);
  let order_ab = pixel_at(&mut harness, 0.0);

  harness.set_state(vec![b, a]);
  let order_ba = pixel_at(&mut harness, 0.0);

  assert!(order_ab == color_a || order_ab == color_b);
  assert_eq!(
    order_ab, order_ba,
    "zmiana kolejności w buforze zmieniła kolor na wierzchu: {order_ab:?} vs {order_ba:?}"
  );
}

/// Rozmyte wydłużenie (motion blur 1): szybka cząstka jest narysowana i nadal wydłużona wzdłuż
/// ruchu (zapalone piksele szersze w x niż w y), bez paniki w żadnym z trybów.
#[test]
fn elongation_blur_draws_fast_particle_stretched_along_motion() {
  use crate::gpu::headless::Offscreen;
  let world = Vec2::new(200.0, 120.0);
  for mode in [
    MotionBlur::Off,
    MotionBlur::Elongation,
    MotionBlur::Accumulation,
    MotionBlur::MultiSample,
  ] {
    let particles = vec![GpuParticle {
      pos: [0.0, 0.0],
      vel: [400.0, 0.0],
      species: 0,
      id: 0,
    }];
    let spec = zero_forces(spec(&mut StdRng::seed_from_u64(1), 2));
    let size = (world * 2.0).as_uvec2();
    let Some(mut harness) = Harness::with_render(
      SimOptions::default(),
      spec,
      particles,
      world,
      Some(Offscreen {
        size,
        quality: RenderQuality {
          motion_blur: mode,
          ..RenderQuality::default()
        },
        app_colors: false,
        real_time: false,
      }),
    ) else {
      return;
    };
    for _ in 0..6 {
      harness.update();
    }
    let pixels = harness.target_pixels();
    let (mut min, mut max) = (UVec2::MAX, UVec2::ZERO);
    for y in 0..size.y {
      for x in 0..size.x {
        let i = ((y * size.x + x) * 4) as usize;
        if pixels[i..i + 3].iter().any(|&c| c > 20) {
          min = min.min(UVec2::new(x, y));
          max = max.max(UVec2::new(x, y));
        }
      }
    }
    assert!(min.x <= max.x, "{mode:?}: cząstka nie jest narysowana");
    if mode == MotionBlur::Elongation {
      assert!(
        max.x - min.x > max.y - min.y,
        "{mode:?}: kształt nie jest wydłużony wzdłuż ruchu"
      );
    }
  }
}

/// Akumulacja klatek (motion blur 2): po przeskoku cząstki jej poprzednie miejsce zostaje
/// przygaszonym śladem (bez akumulacji znika), wyjście z trybu i powrót czyści historię, a
/// nieruchoma scena jest stabilna (z akumulacją taka sama jak bez niej i nie rozlewa się z czasem).
#[test]
fn accumulation_leaves_fading_trail_and_keeps_static_scene_stable() {
  use crate::gpu::headless::Offscreen;
  let world = Vec2::new(200.0, 120.0);
  let size = (world * 2.0).as_uvec2();
  let accumulation = RenderQuality {
    motion_blur: MotionBlur::Accumulation,
    ..RenderQuality::default()
  };
  // Szybka cząstka (4 jednostki na takt, elipsa do ok. ±8,3 wzdłuż x) w środku świata.
  let particles = vec![GpuParticle {
    pos: [0.0, 0.0],
    vel: [400.0, 0.0],
    species: 0,
    id: 0,
  }];
  let spec = zero_forces(spec(&mut StdRng::seed_from_u64(1), 2));
  let Some(mut harness) = Harness::with_render(
    SimOptions::default(),
    spec,
    particles,
    world,
    Some(Offscreen {
      size,
      quality: accumulation,
      app_colors: false,
      real_time: false,
    }),
  ) else {
    return;
  };
  // Zapalone piksele (biała cząstka na czarnym tle) z x świata w `range`, i najjaśniejszy z nich.
  let lit = |pixels: &[u8], range: std::ops::Range<f32>| {
    let (mut count, mut brightest) = (0u32, 0u8);
    for y in 0..size.y {
      for x in 0..size.x {
        let i = ((y * size.x + x) * 4) as usize;
        let wx = (x as f32 + 0.5) / 2.0 - world.x / 2.0;
        if range.contains(&wx) && pixels[i] > 40 {
          count += 1;
          brightest = brightest.max(pixels[i]);
        }
      }
    }
    (count, brightest)
  };
  let frames = |harness: &mut Harness, n: usize| {
    for _ in 0..n {
      harness.update();
    }
    harness.target_pixels()
  };

  // Nieruchoma scena: kolejne klatki z akumulacją dają te same zapalone piksele co bez niej.
  let still = frames(&mut harness, 6);
  let still_later = frames(&mut harness, 10);
  let (still_count, _) = lit(&still, -100.0..100.0);
  assert!(still_count > 0, "cząstka nie jest narysowana");
  assert_eq!(
    lit(&still_later, -100.0..100.0).0,
    still_count,
    "nieruchoma scena zmienia się z czasem"
  );
  harness.set_quality(RenderQuality::default());
  assert_eq!(
    lit(&frames(&mut harness, 4), -100.0..100.0).0,
    still_count,
    "nieruchoma scena z akumulacją inna niż bez niej"
  );

  // Środek (x świata) zapalonych pikseli klatki z jedną cząstką.
  let centre = |pixels: &[u8]| {
    let (mut sum, mut count) = (0.0, 0.0);
    for y in 0..size.y {
      for x in 0..size.x {
        if pixels[((y * size.x + x) * 4) as usize] > 40 {
          sum += (x as f32 + 0.5) / 2.0 - world.x / 2.0;
          count += 1.0;
        }
      }
    }
    sum / count
  };
  let near = |x: f32| x - 3.0..x + 3.0;

  // Przeskok o kilkadziesiąt jednostek w jednej klatce (8 taktów po ok. 4 jednostki, z tarciem
  // mniej): stare i nowe miejsce są rozłączne.
  let jump = |harness: &mut Harness| {
    harness.step(8);
    harness.target_pixels()
  };
  let off = jump(&mut harness);
  let first = centre(&off);
  assert!(first > 15.0, "cząstka przesunęła się tylko do {first}");
  assert_eq!(lit(&off, near(0.0)).0, 0, "bez akumulacji: ślad");

  harness.set_quality(accumulation);
  frames(&mut harness, 4);
  let trail = jump(&mut harness);
  let (ghost, ghost_max) = lit(&trail, near(first));
  let (now, now_max) = lit(&trail, first + 12.0..100.0);
  assert!(now > 0, "z akumulacją: brak cząstki");
  assert!(ghost > 0, "z akumulacją: brak śladu w poprzednim miejscu");
  assert!(
    ghost_max < now_max,
    "ślad ({ghost_max}) nie jest ciemniejszy od cząstki ({now_max})"
  );
  // Ślad gaśnie: po kilkudziesięciu klatkach bez ruchu go nie ma.
  let settled = frames(&mut harness, 30);
  assert_eq!(lit(&settled, near(first)).0, 0, "ślad nie gaśnie");

  // Wyjście z trybu i powrót: historia sprzed wyjścia nie wraca.
  let second = centre(&settled);
  let before_off = jump(&mut harness);
  assert!(
    lit(&before_off, near(second)).0 > 0,
    "z akumulacją: brak śladu po przeskoku"
  );
  harness.set_quality(RenderQuality::default());
  harness.update();
  harness.set_quality(accumulation);
  assert_eq!(
    lit(&frames(&mut harness, 1), near(second)).0,
    0,
    "historia przetrwała wyjście z trybu"
  );
}

/// Wielokrotne próbki (motion blur 3): szybka cząstka ma za sobą (przeciw ruchowi) ogon
/// ciemniejszy od głowy, a przed sobą nie sięga dalej niż bez rozmycia; nieruchoma zapala te same
/// piksele co bez rozmycia, a po wyjściu z trybu ogona nie ma.
#[test]
fn multisample_draws_dimmer_trail_behind_fast_particle() {
  use crate::gpu::headless::Offscreen;
  let world = Vec2::new(200.0, 120.0);
  let size = (world * 2.0).as_uvec2();
  let multisample = RenderQuality {
    motion_blur: MotionBlur::MultiSample,
    ..RenderQuality::default()
  };
  // Szybka cząstka: 15 jednostek na takt, próbki co ok. 3,75 jednostki wstecz.
  let fast = GpuParticle {
    pos: [0.0, 0.0],
    vel: [1500.0, 0.0],
    species: 0,
    id: 0,
  };
  let spec = zero_forces(spec(&mut StdRng::seed_from_u64(1), 2));
  let Some(mut harness) = Harness::with_render(
    SimOptions::default(),
    spec,
    vec![fast],
    world,
    Some(Offscreen {
      size,
      quality: RenderQuality::default(),
      app_colors: false,
      real_time: false,
    }),
  ) else {
    return;
  };
  let frame = |harness: &mut Harness, quality: RenderQuality| {
    harness.set_quality(quality);
    for _ in 0..6 {
      harness.update();
    }
    harness.target_pixels()
  };
  // Zapalone piksele (biała cząstka na czarnym tle).
  let lit = |pixels: &[u8]| -> Vec<bool> { pixels.chunks(4).map(|px| px[0] > 40).collect() };
  // Zakres x (piksele) zapalonych pikseli.
  let extent = |pixels: &[u8]| {
    let (mut min, mut max) = (u32::MAX, 0);
    for (i, on) in lit(pixels).into_iter().enumerate() {
      if on {
        let x = i as u32 % size.x;
        min = min.min(x);
        max = max.max(x);
      }
    }
    (min, max)
  };
  // Najjaśniejszy piksel w kolumnach `columns`.
  let brightest = |pixels: &[u8], columns: std::ops::Range<u32>| {
    pixels
      .chunks(4)
      .enumerate()
      .filter(|(i, _)| columns.contains(&(*i as u32 % size.x)))
      .map(|(_, px)| px[0])
      .max()
      .unwrap_or(0)
  };

  let off = frame(&mut harness, RenderQuality::default());
  let (off_min, off_max) = extent(&off);
  assert!(
    off_min <= off_max,
    "bez rozmycia: cząstka nie jest narysowana"
  );
  let blurred = frame(&mut harness, multisample);
  let (min, max) = extent(&blurred);
  assert!(min < off_min, "brak ogona za cząstką ({min} vs {off_min})");
  assert!(max <= off_max, "próbki przed cząstką ({max} vs {off_max})");
  let tail = brightest(&blurred, min..off_min);
  let head = brightest(&blurred, off_min..off_max + 1);
  assert!(
    tail < head,
    "ogon ({tail}) nie jest ciemniejszy od głowy ({head})"
  );
  assert_eq!(
    lit(&frame(&mut harness, RenderQuality::default())),
    lit(&off),
    "po wyjściu z trybu został ogon"
  );

  // Nieruchoma cząstka: wszystkie próbki w jednym miejscu, obraz jak bez rozmycia.
  harness.set_state(vec![GpuParticle {
    vel: [0.0, 0.0],
    ..fast
  }]);
  let still_off = frame(&mut harness, RenderQuality::default());
  assert!(
    lit(&still_off).contains(&true),
    "cząstka nie jest narysowana"
  );
  assert_eq!(
    lit(&frame(&mut harness, multisample)),
    lit(&still_off),
    "nieruchoma cząstka z próbkami inna niż bez nich"
  );
}

/// Wielokrotne próbki (motion blur 3) zachowują warstwy: dwie nakładające się szybkie cząstki
/// różnych gatunków dają w głowie ten sam piksel niezależnie od kolejności w buforze stanu
/// (próbki zapisują głębokość jak rysunek bez rozmycia, mimo alpha blendingu). W samym ogonie
/// (tylko półprzezroczyste próbki) kolejność nie jest rozstrzygnięta.
#[test]
fn multisample_keeps_order_regardless_of_buffer_order() {
  use crate::gpu::headless::Offscreen;
  let world = Vec2::new(200.0, 120.0);
  let size = (world * 2.0).as_uvec2();
  let a = GpuParticle {
    pos: [0.0, 0.0],
    vel: [1500.0, 0.0],
    species: 0,
    id: 0,
  };
  let b = GpuParticle {
    species: 1,
    id: 1,
    ..a
  };
  let spec = zero_forces(spec(&mut StdRng::seed_from_u64(1), 2));
  let Some(mut harness) = Harness::with_render(
    SimOptions::default(),
    spec,
    vec![a, b],
    world,
    Some(Offscreen {
      size,
      quality: RenderQuality {
        motion_blur: MotionBlur::MultiSample,
        ..RenderQuality::default()
      },
      app_colors: true,
      real_time: false,
    }),
  ) else {
    return;
  };
  // Piksel w środku głowy (aktualna pozycja i starsze próbki obu cząstek).
  let pixel_at = |harness: &mut Harness| -> [u8; 4] {
    for _ in 0..6 {
      harness.update();
    }
    let px = harness.target_pixels();
    let i = (((size.y / 2) * size.x + size.x / 2) * 4) as usize;
    [px[i], px[i + 1], px[i + 2], px[i + 3]]
  };

  let order_ab = pixel_at(&mut harness);
  assert!(
    order_ab[..3].iter().any(|&c| c > 0),
    "cząstka nie jest narysowana"
  );
  harness.set_state(vec![b, a]);
  let order_ba = pixel_at(&mut harness);
  assert_eq!(
    order_ab, order_ba,
    "zmiana kolejności w buforze zmieniła kolor na wierzchu: {order_ab:?} vs {order_ba:?}"
  );
}
