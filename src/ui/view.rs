//! Kamera widoku struktury (plan observability, 5.2): wybór struktury przybliża i centruje widok,
//! odznaczenie płynnie przywraca widok sprzed wyboru, kółko w widoku struktury skaluje ciągle.
//!
//! Logika przejść siedzi w czystych funkcjach (`ease_out`, `blend`, `fit_scale`,
//! `structure_pose`); system `drive_view` tylko je woła i zapisuje wynik w kamerze.
//!
//! Zakładamy rzut `ScalingMode::WindowSize` (jak w oknie aplikacji): skala rzutu to rozmiar
//! piksela ekranu w jednostkach świata, więc widoczny obszar to rozmiar okna razy skala.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use partikl_analysis::{Analysis, Structure};

use super::MainCamera;
use super::inspect::{pick_on_right_click, track_cursor};
use crate::observe::{Observed, Selection};

/// Czas przejścia kamery (s).
pub const TRANSITION_SECONDS: f32 = 0.4;
/// Jaką część ekranu w ciaśniejszym wymiarze zajmuje prostokąt otaczający strukturę.
pub const VIEW_FRACTION: f32 = 0.5;
/// Najmniejszy bok prostokąta otaczającego (jednostki świata): pojedyncze jądro nie powiększa się
/// do całego ekranu.
pub const MIN_VIEW_SIZE: f32 = 60.0;
/// Rozmiar okna, gdy nie ma okna (testy).
const FALLBACK_VIEWPORT: Vec2 = Vec2::new(1280.0, 720.0);

/// Położenie i skala kamery (skala: jednostki świata na piksel ekranu).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
  pub center: Vec2,
  pub scale: f32,
}

/// Wygładzenie ease-out: `1 − (1 − t)³` dla `t ∈ [0, 1]` (poza zakresem obcięte).
pub fn ease_out(t: f32) -> f32 {
  1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Pozycja między `from` i `to` w ułamku `t` (już po wygładzeniu): położenie liniowo, skala
/// logarytmicznie (zoom wygląda wtedy równomiernie).
pub fn blend(from: Pose, to: Pose, t: f32) -> Pose {
  Pose {
    center: from.center.lerp(to.center, t),
    scale: (from.scale.ln() * (1.0 - t) + to.scale.ln() * t).exp(),
  }
}

/// Skala, przy której prostokąt `size` (jednostki świata) zajmuje `fraction` ekranu `viewport`
/// (piksele) w ciaśniejszym wymiarze.
pub fn fit_scale(size: Vec2, viewport: Vec2, fraction: f32) -> f32 {
  let viewport = viewport.max(Vec2::ONE) * fraction;
  (size.x / viewport.x).max(size.y / viewport.y)
}

/// Prostokąt otaczający jądra struktury (z promieniami), pozycje rozwinięte przez `offsets`.
/// Środek i rozmiar. `None` dla struktury bez jąder.
pub fn structure_bounds(
  analysis: &Analysis,
  structure: &Structure,
  world: [f32; 2],
) -> Option<(Vec2, Vec2)> {
  let mut bounds: Option<(Vec2, Vec2)> = None;
  for (&c, offset) in structure.cores.iter().zip(&structure.offsets) {
    let core = &analysis.cores.cores[c as usize];
    let p = Vec2::new(
      core.center[0] as f32 + offset[0] as f32 * world[0],
      core.center[1] as f32 + offset[1] as f32 * world[1],
    );
    let r = Vec2::splat(core.radius as f32);
    bounds = Some(match bounds {
      None => (p - r, p + r),
      Some((lo, hi)) => (lo.min(p - r), hi.max(p + r)),
    });
  }
  bounds.map(|(lo, hi)| ((lo + hi) * 0.5, hi - lo))
}

/// Docelowy widok struktury: środek prostokąta otaczającego i skala, przy której zajmuje on
/// `VIEW_FRACTION` ekranu (nie mniejszy niż `MIN_VIEW_SIZE`). Struktura z nawinięciem (albo
/// większa niż świat) dostaje skalę, przy której cały świat mieści się w ciaśniejszym wymiarze;
/// środek to wciąż środek rozwiniętego prostokąta.
pub fn structure_pose(
  analysis: &Analysis,
  structure: &Structure,
  world: [f32; 2],
  viewport: Vec2,
) -> Option<Pose> {
  let (center, size) = structure_bounds(analysis, structure, world)?;
  let world = Vec2::from(world);
  let whole_world = fit_scale(world, viewport, 1.0);
  let scale = if structure.winding.is_trivial() {
    fit_scale(
      size.max(Vec2::splat(MIN_VIEW_SIZE)),
      viewport,
      VIEW_FRACTION,
    )
    .min(whole_world)
  } else {
    whole_world
  };
  Some(Pose { center, scale })
}

/// Trwające przejście kamery.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
  pub from: Pose,
  pub to: Pose,
  /// Czas od startu (s).
  pub elapsed: f32,
}

impl Transition {
  pub fn new(from: Pose, to: Pose) -> Self {
    Transition {
      from,
      to,
      elapsed: 0.0,
    }
  }

  pub fn pose(&self) -> Pose {
    blend(
      self.from,
      self.to,
      ease_out(self.elapsed / TRANSITION_SECONDS),
    )
  }

  pub fn finished(&self) -> bool {
    self.elapsed >= TRANSITION_SECONDS
  }
}

/// Widok sprzed wyboru struktury.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Saved {
  pose: Pose,
  zoom_exponent: i32,
}

/// Stan widoku struktury: zapamiętany widok, trwające przejście i struktura, na którą kamera jest
/// (lub leci) ustawiona.
#[derive(Resource, Default, Debug)]
pub struct StructureView {
  saved: Option<Saved>,
  /// Trwa powrót do `saved` (po odznaczeniu).
  returning: bool,
  transition: Option<Transition>,
  shown: Option<u32>,
}

impl StructureView {
  /// Czy kamera jest w widoku struktury (wybrana, a nie wraca do widoku sprzed wyboru): lewy
  /// przycisk nie przesuwa wtedy kamery, a kółko skaluje ciągle.
  pub fn active(&self) -> bool {
    self.saved.is_some() && !self.returning
  }

  /// Mnoży skalę widoku (kółko w widoku struktury); trwające przejście dostaje tę samą zmianę,
  /// więc nie cofa jej w następnej klatce.
  pub fn zoom_by(&mut self, factor: f32) {
    if let Some(t) = &mut self.transition {
      t.from.scale *= factor;
      t.to.scale *= factor;
    }
  }

  /// Użytkownik przejął kamerę w trakcie powrotu (przesunięcie, kółko): kończy powrót bez
  /// dochodzenia do zapamiętanego widoku. W widoku struktury nic nie robi. Zwraca, czy przerwał
  /// powrót (skala kamery jest wtedy pośrednia i wołający dopasowuje do niej `zoom_exponent`).
  pub fn interrupt(&mut self) -> bool {
    if self.returning {
      self.transition = None;
      self.saved = None;
      self.returning = false;
      return true;
    }
    false
  }
}

pub struct ViewPlugin;

impl Plugin for ViewPlugin {
  fn build(&self, app: &mut App) {
    app.init_resource::<StructureView>().add_systems(
      Update,
      drive_view.after(track_cursor).after(pick_on_right_click),
    );
  }
}

/// Reaguje na zmianę wyboru (start przejścia) i prowadzi kamerę po trwającym przejściu.
pub fn drive_view(
  time: Res<Time>,
  selection: Res<Selection>,
  observed: Res<Observed>,
  mut view: ResMut<StructureView>,
  windows: Query<&Window, With<PrimaryWindow>>,
  mut camera: Query<(&mut MainCamera, &mut Projection, &mut Transform)>,
) {
  let Ok((mut main, mut projection, mut transform)) = camera.single_mut() else {
    return;
  };
  let Projection::Orthographic(ortho) = &mut *projection else {
    return;
  };
  let current = Pose {
    center: transform.translation.truncate(),
    scale: ortho.scale,
  };
  let target = observed.0.as_ref().and_then(|observation| {
    let index = selection.0?;
    let structure = observation.analysis.structures.get(index as usize)?;
    let viewport = windows
      .single()
      .map_or(FALLBACK_VIEWPORT, |w| Vec2::new(w.width(), w.height()));
    structure_pose(
      &observation.analysis,
      structure,
      observation.snapshot.world,
      viewport,
    )
  });
  let wanted = selection.0.filter(|_| target.is_some());
  if wanted != view.shown {
    view.shown = wanted;
    match (target, view.saved) {
      (Some(target), saved) => {
        if saved.is_none() {
          view.saved = Some(Saved {
            pose: current,
            zoom_exponent: main.zoom_exponent,
          });
        }
        view.returning = false;
        view.transition = Some(Transition::new(current, target));
      }
      (None, Some(saved)) => {
        main.zoom_exponent = saved.zoom_exponent;
        view.returning = true;
        view.transition = Some(Transition::new(current, saved.pose));
      }
      (None, None) => {}
    }
  }
  let Some(transition) = &mut view.transition else {
    return;
  };
  transition.elapsed += time.delta_secs();
  let pose = transition.pose();
  let finished = transition.finished();
  transform.translation.x = pose.center.x;
  transform.translation.y = pose.center.y;
  ortho.scale = pose.scale;
  if finished {
    view.transition = None;
    if view.returning {
      view.saved = None;
      view.returning = false;
    }
  }
}

#[cfg(test)]
mod tests;
