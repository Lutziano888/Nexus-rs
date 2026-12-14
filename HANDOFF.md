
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
