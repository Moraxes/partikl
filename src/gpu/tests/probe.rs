//! Sonda wykrywania struktur na konkretnej macierzy: zapis historii z GPU do `.cache/probe/` i
//! obrazy wyników analizy z tej historii (bez GPU, szybkie iteracje nad metodą).
//!
//! - `probe_record`: macierz `PROBE_SPEC` (ścieżka `.ron` względem repo; domyślnie najnowszy
//!   `spec-*.ron`), świat `PROBE_WORLD` (ekran), `PROBE_N` cząstek (100 000), migawki co `window_stride` kroków od
//!   `PROBE_FROM` (2000) do `PROBE_TO` (4000) do `.cache/probe/<nazwa>.bin`.
//! - `probe_render`: analiza w krokach `PROBE_AT` (po przecinku; domyślnie co 250 w zapisanym
//!   zakresie) z historią okna przed nimi; obrazy PNG do `PROBE_OUT` (katalog, wymagany):
//!   `<krok>.png` (cząstki w strukturach w kolorze struktury, w jądrach bez struktury ciemne, gaz
//!   szary) i podsumowanie na stderr. Progi analizy jak w `structures` (`STRUCT_ANALYSIS`).
//!
//! `gate-run --resource cargo --resource gpu -- cargo test --release --quiet probe_record -- --ignored --nocapture`

use super::macro_stats::{MS_N, env_setup};
use super::*;
use crate::observe;
use partikl_analysis::{Analysis, Frame, History, Params, Snapshot, analyze};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const MAGIC: &[u8; 8] = b"PRTKPRB1";

fn root() -> &'static Path {
  Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn spec_path() -> PathBuf {
  if let Ok(p) = std::env::var("PROBE_SPEC") {
    return root().join(p);
  }
  let mut specs: Vec<PathBuf> = std::fs::read_dir(root())
    .unwrap()
    .filter_map(|e| e.ok().map(|e| e.path()))
    .filter(|p| {
      p.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with("spec-") && n.ends_with(".ron"))
    })
    .collect();
  specs.sort();
  specs.pop().expect("brak spec-*.ron w katalogu repo")
}

fn cache_path(spec: &Path) -> PathBuf {
  let name = spec.file_stem().unwrap().to_str().unwrap();
  // Świat inny niż domyślny: osobny plik.
  let world = std::env::var("PROBE_WORLD").map_or(String::new(), |w| format!("-{w}"));
  root()
    .join(".cache/probe")
    .join(format!("{name}{world}.bin"))
}

/// Świat `PROBE_WORLD=SZERxWYS` (domyślnie ekran MacBooka 1512×982, jak w aplikacji na pełnym
/// ekranie: świat = ekran w punktach logicznych).
fn probe_world() -> Vec2 {
  let Ok(s) = std::env::var("PROBE_WORLD") else {
    return super::structures::APP_WORLD;
  };
  let (w, h) = s.split_once('x').expect("PROBE_WORLD: SZERxWYS");
  Vec2::new(w.parse().unwrap(), h.parse().unwrap())
}

fn env_u64(name: &str, default: u64) -> u64 {
  std::env::var(name).map_or(default, |s| s.parse().expect(name))
}

/// Zapisana historia: gatunki i migawki (po id).
pub(super) struct Recording {
  pub world: [f32; 2],
  pub types: usize,
  pub species: Vec<u32>,
  pub frames: Vec<Frame>,
}

impl Recording {
  fn write(&self, path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut out = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    out.write_all(MAGIC).unwrap();
    let n = self.species.len() as u64;
    for v in [n, self.types as u64, self.frames.len() as u64] {
      out.write_all(&v.to_le_bytes()).unwrap();
    }
    for w in self.world {
      out.write_all(&w.to_le_bytes()).unwrap();
    }
    out.write_all(bytemuck::cast_slice(&self.species)).unwrap();
    for f in &self.frames {
      out.write_all(&f.step.to_le_bytes()).unwrap();
      out.write_all(bytemuck::cast_slice(&f.pos)).unwrap();
      out.write_all(bytemuck::cast_slice(&f.vel)).unwrap();
    }
  }

  pub(super) fn read(path: &Path) -> Recording {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
      .unwrap_or_else(|e| panic!("{}: {e} (najpierw probe_record)", path.display()))
      .read_to_end(&mut bytes)
      .unwrap();
    assert_eq!(&bytes[..8], MAGIC);
    let mut at = 8;
    let mut take = |len: usize| {
      let s = &bytes[at..at + len];
      at += len;
      s.to_vec()
    };
    let u = |b: Vec<u8>| u64::from_le_bytes(b.try_into().unwrap());
    let n = u(take(8)) as usize;
    let types = u(take(8)) as usize;
    let count = u(take(8)) as usize;
    let world = [
      f32::from_le_bytes(take(4).try_into().unwrap()),
      f32::from_le_bytes(take(4).try_into().unwrap()),
    ];
    let species: Vec<u32> = bytemuck::pod_collect_to_vec(&take(4 * n));
    let frames = (0..count)
      .map(|_| Frame {
        step: u(take(8)),
        pos: bytemuck::pod_collect_to_vec(&take(8 * n)),
        vel: bytemuck::pod_collect_to_vec(&take(8 * n)),
      })
      .collect();
    Recording {
      world,
      types,
      species,
      frames,
    }
  }

  /// Migawka kroku `step` (wiersze po id) i historia okna `params` przed nią (z nią).
  pub(super) fn at(&self, step: u64, params: &Params) -> (Snapshot, History) {
    let k = self
      .frames
      .iter()
      .position(|f| f.step == step)
      .unwrap_or_else(|| panic!("brak migawki kroku {step}"));
    let f = &self.frames[k];
    let snapshot = Snapshot {
      step,
      world: self.world,
      types: self.types,
      pos: f.pos.clone(),
      vel: f.vel.clone(),
      species: self.species.clone(),
      id: (0..self.species.len() as u32).collect(),
    };
    let mut history = History::new(params.window_frames);
    let first = (k + 1).saturating_sub(params.window_frames);
    for f in &self.frames[first..=k] {
      history.push(f.clone());
    }
    (snapshot, history)
  }
}

#[test]
#[ignore = "sonda: uruchamiana ręcznie, zapisuje do .cache/probe/"]
fn probe_record() {
  let path = spec_path();
  let spec = crate::loading::load_spec(&path).unwrap_or_else(|e| panic!("{path:?}: {e:?}"));
  let types = spec.interactions.len();
  let (options, spec) = env_setup(spec);
  let params = Params::default();
  let from = env_u64("PROBE_FROM", 2000);
  let to = env_u64("PROBE_TO", 4000);
  let seed = env_u64("PROBE_SEED", 0);
  let mut rng = StdRng::seed_from_u64(7000 + seed);
  let world = probe_world();
  let n = env_u64("PROBE_N", MS_N as u64) as usize;
  let particles = initial_particles(n, types, world, &mut rng);
  let Some(mut harness) = Harness::new(options, spec, particles, world) else {
    return;
  };
  let started = std::time::Instant::now();
  let mut state = harness.run(from);
  let mut frames = Vec::new();
  let mut species = Vec::new();
  let mut step = from;
  loop {
    let snap = observe::snapshot(&state, world, types, step);
    if species.is_empty() {
      species = vec![0; snap.len()];
      for (i, &id) in snap.id.iter().enumerate() {
        species[id as usize] = snap.species[i];
      }
    }
    frames.push(Frame::from_snapshot(&snap));
    if step >= to {
      break;
    }
    state = harness.run(params.window_stride);
    step += params.window_stride;
  }
  let rec = Recording {
    world: world.to_array(),
    types,
    species,
    frames,
  };
  let out = cache_path(&path);
  rec.write(&out);
  eprintln!(
    "{}: {} migawek ({:.0} s)",
    out.display(),
    rec.frames.len(),
    started.elapsed().as_secs_f64()
  );
}

/// Kolor struktury `s` (złoty kąt odcienia, pełne nasycenie).
pub(super) fn label_color(s: u32) -> [u8; 3] {
  let h = (s as f32 * 0.618_034).fract() * 6.0;
  let x = 1.0 - (h % 2.0 - 1.0).abs();
  let (r, g, b) = match h as u32 {
    0 => (1.0, x, 0.0),
    1 => (x, 1.0, 0.0),
    2 => (0.0, 1.0, x),
    3 => (0.0, x, 1.0),
    4 => (x, 0.0, 1.0),
    _ => (1.0, 0.0, x),
  };
  let c = |v: f32| (55.0 + 200.0 * v) as u8;
  [c(r), c(g), c(b)]
}

/// Obraz świata w skali `scale` piksela na jednostkę: kolor cząstki z `color(id)`.
pub(super) fn render_png(
  path: &Path,
  world: [f32; 2],
  scale: f32,
  pos: &[[f32; 2]],
  color: impl Fn(usize) -> Option<[u8; 3]>,
) {
  let w = (world[0] * scale) as usize;
  let h = (world[1] * scale) as usize;
  let mut img = vec![0u8; w * h * 4];
  for px in img.chunks_mut(4) {
    px[3] = 255;
  }
  // Najpierw bez koloru specjalnego (tło), potem reszta na wierzchu.
  for pass in 0..2 {
    for (id, p) in pos.iter().enumerate() {
      let Some(c) = color(id) else { continue };
      let bright = c.iter().any(|&v| v > 120);
      if (pass == 1) != bright {
        continue;
      }
      let x = ((p[0] / world[0] + 0.5).rem_euclid(1.0) * w as f32) as usize;
      let y = ((0.5 - p[1] / world[1]).rem_euclid(1.0) * h as f32) as usize;
      let i = 4 * (y.min(h - 1) * w + x.min(w - 1));
      img[i..i + 3].copy_from_slice(&c);
    }
  }
  let mut ffmpeg = Command::new("ffmpeg")
    .args([
      "-y",
      "-loglevel",
      "error",
      "-f",
      "rawvideo",
      "-pix_fmt",
      "rgba",
      "-s",
    ])
    .arg(format!("{w}x{h}"))
    .args(["-i", "-", "-frames:v", "1"])
    .arg(path)
    .stdin(Stdio::piped())
    .spawn()
    .expect("ffmpeg");
  ffmpeg.stdin.take().unwrap().write_all(&img).unwrap();
  assert!(ffmpeg.wait().unwrap().success());
}

pub(super) fn probe_steps(rec: &Recording, params: &Params) -> Vec<u64> {
  if let Ok(s) = std::env::var("PROBE_AT") {
    return s.split(',').map(|x| x.trim().parse().unwrap()).collect();
  }
  let first = rec.frames[params.window_frames - 1].step;
  rec
    .frames
    .iter()
    .map(|f| f.step)
    .filter(|&s| s >= first && s % 250 == 0)
    .collect()
}

pub(super) fn summarize(a: &Analysis, n: usize) -> String {
  let in_cores: usize = a.cores.cores.iter().map(|c| c.members.len()).sum();
  let in_structures: u32 = a.structures.iter().map(|s| s.particles).sum();
  let mut big: Vec<String> = a
    .structures
    .iter()
    .take(5)
    .map(|s| format!("{}j/{}c {:?}", s.cores.len(), s.particles, s.motion_kind))
    .collect();
  if a.structures.len() > 5 {
    big.push("…".into());
  }
  format!(
    "jąder {} ({:.0}% cząstek), struktur {} ({:.0}% cząstek): {}",
    a.cores.cores.len(),
    100.0 * in_cores as f64 / n as f64,
    a.structures.len(),
    100.0 * f64::from(in_structures) / n as f64,
    big.join(", ")
  )
}

#[test]
#[ignore = "sonda: uruchamiana ręcznie, czyta .cache/probe/"]
fn probe_render() {
  let out = PathBuf::from(std::env::var("PROBE_OUT").expect("PROBE_OUT: katalog wyniku"));
  std::fs::create_dir_all(&out).unwrap();
  let rec = Recording::read(&cache_path(&spec_path()));
  let params = super::structures::analysis_params();
  let scale: f32 = std::env::var("PROBE_SCALE").map_or(0.5, |s| s.parse().unwrap());
  for step in probe_steps(&rec, &params) {
    let (snapshot, history) = rec.at(step, &params);
    let a = analyze(&snapshot, &history, &params);
    eprintln!("{step}: {}", summarize(&a, snapshot.len()));
    render_png(
      &out.join(format!("{step}.png")),
      rec.world,
      scale,
      &snapshot.pos,
      |id| {
        let core = a.cores.labels[id];
        let s = a.particle_structure(id as u32);
        Some(if s != partikl_analysis::NONE {
          label_color(s)
        } else if core != partikl_analysis::NONE {
          [70, 70, 110]
        } else {
          [45, 45, 45]
        })
      },
    );
    render_png(
      &out.join(format!("{step}-species.png")),
      rec.world,
      scale,
      &snapshot.pos,
      |id| Some(label_color(1000 + rec.species[id] * 7)),
    );
  }
}

/// Przegląd dużych jąder: ile z nich należy do struktury, ich wiązania i czy stan w historii jest
/// określony (większość członków razem).
#[test]
#[ignore = "sonda: uruchamiana ręcznie, czyta .cache/probe/"]
fn probe_big_cores() {
  let rec = Recording::read(&cache_path(&spec_path()));
  let params = Params::default();
  let min: usize = std::env::var("PROBE_BIG").map_or(300, |s| s.parse().unwrap());
  for step in probe_steps(&rec, &params) {
    let (snapshot, history) = rec.at(step, &params);
    let a = analyze(&snapshot, &history, &params);
    let mut line = Vec::new();
    for (c, core) in a.cores.cores.iter().enumerate() {
      if core.members.len() < min {
        continue;
      }
      let class = a.classes[c];
      let edges: Vec<&partikl_analysis::Bond> = a
        .bonds
        .iter()
        .filter(|b| b.edge.a as usize == c || b.edge.b as usize == c)
        .collect();
      let bonded = edges.iter().filter(|b| b.bonded()).count();
      let nohist = edges.iter().filter(|b| b.stability.is_none()).count();
      // Jak w `bonds::state_in_frame`: ilu obecnych członków było w najstarszej migawce okna
      // bliżej niż 2·max(r, eps) od mediany ich położeń.
      let first = history.frames().next().unwrap();
      let torus = snapshot.torus();
      let reach = 2.0 * core.radius.max(params.eps);
      let p0 = first.pos[core.members[0] as usize].map(f64::from);
      let deltas: Vec<[f64; 2]> = core
        .members
        .iter()
        .map(|&id| torus.delta(p0, first.pos[id as usize].map(f64::from)))
        .collect();
      let median: [f64; 2] = std::array::from_fn(|k| {
        let mut axis: Vec<f64> = deltas.iter().map(|d| d[k]).collect();
        let mid = axis.len() / 2;
        *axis.select_nth_unstable_by(mid, f64::total_cmp).1
      });
      let kept = deltas
        .iter()
        .filter(|d| (d[0] - median[0]).hypot(d[1] - median[1]) <= reach)
        .count();
      let kept40 = deltas
        .iter()
        .filter(|d| (d[0] - median[0]).hypot(d[1] - median[1]) <= 40.0)
        .count();
      line.push(format!(
        "{}c r{:.0} |v|{:.0} {:?} kraw {}/{} bez hist {} razem {:.0}% (w 40: {:.0}%)",
        core.members.len(),
        core.radius,
        core.vel[0].hypot(core.vel[1]),
        class,
        bonded,
        edges.len(),
        nohist,
        100.0 * kept as f64 / core.members.len() as f64,
        100.0 * kept40 as f64 / core.members.len() as f64
      ));
    }
    eprintln!("{step}:\n  {}", line.join("\n  "));
  }
}

/// Anatomia radialna największych struktur: liczby na stderr i mozaika kafli (gatunki, środek
/// gęstości jako biały krzyżyk) `PROBE_OUT/<krok>-radial.png`, kafle wierszami w kolejności wypisania.
#[test]
#[ignore = "sonda: uruchamiana ręcznie, czyta .cache/probe/"]
fn probe_radial() {
  use partikl_analysis::radial::structure_anatomy;
  let out = PathBuf::from(std::env::var("PROBE_OUT").expect("PROBE_OUT: katalog wyniku"));
  std::fs::create_dir_all(&out).unwrap();
  let rec = Recording::read(&cache_path(&spec_path()));
  let params = Params::default();
  const TILE: usize = 240;
  const SPAN: f64 = 120.0;
  const COLS: usize = 6;
  const ROWS: usize = 4;
  for step in probe_steps(&rec, &params) {
    let (snapshot, history) = rec.at(step, &params);
    let a = analyze(&snapshot, &history, &params);
    let torus = snapshot.torus();
    let mut img = vec![0u8; COLS * TILE * ROWS * TILE * 4];
    eprintln!("{step}:");
    let mut tile = 0;
    for s in 0..a.structures.len() {
      if tile == COLS * ROWS {
        break;
      }
      let Some(r) = structure_anatomy(&a, &snapshot, s) else {
        continue;
      };
      let st = &a.structures[s];
      eprintln!(
        "  #{tile:2} {:?} {}j/{}c: {} r10 {:.1} r50 {:.1} r90 {:.1} konc {:.1} dipol {:.2} kwadr {:.2} wir {:+.2} dopływ {:+.2} warstwy {:?}",
        st.kind,
        st.cores.len(),
        st.particles,
        r.kind.label(),
        r.r10,
        r.r50,
        r.r90,
        r.concentration,
        r.dipole,
        r.quadrupole,
        r.swirl,
        r.inflow,
        r.layering
          .iter()
          .map(|x| x.map(|v| (v * 10.0).round() / 10.0))
          .collect::<Vec<_>>()
      );
      let (ox, oy) = ((tile % COLS) * TILE, (tile / COLS) * TILE);
      let center = torus.wrap(r.center);
      let mut put = |x: f64, y: f64, c: [u8; 3]| {
        let px = ((x / SPAN + 0.5) * TILE as f64) as isize;
        let py = ((0.5 - y / SPAN) * TILE as f64) as isize;
        if (0..TILE as isize).contains(&px) && (0..TILE as isize).contains(&py) {
          let i = 4 * ((oy + py as usize) * COLS * TILE + ox + px as usize);
          img[i..i + 3].copy_from_slice(&c);
          img[i + 3] = 255;
        }
      };
      // Wszystkie cząstki w kaflu (także spoza struktury, przygaszone).
      for i in 0..snapshot.len() {
        let d = torus.delta(center, snapshot.pos_f64(i));
        if d[0].abs() > SPAN / 2.0 || d[1].abs() > SPAN / 2.0 {
          continue;
        }
        let mut c = label_color(1000 + snapshot.species[i] * 7);
        if a.particle_structure(snapshot.id[i]) != s as u32 {
          c = c.map(|v| v / 3);
        }
        put(d[0], d[1], c);
      }
      for k in -4..=4 {
        put(f64::from(k) * 0.5, 0.0, [255; 3]);
        put(0.0, f64::from(k) * 0.5, [255; 3]);
      }
      tile += 1;
    }
    for px in img.chunks_mut(4) {
      px[3] = 255;
    }
    let path = out.join(format!("{step}-radial.png"));
    let mut ffmpeg = Command::new("ffmpeg")
      .args([
        "-y",
        "-loglevel",
        "error",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgba",
        "-s",
      ])
      .arg(format!("{}x{}", COLS * TILE, ROWS * TILE))
      .args(["-i", "-", "-frames:v", "1"])
      .arg(&path)
      .stdin(Stdio::piped())
      .spawn()
      .expect("ffmpeg");
    ffmpeg.stdin.take().unwrap().write_all(&img).unwrap();
    assert!(ffmpeg.wait().unwrap().success());
  }
}

/// Trwałość przynależności: rozkład w jądrach, udział przelotnych w największych strukturach, czas
/// analizy; obraz `PROBE_OUT/<krok>-persistence.png` (przelotne czerwone, trwałe turkusowe, gaz
/// szary).
#[test]
#[ignore = "sonda: uruchamiana ręcznie, czyta .cache/probe/"]
fn probe_persistence() {
  use partikl_analysis::persistence::TRANSIENT_BELOW;
  let out = PathBuf::from(std::env::var("PROBE_OUT").expect("PROBE_OUT: katalog wyniku"));
  std::fs::create_dir_all(&out).unwrap();
  let rec = Recording::read(&cache_path(&spec_path()));
  let params = super::structures::analysis_params();
  let scale: f32 = std::env::var("PROBE_SCALE").map_or(1.0, |s| s.parse().unwrap());
  for step in probe_steps(&rec, &params) {
    let (snapshot, history) = rec.at(step, &params);
    let started = std::time::Instant::now();
    let a = analyze(&snapshot, &history, &params);
    let elapsed = started.elapsed();
    let p = a.persistence.as_ref().expect("historia");
    let in_core: Vec<f32> = (0..snapshot.len())
      .filter(|&id| a.cores.labels[id] != partikl_analysis::NONE)
      .map(|id| p[id])
      .collect();
    let transient = in_core.iter().filter(|&&x| x < TRANSIENT_BELOW).count();
    let mut per: Vec<String> = Vec::new();
    for (s, st) in a.structures.iter().enumerate().take(6) {
      let ids = st
        .cores
        .iter()
        .flat_map(|&c| a.cores.cores[c as usize].members.iter().copied());
      let (mut t, mut all) = (0, 0);
      for id in ids {
        all += 1;
        t += usize::from(p[id as usize] < TRANSIENT_BELOW);
      }
      per.push(format!(
        "#{s} {:?} {all}c: {:.0}%",
        st.kind,
        100.0 * t as f64 / all as f64
      ));
    }
    eprintln!(
      "{step} ({elapsed:.0?}): w jądrach przelotnych {:.1}%; {}",
      100.0 * transient as f64 / in_core.len().max(1) as f64,
      per.join(", ")
    );
    render_png(
      &out.join(format!("{step}-persistence.png")),
      rec.world,
      scale,
      &snapshot.pos,
      |id| {
        Some(if a.cores.labels[id] == partikl_analysis::NONE {
          [45, 45, 45]
        } else {
          let x = p[id];
          [
            (255.0 * (1.0 - x)) as u8,
            (255.0 * x) as u8,
            (255.0 * x) as u8,
          ]
        })
      },
    );
  }
}

/// Hierarchia gęstości wobec zwykłego DBSCAN-u: ile jąder bez zmian, podzielonych i nowych, na
/// jakich poziomach wybrano jądra; obraz `PROBE_OUT/<krok>-levels.png` (odcień = poziom
/// narodzin: czerwony największy promień, fiolet najmniejszy; szary gaz).
#[test]
#[ignore = "sonda: uruchamiana ręcznie, czyta .cache/probe/"]
fn probe_hierarchy() {
  use partikl_analysis::NONE;
  use partikl_analysis::cores::find_cores;
  use partikl_analysis::hierarchy::density_cores;
  let out = PathBuf::from(std::env::var("PROBE_OUT").expect("PROBE_OUT: katalog wyniku"));
  std::fs::create_dir_all(&out).unwrap();
  let rec = Recording::read(&cache_path(&spec_path()));
  let mut params = super::structures::analysis_params();
  params.hierarchy = true;
  for step in probe_steps(&rec, &params) {
    let (snapshot, _) = rec.at(step, &params);
    let base = find_cores(&snapshot, &params);
    let started = std::time::Instant::now();
    let (hier, tree) = density_cores(&snapshot, &params);
    let elapsed = started.elapsed();
    // Dla każdego jądra bazowego: na ile jąder hierarchii (≥ 8 wspólnych cząstek) się dzieli.
    let mut split = 0;
    let mut same = 0;
    let mut biggest: Vec<(usize, usize)> = Vec::new();
    for core in &base.cores {
      let mut parts: Vec<u32> = core
        .members
        .iter()
        .map(|&id| hier.labels[id as usize])
        .filter(|&l| l != NONE)
        .collect();
      parts.sort_unstable();
      let big = parts
        .chunk_by(|a, b| a == b)
        .filter(|r| r.len() >= 8)
        .count();
      if big >= 2 {
        split += 1;
        biggest.push((core.members.len(), big));
      } else if big == 1 {
        same += 1;
      }
    }
    biggest.sort_unstable_by(|a, b| b.cmp(a));
    let mut by_level = vec![0usize; tree.eps.len()];
    for &k in &tree.core_cluster {
      by_level[tree.clusters[k as usize].birth] += 1;
    }
    let in_base = base.labels.iter().filter(|&&l| l != NONE).count();
    let in_hier = hier.labels.iter().filter(|&&l| l != NONE).count();
    eprintln!(
      "{step} ({elapsed:.0?}): jąder {} → {}, w jądrach {:.1}% → {:.1}%; bazowe: bez zmian {same}, \
       podzielone {split} (największe {:?}); poziomy narodzin {:?} (eps {:?})",
      base.cores.len(),
      hier.cores.len(),
      100.0 * in_base as f64 / snapshot.len() as f64,
      100.0 * in_hier as f64 / snapshot.len() as f64,
      &biggest[..biggest.len().min(6)],
      by_level,
      tree
        .eps
        .iter()
        .map(|e| (e * 10.0).round() / 10.0)
        .collect::<Vec<_>>()
    );
    let levels = tree.eps.len() as f32;
    render_png(
      &out.join(format!("{step}-levels.png")),
      rec.world,
      1.0,
      &snapshot.pos,
      |id| {
        let l = hier.labels[id];
        Some(if l == NONE {
          [45, 45, 45]
        } else {
          let birth = tree.clusters[tree.core_cluster[l as usize] as usize].birth as f32;
          let h = (0.8 * birth / (levels - 1.0)).clamp(0.0, 0.8);
          label_color_hue(h)
        })
      },
    );
  }
}

/// Kolor o odcieniu `h` w [0, 1).
fn label_color_hue(h: f32) -> [u8; 3] {
  let h6 = h * 6.0;
  let x = 1.0 - (h6 % 2.0 - 1.0).abs();
  let (r, g, b) = match h6 as u32 {
    0 => (1.0, x, 0.0),
    1 => (x, 1.0, 0.0),
    2 => (0.0, 1.0, x),
    3 => (0.0, x, 1.0),
    4 => (x, 0.0, 1.0),
    _ => (1.0, 0.0, x),
  };
  let c = |v: f32| (55.0 + 200.0 * v) as u8;
  [c(r), c(g), c(b)]
}

/// Czas analizy (ostatnia zapisana migawka z historią) w wariantach: bez hierarchii, z hierarchią,
/// z metryką z prędkością; osobno etapy (DBSCAN, hierarchia, trwałość).
#[test]
#[ignore = "sonda: uruchamiana ręcznie, czyta .cache/probe/"]
fn probe_timing() {
  use partikl_analysis::cores::find_cores;
  use partikl_analysis::hierarchy::density_cores;
  use partikl_analysis::persistence::particle_persistence;
  let rec = Recording::read(&cache_path(&spec_path()));
  let base = super::structures::analysis_params();
  let step = rec.frames.last().unwrap().step;
  let (snapshot, history) = rec.at(step, &base);
  let time = |f: &dyn Fn()| {
    f();
    let started = std::time::Instant::now();
    for _ in 0..3 {
      f();
    }
    started.elapsed() / 3
  };
  for (name, params) in [
    (
      "bez hierarchii",
      Params {
        hierarchy: false,
        ..base
      },
    ),
    (
      "hierarchia",
      Params {
        hierarchy: true,
        ..base
      },
    ),
    (
      "hierarchia + τ 0,05",
      Params {
        hierarchy: true,
        velocity_tau: 0.05,
        ..base
      },
    ),
    (
      "bez hierarchii + τ 0,05",
      Params {
        hierarchy: false,
        velocity_tau: 0.05,
        ..base
      },
    ),
  ] {
    let total = time(&|| {
      analyze(&snapshot, &history, &params);
    });
    let dbscan = time(&|| {
      find_cores(&snapshot, &params);
    });
    let tree = time(&|| {
      density_cores(&snapshot, &params);
    });
    let cores = find_cores(&snapshot, &params);
    let persistence = time(&|| {
      particle_persistence(&snapshot, &history, &cores, &params);
    });
    eprintln!(
      "{} cząstek, {name}: analiza {total:.0?} (DBSCAN {dbscan:.0?}, hierarchia {tree:.0?}, trwałość {persistence:.0?})",
      snapshot.len()
    );
  }
}

/// Czas DBSCAN-u na każdym poziomie hierarchii (z `STRUCT_ANALYSIS`).
#[test]
#[ignore = "sonda: uruchamiana ręcznie, czyta .cache/probe/"]
fn probe_level_timing() {
  use partikl_analysis::cores::find_cores;
  use partikl_analysis::hierarchy::levels;
  let rec = Recording::read(&cache_path(&spec_path()));
  let params = super::structures::analysis_params();
  let step = rec.frames.last().unwrap().step;
  let (snapshot, _) = rec.at(step, &params);
  for eps in levels(&params) {
    let p = Params { eps, ..params };
    let started = std::time::Instant::now();
    let cores = find_cores(&snapshot, &p);
    eprintln!(
      "eps {eps:.1}: {:.0?}, jąder {}",
      started.elapsed(),
      cores.cores.len()
    );
  }
}
