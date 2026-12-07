//! Stałe symulacji. Wszystkie odległości w jednostkach świata.

/// Krok czasowy symulacji (sekundy).
pub const DELTA_TIME: f64 = 0.01;
/// Kwadrat prędkości poniżej którego cząstka uznawana jest za nieruchomą.
pub const VELOCITY_THRESHOLD: f32 = 0.0001;

/// Środek trójkątnego jądra siły oddziaływania.
pub const KERNEL_MIDDLE: f32 = 30.0;
/// Szerokość (połowa podstawy) trójkątnego jądra siły oddziaływania.
pub const KERNEL_WIDTH: f32 = 10.0;
/// Największy zasięg oddziaływania (`RuleParams::reach`): poza nim siła jest zerowa, a siatka
/// dobiera bok komórki do bieżącego zasięgu.
pub const MAX_REACH: f32 = 200.0;
/// Najmniejszy promień jądra (`kernel_middle + kernel_width`) ustawiany klawiszami `[` `]`.
pub const MIN_SCALED_REACH: f32 = 10.0;
/// Na ile komórek siatki przestrzennej dzieli się zasięg oddziaływania: komórka ma bok
/// `reach / GRID_REACH`, a sąsiedztwo to `(2·GRID_REACH + 1)²` komórek. Mniejsze
/// komórki to mniej kandydatów poza zasięgiem, ale więcej i krótszych przebiegów.
pub const GRID_REACH: i32 = 2;

/// Poniżej tej odległości działa twarde odpychanie niezależne od typu cząstek.
pub const REPULSION_RADIUS: f32 = 1.0;

/// Skala przyciągania z macierzy: współczynnik macierzy razy to daje przyspieszenie (j/s²).
pub const ATTRACTION_SCALE: f32 = 10.0;

/// Współczynnik tarcia kwadratowego (proporcjonalnego do |v|·v).
pub const FRICTION_COEFF: f32 = 0.01;

// Parametry boidów. Wszystkie składowe są przyspieszeniami (j/s²).
/// Zasięg separacji (sprężyny od wszystkich sąsiadów bliżej niż to).
pub const SEPARATION_RADIUS: f32 = 3.5;
/// Sztywność sprężyny separacji (1/s²): siła od jednego sąsiada to `k · (R − d)`.
pub const SEPARATION_STIFFNESS: f32 = 10.0;
/// Nasycenie separacji: suma sprężyn dzielona przez `1 + n / to`, więc w tłumie rośnie wolniej niż
/// liczba sąsiadów (najwyżej ok. `k · R · to`).
pub const SEPARATION_SATURATION: f32 = 4.0;
pub const VISION_RADIUS: f32 = 40.0;
/// Sztywność sprężyny do środka sąsiadów własnego gatunku (1/s²).
pub const COHESION_STIFFNESS: f32 = 1.0;
/// Szybkość wyrównania prędkości do średniej sąsiadów własnego gatunku (1/s).
pub const ALIGNMENT_RATE: f32 = 1.0;
pub const TARGET_SPEED: f32 = 40.0;
pub const DRIVE_RATE: f32 = 0.0;
pub const FOV_COS: f32 = 0.86;

// Parametry faz (swarmalatory, `rules/default_rules.wesl`); przy zerach faza nie wpływa na ruch. Faza
// jest w obrotach (1 = pełny cykl).
/// J: człon fazowy `PHASE_PULL·J·cos 2πΔθ` dodawany do współczynnika macierzy (podobne fazy
/// przyciągają się mocniej przy J > 0, przeciwne przy J < 0).
pub const PHASE_ATTRACTION: f32 = 0.0;
/// K (1/s): sprzężenie faz z sąsiadami (Kuramoto), K > 0 synchronizuje, K < 0 rozsynchronizowuje.
pub const PHASE_COUPLING: f32 = 0.0;
/// ω (obr/s): częstość własna fazy.
pub const NATURAL_FREQUENCY: f32 = 0.0;
/// Rozrzut częstości między gatunkami (obr/s): ω gatunku s to `ω + spread·(s/(T−1) − ½)`.
pub const FREQUENCY_SPREAD: f32 = 0.0;
/// ρ: skala długości odpychania (jednostki świata); klawisze `[` `]` skalują ją razem z jądrem.
pub const REPULSION_LENGTH: f32 = 10.0;
/// Siła członu fazowego w jednostkach współczynników macierzy (typowy |c|): współczynnik pary to
/// `c + phase_pull·J·cos 2πΔθ`, a w jądrze `paper` także skala odpychania 1/d.
pub const PHASE_PULL: f32 = 300.0;
