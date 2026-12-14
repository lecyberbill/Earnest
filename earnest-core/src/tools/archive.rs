//! Outils d'archivage ZIP natifs (std + crate `zip` déjà présente).
//! Toute écriture est confinée et toute extraction est protégée du zip-slip.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub(crate) fn guard_path(raw: &str, must_exist: bool) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Chemin vide refusé".to_string());
    }
    let p = PathBuf::from(trimmed);
    if tool_guard::path::is_system_sensitive(&p) {
        return Err(tool_guard::error::GuardError::SystemPath {
            requested: trimmed.to_string(),
        }
        .to_string());
    }
    if must_exist && !p.exists() {
        return Err(format!("Chemin introuvable: {}", trimmed));
    }
    Ok(p)
}

/// Valide un nom d'entrée ZIP et renvoie son chemin relatif sûr.
/// Rejette : nom vide, chemin absolu, lecteur Windows, `..`, racine.
pub fn safe_relative_entry(name: &str) -> Result<PathBuf, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Entrée ZIP au nom vide refusée".to_string());
    }
    let normalized = trimmed.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err(format!("Entrée ZIP en chemin absolu refusée: '{}'", name));
    }
    if normalized.len() >= 2 && normalized.as_bytes()[1] == b':' {
        return Err(format!("Entrée ZIP avec lecteur Windows refusée: '{}'", name));
    }
    let mut out = PathBuf::new();
    for comp in Path::new(&normalized).components() {
        match comp {
            Component::Normal(seg) => out.push(seg),
            _ => {
                return Err(format!(
                    "Entrée ZIP dangereuse refusée (.. ou racine): '{}'",
                    name
                ));
            }
        }
    }
    if out.as_os_str().is_empty() {
        return Err(format!("Entrée ZIP sans composant valide: '{}'", name));
    }
    Ok(out)
}

fn collect_dir(dir: &Path, prefix: &str, items: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| format!("Lecture dossier '{}': {}", dir.display(), e))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    entries.sort();
    for p in entries {
        let Some(leaf) = p.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let entry_name = format!("{}/{}", prefix, leaf);
        if p.is_dir() {
            collect_dir(&p, &entry_name, items)?;
        } else if p.is_file() {
            items.push((entry_name, p));
        }
    }
    Ok(())
}

fn unique_name(used: &mut HashSet<String>, base: String) -> String {
    if used.insert(base.clone()) {
        return base;
    }
    let mut n = 1usize;
    loop {
        let candidate = format!("{}.{}", base, n);
        if used.insert(candidate.clone()) {
            return candidate;
        }
        n += 1;
    }
}

/// Compresse fichiers et/ou dossiers en préservant les chemins relatifs.
/// Renvoie `(taille_octets, nombre_entrées)`.
pub fn zip_create(source_paths: &[String], output_zip: &str) -> Result<(u64, usize), String> {
    if source_paths.is_empty() {
        return Err("zip_create: 'source_paths' ne peut pas être vide".to_string());
    }
    let out_path = guard_path(output_zip, false)?;
    if out_path.is_dir() {
        return Err(format!(
            "zip_create: '{}' est un dossier, un fichier .zip est attendu",
            out_path.display()
        ));
    }

    let mut items: Vec<(String, PathBuf)> = Vec::new();
    for raw in source_paths {
        let p = guard_path(raw, true)?;
        if p.is_file() {
            let leaf = p
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or_else(|| format!("zip_create: nom de fichier illisible '{}'", raw))?;
            items.push((leaf.to_string(), p));
        } else if p.is_dir() {
            let root = p
                .file_name()
                .and_then(|s| s.to_str())
                .map(str::to_string)
                .unwrap_or_else(|| "archive".to_string());
            collect_dir(&p, &root, &mut items)?;
        } else {
            return Err(format!("zip_create: type non supporté '{}'", raw));
        }
    }
    items.sort_by(|a, b| a.0.cmp(&b.0));

    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("create_dir_all: {}", e))?;
        }
    }
    let file = File::create(&out_path)
        .map_err(|e| format!("Création '{}': {}", out_path.display(), e))?;
    let mut zw = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut used: HashSet<String> = HashSet::new();

    for (name, src) in &items {
        let entry_name = unique_name(&mut used, name.clone());
        let content = fs::read(src).map_err(|e| format!("Lecture '{}': {}", src.display(), e))?;
        zw.start_file(&entry_name, opts)
            .map_err(|e| format!("zip start_file '{}': {}", entry_name, e))?;
        zw.write_all(&content)
            .map_err(|e| format!("zip write '{}': {}", entry_name, e))?;
    }
    zw.finish().map_err(|e| format!("zip finish: {}", e))?;
    let size = fs::metadata(&out_path).map_err(|e| format!("metadata: {}", e))?.len();
    Ok((size, items.len()))
}

/// Extrait une archive en bloquant tout zip-slip. Valide TOUS les noms
/// avant la moindre écriture. Renvoie `(fichiers_extraits, octets_écrits)`.
pub fn zip_extract(zip_path: &str, dest_dir: &str) -> Result<(usize, u64), String> {
    let src = guard_path(zip_path, true)?;
    let dest = guard_path(dest_dir, false)?;

    let file = File::open(&src).map_err(|e| format!("Ouverture '{}': {}", src.display(), e))?;
    let mut archive = ZipArchive::new(file).map_err(|e| format!("Archive ZIP invalide: {}", e))?;

    let mut planned: Vec<(PathBuf, bool)> = Vec::new();
    let count = archive.len();
    for i in 0..count {
        let entry = archive
            .by_index(i)
            .map_err(|e| format!("Entrée ZIP {}: {}", i, e))?;
        let name = entry.name().to_string();
        let rel = safe_relative_entry(&name)?;
        let is_dir = entry.is_dir() || name.ends_with('/');
        planned.push((rel, is_dir));
    }

    fs::create_dir_all(&dest)
        .map_err(|e| format!("create_dir_all '{}': {}", dest.display(), e))?;

    let mut files = 0usize;
    let mut bytes = 0u64;
    for (idx, (rel, is_dir)) in planned.iter().enumerate() {
        let target = dest.join(rel);
        if *is_dir {
            fs::create_dir_all(&target)
                .map_err(|e| format!("create_dir_all '{}': {}", target.display(), e))?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("create_dir_all '{}': {}", parent.display(), e))?;
        }
        let mut entry = archive
            .by_index(idx)
            .map_err(|e| format!("Entrée ZIP {}: {}", idx, e))?;
        let mut out = File::create(&target)
            .map_err(|e| format!("Création '{}': {}", target.display(), e))?;
        let n = std::io::copy(&mut entry, &mut out)
            .map_err(|e| format!("Copie '{}': {}", target.display(), e))?;
        files += 1;
        bytes += n;
    }
    Ok((files, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("earnest_zip_{}_{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn zip_roundtrip_file_and_folder() {
        let dir = tmp("rt");
        let file = dir.join("seul.txt");
        fs::write(&file, b"contenu-fichier").unwrap();
        let folder = dir.join("dossier");
        fs::create_dir_all(folder.join("nested")).unwrap();
        fs::write(folder.join("a.txt"), b"alpha").unwrap();
        fs::write(folder.join("nested").join("b.txt"), b"beta").unwrap();

        let zip_path = dir.join("out.zip");
        let (size, entries) = zip_create(
            &[
                file.to_string_lossy().to_string(),
                folder.to_string_lossy().to_string(),
            ],
            zip_path.to_str().unwrap(),
        )
        .unwrap();
        assert!(size > 0);
        assert_eq!(entries, 3, "1 fichier + 2 fichiers du dossier");

        let dest = dir.join("extract");
        let (files, bytes) = zip_extract(zip_path.to_str().unwrap(), dest.to_str().unwrap()).unwrap();
        assert_eq!(files, 3);
        assert!(bytes > 0);
        assert_eq!(fs::read(dest.join("seul.txt")).unwrap(), b"contenu-fichier");
        assert_eq!(fs::read(dest.join("dossier").join("a.txt")).unwrap(), b"alpha");
        assert_eq!(
            fs::read(dest.join("dossier").join("nested").join("b.txt")).unwrap(),
            b"beta"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn zip_slip_is_rejected() {
        assert!(safe_relative_entry("normal/fichier.txt").is_ok());
        assert!(safe_relative_entry("..").is_err());
        assert!(safe_relative_entry("a/../../evil.txt").is_err());
        assert!(safe_relative_entry("..\\evil.txt").is_err(), "bypass antislash Windows");
        assert!(safe_relative_entry("/etc/passwd").is_err());
        assert!(safe_relative_entry("C:/Windows/evil.dll").is_err());
        assert!(safe_relative_entry("").is_err());

        let dir = tmp("slip");
        let zip_path = dir.join("malicious.zip");
        {
            let f = File::create(&zip_path).unwrap();
            let mut zw = ZipWriter::new(f);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            zw.start_file("../evil.txt", opts).unwrap();
            zw.write_all(b"pwned").unwrap();
            zw.finish().unwrap();
        }

        let dest = dir.join("cible");
        let res = zip_extract(zip_path.to_str().unwrap(), dest.to_str().unwrap());
        assert!(res.is_err(), "archive malveillante doit être refusée");
        assert!(!dir.join("evil.txt").exists(), "aucun fichier hors du dossier cible");
        assert!(!dest.join("evil.txt").exists());

        let _ = fs::remove_dir_all(&dir);
    }
}