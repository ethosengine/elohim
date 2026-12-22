//! Row 35 A-min: what a restart after a landing writes down, and the one switch it reads.
//!
//! `restarts.jsonl` sits beside `supervise.json` in the device ark's data root: device-private,
//! Ephemeral (C), append-only, one row per landing that moved a channel a declared process runs
//! while ark ran here. Only `epr device status` reads it (through [`Row`], which ignores a
//! field it does not know). Ark's own death witnesses stay ark's.
//!
//! AG: every way a carried unit ends writes one final row naming the unit, with one exception:
//! a `device supervise` unit whose arguments do not parse has no data root to write to, and a
//! landing unit whose checkout git cannot name has none either. Both end with their error on
//! the unit's journal.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, io::Write, path::Path};

/// The record the switch lives in, read at the device checkout's HEAD.
pub(crate) const POLICY: &str = "genesis/agentic/pool-policy.json";
const RECEIPT: &str = "restarts.jsonl";

/// AG 2: the carried unit this process runs as, named on every row it writes.
static UNIT: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// This process is the carried unit `name` (`epr-device-restart-<pid>-<tick>`): every row it
/// writes from here on names it.
pub(crate) fn as_unit(name: &str) {
    let _ = UNIT.set(name.to_owned());
}

/// `device_restart.on_landing` at `checkout`'s HEAD, read with this device's declared checkout
/// trust as `put` reads `declared_targets`: `true` restarts (the default; also when the record,
/// the switch or its value cannot be read), `false` is `off`.
pub(crate) fn restart_on_landing(checkout: &Path) -> bool {
    let Ok(output) = crate::git::command(checkout)
        .args(["show", &format!("HEAD:{POLICY}")])
        .output()
    else {
        return true;
    };
    let record = output
        .status
        .success()
        .then(|| serde_json::from_slice::<Value>(&output.stdout).ok())
        .flatten();
    match record
        .as_ref()
        .and_then(|r| r["device_restart"]["on_landing"].as_str())
    {
        Some("off") => false,
        None | Some("restart") => true,
        Some(other) => {
            let _ = writeln!(
                std::io::stderr(),
                "device ark: {POLICY} device_restart.on_landing is {other:?}, neither \"restart\" \
                 nor \"off\"; restarting (the default)"
            );
            true
        }
    }
}

/// One landing as `restarts.jsonl` records it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Row {
    pub(crate) at: String,
    pub(crate) trigger: String,
    pub(crate) session: Option<String>,
    pub(crate) from: Option<String>,
    pub(crate) to: Option<String>,
    /// `ready`, `fell-back` (a new ark did not come up, the one before it runs), `not-ready`,
    /// `failed`, `skipped`, `refused` (before anything stopped) or `carried` (handed to a user unit, `reason` naming it).
    pub(crate) outcome: String,
    /// Why a restart was skipped or did not come up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) reason: Option<String>,
    /// Seconds from the restart to readiness, or to the end of the wait.
    #[serde(default)]
    pub(crate) seconds: u64,
    /// AG 2: the carried unit that wrote this row (absent from any other writer). The asker's own
    /// `carried` row names its unit in `reason`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) unit: Option<String>,
}

impl Row {
    pub(crate) fn new(trigger: &str, from: Option<String>, to: Option<String>) -> Row {
        Row {
            at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            trigger: trigger.to_owned(),
            session: elohim_device_runtime::session::resolve().session,
            from,
            to,
            outcome: String::new(),
            reason: None,
            seconds: 0,
            unit: UNIT.get().cloned(),
        }
    }

    /// Append this row with `outcome`; a receipt that cannot be written is said, never fatal.
    pub(crate) fn record(
        mut self,
        data_root: &Path,
        outcome: &str,
        reason: Option<String>,
        seconds: u64,
    ) {
        self.outcome = outcome.to_owned();
        self.reason = reason;
        self.seconds = seconds;
        if let Err(error) = append(data_root, &self) {
            let _ = writeln!(
                std::io::stderr(),
                "device ark: the restart receipt was not written: {error}"
            );
        }
    }
}

/// AN: every open of a restart-path file (`restarts.jsonl`, `restart-after.log`): it never
/// blocks (`O_NONBLOCK`, so a FIFO planted there with no peer cannot hold the open), never
/// follows a symlink at the last component (`O_NOFOLLOW`), and yields only a regular file. A
/// directory component that is a symlink is not refused here (the recorded class).
pub(crate) fn open_regular(path: &Path, options: &mut fs::OpenOptions) -> Result<fs::File, String> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = options
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let kind = file
        .metadata()
        .map_err(|e| format!("{}: {e}", path.display()))?
        .file_type();
    if !kind.is_file() {
        return Err(format!("{} is not a regular file", path.display()));
    }
    Ok(file)
}

/// The receipt's text: `Ok("")` when there is none yet, an error when it is there and cannot be
/// read as a regular file (AN).
fn read_receipt(data_root: &Path) -> Result<String, String> {
    let path = data_root.join(RECEIPT);
    let mut file = match open_regular(&path, fs::OpenOptions::new().read(true)) {
        Ok(file) => file,
        Err(_) if !path.exists() && path.symlink_metadata().is_err() => return Ok(String::new()),
        Err(error) => return Err(error),
    };
    let mut text = String::new();
    std::io::Read::read_to_string(&mut file, &mut text)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(text)
}

fn append(data_root: &Path, row: &Row) -> Result<(), String> {
    // restarts.jsonl is device-private state, a receipt per restart read by `epr device status`,
    // with no level judged against a limit and no cursor or closure rule of its own
    // (limit-model-reuse-rs ruled intentional by the coordinator, 2026-11-20); the journal
    // hearing a restart is its own item under row 35.
    let path = data_root.join(RECEIPT);
    let mut line = serde_json::to_vec(row).map_err(|e| e.to_string())?;
    line.push(b'\n');
    // AN: an append that cannot be made (a FIFO, a symlink, anything but a regular file) is
    // dropped, as `record` already drops a write error.
    open_regular(&path, fs::OpenOptions::new().create(true).append(true))?
        .write_all(&line)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// AI 1: whether an asker handed this restart over: a `carried` row whose reason names `unit`
/// (`epr-device-restart-<pid>-<tick>.service`). AK 3: spent once: only when the unit wrote no row
/// of its own after it (a unit always ends with one), so a replayed or stale `carried` row, the
/// same pid and tick after a reboot say, hands nothing over. A child can write the receipt, so
/// this is a hand-over between the device's own processes, not authentication. AN: a receipt
/// that is there and cannot be read as a regular file hands nothing over, and says why (`Err`).
pub(crate) fn handed_over(data_root: &Path, unit: &str) -> Result<bool, String> {
    let own = unit.strip_suffix(".service").unwrap_or(unit);
    read_receipt(data_root).map(|text| {
        text.lines()
            .filter_map(|line| serde_json::from_str::<Row>(line).ok())
            .fold(false, |handed, row| {
                if row.unit.as_deref() == Some(own) {
                    false
                } else if row.outcome == "carried" && row.reason.as_deref() == Some(unit) {
                    true
                } else {
                    handed
                }
            })
    })
}

/// How many rows this data root's receipt holds (0 when it has none). A reader for tests: a
/// unit asks whether it wrote by its name ([`unit_wrote`]), never by counting.
#[cfg(test)]
pub(crate) fn count(data_root: &Path) -> usize {
    read_receipt(data_root).map_or(0, |text| text.lines().count())
}

/// AG 3: whether the carried unit `unit` wrote a row of its own. Asked by name, never by
/// counting rows: its asker's `carried` row, and any other writer's, can land at any time.
pub(crate) fn unit_wrote(data_root: &Path, unit: &str) -> bool {
    read_receipt(data_root).is_ok_and(|text| {
        text.lines()
            .filter_map(|line| serde_json::from_str::<Row>(line).ok())
            .any(|row| row.unit.as_deref() == Some(unit))
    })
}

/// The newest restart row this data root holds.
pub(crate) fn newest(data_root: &Path) -> Option<Row> {
    read_receipt(data_root)
        .ok()?
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str(line).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_row_is_the_last_readable_line() {
        let dir = tempfile::tempdir().unwrap();
        assert!(newest(dir.path()).is_none());
        Row::new("follow", Some("x".into()), Some("y".into())).record(dir.path(), "ready", None, 3);
        Row::new("land", None, Some("z".into())).record(
            dir.path(),
            "skipped",
            Some("off".into()),
            0,
        );
        fs::OpenOptions::new()
            .append(true)
            .open(dir.path().join(RECEIPT))
            .unwrap()
            .write_all(b"{torn\n")
            .unwrap();
        let row = newest(dir.path()).unwrap();
        assert_eq!(
            (row.trigger.as_str(), row.outcome.as_str()),
            ("land", "skipped")
        );
        assert_eq!(row.reason.as_deref(), Some("off"));
    }

    /// AG 3: whether a unit wrote is asked by its name. The asker's `carried` row naming it, and
    /// another writer's row landing after it began, are not its own.
    #[test]
    fn an_askers_carried_row_is_not_the_units_own() {
        let dir = tempfile::tempdir().unwrap();
        let unit = "epr-device-restart-1-2";
        let mut row = Row::new("hand", None, None);
        row.unit = None;
        row.clone().record(dir.path(), "ready", None, 0);
        row.clone()
            .record(dir.path(), "carried", Some(format!("{unit}.service")), 0);
        assert!(!unit_wrote(dir.path(), unit));
        let mut other = row.clone();
        other.unit = Some("epr-device-restart-3-4".into());
        other.record(dir.path(), "ready", None, 0);
        assert!(!unit_wrote(dir.path(), unit));
        let mut own = row;
        own.unit = Some(unit.into());
        own.record(dir.path(), "skipped", Some("nothing to restart".into()), 0);
        assert!(unit_wrote(dir.path(), unit));
        let text = fs::read_to_string(dir.path().join(RECEIPT)).unwrap();
        assert!(text
            .lines()
            .last()
            .unwrap()
            .contains(&format!("\"unit\":\"{unit}\"")));
        assert!(!text.lines().next().unwrap().contains("\"unit\""));
    }

    /// AK 3: a hand-over is spent once. A `carried` row naming the unit hands over only until
    /// the unit writes a row of its own; the same `carried` row read again (the same pid and
    /// tick after a reboot, say) hands nothing over, and a later `carried` row does again.
    #[test]
    fn a_hand_over_is_spent_by_the_units_own_row() {
        let dir = tempfile::tempdir().unwrap();
        let unit = "epr-device-restart-5-6";
        let service = format!("{unit}.service");
        let mut asker = Row::new("hand", None, None);
        asker.unit = None;
        assert!(!handed_over(dir.path(), &service).unwrap());
        asker
            .clone()
            .record(dir.path(), "carried", Some(service.clone()), 0);
        assert!(handed_over(dir.path(), &service).unwrap());
        let mut own = asker.clone();
        own.unit = Some(unit.into());
        own.clone().record(dir.path(), "ready", None, 0);
        assert!(
            !handed_over(dir.path(), &service).unwrap(),
            "spent by its own row"
        );
        let mut other = asker.clone();
        other.unit = Some("epr-device-restart-7-8".into());
        other.record(dir.path(), "ready", None, 0);
        assert!(
            !handed_over(dir.path(), &service).unwrap(),
            "another unit's row spends nothing back"
        );
        asker.record(dir.path(), "carried", Some(service.clone()), 0);
        assert!(
            handed_over(dir.path(), &service).unwrap(),
            "a later hand-over"
        );
    }

    /// AG 2: a row with a field this reader does not know still reads.
    /// A FIFO planted at `name` in a fresh data root, and the call `act` run on another thread
    /// bounded by a timeout, so a regression fails here instead of hanging the suite.
    fn with_fifo<T: Send + 'static>(
        name: &str,
        act: impl FnOnce(std::path::PathBuf) -> T + Send + 'static,
    ) -> (tempfile::TempDir, T) {
        let dir = tempfile::tempdir().unwrap();
        let fifo = dir.path().join(name);
        let c = std::ffi::CString::new(fifo.as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: a NUL-terminated path and a mode.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        let root = dir.path().to_owned();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(act(root));
        });
        let got = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap_or_else(|_| panic!("a FIFO at {name} blocked the call"));
        (dir, got)
    }

    /// AN: a FIFO at the receipt never blocks its reader; it hands nothing over and says the
    /// receipt is not a regular file.
    #[test]
    fn a_fifo_receipt_never_blocks_its_reader() {
        let (_dir, (handed, wrote, newest)) = with_fifo(RECEIPT, |root| {
            (
                handed_over(&root, "u.service"),
                unit_wrote(&root, "u"),
                newest(&root).is_some(),
            )
        });
        let refused = handed.unwrap_err();
        assert!(
            refused.ends_with("restarts.jsonl is not a regular file"),
            "{refused}"
        );
        assert!(!wrote && !newest);
    }

    /// AN: a FIFO at the receipt never blocks an appender; the row is dropped.
    #[test]
    fn a_fifo_receipt_never_blocks_its_appender() {
        let (dir, ()) = with_fifo(RECEIPT, |root| {
            Row::new("follow", None, None).record(&root, "ready", None, 0)
        });
        let kind = fs::symlink_metadata(dir.path().join(RECEIPT))
            .unwrap()
            .file_type();
        assert!(
            std::os::unix::fs::FileTypeExt::is_fifo(&kind),
            "still the FIFO"
        );
    }

    /// AN: a symlink at the receipt is not followed, by the reader or the appender.
    #[test]
    fn a_symlinked_receipt_is_neither_read_nor_written() {
        let dir = tempfile::tempdir().unwrap();
        let elsewhere = dir.path().join("elsewhere");
        fs::write(&elsewhere, "").unwrap();
        std::os::unix::fs::symlink(&elsewhere, dir.path().join(RECEIPT)).unwrap();
        Row::new("follow", None, None).record(dir.path(), "ready", None, 0);
        assert_eq!(fs::read_to_string(&elsewhere).unwrap(), "");
        assert!(handed_over(dir.path(), "u.service").is_err());
    }

    #[test]
    fn a_row_with_an_unknown_field_still_reads() {
        let row: Row = serde_json::from_str(
            r#"{"at":"T","trigger":"hand","session":null,"from":null,"to":null,"outcome":"ready","seconds":0,"later":1}"#,
        )
        .unwrap();
        assert_eq!(row.outcome, "ready");
    }

    #[test]
    fn an_unreadable_policy_keeps_the_default() {
        let dir = tempfile::tempdir().unwrap();
        assert!(restart_on_landing(dir.path()));
    }
}
