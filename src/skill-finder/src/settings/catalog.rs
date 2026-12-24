use super::*;
#[derive(Clone, Debug)]
/// A configured index with independently resolved locations.
pub struct Target {
    /// Exact selector.
    pub name: String,
    /// Optional human-readable description.
    pub description: Option<String>,
    /// Locations and settings for this target.
    pub resolved: Resolved,
    /// True for a registered definition.
    pub registered: bool,
    /// A direct unregistered database needs an explicit source when definitions disagree.
    pub ambiguous: bool,
}
#[derive(serde::Deserialize)]
pub(super) struct Definition {
    name: Option<String>,
    description: Option<String>,
    roots: Vec<String>,
    path: Option<String>,
}
fn basename(root: &Path) -> String {
    root.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
fn check_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.trim() != name || name.contains(',') {
        return Err(t!(msg::SETTINGS_NAME_INVALID, name = name));
    }
    Ok(())
}
pub(super) fn check_legacy(items: &[Definition], v: &toml::Value) -> Result<(), String> {
    if !items.is_empty() && (location_root(v)?.is_some() || location_index(v)?.is_some()) {
        return Err(t!(msg::SETTINGS_CATALOG_MIX));
    }
    Ok(())
}
pub(super) fn extract(
    file: &Path,
    v: &mut toml::Value,
    items: &mut Vec<Definition>,
) -> Result<(), String> {
    if !v.get("index").is_some_and(toml::Value::is_array) {
        return Ok(());
    }
    let raw = v.as_table_mut().unwrap().remove("index").unwrap();
    let entries: Vec<Definition> = raw.try_into().map_err(|e: toml::de::Error| e.to_string())?;
    if entries.is_empty() {
        return Err(t!(msg::SETTINGS_CATALOG_EMPTY));
    }
    let mut seen = std::collections::HashSet::new();
    for mut entry in entries {
        entry.resolve(file)?;
        if !seen.insert(entry.name.clone()) {
            return Err(t!(
                msg::SETTINGS_COLLISION,
                name = entry.name.as_deref().unwrap_or_default()
            ));
        }
        if let Some(old) = items.iter_mut().find(|d| d.name == entry.name) {
            *old = entry
        } else {
            items.push(entry)
        }
    }
    check_legacy(items, v)
}
impl Definition {
    fn resolve(&mut self, file: &Path) -> Result<(), String> {
        for r in &mut self.roots {
            *r = expand(r, "index.roots")?;
            validate_root_path(Path::new(r))?;
        }
        let root = Path::new(
            self.roots
                .first()
                .ok_or_else(|| t!(msg::SETTINGS_CATALOG_MISSING))?,
        );
        check_name(self.name.get_or_insert_with(|| basename(root)))?;
        if let Some(path) = &mut self.path {
            if path.trim().is_empty() {
                return Err(t!(msg::SETTINGS_CATALOG_PATH_EMPTY));
            }
            *path = resolve_from(&expand(path, "index.path")?, file.parent().unwrap())
                .to_string_lossy()
                .into_owned()
        }
        Ok(())
    }
    fn target(self, base: &Resolved) -> Target {
        let mut s = base.clone();
        let mut roots = self.roots.into_iter().map(PathBuf::from);
        s.root = roots.next().unwrap();
        s.extra_roots = roots.collect();
        s.index_path = self
            .path
            .map(PathBuf::from)
            .unwrap_or_else(|| default_index_in(&s.root));
        s.explicit_index = true;
        s.inferred_root = false;
        Target {
            name: self.name.unwrap(),
            description: self.description,
            resolved: s,
            registered: true,
            ambiguous: false,
        }
    }
}
fn physical(p: &Path) -> PathBuf {
    crate::migrate::paths::key(p)
}
fn environment(raw: &str) -> Result<Vec<Definition>, String> {
    let mut seen = std::collections::HashSet::new();
    let mut defs = Vec::new();
    for path in split_roots(raw, "SKILL_ROOT")? {
        if seen.insert(physical(&path)) {
            let name = basename(&path);
            check_name(&name)?;
            defs.push(Definition {
                name: Some(name),
                description: None,
                roots: vec![path.to_string_lossy().into_owned()],
                path: None,
            })
        }
    }
    Ok(defs)
}
#[allow(clippy::too_many_arguments)] // Mirrors the resolver's location tiers and log origins.
#[allow(clippy::cognitive_complexity)] // Validate the complete tier before applying direct selection.
pub(super) fn targets(
    mut named: Vec<Definition>,
    automatic: Vec<Definition>,
    location: Option<&Location>,
    env: Option<&str>,
    direct: Option<PathBuf>,
    base: Resolved,
    explicit: Option<&(PathBuf, toml::Value)>,
    dir: &Path,
) -> Result<Vec<Target>, String> {
    let infer = named.is_empty() && !has_nonempty_root(location) && !has_index(location);
    if infer {
        named = match env {
            Some(raw) => environment(raw)?,
            None => automatic,
        };
    }
    let mut targets = Vec::new();
    let mut names = std::collections::HashSet::new();
    let mut files = std::collections::HashSet::new();
    let mut paths = std::collections::HashSet::new();
    for d in named {
        let mut t = d.target(&base);
        let s = &mut t.resolved;
        s.explicit_index = !(infer && env.is_some() && direct.is_none());
        if !names.insert(t.name.clone())
            || !paths.insert(physical(&s.index_path))
            || file_id(&s.index_path).is_some_and(|id| !files.insert(id))
        {
            return Err(t!(msg::SETTINGS_COLLISION, name = t.name.as_str()));
        }
        s.log = log_file(&s.values, explicit, dir, &s.index_path)?;
        targets.push(t);
    }
    if let Some(path) = direct {
        return select_direct(targets, base, &path);
    }
    if targets.is_empty() {
        targets.push(legacy(base))
    }
    Ok(targets)
}
fn select_direct(
    mut targets: Vec<Target>,
    mut base: Resolved,
    path: &Path,
) -> Result<Vec<Target>, String> {
    if !targets.is_empty() {
        let ambiguous = targets.len() > 1;
        if let Some(pos) = targets
            .iter()
            .position(|t| physical(&t.resolved.index_path) == physical(path))
        {
            return Ok(vec![targets.remove(pos)]);
        }
        if ambiguous {
            let mut fallback = legacy(base);
            fallback.ambiguous = true;
            return Ok(vec![fallback]);
        }
        let only = targets.remove(0).resolved;
        base.root = only.root;
        base.extra_roots = only.extra_roots;
        base.inferred_root = false;
    }
    if targets.is_empty() {
        targets.push(legacy(base))
    }
    Ok(targets)
}
fn legacy(resolved: Resolved) -> Target {
    Target {
        name: basename(&resolved.root),
        description: None,
        resolved,
        registered: false,
        ambiguous: false,
    }
}

// Canonical paths alone cannot identify hard links to an existing database.
#[cfg(unix)]
fn file_id(p: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let m = p.metadata().ok()?;
    Some((m.dev(), m.ino()))
}
#[cfg(windows)]
fn file_id(p: &Path) -> Option<(u64, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let file = std::fs::File::open(p).ok()?;
    let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    // SAFETY: the file remains alive during the synchronous call. The output is
    // initialized by Windows only on success.
    let id = unsafe {
        if GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) == 0 {
            return None;
        }
        info.assume_init()
    };
    Some((
        u64::from(id.dwVolumeSerialNumber),
        (u64::from(id.nFileIndexHigh) << 32) | u64::from(id.nFileIndexLow),
    ))
}
