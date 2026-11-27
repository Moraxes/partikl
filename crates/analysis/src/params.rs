//! Progi analizy (plan, sekcja 7). Płaska struktura: raport wrażliwości zmienia pojedyncze pola.

/// Parametry analizy. Odległości w jednostkach świata.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
  /// DBSCAN: promień sąsiedztwa (powyżej separacji 3,5, wyraźnie poniżej odstępu jąder ~20).
  pub eps: f64,
  /// DBSCAN: ile cząstek w promieniu `eps` (razem z samą cząstką) czyni ją rdzeniową.
  pub min_pts: usize,
  /// Hierarchia gęstości (`hierarchy`): jądra z DBSCAN-u na `hierarchy_levels` promieniach od
  /// `hierarchy_eps_max` co czynnik `hierarchy_eps_ratio` (ten sam `min_pts`), wybrane najtrwalsze
  /// skupiska o co najmniej `hierarchy_min_cluster` cząstkach. Wyłączona: jeden DBSCAN z `eps`.
  pub hierarchy: bool,
  pub hierarchy_eps_max: f64,
  pub hierarchy_eps_ratio: f64,
  pub hierarchy_levels: usize,
  pub hierarchy_min_cluster: usize,
  /// Węzeł hierarchii musi być co najmniej tyle razy gęstszy od średniej w świecie.
  pub hierarchy_contrast: f64,
  /// Cząstka należy do wybranego skupiska, gdy była w nim przez co najmniej taki udział poziomów
  /// jego życia.
  pub hierarchy_membership: f64,
  /// DBSCAN przy gęstym tle: cząstka rdzeniowa potrzebuje co najmniej tyle razy więcej sąsiadów
  /// niż średnio w promieniu `eps` przy jednostajnym rozkładzie (N/pole · π·eps²); próg to większa
  /// z tej liczby i `min_pts` (`effective_min_pts`). 0 wyłącza. W rzadkim świecie (100 tys. na
  /// 3840×2160: średnio ok. 1 sąsiad) nic nie zmienia, w gęstym (ekran laptopa, ok. 5) chroni
  /// przed zlewaniem całego tła w jądra.
  pub min_pts_background: f64,
  /// DBSCAN z prędkością: sąsiedzi to pary z |Δx|² + (τ·|Δv|)² ≤ eps² (τ w sekundach; 0 wyłącza).
  /// Prędkość to średnia z migawek okna historii (bez historii chwilowa). Rozdziela strumienie
  /// mijające się w tym samym miejscu; sąsiedzi w wirze mają małe Δv (ω·odległość), więc wiry
  /// zostają w całości. W hierarchii gęstości τ skaluje się z promieniem poziomu (stała tolerancja
  /// prędkości eps/τ, przy domyślnych 100 j/s).
  pub velocity_tau: f64,
  /// Zasięg krawędzi grafów jąder (40 plus promienie jąder).
  pub edge_range: f64,
  /// Krok czasowy symulacji (s): przelicza kroki migawek na sekundy.
  pub dt: f64,
  /// Okno stabilności: odstęp migawek historii (kroki) i ich liczba.
  pub window_stride: u64,
  pub window_frames: usize,
  /// Najmniej migawek, w których wiązanie da się ocenić; mniej to „bez historii”.
  pub min_window_frames: usize,
  /// Wiązanie o stałej odległości: σ_d / ⟨d⟩ najwyżej tyle.
  pub stability_max: f64,
  /// Bez historii wiązanie o stałej odległości to para bliżej niż to (środek pierścienia
  /// oddziaływania): bliższe jądra są w silnym oddziaływaniu, dalsze mogą być przypadkowe.
  pub instant_rigid_max: f64,
  /// Wiązanie ruchowe: zasięg (widzenie), |Δv| poniżej `comoving_tolerance` · średnia |v| przez
  /// co najmniej `comoving_fraction` okna, przy średniej |v| co najmniej `comoving_min_speed`.
  pub comoving_range: f64,
  pub comoving_tolerance: f64,
  pub comoving_fraction: f64,
  pub comoving_min_speed: f64,
  /// Siatka: najmniejsze |ψₙ| jądra.
  pub psi_min: f64,
  /// Wzorzec otoczenia: największe RMSD (w jednostkach średniej odległości sąsiada).
  pub pattern_rmsd_max: f64,
  /// Ziarno: największa różnica orientacji sąsiadów (radiany).
  pub orientation_tolerance: f64,
  /// Ziarno: najmniej jąder.
  pub grain_min_cores: usize,
  /// Stado jest globalne (fazą), gdy obiega torus albo ma co najmniej ten udział wszystkich cząstek.
  pub global_flock_fraction: f64,
  /// Klasy ruchu: porządek wirowy i polarny (nematyczny) od tej wartości.
  pub vortex_min: f64,
  pub polar_min: f64,
  /// Struktura trywialna (jedno jądro bez wiązań): najmniej cząstek i najmniejsza trwałość (udział
  /// migawek okna, w których większość członków była razem; bez historii nie sprawdzana).
  pub trivial_min_particles: usize,
  pub trivial_persistence: f64,
  /// Śledzenie: najmniejszy indeks Jaccarda uznawany za tę samą grupę.
  pub jaccard_min: f64,
}

impl Params {
  /// Próg DBSCAN dla `n` cząstek na polu `area` (`min_pts_background`).
  pub fn effective_min_pts(&self, n: usize, area: f64) -> usize {
    let expected =
      n as f64 / area.max(f64::MIN_POSITIVE) * std::f64::consts::PI * self.eps * self.eps;
    let background = (self.min_pts_background * expected).ceil();
    if background.is_finite() && background > self.min_pts as f64 {
      background as usize
    } else {
      self.min_pts
    }
  }
}

impl Default for Params {
  fn default() -> Self {
    Params {
      eps: 5.0,
      min_pts: 8,
      velocity_tau: 0.0,
      min_pts_background: 0.0,
      hierarchy: true,
      hierarchy_eps_max: 40.0,
      hierarchy_eps_ratio: std::f64::consts::SQRT_2,
      hierarchy_levels: 12,
      hierarchy_min_cluster: 8,
      hierarchy_contrast: 4.0,
      hierarchy_membership: 0.5,
      edge_range: 45.0,
      dt: 0.01,
      window_stride: 25,
      window_frames: 10,
      min_window_frames: 4,
      stability_max: 0.1,
      instant_rigid_max: 30.0,
      comoving_range: 40.0,
      comoving_tolerance: 0.3,
      comoving_fraction: 0.8,
      comoving_min_speed: 5.0,
      psi_min: 0.7,
      pattern_rmsd_max: 0.2,
      orientation_tolerance: 7.5_f64.to_radians(),
      grain_min_cores: 7,
      global_flock_fraction: 0.5,
      vortex_min: 0.7,
      polar_min: 0.8,
      jaccard_min: 0.5,
      trivial_min_particles: 20,
      trivial_persistence: 0.8,
    }
  }
}
