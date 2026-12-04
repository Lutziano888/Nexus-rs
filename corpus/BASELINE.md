# Korpus-Baseline

Messung: Release-Build, M1, nur Dekodieren + Parsen (kein CSS, kein Layout) · 2026-12-04 ·
`nexus-shot corpus/<name>/index.html`, Median aus 3 Läufen · RAM = Working Set des Prozesses nach dem Parsen.

| Seite | Bytes | Knoten | parse_ms | ram_mb | Encoding |
|---|---:|---:|---:|---:|---|
| wikipedia | 458 498 | 10 481 | 10.0 | 8.0 | UTF-8 |
| hackernews | 32 583 | 1 213 | 1.3 | 4.7 | UTF-8 |
| mdn | 396 343 | 10 055 | 8.6 | 7.4 | UTF-8 |
| blog | 99 574 | 4 447 | 3.3 | 5.5 | UTF-8 |
| news | 1 522 942 | 7 725 | 38.1 | 11.8 | UTF-8 |
