//! Dane syntetyczne z plan, etap 0: sceny o znanej odpowiedzi. Jądro to kropla `DROPLET` cząstek o
//! promieniu `DROPLET_RADIUS`, w tle gaz. Każda cząstka ma znany ruch, więc z jednej sceny da się
//! wziąć migawkę w dowolnym kroku i historię przed nią.

use rand::prelude::*;

use crate::params::Params;
use crate::snapshot::{Frame, History, Snapshot};
use crate::torus::Torus;

/// Cząstek w kropli.
pub const DROPLET: usize = 20;
/// Promień kropli.
pub const DROPLET_RADIUS: f64 = 2.0;
/// Odstęp sąsiednich jąder w łańcuchach i siatkach (w pierścieniu 20–40).
pub const SPACING: f64 = 22.0;
/// Gęstość gazu w tle (cząstek na jednostkę pola); przy `eps = 5` nie tworzy jąder.
pub const GAS_DENSITY: f64 = 0.002;
/// Drganie położeń (odchylenie jednostajne ±) i prędkości cząstek w jądrach.
const JITTER: f64 = 0.2;
const VEL_JITTER: f64 = 0.5;

/// Ruch cząstki od chwili 0.
#[derive(Clone, Copy, Debug)]
enum Path {
  /// Stoi.
  Fixed,
  /// Stała prędkość.
  Linear([f64; 2]),
  /// Obrót wokół `center` z prędkością kątową `omega`; pozycja bazowa to punkt w chwili 0.
  Rotate { center: [f64; 2], omega: f64 },
  /// Stała prędkość plus drganie `amplitude·sin(rate·t + phase)` (wspólne dla kropli).
  Wobble {
    velocity: [f64; 2],
    amplitude: [f64; 2],
    rate: f64,
    phase: f64,
  },
}

#[derive(Clone, Copy, Debug)]
struct Particle {
  base: [f64; 2],
  species: u32,
  path: Path,
  /// Jądro prawdziwe (indeks w `Scene::truth`); `None` to gaz.
  core: Option<u32>,
}

/// Jądro, które analiza powinna znaleźć.
#[derive(Clone, Copy, Debug)]
pub struct TrueCore {
  /// Środek w chwili 0.
  pub center: [f64; 2],
  pub species: u32,
}

/// Scena: cząstki ze znanym ruchem.
#[derive(Clone, Debug)]
pub struct Scene {
  pub world: [f32; 2],
  pub types: usize,
  particles: Vec<Particle>,
  /// Jądra w kolejności budowy sceny (np. wzdłuż łańcucha).
  pub truth: Vec<TrueCore>,
  seed: u64,
}

impl Scene {
  pub fn new(world: [f32; 2], types: usize, seed: u64) -> Self {
    Scene {
      world,
      types,
      particles: Vec::new(),
      truth: Vec::new(),
      seed,
    }
  }

  pub fn len(&self) -> usize {
    self.particles.len()
  }

  pub fn is_empty(&self) -> bool {
    self.particles.is_empty()
  }

  fn rng(&self, salt: u64) -> StdRng {
    StdRng::seed_from_u64(self.seed ^ salt.wrapping_mul(0x9e37_79b9_7f4a_7c15))
  }

  /// Dokłada kroplę jednego gatunku o środku `center` poruszającą się `path`.
  fn droplet(&mut self, center: [f64; 2], species: u32, path: Path) {
    let mut rng = self.rng(self.particles.len() as u64 + 1);
    let core = self.truth.len() as u32;
    self.truth.push(TrueCore { center, species });
    for _ in 0..DROPLET {
      let r = DROPLET_RADIUS * rng.random::<f64>().sqrt();
      let (s, c) = (rng.random::<f64>() * std::f64::consts::TAU).sin_cos();
      self.particles.push(Particle {
        base: [center[0] + r * c, center[1] + r * s],
        species,
        path,
        core: Some(core),
      });
    }
  }

  /// Kropla nieruchoma.
  pub fn fixed_droplet(&mut self, center: [f64; 2], species: u32) {
    self.droplet(center, species, Path::Fixed);
  }

  /// Kropla w ruchu jednostajnym.
  pub fn moving_droplet(&mut self, center: [f64; 2], species: u32, velocity: [f64; 2]) {
    self.droplet(center, species, Path::Linear(velocity));
  }

  /// Gaz: `GAS_DENSITY` cząstek na jednostkę pola, losowe prędkości ±100, z dala (co najmniej
  /// `clearance`) od dotychczasowych jąder.
  pub fn gas(&mut self, density: f64, clearance: f64) {
    let torus = Torus::new(self.world);
    let mut rng = self.rng(u64::MAX);
    let count = (density * torus.area()).round() as usize;
    let mut added = 0;
    while added < count {
      let p: [f64; 2] = std::array::from_fn(|k| (rng.random::<f64>() - 0.5) * torus.size[k]);
      if self
        .truth
        .iter()
        .any(|c| torus.dist2(c.center, p) < clearance * clearance)
      {
        continue;
      }
      let velocity = std::array::from_fn(|_| rng.random_range(-100.0..100.0));
      self.particles.push(Particle {
        base: p,
        species: rng.random_range(0..self.types) as u32,
        path: Path::Linear(velocity),
        core: None,
      });
      added += 1;
    }
  }

  /// Pozycja i prędkość cząstki w chwili `t` (bez drgań i bez zawijania).
  fn state(&self, p: &Particle, t: f64) -> ([f64; 2], [f64; 2]) {
    match p.path {
      Path::Fixed => (p.base, [0.0; 2]),
      Path::Linear(v) => ([p.base[0] + v[0] * t, p.base[1] + v[1] * t], v),
      Path::Rotate { center, omega } => {
        // Pozycja względem środka po torusie, obrócona o `omega·t`.
        let torus = Torus::new(self.world);
        let d = torus.delta(center, p.base);
        let (s, c) = (omega * t).sin_cos();
        let r = [c * d[0] - s * d[1], s * d[0] + c * d[1]];
        (
          [center[0] + r[0], center[1] + r[1]],
          [-omega * r[1], omega * r[0]],
        )
      }
      Path::Wobble {
        velocity,
        amplitude,
        rate,
        phase,
      } => {
        let (s, c) = (rate * t + phase).sin_cos();
        (
          std::array::from_fn(|k| p.base[k] + velocity[k] * t + amplitude[k] * s),
          std::array::from_fn(|k| velocity[k] + amplitude[k] * rate * c),
        )
      }
    }
  }

  /// Migawka w kroku `step` (czas `step·dt`); id to numer cząstki sceny.
  pub fn snapshot(&self, step: u64, params: &Params) -> Snapshot {
    let torus = Torus::new(self.world);
    let t = step as f64 * params.dt;
    let mut rng = self.rng(step.wrapping_add(7));
    let mut s = Snapshot {
      step,
      world: self.world,
      types: self.types,
      ..Snapshot::default()
    };
    for (id, p) in self.particles.iter().enumerate() {
      let (mut pos, mut vel) = self.state(p, t);
      if p.core.is_some() {
        for k in 0..2 {
          pos[k] += rng.random_range(-JITTER..JITTER);
          vel[k] += rng.random_range(-VEL_JITTER..VEL_JITTER);
        }
      }
      let pos = torus.wrap(pos);
      s.pos.push([pos[0] as f32, pos[1] as f32]);
      s.vel.push([vel[0] as f32, vel[1] as f32]);
      s.species.push(p.species);
      s.id.push(id as u32);
    }
    s
  }

  /// Historia kończąca się migawką `step` włącznie: `params.window_frames` migawek co
  /// `params.window_stride` kroków (`step` co najmniej tyle, by się zmieściły).
  pub fn history(&self, step: u64, params: &Params) -> History {
    let span = (params.window_frames as u64 - 1) * params.window_stride;
    assert!(step >= span, "krok {step} przed początkiem okna {span}");
    let mut history = History::new(params.window_frames);
    for k in 0..params.window_frames as u64 {
      let at = step - span + k * params.window_stride;
      history.push(Frame::from_snapshot(&self.snapshot(at, params)));
    }
    history
  }

  /// `truth_labels[id]`: prawdziwe jądro cząstki.
  pub fn truth_labels(&self) -> Vec<Option<u32>> {
    self.particles.iter().map(|p| p.core).collect()
  }
}

/// Krok, w którym testy biorą migawkę (historia mieści się przed nim).
pub const STEP: u64 = 1000;

/// a) sam gaz o gęstości jak w testach aplikacji (100 tys. na 3840×2160).
pub fn gas() -> Scene {
  let mut s = Scene::new([1000.0, 800.0], 3, 1);
  s.gas(100_000.0 / (3840.0 * 2160.0), 0.0);
  s
}

/// b) prosty łańcuch A-B-A-B: 12 jąder co `SPACING` wzdłuż osi x.
pub fn chain() -> Scene {
  let mut s = Scene::new([800.0, 600.0], 3, 2);
  for i in 0..12 {
    s.fixed_droplet([(i as f64 - 5.5) * SPACING, 3.0], i % 2);
  }
  s.gas(GAS_DENSITY, 60.0);
  s
}

/// c) zgięty łańcuch: 14 jąder na łuku o promieniu 150, przecięty szwem świata.
pub fn bent_chain() -> Scene {
  let mut s = Scene::new([800.0, 600.0], 3, 3);
  let radius = 150.0;
  let step = 2.0 * (SPACING / (2.0 * radius)).asin();
  for i in 0..14 {
    let a = (i as f64 - 6.5) * step;
    s.fixed_droplet([390.0 + radius * a.sin(), radius * (1.0 - a.cos())], i % 2);
  }
  s.gas(GAS_DENSITY, 60.0);
  s
}

/// d) łańcuch obiegający torus w osi x: 20 jąder, świat szerokości `20·SPACING`.
pub fn winding_chain() -> Scene {
  let mut s = Scene::new([(20.0 * SPACING) as f32, 400.0], 3, 4);
  for i in 0..20 {
    s.fixed_droplet([(i as f64 - 9.5) * SPACING, 5.0], i % 2);
  }
  s.gas(GAS_DENSITY, 60.0);
  s
}

/// Jądra e): kolumny i wiersze (wierszy parzyście, żeby siatka domknęła się na torusie).
pub const LATTICE_DIMS: [usize; 2] = [20, 18];

/// e) zaszumiona siatka trójkątna na całym torusie, węzły losowych gatunków.
pub fn triangular_lattice() -> Scene {
  let [nx, ny] = LATTICE_DIMS;
  let row = SPACING * 3f64.sqrt() / 2.0;
  let world = [(nx as f64 * SPACING) as f32, (ny as f64 * row) as f32];
  let mut s = Scene::new(world, 3, 5);
  let mut rng = s.rng(11);
  for j in 0..ny {
    for i in 0..nx {
      let x = (i as f64 + 0.5 * (j % 2) as f64) * SPACING - 0.5 * f64::from(world[0]);
      let y = j as f64 * row - 0.5 * f64::from(world[1]);
      let noise: [f64; 2] = std::array::from_fn(|_| rng.random_range(-0.8..0.8));
      let species = rng.random_range(0..3);
      s.fixed_droplet([x + noise[0], y + noise[1]], species);
    }
  }
  s
}

/// Różnica orientacji ziaren w f).
pub const GRAIN_ANGLE: f64 = std::f64::consts::PI / 12.0;

/// f) dwa ziarna siatki trójkątnej obok siebie, prawe obrócone o 15°; granica wzdłuż `x = 0`.
pub fn two_grains() -> Scene {
  let mut s = Scene::new([900.0, 500.0], 3, 6);
  let mut rng = s.rng(13);
  let row = SPACING * 3f64.sqrt() / 2.0;
  for (x0, x1, angle) in [(-240.0, 0.0, 0.0), (0.0, 240.0, GRAIN_ANGLE)] {
    let (sin, cos) = f64::sin_cos(angle);
    let center = [(x0 + x1) / 2.0, 0.0];
    for j in -20i32..=20 {
      for i in -20i32..=20 {
        let u = (f64::from(i) + 0.5 * f64::from(j.rem_euclid(2))) * SPACING;
        let v = f64::from(j) * row;
        let p = [center[0] + cos * u - sin * v, center[1] + sin * u + cos * v];
        // Prostokąt ziarna z marginesem 0,4·odstępu od granicy, więc sąsiedzi przez granicę stoją
        // co najmniej ok. 0,8·odstępu od siebie.
        let margin = 0.4 * SPACING;
        if p[0] < x0 + margin || p[0] > x1 - margin || p[1].abs() > 150.0 {
          continue;
        }
        let noise: [f64; 2] = std::array::from_fn(|_| rng.random_range(-0.4..0.4));
        let species = rng.random_range(0..3);
        s.fixed_droplet([p[0] + noise[0], p[1] + noise[1]], species);
      }
    }
  }
  s.gas(GAS_DENSITY, 60.0);
  s
}

/// Jąder w g).
pub const RING_CORES: u32 = 16;

/// g) pierścień jąder (dziura w środku).
pub fn ring() -> Scene {
  let mut s = Scene::new([600.0, 600.0], 3, 7);
  let n = f64::from(RING_CORES);
  let radius = SPACING / (2.0 * (std::f64::consts::PI / n).sin());
  for i in 0..RING_CORES {
    let (sin, cos) = (f64::from(i) / n * std::f64::consts::TAU).sin_cos();
    s.fixed_droplet([20.0 + radius * cos, -10.0 + radius * sin], i % 2);
  }
  s.gas(GAS_DENSITY, radius + 60.0);
  s
}

/// Prędkość stada w h).
pub const FLOCK_VELOCITY: [f64; 2] = [60.0, 20.0];

/// h) stado: jądra jednego gatunku w nieregularnym skupisku o wspólnej prędkości (z lekkim
/// drganiem), w gazie. Stado leży przy szwie świata.
pub fn flock() -> Scene {
  let mut s = Scene::new([1200.0, 800.0], 3, 8);
  let mut rng = s.rng(17);
  let mut centers: Vec<[f64; 2]> = Vec::new();
  // Rosnące skupisko: nowe jądro 20–26 od któregoś z poprzednich i co najmniej 18 od reszty.
  centers.push([560.0, 30.0]);
  while centers.len() < 24 {
    let from = centers[rng.random_range(0..centers.len())];
    let (sin, cos) = (rng.random::<f64>() * std::f64::consts::TAU).sin_cos();
    let d = rng.random_range(20.0..26.0);
    let p = [from[0] + d * cos, from[1] + d * sin];
    if centers
      .iter()
      .all(|c| (c[0] - p[0]).hypot(c[1] - p[1]) >= 18.0)
    {
      centers.push(p);
    }
  }
  for c in centers {
    let (sin, cos) = (rng.random::<f64>() * std::f64::consts::TAU).sin_cos();
    let path = Path::Wobble {
      velocity: FLOCK_VELOCITY,
      amplitude: [2.0 * cos, 2.0 * sin],
      rate: 3.0,
      phase: rng.random::<f64>() * std::f64::consts::TAU,
    };
    s.droplet(c, 0, path);
  }
  s.gas(GAS_DENSITY, 60.0);
  s
}

/// i) wir: pierścień 32 jąder o promieniu 80 krążący wokół środka.
pub fn vortex() -> Scene {
  let mut s = Scene::new([600.0, 600.0], 3, 9);
  let center = [-15.0, 25.0];
  let (n, radius, omega) = (32, 80.0, 0.6);
  for i in 0..n {
    let (sin, cos) = (f64::from(i) / f64::from(n) * std::f64::consts::TAU).sin_cos();
    let path = Path::Rotate { center, omega };
    s.droplet(
      [center[0] + radius * cos, center[1] + radius * sin],
      1,
      path,
    );
  }
  s.gas(GAS_DENSITY, radius + 60.0);
  s
}

#[cfg(test)]
mod tests;
