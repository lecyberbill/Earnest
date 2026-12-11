//! Helpers purs pour la délégation multi-agent (Briques 3, 4, 5).
//! Aucune I/O bloquante hors `SubagentBus` : testable en unitaire.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// Limite de concurrence : 2 pour un backend local (ollama/lmstudio), 4 sinon.
pub fn concurrency_limit(is_local: bool) -> usize {
    if is_local {
        2
    } else {
        4
    }
}

/// Clé de run parent partagée entre l'agent et l'API HTTP.
pub fn parent_run_id_for_project(project: &str) -> String {
    format!("proj:{}", project)
}

/// Vrai si le batch doit s'arrêter (annulation utilisateur).
pub fn should_abort_batch(cancelled: bool) -> bool {
    cancelled
}

/// Exécute `f` sur chaque item avec au plus `limit` tâches simultanées.
/// Retourne les résultats DANS L'ORDRE DES ENTRÉES et le pic de concurrence observé.
pub fn run_batch_bounded<T, F>(items: &[T], limit: usize, f: F) -> (Vec<Result<String, String>>, usize)
where
    T: Sync,
    F: Fn(&T) -> Result<String, String> + Sync,
{
    let limit = limit.max(1);
    let active = AtomicUsize::new(0);
    let peak = AtomicUsize::new(0);
    let slots: Vec<Mutex<Option<Result<String, String>>>> =
        items.iter().map(|_| Mutex::new(None)).collect();
    let f_ref = &f;

    std::thread::scope(|scope| {
        for (idx, item) in items.iter().enumerate() {
            let active = &active;
            let peak = &peak;
            let slot = &slots[idx];
            scope.spawn(move || {
                // Acquisition de slot : CAS-spin borné, jamais de blocage du thread
                loop {
                    let cur = active.load(Ordering::SeqCst);
                    if cur >= limit {
                        std::thread::yield_now();
                        continue;
                    }
                    if active
                        .compare_exchange(cur, cur + 1, Ordering::SeqCst, Ordering::SeqCst)
                        .is_ok()
                    {
                        break;
                    }
                }
                let now = active.load(Ordering::SeqCst);
                peak.fetch_max(now, Ordering::SeqCst);

                let res = f_ref(item);

                active.fetch_sub(1, Ordering::SeqCst);
                if let Ok(mut g) = slot.lock() {
                    *g = Some(res);
                }
            });
        }
    });

    let out = slots
        .into_iter()
        .map(|m| {
            m.into_inner()
                .unwrap_or_else(|e| e.into_inner())
                .unwrap_or_else(|| Err("résultat de tâche manquant".to_string()))
        })
        .collect();
    (out, peak.load(Ordering::SeqCst))
}

/// Normalise un chemin possédé : `\` -> `/`, sans `./`, sans `/` final.
pub fn normalize_owned(raw: &str) -> String {
    let mut s = raw.trim().replace('\\', "/");
    while let Some(stripped) = s.strip_prefix("./") {
        s = stripped.to_string();
    }
    let s = s.trim_end_matches('/').to_string();
    s
}

/// Vrai si deux chemins possédés se chevauchent (égalité ou inclusion de répertoire).
pub fn owned_paths_conflict(a: &str, b: &str) -> bool {
    let (a, b) = (normalize_owned(a), normalize_owned(b));
    if a.is_empty() || b.is_empty() {
        return a.is_empty() && b.is_empty();
    }
    a == b || b.starts_with(&format!("{a}/")) || a.starts_with(&format!("{b}/"))
}

/// Fichiers touchés hors du périmètre possédé (à rejeter avant fusion).
pub fn filter_paths_outside(owned: &[String], touched: &[String]) -> Vec<String> {
    let owned: Vec<String> = owned.iter().map(|p| normalize_owned(p)).collect();
    touched
        .iter()
        .map(|p| normalize_owned(p))
        .filter(|t| {
            !owned
                .iter()
                .any(|o| *t == *o || t.starts_with(&format!("{o}/")))
        })
        .collect()
}

/// Worktree Git shadow dédié à un worker : `.ide/shadow_sub_<id assaini>`.
pub fn worker_shadow_rel(id: &str) -> String {
    let safe: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!(".ide/shadow_sub_{safe}")
}

/// Spécification d'une tâche de batch (lecture seule ou worker).
#[derive(Debug, Clone)]
pub struct BatchTaskSpec {
    pub id: String,
    pub role: String,
    pub kind: String,
    pub prompt: String,
    pub max_steps: usize,
    pub owned_paths: Vec<String>,
}

/// Retourne un message d'erreur mentionnant les 2 rôles en conflit, sinon `None`.
pub fn detect_conflicts(tasks: &[BatchTaskSpec]) -> Option<String> {
    for i in 0..tasks.len() {
        for j in (i + 1)..tasks.len() {
            for pa in &tasks[i].owned_paths {
                for pb in &tasks[j].owned_paths {
                    if owned_paths_conflict(pa, pb) {
                        return Some(format!(
                            "Conflit owned_paths entre '{}' ({}) et '{}' ({}): '{}' chevauche '{}'.",
                            tasks[i].role, tasks[i].id, tasks[j].role, tasks[j].id, pa, pb
                        ));
                    }
                }
            }
        }
    }
    None
}

/// Charge sous-agents + messages d'un run pour `GET /api/ide/subagents`.
pub fn snapshot_from_bus(
    bus: &earnest_subagent_bus::SubagentBus,
    parent_run_id: &str,
) -> Result<serde_json::Value, String> {
    let subagents = bus.list_subagents(parent_run_id).map_err(|e| e.to_string())?;
    let messages = bus.list_messages(parent_run_id, None).map_err(|e| e.to_string())?;
    Ok(serde_json::json!({
        "status": "ok",
        "parent_run_id": parent_run_id,
        "count": subagents.len(),
        "subagents": serde_json::to_value(&subagents).map_err(|e| e.to_string())?,
        "messages": serde_json::to_value(&messages).map_err(|e| e.to_string())?,
    }))
}

/// Payload d'un événement `subagent_update`.
#[allow(clippy::too_many_arguments)]
pub fn subagent_update_payload(
    id: &str,
    role: &str,
    kind: &str,
    status: &str,
    duration_ms: u64,
    tokens: u64,
    summary: &str,
) -> serde_json::Value {
    serde_json::json!({
        "subagent_id": id,
        "role": role,
        "kind": kind,
        "status": status,
        "duration_ms": duration_ms,
        "tokens": tokens,
        "summary": summary,
        "updated_at_ms": std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrency_limit_matches_backend_locality() {
        assert_eq!(concurrency_limit(true), 2);
        assert_eq!(concurrency_limit(false), 4);
        assert!(crate::engine::react::is_local_backend(
            "ollama", "http://127.0.0.1:11434"
        ));
        assert!(crate::engine::react::is_local_backend(
            "lmstudio", "http://127.0.0.1:1234"
        ));
    }

    #[test]
    fn run_batch_bounded_never_exceeds_limit() {
        let external_active = AtomicUsize::new(0);
        let internal_max = AtomicUsize::new(0);
        let items: Vec<u64> = (0..8).collect();
        let (results, peak) = run_batch_bounded(&items, 2, |i| {
            let now = external_active.fetch_add(1, Ordering::SeqCst) + 1;
            internal_max.fetch_max(now, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(30));
            external_active.fetch_sub(1, Ordering::SeqCst);
            Ok(i.to_string())
        });
        assert!(peak <= 2, "pic de concurrence interne > 2 : {peak}");
        assert!(internal_max.load(Ordering::SeqCst) <= 2);
        assert_eq!(results.len(), 8);
        for (i, r) in results.iter().enumerate() {
            assert_eq!(r.as_ref().unwrap(), &i.to_string(), "ordre préservé attendu");
        }
    }

    #[test]
    fn owned_paths_conflict_detects_overlap() {
        assert!(owned_paths_conflict("src/lib.rs", "src/lib.rs"));
        assert!(owned_paths_conflict("src", "src/lib.rs"));
        assert!(owned_paths_conflict("src\\lib.rs", "./src/lib.rs"));
        assert!(!owned_paths_conflict("src/a.rs", "src/b.rs"));
        assert!(!owned_paths_conflict("src/a.rs", "tests/a.rs"));
    }

    #[test]
    fn detect_conflicts_reports_worker_roles() {
        let spec = |role: &str, id: &str, owned: Vec<&str>| BatchTaskSpec {
            id: id.to_string(),
            role: role.to_string(),
            kind: "worker".to_string(),
            prompt: "x".to_string(),
            max_steps: 4,
            owned_paths: owned.into_iter().map(String::from).collect(),
        };
        let conflicted = vec![
            spec("Alpha", "w1", vec!["src/engine/mod.rs"]),
            spec("Beta", "w2", vec!["./src/engine/mod.rs"]),
        ];
        let msg = detect_conflicts(&conflicted).expect("conflit attendu");
        assert!(msg.contains("Conflit"));
        assert!(msg.contains("Alpha"));
        assert!(msg.contains("Beta"));

        let disjoint = vec![
            spec("Alpha", "w1", vec!["src/a.rs"]),
            spec("Beta", "w2", vec!["src/engine/mod.rs"]),
        ];
        assert!(detect_conflicts(&disjoint).is_none());
    }

    #[test]
    fn subagent_bus_snapshot_serializes_subagents_and_messages() {
        use earnest_subagent_bus::{SubagentBus, SubagentKind};
        let dir = std::env::temp_dir().join(format!("bus_{}", uuid::Uuid::new_v4()));
        let bus = SubagentBus::open(&dir).expect("ouverture bus");
        let rec = bus
            .register_subagent("proj:p", "R1", SubagentKind::Research, "m", "/w")
            .expect("enregistrement");
        bus.post_message("proj:p", "coordinator", &rec.id, "task", "x")
            .expect("message");

        let snap = snapshot_from_bus(&bus, "proj:p").expect("snapshot");
        assert_eq!(snap["status"], "ok");
        assert_eq!(snap["parent_run_id"], "proj:p");
        assert_eq!(snap["subagents"][0]["role"], "R1");
        assert_eq!(snap["subagents"][0]["kind"], "research");
        for key in ["summary", "tokens", "duration_ms"] {
            assert!(snap["subagents"][0].get(key).is_some(), "clé {key} absente");
        }
        assert_eq!(snap["messages"][0]["kind"], "task");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn should_abort_batch_reflects_cancellation() {
        assert!(!should_abort_batch(false));
        assert!(should_abort_batch(true));
    }

    #[test]
    fn worker_shadow_rel_is_dedicated_and_sanitized() {
        assert_eq!(worker_shadow_rel("sub-1"), ".ide/shadow_sub_sub-1");
        assert_eq!(worker_shadow_rel("sub/1"), ".ide/shadow_sub_sub_1");
        assert_ne!(worker_shadow_rel("sub-1"), worker_shadow_rel("sub-2"));
        assert_eq!(
            filter_paths_outside(
                &["src/a.rs".to_string()],
                &["src/a.rs".to_string(), "src/b.rs".to_string()]
            ),
            vec!["src/b.rs".to_string()]
        );
    }

    #[test]
    fn parent_run_id_for_project_is_shared_key() {
        assert_eq!(
            parent_run_id_for_project("earnest_ide_workspace"),
            "proj:earnest_ide_workspace"
        );
    }
}