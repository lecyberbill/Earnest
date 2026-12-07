use earnest_ide_core::governance::{
    GovernanceMode, InvariantsFile, PolicyManager, ShadowRunner,
    invariants::sha256_hex,
};
use serde_json::json;

#[test]
fn invariants_rejects_missing_probe_id() {
    let invalid = json!({
        "project_id": "test-proj",
        "contracts": [{
            "id": "C1",
            "title": "Test",
            "statement": "Must pass",
            "criticality": "critical",
            "target_file": "src/lib.rs",
            "probes": [{
                "runner": "cargo_test",
                "target": "test_a",
                "expected": "pass"
            }]
        }]
    });
    let res: Result<InvariantsFile, _> = serde_json::from_value(invalid);
    assert!(res.is_err(), "Should reject probe without probe_id");
    assert!(res.unwrap_err().to_string().contains("probe_id"));
}

#[test]
fn invariants_defaults_missing_runner_to_cli_exec() {
    let val = json!({
        "schema_version": "1.0.0",
        "project_id": "test-proj",
        "contracts": [{
            "id": "C1",
            "title": "Test",
            "statement": "Must pass",
            "criticality": "critical",
            "target_file": "src/lib.rs",
            "probes": [{
                "probe_id": "C1-P1",
                "target": "test_a",
                "expected": "pass"
            }]
        }]
    });
    let parsed: InvariantsFile = serde_json::from_value(val).expect("Should default missing runner");
    assert_eq!(parsed.contracts[0].probes[0].runner, "cli_exec");
}

#[test]
fn invariants_accepts_valid_schema() {
    let valid = json!({
        "schema_version": "1.0.0",
        "project_id": "test-proj",
        "contracts": [{
            "id": "C1",
            "title": "Test",
            "statement": "Must pass",
            "criticality": "critical",
            "target_file": "src/lib.rs",
            "probes": [{
                "probe_id": "C1-P1",
                "runner": "cargo_test",
                "target": "test_a",
                "expected": "pass"
            }]
        }]
    });
    let res: Result<InvariantsFile, _> = serde_json::from_value(valid);
    assert!(res.is_ok(), "Valid InvariantsFile should deserialize: {:?}", res.err());
}

#[test]
fn policy_manager_switches_modes_on_disk() {
    let tmp = std::env::temp_dir().join(format!("earnest_gov_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    let pm = PolicyManager::new(&tmp);
    let mut policy = pm.load_or_init(Some(GovernanceMode::Architecture)).unwrap();
    policy.mode = GovernanceMode::Architecture;
    pm.save(&policy).unwrap();
    assert_eq!(pm.load_or_init(None).unwrap().mode, GovernanceMode::Architecture);

    // Constrained without invariants.lock must fall back to Architecture (guardrail)
    policy.mode = GovernanceMode::Constrained;
    pm.save(&policy).unwrap();
    assert_eq!(pm.load_or_init(None).unwrap().mode, GovernanceMode::Architecture);

    policy.mode = GovernanceMode::Normal;
    pm.save(&policy).unwrap();
    assert_eq!(pm.load_or_init(None).unwrap().mode, GovernanceMode::Normal);

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn sha256_hex_is_deterministic() {
    let h1 = sha256_hex(b"earnest-invariants");
    let h2 = sha256_hex(b"earnest-invariants");
    let h3 = sha256_hex(b"other");
    assert_eq!(h1.len(), 64);
    assert_eq!(h1, h2);
    assert_ne!(h1, h3);
}

#[test]
fn merge_to_workspace_skips_ide_governance_files() {
    let tmp = std::env::temp_dir().join(format!("earnest_shadow_skip_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let shadow_rel = ".ide/shadow_worktree";
    let shadow_dir = tmp.join(shadow_rel);
    std::fs::create_dir_all(shadow_dir.join("src")).unwrap();
    std::fs::create_dir_all(tmp.join(".ide")).unwrap();

    // Fichier source légitime dans le shadow worktree
    std::fs::write(shadow_dir.join("src/lib.rs"), b"pub fn ok() {}").unwrap();
    // Fichier .ide/ verrouillé/préexistant dans le workspace réel (ne doit pas être écrasé)
    std::fs::write(tmp.join(".ide/invariants.json"), b"ORIGINAL").unwrap();

    let runner = ShadowRunner::new(&tmp, shadow_rel, 5_000);
    runner.merge_to_workspace(".ide/invariants.json").unwrap();
    runner.merge_to_workspace(".ide\\audit.log").unwrap();
    runner.merge_to_workspace("./.ide/policy.json").unwrap();
    runner.merge_to_workspace("src/lib.rs").unwrap();

    assert_eq!(std::fs::read(tmp.join(".ide/invariants.json")).unwrap(), b"ORIGINAL");
    assert_eq!(std::fs::read(tmp.join("src/lib.rs")).unwrap(), b"pub fn ok() {}");

    let _ = std::fs::remove_dir_all(&tmp);
}
