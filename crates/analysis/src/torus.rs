//! Torus świata: zawijanie i najkrótsze przesunięcia. Świat jest wyśrodkowany: `[-w/2, w/2)`.

/// Rozmiar świata (oba wymiary dodatnie).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Torus {
  pub size: [f64; 2],
}

impl Torus {
  pub fn new(world: [f32; 2]) -> Self {
    assert!(world[0] > 0.0 && world[1] > 0.0, "świat {world:?}");
    Torus {
      size: [world[0] as f64, world[1] as f64],
    }
  }

  /// Pole świata.
  pub fn area(&self) -> f64 {
    self.size[0] * self.size[1]
  }

  /// Punkt sprowadzony do `[-w/2, w/2)`.
  pub fn wrap(&self, p: [f64; 2]) -> [f64; 2] {
    std::array::from_fn(|k| {
      let s = self.size[k];
      let x = (p[k] + 0.5 * s).rem_euclid(s) - 0.5 * s;
      // `rem_euclid` tuż pod zerem potrafi zwrócić dokładnie `s`.
      if x >= 0.5 * s { x - s } else { x }
    })
  }

  /// Obraz `k` taki, że `b + k·size − a` jest najkrótszym przesunięciem od `a` do `b`.
  pub fn image(&self, a: [f64; 2], b: [f64; 2]) -> [i32; 2] {
    std::array::from_fn(|k| -((b[k] - a[k]) / self.size[k]).round() as i32)
  }

  /// Najkrótsze przesunięcie od `a` do `b`.
  pub fn delta(&self, a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    std::array::from_fn(|k| {
      let d = b[k] - a[k];
      d - (d / self.size[k]).round() * self.size[k]
    })
  }

  pub fn dist2(&self, a: [f64; 2], b: [f64; 2]) -> f64 {
    let d = self.delta(a, b);
    d[0] * d[0] + d[1] * d[1]
  }

  pub fn dist(&self, a: [f64; 2], b: [f64; 2]) -> f64 {
    self.dist2(a, b).sqrt()
  }

  /// Przesunięcie od `a` do `b + image·size` (krawędź idąca przez dany obraz torusa).
  pub fn delta_through(&self, a: [f64; 2], b: [f64; 2], image: [i32; 2]) -> [f64; 2] {
    std::array::from_fn(|k| b[k] + f64::from(image[k]) * self.size[k] - a[k])
  }

  /// Środek zbioru zwartego (średnica poniżej połowy świata): punkty rozwinięte względem
  /// pierwszego, średnia, zawinięta. `None` dla pustego zbioru.
  pub fn compact_center(&self, points: impl IntoIterator<Item = [f64; 2]>) -> Option<[f64; 2]> {
    let mut points = points.into_iter();
    let first = points.next()?;
    let (mut sum, mut n) = ([0.0, 0.0], 1.0);
    for p in points {
      let d = self.delta(first, p);
      sum[0] += d[0];
      sum[1] += d[1];
      n += 1.0;
    }
    Some(self.wrap([first[0] + sum[0] / n, first[1] + sum[1] / n]))
  }

  /// Środek zbioru, który nie musi być zwarty: średnia kołowa na każdej osi jako punkt odniesienia,
  /// potem średnia najkrótszych przesunięć od niego. Nie zależy od kolejności punktów. `None` dla
  /// pustego zbioru.
  pub fn circular_center(&self, points: &[[f64; 2]]) -> Option<[f64; 2]> {
    let first = *points.first()?;
    let reference: [f64; 2] = std::array::from_fn(|k| {
      let to_angle = std::f64::consts::TAU / self.size[k];
      let (s, c) = points.iter().fold((0.0, 0.0), |(s, c), p| {
        let (si, co) = (p[k] * to_angle).sin_cos();
        (s + si, c + co)
      });
      if s * s + c * c > 1e-12 {
        f64::atan2(s, c) / to_angle
      } else {
        first[k]
      }
    });
    let sum = points.iter().fold([0.0, 0.0], |acc, &p| {
      let d = self.delta(reference, p);
      [acc[0] + d[0], acc[1] + d[1]]
    });
    let n = points.len() as f64;
    Some(self.wrap([reference[0] + sum[0] / n, reference[1] + sum[1] / n]))
  }
}

#[cfg(test)]
mod tests;
