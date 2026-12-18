# Auftrag für die Cloud-Sitzung: Nexus-VM schneller machen (18.12.2026)

The user is asleep: work through this without waiting for answers. Write the report and `HANDOFF.md` entries in short, plain German.

**First: get the right code.** The GitHub default branch `main` is over 140 commits behind. Use branch `main-m5rm6p-wmbmvh-ym60l2`. Then read `HANDOFF.md`: the top section "Zuerst lesen", then Nachtrag 23, 24, 27, 35, 36, 49, 50, 53 and 54.

**Goal:** pages (mainly YouTube) load faster and use resources better with the user's own engine Nexus-VM (`crates/nexus-vm`, `NEXUS_ENGINE=vm`). No V8. Cranelift is approved.

**Task, one at a time, each in its own commit(s), in this order:**
1. **Code cache on disk:** serialize compiled bytecode (`FuncProto` in `compile.rs`, interned `StrId`s must be remapped), keyed by a hash of the script text plus a format version, next to the existing disk cache (`NEXUS_CACHE_DIR` / app data `cache`). Cap its total size, survive corrupt or stale files. Print hit/miss counts and time saved with `NEXUS_JS_CONSOLE=1`. YouTube serves different bundle URLs per load without cookies; whether they are stable for a logged-in user is unknown, and only the user can check that in their window. Write the exact PowerShell commands for that check into `HANDOFF.md`.
2. **Lazy function compilation:** compile a function body on first call (closures and scope resolution must stay correct, early syntax errors still surface). It must work together with the cache.
3. **Generational GC** in `vm.rs` (plain mark and sweep today): mostly collect young objects, with a write barrier. Keep the root rules (Nachtrag 27). Measure time and peak memory.
4. **Shapes (hidden classes) and inline caches** for property access (today `Object { props: Vec<Prop>, index: Option<HashMap> }`). Nachtrag 35/36: earlier fast paths gave nothing, so measure.
5. **Cranelift JIT** (crates from crates.io): a baseline tier for hot functions that falls back to the interpreter for anything unsupported, exceptions and GC included. Behind `NEXUS_JIT=1` until proven; the interpreter stays. It must build on `x86_64-pc-windows-msvc` as well as Linux.

**Rules.** For each step: tests first where behaviour can be tested; `cargo test --release -p nexus-vm -p nexus-js -p nexus-engine -p nexus` green (one known Linux failure: `existing_relative_path_on_the_command_line_opens_the_file`); an environment switch to turn the feature off, so before and after can be measured alternately, median of several runs. Measure the kernels in `crates/nexus-vm/examples/bench.rs` and a page load; `js_ms` of `nexus-shot` is only the time budget. If a step gains nothing or is not stable, keep it off by default and say so with the numbers. Correct matters more than fast. Changes must work in the window app `apps/nexus` as well as in `nexus-shot` (the window runs under Xvfb, Nachtrag 33). Nexus-VM has no spread, destructuring or rest parameters, so bundled `.js` files must not use them.

**Do not:** use V8, rebuild or bypass Google's BotGuard or stream protection, set any cookie consent, or sign in anywhere.

**Done means:** all five steps built (or a step clearly reported as not working, with the reason), pushed to `main-m5rm6p-wmbmvh-ym60l2` after every finished step. If you can only push to another branch, write its exact name into the top section of `HANDOFF.md` and into your final message. Add a `HANDOFF.md` Nachtrag: what was built, measured numbers (say they are from Linux), what is untested on Windows; add new recurring mistakes to the top section. End with a short German message saying what the user should run in the morning.
