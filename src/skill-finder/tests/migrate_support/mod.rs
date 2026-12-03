//! Shared fixtures for the migrate tests: a disposable profile, skills root and installation.
#![allow(dead_code)]

use skill_finder::migrate::{MigrateEnv, MigrateRequest};
use skill_finder::settings::{self, Resolved};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

/// Test environment: variables, profile, installation folder and a fixed run id.
pub struct TestEnv {
    pub vars: HashMap<String, String>,
    pub profile: PathBuf,
    pub install: PathBuf,
}

impl MigrateEnv for TestEnv {
    fn var(&self, name: &str) -> Option<String> {
        self.vars.get(name).cloned()
    }
    fn profile_dir(&self) -> Option<PathBuf> {
        Some(self.profile.clone())
    }
    fn installation_dir(&self) -> PathBuf {
        self.install.clone()
    }
    fn run_id(&self) -> String {
        "testrun".to_owned()
    }
}

/// A disposable world.
pub struct World {
    pub tmp: TempDir,
    pub profile: PathBuf,
    pub root: PathBuf,
    pub install: PathBuf,
    pub env: TestEnv,
}

impl World {
    /// A world with an empty root and an installation that holds the bootstrap skill.
    pub fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let base = PathBuf::from(skill_finder::migrate::paths::display(&base));
        let profile = base.join("profile");
        let root = base.join("skills-root");
        let install = base.join("install");
        for folder in [&profile, &root, &install] {
            fs::create_dir_all(folder).unwrap();
        }
        skill(&install.join("skills"), "skill-finder", "bootstrap v1", &[]);
        let env = TestEnv {
            vars: HashMap::new(),
            profile: profile.clone(),
            install: install.clone(),
        };
        Self {
            tmp,
            profile,
            root,
            install,
            env,
        }
    }

    /// Make the closing build fail at once, so tests never load a model.
    pub fn failing_build(&self) {
        fs::write(
            self.install.join("skill-finder.toml"),
            "[embedding]\nprovider = 'none-such'\n",
        )
        .unwrap();
    }

    /// Agent skill folder `<profile>/<home>/skills`, created.
    pub fn agent_skills(&self, home: &str) -> PathBuf {
        let folder = self.profile.join(home).join("skills");
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// Settings as the command line would load them.
    pub fn resolved(&self) -> Resolved {
        settings::load(&self.install.join("skill-finder.exe"), None, None, None).unwrap()
    }

    /// Settings with `SKILL_ROOT` set to the root.
    pub fn resolved_with_env_root(&self) -> Resolved {
        let root = self.root.to_string_lossy().into_owned();
        settings::load(
            &self.install.join("skill-finder.exe"),
            Some(&root),
            None,
            None,
        )
        .unwrap()
    }

    /// A real-run request with the root given.
    pub fn request(&self, agents: &[&str]) -> MigrateRequest {
        MigrateRequest {
            agents: agents.iter().map(|a| (*a).to_owned()).collect(),
            skills_root: Some(self.root.clone()),
            no_confirm: true,
            ..MigrateRequest::default()
        }
    }

    /// A dry-run request with the root given.
    pub fn dry(&self, agents: &[&str]) -> MigrateRequest {
        MigrateRequest {
            dry_run: true,
            ..self.request(agents)
        }
    }
}

/// Create `<parent>/<name>/SKILL.md` with valid frontmatter, plus extra files.
pub fn skill(parent: &Path, name: &str, body: &str, extra: &[(&str, &str)]) -> PathBuf {
    let dir = parent.join(name);
    fs::create_dir_all(&dir).unwrap();
    let text = format!("---\nname: {name}\ndescription: Use for {name} work\n---\n{body}\n");
    fs::write(dir.join("SKILL.md"), text).unwrap();
    for (path, content) in extra {
        let file = dir.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    }
    dir
}

/// Every file and folder below a path with sizes and content hashes, sorted.
pub fn snapshot(path: &Path) -> Vec<String> {
    let mut out = Vec::new();
    walk(path, path, &mut out);
    out.sort();
    out
}

fn walk(base: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let relative = path
            .strip_prefix(base)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        if path.is_dir() {
            out.push(format!("D {relative}"));
            walk(base, &path, out);
        } else {
            let bytes = fs::read(&path).unwrap_or_default();
            out.push(format!("F {relative} {} {:x}", bytes.len(), md5_of(&bytes)));
        }
    }
}

fn md5_of(bytes: &[u8]) -> u128 {
    // Cheap stable hash: no extra dependency is needed in the tests.
    let mut hash: u128 = 1469598103934665603;
    for byte in bytes {
        hash = (hash ^ u128::from(*byte)).wrapping_mul(1099511628211);
    }
    hash
}

/// Create a directory junction (Windows) or symlink; `false` when it is not permitted.
pub fn make_link(link: &Path, target: &Path) -> bool {
    #[cfg(windows)]
    {
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output();
        status.is_ok_and(|o| o.status.success())
    }
    #[cfg(not(windows))]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
}

/// Names of the direct child folders of a path, sorted.
pub fn children(path: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(path)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// A folder made unwritable for the current user. The guard restores it when dropped.
pub struct Unwritable {
    dir: PathBuf,
}

impl Drop for Unwritable {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            let _ = std::process::Command::new("icacls")
                .arg(&self.dir)
                .args(["/remove:d", "*S-1-1-0"])
                .output();
        }
        #[cfg(not(windows))]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o755));
        }
    }
}

/// Make `dir` refuse new files. Returns `None` when this platform or account cannot do it
/// (for example a Unix superuser), so the caller can skip the test with a printed reason.
pub fn make_unwritable(dir: &Path) -> Option<Unwritable> {
    #[cfg(windows)]
    {
        let status = std::process::Command::new("icacls")
            .arg(dir)
            .args(["/deny", "*S-1-1-0:(OI)(CI)(WD,AD)"])
            .output()
            .ok()?;
        if !status.status.success() {
            return None;
        }
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o555)).ok()?;
    }
    let guard = Unwritable {
        dir: dir.to_path_buf(),
    };
    let probe = dir.join("probe-writable.tmp");
    if fs::write(&probe, b"x").is_ok() {
        let _ = fs::remove_file(&probe);
        return None;
    }
    Some(guard)
}
