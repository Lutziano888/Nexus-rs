# Nexus: was fehlt genau (Stand 2026-12-11)

Herkunft der Angaben: **[Code]** im Quelltext geprüft, **[Probe]** mit einem Testskript in Nexus geprüft,
**[Erfahrung]** aus den Seitentests (tagesschau, MDN, Wikipedia, GitHub) oder Fachwissen, nicht einzeln geprüft.

## HTML

Vorhanden [Code]: Parser nach HTML5 (html5ever), Kodierungserkennung, alle Textelemente, Listen, Tabellen, `<details>`,
`<picture>`/`srcset`, `<img>`, Inline-`<svg>` (als Bild), `<template>`, deklaratives Shadow DOM (flach), `<slot>`,
Formularelemente als Boxen mit Standardgröße, `<noscript>`, `[hidden]`, `<base>`, `<meta charset>`.

| Fehlt | Folge |
|---|---|
| Formularelemente **malen** (`input`, `button`, `select`, `textarea`, `checkbox`, `radio`, `progress`, `meter`): sie haben Größe, aber kein Aussehen | Suchfelder, Einstellungen unsichtbar [Erfahrung] |
| `<iframe>`, `<embed>`, `<object>`: Box ohne Inhalt | Einbettungen leer |
| `<video>`, `<audio>`, `<canvas>`: Box ohne Inhalt | keine Medien/Grafiken |
| `<noscript>`: Inhalt wird gezeigt, obwohl Skripte laufen [Code: ua.css, Parser mit `scripting_enabled:false`] | „JavaScript aktivieren“-Hinweise erscheinen zusätzlich |
| `<dialog>` modal / `popover` / Top-Layer | Dialoge, Popups [Code: nur `display:none`/Position] |
| `contenteditable`, Textauswahl, Kopieren | nicht bearbeitbar [Code: 0 Treffer] |
| `<math>` (MathML) | Formeln fehlen [Code: 0 Treffer] |
| `<map>`/`<area>` Klickflächen, `<marquee>`, `<ruby>` Feinheiten | selten |
| Formular absenden (GET/POST), Validierung, `<datalist>` | keine Suche per Formular |
| Rechts-nach-links-Text (`dir=rtl`, Bidi), `writing-mode`, `hyphens` | Arabisch/Hebräisch falsch [Code: 0 Treffer für bidi/writing-mode] |

## CSS

Vorhanden [Code]: 102 Eigenschaften (Box, Rand, Hintergrund, Schrift, Float, Position, Overflow, Flex, Grid, Tabellen,
Listen, `mask-*`, `object-fit`, `opacity`, `translate`), Kurzschreibweisen (`margin`, `padding`, `border*`, `background`,
`font`, `flex`, `gap`, `grid-*`, `inset`, `overflow`, `list-style`, `text-decoration`), `calc()`/`min()`/`max()`/`clamp()`,
`var()`, `rgb/rgba/hsl/hsla`, `@media`, `@supports`, `@layer`, `@import`, Selektoren mit `:is/:where/:not/:has`,
`:nth-*`, `:hover/:focus/:checked/...`, Attributselektoren, `::before/::after`, `width: min/max/fit-content`, `!important`.

**Fehlende Eigenschaften** (häufig → selten):
- Schatten und Effekte: `box-shadow`, `text-shadow`, `filter`, `backdrop-filter`, `mix-blend-mode`, `clip-path`, `outline`, `outline-offset`
- Hintergründe: `linear-gradient`, `radial-gradient`, `conic-gradient` (werden ignoriert), `background-attachment`, `background-clip`, `background-origin`, `background-blend-mode`, mehrere Hintergründe teils
- Rand: `border-image`, `border-*-width` Feinheiten ok; `outline` fehlt ganz
- Schrift: `@font-face`/`font-display`, `font-variant*`, `font-stretch`, `font-feature-settings`, `font-synthesis`, `text-rendering`, `font-smooth`
- Text: `text-shadow`, `text-decoration-color/style/thickness`, `text-underline-offset`, `text-wrap`, `text-align-last`, `text-justify`, `word-break`, `overflow-wrap`/`word-wrap`, `hyphens`, `tab-size`, `line-clamp`/`-webkit-line-clamp`, `direction`, `unicode-bidi`, `writing-mode`, `text-orientation`, `quotes`, `white-space` Teilwerte (`break-spaces`)
- Layout: `aspect-ratio`, `columns`/`column-count`/`column-width`/`column-rule` (Spalten), `place-items/-content/-self`, `inset-inline/-block`, `margin-inline/-block`, `padding-inline/-block`, `block-size`/`inline-size`, `contain`, `content-visibility`, `container-type` (+ `@container`), `scroll-snap-*`, `scroll-behavior`, `overscroll-behavior`, `scrollbar-width/-color/-gutter`, `position: sticky` nur gegen das Fenster
- Verwandlung/Animation: `transform` nur `translate` (kein `scale/rotate/skew/matrix`), `transform-origin`, `perspective`, `rotate/scale/translate` (einzeln), `transition*`, `animation*`, `@keyframes`, `will-change` (ignoriert), `offset-path`
- Interaktion: `cursor` (Mauszeiger kommt nur aus Element-Art), `pointer-events`, `user-select`, `resize`, `touch-action`, `caret-color`, `accent-color`, `appearance`, `color-scheme`, `forced-colors`
- Sonstiges: `counter-reset/-increment`, `content: counter()`, `quotes`, `all`, `isolation`, `image-rendering`, `object-view-box`, `list-style-image`, `marker-*`, `empty-cells`, `caption-side`, `table`-Feinheiten, `shape-outside`, `initial-letter`

**Fehlende Selektoren** [Code]: `::selection`, `::placeholder`, `::first-line`, `::first-letter`, `::marker` als Stil, `::backdrop`,
`:target-within`, `:user-invalid`, `:focus-visible` (nur teilweise), `:lang()`-Feinheiten, `:nth-child(of S)`.

**Fehlende Werte/Regeln**: `@font-face`, `@keyframes`, `@container`, `@page`, `@property`, `@scope`, `@starting-style`;
`color-mix()`, `lab()/lch()/oklch()/oklab()/hwb()`, `light-dark()`, `env()`, `counter()`, `attr()` mit Typen,
Einheiten `lh`, `rlh`, `cqw/cqh`, `svh/lvh` teils, `image-set()` teils, Verläufe als Werte.

## JavaScript

Motor: Boa 0.22 (ES2023 weitgehend). **Fehlt im Motor selbst** [Probe]: RegExp-Flag `s` (dotAll), Unicode-Eigenschaften `\p{…}`,
`Array.fromAsync`, `ReadableStream` und Streams, `Path2D`, `OffscreenCanvas`, ES-Module (`import`/`export`, `<script type=module>`),
Top-Level-`await`; ein Übersetzungsfehler („binding must exist“) bei manchen Skripten.

**DOM: vorhanden** [Probe/Code]: Abfragen, Baumänderungen, Attribute, Klassen, `innerHTML`, Stile, `dataset`, Ereignisse mit
Capture/Bubble, Timer, `MutationObserver`/`IntersectionObserver`/`ResizeObserver` als Stubs, `fetch`/XHR, `URL`, `FormData`,
Layout-Werte, `getComputedStyle` (22 Eigenschaften), nachgeladene Skripte.

**Fehlt oder ist nur ein Stub:**
- Echte **Observer**: `MutationObserver` meldet nichts; `IntersectionObserver` meldet alles sichtbar; `ResizeObserver` nichts
- **Fokus/Eingabe:** Tippen in Felder, `input`/`change`/`keyup`/`keypress`, `selectionStart/End`, `setSelectionRange`, `focus` zeichnet nichts, Zwischenablage, Drag & Drop
- **Formulare:** `submit`, `requestSubmit`, `reset`, `FormData(form)` mit Dateien, `checkValidity`, `validity`
- **Shadow DOM:** `attachShadow` nur als normales Kind, kein Stil-Scoping; `customElements.define` ist ein Stub (keine Upgrades, kein `connectedCallback`)
- **Navigation:** `history.pushState` ändert nur `location`, kein Neuladen/Seitenwechsel, `popstate` fehlt; `location.assign/replace/reload` unklar [Erfahrung]; `window.open`
- **Speicher:** `localStorage`/`sessionStorage` nur im RAM; `document.cookie` leer; kein `indexedDB`, `caches`, Service Worker
- **Netz:** `fetch` ohne Preflight, `credentials`, Streams, `abort` an der Anfrage; keine WebSockets, EventSource, `sendBeacon` echt
- **Medien/Grafik:** `<canvas>` 2D/WebGL, Web Audio, `<video>`-API, `IntersectionObserver`-Geometrie, `matchMedia` (immer `false`), `devicePixelRatio` fest 1
- **Wirkung auf die Anzeige:** `scrollTo/scrollIntoView` tun nichts; `getBoundingClientRect` ignoriert das Scrollen; Größen beim ersten Skriptlauf 0;
  `getComputedStyle` beim ersten Aufruf leer; `element.animate()` ist ein leerer Stub; `requestAnimationFrame` ohne Frame-Takt der Anzeige
- **Sonstiges:** `Intl` nur ein Stub (Datum/Zahlen unlokalisiert), `Worker`, `SharedArrayBuffer`-Threads, `crypto.subtle`, `Notification`,
  `navigator.mediaDevices/serviceWorker/connection`, Berechtigungen, Fullscreen, Pointer Lock, Gamepad, Geolocation

## Empfohlene Reihenfolge zum Einbauen (alles erste, dann Rest)

1. **Sichtbar und häufig** (je S–M): Formularelemente malen, `box-shadow`/`text-shadow`/`outline`, Verläufe,
   `aspect-ratio`, `<noscript>` ausblenden (Skripte sind an), `::placeholder`/`::selection`, `cursor`/`pointer-events`/`user-select`
2. **Schriften und Text:** `@font-face` (WOFF2), `word-break`/`overflow-wrap`, `line-clamp`, `text-decoration-*`, `columns`, `counter()`
3. **Verwandlung:** `transform` komplett, `transition`, `@keyframes`/`animation`, `filter`/`clip-path`
4. **Eingabe und Navigation:** Fokus, Tippen, `input`/`change`, Formular absenden, `history`/Seitenwechsel, Textauswahl/Kopieren
5. **JS-Reife:** echte Observer, Custom Elements + Shadow-Stile, `localStorage`/Cookies auf Platte, `matchMedia` echt, `scrollTo`
6. **Große Bausteine:** `<iframe>`, `<video>`/`<audio>`, `<canvas>`, ES-Module, Tabs
