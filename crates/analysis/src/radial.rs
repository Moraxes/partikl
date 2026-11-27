//! Anatomia radialna struktury (zadanie 097): środek gęstości (jądro w sensie astronomicznym, nie
//! DBSCAN), promienie kwantylowe, symetria halo, wir i przepływ wokół środka, warstwy gatunków.
//! Z tych liczb klasa kształtu: zwarta kula, kula z halo, kometa, spirala, wydłużona.
//!
//! - Środek: od średniej położeń kolejno średnia najbliższych 50%, 30%, 20%, 10% cząstek (odporny
//!   na ogon komety i jednostronne halo).
//! - Halo: cząstki dalej niż mediana odległości od środka. Dipol |⟨e^{iθ}⟩| (0 symetryczne, 1
//!   wszystko po jednej stronie), kwadrupol |⟨e^{2iθ}⟩| (wydłużenie).
//! - Ruch halo względem środka (prędkość środka: średnia cząstek w promieniu r10): wir to
//!   ⟨v_t⟩ / ⟨|v|⟩ (znak: kierunek obrotu, ±1 czysty obrót), dopływ to −⟨v_r⟩ / ⟨|v|⟩.
//! - Warstwy: mediana odległości cząstek gatunku od środka / r50.

use crate::pipeline::{Analysis, Structure};
use crate::snapshot::Snapshot;

/// Najmniej cząstek, przy których anatomia ma sens.
pub const MIN_PARTICLES: usize = 20;
/// Kula z halo od tego stosunku r90/r10 (jednostajny dysk: 3, rozkład Gaussa: ok. 4,7).
pub const HALO_CONCENTRATION: f64 = 4.0;
/// Kometa: dipol halo od tej wartości.
pub const COMET_DIPOLE: f64 = 0.4;
/// Spirala (wir wokół środka): |wir| halo od tej wartości.
pub const SPIRAL_SWIRL: f64 = 0.5;
/// Wydłużona: kwadrupol halo od tej wartości.
pub const ELONGATED_QUADRUPOLE: f64 = 0.5;

/// Klasa kształtu radialnego.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadialKind {
  /// Zwarta kula bez wyraźnego halo.
  Compact,
  /// Gęsty środek i symetryczne halo.
  Halo,
  /// Halo po jednej stronie (ogon).
  Comet,
  /// Halo krąży wokół środka.
  Spiral,
  /// Halo wydłużone w dwie strony.
  Elongated,
}

impl RadialKind {
  pub fn label(self) -> &'static str {
    match self {
      RadialKind::Compact => "compact",
      RadialKind::Halo => "core + halo",
      RadialKind::Comet => "comet",
      RadialKind::Spiral => "spiral",
      RadialKind::Elongated => "elongated",
    }
  }
}

/// Cząstka do anatomii: położenie (rozwinięte), prędkość, gatunek.
#[derive(Clone, Copy, Debug)]
pub struct Point {
  pub pos: [f64; 2],
  pub vel: [f64; 2],
  pub species: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Radial {
  /// Środek gęstości (współrzędne rozwinięte jak w `Point::pos`).
  pub center: [f64; 2],
  /// Kwantyle odległości od środka: 10%, 50%, 90%.
  pub r10: f64,
  pub r50: f64,
  pub r90: f64,
  /// r90 / r10.
  pub concentration: f64,
  pub dipole: f64,
  pub quadrupole: f64,
  /// Wir halo ⟨v_t⟩ / ⟨|v|⟩ w ruchu względem środka; dodatni przeciwnie do wskazówek zegara.
  pub swirl: f64,
  /// Dopływ halo −⟨v_r⟩ / ⟨|v|⟩ (dodatni: do środka).
  pub inflow: f64,
  /// Po gatunku: mediana odległości od środka / r50 (`None`: gatunku brak).
  pub layering: Vec<Option<f64>>,
  pub kind: RadialKind,
}

fn mean_of(points: &[Point], idx: &[usize]) -> [f64; 2] {
  let n = idx.len().max(1) as f64;
  idx.iter().fold([0.0; 2], |m, &i| {
    [m[0] + points[i].pos[0] / n, m[1] + points[i].pos[1] / n]
  })
}

fn quantile(sorted: &[f64], q: f64) -> f64 {
  sorted[((sorted.len() - 1) as f64 * q).round() as usize]
}

/// Anatomia z cząstek; `None` dla mniej niż `MIN_PARTICLES`.
pub fn anatomy(points: &[Point], types: usize) -> Option<Radial> {
  let n = points.len();
  if n < MIN_PARTICLES {
    return None;
  }
  let all: Vec<usize> = (0..n).collect();
  let mut center = mean_of(points, &all);
  let dist = |c: [f64; 2], p: &Point| (p.pos[0] - c[0]).hypot(p.pos[1] - c[1]);
  let mut order = all.clone();
  for fraction in [0.5, 0.3, 0.2, 0.1] {
    order.sort_by(|&a, &b| dist(center, &points[a]).total_cmp(&dist(center, &points[b])));
    let k = ((n as f64 * fraction) as usize).max(3);
    center = mean_of(points, &order[..k]);
  }
  let r: Vec<f64> = points.iter().map(|p| dist(center, p)).collect();
  let mut sorted = r.clone();
  sorted.sort_by(f64::total_cmp);
  let (r10, r50, r90) = (
    quantile(&sorted, 0.1),
    quantile(&sorted, 0.5),
    quantile(&sorted, 0.9),
  );
  let concentration = r90 / r10.max(1e-9);

  // Prędkość środka: cząstki w promieniu r10 (co najmniej kilka najbliższych).
  let mut near: Vec<usize> = (0..n).filter(|&i| r[i] <= r10).collect();
  if near.len() < 3 {
    order.sort_by(|&a, &b| r[a].total_cmp(&r[b]));
    near = order[..3].to_vec();
  }
  let m = near.len() as f64;
  let v0 = near.iter().fold([0.0; 2], |v, &i| {
    [v[0] + points[i].vel[0] / m, v[1] + points[i].vel[1] / m]
  });

  let (mut c1, mut s1, mut c2, mut s2, mut halo) = (0.0, 0.0, 0.0, 0.0, 0.0f64);
  let (mut vt, mut vr, mut speed) = (0.0, 0.0, 0.0f64);
  for (p, &ri) in points.iter().zip(&r) {
    if ri <= r50 || ri <= 0.0 {
      continue;
    }
    let (dx, dy) = ((p.pos[0] - center[0]) / ri, (p.pos[1] - center[1]) / ri);
    c1 += dx;
    s1 += dy;
    c2 += dx * dx - dy * dy;
    s2 += 2.0 * dx * dy;
    halo += 1.0;
    let v = [p.vel[0] - v0[0], p.vel[1] - v0[1]];
    vr += v[0] * dx + v[1] * dy;
    vt += -v[0] * dy + v[1] * dx;
    speed += v[0].hypot(v[1]);
  }
  let h = halo.max(1.0);
  let dipole = c1.hypot(s1) / h;
  let quadrupole = c2.hypot(s2) / h;
  let swirl = vt / speed.max(1e-9);
  let inflow = -vr / speed.max(1e-9);

  let layering = (0..types as u32)
    .map(|t| {
      let mut rs: Vec<f64> = points
        .iter()
        .zip(&r)
        .filter(|(p, _)| p.species == t)
        .map(|(_, &ri)| ri)
        .collect();
      if rs.is_empty() {
        return None;
      }
      rs.sort_by(f64::total_cmp);
      Some(quantile(&rs, 0.5) / r50.max(1e-9))
    })
    .collect();

  let kind = if swirl.abs() >= SPIRAL_SWIRL {
    RadialKind::Spiral
  } else if dipole >= COMET_DIPOLE {
    RadialKind::Comet
  } else if quadrupole >= ELONGATED_QUADRUPOLE {
    RadialKind::Elongated
  } else if concentration >= HALO_CONCENTRATION {
    RadialKind::Halo
  } else {
    RadialKind::Compact
  };
  Some(Radial {
    center,
    r10,
    r50,
    r90,
    concentration,
    dipole,
    quadrupole,
    swirl,
    inflow,
    layering,
    kind,
  })
}

/// Najmniejszy udział cząstek największego jądra struktury, przy którym liczymy anatomię: struktura
/// z wielu podobnych jąder (łańcuch, siatka) nie ma środka.
pub const DOMINANT_CORE_SHARE: f64 = 0.5;

/// Cząstki struktury rozwinięte jak w `pipeline` (środek jądra przesunięty o jego obraz plus
/// najkrótsze przesunięcie cząstki od środka jądra); `index` z `Snapshot::index_by_id`. Pusto
/// przy nawinięciu.
pub fn structure_points(
  analysis: &Analysis,
  snapshot: &Snapshot,
  index: &[u32],
  s: &Structure,
) -> Vec<Point> {
  if !s.winding.is_trivial() {
    return Vec::new();
  }
  let torus = snapshot.torus();
  let mut out = Vec::with_capacity(s.particles as usize);
  for (&c, off) in s.cores.iter().zip(&s.offsets) {
    let core = &analysis.cores.cores[c as usize];
    let center: [f64; 2] =
      std::array::from_fn(|k| core.center[k] + f64::from(off[k]) * torus.size[k]);
    for &id in &core.members {
      let i = index[id as usize] as usize;
      let d = torus.delta(core.center, snapshot.pos_f64(i));
      out.push(Point {
        pos: [center[0] + d[0], center[1] + d[1]],
        vel: snapshot.vel_f64(i),
        species: snapshot.species[i],
      });
    }
  }
  out
}

/// Anatomia struktury `analysis.structures[s]`; `None` przy nawinięciu, za małej albo bez
/// dominującego jądra (`DOMINANT_CORE_SHARE`).
pub fn structure_anatomy(analysis: &Analysis, snapshot: &Snapshot, s: usize) -> Option<Radial> {
  structure_anatomy_with(analysis, snapshot, &snapshot.index_by_id(), s)
}

/// Jak `structure_anatomy` z gotowym `index` (`Snapshot::index_by_id`).
pub fn structure_anatomy_with(
  analysis: &Analysis,
  snapshot: &Snapshot,
  index: &[u32],
  s: usize,
) -> Option<Radial> {
  let st = analysis.structures.get(s)?;
  let largest = st
    .cores
    .iter()
    .map(|&c| analysis.cores.cores[c as usize].members.len())
    .max()?;
  if (largest as f64) < DOMINANT_CORE_SHARE * f64::from(st.particles) {
    return None;
  }
  anatomy(
    &structure_points(analysis, snapshot, index, st),
    snapshot.types,
  )
}

#[cfg(test)]
mod tests;
