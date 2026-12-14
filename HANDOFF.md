
## M16.3 – ES-Module + M17-Rest
- `<script type=module>` läuft jetzt (nach den klassischen Skripten, in Dokumentreihenfolge, vor DOMContentLoaded). `script.rs::collect_modules` holt den Modulgraphen vorab (grober Scan `nexus_js::import_specifiers` nach `from "x"`/`import "x"`/`import("x")`), Importmap (`imports`, `scopes`) über `nexus_js::ImportMap`. `crates/nexus-js/src/modules.rs`: Boa-`ModuleLoader` aus den vorgeholten Quellen, `import.meta.url`, JSON-Module. Tests `nexus-engine/tests/modules.rs`.
- Offen: dynamische `import()` mit nicht-literalem Pfad scheitert (nicht vorgeholt); keine Top-level-await-Garantie über Modulgrenzen hinaus; `NEXUS_JS_CONSOLE=1` zeigt Modul-Ladebericht.
- M17-Rest: ein Relayout pro Frame nach Skripten (`script_dirty`/`flush_script` in `apps/nexus`), Bild-Budgets 48/16 MB, Layer-Cap 16 MP, `NEXUS_MEM=1` zeigt Bitmaps/Knoten/Boxen/Items im Fenstertitel.

## localStorage (persistent)
- `localStorage` wird pro Origin (http/https) als JSON in `%APPDATA%\Nexus\storage\<origin>.json` gespeichert (`nexus_js::set_storage_dir`, in `apps/nexus` gesetzt; nexus-shot/Tests ohne Verzeichnis = nur Speicher). Laden bei `set_location`, Schreiben bei `take_dirty()` und `Drop` (nur wenn geändert). Quota 2,5 MB/500 Keys → `QuotaExceededError`. `sessionStorage` nur Speicher. Test `nexus-js/tests/storage.rs`. Noch offen: Cookies (`document.cookie` leer), `storage`-Event.

## Cookies + Web-APIs (web.js)
- **Cookies:** `nexus-net::Client` hat jetzt einen eigenen `cookie_store`-Jar (ureq-Cookies aus), folgt Redirects selbst (`Client::call`), damit `Set-Cookie` auf jedem Hop gespeichert wird. `script_cookies(url)` (ohne HttpOnly) / `set_script_cookie` / `load_cookies` / `save_cookies` (nur persistente). `nexus_js::set_cookie_hooks` verbindet `document.cookie` mit dem Jar (App: `browser_client()`, Datei `%APPDATA%\Nexus\cookies.json`, gespeichert nach jedem Seitenladen und beim Schließen). Ohne Hooks (Tests/nexus-shot): Cookies nur im Realm. Offen: SameSite, Partitionierung, Cookie-Löschen-UI.
- **`crates/nexus-js/src/web.js`** (nach observers.js): Event-Klassen (Pointer/Wheel/Drag/Touch/Input/Message/Error/…), DOMRect, `crypto.subtle` (digest SHA-1/256/384/512, HMAC sign/verify; kein AES/RSA), ReadableStream/WritableStream/TransformStream (einfach), trustedTypes, scheduler, Canvas-2D-Stand-in (no-op, nichts wird gezeichnet; `getContext('webgl')` → null), media-Stand-in (`play()` lehnt ab, kein MediaSource), `<dialog>`, Popover, `requestSubmit`, `createNodeIterator`. Tests `nexus-js/tests/web.rs`, `cookie_hooks.rs`.
- `<template>.content` und `CSSStyleSheet`/`adoptedStyleSheets` (compat.js), Diagnose `NEXUS_DUMP_HTML=<dir>`.

## Tabs (M18 Anfang)
- Tab-Leiste unter der Adressleiste (BAR_HEIGHT = 40 Zeile + 30 Leiste, ungestylt – Styling später durch User).
- `App.tabs/active`; Session des aktiven Tabs liegt in `self.session`. Hintergrund-Tabs: `Session::suspend(scroll)` verwirft Seite + JS, `Session::resume()` lädt den History-Eintrag neu (Scroll wird wiederhergestellt).
- Bedienung: Klick = wechseln, × = schließen, + = neu, Mittelklick = schließen; Strg+T / Strg+W / Strg+Tab / Strg+Umschalt+Tab / Strg+1…9. Letzten Tab schließen → leerer Tab.
- Titel = `<title>` der Seite, sonst Host.

## GitHub-Dateiliste (Stand 2026-12-14)
- Behoben: Dateinamen erschienen als "…" (`nexus-layout/src/inline.rs::ellipsize_line`): 1/64-px-Rundung galt als Überlauf, und der Rahmen eines `<a>` brach das Kürzen vor dem Text ab.
- `nexus-shot --settle <s>` führt Timer und fetch/XHR der Skripte aus und lädt Module zur Laufzeit nach (wie das Fenster).
- Offen: Commit-Meldung/-Datum bleiben Skeletons. GitHub ruft `fetch`/XHR gar nicht auf; React Router meldet "No `HydrateFallback` element provided…", die Hydrierung wird offenbar nie fertig. Ausgeschlossen: Lazy-Chunks (laden), IndexedDB-Platzhalter (ohne ihn gleich). Nächster Schritt: herausfinden, auf welches Promise der Route-Loader (`treeCommitInfo`, Chunk `code-view`) wartet.

## YouTube (Stand 2026-12-14)
- Behoben: fehlende Globals (`CharacterData`, `NodeFilter`, weitere Interface-Stubs), `instanceof` bei Unterklassen und Prototypen, `document.implementation.createHTMLDocument`, die Kette Knoten/`window` → `EventTarget.prototype` (eigene `EventTarget`-Unterklassen führen ihre Listener in JS), Skripte bis 16 MB (`Kind::Script` in nexus-net, `MAX_SCRIPT` in nexus-js; vorher 4 MB).
- Stand: Kopfzeile, Suchfeld und Menü erscheinen, der Feed ist noch Skeleton. YouTube liefert zwei Bundle-Varianten (ein `kevlar_base` von ~11 MB oder `base` + `late,app`), Ergebnisse schwanken deshalb. `js_ms` mit `kevlar_base` ~24 s.
- Offen: `youtubei/v1/player` und `log_event` antworten 400; `connectedCallback Error: c[object Object]`; `TypeError: cannot convert 'null' or 'undefined' to object` bei 1257:186.
- Zuerst prüfen (400): `fetch` in `net.js` liest nur `init.body`; ein POST als `Request`-Objekt geht ohne Body raus. Body-Länge in die `net:`-Zeile loggen.
- Messen: `NEXUS_JS_CONSOLE=1 nexus-shot <url> --settle 20 --png x.png`. Boa nennt oft nur die äußere Position; dann das Skript lokal in eine Testseite laden und Marker (`window.__L=<zeile>`) setzen.

## Stand Cloud-Sitzung (2026-12-14, Linux)
- Cloud-Netz: `youtube.com` erreichbar (nach Freigabe), `github.com/rust-lang/rust` weiterhin 403 (Proxy-Scope). `nexus-net` vertraut jetzt `NEXUS_CA_BUNDLE`/`SSL_CERT_FILE` (Proxy-CA); ohne das kein TLS hinter dem Proxy.
- YouTube, Ursachen behoben: `fetch(Request)` verlor den Body; `<a>.pathname/hostname/...` fehlten (TypeError in `sWI`); `classList`/`Headers`/`FormData`/`document.fonts` nicht iterierbar (`c`[object Object]`); `document.title = x` warf.
- **Wichtigste Erkenntnis: YouTube ist nur LANGSAM, nicht kaputt.** Der Lifecycle (`transition initialized -> rendering`) braucht >30 s JS-Zeit; mit `--settle 60` verschwinden die Skeletons, die Kopfzeile (Hamburger, Suchfeld mit Icon) wird gerendert und die Icon-SVGs werden geladen. `--settle 10..20` reicht nicht. Der Feed war nach 60 s noch leer.
- Offene Fehler nach 60 s: `RuntimeLimitError: reached the maximum stack size`, `unhandled rejection: TypeError: not a callable function`; `youtubei/v1/att/log` und `log_event` antworten weiter 400 (Body prüfen, evtl. fehlende Header/Cookies/`SAPISIDHASH`).
- Diagnose-Idee: Debug-Hook (nicht eingecheckt, Patch lag lokal): Skripttext per Env-Variable ersetzen (`old<TAB>new` je Zeile) in `Scripting::run` und `dom2.rs::run_script`, dann `console.log("PROBE ...")` in minifizierte YouTube-Funktionen setzen. Damit wurde der Lifecycle (`Z1.prototype.transition`, `init`, Scheduler `yt.scheduler.instance`) verfolgt. Minifizierte Namen wechseln zwischen Ladevorgängen (`am=`-Parameter), Muster daher je Lauf prüfen.
- Nächste Schritte: (1) Geschwindigkeit: wo gehen die >30 s hin (Boa, Style-Snapshots `js.set_styles` pro Loop, `restyle_quiet`/`layout` je Iteration in `settle`)? (2) Stack-Limit-Fehler lokalisieren. (3) 400er der Log-Endpunkte.
