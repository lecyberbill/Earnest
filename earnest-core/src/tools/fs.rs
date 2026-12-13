use serde_json::{json, Value};
use std::fs;
use std::path::Path;

const IGNORED_DIRS: &[&str] = &[".git", "target", "node_modules", ".next", "dist", "build"];

fn guard_path(raw: &str) -> Result<&Path, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Chemin vide refusé".to_string());
    }
    let p = Path::new(trimmed);
    if tool_guard::path::is_system_sensitive(p) {
        return Err(tool_guard::error::GuardError::SystemPath {
            requested: trimmed.to_string(),
        }
        .to_string());
    }
    Ok(p)
}

pub fn read_file_tool(
    path_str: &str,
    start_line: Option<usize>,
    end_line: Option<usize>,
) -> Result<Value, String> {
    let p = guard_path(path_str)?;
    let content = fs::read_to_string(p).map_err(|e| format!("read_file '{}': {}", path_str, e))?;
    let lines: Vec<&str> = content.lines().collect();
    let total = lines.len();
    let start = start_line.unwrap_or(1).max(1);
    let max_end = (start + 399).min(total);
    let end = end_line.unwrap_or(max_end).min(max_end);
    let mut out = String::new();
    if start <= end && start <= total {
        for idx in start..=end {
            out.push_str(&format!("{}: {}\n", idx, lines[idx - 1]));
        }
    }
    Ok(json!({
        "status": "ok",
        "path": path_str,
        "start_line": start,
        "end_line": end,
        "total_lines": total,
        "truncated": end < total && end_line.is_none(),
        "content": out
    }))
}

pub fn edit_file_tool(path_str: &str, target: &str, replacement: &str) -> Result<Value, String> {
    let p = guard_path(path_str)?;
    let source = fs::read_to_string(p).map_err(|e| format!("edit_file '{}': {}", path_str, e))?;
    let lines_before = source.lines().count();
    let patched = atomic_patch::apply_patch(&source, target, replacement).map_err(|mr| {
        format!(
            "edit_file '{}' ({:?}): {}",
            path_str,
            mr.status,
            mr.context.unwrap_or_else(|| "bloc cible introuvable".to_string())
        )
    })?;
    let lines_after = patched.lines().count();
    fs::write(p, &patched).map_err(|e| format!("edit_file write '{}': {}", path_str, e))?;
    Ok(json!({
        "status": "ok",
        "path": path_str,
        "lines_before": lines_before,
        "lines_after": lines_after
    }))
}

pub fn edit_file_multi_tool(path_str: &str, edits: &[(String, String)]) -> Result<Value, String> {
    if edits.is_empty() {
        return Err(format!("edit_file '{}': le tableau 'edits' est vide.", path_str));
    }
    let p = guard_path(path_str)?;
    let source = fs::read_to_string(p).map_err(|e| format!("edit_file '{}': {}", path_str, e))?;
    let lines_before = source.lines().count();

    let mut missing = Vec::new();
    for (idx, (target, _)) in edits.iter().enumerate() {
        if target.is_empty() {
            missing.push(format!("edit[{}]: target vide", idx));
        } else if !source.contains(target.as_str()) {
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

    let mut patched = source;
    for (idx, (target, replacement)) in edits.iter().enumerate() {
        if !patched.contains(target.as_str()) {
            return Err(format!(
                "edit_file '{}': chevauchement détecté à edit[{}], aucune modification appliquée.",
                path_str, idx
            ));
        }
        patched = patched.replacen(target.as_str(), replacement.as_str(), 1);
    }

    let lines_after = patched.lines().count();
    fs::write(p, &patched).map_err(|e| format!("edit_file write '{}': {}", path_str, e))?;
    Ok(json!({
        "status": "ok",
        "path": path_str,
        "edits_applied": edits.len(),
        "lines_before": lines_before,
        "lines_after": lines_after
    }))
}

pub fn write_file_tool(path_str: &str, content: &str, append: bool) -> Result<Value, String> {
    if path_str.trim().is_empty() {
        return Err("write_file: chemin vide.".to_string());
    }
    let p = guard_path(path_str)?;
    if let Some(parent) = p.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("write_file mkdir '{}': {}", parent.display(), e))?;
        }
    }
    let final_bytes = if append {
        use std::io::Write;
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(p)
            .map_err(|e| format!("write_file open '{}': {}", path_str, e))?;
        f.write_all(content.as_bytes())
            .map_err(|e| format!("write_file append '{}': {}", path_str, e))?;
        f.metadata()
            .map_err(|e| format!("write_file stat '{}': {}", path_str, e))?
            .len()
    } else {
        fs::write(p, content).map_err(|e| format!("write_file '{}': {}", path_str, e))?;
        content.len() as u64
    };
    Ok(json!({
        "status": "ok",
        "path": path_str,
        "append": append,
        "bytes": final_bytes
    }))
}

pub fn list_dir_tool(path_str: &str, max_entries: usize) -> Result<Value, String> {
    let p = guard_path(path_str)?;
    let rd = fs::read_dir(p).map_err(|e| format!("list_dir '{}': {}", path_str, e))?;
    let mut entries = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if IGNORED_DIRS.contains(&name.as_str()) {
            continue;
        }
        let meta = entry.metadata().ok();
        let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        entries.push((is_dir, name, size));
    }
    entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let total = entries.len();
    let items: Vec<Value> = entries
        .into_iter()
        .take(max_entries.clamp(1, 200))
        .map(|(is_dir, name, size)| {
            json!({
                "name": name,
                "kind": if is_dir { "dir" } else { "file" },
                "size": size
            })
        })
        .collect();
    Ok(json!({
        "status": "ok",
        "path": path_str,
        "total": total,
        "entries": items
    }))
}

pub fn grep_search_tool(
    query: &str,
    path_str: &str,
    max_results: usize,
    case_sensitive: bool,
) -> Result<Value, String> {
    if query.trim().is_empty() {
        return Err("grep_search: query vide".to_string());
    }
    let root = guard_path(path_str)?;
    let needle = if case_sensitive {
        query.to_string()
    } else {
        query.to_lowercase()
    };
    let mut matches = Vec::new();
    let limit = max_results.clamp(1, 100);
    grep_walk(root, &needle, case_sensitive, limit, &mut matches);
    Ok(json!({
        "status": "ok",
        "query": query,
        "count": matches.len(),
        "matches": matches
    }))
}

fn grep_walk(
    dir: &Path,
    needle: &str,
    case_sensitive: bool,
    limit: usize,
    matches: &mut Vec<Value>,
) {
    if matches.len() >= limit {
        return;
    }
    if dir.is_file() {
        grep_file(dir, needle, case_sensitive, limit, matches);
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        if matches.len() >= limit {
            break;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if IGNORED_DIRS.contains(&name.as_str()) {
            continue;
        }
        let p = entry.path();
        if p.is_dir() {
            grep_walk(&p, needle, case_sensitive, limit, matches);
        } else if p.is_file() {
            grep_file(&p, needle, case_sensitive, limit, matches);
        }
    }
}

fn grep_file(
    path: &Path,
    needle: &str,
    case_sensitive: bool,
    limit: usize,
    matches: &mut Vec<Value>,
) {
    let Ok(meta) = fs::metadata(path) else { return };
    if meta.len() > 1_048_576 {
        return;
    }
    let Ok(text) = fs::read_to_string(path) else { return };
    for (idx, line) in text.lines().enumerate() {
        let hit = if case_sensitive {
            line.contains(needle)
        } else {
            line.to_lowercase().contains(needle)
        };
        if hit {
            let snippet: String = line.chars().take(240).collect();
            matches.push(json!({
                "file": path.to_string_lossy().replace('\\', "/"),
                "line": idx + 1,
                "text": snippet.trim_end()
            }));
            if matches.len() >= limit {
                break;
            }
        }
    }
}

pub fn find_files_tool(
    root_str: &str,
    pattern: &str,
    max_results: usize,
) -> Result<Value, String> {
    let root = guard_path(root_str)?;
    if !root.exists() {
        return Err(format!("find_files '{}': chemin introuvable", root_str));
    }
    let pat_str = if pattern.trim().is_empty() { "**/*" } else { pattern.trim() };
    let glob = glob_ignore::GlobPattern::parse(pat_str)
        .map_err(|e| format!("find_files pattern invalide '{}': {}", pat_str, e))?;
    let limit = max_results.clamp(1, 300);
    let mut results = Vec::new();
    find_walk(root, root, &glob, limit, &mut results);
    results.sort();
    Ok(json!({
        "status": "ok",
        "root": root_str,
        "pattern": pat_str,
        "count": results.len(),
        "files": results
    }))
}

fn find_walk(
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
        if IGNORED_DIRS.contains(&name.as_str()) {
            continue;
        }
        let p = entry.path();
        if p.is_dir() {
            find_walk(root, &p, glob, limit, results);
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
    let p = guard_path(path_str)?;
    if !p.exists() {
        return Err(format!("delete_file '{}': fichier introuvable", path_str));
    }
    if p.is_dir() {
        return Err(format!(
            "delete_file '{}': suppression de dossier refusée par sécurité (fichier uniquement)",
            path_str
        ));
    }
    let size = fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    fs::remove_file(p).map_err(|e| format!("delete_file '{}': {}", path_str, e))?;
    Ok(json!({
        "status": "ok",
        "path": path_str,
        "deleted_bytes": size
    }))
}

pub fn move_file_tool(src_str: &str, dst_str: &str) -> Result<Value, String> {
    let src = guard_path(src_str)?;
    let dst = guard_path(dst_str)?;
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
    Ok(json!({
        "status": "ok",
        "from": src_str,
        "to": dst_str
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_move_and_delete_file_lifecycle() {
        let dir = std::env::temp_dir().join(format!("earnest_fs_test_{}", uuid::Uuid::new_v4()));
        let sub = dir.join("sub");
        fs::create_dir_all(&sub).unwrap();
        let f1 = sub.join("alpha.rs");
        fs::write(&f1, "fn main() {}").unwrap();

        let found = find_files_tool(&dir.to_string_lossy(), "**/*.rs", 50).unwrap();
        assert_eq!(found["count"], 1);

        let moved = dir.join("beta.rs");
        let mv = move_file_tool(&f1.to_string_lossy(), &moved.to_string_lossy()).unwrap();
        assert_eq!(mv["status"], "ok");
        assert!(!f1.exists());
        assert!(moved.exists());

        let del = delete_file_tool(&moved.to_string_lossy()).unwrap();
        assert_eq!(del["deleted_bytes"], 12);
        assert!(!moved.exists());

        assert!(delete_file_tool(&dir.to_string_lossy()).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_file_and_edit_file_multi_are_atomic() {
        let dir = std::env::temp_dir().join(format!("earnest_fs_multi_{}", uuid::Uuid::new_v4()));
        let file = dir.join("nested").join("sample.txt");
        let file_s = file.to_string_lossy().to_string();

        let w = write_file_tool(&file_s, "alpha\nbeta\ngamma\n", false).unwrap();
        assert_eq!(w["status"], "ok");
        assert_eq!(w["append"], false);

        let a = write_file_tool(&file_s, "delta\n", true).unwrap();
        assert_eq!(a["append"], true);

        let fail = edit_file_multi_tool(
            &file_s,
            &[
                ("alpha".to_string(), "ALPHA".to_string()),
                ("MISSING".to_string(), "NOPE".to_string()),
            ],
        );
        assert!(fail.is_err());
        assert!(fs::read_to_string(&file).unwrap().starts_with("alpha\n"));

        let ok = edit_file_multi_tool(
            &file_s,
            &[
                ("alpha".to_string(), "ALPHA".to_string()),
                ("gamma".to_string(), "GAMMA".to_string()),
            ],
        )
        .unwrap();
        assert_eq!(ok["edits_applied"], 2);
        let content = fs::read_to_string(&file).unwrap();
        assert_eq!(content, "ALPHA\nbeta\nGAMMA\ndelta\n");

        let _ = fs::remove_dir_all(&dir);
    }
}
