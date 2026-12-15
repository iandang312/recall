//! The core's settings: where its data lives, which port it listens on, how long it idles.

use std::env::{self, VarError};
use std::io;
use std::path::PathBuf;
use std::time::Duration;

/// `0` lets the OS pick a free port, so the core never collides with another program.
/// Adapters and the console find the actual port in `core.json`.
const DEFAULT_PORT: u16 = 0;
const DEFAULT_EXIT_GRACE_SECS: u64 = 60;

/// The core's settings, built once at startup.
pub struct Config {
    /// Recall's data folder: `core.json`, `core.lock`, later the archive.
    pub data_dir: PathBuf,
    /// The port to listen on; `0` lets the OS pick one.
    pub port: u16,
    /// How long the core waits with no sessions before exiting; `None` = never.
    pub exit_grace: Option<Duration>,
}

impl Config {
    /// Reads `PORT` (default 0: the OS picks a free port) and `EXIT_GRACE_SECS`
    /// (default 60; 0 = never),
    /// with the data folder from [`default_data_dir`].
    pub fn from_env() -> io::Result<Config> {
        Ok(Config {
            data_dir: default_data_dir()?,
            port: parse_port(env_var("PORT")?.as_deref())?,
            exit_grace: parse_exit_grace(env_var("EXIT_GRACE_SECS")?.as_deref())?,
        })
    }
}

/// `dirs::data_local_dir()/recall`: `%LOCALAPPDATA%\recall` on Windows,
/// `~/.local/share/recall` on Linux, `~/Library/Application Support/recall` on macOS.
pub fn default_data_dir() -> io::Result<PathBuf> {
    let base = dirs::data_local_dir().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "this platform has no per-user data folder",
        )
    })?;
    Ok(base.join("recall"))
}

/// Reads one environment variable. `Ok(None)` means it is not set; a value that
/// is not valid Unicode is an error rather than being silently ignored.
fn env_var(name: &str) -> io::Result<Option<String>> {
    match env::var(name) {
        Ok(value) => Ok(Some(value)),
        Err(VarError::NotPresent) => Ok(None),
        Err(VarError::NotUnicode(_)) => Err(invalid_input(format!("{name} is not valid Unicode"))),
    }
}

/// Turns the raw `PORT` value into a port; `None` (unset) gives the default.
/// Kept separate from `from_env` so tests don't have to touch the environment.
///
/// Surrounding whitespace is forgiven, but an empty value (`PORT=`) is an error on
/// purpose, so a typo isn't silently replaced by the default.
fn parse_port(raw: Option<&str>) -> io::Result<u16> {
    let Some(raw) = raw else {
        return Ok(DEFAULT_PORT);
    };
    raw.trim().parse().map_err(|_| {
        invalid_input(format!(
            "PORT must be a number from 0 to 65535, got {raw:?}"
        ))
    })
}

/// Turns the raw `EXIT_GRACE_SECS` value into a grace period; `None` (unset)
/// gives the default and `0` means "never exit when idle".
fn parse_exit_grace(raw: Option<&str>) -> io::Result<Option<Duration>> {
    let secs: u64 = match raw {
        None => DEFAULT_EXIT_GRACE_SECS,
        Some(raw) => raw.trim().parse().map_err(|_| {
            invalid_input(format!(
                "EXIT_GRACE_SECS must be a whole number of seconds, got {raw:?}"
            ))
        })?,
    };
    Ok((secs > 0).then(|| Duration::from_secs(secs)))
}

fn invalid_input(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_defaults_to_os_picked_when_unset() {
        assert_eq!(parse_port(None).unwrap(), 0);
    }

    #[test]
    fn port_accepts_a_valid_number_including_zero() {
        assert_eq!(parse_port(Some("9123")).unwrap(), 9123);
        assert_eq!(parse_port(Some("0")).unwrap(), 0);
    }

    #[test]
    fn values_may_have_whitespace_around_them() {
        assert_eq!(parse_port(Some(" 9123 ")).unwrap(), 9123);
        assert_eq!(
            parse_exit_grace(Some(" 30 ")).unwrap(),
            Some(Duration::from_secs(30))
        );
    }

    #[test]
    fn port_rejects_garbage_and_out_of_range() {
        for bad in ["abc", "", "-1", "65536", "80.5"] {
            let err = parse_port(Some(bad)).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "input {bad:?}");
            assert!(err.to_string().contains("PORT"), "input {bad:?}");
        }
    }

    #[test]
    fn exit_grace_defaults_to_60_seconds_when_unset() {
        assert_eq!(
            parse_exit_grace(None).unwrap(),
            Some(Duration::from_secs(60))
        );
    }

    #[test]
    fn exit_grace_accepts_a_valid_number_of_seconds() {
        assert_eq!(
            parse_exit_grace(Some("5")).unwrap(),
            Some(Duration::from_secs(5))
        );
    }

    #[test]
    fn exit_grace_zero_means_never_exit() {
        assert_eq!(parse_exit_grace(Some("0")).unwrap(), None);
    }

    #[test]
    fn exit_grace_rejects_garbage_and_negatives() {
        for bad in ["soon", "", "-5", "1.5"] {
            let err = parse_exit_grace(Some(bad)).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "input {bad:?}");
            assert!(err.to_string().contains("EXIT_GRACE_SECS"), "input {bad:?}");
        }
    }

    #[test]
    fn default_data_dir_ends_in_recall() {
        let dir = default_data_dir().unwrap();
        assert_eq!(dir.file_name().unwrap(), "recall");
        if let Some(base) = dirs::data_local_dir() {
            assert_eq!(dir.parent().unwrap(), base);
        }
    }
}
