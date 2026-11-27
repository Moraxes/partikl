// Kolory podglądu struktur (observability): czyste funkcje, bez wiązań. `render.wesl` czyta etykietę
// cząstki z bufora `labels[id]` i wybiera kolor według trybu.
//
// Etykieta: x = indeks struktury (NONE: gaz albo jądro bez struktury), y = wartość zależna od trybu
// (liczy ją CPU przy zmianie trybu albo nowej analizie):
//  - MODE_STRUCTURE: indeks struktury (jak x);
//  - MODE_CLASS: klasa (CLASS_*);
//  - MODE_ORIENTATION: orientacja ziarna jako odcień 0..65535 (NONE poza ziarnami).
//  - MODE_PERSISTENCE: trwałość przynależności 0..65535 (NONE: gaz albo brak historii).
// MODE_DIRECTION nie potrzebuje etykiety: odcień z kierunku prędkości.

const NONE: u32 = 0xffffffffu;

const MODE_SPECIES: u32 = 0u;
const MODE_STRUCTURE: u32 = 1u;
const MODE_CLASS: u32 = 2u;
const MODE_ORIENTATION: u32 = 3u;
const MODE_DIRECTION: u32 = 4u;
const MODE_PERSISTENCE: u32 = 5u;

const CLASS_GAS: u32 = 0u;
const CLASS_ISOLATED: u32 = 1u;
const CLASS_OBJECT: u32 = 2u;
const CLASS_GRAIN: u32 = 3u;
const CLASS_BOUNDARY: u32 = 4u;
const CLASS_PHASE: u32 = 5u;

// Szarość gazu i cząstek bez wartości w danym trybie.
const GREY: vec3<f32> = vec3<f32>(0.06, 0.06, 0.06);
// Przyciemnienie cząstek spoza wybranej struktury.
const DIM: f32 = 0.12;

// Odcień `h` w [0, 1), nasycenie i jasność w [0, 1] → liniowe RGB (przybliżenie bez potęg).
fn hsv(h: f32, s: f32, v: f32) -> vec3<f32> {
  let k = fract(vec3<f32>(h) + vec3<f32>(1.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0;
  let rgb = v * mix(vec3<f32>(1.0), clamp(abs(k) - 1.0, vec3<f32>(0.0), vec3<f32>(1.0)), s);
  return rgb * rgb;
}

// Skrót liczby do odcienia (sąsiednie indeksy dostają odległe odcienie).
fn hashed_hue(x: u32) -> f32 {
  let state = x * 747796405u + 2891336453u;
  let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
  return f32(((word >> 22u) ^ word) & 0xffffu) / 65536.0;
}

fn class_color(kind: u32) -> vec3<f32> {
  switch kind {
    case 1u: { return vec3<f32>(0.25, 0.25, 0.3); }
    case 2u: { return vec3<f32>(1.0, 0.45, 0.05); }
    case 3u: { return vec3<f32>(0.1, 0.45, 1.0); }
    case 4u: { return vec3<f32>(0.9, 0.05, 0.6); }
    case 5u: { return vec3<f32>(0.1, 0.85, 0.3); }
    default: { return GREY; }
  }
}

fn direction_color(vel: vec2<f32>) -> vec3<f32> {
  let speed = length(vel);
  if speed < 1.0 {
    return GREY;
  }
  let hue = atan2(vel.y, vel.x) / 6.28318530718 + 0.5;
  // Jasność rośnie z prędkością i nasyca się ok. 100 j/s.
  return hsv(hue, 0.85, 0.35 + 0.65 * min(speed / 100.0, 1.0));
}

// Kolor cząstki w trybie `mode`; `species_color` to kolor gatunku (tryb domyślny).
fn particle_color(mode: u32, species_color: vec3<f32>, label: vec2<u32>, vel: vec2<f32>) -> vec3<f32> {
  switch mode {
    case 1u: {
      return select(hsv(hashed_hue(label.y), 0.8, 1.0), GREY, label.y == NONE);
    }
    case 2u: {
      return class_color(label.y);
    }
    case 3u: {
      return select(hsv(f32(label.y) / 65536.0, 0.9, 1.0), GREY, label.y == NONE);
    }
    case 4u: {
      return direction_color(vel);
    }
    case 5u: {
      // Przelotne czerwone, trwałe turkusowe.
      return select(hsv(0.5 * f32(label.y) / 65535.0, 0.85, 1.0), GREY, label.y == NONE);
    }
    default: {
      return species_color;
    }
  }
}

// Podświetlenie: przy wybranej strukturze (`selected != NONE`) reszta przygaszona.
fn highlighted(color: vec3<f32>, label: vec2<u32>, selected: u32) -> vec3<f32> {
  return select(color, color * DIM, selected != NONE && label.x != selected);
}
