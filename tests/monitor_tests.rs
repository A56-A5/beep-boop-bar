use std::collections::HashMap;
use std::path::{Path, PathBuf};

use beep_boop_bar::config::ServerConfig;
use beep_boop_bar::monitor::{derive_server_status, ApiEventWatcher, Monitor};
use beep_boop_bar::state::{green, hidden, red, yellow, IndicatorState};

fn tempfile_dir(tag: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!(
        "bbbar-mon-{}-{}-{}",
        tag,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&base).unwrap();
    base
}

fn create_db(db_path: &Path) {
    let connection = rusqlite::Connection::open(db_path).unwrap();
    connection
        .execute_batch(
            r#"
            create table session (
              id text primary key,
              directory text,
              parent_id text,
              time_archived integer,
              time_updated integer not null
            );
            create table message (
              id text primary key,
              session_id text not null,
              time_created integer not null,
              time_updated integer not null,
              data text not null
            );
            create table part (
              id text primary key,
              message_id text not null,
              session_id text not null,
              time_created integer not null,
              time_updated integer not null,
              data text not null
            );
            "#,
        )
        .unwrap();
}

fn insert_session(db: &Path, id: &str, directory: &str, parent: Option<&str>, updated: i64) {
    let connection = rusqlite::Connection::open(db).unwrap();
    connection
        .execute(
            "insert into session (id, directory, parent_id, time_updated) values (?, ?, ?, ?)",
            rusqlite::params![id, directory, parent, updated],
        )
        .unwrap();
}

fn insert_message(db: &Path, id: &str, session: &str, created: i64, data: &str) {
    let connection = rusqlite::Connection::open(db).unwrap();
    connection
        .execute(
            "insert into message (id, session_id, time_created, time_updated, data) values (?, ?, ?, ?, ?)",
            rusqlite::params![id, session, created, created, data],
        )
        .unwrap();
}

fn insert_part(db: &Path, id: &str, message: &str, session: &str, updated: i64, data: &str) {
    let connection = rusqlite::Connection::open(db).unwrap();
    connection
        .execute(
            "insert into part (id, message_id, session_id, time_created, time_updated, data) values (?, ?, ?, ?, ?, ?)",
            rusqlite::params![id, message, session, updated, updated, data],
        )
        .unwrap();
}

fn now_ms() -> i64 {
    beep_boop_bar::state::now_ms()
}

// ---------- Permission events ----------

#[test]
fn asked_and_replied_events_track_pending_sessions() {
    let watcher = ApiEventWatcher::new(ServerConfig::default(), -1);
    watcher.track(
        r#"{"payload": {"id": "evt1", "type": "permission.asked", "properties": {"id": "per_1", "sessionID": "ses_1"}}}"#,
    );
    assert!(watcher.pending_sessions().contains("ses_1"));
    watcher.track(
        r#"{"payload": {"id": "evt2", "type": "permission.replied", "properties": {"requestID": "per_1", "sessionID": "ses_1"}}}"#,
    );
    assert!(watcher.pending_sessions().is_empty());
}

#[test]
fn v2_permission_events_are_tracked() {
    let watcher = ApiEventWatcher::new(ServerConfig::default(), -1);
    watcher.track(
        r#"{"payload": {"id": "evt1", "type": "permission.v2.asked", "properties": {"id": "per_2", "sessionID": "ses_2"}}}"#,
    );
    assert!(watcher.pending_sessions().contains("ses_2"));
    watcher.track(
        r#"{"payload": {"id": "evt2", "type": "permission.v2.replied", "properties": {"requestID": "per_2", "sessionID": "ses_2"}}}"#,
    );
    assert!(watcher.pending_sessions().is_empty());
}

#[test]
fn reply_keeps_other_pending_permission_in_session() {
    let watcher = ApiEventWatcher::new(ServerConfig::default(), -1);
    for line in [
        r#"{"payload": {"type": "permission.asked", "properties": {"id": "per_1", "sessionID": "ses_1"}}}"#,
        r#"{"payload": {"type": "permission.asked", "properties": {"id": "per_2", "sessionID": "ses_1"}}}"#,
        r#"{"payload": {"type": "permission.replied", "properties": {"requestID": "per_1", "sessionID": "ses_1"}}}"#,
    ] {
        watcher.track(line);
    }
    assert!(watcher.pending_sessions().contains("ses_1"));
    assert_eq!(watcher.pending_sessions().len(), 1);
}

// ---------- Server status derivation ----------

#[test]
fn server_busy_is_thinking_and_retry_is_waiting_or_coffee() {
    let statuses = serde_json::json!({
        "ses_a": {"type": "busy"},
        "ses_b": {"type": "retry"},
        "ses_c": {"type": "retry", "action": "retry"},
    });
    let status = derive_server_status(&statuses, &serde_json::json!([]), &serde_json::json!([]));
    assert_eq!(status.get("ses_a").map(String::as_str), Some("thinking"));
    assert_eq!(status.get("ses_b").map(String::as_str), Some("coffee"));
    assert_eq!(status.get("ses_c").map(String::as_str), Some("waiting"));
}

// ---------- Permission helpers ----------

#[test]
fn eval_resolves_permission_without_leading_slash() {
    assert!(Monitor::eval_resolves_permission(
        &["/usr/share/omarchy/default/agents/skills/omarchy/*".to_string()],
        "usr/share/omarchy/default/agents/skills/omarchy/capture.md",
    ));
}

// ---------- Monitor fallback (DB fixtures) ----------

#[test]
fn stale_old_running_session_does_not_force_red() {
    let dir = tempfile_dir("stale-old");
    let db = dir.join("opencode.db");
    create_db(&db);
    insert_session(&db, "old-session", &dir.to_string_lossy(), None, 100);
    insert_session(&db, "current-session", &dir.to_string_lossy(), None, 200);
    insert_message(
        &db,
        "msg-current",
        "current-session",
        200,
        r#"{"role": "assistant", "time": {"created": 200, "completed": 201}}"#,
    );
    insert_part(
        &db,
        "part-old",
        "msg-old",
        "old-session",
        100,
        r#"{"type": "tool", "tool": "bash", "state": {"status": "running"}}"#,
    );
    let mut monitor = Monitor::for_test(db, vec![111]);
    assert_eq!(monitor.snapshot(), green());
}

#[test]
fn latest_live_session_running_tool_is_red() {
    let dir = tempfile_dir("live-tool");
    let db = dir.join("opencode.db");
    create_db(&db);
    insert_session(&db, "current-session", &dir.to_string_lossy(), None, 200);
    insert_part(
        &db,
        "part-current",
        "msg-current",
        "current-session",
        200,
        r#"{"type": "tool", "tool": "bash", "state": {"status": "running"}}"#,
    );
    let mut monitor = Monitor::for_test(db, vec![111]);
    assert_eq!(monitor.snapshot().colors, vec!["running-commands"]);
}

#[test]
fn pending_permission_wins_over_running_tool() {
    let dir = tempfile_dir("perm-wins");
    let db = dir.join("opencode.db");
    create_db(&db);
    insert_session(&db, "current-session", &dir.to_string_lossy(), None, 200);
    insert_part(
        &db,
        "part-current",
        "msg-current",
        "current-session",
        200,
        r#"{"type": "tool", "tool": "bash", "state": {"status": "running"}}"#,
    );
    let mut monitor = Monitor::for_test(db, vec![111]);
    let mut forced = HashMap::new();
    forced.insert("current-session".to_string(), "yellow".to_string());
    monitor.overrides.server_status = Some(Some(forced));
    assert_eq!(monitor.snapshot(), yellow());
}

#[test]
fn permission_ask_in_log_marks_session_yellow() {
    let dir = tempfile_dir("log-ask");
    let db = dir.join("opencode.db");
    create_db(&db);
    insert_session(&db, "ses_aaa", &dir.to_string_lossy(), None, 200);
    insert_part(
        &db,
        "part-current",
        "msg-current",
        "ses_aaa",
        200,
        r#"{"type": "tool", "tool": "bash", "state": {"status": "running"}}"#,
    );
    let log_path = dir.join("opencode.log");
    std::fs::write(
        &log_path,
        "timestamp=t run=abc123 message=loop session.id=ses_aaa step=4\n\
         timestamp=t run=abc123 message=asking id=per_1 permission=external_directory patterns=\"[\\\"/tmp/*\\\"]\"\n",
    )
    .unwrap();

    let mut monitor = Monitor::for_test(db, vec![111]);
    monitor.log_path = log_path.clone();
    monitor.log_inode = None;
    assert_eq!(monitor.snapshot(), yellow());

    // Parallel tools keep logging while the dialog is open — must stay yellow.
    {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&log_path)
            .unwrap();
        writeln!(file, "timestamp=t run=abc123 message=loop session.id=ses_aaa step=5").unwrap();
        writeln!(
            file,
            "timestamp=t run=abc123 message=evaluated permission=bash pattern=\"ls /home/alvi\" action.permission=* action.action=allow action.pattern=*"
        )
        .unwrap();
    }
    assert_eq!(monitor.snapshot(), yellow());

    // Explicit reply resolves the ask → falls back to DB (running tool = red).
    {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&log_path)
            .unwrap();
        writeln!(
            file,
            "timestamp=t run=abc123 message=replied requestID=per_1 reply=\"once\""
        )
        .unwrap();
    }
    assert_eq!(monitor.snapshot().colors, vec!["running-commands"]);
}

#[test]
fn matching_evaluated_pattern_resolves_permission_ask() {
    let dir = tempfile_dir("eval-match");
    let db = dir.join("opencode.db");
    create_db(&db);
    insert_session(&db, "ses_aaa", &dir.to_string_lossy(), None, 200);
    insert_part(
        &db,
        "part-current",
        "msg-current",
        "ses_aaa",
        200,
        r#"{"type": "tool", "tool": "bash", "state": {"status": "running"}}"#,
    );
    let log_path = dir.join("opencode.log");
    std::fs::write(
        &log_path,
        "timestamp=t run=abc123 message=loop session.id=ses_aaa step=4\n\
         timestamp=t run=abc123 message=asking id=per_1 permission=external_directory patterns=\"[\\\"/etc/*\\\"]\"\n",
    )
    .unwrap();

    let mut monitor = Monitor::for_test(db, vec![111]);
    monitor.log_path = log_path.clone();
    monitor.log_inode = None;
    assert_eq!(monitor.snapshot(), yellow());

    {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&log_path)
            .unwrap();
        writeln!(
            file,
            "timestamp=t run=abc123 message=evaluated permission=bash pattern=\"cat /etc/os-release\" action.permission=* action.action=allow action.pattern=*"
        )
        .unwrap();
    }
    assert_eq!(monitor.snapshot().colors, vec!["running-commands"]);
}

#[test]
fn stale_permission_ask_is_dropped_when_session_idle() {
    let dir = tempfile_dir("stale-ask");
    let db = dir.join("opencode.db");
    create_db(&db);
    insert_session(&db, "ses_idle", &dir.to_string_lossy(), None, 200);
    insert_message(
        &db,
        "msg-done",
        "ses_idle",
        200,
        r#"{"role": "assistant", "time": {"created": 200, "completed": 201}}"#,
    );
    let log_path = dir.join("opencode.log");
    std::fs::write(
        &log_path,
        "timestamp=t run=abc123 message=loop session.id=ses_idle step=4\n\
         timestamp=t run=abc123 message=asking id=per_stale permission=bash patterns=\"[\\\"git status\\\"]\"\n",
    )
    .unwrap();

    let mut monitor = Monitor::for_test(db, vec![111]);
    monitor.log_path = log_path.clone();
    monitor.log_inode = None;
    // Session has no active tool and assistant message is completed —
    // a reject leaves no matching evaluated line, so drop the ask.
    assert_eq!(monitor.snapshot(), green());
    assert!(!monitor.pending_perms.contains_key("per_stale"));
}

#[test]
fn subagent_question_marks_parent_yellow() {
    let dir = tempfile_dir("subagent");
    let db = dir.join("opencode.db");
    create_db(&db);
    insert_session(&db, "parent-session", &dir.to_string_lossy(), None, 200);
    insert_session(
        &db,
        "child-session",
        &dir.to_string_lossy(),
        Some("parent-session"),
        201,
    );
    insert_part(
        &db,
        "part-question",
        "msg-question",
        "child-session",
        201,
        r#"{"type": "tool", "tool": "question", "state": {"status": "pending"}}"#,
    );
    let mut monitor = Monitor::for_test(db, vec![111]);
    assert_eq!(monitor.snapshot(), yellow());
}

#[test]
fn two_instances_split_into_two_colors() {
    let dir = tempfile_dir("two-instances");
    let db = dir.join("opencode.db");
    create_db(&db);
    insert_session(&db, "busy-session", &dir.to_string_lossy(), None, 200);
    insert_session(&db, "idle-session", &dir.to_string_lossy(), None, 100);
    insert_part(
        &db,
        "part-busy",
        "msg-busy",
        "busy-session",
        200,
        r#"{"type": "tool", "tool": "bash", "state": {"status": "running"}}"#,
    );
    let mut monitor = Monitor::for_test(db, vec![111, 222]);
    let state = monitor.snapshot();
    assert_eq!(state.colors, vec!["running-commands", "green"]);
}

#[test]
fn fresh_unmatched_dir_session_beats_stale_cwd_session() {
    let dir = tempfile_dir("fresh-dir");
    let db = dir.join("opencode.db");
    create_db(&db);
    let now = now_ms();
    insert_session(&db, "fresh-cwd", "/home/alvi", None, now - 1_000);
    insert_session(&db, "fresh-other", "/other", None, now - 2_000);
    insert_session(&db, "stale-cwd", "/home/alvi", None, now - 86_400_000);
    let running = r#"{"type": "tool", "tool": "bash", "state": {"status": "running"}}"#;
    insert_part(&db, "part-1", "msg-1", "fresh-cwd", now - 1_000, running);
    insert_part(&db, "part-2", "msg-2", "fresh-other", now - 2_000, running);

    let mut monitor = Monitor::for_test(db, vec![111, 222]);
    monitor.overrides.cwds.insert(111, "/home/alvi".into());
    monitor.overrides.cwds.insert(222, "/home/alvi".into());
    let state = monitor.snapshot();
    assert_eq!(
        state.colors,
        vec!["running-commands", "running-commands"]
    );
}

fn seed_assistant(dir: &Path, completed: Option<i64>, error: bool) -> PathBuf {
    let db = dir.join("opencode.db");
    create_db(&db);
    let stamp = completed.unwrap_or(200);
    insert_session(&db, "ses_mode", &dir.to_string_lossy(), None, stamp);
    let mut data = serde_json::json!({"role": "assistant", "time": {"created": stamp}});
    if let Some(completed) = completed {
        data["time"]["completed"] = serde_json::json!(completed);
    }
    if error {
        data["error"] = serde_json::json!({"name": "APIError", "data": {"message": "quota limit"}});
    }
    insert_message(
        &db,
        "msg-mode",
        "ses_mode",
        stamp,
        &data.to_string(),
    );
    db
}

#[test]
fn recently_completed_assistant_is_done() {
    let dir = tempfile_dir("done-recent");
    let db = seed_assistant(&dir, Some(now_ms() - 60_000), false);
    let mut monitor = Monitor::for_test(db, vec![111]);
    assert_eq!(monitor.snapshot().colors, vec!["done"]);
}

#[test]
fn done_transitions_to_idle_after_five_minutes() {
    let dir = tempfile_dir("done-old");
    let db = seed_assistant(&dir, Some(now_ms() - 6 * 60_000), false);
    let mut monitor = Monitor::for_test(db, vec![111]);
    assert_eq!(monitor.snapshot(), green());
}

#[test]
fn first_open_with_no_assistant_reply_is_idle() {
    let dir = tempfile_dir("first-open");
    let db = dir.join("opencode.db");
    create_db(&db);
    insert_session(&db, "ses_idle", &dir.to_string_lossy(), None, now_ms());
    insert_message(
        &db,
        "msg-user",
        "ses_idle",
        200,
        r#"{"role": "user", "time": {"created": 200}}"#,
    );
    let mut monitor = Monitor::for_test(db, vec![111]);
    assert_eq!(monitor.snapshot(), green());
}

#[test]
fn assistant_error_shows_error_state() {
    let dir = tempfile_dir("assistant-error");
    let db = seed_assistant(&dir, Some(now_ms() - 10_000), true);
    let mut monitor = Monitor::for_test(db, vec![111]);
    assert_eq!(monitor.snapshot().colors, vec!["error"]);
}

#[test]
fn running_tool_overrides_done_state() {
    let dir = tempfile_dir("tool-over-done");
    let db = seed_assistant(&dir, Some(now_ms() - 10_000), false);
    insert_part(
        &db,
        "part-run",
        "msg-mode",
        "ses_mode",
        now_ms(),
        r#"{"type": "tool", "tool": "bash", "state": {"status": "running"}}"#,
    );
    let mut monitor = Monitor::for_test(db, vec![111]);
    assert_eq!(monitor.snapshot().colors, vec!["running-commands"]);
}

fn snapshot_with_tool(tag: &str, tool: &str, command: Option<&str>) -> Vec<String> {
    let dir = tempfile_dir(tag);
    let db = dir.join("opencode.db");
    create_db(&db);
    insert_session(&db, "ses_tool", &dir.to_string_lossy(), None, 200);
    let mut state = serde_json::json!({"status": "running"});
    if let Some(command) = command {
        state["input"] = serde_json::json!({"command": command});
    }
    let data = serde_json::json!({"type": "tool", "tool": tool, "state": state});
    insert_part(
        &db,
        "part-tool",
        "msg-tool",
        "ses_tool",
        200,
        &data.to_string(),
    );
    let mut monitor = Monitor::for_test(db, vec![111]);
    monitor.snapshot().colors
}

#[test]
fn tool_activities_are_detected() {
    assert_eq!(snapshot_with_tool("t1", "read", None), vec!["reading"]);
    assert_eq!(snapshot_with_tool("t2", "grep", None), vec!["reading"]);
    assert_eq!(snapshot_with_tool("t3", "edit", None), vec!["writing"]);
    assert_eq!(snapshot_with_tool("t4", "write", None), vec!["writing"]);
    assert_eq!(snapshot_with_tool("t5", "task", None), vec!["using-tool"]);
    assert_eq!(
        snapshot_with_tool("t6", "bash", Some("ls -la")),
        vec!["running-commands"]
    );
    assert_eq!(
        snapshot_with_tool("t7", "bash", Some("pytest -q")),
        vec!["testing"]
    );
    assert_eq!(
        snapshot_with_tool("t8", "bash", Some("git push origin main")),
        vec!["deploy"]
    );
    assert_eq!(
        snapshot_with_tool("t9", "bash", Some("pacman -S vim")),
        vec!["buffering"]
    );
    assert_eq!(
        snapshot_with_tool("t10", "bash", Some("git clone https://x/y")),
        vec!["walking"]
    );
    assert_eq!(snapshot_with_tool("t11", "webfetch", None), vec!["walking"]);
}

#[test]
fn generating_without_tool_is_thinking() {
    let dir = tempfile_dir("thinking");
    let db = dir.join("opencode.db");
    create_db(&db);
    insert_session(&db, "ses_think", &dir.to_string_lossy(), None, 200);
    insert_message(
        &db,
        "msg-think",
        "ses_think",
        200,
        r#"{"role": "assistant", "time": {"created": 200}}"#,
    );
    let mut monitor = Monitor::for_test(db, vec![111]);
    assert_eq!(monitor.snapshot().colors, vec!["thinking"]);
}

#[test]
fn no_live_opencode_process_hides_indicator() {
    let dir = tempfile_dir("no-process");
    let db = dir.join("opencode.db");
    create_db(&db);
    let mut monitor = Monitor::for_test(db, vec![]);
    assert_eq!(monitor.snapshot(), hidden());
}

#[test]
fn indicator_state_roundtrip_colors() {
    let state = IndicatorState::from_colors(["red"]);
    assert_eq!(state, red());
}
