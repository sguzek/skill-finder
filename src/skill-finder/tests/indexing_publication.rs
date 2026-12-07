use skill_finder::indexing::publication::{IndexLock, model_lock};
use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use tempfile::tempdir;

#[test]
fn model_lock_is_the_lock_file_of_the_models_folder() {
    // Shared model acquisition is locked in the models folder, which the call creates.
    let dir = tempdir().unwrap();
    let models = dir.path().join("shared").join("models");
    let _lock = model_lock(&models).unwrap();
    assert!(models.join(".lock").exists());
}

#[test]
fn index_lock_backs_off_while_another_handle_holds_it() {
    // A separately opened OS handle is enough to block another index writer.
    let dir = tempdir().unwrap();
    let data = dir.path();
    let path = data.join(".lock");
    let holder = File::create_new(&path).unwrap();
    holder.try_lock().unwrap();

    let started = Instant::now();
    let error = IndexLock::try_acquire(data).unwrap_err();
    assert_eq!(
        error.to_string(),
        format!(
            "Another skill-finder build is already running on this index (lock file {}). Nothing was changed. Wait for it to finish, then run again.",
            path.display()
        )
    );
    assert!(started.elapsed() < Duration::from_secs(5));
    drop(holder);
    assert!(IndexLock::try_acquire(data).is_ok());
}

#[cfg(windows)]
#[test]
fn windows_lock_cannot_be_deleted_while_active_and_can_be_reused() {
    // A released lock file stays available for the next owner's OS lock.
    let dir = tempdir().unwrap();
    let data = dir.path();
    let path = data.join(".lock");
    let first = IndexLock::try_acquire(data).unwrap();
    assert!(fs::remove_file(&path).is_err());
    assert!(IndexLock::try_acquire(data).is_err());
    drop(first);
    assert!(path.exists());

    let second = IndexLock::try_acquire(data).unwrap();
    drop(second);
    assert!(path.exists());
}

#[test]
fn model_lock_backs_off_while_another_handle_holds_it() {
    // The model-cache lock path has its own diagnostic and is reusable after release.
    let dir = tempdir().unwrap();
    let cache = dir.path().join("models");
    fs::create_dir(&cache).unwrap();
    let path = cache.join(".lock");
    let holder = File::create_new(&path).unwrap();
    holder.try_lock().unwrap();

    let started = Instant::now();
    assert_eq!(
        model_lock(&cache).unwrap_err().to_string(),
        format!(
            "Another skill-finder build is downloading the model (lock file {}). Nothing was changed. Wait for it to finish, then run again.",
            path.display()
        )
    );
    assert!(started.elapsed() < Duration::from_secs(5));
    drop(holder);
    assert!(model_lock(&cache).is_ok());
}

#[test]
fn a_killed_process_leaves_an_unlocked_file() {
    // The process uses an OS lock and is killed after the readiness handshake.
    const LOCK_PATH: &str = "SKILL_FINDER_PUBLICATION_TEST_LOCK";
    const READY: &str = "Publication lock test child is ready.";
    if let Some(path) = std::env::var_os(LOCK_PATH) {
        let file = File::create_new(path).unwrap();
        file.try_lock().unwrap();
        println!("{READY}");
        io::copy(&mut io::stdin().lock(), &mut io::sink()).unwrap();
        return;
    }

    let dir = tempdir().unwrap();
    let path = dir.path().join(".lock");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "a_killed_process_leaves_an_unlocked_file",
            "--nocapture",
        ])
        .env(LOCK_PATH, &path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());
    let ready = stdout.lines().any(|line| line.unwrap().contains(READY));
    if ready {
        child.kill().unwrap();
    }
    let status = child.wait().unwrap();
    assert!(ready && !status.success());
    assert!(path.is_file());
    assert!(IndexLock::try_acquire(dir.path()).is_ok());
}
