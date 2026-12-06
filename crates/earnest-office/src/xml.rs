use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// Supprime les caractères de contrôle invalides en XML 1.0 et échappe `& < > " '`.
pub fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        let code = ch as u32;
        let valid = code == 0x9
            || code == 0xA
            || code == 0xD
            || (0x20..=0xD7FF).contains(&code)
            || (0xE000..=0xFFFD).contains(&code)
            || (0x10000..=0x10FFFF).contains(&code);
        if !valid {
            continue;
        }
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Écrit une archive OpenXML (.docx / .xlsx / .pptx) avec entrées binaires.
pub fn write_zip_bytes(path: &Path, entries: &[(&str, &[u8])]) -> Result<u64, String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("create_dir_all: {}", e))?;
        }
    }
    let file = File::create(path).map_err(|e| format!("create file '{}': {}", path.display(), e))?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    for (name, content) in entries {
        zip.start_file(*name, opts)
            .map_err(|e| format!("zip start_file '{}': {}", name, e))?;
        zip.write_all(content)
            .map_err(|e| format!("zip write '{}': {}", name, e))?;
    }
    zip.finish().map_err(|e| format!("zip finish: {}", e))?;
    let meta = fs::metadata(path).map_err(|e| format!("metadata: {}", e))?;
    Ok(meta.len())
}

/// Écrit une archive OpenXML (.docx / .xlsx / .pptx) à partir de chaînes XML.
pub fn write_zip_entries(path: &Path, entries: &[(&str, String)]) -> Result<u64, String> {
    let refs: Vec<(&str, &[u8])> = entries.iter().map(|(n, s)| (*n, s.as_bytes())).collect();
    write_zip_bytes(path, &refs)
}
