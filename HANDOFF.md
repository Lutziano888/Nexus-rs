
## M16.3 – ES-Module + M17-Rest
- `<script type=module>` läuft jetzt (nach den klassischen Skripten, in Dokumentreihenfolge, vor DOMContentLoaded). `script.rs::collect_modules` holt den Modulgraphen vorab (grober Scan `nexus_js::import_specifiers` nach `from "x"`/`import "x"`/`import("x")`), Importmap (`imports`, `scopes`) über `nexus_js::ImportMap`. `crates/nexus-js/src/modules.rs`: Boa-`ModuleLoader` aus den vorgeholten Quellen, `import.meta.url`, JSON-Module. Tests `nexus-engine/tests/modules.rs`.
- Offen: dynamische `import()` mit nicht-literalem Pfad scheitert (nicht vorgeholt); keine Top-level-await-Garantie über Modulgrenzen hinaus; `NEXUS_JS_CONSOLE=1` zeigt Modul-Ladebericht.
- M17-Rest: ein Relayout pro Frame nach Skripten (`script_dirty`/`flush_script` in `apps/nexus`), Bild-Budgets 48/16 MB, Layer-Cap 16 MP, `NEXUS_MEM=1` zeigt Bitmaps/Knoten/Boxen/Items im Fenstertitel.
