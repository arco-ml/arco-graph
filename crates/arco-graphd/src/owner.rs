//! Who holds a vault. A process that opens a vault writes a small note next to Fjall's lock
//! file; a second process that finds the vault locked reads it to say who is holding it.
//! The note is only read while the lock is held, so a note left by a process that ended is
//! never reported: the next process to open the vault overwrites it.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

const FILE: &str = "arco-graphd-owner.json";

#[derive(Serialize, Deserialize)]
struct Owner {
    pid: u32,
    version: String,
    /// Long-running service (stdio, HTTP) rather than a one-shot CLI command.
    service: bool,
    since: String,
}

/// Best effort: the vault is already open, a note that cannot be written only loses detail.
pub fn record(vault: &Path, service: bool) {
    let owner = Owner {
        pid: std::process::id(),
        version: env!("CARGO_PKG_VERSION").into(),
        service,
        since: utc_now(),
    };
    if let Ok(text) = serde_json::to_string(&owner) {
        let _ = std::fs::write(vault.join(FILE), text);
    }
}

pub fn locked_message(vault: &Path) -> String {
    let owner = std::fs::read_to_string(vault.join(FILE))
        .ok()
        .and_then(|text| serde_json::from_str::<Owner>(&text).ok());
    match owner {
        // R-015: two vault names on one folder, opened by this same process.
        Some(owner) if owner.pid == std::process::id() => {
            "vault is already open in this process under another name".into()
        }
        Some(owner) => format!(
            "vault is in use by another process: arco-graphd {} pid {} ({}) since {}",
            owner.version,
            owner.pid,
            if owner.service {
                "service"
            } else {
                "command line"
            },
            owner.since
        ),
        None => "vault is in use by another process".into(),
    }
}

/// The current time as `YYYY-MM-DDTHH:MM:SSZ`.
fn utc_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    /// R-015: a vault this process already holds, under another name, is not "another process".
    #[test]
    fn a_vault_held_by_this_process_says_so() {
        let dir = tempfile::tempdir().unwrap();
        super::record(dir.path(), false);
        assert_eq!(
            super::locked_message(dir.path()),
            "vault is already open in this process under another name"
        );
        let other = format!(
            r#"{{"pid":{},"version":"0.11.0","service":true,"since":"2026-12-13T15:00:00Z"}}"#,
            std::process::id().wrapping_add(1)
        );
        std::fs::write(dir.path().join(super::FILE), other).unwrap();
        assert!(
            super::locked_message(dir.path())
                .starts_with("vault is in use by another process: arco-graphd 0.11.0 pid"),
        );
    }
}
