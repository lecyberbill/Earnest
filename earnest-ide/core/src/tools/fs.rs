use std::fs;
use std::path::{Path, PathBuf};
use serde_json::Value;

pub fn read_file(path_str: &str, start_line: Option<usize>, end_line: Option<usize>) -> Result<Value, String> {
    let path = PathBuf::from(path_str);
    if !path.exists() {
        return Err(format!("Fichier introuvable: {}", path_str));
    }

    let content = fs::read_to_string(&path)
        .map_err(|e| format!("Impossible de lire le fichier {}: {}", path_str, e))?;

    let lines: Vec<&str> = content.lines().collect();
    let total_lines = lines.len();

    let start = start_line.unwrap_or(1).max(1);
    let end = end_line.unwrap_or(total_lines).min(total_lines);

    if start > total_lines {
        return Ok(serde_json::json!({
            "path": path_str,
            "total_lines": total_lines,
            "lines": "",
            "truncated": false
        }));
    }

    let selected_lines: Vec<String> = lines[(start - 1)..end]
        .iter()
        .enumerate()
        .map(|(idx, line)| format!("{:4} | {}", start + idx, line))
        .collect();

    Ok(serde_json::json!({
        "path": path_str,
        "start_line": start,
        "end_line": end,
        "total_lines": total_lines,
        "content": selected_lines.join("\n")
    }))
}

pub fn write_file(path_str: &str, content: &str) -> Result<Value, String> {
    use std::io::Write;
    let path = PathBuf::from(path_str);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Erreur création répertoires parents: {}", e))?;
    }

    // Écriture atomique sécurisée : fichier temporaire .tmp -> flush -> rename
    let tmp_path = format!("{}.tmp.{}", path_str, &uuid::Uuid::new_v4().to_string().replace('-', "")[..6]);
    {
        let mut file = fs::File::create(&tmp_path)
            .map_err(|e| format!("Erreur création fichier temporaire {}: {}", tmp_path, e))?;
        file.write_all(content.as_bytes())
            .map_err(|e| format!("Erreur écriture dans fichier temporaire {}: {}", tmp_path, e))?;
        file.sync_all()
            .map_err(|e| format!("Erreur sync disque fichier {}: {}", tmp_path, e))?;
    }

    // Remplacement atomique du fichier de destination
    if let Err(err) = fs::rename(&tmp_path, &path) {
        // Fallback sous Windows si le fichier est verrouillé ou écriture directe
        if let Err(e2) = fs::write(&path, content) {
            fs::remove_file(&tmp_path).ok();
            return Err(format!("Erreur écriture finale fichier {}: {} (fallback: {})", path_str, err, e2));
        }
        fs::remove_file(&tmp_path).ok();
    }

    Ok(serde_json::json!({
        "status": "success",
        "path": path_str,
        "bytes_written": content.len()
    }))
}

pub fn edit_file(path_str: &str, target: &str, replacement: &str) -> Result<Value, String> {
    let path = PathBuf::from(path_str);
    if !path.exists() {
        return Err(format!("Fichier introuvable: {}", path_str));
    }

    let content = fs::read_to_string(&path)
        .map_err(|e| format!("Impossible de lire le fichier {}: {}", path_str, e))?;

    match atomic_patch::apply_patch(&content, target, replacement) {
        Ok(new_content) => {
            let diff = atomic_patch::generate_unified_diff(&content, &new_content);
            let tx = atomic_patch::Transaction::new().add_op(atomic_patch::PatchOperation {
                path: path.clone(),
                new_content: new_content.clone(),
            });
            match tx.commit() {
                atomic_patch::TransactionOutcome::Committed { .. } => Ok(serde_json::json!({
                    "status": "success",
                    "path": path_str,
                    "bytes_written": new_content.len(),
                    "diff_lines": diff.lines.len(),
                    "diff_preview": context_trimmer::truncate_tool_output(&diff.preview, 1_000)
                })),
                atomic_patch::TransactionOutcome::RolledBack { reason, .. } => {
                    Err(format!("Échec commit atomique ({}): {}", path_str, reason))
                }
            }
        }
        Err(match_res) => match match_res.status {
            atomic_patch::MatchStatus::Ambiguous => Err(format!(
                "Bloc 'target' ambigu dans '{}': {}",
                path_str,
                match_res.context.unwrap_or_else(|| "plusieurs occurrences".to_string())
            )),
            _ => Err(format!(
                "Le texte cible (target) est introuvable dans '{}'. {}",
                path_str,
                match_res.context.unwrap_or_default()
            )),
        },
    }
}

pub fn rename_file_or_dir(old_path_str: &str, new_path_str: &str) -> Result<Value, String> {
    let old_p = PathBuf::from(old_path_str);
    let new_p = PathBuf::from(new_path_str);
    if !old_p.exists() {
        return Err(format!("Chemin source introuvable: {}", old_path_str));
    }
    if let Some(parent) = new_p.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Erreur création répertoires cibles: {}", e))?;
    }
    fs::rename(&old_p, &new_p).map_err(|e| format!("Erreur renommage {} -> {}: {}", old_path_str, new_path_str, e))?;
    Ok(serde_json::json!({
        "status": "success",
        "old_path": old_path_str,
        "new_path": new_path_str
    }))
}

pub fn delete_file_or_dir(path_str: &str) -> Result<Value, String> {
    let path = PathBuf::from(path_str);
    if !path.exists() {
        return Err(format!("Fichier ou dossier introuvable: {}", path_str));
    }
    if path.is_dir() {
        fs::remove_dir_all(&path).map_err(|e| format!("Erreur suppression dossier {}: {}", path_str, e))?;
    } else {
        fs::remove_file(&path).map_err(|e| format!("Erreur suppression fichier {}: {}", path_str, e))?;
    }
    Ok(serde_json::json!({
        "status": "success",
        "deleted_path": path_str
    }))
}

pub fn create_directory(path_str: &str) -> Result<Value, String> {
    let path = PathBuf::from(path_str);
    fs::create_dir_all(&path).map_err(|e| format!("Erreur création dossier {}: {}", path_str, e))?;
    Ok(serde_json::json!({
        "status": "success",
        "path": path_str
    }))
}

const IGNORED_WALK_DIRS: &[&str] = &[".git", "target", "node_modules", ".next", "dist", "build"];

pub fn find_files_tool(
    root_str: &str,
    pattern: &str,
    max_results: usize,
) -> Result<Value, String> {
    let trimmed = root_str.trim();
    let root = Path::new(if trimmed.is_empty() { "." } else { trimmed });
    if tool_guard::path::is_system_sensitive(root) {
        return Err(format!("Chemin système interdit: {}", root_str));
    }
    if !root.exists() {
        return Err(format!("find_files '{}': chemin introuvable", root_str));
    }
    let pat_str = if pattern.trim().is_empty() { "**/*" } else { pattern.trim() };
    let glob = glob_ignore::GlobPattern::parse(pat_str)
        .map_err(|e| format!("find_files pattern invalide '{}': {}", pat_str, e))?;
    let limit = max_results.clamp(1, 300);
    let mut results = Vec::new();
    find_walk_ide(root, root, &glob, limit, &mut results);
    results.sort();
    Ok(serde_json::json!({
        "status": "ok",
        "root": root_str,
        "pattern": pat_str,
        "count": results.len(),
        "files": results
    }))
}

fn find_walk_ide(
    root: &Path,
    dir: &Path,
    glob: &glob_ignore::GlobPattern,
    limit: usize,
    results: &mut Vec<String>,
) {
    if results.len() >= limit {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        if results.len() >= limit {
            break;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if IGNORED_WALK_DIRS.contains(&name.as_str()) {
            continue;
        }
        let p = entry.path();
        if p.is_dir() {
            find_walk_ide(root, &p, glob, limit, results);
        } else if p.is_file() {
            let rel = p
                .strip_prefix(root)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            if glob.matches(&rel) || glob.matches(&name) {
                results.push(p.to_string_lossy().replace('\\', "/"));
            }
        }
    }
}

pub fn delete_file_tool(path_str: &str) -> Result<Value, String> {
    let trimmed = path_str.trim();
    if trimmed.is_empty() {
        return Err("Chemin vide refusé".to_string());
    }
    let p = Path::new(trimmed);
    if tool_guard::path::is_system_sensitive(p) {
        return Err(format!("Chemin système interdit: {}", trimmed));
    }
    if !p.exists() {
        return Err(format!("delete_file '{}': fichier introuvable", trimmed));
    }
    if p.is_dir() {
        return Err(format!(
            "delete_file '{}': suppression de dossier refusée par sécurité (fichier uniquement)",
            trimmed
        ));
    }
    let size = fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    fs::remove_file(p).map_err(|e| format!("delete_file '{}': {}", trimmed, e))?;
    Ok(serde_json::json!({
        "status": "ok",
        "path": trimmed,
        "deleted_bytes": size
    }))
}

pub fn move_file_tool(src_str: &str, dst_str: &str) -> Result<Value, String> {
    let src = Path::new(src_str.trim());
    let dst = Path::new(dst_str.trim());
    if src_str.trim().is_empty() || dst_str.trim().is_empty() {
        return Err("move_file: chemins source et destination requis".to_string());
    }
    if tool_guard::path::is_system_sensitive(src) || tool_guard::path::is_system_sensitive(dst) {
        return Err("move_file: chemin système interdit".to_string());
    }
    if !src.exists() {
        return Err(format!("move_file '{}': source introuvable", src_str));
    }
    if let Some(parent) = dst.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("move_file mkdir '{}': {}", parent.display(), e))?;
        }
    }
    if let Err(e) = fs::rename(src, dst) {
        if src.is_file() {
            fs::copy(src, dst).map_err(|ce| format!("move_file copy ({}) : {}", e, ce))?;
            fs::remove_file(src).map_err(|re| format!("move_file remove src: {}", re))?;
        } else {
            return Err(format!("move_file '{}' -> '{}': {}", src_str, dst_str, e));
        }
    }
    Ok(serde_json::json!({
        "status": "ok",
        "from": src_str,
        "to": dst_str
    }))
}


