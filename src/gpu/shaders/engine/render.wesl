// Rysowanie cząstek wprost z bufora stanu: 6 wierzchołków na cząstkę (quad z elipsą),
// elipsa wydłużona z prędkością, obrót bez trygonometrii. Wierzchołek
// niesie (narożnik quada, numer cząstki), patrz `particle_quads` w `src/gpu/mod.rs`.

import bevy_sprite_render::mesh2d::view_bindings::view;
import super::types::Particle;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<storage, read> particles: array<Particle>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<storage, read> colors: array<vec4<f32>>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> params: RenderParams;
// Model cząstek (pola z reguł) jako słowa, w kolejności `particles`; czytamy tylko pole odcienia.
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<storage, read> model: array<u32>;

// Obrzeże quada (w promieniach cząstki) na wygładzenie krawędzi: ok. 1 piksela przy promieniu
// 4 pikseli.
const AA_PAD: f32 = 1.25;

struct Vertex {
  // xy: narożnik quada w jednostkach promienia, z: numer cząstki.
  @location(0) position: vec3<f32>,
}

struct VertexOutput {
  @builtin(position) clip: vec4<f32>,
  @location(0) corner: vec2<f32>,
  // Kolor cząstki (liniowy RGB): z palety gatunków albo z pola odcienia modelu.
  @location(1) @interpolate(flat) color: vec3<f32>,
  // Wydłużenie elipsy (oś główna w promieniach), 1 dla okręgu. W trybie rozmycia 1: połowa
  // długości kernela (przemieszczenia w czasie ekspozycji) w promieniach, 0 dla okręgu.
  @location(2) @interpolate(flat) stretch: f32,
}

struct RenderParams {
  radius: f32,
  velocity_threshold: f32,
  analytic_aa: f32,
  lag: f32,
  tick: f32,
  // Tryb motion blur (`MotionBlur` w `src/gpu/mod.rs`): 0 wyłączony, 1 splot dysku z kernelem
  // jednoosiowym wzdłuż prędkości,
  // i 2 akumulacja klatek (cząstki jak przy 0, zanik poprzedniej klatki robi `accumulation.rs`).
  motion_blur: u32,
  // Skala rozmycia (`RenderQuality::blur_scale`): mnoży długość kernela w trybie 1.
  blur_scale: f32,
  // Słowo pola odcienia w modelu cząstki (`//@hue` w regułach), `NO_HUE`: kolor z palety gatunków.
  hue_word: u32,
  // Słowa modelu na cząstkę.
  model_words: u32,
}

const NO_HUE: u32 = 0xffffffffu;
// Nasycenie i jasność koloru z odcienia (HSV, przestrzeń sRGB).
const HUE_SATURATION: f32 = 0.75;
const HUE_VALUE: f32 = 1.0;

// Kolor cząstki `index`: odcień z pola modelu (część ułamkowa wartości to pełne koło barw) albo
// kolor gatunku z palety.
fn particle_color(index: u32, species: u32) -> vec3<f32> {
  if params.hue_word == NO_HUE {
    return colors[species].rgb;
  }
  let h = fract(bitcast<f32>(model[index * params.model_words + params.hue_word]));
  // HSV → sRGB bez gałęzi, potem przybliżenie do liniowego (paleta też jest liniowa).
  let k = fract(vec3<f32>(h) + vec3<f32>(1.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0;
  let srgb = HUE_VALUE * mix(vec3<f32>(1.0), clamp(abs(k) - 1.0, vec3<f32>(0.0), vec3<f32>(1.0)), HUE_SATURATION);
  return pow(srgb, vec3<f32>(2.2));
}

const MOTION_BLUR_ELONGATION: u32 = 1u;

// Warstwa cząstki: skrót jej stałego id (PCG) jako głębokość. Stan leży w kolejności komórek siatki,
// więc bez tego (opaque, wygrywa ostatnia rysowana) cząstka z późniejszej komórki zawsze
// przykrywałaby wcześniejsze, a granice komórek byłyby widoczne jako prostokątne krawędzie
// plam koloru (szczególnie przy wydłużonych, szybkich cząstkach). Test głębokości nic nie kosztuje
// (500k–1M cząstek: bez różnicy w czasie klatki).
fn layer(index: u32) -> f32 {
  let state = index * 747796405u + 2891336453u;
  let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
  return f32(((word >> 22u) ^ word) & 0xffffu) / 65536.0;
}

@vertex
fn vertex(v: Vertex) -> VertexOutput {
  let index = u32(v.position.z);
  let p = particles[index];
  let corner = v.position.xy;
  var velocity = p.vel * params.tick;
  if params.motion_blur == MOTION_BLUR_ELONGATION {
    velocity = velocity * params.blur_scale;
  }
  var axes = vec2<f32>(params.radius);
  var rot = vec2<f32>(1.0, 0.0);
  var stretch = 1.0;
  // Mnożnik `corner` (jednostki promienia) do pozycji lokalnej: jedynka dla elipsy (narożnik
  // opisuje wtedy okrąg jednostkowy), w trybie 1 rozmiar prostokąta quada w promieniach.
  var extent = vec2<f32>(1.0);
  let blur = params.motion_blur == MOTION_BLUR_ELONGATION;
  if blur {
    stretch = 0.0;
  }
  if dot(p.vel, p.vel) > params.velocity_threshold {
    let speed_sq = dot(velocity, velocity);
    let len = sqrt(speed_sq);
    if blur {
      // Kernel pudełkowy o długości `len` (przemieszczenie w czasie ekspozycji) wzdłuż ruchu:
      // quad obejmuje dysk przesunięty o ±len/2.
      stretch = 0.5 * len / params.radius;
      extent = vec2<f32>(1.0 + stretch, 1.0);
    } else {
      let s = log2(2.0 + speed_sq);
      axes = params.radius * vec2<f32>(s, 0.75 / s + 0.25);
      stretch = s;
    }
    // Połowa kąta jako (sin, cos) bez trygonometrii, patrz `rotation_from_velocity`.
    var hv: vec2<f32>;
    if velocity.x >= 0.0 {
      hv = vec2<f32>(velocity.y, len + velocity.x);
    } else {
      hv = select(-1.0, 1.0, velocity.y >= 0.0) * vec2<f32>(len - velocity.x, velocity.y);
    }
    hv = hv / length(hv);
    rot = vec2<f32>(hv.y * hv.y - hv.x * hv.x, 2.0 * hv.x * hv.y);
  }
  // Z wygładzaniem quad jest większy od okręgu o obrzeże na przejście krycia (poza okręgiem).
  let pad = select(1.0, AA_PAD, params.analytic_aa > 0.5);
  let local = corner * pad * extent * axes;
  // Interpolacja: pozycja sprzed `lag` sekund (cofnięcie wzdłuż prędkości). Prędkość nie zawija się na
  // torusie, więc tuż po zawinięciu cząstka jest rysowana poza światem, a nie pasem przez świat.
  let center = p.pos - params.lag * p.vel;
  let world = center + vec2<f32>(
    rot.x * local.x - rot.y * local.y,
    rot.y * local.x + rot.x * local.y
  );
  var out: VertexOutput;
  out.clip = view.clip_from_world * vec4<f32>(world, 0.5 * layer(p.id), 1.0);
  out.corner = corner * pad * extent;
  out.color = particle_color(index, p.species);
  out.stretch = stretch;
  return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
  let color = in.color;
  var d = length(in.corner);
  var conv = 1.0;
  if params.motion_blur == MOTION_BLUR_ELONGATION {
    // `corner` to pozycja w promieniach we współrzędnych (wzdłuż ruchu, w poprzek). Obraz to splot
    // dysku z kernelem pudełkowym o połowie długości `hl`: piksel jest pokryty przez dysk
    // przesunięty o t ∈ [-hl, hl] dla t ∈ [u - h, u + h], h = √(1 - v²) (cięciwa dysku), więc
    // krycie = długość części wspólnej obu przedziałów / (2·hl). Krycie spada, im dłuższy kernel
    // (jak przy prawdziwej ekspozycji).
    let hl = in.stretch;
    let u = in.corner.x;
    let v = in.corner.y;
    if hl > 1.0e-3 {
      let h = sqrt(max(1.0 - v * v, 0.0));
      let overlap = max(min(u + h, hl) - max(u - h, -hl), 0.0);
      conv = min(overlap / (2.0 * hl), 1.0);
    }
    // Odległość od odcinka środków (nośnik splotu to kapsuła): do wygładzenia krawędzi.
    d = length(vec2<f32>(max(abs(u) - hl, 0.0), v));
  }
  var coverage: f32;
  if params.analytic_aa > 0.5 {
    // Krycie piksela z odległości od krawędzi okręgu (w jednostkach promienia): pełne w
    // środku, liniowe przejście na szerokość piksela. `fwidth` w jednolitym przepływie.
    let w = max(fwidth(d), 1.0e-4);
    coverage = clamp((1.0 - d) / w + 0.5, 0.0, 1.0);
  } else {
    if d > 1.0 {
      discard;
    }
    coverage = 1.0;
  }
  if params.motion_blur == MOTION_BLUR_ELONGATION {
    return vec4<f32>(color, coverage * conv);
  }
  if params.analytic_aa > 0.5 {
    return vec4<f32>(color, coverage);
  }
  return vec4<f32>(color, 1.0);
}
