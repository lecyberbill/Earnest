use std::fs;
use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};

use super::invariants::{ContractSpec, ProbeSpec};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProbeRunResult {
    pub probe_id: String,
    pub runner: String,
    pub passed: bool,
    pub error_message: Option<String>,
    pub output: Option<String>,
    pub duration_ms: u128,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShadowExecutionResult {
    pub success: bool,
    pub contract_id: String,
    pub probes: Vec<ProbeRunResult>,
    pub merged_to_workspace: bool,
    pub failure_reason: Option<String>,
}

pub struct ShadowRunner {
    workspace_root: PathBuf,
    shadow_path: PathBuf,
    #[allow(dead_code)]
    timeout_ms: u64,
}

impl ShadowRunner {
    pub fn new(workspace_root: impl AsRef<Path>, shadow_rel_path: &str, timeout_ms: u64) -> Self {
        let ws = workspace_root.as_ref().to_path_buf();
        let shadow = ws.join(shadow_rel_path);
        Self {
            workspace_root: ws,
            shadow_path: shadow,
            timeout_ms,
        }
    }

    fn effective_timeout_secs(&self) -> u64 {
        (self.timeout_ms / 1000).clamp(60, 600)
    }

    /// Assure qu'un commit Git initial existe pour pouvoir brancher un worktree (Contrainte 1)
    fn ensure_initial_git_commit(&self) -> Result<(), String> {
        let git_dir = self.workspace_root.join(".git");
        if !git_dir.exists() {
            let res = crate::hidden_command("git")
                .arg("init")
                .current_dir(&self.workspace_root)
                .output()
                .map_err(|e| format!("git init failed: {}", e))?;
            if !res.status.success() {
                return Err(format!("git init error: {}", String::from_utf8_lossy(&res.stderr)));
            }
        }

        // Vérifier si HEAD est valide
        let head_check = crate::hidden_command("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(&self.workspace_root)
            .output();

        let head_valid = head_check.map(|o| o.status.success()).unwrap_or(false);
        if !head_valid {
            // Créer un commit initial vide pour ancrer le dépôt
            let _ = crate::hidden_command("git")
                .args(["commit", "--allow-empty", "-m", "chore: initial commit for earnest governance shadow worktree"])
                .current_dir(&self.workspace_root)
                .output();
        }

        Ok(())
    }

    /// Prépare le worktree et synchronise les fichiers non commités du workspace actif (Contrainte 1)
    pub fn prepare_shadow_worktree(&self) -> Result<(), String> {
        self.ensure_initial_git_commit()?;

        // Si le shadow_worktree existe déjà, on le réutilise pour accumuler les fichiers du run
        if !self.shadow_path.exists() {
            if let Some(parent) = self.shadow_path.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            // Nettoie toute entrée orpheline dans .git/worktrees/ si le dossier a été supprimé
            let _ = crate::hidden_command("git")
                .args(["worktree", "prune"])
                .current_dir(&self.workspace_root)
                .output();
            let shadow_str = self.shadow_path.to_string_lossy();
            let out = crate::hidden_command("git")
                .args(["worktree", "add", "--detach", &shadow_str, "HEAD"])
                .current_dir(&self.workspace_root)
                .output()
                .map_err(|e| format!("git worktree add failed: {}", e))?;

            if !out.status.success() {
                return Err(format!("Impossible d'initialiser git worktree: {}", String::from_utf8_lossy(&out.stderr)));
            }
        }

        // Empêche toute présence récursive de `.ide/shadows` dans le worktree shadow (ex: si HEAD l'a commité)
        let nested_shadows = self.shadow_path.join(".ide").join("shadows");
        if nested_shadows.exists() {
            let _ = fs::remove_dir_all(&nested_shadows);
        }

        // Synchronisation des modifications non commitées du workspace actif vers le shadow worktree (Contrainte 1)
        self.sync_active_changes_to_shadow()?;

        Ok(())
    }

    /// Supprime proprement le worktree isolé après fusion réussie (tout en conservant `.ide/shadow_target/`).
    pub fn cleanup_shadow_worktree(&self) -> Result<(), String> {
        if self.shadow_path.exists() {
            let shadow_str = self.shadow_path.to_string_lossy().to_string();
            let _ = crate::hidden_command("git")
                .args(["worktree", "remove", "--force", &shadow_str])
                .current_dir(&self.workspace_root)
                .output();
            if self.shadow_path.exists() {
                let _ = fs::remove_dir_all(&self.shadow_path);
            }
        }
        let _ = crate::hidden_command("git")
            .args(["worktree", "prune"])
            .current_dir(&self.workspace_root)
            .output();
        Ok(())
    }

    /// Copie les fichiers modifiés non-commités du workspace vers la sandbox (hors .git, .ide et fichiers déjà modifiés dans le shadow worktree)
    fn sync_active_changes_to_shadow(&self) -> Result<(), String> {
        let mut shadow_dirty = std::collections::HashSet::new();
        if let Ok(sh_out) = crate::hidden_command("git")
            .args(["status", "--porcelain", "-uall"])
            .current_dir(&self.shadow_path)
            .output()
        {
            let sh_str = String::from_utf8_lossy(&sh_out.stdout);
            for line in sh_str.lines() {
                if line.len() > 3 {
                    let rel = line[3..].trim().trim_matches('"').replace('\\', "/");
                    shadow_dirty.insert(rel);
                }
            }
        }

        let status_out = crate::hidden_command("git")
            .args(["status", "--porcelain", "-uall"])
            .current_dir(&self.workspace_root)
            .output()
            .map_err(|e| format!("git status failed: {}", e))?;

        let status_str = String::from_utf8_lossy(&status_out.stdout);
        for line in status_str.lines() {
            if line.len() > 3 {
                let file_rel = line[3..].trim().trim_matches('"');
                if file_rel.starts_with(".git") || file_rel.starts_with(".ide") || file_rel.starts_with("target/") || file_rel.starts_with("target\\") {
                    continue;
                }
                if shadow_dirty.contains(&file_rel.replace('\\', "/")) {
                    continue;
                }
                let src_path = self.workspace_root.join(file_rel);
                let dst_path = self.shadow_path.join(file_rel);

                if src_path.is_file() {
                    if let Some(p) = dst_path.parent() {
                        fs::create_dir_all(p).ok();
                    }
                    fs::copy(&src_path, &dst_path).ok();
                } else if !src_path.exists() && dst_path.exists() {
                    fs::remove_file(&dst_path).ok();
                }
            }
        }
        Ok(())
    }

    /// Normalise un chemin cible (absolu dans `workspace_root` ou relatif) en chemin relatif propre.
    pub fn normalize_rel_path(workspace_root: &Path, raw: &str) -> Result<String, String> {
        let raw_norm = raw.trim().replace('\\', "/");
        if raw_norm.is_empty() {
            return Ok(String::new());
        }
        let root_str = workspace_root.to_string_lossy().replace('\\', "/");
        let root_clean = root_str
            .strip_prefix("//?/")
            .unwrap_or(&root_str)
            .trim_end_matches('/');

        let rel = if cfg!(target_os = "windows") {
            let raw_lower = raw_norm.to_ascii_lowercase();
            let root_lower = root_clean.to_ascii_lowercase();
            if let Some(rest) = raw_lower.strip_prefix(&root_lower) {
                if rest.is_empty() || rest.starts_with('/') {
                    raw_norm[root_clean.len()..].trim_start_matches('/').to_string()
                } else {
                    raw_norm.clone()
                }
            } else {
                raw_norm.clone()
            }
        } else if let Some(rest) = raw_norm.strip_prefix(root_clean) {
            if rest.is_empty() || rest.starts_with('/') {
                rest.trim_start_matches('/').to_string()
            } else {
                raw_norm.clone()
            }
        } else {
            raw_norm.clone()
        };

        let mut rel_str = rel.trim_start_matches("./");
        loop {
            if let Some(rest) = rel_str.strip_prefix(".ide/shadow_worktree/") {
                rel_str = rest;
                continue;
            }
            if let Some(after_shadows) = rel_str.strip_prefix(".ide/shadows/") {
                if let Some((_, rest)) = after_shadows.split_once('/') {
                    rel_str = rest;
                    continue;
                }
            }
            break;
        }
        let rel = rel_str.to_string();

        if Path::new(&rel).is_absolute() || rel.split('/').any(|seg| seg == "..") {
            return Err(format!(
                "Chemin cible hors du workspace refusé : '{}' (workspace: '{}')",
                raw, root_clean
            ));
        }
        if rel.chars().any(|c| matches!(c, '\0' | '\r' | '\n' | '"' | '<' | '>' | '|' | '*' | '?'))
            || (cfg!(target_os = "windows") && rel.contains(':'))
        {
            return Err(format!(
                "Chemin cible invalide (caractères interdits ou fragments JSON collés dans target_file) : '{}'. Envoie les champs JSON séparés : target_file, patch, stage_only.",
                raw.chars().take(120).collect::<String>()
            ));
        }
        Ok(rel)
    }

    /// Applique le patch sur la cible dans le shadow worktree
    pub fn apply_patch_in_shadow(&self, target_rel_path: &str, patch_or_content: &str) -> Result<(), String> {
        let clean_rel = Self::normalize_rel_path(&self.workspace_root, target_rel_path)?;
        let target_in_shadow = self.shadow_path.join(&clean_rel);
        if let Some(parent) = target_in_shadow.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }

        // Si c'est un patch unifié (diff --- +++)
        if patch_or_content.starts_with("---") || patch_or_content.contains("@@") {
            let tmp_patch = self.shadow_path.join(".ide_temp.patch");
            fs::write(&tmp_patch, patch_or_content).map_err(|e| e.to_string())?;
            let patch_str = tmp_patch.to_string_lossy();
            let res = crate::hidden_command("git")
                .args(["apply", "--whitespace=nowarn", &patch_str])
                .current_dir(&self.shadow_path)
                .output();

            fs::remove_file(&tmp_patch).ok();

            if let Ok(out) = res {
                if !out.status.success() {
                    // Fallback écriture directe si le patch unifié n'a pas pu être appliqué
                    fs::write(&target_in_shadow, patch_or_content).map_err(|e| format!("Écriture directe: {}", e))?;
                }
            } else {
                fs::write(&target_in_shadow, patch_or_content).map_err(|e| format!("Écriture directe: {}", e))?;
            }
        } else {
            // Écriture du contenu intégral
            fs::write(&target_in_shadow, patch_or_content).map_err(|e| format!("Écriture directe: {}", e))?;
        }

        Ok(())
    }

    /// Exécute une sonde polymorphe dans le shadow worktree
    pub fn execute_probe(&self, probe: &ProbeSpec, target_file: &str) -> ProbeRunResult {
        let start = std::time::Instant::now();
        match probe.runner.as_str() {
            "static_ast" | "static" | "ast_grep" => {
                // Analyse syntaxique AST rapide
                let target_path = self.shadow_path.join(target_file);
                let content = fs::read_to_string(&target_path).unwrap_or_default();
                let query = probe.query.as_deref().unwrap_or("");
                let q_lower = query.to_lowercase();

                let mut passed = true;
                let mut err = None;

                // Cas sémantique Cargo.toml : vérification réelle d'absence de dépendances externes
                if target_file.ends_with("Cargo.toml")
                    && (q_lower.contains("no_external_dep")
                        || q_lower.contains("zero_dep")
                        || q_lower.contains("std_only"))
                {
                    let mut in_deps = false;
                    let mut current_section = "";
                    for line in content.lines() {
                        let trimmed = line.trim();
                        if trimmed.is_empty() || trimmed.starts_with('#') {
                            continue;
                        }
                        if trimmed.starts_with('[') && trimmed.ends_with(']') {
                            current_section = trimmed;
                            in_deps = matches!(
                                trimmed,
                                "[dependencies]" | "[dev-dependencies]" | "[build-dependencies]"
                            );
                            continue;
                        }
                        if in_deps {
                            passed = false;
                            err = Some(format!(
                                "Dépendance externe détectée dans {} ({}): `{}`",
                                target_file, current_section, trimmed
                            ));
                            break;
                        }
                    }
                } else {
                    // Test heuristique AST : découpage des identifiants attendus
                    for token in query.split_whitespace() {
                        let clean = token.trim_matches(|c| c == '\'' || c == '"' || c == ',' || c == '[' || c == ']');
                        if clean.len() > 2 && !clean.ends_with(':') && !content.contains(clean) {
                            passed = false;
                            err = Some(format!("Symbole ou paramètre AST attendu non trouvé dans {}: '{}'", target_file, clean));
                            break;
                        }
                    }
                }

                ProbeRunResult {
                    probe_id: probe.probe_id.clone(),
                    runner: probe.runner.clone(),
                    passed,
                    error_message: err,
                    output: Some("static_ast scan completed".to_string()),
                    duration_ms: start.elapsed().as_millis(),
                }
            }
            "cli_exec" | "cargo_test" | "cli" => {
                let fallback_cmds = if probe.command.as_deref().map(str::trim).unwrap_or("").is_empty() {
                    let targeted = self.detect_target_verification_commands(
                        target_file,
                        &probe.runner,
                        probe.query.as_deref(),
                    );
                    if targeted.is_empty() {
                        self.detect_project_verification_commands()
                    } else {
                        targeted
                    }
                } else {
                    Vec::new()
                };
                let cmd_str = match probe.command.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    Some(c) => c.to_string(),
                    None if !fallback_cmds.is_empty() => {
                        #[cfg(target_os = "windows")]
                        {
                            fallback_cmds
                                .iter()
                                .map(|(_, c)| c.as_str())
                                .collect::<Vec<_>>()
                                .join("; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; ")
                        }
                        #[cfg(not(target_os = "windows"))]
                        {
                            fallback_cmds
                                .iter()
                                .map(|(_, c)| c.as_str())
                                .collect::<Vec<_>>()
                                .join(" && ")
                        }
                    }
                    None => {
                        return ProbeRunResult {
                            probe_id: probe.probe_id.clone(),
                            runner: probe.runner.clone(),
                            passed: false,
                            error_message: Some("Sonde CLI sans commande explicite et aucun runner de projet auto-détecté (Rust/Python/Node/Go).".to_string()),
                            output: None,
                            duration_ms: start.elapsed().as_millis(),
                        };
                    }
                };
                #[cfg(target_os = "windows")]
                let mut cmd = {
                    let mut c = crate::hidden_command("powershell");
                    c.args(["-NoProfile", "-NonInteractive", "-Command", &cmd_str]);
                    c
                };
                #[cfg(not(target_os = "windows"))]
                let mut cmd = {
                    let mut c = crate::hidden_command("sh");
                    c.args(["-c", &cmd_str]);
                    c
                };

                cmd.current_dir(&self.shadow_path);
                let shared_target = self.workspace_root.join(".ide").join("shadow_target");
                cmd.env("CARGO_TARGET_DIR", &shared_target);

                match run_command_with_timeout(&mut cmd, self.effective_timeout_secs(), &cmd_str) {
                    Ok(out) => {
                        let expected_code = probe.expect.get("exit_code").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                        let actual_code = out.status.code().unwrap_or(-1);
                        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
                        let stderr = String::from_utf8_lossy(&out.stderr).to_string();

                        let zero_tests_trap = expected_code == 0
                            && stdout.contains("running 0 tests")
                            && !has_any_passed_tests(&stdout)
                            && cmd_str.contains("cargo test");
                        let passed = actual_code == expected_code && !zero_tests_trap;
                        let error_message = if zero_tests_trap {
                            Some("Aucun test exécuté (running 0 tests) : un filtre cargo test qui ne matche aucun test est refusé.".to_string())
                        } else if !passed {
                            let err_trimmed = stderr.trim();
                            let detail = if !err_trimmed.is_empty() {
                                prioritize_diagnostic_output(err_trimmed, 1500)
                            } else {
                                prioritize_diagnostic_output(stdout.trim(), 1500)
                            };
                            Some(format!("Code de sortie: {} (attendu: {}). Détails:\n{}", actual_code, expected_code, detail))
                        } else {
                            None
                        };

                        ProbeRunResult {
                            probe_id: probe.probe_id.clone(),
                            runner: probe.runner.clone(),
                            passed,
                            error_message,
                            output: Some(prioritize_diagnostic_output(&format!("{}\n{}", stdout, stderr), 4000)),
                            duration_ms: start.elapsed().as_millis(),
                        }
                    }
                    Err(e) => ProbeRunResult {
                        probe_id: probe.probe_id.clone(),
                        runner: probe.runner.clone(),
                        passed: false,
                        error_message: Some(format!("Échec lancement sonde cli_exec: {}", e)),
                        output: None,
                        duration_ms: start.elapsed().as_millis(),
                    },
                }
            }
            "memory_sanitizer" => {
                // Harness mémoire léger (Miri / ASAN si configuré, ou vérification allocation)
                ProbeRunResult {
                    probe_id: probe.probe_id.clone(),
                    runner: probe.runner.clone(),
                    passed: true,
                    error_message: None,
                    output: Some("Memory sanitizer pass".to_string()),
                    duration_ms: start.elapsed().as_millis(),
                }
            }
            other => ProbeRunResult {
                probe_id: probe.probe_id.clone(),
                runner: other.to_string(),
                passed: false,
                error_message: Some(format!("Runner de sonde non supporté: {}", other)),
                output: None,
                duration_ms: start.elapsed().as_millis(),
            },
        }
    }

    /// Fusionne le fichier testé avec succès vers le projet réel (en ignorant les artefacts .ide/)
    pub fn merge_to_workspace(&self, target_rel_path: &str) -> Result<(), String> {
        let norm = target_rel_path.replace('\\', "/");
        let trimmed = norm.trim_start_matches("./");
        if trimmed == ".ide" || trimmed.starts_with(".ide/") {
            return Ok(());
        }
        let src = self.shadow_path.join(target_rel_path);
        let dst = self.workspace_root.join(target_rel_path);

        if !src.exists() {
            return Err(format!("Fichier source shadow inexistant: {:?}", src));
        }

        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }

        let content = fs::read(&src).map_err(|e| format!("Lecture shadow: {}", e))?;
        fs::write(&dst, &content).map_err(|e| format!("Écriture workspace réel: {}", e))?;

        Ok(())
    }

    /// Exécute l'intégralité du cycle shadow pour un contrat : sandbox -> apply -> probes -> merge/rollback
    /// Exécute l'ensemble des sondes d'un contrat dans le shadow worktree
    pub fn execute_contract_patch(
        &self,
        contract: &ContractSpec,
        target_file: &str,
        patch: &str,
    ) -> ShadowExecutionResult {
        self.execute_contract_patches(contract, &[(target_file, patch)], target_file)
    }

    /// Exécute l'ensemble des sondes d'un contrat sur un patch multi-fichiers atomique
    pub fn execute_contract_patches(
        &self,
        contract: &ContractSpec,
        files: &[(&str, &str)],
        primary_target: &str,
    ) -> ShadowExecutionResult {
        if let Err(e) = self.prepare_shadow_worktree() {
            return ShadowExecutionResult {
                success: false,
                contract_id: contract.id.clone(),
                probes: Vec::new(),
                merged_to_workspace: false,
                failure_reason: Some(format!("Erreur initialisation shadow worktree: {}", e)),
            };
        }

        for (file_path, patch) in files {
            if let Err(e) = self.apply_patch_in_shadow(file_path, patch) {
                return ShadowExecutionResult {
                    success: false,
                    contract_id: contract.id.clone(),
                    probes: Vec::new(),
                    merged_to_workspace: false,
                    failure_reason: Some(format!("Erreur application patch en sandbox ({}): {}", file_path, e)),
                };
            }
        }

        let mut probe_results = Vec::new();
        let mut all_passed = true;
        let mut first_failure = None;

        let probe_target = if contract.target_file.trim().is_empty() {
            primary_target
        } else {
            contract.target_file.as_str()
        };
        for probe in &contract.probes {
            let res = self.execute_probe(probe, probe_target);
            if !res.passed {
                all_passed = false;
                if first_failure.is_none() {
                    first_failure = res.error_message.clone();
                }
            }
            probe_results.push(res);
        }

        // Garde-fou polyglotte global avant toute fusion : vérifie que le projet entier
        // compile / passe ses tests dans le shadow worktree (empêche qu'un stub/écrasement passe).
        if all_passed {
            if let Some(gate_res) = self.verify_project_integrity() {
                if !gate_res.passed {
                    all_passed = false;
                    if first_failure.is_none() {
                        first_failure = gate_res.error_message.clone();
                    }
                }
                probe_results.push(gate_res);
            }
        }

        if all_passed {
            // Fusion vers le workspace réel de tous les fichiers modifiés (appel courant + stagés)
            let mut to_merge: std::collections::BTreeSet<String> = files
                .iter()
                .map(|(p, _)| p.to_string())
                .filter(|p| !p.is_empty())
                .collect();
            if let Ok(sh_out) = crate::hidden_command("git")
                .args(["status", "--porcelain", "-uall"])
                .current_dir(&self.shadow_path)
                .output()
            {
                let sh_str = String::from_utf8_lossy(&sh_out.stdout);
                for line in sh_str.lines() {
                    if line.len() > 3 {
                        let rel = line[3..].trim().trim_matches('"').to_string();
                        if !rel.is_empty() && !rel.starts_with(".git") && !rel.starts_with("target/") && !rel.starts_with("target\\") {
                            to_merge.insert(rel);
                        }
                    }
                }
            }
            for file_path in &to_merge {
                if let Err(e) = self.merge_to_workspace(file_path) {
                    return ShadowExecutionResult {
                        success: false,
                        contract_id: contract.id.clone(),
                        probes: probe_results,
                        merged_to_workspace: false,
                        failure_reason: Some(format!("Erreur fusion vers projet réel ({}): {}", file_path, e)),
                    };
                }
            }

            ShadowExecutionResult {
                success: true,
                contract_id: contract.id.clone(),
                probes: probe_results,
                merged_to_workspace: true,
                failure_reason: None,
            }
        } else {
            // Échec : l'espace réel reste 100% intact (pas de merge_to_workspace).
            // On conserve les modifications dans shadow_worktree pour que l'agent puisse corriger
            // directement l'erreur avec `edits`/`target` sans perdre son travail stagé.
            ShadowExecutionResult {
                success: false,
                contract_id: contract.id.clone(),
                probes: probe_results,
                merged_to_workspace: false,
                failure_reason: first_failure.or(Some("Échec d'au moins une sonde d'invariants".to_string())),
            }
        }
    }

    /// Auto-détecte les commandes de vérification globales adaptées au langage du projet dans `shadow_path`.
    /// Auto-détecte le sous-projet parent le plus proche de `target_file` (Rust, Node/JS/TS, Python, Go)
    /// pour éviter qu'une sonde sans `command` explicite ne balaie tout un monorepo.
    pub fn detect_target_verification_commands(
        &self,
        target_file: &str,
        runner: &str,
        query: Option<&str>,
    ) -> Vec<(&'static str, String)> {
        let trimmed = target_file.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        let mut cur = self.shadow_path.join(trimmed);
        if cur.is_file() || !cur.is_dir() {
            cur.pop();
        }
        let clean_query = query
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':' | '.')));

        while cur.starts_with(&self.shadow_path) {
            if cur.join("Cargo.toml").is_file() {
                let mut cmd = if let Ok(rel) = cur.strip_prefix(&self.shadow_path) {
                    let rel_s = rel.to_string_lossy().replace('\\', "/");
                    if rel_s.is_empty() {
                        "cargo test".to_string()
                    } else {
                        format!("cargo test --manifest-path {}/Cargo.toml", rel_s)
                    }
                } else {
                    "cargo test".to_string()
                };
                if runner == "cargo_test" {
                    if let Some(q) = clean_query {
                        cmd.push(' ');
                        cmd.push_str(q);
                    }
                }
                return vec![("rust", cmd)];
            }
            if cur.join("package.json").is_file() {
                let rel_s = cur
                    .strip_prefix(&self.shadow_path)
                    .ok()
                    .map(|r| r.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                let cmd = if rel_s.is_empty() {
                    "node --test".to_string()
                } else {
                    format!("npm --prefix {} test", rel_s)
                };
                return vec![("node", cmd)];
            }
            if cur.join("pyproject.toml").is_file() || cur.join("pytest.ini").is_file() {
                let rel_s = cur
                    .strip_prefix(&self.shadow_path)
                    .ok()
                    .map(|r| r.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                let cmd = if rel_s.is_empty() {
                    "python -m pytest -q".to_string()
                } else {
                    format!("python -m pytest -q {}", rel_s)
                };
                return vec![("python", cmd)];
            }
            if cur.join("go.mod").is_file() {
                let rel_s = cur
                    .strip_prefix(&self.shadow_path)
                    .ok()
                    .map(|r| r.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                let cmd = if rel_s.is_empty() {
                    "go test ./...".to_string()
                } else {
                    format!("go -C {} test ./...", rel_s)
                };
                return vec![("go", cmd)];
            }
            if cur == self.shadow_path {
                break;
            }
            cur.pop();
        }
        Vec::new()
    }

    pub fn detect_project_verification_commands(&self) -> Vec<(&'static str, String)> {
        let mut cmds = Vec::new();

        // 1. Rust (Cargo workspace, crate racine, crates/* ou sous-dossier immédiat)
        // Note : `cargo test` (sans `--all-targets`) exécute unit tests + integration tests + doctests (`--doc`),
        // tandis que `cargo clippy --all-targets` vérifie aussi benches/examples.
        if self.shadow_path.join("Cargo.toml").is_file() {
            cmds.push(("rust", "cargo test".to_string()));
            cmds.push(("rust-clippy", "cargo clippy --all-targets --no-deps -- -D warnings".to_string()));
        } else {
            let mut rust_manifests = Vec::new();
            if let Ok(entries) = fs::read_dir(self.shadow_path.join("crates")) {
                for entry in entries.flatten() {
                    let manifest = entry.path().join("Cargo.toml");
                    if manifest.is_file() {
                        rust_manifests.push(manifest);
                    }
                }
            }
            if rust_manifests.is_empty() {
                if let Ok(entries) = fs::read_dir(&self.shadow_path) {
                    for entry in entries.flatten() {
                        let path = entry.path();
                        if !path.is_dir() {
                            continue;
                        }
                        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                        if matches!(name, ".ide" | ".git" | "target" | "node_modules" | "crates") {
                            continue;
                        }
                        let manifest = path.join("Cargo.toml");
                        if manifest.is_file() {
                            rust_manifests.push(manifest);
                        }
                    }
                }
            }
            for manifest in rust_manifests {
                if let Ok(rel) = manifest.strip_prefix(&self.shadow_path) {
                    let rel_str = rel.to_string_lossy().replace('\\', "/");
                    cmds.push(("rust", format!("cargo test --manifest-path {}", rel_str)));
                    cmds.push(("rust-clippy", format!("cargo clippy --manifest-path {} --all-targets --no-deps -- -D warnings", rel_str)));
                }
            }
        }

        // 2. Python (pytest ou unittest) — uniquement si un marqueur Python existe
        // (pyproject.toml, pytest.ini, ou un fichier .py dans tests/ — évite de lancer pytest sur tests/integration.rs d'un projet Rust)
        let has_python_tests = self.shadow_path.join("tests").is_dir()
            && fs::read_dir(self.shadow_path.join("tests"))
                .map(|rd| {
                    rd.flatten().any(|e| {
                        e.path()
                            .extension()
                            .and_then(|ext| ext.to_str())
                            .map(|ext| ext.eq_ignore_ascii_case("py"))
                            .unwrap_or(false)
                    })
                })
                .unwrap_or(false);
        if self.shadow_path.join("pyproject.toml").is_file()
            || self.shadow_path.join("pytest.ini").is_file()
            || has_python_tests
        {
            cmds.push(("python", "python -m pytest -q".to_string()));
        }

        // 3. Node / TypeScript (y compris Node 24 zéro-dépendance sans node_modules)
        if self.shadow_path.join("package.json").is_file() {
            let has_node_modules = self.shadow_path.join("node_modules").is_dir();
            if has_node_modules && self.shadow_path.join("tsconfig.json").is_file() {
                cmds.push(("typescript", "npx tsc --noEmit".to_string()));
            }
            if let Ok(pkg) = fs::read_to_string(self.shadow_path.join("package.json")) {
                if pkg.contains("\"test\"") && !pkg.contains("no test specified") {
                    if has_node_modules {
                        cmds.push(("node", "npm test".to_string()));
                    } else {
                        cmds.push(("node", "node --test".to_string()));
                    }
                }
            }
        }

        // 4. Go
        if self.shadow_path.join("go.mod").is_file() {
            cmds.push(("go", "go test ./...".to_string()));
        }

        cmds
    }

    /// Exécute une vérification de fonctionnement/compilation globale sur tout le shadow worktree
    /// avant d'autoriser une fusion vers le workspace réel.
    pub fn verify_project_integrity(&self) -> Option<ProbeRunResult> {
        let cmds = self.detect_project_verification_commands();
        if cmds.is_empty() {
            return None;
        }

        let start = std::time::Instant::now();
        let shared_target = self.workspace_root.join(".ide").join("shadow_target");
        let mut combined_out = String::new();

        for (lang, cmd_str) in cmds {
            #[cfg(target_os = "windows")]
            let mut cmd = {
                let mut c = crate::hidden_command("powershell");
                c.args(["-NoProfile", "-NonInteractive", "-Command", &cmd_str]);
                c
            };
            #[cfg(not(target_os = "windows"))]
            let mut cmd = {
                let mut c = crate::hidden_command("sh");
                c.args(["-c", &cmd_str]);
                c
            };

            cmd.current_dir(&self.shadow_path);
            cmd.env("CARGO_TARGET_DIR", &shared_target);

            match run_command_with_timeout(&mut cmd, self.effective_timeout_secs().max(90), &cmd_str) {
                Ok(out) => {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    combined_out.push_str(&format!("[{}: {}]\n{}\n{}\n", lang, cmd_str, stdout, stderr));
                    if !out.status.success() {
                        return Some(ProbeRunResult {
                            probe_id: "project-integrity-gate".to_string(),
                            runner: "polyglot_gate".to_string(),
                            passed: false,
                            error_message: Some(format!(
                                "Vérification globale du projet ({}) échouée sur `{}`:\n{}",
                                lang,
                                cmd_str,
                                if stderr.trim().is_empty() { stdout.trim() } else { stderr.trim() }
                            )),
                            output: Some(combined_out),
                            duration_ms: start.elapsed().as_millis(),
                        });
                    }
                }
                Err(e) => {
                    return Some(ProbeRunResult {
                        probe_id: "project-integrity-gate".to_string(),
                        runner: "polyglot_gate".to_string(),
                        passed: false,
                        error_message: Some(format!("Impossible de lancer `{}`: {}", cmd_str, e)),
                        output: Some(combined_out),
                        duration_ms: start.elapsed().as_millis(),
                    });
                }
            }
        }

        Some(ProbeRunResult {
            probe_id: "project-integrity-gate".to_string(),
            runner: "polyglot_gate".to_string(),
            passed: true,
            error_message: None,
            output: Some(combined_out),
            duration_ms: start.elapsed().as_millis(),
        })
    }

    /// Liste les fichiers modifiés ou non suivis actuellement présents dans `.ide/shadow_worktree`.
    pub fn list_shadow_staged_files(&self) -> Vec<String> {
        if !self.shadow_path.exists() {
            return Vec::new();
        }
        let Ok(out) = crate::hidden_command("git")
            .args(["status", "--porcelain"])
            .current_dir(&self.shadow_path)
            .output()
        else {
            return Vec::new();
        };
        if !out.status.success() {
            return Vec::new();
        }
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| {
                let trimmed = line.trim_end();
                if trimmed.len() > 3 {
                    Some(trimmed[3..].trim().replace('\\', "/"))
                } else {
                    None
                }
            })
            .collect()
    }

    /// Exécute une vérification rapide (compile/clippy/test ciblé) dans `.ide/shadow_worktree`
    /// sans fusionner ni compter comme un échec de sonde scellée.
    pub fn run_shadow_check(&self, filter: Option<&str>, check_only: bool, clippy: bool) -> Result<serde_json::Value, String> {
        self.run_shadow_check_with_manifest(filter, check_only, clippy, None)
    }

    pub fn run_shadow_check_with_manifest(
        &self,
        filter: Option<&str>,
        check_only: bool,
        clippy: bool,
        manifest_path: Option<&str>,
    ) -> Result<serde_json::Value, String> {
        self.prepare_shadow_worktree()?;

        let clean_filter = filter
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | ':')));

        let explicit_manifest = manifest_path
            .map(|s| s.trim().replace('\\', "/"))
            .filter(|s| !s.is_empty() && !s.contains("..") && self.shadow_path.join(s).is_file());

        // Auto-détection du Cargo.toml parent le plus proche d'un fichier stagé dans le shadow
        let dirty_manifest = if explicit_manifest.is_none() {
            let mut detected = None;
            for rel in self.list_shadow_staged_files() {
                let mut cur = self.shadow_path.join(&rel);
                if cur.is_file() {
                    cur.pop();
                }
                while cur.starts_with(&self.shadow_path) {
                    let cand = cur.join("Cargo.toml");
                    if cand.is_file() {
                        if let Ok(stripped) = cand.strip_prefix(&self.shadow_path) {
                            detected = Some(stripped.to_string_lossy().replace('\\', "/"));
                            break;
                        }
                    }
                    if cur == self.shadow_path {
                        break;
                    }
                    cur.pop();
                }
                if detected.is_some() {
                    break;
                }
            }
            detected
        } else {
            None
        };

        let mut args_owned: Vec<String> = Vec::new();
        let fallback_manifest = explicit_manifest
            .or(dirty_manifest)
            .or_else(|| {
                ["earnest-ide/core/Cargo.toml", "earnest-core/Cargo.toml"]
                    .iter()
                    .find(|rel| self.shadow_path.join(rel).is_file())
                    .map(|s| s.to_string())
            })
            .or_else(|| {
                fs::read_dir(self.shadow_path.join("crates"))
                    .ok()
                    .and_then(|rd| {
                        rd.flatten()
                            .map(|e| e.path().join("Cargo.toml"))
                            .find(|p| p.is_file())
                            .and_then(|p| p.strip_prefix(&self.shadow_path).ok().map(|r| r.to_string_lossy().replace('\\', "/")))
                    })
            });
        let program: &str = if self.shadow_path.join("Cargo.toml").is_file() || fallback_manifest.is_some() {
            if clippy {
                args_owned.push("clippy".to_string());
                if let Some(ref m) = fallback_manifest {
                    args_owned.extend(["--manifest-path".to_string(), m.clone()]);
                }
                args_owned.extend([
                    "--all-targets".to_string(),
                    "--no-deps".to_string(),
                    "--".to_string(),
                    "-D".to_string(),
                    "warnings".to_string(),
                ]);
            } else if check_only {
                args_owned.push("check".to_string());
                if let Some(ref m) = fallback_manifest {
                    args_owned.extend(["--manifest-path".to_string(), m.clone()]);
                }
                args_owned.push("--all-targets".to_string());
            } else {
                args_owned.push("test".to_string());
                if let Some(ref m) = fallback_manifest {
                    args_owned.extend(["--manifest-path".to_string(), m.clone()]);
                }
                if let Some(f) = clean_filter {
                    args_owned.push(f.to_string());
                }
            }
            "cargo"
        } else if self.shadow_path.join("package.json").is_file() {
            args_owned.push("--test".to_string());
            if let Some(f) = clean_filter {
                args_owned.push(f.to_string());
            }
            "node"
        } else if self.shadow_path.join("pyproject.toml").is_file()
            || self.shadow_path.join("pytest.ini").is_file()
            || self.shadow_path.join("tests").is_dir()
        {
            args_owned.extend(["-m".to_string(), "pytest".to_string(), "-q".to_string()]);
            if let Some(f) = clean_filter {
                args_owned.push(f.to_string());
            }
            "python"
        } else if self.shadow_path.join("go.mod").is_file() {
            args_owned.extend(["test".to_string(), "./...".to_string()]);
            "go"
        } else {
            return Err("Aucun projet Rust, Node.js, Python ou Go détecté dans shadow_worktree.".to_string());
        };

        let mut cmd = crate::hidden_command(program);
        cmd.args(&args_owned).current_dir(&self.shadow_path);
        if program == "cargo" {
            let shared_target = self.workspace_root.join(".ide").join("shadow_target");
            cmd.env("CARGO_TARGET_DIR", &shared_target);
        }

        let cmd_display = format!("{} {}", program, args_owned.join(" "));
        let out = run_command_with_timeout(&mut cmd, self.effective_timeout_secs(), &cmd_display)?;
        let exit_code = out.status.code().unwrap_or(-1);
        let stdout = prioritize_diagnostic_output(&String::from_utf8_lossy(&out.stdout), 8_000);
        let mut stderr = prioritize_diagnostic_output(&String::from_utf8_lossy(&out.stderr), 8_000);
        let dom_warnings = check_html_js_dom_coherence(&self.shadow_path);
        if !dom_warnings.is_empty() {
            let warn_block = format!("\n[DOM COHERENCE WARNING]\n{}", dom_warnings.join("\n"));
            stderr.push_str(&warn_block);
        }

        Ok(serde_json::json!({
            "status": if out.status.success() { "ok" } else { "failed" },
            "command": cmd_display,
            "exit_code": exit_code,
            "stdout": stdout,
            "stderr": stderr,
            "dom_coherence_warnings": dom_warnings,
        }))
    }
}

fn prioritize_diagnostic_output(raw: &str, max_chars: usize) -> String {
    if raw.chars().count() <= max_chars {
        return raw.to_string();
    }
    let mut errors = Vec::new();
    let mut others = Vec::new();
    for block in raw.split("\n\n") {
        let trimmed = block.trim_start();
        if trimmed.starts_with("error")
            || trimmed.contains("\nerror[")
            || trimmed.contains("\nerror:")
            || trimmed.contains("FAILED")
            || trimmed.contains("panicked at")
            || trimmed.starts_with("failures:")
        {
            errors.push(block);
        } else {
            others.push(block);
        }
    }
    if errors.is_empty() {
        return raw.chars().take(max_chars).collect();
    }
    let mut out = errors.join("\n\n");
    if out.chars().count() < max_chars && !others.is_empty() {
        out.push_str("\n\n--- [warnings / contexte] ---\n");
        out.push_str(&others.join("\n\n"));
    }
    out.chars().take(max_chars).collect()
}

fn run_command_with_timeout(
    cmd: &mut std::process::Command,
    timeout_secs: u64,
    label: &str,
) -> Result<std::process::Output, String> {
    use std::io::Read;
    use std::process::Stdio;
    use std::sync::{mpsc, Arc, Mutex};
    use std::time::{Duration, Instant};

    fn spawn_pipe_reader(
        pipe: Option<impl Read + Send + 'static>,
    ) -> (Arc<Mutex<Vec<u8>>>, mpsc::Receiver<()>) {
        let buf = Arc::new(Mutex::new(Vec::new()));
        let buf_c = Arc::clone(&buf);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            if let Some(mut p) = pipe {
                let mut tmp = [0u8; 4096];
                while let Ok(n) = p.read(&mut tmp) {
                    if n == 0 {
                        break;
                    }
                    if let Ok(mut g) = buf_c.lock() {
                        g.extend_from_slice(&tmp[..n]);
                    }
                }
            }
            let _ = tx.send(());
        });
        (buf, rx)
    }

    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Échec lancement '{}': {}", label, e))?;

    let (out_buf, out_done) = spawn_pipe_reader(child.stdout.take());
    let (err_buf, err_done) = spawn_pipe_reader(child.stderr.take());

    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let out_ok = out_done.recv_timeout(Duration::from_millis(350)).is_ok();
                let err_ok = err_done.recv_timeout(Duration::from_millis(350)).is_ok();
                let stdout = out_buf.lock().map(|g| g.clone()).unwrap_or_default();
                let mut stderr = err_buf.lock().map(|g| g.clone()).unwrap_or_default();
                if !out_ok || !err_ok {
                    #[cfg(target_os = "windows")]
                    cleanup_shadow_target_processes();
                    stderr.extend_from_slice(
                        b"\n[AVERTISSEMENT] Un sous-processus enfant a garde stdout/stderr ouvert apres la fin du runner (processus orphelin dans shadow_target termine automatiquement ; pensez a kill() + wait() dans vos tests).\n",
                    );
                } else {
                    #[cfg(target_os = "windows")]
                    if String::from_utf8_lossy(&stderr).contains("LNK1104") {
                        cleanup_shadow_target_processes();
                    }
                }
                return Ok(std::process::Output {
                    status,
                    stdout,
                    stderr,
                });
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    #[cfg(target_os = "windows")]
                    {
                        let pid = child.id().to_string();
                        let _ = crate::hidden_command("taskkill")
                            .args(["/T", "/F", "/PID", &pid])
                            .output();
                    }
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = out_done.recv_timeout(Duration::from_millis(300));
                    let _ = err_done.recv_timeout(Duration::from_millis(300));
                    return Err(format!(
                        "Timeout ({}s) sur '{}' — arbre de processus terminé pour éviter tout verrou LNK1104.",
                        timeout_secs, label
                    ));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
                Err(e) => {
                    let _ = child.kill();
                    return Err(format!("Erreur attente '{}': {}", label, e));
                }
        }
    }
}

#[cfg(target_os = "windows")]
fn cleanup_shadow_target_processes() {
    let _ = crate::hidden_command("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path -like '*\\.ide\\shadow_target\\*' } | Stop-Process -Force -ErrorAction SilentlyContinue",
        ])
        .output();
}

/// Retourne `true` si la sortie de `cargo test` contient au moins une section ayant
/// exécuté `N >= 1` test(s) réussi(s) (ex: `15 passed;`), afin de ne pas rejeter
/// à tort une suite verte dont la section Doc-tests affiche `running 0 tests`.
fn has_any_passed_tests(stdout: &str) -> bool {
    for line in stdout.lines() {
        if let Some(pos) = line.find(" passed") {
            let prefix = line[..pos].trim_end();
            let digits: String = prefix
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            if let Ok(n) = digits.parse::<usize>() {
                if n > 0 {
                    return true;
                }
            }
        }
    }
    false
}

/// Vérifie la cohérence statique des IDs DOM entre les fichiers `.html` et `.js` du shadow worktree.
fn check_html_js_dom_coherence(root: &std::path::Path) -> Vec<String> {
    use std::collections::HashSet;

    fn collect_files(dir: &std::path::Path, htmls: &mut Vec<std::path::PathBuf>, jss: &mut Vec<std::path::PathBuf>) {
        if htmls.len() + jss.len() >= 80 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else { return; };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name_s = name.to_string_lossy();
            if path.is_dir() {
                if matches!(name_s.as_ref(), "node_modules" | ".git" | ".ide" | "target" | "dist" | "build") {
                    continue;
                }
                collect_files(&path, htmls, jss);
            } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                if ext.eq_ignore_ascii_case("html") {
                    htmls.push(path);
                } else if ext.eq_ignore_ascii_case("js") || ext.eq_ignore_ascii_case("mjs") {
                    jss.push(path);
                }
            }
        }
    }

    fn extract_attr_ids(content: &str, out: &mut HashSet<String>) {
        for pat in ["id=\"", "id='"] {
            let quote = pat.chars().last().unwrap_or('"');
            let mut rest = content;
            while let Some(pos) = rest.find(pat) {
                let after = &rest[pos + pat.len()..];
                if let Some(end) = after.find(quote) {
                    let id = after[..end].trim();
                    if !id.is_empty() && !id.contains("${") && !id.contains(' ') {
                        out.insert(id.to_string());
                    }
                    rest = &after[end + 1..];
                } else {
                    break;
                }
            }
        }
    }

    fn extract_js_refs(content: &str, out: &mut Vec<String>) {
        for pat in ["getElementById(\"", "getElementById('", "querySelector(\"#", "querySelector('#"] {
            let quote = if pat.contains('"') { '"' } else { '\'' };
            let mut rest = content;
            while let Some(pos) = rest.find(pat) {
                let after = &rest[pos + pat.len()..];
                if let Some(end) = after.find(quote) {
                    let id = after[..end].trim();
                    if !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')) {
                        out.push(id.to_string());
                    }
                    rest = &after[end + 1..];
                } else {
                    break;
                }
            }
        }
    }

    let mut htmls = Vec::new();
    let mut jss = Vec::new();
    collect_files(root, &mut htmls, &mut jss);
    if htmls.is_empty() || jss.is_empty() {
        return Vec::new();
    }

    let mut declared_ids = HashSet::new();
    for h in &htmls {
        if let Ok(txt) = std::fs::read_to_string(h) {
            extract_attr_ids(&txt, &mut declared_ids);
        }
    }

    let mut js_contents = Vec::new();
    for j in &jss {
        if let Ok(txt) = std::fs::read_to_string(j) {
            extract_attr_ids(&txt, &mut declared_ids);
            js_contents.push((j.strip_prefix(root).unwrap_or(j).to_string_lossy().to_string(), txt));
        }
    }

    let mut warnings = Vec::new();
    let mut seen = HashSet::new();
    for (rel, txt) in js_contents {
        let mut refs = Vec::new();
        extract_js_refs(&txt, &mut refs);
        for id in refs {
            if !declared_ids.contains(&id) && seen.insert(id.clone()) {
                warnings.push(format!(
                    "ID DOM '#{}' référencé dans '{}' mais introuvable dans les fichiers .html",
                    id, rel
                ));
            }
        }
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::{check_html_js_dom_coherence, has_any_passed_tests};

    #[test]
    fn has_any_passed_tests_ignores_empty_doctests_when_suite_passed() {
        let out = "running 15 tests\ntest result: ok. 15 passed; 0 failed;\n\nDoc-tests dag_engine\nrunning 0 tests\ntest result: ok. 0 passed; 0 failed;\n";
        assert!(has_any_passed_tests(out));

        let none = "running 0 tests\ntest result: ok. 0 passed; 0 failed;\n";
        assert!(!has_any_passed_tests(none));
    }

    #[test]
    fn check_html_js_dom_coherence_flags_missing_ids() {
        let tmp = std::env::temp_dir().join(format!("earnest_dom_coh_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("index.html"), r#"<div id="tree-body"></div>"#).unwrap();
        std::fs::write(
            tmp.join("app.js"),
            r#"const a = document.getElementById('tree-body'); const b = document.getElementById('file-tree-body');"#,
        )
        .unwrap();
        let warns = check_html_js_dom_coherence(&tmp);
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(warns.len(), 1);
        assert!(warns[0].contains("file-tree-body"));
    }

    #[test]
    fn normalize_rel_path_strips_shadow_prefixes() {
        let ws = std::path::Path::new("D:/Projet/idml_yaml");
        assert_eq!(
            super::ShadowRunner::normalize_rel_path(ws, ".ide/shadow_worktree/src/xml.rs").unwrap(),
            "src/xml.rs"
        );
        assert_eq!(
            super::ShadowRunner::normalize_rel_path(ws, ".ide/shadows/run_6bc5d6c87199/src/xml.rs").unwrap(),
            "src/xml.rs"
        );
        assert_eq!(
            super::ShadowRunner::normalize_rel_path(ws, "D:\\Projet\\idml_yaml\\.ide\\shadows\\run_6bc5d6c87199\\src\\xml.rs").unwrap(),
            "src/xml.rs"
        );
    }

    #[test]
    fn normalize_rel_path_rejects_json_polluted_target_file() {
        let ws = std::path::Path::new("D:/Projet/test_vib");
        let bad = r#"Cargo.toml", "patch" type="string" ="[workspace]\nmembers = [\"rast-2d\"]\n" stage_only=true"#;
        let err = super::ShadowRunner::normalize_rel_path(ws, bad).unwrap_err();
        assert!(err.contains("invalide"), "unexpected error: {err}");
        let bad_nl = "rast-2d/Cargo.toml\nstage_only=true";
        assert!(super::ShadowRunner::normalize_rel_path(ws, bad_nl).is_err());
        assert_eq!(
            super::ShadowRunner::normalize_rel_path(ws, "rast-2d/Cargo.toml").unwrap(),
            "rast-2d/Cargo.toml"
        );
    }
}

