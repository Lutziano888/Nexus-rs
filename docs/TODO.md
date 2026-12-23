# Stand und Todo für die nächste Sitzung (23.12.2026)

Zuerst lesen, dann `HANDOFF.md` (oberster Abschnitt, Nachtrag 85 bis 90). Mit dem Nutzer Deutsch reden, kurz und einfach.

## Worum es geht
- **Lazuli** ist der Browser, **Nexus** die Engine (Rust, eigenes Layout, Malen auf der CPU, V8 für Skripte). Ziel des Nutzers: schneller und besser als Brave.
- Engine und Fenster (`apps/nexus`) liegen hier. Der Browser liegt auch in https://github.com/Lutziano888/Lazuli und holt die Engine vom `main` dieses Repos (`cargo update -p nexus-engine`). Änderungen an `apps/nexus` müssen vorerst in beide Repos.

## Zweige
| Zweig | Inhalt |
|---|---|
| `claude/youtube-overlay-scroll-74dc6b` | **Hier weitermachen.** Alles aus `main`, dazu Nachtrag 90 (erstes Bild vor den wartenden Skripten) |
| `claude/smooth-video` | Videos flüssiger, unfertig, siehe unten |
| `claude/faster-styles` | Stilberechnung schneller, unfertig, siehe unten |
| `main` | Stand vor Nachtrag 90; erst nachziehen, wenn alles zusammen grün ist und der Nutzer es will |

## Todo

### A. Angefangenes fertig machen
1. Kompletten Testlauf auf dem Arbeitszweig machen; auf dem Endstand von Nachtrag 90 steht er noch aus.
2. `claude/smooth-video` und `claude/faster-styles` prüfen, fertig machen und einzeln in den Arbeitszweig führen, nach jedem testen. Zuerst `claude/faster-styles`. Stand der beiden: Abschnitt „Unfertige Zweige“.
3. Danach `apps/nexus/src` nach Lazuli übertragen.

### B. Neu gewünscht vom Nutzer (23.12.)
4. **Werbung weglassen.** Werbung soll nicht mehr geladen werden. Erkennt der Browser sie auf der Seite oder in ihrem JavaScript, wird sie weggelassen, auch bei YouTube.
   - Vorschlag: Anfragen an Werbeadressen gar nicht erst stellen (Filterlisten im üblichen Format, geprüft vor dem Holen: Skripte, Bilder, Rahmen, `fetch`, Vorausleser), dazu leere Werbeflächen ausblenden und Werbeangaben aus Daten nehmen, bevor Skripte sie lesen. Regeln stehen in Listen, nicht als Sonderfall im Code. Lizenz der Listen klären.
   - Ein Schalter je Seite, falls etwas nicht geht. Passt zur geplanten Phase 3 des Designs (Tracker-Sperre mit Schild).
   - Grenze: Stream-Schutz, BotGuard und PO-Token bei YouTube werden nicht umgangen. Verweigert YouTube deshalb ein Video, dem Nutzer sagen.
   - Messen: Seiten sollen dadurch schneller werden, das Prüfen der Adressen darf nicht auffallen.
5. **Lesezeichen.** Webseiten merken und anpinnen; Lesezeichen aus Brave, Chrome, Edge und ähnlichen übernehmen.
   - Vorschlag: Stern im Adressfeld, Verwaltung im Drei-Punkte-Menü, angepinnte Seiten auf der Startseite oder in der Leiste. Wo genau, den Nutzer fragen: Das Design kommt von ihm.
   - Übernehmen nur auf Klick und nur Lesezeichen, keine Passwörter oder Cookies. Chromium-Browser speichern sie als JSON (`Bookmarks` im Profilordner); dazu die übliche HTML-Exportdatei.
   - Speichern im Datenordner, übersteht Updates.
6. **Einstellungen im Drei-Punkte-Menü.** Ein Punkt „Einstellungen“ mit:
   - Hell oder Dunkel (dazu „wie das System“; gibt es schon als Knopf und Strg+Umschalt+D, gemerkt in `look.txt`),
   - Standard-Suchmaschine: DuckDuckGo, Google oder Yahoo. Heute fest `SEARCH` in `crates/nexus-engine/src/nav.rs`; Standard bleibt DuckDuckGo. Die eigene Suchmaschine des Nutzers soll später dazukommen.
   - Muss in beiden Designs gehen; das alte ist Standard, das neue ist Beta.

### C. Seiten noch schneller zeigen
7. `defer`-, `async`- und Modul-Dateien im Hintergrund holen, statt das Laden aufzuhalten. Plan am Ende dieser Datei.

### D. Später
8. Phase 2 des Designs: Fokus-Taste, Tab-Übersicht mit Vorschaubildern, Verlauf beim Gedrückthalten von „Zurück“.
9. Darstellungsfehler: fette Schrift fehlt auf MDN und GitHub, „Erscheinungsbild“ bei Wikipedia ist leer, Textkürzung bei DuckDuckGo.
10. Lazuli: Programm heißt noch `nexus.exe`, sucht Updates bei Nexus-rs, keine Läufe auf GitHub.

## Regeln des Nutzers
- Bei jedem Fehler: erst die Ursache belegen, dann ein Test, dann die Behebung. Tests nie abschwächen. Erwartete Werte aus Edge oder Chrome.
- Nach Webstandard lösen, keine Sonderfälle für einzelne Seiten. YouTube darf nicht langsamer werden.
- CAPTCHAs, Bot-Sperren, BotGuard, PO-Token und Stream-Schutz nicht umgehen. Keine Anmeldungen, keine Cookie-Zustimmung im Namen des Nutzers.
- Das Projekt ist öffentlich: nichts Privates committen. Kein force-push, `main` nur auf Wunsch. Pushes bündeln, ein neuer bricht den laufenden Windows-Lauf ab.
- Design der Leiste kommt vom Nutzer, nicht umgestalten.
- `update.rs`, `tools/installer` und `.github/workflows` gehören der Sitzung auf `claude/windows-incremental-layout`.

## Bauen und testen
- `CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 cargo build --release -p nexus --features v8`, Start mit `NEXUS_ENGINE=v8 NEXUS_PLAYER=1`. Für Tests immer einen leeren Ordner als `APPDATA`/`LOCALAPPDATA`.
- `cargo test --release --workspace --features nexus/v8,nexus-js/v8 --no-fail-fast`: alles grün.
- `NEXUS_ENGINE=v8 cargo test --release -p nexus-js -p nexus-engine --features nexus-js/v8 --no-fail-fast`: genau 8 alte Fehler (`a_click_handler_changes_the_style_after_restyle`, `constructable_stylesheets_apply`, `template_content_is_a_fragment`, `a_missing_module_is_reported_and_other_modules_still_run`, `a_module_error_names_the_position`, `an_external_module_imports_relative_modules`, `an_inline_module_uses_an_import_map`, `modules_run_after_classic_scripts_and_dynamic_import_works`).
- Ein kompletter Lauf dauert lange. Unterwegs nur Betroffenes testen, alles einmal am Ende.
- Nur unter Windows prüfbar: Titelleiste (`caption.rs`), Bildtakt, Ton, echtes Fenster. Dem Nutzer sagen, was er dort ansehen soll.

## Unfertige Zweige
Beide zweigen von `7134557` ab, also vor Nachtrag 90.

### `claude/smooth-video` (51f435c): **letzter Stand nicht kompiliert**
- Ursache fürs Ruckeln: Der Fenster-Thread zeigte die Bilder und führte auch Skripte, Layout und Malen aus. Neu zeigt ein eigener Thread die Bilder (`apps/nexus/src/cinema.rs`, `crates/nexus-sys/src/painter.rs`, `crates/nexus-paint/src/video.rs`), nur unter Windows; sonst bleibt der alte Weg.
- Gemessen mit einem Zwischenstand: 60-fps-Video mit Skriptlast 48 → 60 fps, größte Abstände (p99) 135–138 → 19–20 ms. YouTube beim Laden 10–12 → 57–59 fps, aber nur über 1–3,5 s, dann kam der Cookie-Dialog.
- 1080p60 ist nicht gelöst (34–45 fps alt, 36–45 neu): Dekodieren 13–14,5 ms und Farben 3,4–4,1 ms bei 16,7 ms je Bild. Die Farben laufen jetzt auf einem eigenen Thread, Wirkung ungemessen.
- Möglicher Rückschritt: Der Fenster-Thread braucht auf manchen Seiten länger je Bild (1080p60: 11–13 → 19–24 ms). Ursache nicht untersucht.
- Tests: `nexus-paint --test video` 5 grün, `nexus-media` 35 grün, beide vor den letzten Änderungen. Der neue Test in `nexus-engine/tests/media.rs` und die kompletten Läufe liefen nie.
- Nächste Schritte: bauen (zuletzt war `MediaHub::view` doppelt, eine davon heißt jetzt `view_pictures`), Tests. **Nur am PC des Nutzers:** 1080p60, Scrollen beim Abspielen, YouTube-Ladezeit, Quellenwechsel, Pause, Spulen, Ende, Menü, Vollbild, Größe ändern, Minimieren, Tabwechsel. Erst danach zusammenführen.

### `claude/faster-styles` (kompiliert)
- Seiten mit CSS-Zählern (Wikipedia) werden nicht mehr bei jeder Änderung ganz neu berechnet: Zähler sind ein eigener Durchlauf (`crates/nexus-css/src/counters.rs`). Der Regelindex sortiert auch nach Attributen, `:root`, `:is()`/`:where()`; gleiche Elemente teilen sich einen Stil. Dazu zwei Fehler der Teilberechnung behoben und getestet.
- Vorläufige Zeiten für einen vollen Durchlauf (Zwischenstand, PC unter Last): Wikipedia 39 → 17 ms, GitHub 146 → 52 ms, MDN 47 → 10 ms, News 28 → 10 ms.
- Tests: css, dom, layout, paint 849 grün; `restyle_fuzz` mit 3000 Startwerten grün. Nicht gelaufen: komplette `nexus-engine`-Tests, V8-Bau, `NEXUS_RESTYLE_CHECK=1` im Browser.
- Zeitmessung: `cargo run --release -p nexus-css --example style_bench -- corpus/github …`, alt gegen neu abwechselnd. Bringt der Filter mit eigenen Namen (`own_hashes` in `selectors.rs`) nichts, wieder entfernen.
- Beim Zusammenführen: Konflikte in `cascade.rs` um `self.fonts.used(el, …)` und in `nexus-engine/src/lib.rs`. `uses_counters` gibt es dort nicht mehr, der Arbeitszweig benutzt es noch in `learn_font_units`. Elemente mit `ch`/`ex` dürfen keinen Stil teilen. Danach `restyle_fuzz` und `learning_ch_gives_the_styles_of_a_whole_computation` laufen lassen.
- Zusammenführen lohnt sich zuerst hier: geht ganz in der Cloud.

## Plan: Seite übergeben, während `defer`-, Modul- und `async`-Dateien noch unterwegs sind


### Heute
- `Page::load` wartet im Ladethread auf alles: `prefetch_page` holt Stylesheets und alle klassischen Skripte (auch `defer`/`async`), `collect_modules` die Module Ebene für Ebene. Eine hängende `async`-Datei kann das erste Bild bis zu 30 s aufhalten.
- Höchstens 8 frühe Abrufe (`MAX_EARLY` in load.rs); `defer`/`async` nehmen Stylesheets die Plätze weg, `type=module` wird gar nicht früh gemeldet.
- `__finishLoading` (vmdom.js) feuert `DOMContentLoaded` und `load` zusammen; `async` an Modulen wird nicht beachtet.
- Falle: `compile` in v8modules.rs holt ein fehlgeschlagenes statisches `import` noch einmal, blockierend, im Oberflächenthread.

### Entwurf
- Die Seite besitzt einen Eingang (`Feed`), den ein eigener Thread füllt; er weckt das Fenster (`UserEvent::ScriptsCame { generation }`), nur wenn der Eingang leer war.
- `Fetches`: reiner Zustandsautomat ohne Netz (`start(plan) -> Urls`, `got(url, text) -> (Urls, Arrived)`), Module ohne Ebenen.
- `ResourceLoader::fetch_waiting(plan) -> Arc<Feed>`: Vorgabe synchron, Testlader und nexus-shot bleiben also wie sie sind. `NetLoader` macht es im Hintergrund und hält nur `Weak<Feed>`: Ist die Seite weg, startet nichts Neues.
- `load_target` bleibt synchron (wartet), neu `load_target_early` für das Fenster. Rahmen warten auf ihrem eigenen Thread.
- `finish_scripts` wird `run_arrived`, mehrmals aufrufbar: `defer`/Module vom Kopf der Liste, solange da oder fehlgeschlagen; jedes `async`, das da ist; dann `DOMContentLoaded`; wenn nichts mehr fehlt `load`.

### Schritte (Tests zuerst)
1. `#teil` vor den Skripten in `location` (erledigt in Nachtrag 90).
2. `DOMContentLoaded` und `load` trennen, `async` an Modulen beachten.
3. `Fetches` und eine gemeinsame Skriptliste, noch synchron.
4. `Feed` und `run_arrived`, mit von Hand gefülltem Testlader.
5. `NetLoader` im Hintergrund, `load_target_early`.
6. Fenster umstellen (mit langsamem lokalen Server prüfen: Tab zu, Tab gewechselt, neue Seite, Anker, Nutzer scrollt).
7. Eigene Plätze für Blockierendes und Wartendes im Vorausleser, `type=module` melden.
8. Ladeanzeige und Stopp: beschäftigt, solange `scripts_left()`.

### Messen
- Zuerst zählen, wie viele Skripte bei YouTube überhaupt `defer`/`async` sind; sind die meisten blockierend, gewinnt YouTube wenig.
- Erstes Bild mit frischem Wegwerf-Profil, alt und neu abwechselnd, mindestens 10 Läufe. YouTube darf nicht langsamer werden.

### Vorher in Edge klären
Reihenfolge bei langsamem `defer` A und schnellem B; ob `DOMContentLoaded` vor dem ersten Bild kommt, wenn nur `async` fehlt; fehlgeschlagene Dateien und Module; entfernte `defer`-Elemente; Stopp-Knopf und `window.stop()`; Anker, den ein spätes Skript erst anlegt; `<meta refresh>` ab wann gezählt; `location.href` vor `load`: neuer Eintrag oder Ersatz.
