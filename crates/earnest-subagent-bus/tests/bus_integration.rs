use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use earnest_subagent_bus::store::DAY_MS;
use earnest_subagent_bus::{
    allowed_tools_for, is_tool_allowed, BusError, CoordinatorSummary, FixedClock, ReadOnlyPolicy,
    SubagentBus, SubagentKind, SubagentStatus, MUTATING_TOOLS,
};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "earnest_subagent_bus_{prefix}_{}_{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[test]
fn lifecycle_outcome_and_terminal_guard() {
    let tmp = TempDir::new("lifecycle");
    let clock = Arc::new(FixedClock::new(1_700_000_000_000));
    let bus = SubagentBus::open_with_clock(&tmp.path, clock.clone()).unwrap();

    let rec = bus
        .register_subagent(
            "run_1",
            "Codebase Researcher",
            SubagentKind::Research,
            "qwen4:35b-a3b",
            "/repo",
        )
        .unwrap();
    assert_eq!(rec.status, SubagentStatus::Pending);

    clock.advance(50);
    let running = bus.update_status(&rec.id, SubagentStatus::Running).unwrap();
    assert_eq!(running.status, SubagentStatus::Running);
    assert_eq!(running.updated_at_ms, 1_700_000_000_050);

    clock.advance(250);
    let recorded = bus
        .record_outcome(
            &rec.id,
            "3 fichiers trouves",
            vec!["grep_search".into(), "read_file".into()],
            1_420,
            250,
        )
        .unwrap();
    assert_eq!(recorded.summary, "3 fichiers trouves");
    assert_eq!(recorded.tokens, 1_420);

    let done = bus.update_status(&rec.id, SubagentStatus::Completed).unwrap();
    assert_eq!(done.status, SubagentStatus::Completed);

    // Terminal status rejects further transitions
    let err = bus.update_status(&rec.id, SubagentStatus::Running).unwrap_err();
    assert!(matches!(err, BusError::Invalid(_)));
}

#[test]
fn messages_filtering_isolation_and_reopen_persistence() {
    let tmp = TempDir::new("persist");
    let clock = Arc::new(FixedClock::new(10_000));
    {
        let bus = SubagentBus::open_with_clock(&tmp.path, clock.clone()).unwrap();
        let s1 = bus
            .register_subagent("run_A", "Auditor", SubagentKind::KbAuditor, "qwen4", ".")
            .unwrap();
        let _s2 = bus
            .register_subagent("run_B", "Inspector", SubagentKind::TestInspector, "qwen4", ".")
            .unwrap();

        bus.post_message("run_A", &s1.id, "coordinator", "report", "OK")
            .unwrap();
        bus.post_message("run_A", "coordinator", &s1.id, "task", "Check KB")
            .unwrap();
        bus.post_message("run_B", "sub-2", "coordinator", "report", "Other")
            .unwrap();
    }

    // Reopen from disk and verify persistence & isolation
    let bus2 = SubagentBus::open_with_clock(&tmp.path, clock).unwrap();
    let run_a_subs = bus2.list_subagents("run_A").unwrap();
    let run_b_subs = bus2.list_subagents("run_B").unwrap();
    assert_eq!(run_a_subs.len(), 1);
    assert_eq!(run_b_subs.len(), 1);

    let to_coord = bus2.list_messages("run_A", Some("coordinator")).unwrap();
    assert_eq!(to_coord.len(), 1);
    assert_eq!(to_coord[0].content, "OK");

    let all_a = bus2.list_messages("run_A", None).unwrap();
    assert_eq!(all_a.len(), 2);

    let summary = CoordinatorSummary::from_records("run_A", &run_a_subs, all_a.len());
    assert_eq!(summary.total, 1);
    assert_eq!(summary.pending, 1);
    assert_eq!(summary.messages, 2);
    let json = summary.to_compact_json().unwrap();
    assert!(json.contains("\"parent_run_id\":\"run_A\""));
}

#[test]
fn prune_older_than_90_days_removes_stale_and_keeps_recent() {
    let tmp = TempDir::new("prune");
    let t0 = 1_700_000_000_000u64;
    let clock = Arc::new(FixedClock::new(t0));
    let bus = SubagentBus::open_with_clock(&tmp.path, clock.clone()).unwrap();

    let old_s = bus
        .register_subagent("run_old", "Old", SubagentKind::Research, "m", ".")
        .unwrap();
    bus.post_message("run_old", &old_s.id, "coordinator", "report", "old")
        .unwrap();

    clock.advance(95 * DAY_MS);
    let new_s = bus
        .register_subagent("run_new", "New", SubagentKind::Research, "m", ".")
        .unwrap();
    bus.post_message("run_new", &new_s.id, "coordinator", "report", "new")
        .unwrap();

    let report = bus.prune_older_than_days(90).unwrap();
    assert_eq!(report.subagents_removed, 1);
    assert_eq!(report.messages_removed, 1);
    assert!(bus.list_subagents("run_old").unwrap().is_empty());
    assert_eq!(bus.list_subagents("run_new").unwrap().len(), 1);
    assert_eq!(bus.list_messages("run_new", None).unwrap().len(), 1);
}

#[test]
fn readonly_policy_blocks_all_mutating_tools() {
    for kind in [
        SubagentKind::Research,
        SubagentKind::KbAuditor,
        SubagentKind::TestInspector,
        SubagentKind::Reviewer,
    ] {
        let policy = ReadOnlyPolicy::new(kind);
        assert!(policy.is_read_only());
        let allowed = allowed_tools_for(kind);
        assert!(!allowed.is_empty());
        for m in MUTATING_TOOLS {
            assert!(
                !policy.allows(m) && !is_tool_allowed(kind, m),
                "mutating tool {m} must never be allowed for {:?}",
                kind
            );
        }
    }

    let worker = ReadOnlyPolicy::new(SubagentKind::Worker);
    assert!(!worker.is_read_only());
    assert!(worker.allows("write_code"));
}
