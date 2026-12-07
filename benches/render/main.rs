//! Koszt rysowania cząstek bez okna: kamera renderuje do obrazu o rozmiarze ekranu (`TARGET`,
//! świat `WORLD` na całym obrazie, więc cząstka ma ten sam rozmiar w pikselach co w aplikacji).
//! Bez okna nie ma vsync, fokusu ani kompozytora; pomiar to czas klatki (aktualizacja, render
//! i czekanie na GPU) w trybach:
//! - `draw`: sam render, bez kroków; stan po kilku krokach `--steps` (w kolejności siatki),
//! - `draw+step`: klatka z jednym krokiem symulacji (jak aplikacja przy 100 klatkach na sekundę).
//!
//! Warianty: MSAA (`--msaa`), format HDR kamery (`--hdr`). Wyniki w Parquet (`frame_ns`),
//! porównanie przed/po: `AB_BENCH=render tools/bench-ab/ab.sh`. Rozmiar ekranu i świata to
//! stałe (laptop 3600×2338 przy skali 2), żeby wyniki były porównywalne między przebiegami.
//! `cargo bench --bench render -- --help` pokazuje parametry.

#[path = "../common/mod.rs"]
mod common;
#[path = "../gpu/scenes.rs"]
mod scenes;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use arrow_array::{
  ArrayRef, Float32Array, RecordBatch, StringArray, UInt16Array, UInt32Array, UInt64Array,
};
use arrow_schema::{DataType, Field, Schema};
use bevy::prelude::*;
use clap::Parser;

use common::{Output, SimArgs, median, nanos, particle_spec, rng};
use partikl::gpu::headless::{Harness, Offscreen};
use partikl::gpu::{DEFAULT_MAX_CANDIDATES, MotionBlur, RenderQuality};
use scenes::{Scene, candidates_mean};

/// Świat jak na ekranie 3600×2338 przy skali 2 (jednostki logiczne).
const WORLD: Vec2 = Vec2::new(1800.0, 1169.0);
/// Rozmiar obrazu w pikselach fizycznych.
const TARGET: UVec2 = UVec2::new(3600, 2338);
const QUICK_MEASURED: usize = 100;

#[derive(Parser, Debug)]
struct Args {
  /// Liczby cząstek.
  #[arg(long, value_delimiter = ',', default_value = "500000")]
  sizes: Vec<usize>,
  /// Sceny (gęstości).
  #[arg(long, value_delimiter = ',', default_value = "uniform")]
  scenes: Vec<Scene>,
  /// Próbki MSAA kamery: 1 (wyłączone, domyślne w aplikacji), 2 albo 4.
  #[arg(long, value_delimiter = ',', default_value = "1")]
  msaa: Vec<u8>,
  /// Format głównej tekstury kamery: true = HDR (Rgba16Float, tonemapping), false = LDR
  /// (domyślny w aplikacji).
  #[arg(long, value_delimiter = ',', default_value = "false")]
  hdr: Vec<bool>,
  /// Tonemapping i dithering kamery (domyślne ustawienie Bevy); false = surowe kolory.
  #[arg(long, value_delimiter = ',', default_value = "true")]
  tonemap: Vec<bool>,
  /// Analityczne wygładzanie krawędzi w fragment shaderze (alpha blending), z MSAA 1.
  #[arg(long, value_delimiter = ',', default_value = "false")]
  aa: Vec<bool>,
  /// Tryby motion blur: off, elongation (domyślny), accumulation (klawisze ` 1 2).
  #[arg(long, value_delimiter = ',', default_value = "elongation", value_parser = parse_blur)]
  blur: Vec<MotionBlur>,
  /// Katalog na zrzuty (PNG, pełny obraz) pierwszej klatki trybu `draw` każdego wariantu.
  #[arg(long)]
  screenshots: Option<PathBuf>,
  /// Zamiast pomiaru: galeria porównań wyglądu w katalogu (PNG): ten sam stan (po
  /// `--gallery-steps` krokach rozbiegu, `--sizes`, `--seed`) w LDR i HDR oraz bez i z
  /// analitycznym AA, z kolorami jak w aplikacji, panele obok siebie (lewy = domyślny wygląd
  /// aplikacji), w skali 1:1 i 4×.
  #[arg(long)]
  gallery: Option<PathBuf>,
  /// Zamiast pomiaru: ślad symulacji w katalogu. Od `Scene::Uniform` (`--sizes`: pierwszy rozmiar,
  /// `--seed`, `--types`, `--option`, `--params`) `--gallery-steps` kroków; co `--snapshot-every`
  /// kroków (także w kroku 0) PNG całego świata w połowie rozdzielczości (`step_NNNNN_full.png`)
  /// i wycinek środka 900×700 w skali 1:1 (`step_NNNNN_crop.png`), kolory jak w aplikacji, oraz
  /// wiersz `stats.csv` (`step,nan_count,max_speed,kinetic_energy,candidates_mean`). Przy NaN
  /// kończy wcześniej.
  #[arg(long)]
  snapshots: Option<PathBuf>,
  /// Odstęp między zrzutami w trybie `--snapshots` (w krokach).
  #[arg(long, default_value_t = 250, value_parser = clap::value_parser!(u64).range(1..))]
  snapshot_every: u64,
  #[command(flatten)]
  sim: SimArgs,
  /// Tryby pomiaru: draw (sam render), draw+step (klatka z krokiem) i loop (pętla jak w
  /// aplikacji: prawdziwy stały krok i `StepBudget`, klatki bez przerwy; mierzy czas klatki i
  /// prędkość symulacji w % czasu rzeczywistego).
  #[arg(long, value_delimiter = ',', default_value = "draw,draw+step")]
  modes: Vec<String>,
  /// Rozgrzewka trybu loop w sekundach.
  #[arg(long, default_value_t = 2.0)]
  loop_warmup: f32,
  /// Czas pomiaru trybu loop w sekundach.
  #[arg(long, default_value_t = 5.0)]
  loop_seconds: f32,
  /// Kroki symulacji przed pomiarem (stan w kolejności siatki).
  #[arg(long, default_value_t = 5)]
  steps: u64,
  /// Kroki rozbiegu stanu w trybie `--gallery`.
  #[arg(long, default_value_t = 800)]
  gallery_steps: u64,
  /// Próg próbkowania sąsiadów w trybie `--gallery` (klawisz C w aplikacji).
  #[arg(long, default_value_t = DEFAULT_MAX_CANDIDATES, value_parser = clap::value_parser!(u32).range(1..))]
  max_candidates: u32,
  /// Ziarno macierzy sił i rozmieszczenia.
  #[arg(long, default_value_t = 0)]
  seed: u64,
  /// Podkroki GPU na takt (`Substeps`); dopisane do wariantu jako `kN`, gdy większe od 1.
  #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..=partikl::gpu::MAX_SUBSTEPS as i64))]
  substeps: u32,
  /// Liczba typów cząstek.
  #[arg(long, default_value_t = 3)]
  types: usize,
  /// Niemierzone klatki przed mierzonymi.
  #[arg(long, default_value_t = 10)]
  warmup: usize,
  /// Mierzone klatki na przypadek; domyślnie 60, z `--quick` `QUICK_MEASURED`.
  #[arg(long)]
  measured: Option<usize>,
  /// Katalog wyników.
  #[arg(long, default_value = ".artifacts/bench")]
  out_dir: PathBuf,
  /// Ustawienia porównań przed/po (`ab.sh`): `QUICK_MEASURED` klatek.
  #[arg(long)]
  quick: bool,
  /// Przekazywane przez `cargo bench`; ignorowane.
  #[arg(long, hide = true)]
  bench: bool,
}

fn parse_blur(s: &str) -> Result<MotionBlur, String> {
  match s {
    "off" => Ok(MotionBlur::Off),
    "elongation" => Ok(MotionBlur::Elongation),
    "accumulation" => Ok(MotionBlur::Accumulation),
    other => Err(format!("{other}: off, elongation, accumulation")),
  }
}

fn msaa(samples: u8) -> Msaa {
  match samples {
    1 => Msaa::Off,
    2 => Msaa::Sample2,
    4 => Msaa::Sample4,
    other => panic!("MSAA {other}: obsługiwane 1, 2, 4"),
  }
}

/// Iloczyn trzech list (wszystkie kombinacje).
fn iproduct<'a, A, B, C>(
  a: &'a [A],
  b: &'a [B],
  c: &'a [C],
) -> impl Iterator<Item = (&'a A, &'a B, &'a C)> {
  a.iter()
    .flat_map(move |x| b.iter().flat_map(move |y| c.iter().map(move |z| (x, y, z))))
}

/// Zapisuje ostatnią zrenderowaną klatkę jako PNG.
fn save_screenshot(harness: &mut Harness, dir: &std::path::Path, name: &str) {
  use bevy::asset::RenderAssetUsages;
  use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
  std::fs::create_dir_all(dir).expect("cannot create screenshot directory");
  let pixels = harness.target_pixels();
  let image = Image::new(
    Extent3d {
      width: TARGET.x,
      height: TARGET.y,
      depth_or_array_layers: 1,
    },
    TextureDimension::D2,
    pixels,
    TextureFormat::Rgba8UnormSrgb,
    RenderAssetUsages::default(),
  );
  image
    .try_into_dynamic()
    .expect("PNG")
    .save(dir.join(name))
    .expect("cannot save screenshot");
}

/// Wycinek `w`×`h` od `(x0, y0)` powiększony `scale` razy (najbliższy sąsiad), RGBA8.
fn panel(pixels: &[u8], x0: u32, y0: u32, w: u32, h: u32, scale: u32) -> Vec<u8> {
  let mut out = Vec::with_capacity((w * h * scale * scale * 4) as usize);
  for y in 0..h * scale {
    for x in 0..w * scale {
      let i = (((y0 + y / scale) * TARGET.x + x0 + x / scale) * 4) as usize;
      out.extend_from_slice(&pixels[i..i + 4]);
    }
  }
  out
}

/// Dwa panele `w`×`h` obok siebie, rozdzielone szarym pasem.
fn side_by_side(left: &[u8], right: &[u8], w: u32, h: u32) -> (Vec<u8>, u32) {
  const GAP: u32 = 16;
  let mut out = Vec::new();
  for y in 0..h as usize {
    let row = y * w as usize * 4;
    out.extend_from_slice(&left[row..row + w as usize * 4]);
    out.extend((0..GAP).flat_map(|_| [128u8, 128, 128, 255]));
    out.extend_from_slice(&right[row..row + w as usize * 4]);
  }
  (out, 2 * w + GAP)
}

fn save_png(path: &std::path::Path, width: u32, height: u32, rgba: Vec<u8>) {
  use bevy::asset::RenderAssetUsages;
  use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
  let image = Image::new(
    Extent3d {
      width,
      height,
      depth_or_array_layers: 1,
    },
    TextureDimension::D2,
    rgba,
    TextureFormat::Rgba8UnormSrgb,
    RenderAssetUsages::default(),
  );
  image
    .try_into_dynamic()
    .expect("PNG")
    .save(path)
    .expect("cannot save image");
}

/// Galeria porównań wyglądu: jeden stan (po rozbiegu), rysowany w parach wariantów.
fn gallery(args: &Args, dir: &std::path::Path) {
  std::fs::create_dir_all(dir).expect("cannot create gallery directory");
  let options = args.sim.sim_options();
  let n = args.sizes[0];
  let spec = || {
    let mut spec = particle_spec(args.types, args.seed);
    args.sim.apply_params(&mut spec);
    spec
  };
  let initial = Scene::Uniform.particles(n, args.types, WORLD, &mut rng(args.seed));
  // Rozbieg: stan z prawdziwej dynamiki (struktury), potem ten sam stan dla każdego wariantu.
  let Some(mut harness) = args
    .sim
    .harness(options.clone(), spec(), initial, WORLD, None)
  else {
    return;
  };
  harness.set_max_candidates(args.max_candidates);
  let state = harness.run(args.gallery_steps);
  drop(harness);
  let render = |quality: RenderQuality| -> Vec<u8> {
    let offscreen = Offscreen {
      size: TARGET,
      quality,
      app_colors: true,
      real_time: false,
    };
    let mut harness = args
      .sim
      .harness(
        options.clone(),
        spec(),
        state.clone(),
        WORLD,
        Some(offscreen),
      )
      .expect("GPU");
    harness.set_max_candidates(args.max_candidates);
    for _ in 0..6 {
      harness.update();
    }
    harness.target_pixels()
  };
  let base = RenderQuality::default();
  let pairs = [
    ("ldr_vs_hdr", base, RenderQuality { hdr: true, ..base }),
    (
      "noaa_vs_aa",
      base,
      RenderQuality {
        analytic_aa: true,
        ..base
      },
    ),
  ];
  // Środek obrazu: 900×700 pikseli fizycznych w skali 1:1, 225×175 w skali 4×.
  let (cx, cy) = (TARGET.x / 2, TARGET.y / 2);
  for (name, left, right) in pairs {
    let (a, b) = (render(left), render(right));
    for (scale, w, h) in [(1u32, 900u32, 700u32), (4, 225, 175)] {
      let (x0, y0) = (cx - w / 2, cy - h / 2);
      let (pa, pb) = (
        panel(&a, x0, y0, w, h, scale),
        panel(&b, x0, y0, w, h, scale),
      );
      let (image, width) = side_by_side(&pa, &pb, w * scale, h * scale);
      let path = dir.join(format!("{name}_{scale}x.png"));
      save_png(&path, width, h * scale, image);
      println!("{}", path.display());
    }
  }
}

/// Obraz pomniejszony `factor` razy (średnia z bloków), RGBA8.
fn downscale(pixels: &[u8], factor: u32) -> (Vec<u8>, u32, u32) {
  let (w, h) = (TARGET.x / factor, TARGET.y / factor);
  let mut out = Vec::with_capacity((w * h * 4) as usize);
  for y in 0..h {
    for x in 0..w {
      let mut sum = [0u32; 4];
      for dy in 0..factor {
        for dx in 0..factor {
          let i = (((y * factor + dy) * TARGET.x + x * factor + dx) * 4) as usize;
          for (c, s) in sum.iter_mut().enumerate() {
            *s += pixels[i + c] as u32;
          }
        }
      }
      out.extend(sum.iter().map(|s| (s / (factor * factor)) as u8));
    }
  }
  (out, w, h)
}

/// Ślad symulacji: zrzuty i statystyki co `--snapshot-every` kroków (patrz `--snapshots`).
fn snapshots(args: &Args, dir: &std::path::Path) {
  use std::io::Write;
  std::fs::create_dir_all(dir).expect("cannot create snapshot directory");
  let options = args.sim.sim_options();
  let n = args.sizes[0];
  let mut spec = particle_spec(args.types, args.seed);
  args.sim.apply_params(&mut spec);
  let reach = spec.params.reach();
  let initial = Scene::Uniform.particles(n, args.types, WORLD, &mut rng(args.seed));
  let offscreen = Offscreen {
    size: TARGET,
    quality: RenderQuality::default(),
    app_colors: true,
    real_time: false,
  };
  let Some(mut harness) = args
    .sim
    .harness(options, spec, initial, WORLD, Some(offscreen))
  else {
    return;
  };
  harness.set_max_candidates(args.max_candidates);
  harness.set_substeps(args.substeps);
  harness.set_stats(true);
  let mut csv = std::fs::File::create(dir.join("stats.csv")).expect("cannot create stats.csv");
  writeln!(
    csv,
    "step,nan_count,max_speed,kinetic_energy,candidates_mean"
  )
  .unwrap();
  let (cx, cy) = (TARGET.x / 2, TARGET.y / 2);
  // Bufory GPU powstają w pierwszych klatkach.
  for _ in 0..6 {
    harness.update();
  }
  let mut step = 0u64;
  loop {
    // Stan do liczenia gęstości; przy kroku 0 także statystyki (GPU liczy je dopiero po kroku).
    let particles = harness.run(0);
    let stats = if step == 0 {
      let finite =
        |p: &&partikl::gpu::GpuParticle| p.pos.iter().chain(&p.vel).all(|v| v.is_finite());
      let ok: Vec<_> = particles.iter().filter(finite).collect();
      let speed =
        |p: &&partikl::gpu::GpuParticle| (p.vel[0] * p.vel[0] + p.vel[1] * p.vel[1]).sqrt();
      (
        (particles.len() - ok.len()) as u32,
        ok.iter().map(speed).fold(0.0f32, f32::max),
        ok.iter()
          .map(|p| 0.5 * (speed(p) as f64).powi(2))
          .sum::<f64>() as f32,
      )
    } else {
      let s = harness.take_stats().expect("statystyki GPU");
      (s.nan_count, s.max_speed, s.kinetic_energy)
    };
    let candidates = candidates_mean(&particles, WORLD, reach);
    writeln!(
      csv,
      "{step},{},{},{},{candidates}",
      stats.0, stats.1, stats.2
    )
    .unwrap();
    csv.flush().unwrap();
    for _ in 0..6 {
      harness.update();
    }
    let pixels = harness.target_pixels();
    let (full, w, h) = downscale(&pixels, 2);
    save_png(&dir.join(format!("step_{step:05}_full.png")), w, h, full);
    let crop = panel(&pixels, cx - 450, cy - 350, 900, 700, 1);
    save_png(
      &dir.join(format!("step_{step:05}_crop.png")),
      900,
      700,
      crop,
    );
    println!(
      "krok {step:>6}: NaN {}, max |v| {:.1}, energia {:.3e}, kandydaci {candidates:.1}",
      stats.0, stats.1, stats.2
    );
    if stats.0 > 0 {
      println!("NaN w stanie: przerywam w kroku {step}");
      break;
    }
    if step >= args.gallery_steps {
      break;
    }
    let next = args.snapshot_every.min(args.gallery_steps - step);
    harness.step(next);
    step += next;
  }
  println!("wyniki: {}", dir.display());
}

fn main() {
  let args = Args::parse();
  if let Some(dir) = &args.snapshots {
    snapshots(&args, dir);
    return;
  }
  if let Some(dir) = &args.gallery {
    gallery(&args, dir);
    return;
  }
  let measured = args
    .measured
    .unwrap_or(if args.quick { QUICK_MEASURED } else { 60 });
  let schema = Arc::new(Schema::new(vec![
    Field::new("n", DataType::UInt32, false),
    Field::new("scene", DataType::Utf8, false),
    Field::new("variant", DataType::Utf8, false),
    Field::new("spec_seed", DataType::UInt64, false),
    Field::new("step_offset", DataType::UInt32, false),
    Field::new("candidates_mean", DataType::Float32, false),
    Field::new("rep", DataType::UInt16, false),
    Field::new("frame_ns", DataType::UInt64, false),
    Field::new("sim_speed", DataType::Float32, true),
  ]));
  let mut output = Output::new(
    "render",
    &args.out_dir,
    WORLD,
    args.warmup,
    measured,
    schema.clone(),
  );
  let options = args.sim.sim_options();
  println!(
    "{:>9} {:<9} {:<26} {:>9} {:>10} {:>8}",
    "n", "scene", "variant", "kandydaci", "klatka ms", "symul."
  );
  'cases: for &n in &args.sizes {
    for &scene in &args.scenes {
      for &samples in &args.msaa {
        for (&hdr, &tonemapping, &analytic_aa) in iproduct(&args.hdr, &args.tonemap, &args.aa) {
          for &blur in &args.blur {
            let state = scene.particles(n, args.types, WORLD, &mut rng(args.seed));
            let mut spec = particle_spec(args.types, args.seed);
            args.sim.apply_params(&mut spec);
            let candidates = candidates_mean(&state, WORLD, spec.params.reach());
            let quality = RenderQuality {
              msaa: msaa(samples),
              hdr,
              tonemapping,
              analytic_aa,
              motion_blur: blur,
              blur_scale: partikl::gpu::DEFAULT_BLUR_SCALE,
              hue_mix: partikl::gpu::DEFAULT_HUE_MIX,
            };
            let offscreen = Offscreen {
              size: TARGET,
              quality,
              app_colors: false,
              real_time: args.modes.iter().any(|m| m == "loop"),
            };
            let Some(mut harness) =
              args
                .sim
                .harness(options.clone(), spec, state, WORLD, Some(offscreen))
            else {
              break 'cases;
            };
            harness.set_substeps(args.substeps);
            harness.step(args.steps);
            for mode in &args.modes {
              // Prędkość symulacji na klatkę (tylko `loop`), reszta trybów: brak.
              let mut speeds: Vec<Option<f32>> = Vec::new();
              let samples_ns: Vec<u64> = if mode == "loop" {
                // Pętla jak w aplikacji: rozgrzewka (kompilacja, ułożenie stanu w kolejności siatki),
                // potem pomiar przez `--loop-seconds`; do pliku trafia ostatnie 65535 klatek.
                harness.run_loop(Duration::from_secs_f32(args.loop_warmup));
                let stats = harness.run_loop(Duration::from_secs_f32(args.loop_seconds));
                let keep = stats.frame_ns.len().min(u16::MAX as usize);
                let from = stats.frame_ns.len() - keep;
                speeds = stats.sim_speed[from..].to_vec();
                stats.frame_ns[from..].to_vec()
              } else {
                let mut frame = || {
                  let start = Instant::now();
                  match mode.as_str() {
                    "draw" => harness.update(),
                    "draw+step" => harness.step(1),
                    other => panic!("tryb {other}: draw, draw+step albo loop"),
                  }
                  nanos(start.elapsed())
                };
                let times: Vec<u64> = (0..args.warmup + measured).map(|_| frame()).collect();
                times[args.warmup..].to_vec()
              };
              let samples_ns = &samples_ns[..];
              let variant = format!(
                "msaa{samples} {} {} {} {mode}{}",
                if hdr { "hdr" } else { "ldr" },
                if tonemapping { "tm" } else { "raw" },
                if analytic_aa { "aa" } else { "noaa" },
                if args.substeps > 1 {
                  format!(" k{}", args.substeps)
                } else {
                  String::new()
                },
              ) + &args.sim.label()
                + &if blur == MotionBlur::Off {
                  String::new()
                } else {
                  format!(" blur={}", blur.label())
                };
              if let (Some(dir), "draw") = (&args.screenshots, mode.as_str()) {
                save_screenshot(
                  &mut harness,
                  dir,
                  &format!("{n}-{scene}-{}.png", variant.replace(' ', "_")),
                );
              }
              let rows = samples_ns.len();
              let batch = RecordBatch::try_new(
                schema.clone(),
                vec![
                  Arc::new(UInt32Array::from(vec![n as u32; rows])) as ArrayRef,
                  Arc::new(StringArray::from(vec![scene.to_string(); rows])),
                  Arc::new(StringArray::from(vec![variant.clone(); rows])),
                  Arc::new(UInt64Array::from(vec![args.seed; rows])),
                  Arc::new(UInt32Array::from(vec![args.steps as u32; rows])),
                  Arc::new(Float32Array::from(vec![candidates as f32; rows])),
                  Arc::new(UInt16Array::from((0..rows as u16).collect::<Vec<_>>())),
                  Arc::new(UInt64Array::from(samples_ns.to_vec())),
                  Arc::new(Float32Array::from(if speeds.is_empty() {
                    vec![None; rows]
                  } else {
                    speeds.clone()
                  })),
                ],
              )
              .unwrap();
              output.write(&batch);
              let mut floats: Vec<f64> = samples_ns.iter().map(|&t| t as f64).collect();
              let frame_ms = median(&mut floats) / 1e6;
              let speed = if speeds.is_empty() {
                "-".to_string()
              } else {
                let mut s: Vec<f64> = speeds.iter().flatten().map(|&v| v as f64 * 100.0).collect();
                format!("{:.0}%", median(&mut s))
              };
              println!(
                "{n:>9} {scene:<9} {variant:<26} {candidates:>9.0} {frame_ms:>10.2} {speed:>8}"
              );
            }
          }
        }
      }
    }
  }
  println!("wyniki: {}", output.path.display());
  output.finish();
}
