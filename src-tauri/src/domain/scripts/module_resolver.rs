//! Generic Rhai module resolution rooted at the current run's scripts dir.
//!
//! The shared `Engine` is built once at startup, before any scripts dir is
//! known. This resolver therefore reads `RunContext::scripts_dir` from the
//! thread-local at resolution time (i.e. inside the runner's `RunCtxGuard`)
//! and delegates to a `FileModuleResolver` for that directory. One delegate
//! is kept per scripts dir so its built-in module cache avoids recompiling
//! imported modules for every device / evaluation.
//!
//! This module is deliberately generic: it knows nothing about livesrv,
//! Tasks, credentials or OSS. It intentionally does NOT implement
//! `ModuleResolver::resolve_ast`: `Engine::compile` calls that hook eagerly,
//! before the runner installs a `RunContext`, so implementing it would
//! reach `with_run_ctx` outside a run and panic. Leaving it at the default
//! (`None`) keeps literal `import` statements unresolved until evaluation,
//! where `resolve_raw`'s default implementation calls `resolve` with the
//! current run context in place.

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use rhai::module_resolvers::FileModuleResolver;
use rhai::{Engine, ModuleResolver, Position, Shared};

use crate::domain::scripts::engine::with_run_ctx;

/// Upper bound for cached per-directory delegates. Entries in use elsewhere
/// (strong_count > 1) are never evicted, so an in-flight module resolution
/// keeps its delegate.
const MAX_DELEGATES: usize = 64;

/// Resolves every `import "…"` relative to the current Script's
/// `scripts_dir`, caching one `FileModuleResolver` per directory.
pub struct ScriptsDirResolver {
    delegates: Mutex<HashMap<String, Arc<FileModuleResolver>>>,
}

impl Default for ScriptsDirResolver {
    fn default() -> Self {
        Self::new()
    }
}

impl ScriptsDirResolver {
    /// Create an empty resolver cache. Installed once on the shared engine
    /// by `commands::script::build_rhai_engine`.
    pub fn new() -> Self {
        Self {
            delegates: Mutex::new(HashMap::new()),
        }
    }

    /// Return the cached delegate for `scripts_dir`, creating it on first
    /// use. The lock is held only for the map lookup / insert, never while
    /// compiling a module.
    fn delegate(&self, scripts_dir: &str) -> Arc<FileModuleResolver> {
        let mut delegates = self.delegates.lock();
        if delegates.len() > MAX_DELEGATES {
            delegates.retain(|_, arc| Arc::strong_count(arc) > 1);
        }
        delegates
            .entry(scripts_dir.to_owned())
            .or_insert_with(|| Arc::new(FileModuleResolver::new_with_path(scripts_dir)))
            .clone()
    }
}

impl ModuleResolver for ScriptsDirResolver {
    fn resolve(
        &self,
        engine: &Engine,
        source: Option<&str>,
        path: &str,
        pos: Position,
    ) -> Result<Shared<rhai::Module>, Box<rhai::EvalAltResult>> {
        let scripts_dir = with_run_ctx(|ctx| ctx.scripts_dir.clone());
        self.delegate(&scripts_dir)
            .as_ref()
            .resolve(engine, source, path, pos)
    }
}
