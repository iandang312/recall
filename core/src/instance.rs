//! One core per machine: the lock file that elects it and the `core.json` it advertises.

use std::fmt;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const LOCK_FILE: &str = "core.lock";
const CORE_INFO_FILE: &str = "core.json";
/// `core.json` is written here first, then renamed, so readers never see half a file.
const CORE_INFO_TEMP_FILE: &str = "core.json.tmp";

/// What a running core publishes so adapters can find and authenticate to it.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct CoreInfo {
    pub port: u16,
    pub pid: u32,
    pub version: String,
    pub protocol: u32,
    pub token: String,
    /// Unix seconds.
    pub started_at: u64,
}

/// Written by hand instead of derived so the token can never end up in a log or
/// a panic message by accident.
impl fmt::Debug for CoreInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CoreInfo")
            .field("port", &self.port)
            .field("pid", &self.pid)
            .field("version", &self.version)
            .field("protocol", &self.protocol)
            .field("token", &"<redacted>")
            .field("started_at", &self.started_at)
            .finish()
    }
}

/// Proof that this process is the one running core: it holds the lock on `core.lock`.
#[derive(Debug)]
pub struct Instance {
    data_dir: PathBuf,
    /// Held for the life of the core; dropping the `File` releases the lock.
    _lock: File,
}

/// The outcome of trying to become the running core.
#[derive(Debug)]
pub enum Acquire {
    Acquired(Instance),
    /// Another core holds the lock; its `core.json`, if readable.
    AlreadyRunning(Option<CoreInfo>),
}

impl Instance {
    /// Creates the data folder if needed and tries to lock `core.lock` without waiting.
    ///
    /// Only the OS lock on `core.lock` matters, never its contents. Whoever wins it is
    /// the only one allowed to advertise, so a `core.json` already there was left by a
    /// crashed core and is removed before it can point adapters at a dead port. When
    /// another core holds the lock, its `core.json` is returned if readable; a missing
    /// or unreadable one isn't worth failing over, since it's only used to name the port.
    pub fn acquire(data_dir: &Path) -> io::Result<Acquire> {
        fs::create_dir_all(data_dir)?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(data_dir.join(LOCK_FILE))?;
        match lock.try_lock() {
            Ok(()) => {
                remove_if_present(&data_dir.join(CORE_INFO_FILE))?;
                Ok(Acquire::Acquired(Instance {
                    data_dir: data_dir.to_path_buf(),
                    _lock: lock,
                }))
            }
            Err(TryLockError::WouldBlock) => Ok(Acquire::AlreadyRunning(
                read_core_info(data_dir).ok().flatten(),
            )),
            Err(TryLockError::Error(err)) => Err(err),
        }
    }

    /// Writes `core.json` atomically: a temp file in the same folder, renamed over the old one.
    ///
    /// On failure the temp file is removed, since it holds the token; the original error
    /// is the one returned. On Windows, another program holding `core.json` open
    /// (antivirus, or a reader without delete sharing) can make the rename fail, which
    /// stops startup with a visible error. That's accepted, so there is no retry loop.
    pub fn publish(&self, info: &CoreInfo) -> io::Result<()> {
        let json = serde_json::to_vec_pretty(info)?;
        let temp_path = self.data_dir.join(CORE_INFO_TEMP_FILE);
        let result = write_private_file(&temp_path, &json)
            .and_then(|()| fs::rename(&temp_path, self.data_dir.join(CORE_INFO_FILE)));
        if result.is_err() {
            let _ = fs::remove_file(&temp_path);
        }
        result
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }
}

impl Drop for Instance {
    /// Removes `core.json` so nobody finds a core that is gone, and any temp
    /// file left by an interrupted `publish`.
    ///
    /// Errors are ignored: `drop` can't return one, and a file that can't be removed
    /// (e.g. held open on Windows) is cleaned up by the next core when it takes the lock.
    fn drop(&mut self) {
        let _ = fs::remove_file(self.data_dir.join(CORE_INFO_FILE));
        let _ = fs::remove_file(self.data_dir.join(CORE_INFO_TEMP_FILE));
    }
}

/// Writes `bytes` to a new or emptied file that, on Unix, is born readable only
/// by its owner (`core.json` holds the token, so there must be no window where
/// others can read it). Not synced to disk: every core rewrites the file and
/// deletes it on exit, so durability isn't needed; the rename in `publish`
/// is what makes it appear all at once.
fn write_private_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(bytes)
}

/// Removes a file, treating "already gone" as success.
fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

/// Reads `core.json`; `Ok(None)` if there is none.
pub fn read_core_info(data_dir: &Path) -> io::Result<Option<CoreInfo>> {
    let bytes = match fs::read(data_dir.join(CORE_INFO_FILE)) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };
    let info = serde_json::from_slice(&bytes)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    Ok(Some(info))
}

/// A fresh token: 32 random bytes as 64 lowercase hex characters.
///
/// Panics only if the OS has no source of randomness. A token that can't be made
/// securely must never be replaced by a weak one, so stopping is correct.
pub fn new_token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("the OS random number generator is unavailable");
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn sample_info() -> CoreInfo {
        CoreInfo {
            port: 8000,
            pid: 4242,
            version: "0.1.0".to_string(),
            protocol: 1,
            token: "ab".repeat(32),
            started_at: 1_765_700_000,
        }
    }

    /// Acquires the lock, failing the test if someone else already holds it.
    fn expect_acquired(outcome: io::Result<Acquire>) -> Instance {
        match outcome.unwrap() {
            Acquire::Acquired(instance) => instance,
            other => panic!("expected to acquire the lock, got {other:?}"),
        }
    }

    #[test]
    fn acquire_creates_the_data_dir() {
        let root = tempdir().unwrap();
        let data_dir = root.path().join("nested").join("recall");

        let instance = expect_acquired(Instance::acquire(&data_dir));

        assert!(data_dir.join("core.lock").is_file());
        assert_eq!(instance.data_dir(), data_dir);
    }

    #[test]
    fn second_acquire_reports_already_running() {
        let dir = tempdir().unwrap();
        let _first = expect_acquired(Instance::acquire(dir.path()));

        let second = Instance::acquire(dir.path()).unwrap();

        assert!(
            matches!(second, Acquire::AlreadyRunning(None)),
            "{second:?}"
        );
    }

    #[test]
    fn already_running_carries_the_published_core_info() {
        let dir = tempdir().unwrap();
        let first = expect_acquired(Instance::acquire(dir.path()));
        first.publish(&sample_info()).unwrap();

        let second = Instance::acquire(dir.path()).unwrap();

        assert!(
            matches!(&second, Acquire::AlreadyRunning(Some(info)) if *info == sample_info()),
            "{second:?}"
        );
    }

    #[test]
    fn already_running_tolerates_an_unreadable_core_json() {
        let dir = tempdir().unwrap();
        let _first = expect_acquired(Instance::acquire(dir.path()));
        fs::write(dir.path().join("core.json"), "not json").unwrap();

        let second = Instance::acquire(dir.path()).unwrap();

        assert!(
            matches!(second, Acquire::AlreadyRunning(None)),
            "{second:?}"
        );
    }

    #[test]
    fn publish_then_read_core_info_round_trips() {
        let dir = tempdir().unwrap();
        let instance = expect_acquired(Instance::acquire(dir.path()));

        instance.publish(&sample_info()).unwrap();

        assert_eq!(read_core_info(dir.path()).unwrap(), Some(sample_info()));
    }

    #[test]
    fn publish_leaves_no_temp_file_behind() {
        let dir = tempdir().unwrap();
        let instance = expect_acquired(Instance::acquire(dir.path()));

        instance.publish(&sample_info()).unwrap();

        assert!(!dir.path().join("core.json.tmp").exists());
    }

    #[test]
    fn published_core_json_has_the_documented_fields() {
        let dir = tempdir().unwrap();
        let instance = expect_acquired(Instance::acquire(dir.path()));
        instance.publish(&sample_info()).unwrap();

        let text = fs::read_to_string(dir.path().join("core.json")).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();

        assert_eq!(value["port"], 8000);
        assert_eq!(value["pid"], 4242);
        assert_eq!(value["version"], "0.1.0");
        assert_eq!(value["protocol"], 1);
        assert_eq!(value["token"], "ab".repeat(32));
        assert_eq!(value["started_at"], 1_765_700_000_u64);
    }

    #[cfg(unix)]
    #[test]
    fn published_core_json_is_private_to_the_owner() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempdir().unwrap();
        let instance = expect_acquired(Instance::acquire(dir.path()));
        instance.publish(&sample_info()).unwrap();

        let mode = fs::metadata(dir.path().join("core.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn read_core_info_is_none_when_the_file_is_missing() {
        let dir = tempdir().unwrap();

        assert_eq!(read_core_info(dir.path()).unwrap(), None);
    }

    #[test]
    fn read_core_info_reports_invalid_data_for_a_corrupt_file() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("core.json"), "{ not json").unwrap();

        let err = read_core_info(dir.path()).unwrap_err();

        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn dropping_the_instance_removes_core_json_and_frees_the_lock() {
        let dir = tempdir().unwrap();
        let instance = expect_acquired(Instance::acquire(dir.path()));
        instance.publish(&sample_info()).unwrap();
        assert!(dir.path().join("core.json").exists());

        drop(instance);

        assert!(!dir.path().join("core.json").exists());
        let _second = expect_acquired(Instance::acquire(dir.path()));
    }

    #[test]
    fn dropping_without_publishing_is_fine() {
        let dir = tempdir().unwrap();
        let instance = expect_acquired(Instance::acquire(dir.path()));

        drop(instance);

        assert!(!dir.path().join("core.json").exists());
    }

    #[test]
    fn acquire_removes_a_stale_core_json_before_anything_is_published() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("core.json"), "stale garbage").unwrap();

        let _instance = expect_acquired(Instance::acquire(dir.path()));

        assert!(!dir.path().join("core.json").exists());
    }

    #[test]
    fn publish_replaces_an_existing_core_json() {
        let dir = tempdir().unwrap();
        let instance = expect_acquired(Instance::acquire(dir.path()));
        let mut first = sample_info();
        first.port = 1234;
        instance.publish(&first).unwrap();

        instance.publish(&sample_info()).unwrap();

        assert_eq!(read_core_info(dir.path()).unwrap(), Some(sample_info()));
    }

    /// A folder named `core.json` makes the final rename fail.
    #[test]
    fn a_failed_publish_removes_the_temp_file() {
        let dir = tempdir().unwrap();
        let instance = expect_acquired(Instance::acquire(dir.path()));
        fs::create_dir(dir.path().join("core.json")).unwrap();

        assert!(instance.publish(&sample_info()).is_err());

        assert!(!dir.path().join("core.json.tmp").exists());
    }

    #[test]
    fn dropping_removes_a_leftover_temp_file() {
        let dir = tempdir().unwrap();
        let instance = expect_acquired(Instance::acquire(dir.path()));
        fs::write(dir.path().join("core.json.tmp"), "half written").unwrap();

        drop(instance);

        assert!(!dir.path().join("core.json.tmp").exists());
    }

    #[test]
    fn debug_output_never_contains_the_token() {
        let info = sample_info();

        let printed = format!("{info:?}");

        assert!(!printed.contains(&info.token), "{printed}");
        assert!(printed.contains("<redacted>"));
        assert!(printed.contains("4242"));
    }

    #[test]
    fn new_token_is_64_lowercase_hex_chars() {
        let token = new_token();

        assert_eq!(token.len(), 64);
        assert!(
            token
                .chars()
                .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
        );
    }

    #[test]
    fn new_tokens_differ() {
        assert_ne!(new_token(), new_token());
    }
}
