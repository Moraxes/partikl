//! Analiza jednej migawki: jądra → grafy → wiązania → porządek i ziarna → struktury i klasy jąder
//! (plan, etapy 1 i 2).

use crate::flocks::{Motion, MotionKind};
use crate::order::{CoreOrder, GrainSet};
use crate::params::Params;
use crate::snapshot::{History, Snapshot};
use crate::types::{Bond, CoreClass, CoreSet, Graphs, NONE};
use crate::union_find::Winding;

/// Rodzaj struktury: obiekt (ma brzeg) albo faza.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StructureKind {
  /// Składowa grafu wiązań z brzegiem: łańcuch, pierścień, lokalne stado, wir.
  Object,
  /// Ziarno siatki o symetrii `n`.
  Grain(u32),
  /// Składowa obiegająca torus (łańcuch, pas).
  Percolating,
  /// Globalne stado.
  GlobalFlock,
}

impl StructureKind {
  pub fn is_phase(self) -> bool {
    self != StructureKind::Object
  }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Structure {
  pub kind: StructureKind,
  /// Jądra rosnąco.
  pub cores: Vec<u32>,
  pub winding: Winding,
  /// Przesunięcie każdego jądra (jak `cores`) w obrazach świata, żeby struktura bez nawinięcia
  /// leżała w jednym kawałku.
  pub offsets: Vec<[i32; 2]>,
  /// Ruch cząstek struktury.
  pub motion: Motion,
  pub motion_kind: MotionKind,
  /// Liczba cząstek.
  pub particles: u32,
}

/// Wynik analizy migawki.
#[derive(Clone, Debug, Default)]
pub struct Analysis {
  pub step: u64,
  pub cores: CoreSet,
  pub graphs: Graphs,
  /// Po jednym na krawędź `graphs.gabriel`, w tej samej kolejności.
  pub bonds: Vec<Bond>,
  /// Po jednym na jądro.
  pub orders: Vec<CoreOrder>,
  pub grains: GrainSet,
  /// Malejąco po liczbie cząstek (remis: rosnąco po pierwszym jądrze).
  pub structures: Vec<Structure>,
  /// Po jednej na jądro.
  pub classes: Vec<CoreClass>,
  /// Czy stabilność wiązań policzono z historii (inaczej „bez historii”).
  pub has_history: bool,
}

impl Analysis {
  /// Indeks struktury cząstki o danym id albo `NONE`.
  pub fn particle_structure(&self, id: u32) -> u32 {
    let core = self.cores.labels[id as usize];
    if core == NONE {
      return NONE;
    }
    match self.classes[core as usize] {
      CoreClass::Object(s) | CoreClass::Grain(s) | CoreClass::Phase(s) => s,
      CoreClass::Isolated | CoreClass::Boundary => NONE,
    }
  }
}

/// Analiza migawki. `history` to wcześniejsze migawki (mogą zawierać bieżącą); bez nich wiązania są
/// liczone z geometrii i chwilowej prędkości.
pub fn analyze(snapshot: &Snapshot, history: &History, params: &Params) -> Analysis {
  let _ = (snapshot, history, params);
  todo!("etap 1 i 2")
}

#[cfg(test)]
mod tests;
