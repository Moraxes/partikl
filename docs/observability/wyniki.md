# Observability: wyniki (checkpoint 3)

Pomiary z 2026-11-27, gałąź `observability`. Świat 3840×2160, 100 tys. cząstek, 4000 kroków,
domyślne opcje i parametry, 11 macierzy z `macro_stats::matrices()`. Dane w `.artifacts/structures/`
(`baseline/`, `h2-*`, `h3-no-boids`, `h4-no-sampling`, `h5-double`, `chains*`, `sens/`).

## Co mierzy biblioteka

Crate `crates/analysis` (bez Bevy): jądra (DBSCAN, eps 5, min_pts 8), grafy jąder (Delaunay,
Gabriel, RNG na torusie), wiązania (stała odległość w oknie 10 migawek co 25 kroków, wspólny ruch),
nawinięcia, ψₙ i ziarna, ruch (porządek polarny, nematyczny, wirowy), klasy jąder (obiekt, ziarno,
granica, faza), deskryptory, skłonność i różnorodność. Cała analiza 100 tys. cząstek: 5–15 ms.

## Przegląd macierzy (`baseline/summary.csv`, ziarno 0)

| Macierz | Jądra | W jądrach | Obiekty | Fazy | φ_bound | Uwagi |
|---|---|---|---|---|---|---|
| random3_s11 | 671 | 38% | 48 | 0 | 0 | pary jąder lecące razem |
| random3_s22 | 1592 | 81% | 214 | 0 | 0,04 | luźne grupy, ruch chaotyczny |
| random3_s33 | 182 | 99% | 28 | 0 | 0,72 | łańcuchy 5–20 jąder, anizotropia ≈ 0,97, w ruchu |
| random3_s44 | 751 | 100% | 225 | 0 | 0,86 | krótkie łańcuchy 2–7 jąder |
| random6_s55 | 933 | 43% | 62 | 0 | 0 | |
| random6_s66 | 242 | 82% | 10 | 0 | 0,02 | |
| all_attract | 407 | 100% | 0 | 0 | 0 | wielkie, odosobnione jądra (dalej niż 45) |
| all_repel | 5506 | 100% | 27 | 2 | 0,77 | siatka trójkątna na całym torusie |
| self_sort | 1130 | 100% | 0 | 0 | 0 | jak all_attract |
| chase | 601 | 8% | 1 | 0 | 0 | prawie sam gaz |
| zero | 1127 | 100% | 215 | 0 | 0,26 | same boidy: nieruchome skupiska |

φ_bound to udział cząstek w strukturach trwałych (śledzonych przez trzy analizy co 500 kroków,
Jaccard ≥ 0,5) o liczności ≥ 100. Asortatywność gatunków w obiektach s33 i s44 wynosi ok. −0,6
(z ≈ −8 i −27): łańcuchy łączą jądra różnych gatunków, zgodnie z obserwacją „naprzemiennych
łańcuchów”.

## Hipotezy (etap 4)

### 1. Łańcuchy są napięte, nie leżą w martwej strefie

- Odstęp środków sąsiednich jąder w łańcuchach s33: mediana 20,0, q10–q90 19,7–20,5 (84 krawędzie).
  Łańcuchy stoją dokładnie na wewnętrznej krawędzi pierścienia 20–40.
- Rozkład sił (lustro CPU, zgodne z GPU): składowa przyciągania z macierzy wzdłuż każdej krawędzi
  jest dodatnia na wszystkich 84 krawędziach, mediana ok. 570 j/s² na cząstkę (q10 260, q90 870).
  Separacja, spójność i wyrównanie między jądrami łańcucha są zerowe (sąsiednie jądra mają różne
  gatunki, boidy działają w obrębie gatunku).
- Interpretacja: jądro ma promień kilku jednostek, więc przy odstępie środków 20 część par cząstek
  jest już w pierścieniu i silnie się przyciąga, a reszta jest w martwej strefie. Łańcuch zatrzymuje
  się na granicy martwej strefy pod dużym napięciem.
- Test cięcia (usunięcie środkowego jądra najdłuższego łańcucha, dalej 3 s): przerwa między
  sąsiadami usuniętego jądra rośnie 42,6 → 97,8 (bez cięcia 42,3 → 42,3). Końce się cofają, jak
  w napiętej strukturze. Uwaga: łańcuchy s33 poruszają się (ruch polarny), więc część rozjazdu może
  wynikać z różnej prędkości kawałków.
- Świat +10% w osi x: odstęp bez zmian (mediana 20,0), cięcie: 41,6 → 137,1. Bez próbkowania
  sąsiadów: mediana 19,9, cięcie 44,3 → 365,9 (bez cięcia 49,0).
- Żaden łańcuch nie obiega torusa; skończone łańcuchy trwają mimo napięcia. Hipoteza „napięty
  łańcuch przetrwa tylko bez końców” się nie potwierdza w tej postaci: coś trzyma końce (do
  sprawdzenia: wkład gazu i ruch całego łańcucha).

### 2. Siatka all_repel to kryształ klasterowy: potwierdzone

| Cząstki | Stała sieci a | Jąder w ziarnie | Cząstek na jądro |
|---|---|---|---|
| ×0,5 | 41,4 (ziarna małe; większość to nieuporządkowana sieć obiegająca torus) | ok. 3000 | ok. 10 |
| ×1 | 41,1 | 4160 | 18 |
| ×2 | 40,8 | 4211 | 36 |

Stała sieci zależy od zasięgu oddziaływania (≈ 40 = `kernel_middle + kernel_width`, a/30 ≈ 1,37),
nie od gęstości; liczba cząstek w węźle rośnie proporcjonalnie. Przy ×0,5 węzły są za lekkie na
uporządkowanie (więcej defektów).

### 3. Kto robi jądra: macierz

`cohesion_stiffness = 0` i `alignment_rate = 0` (`h3-no-boids`): jądra i struktury zostają we
wszystkich macierzach z niezerowymi współczynnikami (s33 φ_bound 0,72 → 0,84, s44 0,86 → 0,74,
all_repel siatka zostaje, choć mniejsza: 0,77 → 0,55). Macierz `zero` (same boidy) traci wszystkie
jądra (1127 → 0). Boidy wyraźnie pomagają tylko w s11 (w jądrach 38% → 10%) i s55.

### 4. Artefakty próbkowania: małe

Bez próbkowania sąsiadów (`h4-no-sampling`) liczby jąder i struktur zmieniają się o kilka procent;
największa zmiana: s44 φ_bound 0,86 → 0,67 (mniej obiektów, 225 → 177). Wnioski 1–3 się nie
zmieniają.

### 5. Faza czy obiekt: potwierdzone

Świat o dwukrotnej powierzchni i dwukrotnej liczbie cząstek (`h5-double`): liczba jąder i obiektów
podwaja się (np. s44 225 → 453, s22 214 → 459), a największa struktura jako ułamek N maleje
(s44 0,012 → 0,006): obiekty mają własną skalę. Siatka all_repel zostaje fazą: s_max/N 0,75 → 0,72,
czyli rośnie ze światem. Wyjątek: s33 (s_max/N 0,09 → 0,16), większe łańcuchy w większym świecie.

## Wrażliwość na progi (etap 3, punkt 6)

Każdy próg ±50% osobno, macierze s33, s44 i all_repel (`sens/<próg>-<wartość>/`).

- s44 i all_repel są stabilne: φ_bound w granicach ±0,05, liczba obiektów ±10%. Wyjątek:
  `min_pts = 12` zmniejsza ziarno all_repel (φ 0,77 → 0,57, węzły mają ok. 18 cząstek, więc część
  przestaje być jądrami).
- s33 waha się mocno (φ 0,47–0,98) także przy progach, które go nie dotyczą (`psi_min`: s33 nie ma
  ziaren). To szum samej symulacji: przebiegi GPU nie są deterministyczne (kolejność atomików), a
  trwałość wymaga, by kilkanaście łańcuchów przetrwało trzy analizy bez łączenia i podziału. Dla
  takich macierzy φ_bound trzeba uśredniać po kilku ziarnach (`STRUCT_SEEDS`).
- Wniosek: progi analizy są mniej ważne niż losowość przebiegu; raport dla jednej macierzy powinien
  podawać rozrzut z kilku ziaren.

## Ograniczenia i znane problemy

- Łańcuchowość wg planu (średnica RNG / liczba jąder) daje 0,5 dla pary jąder i ok. 1 dla
  długiego łańcucha; lepiej byłoby dzielić przez (liczba jąder − 1).
- Bez historii (pierwsza pauza tuż po starcie) wiązanie o stałej odległości to para bliżej niż 30;
  to przybliżenie, panel pokazuje, czy historia była.
- Rozkład sił jest w testach (lustro), w aplikacji wstrzymany (plan 5.5).
- Okresowość w czasie nie jest mierzona (`okresowosc-w-czasie.md`).
