// Wiązania danych reguł (grupa 0): macierz sił i parametry. Importują je reguły (modele, matrix.wesl);
// silnik ich nie czyta. Numery i nazwy muszą zgadzać się z `Binding` w `src/gpu/compute/bindings.rs`.

// Parametry reguł, osobny bufor; układ jak `RuleParams` w Ruście.
struct RuleParams {
  dt: f32,
  repulsion_radius: f32,
  kernel_middle: f32,
  kernel_width: f32,
  attraction_scale: f32,
  friction: f32,
  velocity_threshold: f32,
  separation_radius: f32,
  separation_stiffness: f32,
  separation_saturation: f32,
  vision_radius: f32,
  cohesion_stiffness: f32,
  alignment_rate: f32,
  target_speed: f32,
  drive_rate: f32,
  fov_cos: f32,
  // Fazy (swarmalatory, `rules/default_rules.wesl`).
  phase_attraction: f32,
  phase_coupling: f32,
  natural_frequency: f32,
  frequency_spread: f32,
  // ρ: skala długości odpychania (jednostki świata).
  repulsion_length: f32,
  // Siła członu fazowego (jednostki współczynników macierzy).
  phase_pull: f32,
}

// Macierz sił `force_matrix[a * T + b]`: siła, z jaką typ `a` działa na typ `b`.
@group(0) @binding(7) var<storage, read_write> force_matrix: array<f32>;
// Parametry reguł (promienie, jądro, tarcie…); wspólne dla wszystkich kroków klatki.
@group(0) @binding(8) var<uniform> rule_params: RuleParams;
// Jednostkowe odchylenia częstości własnej gatunków `species_offsets[s]` ([−½, ½]); ω_s =
// `natural_frequency` + `frequency_spread`·odchylenie.
@group(0) @binding(13) var<storage, read_write> species_offsets: array<f32>;
// Pary faz `phase_pairs[a * T + b]` (a: sąsiad, b: cząstka własna) jako (J, K, α, 0): mnożniki
// globalnych J i K (opcja `phase_pairs`) i przesunięcie α w obrotach (opcja `phase_lag`).
@group(0) @binding(14) var<storage, read_write> phase_pairs: array<vec4<f32>>;
