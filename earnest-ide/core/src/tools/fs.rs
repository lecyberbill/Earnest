use serde_json::json;
use std::fs;
use std::path::PathBuf;
use serde_json::Value;

/// Lit un fichier texte en renvoyant les lignes numérotées (1-based, inclusif).
/// Bornes inversées (start_line > end_line) => erreur explicite.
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
    let end = end_line.unwrap_or(total_lines.max(1)).min(total_lines.max(1));
    if start > end {
        return Err(format!(
            "read_file '{}': bornes invalides (start_line={} > end_line={}).",
            path_str, start, end
        ));
    }
    if total_lines == 0 || start > total_lines {
        return Ok(json!({
            "path": path_str,
            "total_lines": total_lines,
            "lines": "",
            "content": ""
        }));
    }
    let slice: Vec<String> = lines[(start - 1)..end]
        .iter()
        .enumerate()
        .map(|(i, l)| format!("{:>6} | {}", start + i, l))
        .collect();
    Ok(json!({
        "path": path_str,
        "total_lines": total_lines,
        "start_line": start,
        "end_line": end,
        "lines": slice.join("\n"),
        "content": lines[(start - 1)..end].join("\n")
    }))
}

/// Écrit (crée ou remplace) un fichier texte avec son contenu complet.
pub fn write_file(path_str: &str, content: &str) -> Result<Value, String> {
    let path = PathBuf::from(path_str);
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Impossible de créer le dossier {}: {}", parent.display(), e))?;
        }
    }
    fs::write(&path, content)
        .map_err(|e| format!("Impossible d'écrire {}: {}", path_str, e))?;
    Ok(json!({
        "status": "ok",
        "path": path_str,
        "bytes": content.len()
    }))
}

/// Remplace le premier bloc `target` par `replacement` dans le fichier.
pub fn edit_file(path_str: &str, target: &str, replacement: &str) -> Result<Value, String> {
    let path = PathBuf::from(path_str);
    let content = fs::read_to_string(&path)
        .map_err(|e| format!("Impossible de lire {}: {}", path_str, e))?;
    if !content.contains(target) {
        return Err(format!("edit_file '{}': bloc cible introuvable dans le fichier.", path_str));
    }
    let updated = content.replacen(target, replacement, 1);
    fs::write(&path, &updated)
        .map_err(|e| format!("Impossible d'écrire {}: {}", path_str, e))?;
    Ok(json!({
        "status": "ok",
        "path": path_str,
        "bytes": updated.len()
    }))
}

/// Applique plusieurs remplacements `(target, replacement)` de manière atomique
/// (tout ou rien : si un seul bloc cible est introuvable, le fichier n'est pas modifié).
pub fn edit_file_multi(path_str: &str, edits: &[(String, String)]) -> Result<Value, String> {
    if edits.is_empty() {
        return Err(format!("edit_file '{}': le tableau 'edits' est vide.", path_str));
    }
    let path = PathBuf::from(path_str);
    let content = fs::read_to_string(&path)
        .map_err(|e| format!("Impossible de lire {}: {}", path_str, e))?;

    let mut missing = Vec::new();
    for (idx, (target, _)) in edits.iter().enumerate() {
        if target.is_empty() {
            missing.push(format!("edit[{}]: target vide", idx));
        } else if !content.contains(target.as_str()) {
            missing.push(format!("edit[{}]: bloc cible introuvable", idx));
        }
    }
    if !missing.is_empty() {
        return Err(format!(
            "edit_file '{}': aucune modification appliquée ({}).",
            path_str,
            missing.join("; ")
        ));
    }

    let mut updated = content;
    for (target, replacement) in edits {
        if !updated.contains(target.as_str()) {
            return Err(format!(
                "edit_file '{}': chevauchement détecté entre éditions, aucune modification appliquée.",
                path_str
            ));
        }
        updated = updated.replacen(target.as_str(), replacement.as_str(), 1);
    }

    fs::write(&path, &updated)
        .map_err(|e| format!("Impossible d'écrire {}: {}", path_str, e))?;
    Ok(json!({
        "status": "ok",
        "path": path_str,
        "edits_applied": edits.len(),
        "bytes": updated.len()
    }))
}

/// Renomme ou déplace un fichier/dossier.
pub fn rename_file_or_dir(old_path_str: &str, new_path_str: &str) -> Result<Value, String> {
    let old = PathBuf::from(old_path_str);
    let new = PathBuf::from(new_path_str);
    if !old.exists() {
        return Err(format!("Chemin introuvable: {}", old_path_str));
    }
    fs::rename(&old, &new)
        .map_err(|e| format!("rename '{}' -> '{}': {}", old_path_str, new_path_str, e))?;
    Ok(json!({ "status": "ok", "from": old_path_str, "to": new_path_str }))
}

/// Supprime un fichier ou un dossier (récursif).
pub fn delete_file_or_dir(path_str: &str) -> Result<Value, String> {
    let path = PathBuf::from(path_str);
    if !path.exists() {
        return Err(format!("Chemin introuvable: {}", path_str));
    }
    if path.is_dir() {
        fs::remove_dir_all(&path)
            .map_err(|e| format!("remove_dir_all '{}': {}", path_str, e))?;
    } else {
        fs::remove_file(&path)
            .map_err(|e| format!("remove_file '{}': {}", path_str, e))?;
    }
    Ok(json!({ "status": "ok", "path": path_str }))
}

/// Crée un dossier (récursif).
pub fn create_directory(path_str: &str) -> Result<Value, String> {
    let path = PathBuf::from(path_str);
    fs::create_dir_all(&path)
        .map_err(|e| format!("create_dir_all '{}': {}", path_str, e))?;
    Ok(json!({ "status": "ok", "path": path_str }))
}

/// Correspondance glob simple : `*` dans un segment, `**` sur plusieurs segments.
fn glob_match(pattern: &str, rel: &str) -> bool {
    let pat_parts: Vec<&str> = pattern.split('/').filter(|s| !s.is_empty()).collect();
    let file_parts: Vec<&str> = rel.split('/').filter(|s| !s.is_empty() && *s != ".").collect();
    matches_parts(&pat_parts, &file_parts)
}

fn matches_parts(pat: &[&str], file: &[&str]) -> bool {
    if pat.is_empty() {
        return file.is_empty();
    }
    if pat[0] == "**" {
        // `**` consomme 0..n segments
        for i in 0..=file.len() {
            if matches_parts(&pat[1..], &file[i..]) {
                return true;
            }
        }
        false
    } else if file.is_empty() {
        false
    } else {
        segment_match(pat[0], file[0]) && matches_parts(&pat[1..], &file[1..])
    }
}

fn segment_match(pat: &str, seg: &str) -> bool {
    if !pat.contains('*') {
        return pat == seg;
    }
    // `*` en milieu de segment
    let parts: Vec<&str> = pat.split('*').collect();
    let mut rest = seg;
    for (i, p) in parts.iter().enumerate() {
        if i == 0 {
            if !rest.starts_with(p) {
                return false;
            }
            rest = &rest[p.len()..];
        } else if i == parts.len() - 1 {
            if !rest.ends_with(p) {
                return false;
            }
            return true;
        } else if let Some(pos) = rest.find(p) {
            rest = &rest[pos + p.len()..];
        } else {
            return false;
        }
    }
    true
}

/// Recherche de fichiers par motif glob sous `path` (ignore .git/target/node_modules).
pub fn find_files_tool(path: &str, pattern: &str, max_results: usize) -> Result<Value, String> {
    let root = PathBuf::from(path);
    if !root.exists() {
        return Err(format!("Chemin introuvable: {}", path));
    }
    let mut hits: Vec<String> = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(dir) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if p.is_dir() {
                if name == ".git" || name == "target" || name == "node_modules" {
                    continue;
                }
                stack.push(p);
            } else {
                let rel = p
                    .strip_prefix(&root)
                    .unwrap_or(p.as_path())
                    .to_string_lossy()
                    .replace('\\', "/");
                if glob_match(pattern, &rel) {
                    hits.push(rel);
                    if hits.len() >= max_results {
                        break;
                    }
                }
            }
        }
        if hits.len() >= max_results {
            break;
        }
    }
    hits.sort();
    Ok(json!({ "status": "ok", "pattern": pattern, "count": hits.len(), "files": hits }))
}

/// Supprime un fichier unique (erreur si dossier).
pub fn delete_file_tool(path_str: &str) -> Result<Value, String> {
    let path = PathBuf::from(path_str);
    if !path.exists() {
        return Err(format!("Chemin introuvable: {}", path_str));
    }
    if path.is_dir() {
        return Err(format!("'{}' est un dossier (utiliser delete_file_or_dir).", path_str));
    }
    fs::remove_file(&path)
        .map_err(|e| format!("remove_file '{}': {}", path_str, e))?;
    Ok(json!({ "status": "ok", "path": path_str }))
}

/// Déplace/renomme src -> dst.
pub fn move_file_tool(src_str: &str, dst_str: &str) -> Result<Value, String> {
    rename_file_or_dir(src_str, dst_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_file_rejects_inverted_bounds() {
        let dir = std::env::temp_dir().join("earnest_fs_test_inverted");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let f = dir.join("sample.txt");
        fs::write(&f, "a\nb\nc\n").unwrap();
        let p = f.to_string_lossy().to_string();

        let err = read_file(&p, Some(3), Some(1)).unwrap_err();
        assert!(err.contains("bornes invalides"), "got: {}", err);
        assert!(err.contains("start_line=3"), "got: {}", err);
        assert!(err.contains("end_line=1"), "got: {}", err);

        // Bornes valides : OK
        let ok = read_file(&p, Some(2), Some(3)).unwrap();
        assert_eq!(ok["total_lines"], 3);
        assert!(ok["content"].as_str().unwrap().contains('b'));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn edit_file_multi_applies_atomically_and_rejects_missing_target() {
        let dir = std::env::temp_dir().join("earnest_fs_test_multi_edit");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let f = dir.join("multi.txt");
        fs::write(&f, "alpha\nbeta\ngamma\n").unwrap();
        let p = f.to_string_lossy().to_string();

        // Échec atomique si une cible manque
        let err = edit_file_multi(
            &p,
            &[
                ("alpha".to_string(), "ALPHA".to_string()),
                ("absent".to_string(), "X".to_string()),
            ],
        )
        .unwrap_err();
        assert!(err.contains("edit[1]"), "got: {}", err);
        assert_eq!(fs::read_to_string(&f).unwrap(), "alpha\nbeta\ngamma\n");

        // Succès atomique sur plusieurs éditions
        let res = edit_file_multi(
            &p,
            &[
                ("alpha".to_string(), "ALPHA".to_string()),
                ("gamma".to_string(), "GAMMA".to_string()),
            ],
        )
        .unwrap();
        assert_eq!(res["edits_applied"], 2);
        assert_eq!(fs::read_to_string(&f).unwrap(), "ALPHA\nbeta\nGAMMA\n");

        let _ = fs::remove_dir_all(&dir);
    }
}