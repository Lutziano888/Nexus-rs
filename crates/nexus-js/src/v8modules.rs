//! ES modules on V8. The page's module graph is fetched up front (see `modules.rs`); `import` finds its modules there,
//! and what `import()` asks for is fetched then, with all it imports, beside the script thread (`__moduleGraph` in
//! webstd.js).

use std::collections::{HashMap, HashSet};

use nexus_v8::v8;
use url::Url;

use super::{string, throw, V, V8Realm};
use crate::modules::{fetch_text, ImportMap, ModuleSet};
use crate::vmhost::VmRealm;

/// The modules of a realm.
#[derive(Default)]
pub(super) struct Modules {
    sources: HashMap<String, String>,
    /// The modules that are here with everything they import (or cannot be had): these can run.
    whole: HashSet<String>,
    map: ImportMap,
    base: Option<Url>,
    /// Every module is compiled once: by its address.
    compiled: HashMap<String, v8::Global<v8::Module>>,
    /// The address of a module, by its identity hash (several may share one).
    addresses: HashMap<i32, Vec<(v8::Global<v8::Module>, String)>>,
    /// Module scripts without an address that the page inserted so far.
    inline: u32,
}

/// The module at `key`. `None`: an exception is pending (it cannot be found, or does not parse).
fn compile<'s>(scope: &mut v8::PinScope<'s, '_>, key: &str, json: bool) -> Option<v8::Local<'s, v8::Module>> {
    if let Some(m) = V.with(|v| v.borrow().modules.compiled.get(key).cloned()) {
        return Some(v8::Local::new(scope, &m));
    }
    let known = V.with(|v| v.borrow().modules.sources.get(key).cloned());
    let known = known.or_else(|| (key.starts_with("http") && !V.with(|v| v.borrow().modules.whole.contains(key))).then(|| fetch_text(key)).flatten());
    // `data:` and `blob:` addresses are the business of webstd.js.
    let known = known.or_else(|| {
        let key = string(scope, key);
        let text = V8Realm::call(scope, "__localText", &[key]).filter(|t| t.is_string())?;
        Some(text.to_rust_string_lossy(scope))
    });
    let Some(text) = known else {
        throw(scope, "TypeError", &format!("Failed to fetch dynamically imported module: {key}"));
        return None;
    };
    let text = if json { format!("export default JSON.parse({});", serde_json::Value::String(text)) } else { text };
    let (code, name) = (v8::String::new(scope, &text)?, v8::String::new(scope, key)?);
    let origin = v8::ScriptOrigin::new(scope, name.into(), 0, 0, false, 0, None, false, false, true, None);
    let mut source = v8::script_compiler::Source::new(code, Some(&origin));
    let module = v8::script_compiler::compile_module(scope, &mut source)?;
    let held = v8::Global::new(scope, module);
    V.with(|v| {
        let m = &mut v.borrow_mut().modules;
        m.compiled.insert(key.to_string(), held.clone());
        m.addresses.entry(module.get_identity_hash().get()).or_default().push((held, key.to_string()));
    });
    Some(module)
}

fn address_of(scope: &mut v8::PinScope, module: v8::Local<v8::Module>) -> Option<String> {
    let same = V.with(|v| v.borrow().modules.addresses.get(&module.get_identity_hash().get()).cloned())?;
    same.into_iter().find(|(m, _)| v8::Local::new(scope, m) == module).map(|(_, address)| address)
}

/// The address `spec` names when `referrer` imports it.
fn resolved(spec: &str, referrer: Option<&str>) -> Option<Url> {
    V.with(|v| {
        let m = &v.borrow().modules;
        let from = referrer.and_then(|r| Url::parse(r).ok()).or_else(|| m.base.clone());
        m.map.resolve(spec, from.as_ref())
    })
}

/// The module `spec` names when `referrer` imports it. `None`: an exception is pending.
fn imported<'s>(scope: &mut v8::PinScope<'s, '_>, spec: &str, referrer: Option<&str>, json: bool) -> Option<v8::Local<'s, v8::Module>> {
    let Some(url) = resolved(spec, referrer) else {
        throw(scope, "TypeError", &format!("Failed to resolve module specifier \"{spec}\""));
        return None;
    };
    let json = json || url.path().ends_with(".json");
    compile(scope, url.as_str(), json)
}

/// Whether the import attributes (`with { type: "json" }`) ask for JSON.
fn wants_json(scope: &mut v8::PinScope, attributes: v8::Local<v8::FixedArray>) -> bool {
    (0..attributes.length()).any(|i| {
        let value = attributes.get(scope, i).and_then(|d| v8::Local::<v8::Value>::try_from(d).ok());
        value.is_some_and(|v| v.is_string() && v.to_rust_string_lossy(scope) == "json")
    })
}

/// V8 asks for a module that `referrer` imports.
fn resolve_import<'s>(
    context: v8::Local<'s, v8::Context>,
    spec: v8::Local<'s, v8::String>,
    attributes: v8::Local<'s, v8::FixedArray>,
    referrer: v8::Local<'s, v8::Module>,
) -> Option<v8::Local<'s, v8::Module>> {
    v8::callback_scope!(unsafe scope, context);
    let _active = super::frames::follow(scope);
    let (spec, from) = (spec.to_rust_string_lossy(scope), address_of(scope, referrer));
    let json = wants_json(scope, attributes);
    imported(scope, &spec, from.as_deref(), json)
}

/// Runs `module` and what it imports; a promise for the end of it. `None`: an exception is pending.
fn run<'s>(scope: &mut v8::PinScope<'s, '_>, module: v8::Local<'s, v8::Module>) -> Option<v8::Local<'s, v8::Value>> {
    if module.get_status() == v8::ModuleStatus::Uninstantiated {
        module.instantiate_module(scope, resolve_import)?;
    }
    if module.get_status() == v8::ModuleStatus::Evaluating {
        // It imports itself while it runs: there is nothing to wait for.
        return Some(v8::undefined(scope).into());
    }
    let _stay = super::frames::stay();
    module.evaluate(scope)
}

/// `import(spec)`: a promise for the module's namespace.
fn import_dynamically<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    _options: v8::Local<'s, v8::Data>,
    referrer: v8::Local<'s, v8::Value>,
    spec: v8::Local<'s, v8::String>,
    attributes: v8::Local<'s, v8::FixedArray>,
) -> Option<v8::Local<'s, v8::Promise>> {
    // The jobs of all realms share a queue: another one may be active.
    let _active = super::frames::follow(scope);
    let resolver = v8::PromiseResolver::new(scope)?;
    let promise = resolver.get_promise(scope);
    let spec = spec.to_rust_string_lossy(scope);
    let from = referrer.is_string().then(|| referrer.to_rust_string_lossy(scope));
    let json = wants_json(scope, attributes);
    v8::tc_scope!(let tc, scope);
    let done = (|| {
        if let Some(url) = resolved(&spec, from.as_deref()).filter(|u| is_missing(u.as_str())) {
            // First it is fetched, with all it needs; then this comes again and finds it.
            let (url, json) = (string(tc, url.as_str()), v8::Boolean::new(tc, json).into());
            return V8Realm::call(tc, "__moduleGraph", &[url, json]);
        }
        let module = imported(tc, &spec, from.as_deref(), json)?;
        let ran = run(tc, module)?;
        // The namespace, once the module has run.
        let code = v8::String::new(tc, "(function (ran, space) { return Promise.resolve(ran).then(function () { return space; }); })")?;
        let then = v8::Script::compile(tc, code, None)?.run(tc)?;
        let then = v8::Local::<v8::Function>::try_from(then).ok()?;
        let space = module.get_module_namespace();
        let this = v8::undefined(tc).into();
        let _stay = super::frames::stay();
        then.call(tc, this, &[ran, space])
    })();
    match done {
        Some(v) => resolver.resolve(tc, v),
        None => {
            let e = tc.exception().unwrap_or_else(|| v8::undefined(tc).into());
            tc.reset();
            resolver.reject(tc, e)
        }
    };
    Some(promise)
}

/// Whether something is still to be fetched before the module at `key` can run.
fn is_missing(key: &str) -> bool {
    key.starts_with("http")
        && crate::modules::fetches_modules()
        && V.with(|v| {
            let m = &v.borrow().modules;
            !m.whole.contains(key) && !m.compiled.contains_key(key)
        })
}

/// `__moduleNeeds(address, text)`: the addresses of the modules it imports that are not here yet, or null when the
/// module itself is not. A `text` is that of the module, just fetched.
pub(super) fn module_needs(scope: &mut v8::PinScope, a: super::Args, mut rv: super::Ret) {
    let key = super::arg_str(scope, &a, 0);
    if a.get(1).is_string() {
        let text = super::arg_str(scope, &a, 1);
        V.with(|v| v.borrow_mut().modules.sources.insert(key.clone(), text));
    }
    if !is_missing(&key) {
        rv.set(v8::Array::new(scope, 0).into());
        return;
    }
    let Some(text) = V.with(|v| v.borrow().modules.sources.get(&key).cloned()) else { return rv.set(v8::null(scope).into()) };
    let specs = if Url::parse(&key).is_ok_and(|u| u.path().ends_with(".json")) { Vec::new() } else { crate::modules::static_imports(&text) };
    let needs: Vec<_> = specs.iter().filter_map(|s| resolved(s, Some(&key))).filter(|u| is_missing(u.as_str())).map(|u| string(scope, u.as_str())).collect();
    rv.set(v8::Array::new_with_elements(scope, &needs).into());
}

/// `__modulesWhole(addresses)`: these are here with all they import, or cannot be had.
pub(super) fn modules_whole(scope: &mut v8::PinScope, a: super::Args, _rv: super::Ret) {
    let Ok(list) = v8::Local::<v8::Array>::try_from(a.get(0)) else { return };
    for i in 0..list.length() {
        if let Some(key) = list.get_index(scope, i) {
            let key = key.to_rust_string_lossy(scope);
            V.with(|v| v.borrow_mut().modules.whole.insert(key));
        }
    }
}

/// Fills `import.meta` in.
unsafe extern "C" fn import_meta(context: v8::Local<v8::Context>, module: v8::Local<v8::Module>, meta: v8::Local<v8::Object>) {
    v8::callback_scope!(unsafe scope, context);
    let _active = super::frames::follow(scope);
    let Some(address) = address_of(scope, module) else { return };
    let address = string(scope, &address);
    if let Some(k) = v8::String::new(scope, "url") {
        meta.create_data_property(scope, k.into(), address);
    }
    if let Some(k) = v8::String::new(scope, "resolve")
        && let Some(f) = v8::Function::builder(resolve_address).data(address).build(scope)
    {
        meta.create_data_property(scope, k.into(), f.into());
    }
}

/// `import.meta.resolve(spec)`.
fn resolve_address(scope: &mut v8::PinScope, a: super::Args, mut rv: super::Ret) {
    let _active = super::frames::follow(scope);
    let (spec, from) = (super::arg_str(scope, &a, 0), a.data().to_rust_string_lossy(scope));
    match V.with(|v| v.borrow().modules.map.resolve(&spec, Url::parse(&from).ok().as_ref())) {
        Some(url) => rv.set(string(scope, url.as_str())),
        None => throw(scope, "TypeError", &format!("Failed to resolve module specifier \"{spec}\"")),
    }
}

/// `__addModule(text)`: the address under which `import()` finds a module script without one of its own.
pub(super) fn add_module(scope: &mut v8::PinScope, a: super::Args, mut rv: super::Ret) {
    let text = super::arg_str(scope, &a, 0);
    let key = V.with(|v| {
        let m = &mut v.borrow_mut().modules;
        m.inline += 1;
        let mut key = m.base.clone().or_else(|| Url::parse("https://nexus.invalid/").ok())?;
        key.set_fragment(Some(&format!("inserted-module-{}", m.inline)));
        m.sources.insert(key.to_string(), text);
        Some(key.to_string())
    });
    rv.set(string(scope, &key.unwrap_or_default()));
}

/// What the isolate calls for `import()` and `import.meta`.
pub(super) fn install(isolate: &mut v8::OwnedIsolate) {
    isolate.set_host_import_module_dynamically_callback(import_dynamically);
    isolate.set_host_initialize_import_meta_object_callback(import_meta);
}

impl V8Realm {
    /// What `import` resolves against, before any script runs.
    pub(crate) fn set_modules(&mut self, set: &mut ModuleSet, base: Option<Url>) {
        let _active = super::activate(self.id);
        V.with(|v| {
            let m = &mut v.borrow_mut().modules;
            m.sources = std::mem::take(&mut set.sources);
            m.whole = m.sources.keys().cloned().collect();
            m.map = ImportMap::parse(set.import_map.as_deref().unwrap_or(""), base.clone());
            m.base = base;
        });
    }

    pub(crate) fn add_modules(&mut self, sources: HashMap<String, String>, missing: Vec<String>) {
        let _active = super::activate(self.id);
        V.with(|v| {
            let m = &mut v.borrow_mut().modules;
            m.whole.extend(sources.keys().cloned().chain(missing));
            m.sources.extend(sources);
        });
    }

    /// Runs the module script `key`; the error text when it does not load, parse or run.
    pub(crate) fn run_module(&mut self, d: &mut nexus_dom::Document, key: &str) -> Result<(), String> {
        self.set_current_script(d, None);
        let _lend = VmRealm::enter(d);
        let result = self.scoped(|scope| {
            v8::tc_scope!(let tc, scope);
            let ran = compile(tc, key, false).and_then(|m| run(tc, m));
            let Some(ran) = ran else {
                return Err(tc.exception().map_or_else(|| "module error".into(), |e| e.to_rust_string_lossy(tc)));
            };
            {
                let _stay = super::frames::stay();
                tc.perform_microtask_checkpoint();
            }
            let Ok(ran) = v8::Local::<v8::Promise>::try_from(ran) else { return Ok(()) };
            if ran.state() != v8::PromiseState::Rejected {
                return Ok(());
            }
            ran.mark_as_handled();
            Err(ran.result(tc).to_rust_string_lossy(tc))
        });
        super::dirty();
        self.refresh_due();
        result
    }
}
