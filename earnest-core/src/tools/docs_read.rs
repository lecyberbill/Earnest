use std::fs;
use std::io::Read;
use std::path::Path;
use flate2::read::ZlibDecoder;
use serde_json::{json, Value};

use crate::llm::client::ChatMessage;
use crate::llm::router::LLMRouter;

fn guard_doc_path(raw: &str) -> Result<&Path, String> {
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
    if !p.exists() {
        return Err(format!("Fichier introuvable: {}", trimmed));
    }
    Ok(p)
}

fn truncate_chars(s: &str, max_chars: usize) -> (String, bool) {
    let limit = max_chars.clamp(500, 50_000);
    let mut count = 0usize;
    for (idx, _) in s.char_indices() {
        if count == limit {
            return (s[..idx].to_string(), true);
        }
        count += 1;
    }
    (s.to_string(), false)
}

fn decode_pdf_literal(raw: &[u8]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'\\' && i + 1 < raw.len() {
            i += 1;
            match raw[i] {
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                b'b' => out.push('\x08'),
                b'f' => out.push('\x0c'),
                b'(' | b')' | b'\\' => out.push(raw[i] as char),
                b'0'..=b'7' => {
                    let mut oct = (raw[i] - b'0') as u32;
                    for _ in 0..2 {
                        if i + 1 < raw.len() && (b'0'..=b'7').contains(&raw[i + 1]) {
                            i += 1;
                            oct = oct * 8 + (raw[i] - b'0') as u32;
                        } else {
                            break;
                        }
                    }
                    if let Some(ch) = char::from_u32(oct) {
                        out.push(ch);
                    }
                }
                other => out.push(other as char),
            }
        } else {
            out.push(raw[i] as char);
        }
        i += 1;
    }
    out
}

fn decode_pdf_hex(hex_bytes: &[u8]) -> String {
    let cleaned: Vec<u8> = hex_bytes
        .iter()
        .copied()
        .filter(|b| b.is_ascii_hexdigit())
        .collect();
    let mut bytes = Vec::with_capacity(cleaned.len() / 2 + 1);
    let mut i = 0;
    while i < cleaned.len() {
        let hi = (cleaned[i] as char).to_digit(16).unwrap_or(0) as u8;
        let lo = if i + 1 < cleaned.len() {
            (cleaned[i + 1] as char).to_digit(16).unwrap_or(0) as u8
        } else {
            0
        };
        bytes.push((hi << 4) | lo);
        i += 2;
    }
    if bytes.starts_with(&[0xFE, 0xFF]) && bytes.len() >= 4 {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        bytes.iter().map(|&b| b as char).collect()
    }
}

fn extract_text_from_pdf_stream(stream: &[u8], out: &mut String) {
    let text = String::from_utf8_lossy(stream);
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut in_bt = false;
    while i < bytes.len() {
        if !in_bt {
            if bytes[i..].starts_with(b"BT")
                && (i == 0 || bytes[i - 1].is_ascii_whitespace())
                && (i + 2 >= bytes.len() || bytes[i + 2].is_ascii_whitespace())
            {
                in_bt = true;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if bytes[i..].starts_with(b"ET")
            && (i == 0 || bytes[i - 1].is_ascii_whitespace())
            && (i + 2 >= bytes.len() || bytes[i + 2].is_ascii_whitespace())
        {
            in_bt = false;
            if !out.ends_with('\n') {
                out.push('\n');
            }
            i += 2;
            continue;
        }
        if bytes[i] == b'(' {
            i += 1;
            let start = i;
            let mut depth = 1usize;
            while i < bytes.len() && depth > 0 {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'(' {
                    depth += 1;
                } else if bytes[i] == b')' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                i += 1;
            }
            let end = i.min(bytes.len());
            out.push_str(&decode_pdf_literal(&bytes[start..end]));
            if i < bytes.len() {
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'<' && i + 1 < bytes.len() && bytes[i + 1] != b'<' {
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i] != b'>' {
                i += 1;
            }
            let decoded = decode_pdf_hex(&bytes[start..i.min(bytes.len())]);
            out.push_str(&decoded);
            if i < bytes.len() {
                i += 1;
            }
            continue;
        }
        if bytes[i..].starts_with(b"T*") || bytes[i..].starts_with(b"Td") || bytes[i..].starts_with(b"TD") {
            if !out.ends_with('\n') && !out.ends_with(' ') {
                out.push(' ');
            }
        }
        i += 1;
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

pub fn read_pdf_tool(path_str: &str, max_chars: usize) -> Result<Value, String> {
    let p = guard_doc_path(path_str)?;
    let data = fs::read(p).map_err(|e| format!("read_pdf '{}': {}", path_str, e))?;
    if !data.starts_with(b"%PDF") {
        return Err(format!("read_pdf '{}': signature %PDF absente", path_str));
    }

    let mut extracted = String::new();
    let mut streams_ok = 0usize;
    let mut pos = 0usize;
    while let Some(rel) = find_subslice(&data[pos..], b"stream") {
        let s_idx = pos + rel;
        let dict_start = s_idx.saturating_sub(400);
        let dict_slice = String::from_utf8_lossy(&data[dict_start..s_idx]);
        let is_flate = dict_slice.contains("/FlateDecode");

        let mut content_start = s_idx + 6;
        if data.get(content_start..content_start + 2) == Some(b"\r\n") {
            content_start += 2;
        } else if data.get(content_start) == Some(&b'\n') || data.get(content_start) == Some(&b'\r') {
            content_start += 1;
        } else {
            pos = s_idx + 6;
            continue;
        }

        let Some(end_rel) = find_subslice(&data[content_start..], b"endstream") else {
            break;
        };
        let raw_stream = &data[content_start..content_start + end_rel];
        let mut decompressed = Vec::new();
        let stream_bytes: &[u8] = if is_flate {
            let mut dec = ZlibDecoder::new(raw_stream);
            if dec.read_to_end(&mut decompressed).is_ok() && !decompressed.is_empty() {
                &decompressed
            } else {
                raw_stream
            }
        } else {
            raw_stream
        };

        let before_len = extracted.len();
        extract_text_from_pdf_stream(stream_bytes, &mut extracted);
        if extracted.len() > before_len {
            streams_ok += 1;
        }
        pos = content_start + end_rel + 9;
    }

    let cleaned: Vec<&str> = extracted
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let joined = cleaned.join("\n");
    let (content, truncated) = truncate_chars(&joined, max_chars);
    let hint = if content.is_empty() {
        Some("Aucun texte extractible (PDF probablement scanné en image ou encodage CMap personnalisé).")
    } else {
        None
    };
    Ok(json!({
        "status": "ok",
        "path": path_str,
        "streams_extracted": streams_ok,
        "truncated": truncated,
        "hint": hint,
        "content": content
    }))
}

pub fn read_docx_tool(path_str: &str, max_chars: usize) -> Result<Value, String> {
    let p = guard_doc_path(path_str)?;
    let text = earnest_office::read_docx(p)?;
    let (content, truncated) = truncate_chars(&text, max_chars);
    Ok(json!({
        "status": "ok",
        "path": path_str,
        "truncated": truncated,
        "content": content
    }))
}

fn rows_to_markdown(rows: &[Vec<String>]) -> String {
    if rows.is_empty() {
        return String::new();
    }
    let width = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    if width == 0 {
        return String::new();
    }
    let mut md = String::new();
    for (idx, row) in rows.iter().enumerate() {
        md.push('|');
        for col in 0..width {
            let cell = row.get(col).map(|s| s.replace('|', "\\|").replace('\n', " ")).unwrap_or_default();
            md.push(' ');
            md.push_str(cell.trim());
            md.push_str(" |");
        }
        md.push('\n');
        if idx == 0 {
            md.push('|');
            for _ in 0..width {
                md.push_str(" --- |");
            }
            md.push('\n');
        }
    }
    md
}

pub fn read_xlsx_tool(path_str: &str, max_rows_per_sheet: usize) -> Result<Value, String> {
    let p = guard_doc_path(path_str)?;
    let sheets = earnest_office::read_xlsx(p)?;
    let limit = max_rows_per_sheet.clamp(1, 500);
    let sheets_json: Vec<Value> = sheets
        .into_iter()
        .map(|(name, rows)| {
            let total_rows = rows.len();
            let truncated = total_rows > limit;
            let sample: Vec<Vec<String>> = rows.into_iter().take(limit).collect();
            let markdown = rows_to_markdown(&sample);
            json!({
                "name": name,
                "total_rows": total_rows,
                "truncated": truncated,
                "markdown": markdown,
                "rows": sample
            })
        })
        .collect();
    Ok(json!({
        "status": "ok",
        "path": path_str,
        "sheet_count": sheets_json.len(),
        "sheets": sheets_json
    }))
}

pub fn read_pptx_tool(path_str: &str, max_chars: usize) -> Result<Value, String> {
    let p = guard_doc_path(path_str)?;
    let slides = earnest_office::read_pptx(p)?;
    let mut joined = String::new();
    for (num, text) in &slides {
        if !joined.is_empty() {
            joined.push_str("\n\n");
        }
        joined.push_str(&format!("## Slide {}\n{}", num, text.trim()));
    }
    let (content, truncated) = truncate_chars(&joined, max_chars);
    Ok(json!({
        "status": "ok",
        "path": path_str,
        "slide_count": slides.len(),
        "truncated": truncated,
        "content": content
    }))
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((triple >> 6) & 0x3F) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(triple & 0x3F) as usize] as char } else { '=' });
    }
    out
}

pub fn read_image_tool(
    path_str: &str,
    question: Option<&str>,
    router: &LLMRouter,
) -> Result<Value, String> {
    let p = guard_doc_path(path_str)?;
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif") {
        return Err(format!(
            "read_image '{}': format non supporté '{}' (png/jpg/jpeg/webp/gif)",
            path_str, ext
        ));
    }
    let bytes = fs::read(p).map_err(|e| format!("read_image '{}': {}", path_str, e))?;
    if bytes.len() > 15 * 1024 * 1024 {
        return Err(format!("read_image '{}': fichier trop volumineux (>15 Mo)", path_str));
    }
    let b64 = base64_encode(&bytes);
    let prompt = question
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Décris précisément le contenu de cette image : texte visible, structure, valeurs clés, erreurs éventuelles.");

    let msgs = vec![ChatMessage {
        role: "user".to_string(),
        content: prompt.to_string(),
        images: Some(vec![b64]),
    }];

    match router.chat_completion_with_fallback(&msgs, None, "off") {
        Ok((resp, backend)) => Ok(json!({
            "status": "ok",
            "path": path_str,
            "size_bytes": bytes.len(),
            "backend": backend,
            "analysis": resp.content
        })),
        Err(e) => Err(format!(
            "read_image '{}' ({} octets): le modèle vision a échoué ({})",
            path_str,
            bytes.len(),
            e
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_pdf_roundtrip_extracts_text() {
        let dir = std::env::temp_dir().join(format!("earnest_pdf_rd_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let pdf_path = dir.join("sample.pdf");
        earnest_pdf::create_pdf(
            &pdf_path,
            &earnest_pdf::PdfSpec {
                title: "Rapport Aurora".to_string(),
                subtitle: None,
                author: None,
                sections: vec![earnest_pdf::PdfSection {
                    heading: Some("Metrics".to_string()),
                    level: 1,
                    paragraphs: vec!["Throughput 67 tokens per second.".to_string()],
                    bullets: vec![],
                    table: None,
                }],
            },
        )
        .unwrap();

        let res = read_pdf_tool(&pdf_path.to_string_lossy(), 8000).unwrap();
        assert_eq!(res["status"], "ok");
        let content = res["content"].as_str().unwrap();
        assert!(content.contains("Rapport Aurora"));
        assert!(content.contains("Throughput 67 tokens per second."));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_pptx_tool_returns_slide_text() {
        let dir = std::env::temp_dir().join(format!("earnest_pptx_tool_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("deck.pptx");
        earnest_office::create_pptx(
            &p,
            &earnest_office::PptxSpec {
                title: "Deck".to_string(),
                theme: "dark".to_string(),
                slides: vec![
                    earnest_office::PptxSlide {
                        title: "Introduction".to_string(),
                        subtitle: None,
                        bullets: vec!["Alpha".to_string()],
                        table: None,
                        chart: None,
                        notes: None,
                    },
                    earnest_office::PptxSlide {
                        title: "Conclusion".to_string(),
                        subtitle: None,
                        bullets: vec![],
                        table: None,
                        chart: None,
                        notes: None,
                    },
                ],
            },
        )
        .unwrap();

        let v = read_pptx_tool(p.to_str().unwrap(), 12000).unwrap();
        assert_eq!(v["status"], "ok");
        assert_eq!(v["slide_count"], 2);
        let content = v["content"].as_str().unwrap();
        assert!(content.contains("## Slide 1"));
        assert!(content.contains("Introduction"));
        assert!(content.contains("## Slide 2"));
        assert!(content.contains("Conclusion"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn base64_encode_matches_standard() {
        assert_eq!(base64_encode(b"Man"), "TWFu");
        assert_eq!(base64_encode(b"Ma"), "TWE=");
        assert_eq!(base64_encode(b"M"), "TQ==");
    }
}
