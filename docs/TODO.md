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
2. `claude/smooth-video` und `claude/faster-styles` prüfen, fertig machen und einzeln in den Arbeitszweig führen, nach jedem testen. Stand der beiden: Abschnitt „Unfertige Zweige“.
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
Folgt.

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
