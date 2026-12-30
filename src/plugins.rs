//! Lifecycle management for trusted, statically linked host services.
//!
//! No plugin discovery, code loading or IPC is performed. The host owns the
//! registry and serializes its use. Start callbacks should acquire resources
//! using RAII and return a lease. Keep a callback's partial acquisitions local
//! until it succeeds. Do not re-enter this registry from a hook.

use std::{
    collections::{BTreeMap, BTreeSet},
    error, fmt,
};

pub type Failure = Box<dyn error::Error + Send + Sync + 'static>;
type Start<C> = dyn Fn(&C) -> Result<Lease, Failure> + Send + 'static;

/// Owned resource released on rollback, explicit stop or registry drop.
/// Cleanup should be infallible and must not panic. Report errors that
/// require a user's decision in a separate host operation before shutdown.
#[must_use = "dropping a lease releases the service"]
pub struct Lease(Option<Box<dyn FnOnce() + Send + 'static>>);

impl Lease {
    pub fn new(stop: impl FnOnce() + Send + 'static) -> Self {
        Self(Some(Box::new(stop)))
    }

    /// Keep a native handle or guard alive until the service is stopped.
    pub fn hold<T: Send + 'static>(resource: T) -> Self {
        Self::new(move || drop(resource))
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(stop) = self.0.take() {
            stop();
        }
    }
}

pub struct Plugin<C: ?Sized> {
    name: &'static str,
    dependencies: &'static [&'static str],
    lazy: bool,
    start: Box<Start<C>>,
}

impl<C: ?Sized> Plugin<C> {
    pub fn new(
        name: &'static str,
        start: impl Fn(&C) -> Result<Lease, Failure> + Send + 'static,
    ) -> Self {
        Self {
            name,
            dependencies: &[],
            lazy: false,
            start: Box::new(start),
        }
    }

    pub fn requires(mut self, dependencies: &'static [&'static str]) -> Self {
        self.dependencies = dependencies;
        self
    }

    /// Exclude from initial startup unless required by another service.
    pub fn lazy(mut self) -> Self {
        self.lazy = true;
        self
    }
}

#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    InvalidName(&'static str),
    Duplicate(&'static str),
    Unknown(String),
    Missing {
        plugin: &'static str,
        dependency: &'static str,
    },
    Cycle(Vec<&'static str>),
    InUse {
        plugin: &'static str,
        dependent: &'static str,
    },
    Start {
        plugin: &'static str,
        source: Failure,
    },
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidName(_) => "plugin.name",
            Self::Duplicate(_) => "plugin.duplicate",
            Self::Unknown(_) => "plugin.unknown",
            Self::Missing { .. } => "plugin.missing",
            Self::Cycle(_) => "plugin.cycle",
            Self::InUse { .. } => "plugin.in-use",
            Self::Start { .. } => "plugin.start",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName(name) => write!(f, "invalid plugin name {name:?}"),
            Self::Duplicate(name) => write!(f, "duplicate plugin {name}"),
            Self::Unknown(name) => write!(f, "unknown plugin {name}"),
            Self::Missing { plugin, dependency } => {
                write!(f, "{plugin} requires missing plugin {dependency}")
            }
            Self::Cycle(path) => write!(f, "plugin cycle {}", path.join(" -> ")),
            Self::InUse { plugin, dependent } => write!(f, "{plugin} is required by {dependent}"),
            Self::Start { plugin, source } => write!(f, "could not start {plugin}: {source}"),
        }
    }
}

impl error::Error for Error {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::Start { source, .. } => Some(source.as_ref()),
            _ => None,
        }
    }
}

#[derive(Default)]
struct Active(Vec<(&'static str, Lease)>);

impl Active {
    fn clear(&mut self) {
        while let Some((_, lease)) = self.0.pop() {
            drop(lease);
        }
    }
}

impl Drop for Active {
    fn drop(&mut self) {
        self.clear();
    }
}

/// A deterministic, non-global service graph. The context is borrowed only
/// during activation, so the registry need not retain an owning AppHandle.
pub struct Registry<C: ?Sized> {
    active: Active,
    plugins: BTreeMap<&'static str, Plugin<C>>,
    order: Vec<&'static str>,
    validated: bool,
}

impl<C: ?Sized> Default for Registry<C> {
    fn default() -> Self {
        Self {
            active: Active::default(),
            plugins: BTreeMap::new(),
            order: vec![],
            validated: false,
        }
    }
}

impl<C: ?Sized> Registry<C> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, plugin: Plugin<C>) -> Result<(), Error> {
        for name in std::iter::once(plugin.name).chain(plugin.dependencies.iter().copied()) {
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            {
                return Err(Error::InvalidName(name));
            }
        }
        if self.plugins.contains_key(plugin.name) {
            return Err(Error::Duplicate(plugin.name));
        }
        self.order.push(plugin.name);
        self.plugins.insert(plugin.name, plugin);
        self.validated = false;
        Ok(())
    }

    fn visit(
        &self,
        name: &'static str,
        stack: &mut Vec<&'static str>,
        visited: &mut BTreeSet<&'static str>,
        result: &mut Vec<&'static str>,
    ) -> Result<(), Error> {
        if visited.contains(name) {
            return Ok(());
        }
        if let Some(index) = stack.iter().position(|item| *item == name) {
            let mut path = stack[index..].to_vec();
            path.push(name);
            return Err(Error::Cycle(path));
        }
        stack.push(name);
        for &dependency in self.plugins[name].dependencies {
            if !self.plugins.contains_key(dependency) {
                return Err(Error::Missing {
                    plugin: name,
                    dependency,
                });
            }
            self.visit(dependency, stack, visited, result)?;
        }
        stack.pop();
        visited.insert(name);
        result.push(name);
        Ok(())
    }

    fn plan(
        &self,
        roots: impl IntoIterator<Item = &'static str>,
    ) -> Result<Vec<&'static str>, Error> {
        let (mut stack, mut visited, mut result) = (vec![], BTreeSet::new(), vec![]);
        for root in roots {
            self.visit(root, &mut stack, &mut visited, &mut result)?;
        }
        Ok(result)
    }

    /// Check even lazy modules before running any hooks.
    pub fn validate(&mut self) -> Result<(), Error> {
        if !self.validated {
            self.plan(self.order.iter().copied())?;
            self.validated = true;
        }
        Ok(())
    }

    pub fn running(&self) -> impl DoubleEndedIterator<Item = &'static str> + '_ {
        self.active.0.iter().map(|(name, _)| *name)
    }

    pub fn is_active(&self, name: &str) -> bool {
        self.running().any(|item| item == name)
    }

    fn start_plan(&mut self, context: &C, plan: Vec<&'static str>) -> Result<(), Error> {
        // Keep old leases separate until the entire batch has succeeded.
        // On failure, Active drops pending leases in reverse activation order.
        let mut pending = Active::default();
        for name in plan {
            if self.is_active(name) {
                continue;
            }
            let lease = (self.plugins[name].start)(context).map_err(|source| Error::Start {
                plugin: name,
                source,
            })?;
            pending.0.push((name, lease));
        }
        self.active.0.append(&mut pending.0);
        Ok(())
    }

    /// Activate eager plugins and their transitive dependencies in registration
    /// order. Already-running plugins remain active on any subsequent failure.
    pub fn start(&mut self, context: &C) -> Result<(), Error> {
        self.validate()?;
        let plan = self.plan(
            self.order
                .iter()
                .copied()
                .filter(|name| !self.plugins[name].lazy),
        )?;
        self.start_plan(context, plan)
    }

    /// Also works before `start`. Returns false when the requested plugin was active.
    pub fn activate(&mut self, name: &str, context: &C) -> Result<bool, Error> {
        self.validate()?;
        if self.is_active(name) {
            return Ok(false);
        }
        let root = self
            .plugins
            .get(name)
            .ok_or_else(|| Error::Unknown(name.into()))?
            .name;
        self.start_plan(context, self.plan([root])?)?;
        Ok(true)
    }

    /// Does not implicitly stop other services. Returns false for an inactive plugin.
    pub fn stop(&mut self, name: &str) -> Result<bool, Error> {
        let plugin = self
            .plugins
            .get(name)
            .ok_or_else(|| Error::Unknown(name.into()))?
            .name;
        if let Some(dependent) = self
            .running()
            .find(|key| self.plugins[key].dependencies.contains(&plugin))
        {
            return Err(Error::InUse { plugin, dependent });
        }
        let Some(index) = self.running().position(|item| item == plugin) else {
            return Ok(false);
        };
        drop(self.active.0.remove(index));
        Ok(true)
    }

    /// Release active leases in reverse order. Registrations can be reused.
    pub fn shutdown(&mut self) {
        self.active.clear();
    }
}

#[cfg(test)]
mod tests;
