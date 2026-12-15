//! Read-only runtime metadata adapters for commit presentation and thread placement checks.
//! Model metadata is a claim about execution, not actor identity or permission.

use std::path::Path;

use elohim_device_runtime::{envelope::Envelope, session::Registry};
use rusqlite::{Connection, OpenFlags, OptionalExtension};

fn codex_state(root: &Path) -> Result<Connection, String> {
    if !root.is_absolute() {
        return Err("Codex model metadata root must be absolute".into());
    }
    let db = Connection::open_with_flags(
        root.join("state_5.sqlite"),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| "Codex model metadata unavailable (state-v5)".to_string())?;
    db.busy_timeout(std::time::Duration::from_millis(100))
        .map_err(|e| e.to_string())?;
    // This adapter supports the indexed v5 key, never a scan across another session's data.
    let keys: Vec<String> = db
        .prepare("SELECT name FROM pragma_table_info('threads') WHERE pk > 0")
        .map_err(|_| "Codex model schema unavailable")?
        .query_map([], |row| row.get(0))
        .map_err(|_| "Codex model schema unavailable")?
        .collect::<Result<_, _>>()
        .map_err(|_| "Codex model schema unavailable")?;
    if keys != ["id"] {
        return Err("Codex model schema unsupported: expected threads.id primary key".into());
    }
    Ok(db)
}

/// Exclude known agents and attachments without reading conversation content.
/// Some TUI delegations look like user threads, so this cannot establish direct consent.
/// Thread placement is an accident guard. Only the signed covenant carries authority.
pub(crate) fn codex_user_thread(root: &Path, session: &str) -> Result<bool, String> {
    codex_state(root)?
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM threads WHERE id = ?1
             AND source IN ('cli', 'vscode') AND thread_source = 'user'
             AND agent_role IS NULL AND agent_nickname IS NULL AND agent_path IS NULL
             AND attached_thread_parent_id IS NULL AND archived = 0
             AND NOT EXISTS (SELECT 1 FROM thread_spawn_edges WHERE child_thread_id = ?1))",
            [session],
            |row| row.get(0),
        )
        .map_err(|_| "Codex main thread metadata unavailable (state-v5)".into())
}

/// Read one exact thread's model from the locally observed Codex state-v5 schema.
pub fn codex_model(root: &Path, session: &str) -> Result<String, String> {
    let db = codex_state(root)?;
    let model: Option<String> = db
        .query_row(
            "SELECT model FROM threads WHERE id = ?1",
            [session],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| "Codex model metadata unreadable")?;
    model
        .filter(|s| !s.trim().is_empty())
        .ok_or("Codex thread model is unmeasured".into())
}

/// Select the declared live observation method, or retain mounted context for other runtimes.
pub fn decorate(record: &Envelope, registry: &Registry) -> Result<Vec<(String, String)>, String> {
    let mut context = record.clone();
    let source = registry
        .runtimes
        .iter()
        .find(|r| r.id == record.identity.runtime)
        .and_then(|r| r.model_source.as_deref());
    match source {
        Some("codex-state-v5") => {
            let home = std::env::var_os("CODEX_HOME")
                .map(std::path::PathBuf::from)
                .ok_or("Codex model metadata root is unmeasured: CODEX_HOME absent")?;
            context.model = Some(codex_model(&home, record.id())?);
        }
        Some(_) => return Err("runtime model metadata adapter unsupported".into()),
        None => {}
    }
    elohim_device_runtime::commit_attribution::trailers(&context, registry)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_metadata_is_exact_session_read_only_and_tracks_changes() {
        let dir = tempfile::tempdir().unwrap();
        let db = Connection::open(dir.path().join("state_5.sqlite")).unwrap();
        db.execute_batch("CREATE TABLE threads(id TEXT PRIMARY KEY, model TEXT); INSERT INTO threads VALUES ('ours', 'model-a'), ('other', 'private-other-model');").unwrap();
        let before = std::fs::read(dir.path().join("state_5.sqlite")).unwrap();
        assert_eq!(codex_model(dir.path(), "ours").unwrap(), "model-a");
        assert_eq!(
            std::fs::read(dir.path().join("state_5.sqlite")).unwrap(),
            before
        );
        assert!(codex_model(dir.path(), "missing").is_err());
        assert!(codex_model(dir.path(), "ours' OR 1=1 --").is_err());
        db.execute("UPDATE threads SET model='model-b' WHERE id='ours'", [])
            .unwrap();
        assert_eq!(codex_model(dir.path(), "ours").unwrap(), "model-b");
        db.execute("UPDATE threads SET model=NULL WHERE id='ours'", [])
            .unwrap();
        assert!(codex_model(dir.path(), "ours").is_err());
        let missing = tempfile::tempdir().unwrap();
        assert!(codex_model(missing.path(), "ours").is_err());
        assert!(!missing.path().join("state_5.sqlite").exists());
    }

    #[test]
    fn codex_user_thread_requires_positive_evidence_for_the_exact_thread() {
        let home = tempfile::tempdir().unwrap();
        let db = Connection::open(home.path().join("state_5.sqlite")).unwrap();
        db.execute_batch("CREATE TABLE thread_spawn_edges(child_thread_id TEXT PRIMARY KEY); CREATE TABLE threads(id TEXT PRIMARY KEY, source TEXT, thread_source TEXT,
            agent_role TEXT, agent_nickname TEXT, agent_path TEXT, attached_thread_parent_id TEXT, archived INTEGER);
            INSERT INTO threads (id, source, thread_source, archived) VALUES ('ours','vscode','user',0);").unwrap();
        assert!(codex_user_thread(home.path(), "ours").unwrap());
        assert!(!codex_user_thread(home.path(), "other").unwrap());
        db.execute("INSERT INTO thread_spawn_edges VALUES ('ours')", [])
            .unwrap();
        assert!(!codex_user_thread(home.path(), "ours").unwrap());
        db.execute("DELETE FROM thread_spawn_edges", []).unwrap();
        for change in [
            "agent_role='worker'",
            "agent_nickname='child'",
            "agent_path='/root/child'",
            "attached_thread_parent_id='parent'",
            "source='subagent'",
            "thread_source=NULL",
            "thread_source='agent'",
            "archived=1",
        ] {
            db.execute_batch(&format!("BEGIN; UPDATE threads SET {change}; COMMIT;"))
                .unwrap();
            assert!(!codex_user_thread(home.path(), "ours").unwrap(), "{change}");
            db.execute_batch(
                "UPDATE threads SET agent_role=NULL, agent_nickname=NULL, agent_path=NULL,
                attached_thread_parent_id=NULL, source='cli', thread_source='user', archived=0;",
            )
            .unwrap();
            assert!(codex_user_thread(home.path(), "ours").unwrap());
        }
        db.execute_batch("ALTER TABLE threads DROP COLUMN thread_source")
            .unwrap();
        assert!(codex_user_thread(home.path(), "ours").is_err());
    }
}
