//! Wspólne typy wyników: jądra, krawędzie, wiązania, klasy.

/// „Brak” w tablicach etykiet (gaz, brak jądra, brak struktury).
pub const NONE: u32 = u32::MAX;

/// Jądro: zwarta grupa cząstek (DBSCAN).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Core {
  /// Id cząstek, rosnąco.
  pub members: Vec<u32>,
  /// Środek na torusie.
  pub center: [f64; 2],
  /// Średnia prędkość członków (j/s).
  pub vel: [f64; 2],
  /// Liczba członków każdego gatunku (długość `Snapshot::types`).
  pub composition: Vec<u32>,
  /// Promień bezwładności: RMS odległości członków od środka.
  pub radius: f64,
}

impl Core {
  /// Gatunek o największej liczbie członków (przy remisie najniższy numer).
  pub fn dominant_species(&self) -> u32 {
    let mut best = 0;
    for (s, &n) in self.composition.iter().enumerate() {
      if n > self.composition[best] {
        best = s;
      }
    }
    best as u32
  }
}

/// Jądra migawki i przynależność cząstek.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CoreSet {
  /// Rosnąco po najmniejszym id członka.
  pub cores: Vec<Core>,
  /// `labels[id]`: indeks jądra albo `NONE` (gaz).
  pub labels: Vec<u32>,
}

/// Krawędź grafu jąder, `a < b`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Edge {
  pub a: u32,
  pub b: u32,
  /// Obraz torusa, przez który idzie krawędź: przesunięcie od `a` do `b` to
  /// `pos[b] + image·świat − pos[a]` (`Torus::delta_through`).
  pub image: [i32; 2],
  pub dist: f64,
}

/// Grafy jąder obcięte zasięgiem; `rng ⊆ gabriel ⊆ delaunay`. Krawędzie rosnąco po `(a, b)`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Graphs {
  pub delaunay: Vec<Edge>,
  pub gabriel: Vec<Edge>,
  pub rng: Vec<Edge>,
}

/// Wkład sił jednego jądra w przyspieszenie drugiego (j/s²), według typu oddziaływania.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ForceByType {
  pub matrix: [f64; 2],
  pub cohesion: [f64; 2],
  pub alignment: [f64; 2],
  pub separation: [f64; 2],
}

/// Siły wzdłuż krawędzi; nie są symetryczne.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EdgeForces {
  /// Siła na jądro `a` od jądra `b`.
  pub on_a: ForceByType,
  /// Siła na jądro `b` od jądra `a`.
  pub on_b: ForceByType,
}

/// Krawędź grafu Gabriela z oceną wiązania.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bond {
  pub edge: Edge,
  /// σ_d / ⟨d⟩ w oknie historii; `None` bez historii.
  pub stability: Option<f64>,
  /// Udział okna (bez historii: chwila), w którym jądra lecą razem: 0..=1.
  pub comoving: f64,
  /// Wiązanie o stałej odległości (bez historii: z samej geometrii).
  pub rigid: bool,
  /// Wiązanie ruchowe (wspólny ruch).
  pub moving: bool,
  /// Rozkład sił, jeśli policzony po stronie testów (lustro fizyki).
  pub forces: Option<EdgeForces>,
}

impl Bond {
  /// Jakiekolwiek wiązanie.
  pub fn bonded(&self) -> bool {
    self.rigid || self.moving
  }
}

/// Klasa jądra; liczby to indeksy w `Analysis::structures`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CoreClass {
  /// Bez żadnego wiązania.
  #[default]
  Isolated,
  /// Członek obiektu (struktury z brzegiem).
  Object(u32),
  /// Członek ziarna siatki.
  Grain(u32),
  /// Przy ziarnie, ale do niego nie pasuje (granica ziaren, brzeg siatki, defekt).
  Boundary,
  /// Członek innej fazy: globalnego stada albo łańcucha obiegającego torus.
  Phase(u32),
}
