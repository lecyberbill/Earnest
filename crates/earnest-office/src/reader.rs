#![allow(
    clippy::type_complexity,
    clippy::collapsible_if,
    clippy::collapsible_match
)]
use std::fs::File;
use std::io::Read;
use std::path::Path;
use zip::ZipArchive;

fn decode_xml_entities(input: &str) -> String {
    let mut out = String::new();
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            let entity = &after[..semi];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16).ok().and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => {
                    entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                }
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

fn read_zip_entry(archive: &mut ZipArchive<File>, name: &str) -> Result<String, String> {
    let mut entry = archive
        .by_name(name)
        .map_err(|e| format!("Entrée ZIP '{}' introuvable: {}", name, e))?;
    let mut s = String::new();
    entry
        .read_to_string(&mut s)
        .map_err(|e| format!("Lecture '{}' impossible: {}", name, e))?;
    Ok(s)
}

/// Extrait le texte lisible (paragraphes et tableaux) d'un fichier `.docx`.
pub fn read_docx(path: &Path) -> Result<String, String> {
    let file = File::open(path).map_err(|e| format!("Ouverture '{}': {}", path.display(), e))?;
    let mut archive =
        ZipArchive::new(file).map_err(|e| format!("Archive DOCX invalide: {}", e))?;
    let xml = read_zip_entry(&mut archive, "word/document.xml")?;

    let mut out = String::new();
    let mut i = 0;
    let bytes = xml.as_bytes();
    while i < bytes.len() {
        let end_rel = if bytes[i] == b'<' {
            xml[i..].find('>')
        } else {
            None
        };
        if let Some(end_rel) = end_rel {
            let tag = &xml[i + 1..i + end_rel];
            let tag_name = tag.split_whitespace().next().unwrap_or("");
            match tag_name {
                "/w:p" | "/w:tr" | "w:br" | "w:cr" => {
                    if !out.ends_with('\n') {
                        out.push('\n');
                    }
                }
                "/w:tc" => {
                    if !out.ends_with('\t') && !out.ends_with('\n') {
                        out.push('\t');
                    }
                }
                "w:tab" => out.push('\t'),
                _ => {}
            }
            i += end_rel + 1;
            continue;
        }
        if let Some(next_lt) = xml[i..].find('<') {
            let chunk = &xml[i..i + next_lt];
            if !chunk.is_empty() {
                out.push_str(&decode_xml_entities(chunk));
            }
            i += next_lt;
        } else {
            out.push_str(&decode_xml_entities(&xml[i..]));
            break;
        }
    }

    let cleaned: Vec<&str> = out
        .lines()
        .map(|l| l.trim_end())
        .filter(|l| !l.trim().is_empty())
        .collect();
    Ok(cleaned.join("\n"))
}

fn parse_shared_strings(xml: &str) -> Vec<String> {
    let mut strings = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<si") {
        let after_start = &rest[start..];
        let Some(end) = after_start.find("</si>") else {
            break;
        };
        let block = &after_start[..end];
        let mut cell_text = String::new();
        let mut r = block;
        while let Some(ts) = r.find("<t") {
            let after_t = &r[ts..];
            let Some(gt) = after_t.find('>') else { break };
            let content_start = &after_t[gt + 1..];
            let Some(te) = content_start.find("</t>") else {
                break;
            };
            cell_text.push_str(&decode_xml_entities(&content_start[..te]));
            r = &content_start[te + 4..];
        }
        strings.push(cell_text);
        rest = &after_start[end + 5..];
    }
    strings
}

fn parse_sheet_names(xml: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = xml;
    while let Some(pos) = rest.find("<sheet ") {
        let after = &rest[pos + 7..];
        let Some(end) = after.find('>') else { break };
        let tag = &after[..end];
        if let Some(np) = tag.find("name=\"") {
            let val = &tag[np + 6..];
            if let Some(q) = val.find('"') {
                names.push(decode_xml_entities(&val[..q]));
            }
        }
        rest = &after[end + 1..];
    }
    names
}

fn col_ref_to_index(cell_ref: &str) -> Option<usize> {
    let mut col: usize = 0;
    let mut has_alpha = false;
    for b in cell_ref.bytes() {
        if b.is_ascii_alphabetic() {
            has_alpha = true;
            col = col * 26 + ((b.to_ascii_uppercase() - b'A') as usize + 1);
        } else {
            break;
        }
    }
    if has_alpha && col > 0 { Some(col - 1) } else { None }
}

fn parse_worksheet_rows(xml: &str, shared: &[String]) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut rest = xml;
    while let Some(r_start) = rest.find("<row") {
        let after_row = &rest[r_start..];
        let Some(r_end) = after_row.find("</row>") else {
            break;
        };
        let row_block = &after_row[..r_end];
        let mut row_cells: Vec<String> = Vec::new();
        let mut c_rest = row_block;
        while let Some(c_pos) = c_rest.find("<c ") {
            let after_c = &c_rest[c_pos + 3..];
            let Some(gt) = after_c.find('>') else { break };
            let header = &after_c[..gt];
            let self_closing = header.ends_with('/');
            let col_idx = header
                .find("r=\"")
                .and_then(|p| {
                    let s = &header[p + 3..];
                    s.find('"').and_then(|q| col_ref_to_index(&s[..q]))
                })
                .unwrap_or(row_cells.len());

            let c_type = header
                .find("t=\"")
                .and_then(|p| {
                    let s = &header[p + 3..];
                    s.find('"').map(|q| &s[..q])
                })
                .unwrap_or("");

            let val = if self_closing {
                c_rest = &after_c[gt + 1..];
                String::new()
            } else {
                let body_start = &after_c[gt + 1..];
                let Some(c_end) = body_start.find("</c>") else {
                    break;
                };
                let cell_body = &body_start[..c_end];
                c_rest = &body_start[c_end + 4..];

                if c_type == "inlineStr" {
                    if let (Some(ts), Some(te)) = (cell_body.find("<t"), cell_body.find("</t>")) {
                        let sub = &cell_body[ts..te];
                        if let Some(tgt) = sub.find('>') {
                            decode_xml_entities(&sub[tgt + 1..])
                        } else {
                            String::new()
                        }
                    } else {
                        String::new()
                    }
                } else if let (Some(vs), Some(ve)) = (cell_body.find("<v>"), cell_body.find("</v>")) {
                    let raw = cell_body[vs + 3..ve].trim();
                    if c_type == "s" {
                        raw.parse::<usize>()
                            .ok()
                            .and_then(|idx| shared.get(idx).cloned())
                            .unwrap_or_else(|| raw.to_string())
                    } else if c_type == "b" {
                        if raw == "1" { "TRUE".to_string() } else { "FALSE".to_string() }
                    } else {
                        decode_xml_entities(raw)
                    }
                } else {
                    String::new()
                }
            };

            if row_cells.len() <= col_idx {
                row_cells.resize(col_idx + 1, String::new());
            }
            row_cells[col_idx] = val;
        }
        if !row_cells.is_empty() {
            rows.push(row_cells);
        }
        rest = &after_row[r_end + 6..];
    }
    rows
}

/// Extrait les feuilles et lignes d'un fichier `.xlsx`.
pub fn read_xlsx(path: &Path) -> Result<Vec<(String, Vec<Vec<String>>)>, String> {
    let file = File::open(path).map_err(|e| format!("Ouverture '{}': {}", path.display(), e))?;
    let mut archive =
        ZipArchive::new(file).map_err(|e| format!("Archive XLSX invalide: {}", e))?;

    let shared = read_zip_entry(&mut archive, "xl/sharedStrings.xml")
        .map(|s| parse_shared_strings(&s))
        .unwrap_or_default();

    let sheet_names = read_zip_entry(&mut archive, "xl/workbook.xml")
        .map(|s| parse_sheet_names(&s))
        .unwrap_or_default();

    let mut sheet_files: Vec<String> = (0..archive.len())
        .filter_map(|i| {
            let name = archive.by_index(i).ok()?.name().to_string();
            if name.starts_with("xl/worksheets/sheet") && name.ends_with(".xml") {
                Some(name)
            } else {
                None
            }
        })
        .collect();
    sheet_files.sort();

    let mut out = Vec::new();
    for (idx, sf) in sheet_files.iter().enumerate() {
        let xml = read_zip_entry(&mut archive, sf)?;
        let rows = parse_worksheet_rows(&xml, &shared);
        let name = sheet_names
            .get(idx)
            .cloned()
            .unwrap_or_else(|| format!("Sheet{}", idx + 1));
        out.push((name, rows));
    }
    Ok(out)
}

/// Trouve l'ouverture d'une balise `<a:t>` ou `<a:t ...>` et renvoie
/// `(index_dans_r, index_apres_le_'>')`. Ignore volontairement `<a:tbl>`.
fn next_a_t_open(r: &str) -> Option<(usize, usize)> {
    let plain = r.find("<a:t>").map(|p| (p, p + 5));
    let attrs = r.find("<a:t ").map(|p| {
        let gt = r[p..].find('>').map(|g| p + g + 1).unwrap_or(r.len());
        (p, gt)
    });
    match (plain, attrs) {
        (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

fn extract_slide_text(xml: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut rest = xml;
    while let Some(p_start) = rest.find("<a:p") {
        let after = &rest[p_start..];
        let Some(p_end) = after.find("</a:p>") else { break };
        let block = &after[..p_end];
        let mut line = String::new();
        let mut r = block;
        while let Some((_, content_start)) = next_a_t_open(r) {
            let body = &r[content_start..];
            let Some(t_end) = body.find("</a:t>") else { break };
            line.push_str(&decode_xml_entities(&body[..t_end]));
            r = &body[t_end + 6..];
        }
        if !line.trim().is_empty() {
            lines.push(line);
        }
        rest = &after[p_end + 6..];
    }
    lines.join("\n")
}

/// Extrait le texte de chaque diapositive d'un fichier `.pptx`,
/// triees par numero croissant (slide2 avant slide10).
pub fn read_pptx(path: &Path) -> Result<Vec<(u32, String)>, String> {
    let file = File::open(path).map_err(|e| format!("Ouverture '{}': {}", path.display(), e))?;
    let mut archive =
        ZipArchive::new(file).map_err(|e| format!("Archive PPTX invalide: {}", e))?;

    let mut slides: Vec<(u32, String)> = Vec::new();
    let count = archive.len();
    for i in 0..count {
        let candidate = {
            let entry = archive
                .by_index(i)
                .map_err(|e| format!("Entree ZIP {}: {}", i, e))?;
            entry.name().to_string()
        };
        let Some(rest) = candidate.strip_prefix("ppt/slides/slide") else {
            continue;
        };
        let Some(num_str) = rest.strip_suffix(".xml") else {
            continue;
        };
        let Ok(num) = num_str.parse::<u32>() else {
            continue;
        };
        let xml = read_zip_entry(&mut archive, &candidate)?;
        slides.push((num, extract_slide_text(&xml)));
    }

    if slides.is_empty() {
        return Err(
            "Aucune diapositive 'ppt/slides/slideN.xml' trouvee dans l'archive".to_string(),
        );
    }
    slides.sort_by_key(|(n, _)| *n);
    Ok(slides)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DocxSection, DocxSpec, DocxTable, XlsxSheet, XlsxSpec, create_docx, create_xlsx};

    #[test]
    fn roundtrip_docx_and_xlsx() {
        let dir = std::env::temp_dir().join(format!("earnest_office_rd_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        let docx_path = dir.join("test.docx");
        create_docx(
            &docx_path,
            &DocxSpec {
                title: "Titre & Test".to_string(),
                subtitle: None,
                author: None,
                sections: vec![DocxSection {
                    heading: Some("Section 1".to_string()),
                    level: 1,
                    paragraphs: vec!["Bonjour <Earnest>".to_string()],
                    bullets: vec!["Point A".to_string()],
                    table: Some(DocxTable {
                        headers: vec!["Col1".to_string(), "Col2".to_string()],
                        rows: vec![vec!["V1".to_string(), "V2".to_string()]],
                    }),
                    images: vec![],
                }],
                images: vec![],
            },
        )
        .unwrap();
        let text = read_docx(&docx_path).unwrap();
        assert!(text.contains("Titre & Test"));
        assert!(text.contains("Bonjour <Earnest>"));
        assert!(text.contains("V1"));

        let xlsx_path = dir.join("test.xlsx");
        create_xlsx(
            &xlsx_path,
            &XlsxSpec {
                sheets: vec![XlsxSheet {
                    name: "Data".to_string(),
                    headers: vec!["Item".to_string(), "Qty".to_string()],
                    rows: vec![vec![serde_json::json!("GPU"), serde_json::json!(2)]],
                }],
            },
        )
        .unwrap();
        let sheets = read_xlsx(&xlsx_path).unwrap();
        assert_eq!(sheets.len(), 1);
        assert_eq!(sheets[0].0, "Data");
        assert_eq!(sheets[0].1[0], vec!["Item", "Qty"]);
        assert_eq!(sheets[0].1[1], vec!["GPU", "2"]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn roundtrip_pptx_slides_in_numeric_order() {
        use crate::{PptxSlide, PptxSpec, create_pptx};
        let dir = std::env::temp_dir().join(format!("earnest_pptx_rd_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("deck.pptx");
        let mut slides = Vec::new();
        for i in 1..=11u32 {
            slides.push(PptxSlide {
                title: format!("Slide {}", i),
                subtitle: None,
                bullets: vec![format!("Point {}", i)],
                table: None,
                notes: None,
            });
        }
        create_pptx(&path, &PptxSpec { title: "Deck".to_string(), theme: "dark".to_string(), slides }).unwrap();
        let got = read_pptx(&path).unwrap();
        assert_eq!(got.len(), 11);
        let nums: Vec<u32> = got.iter().map(|(n, _)| *n).collect();
        assert_eq!(nums, (1..=11u32).collect::<Vec<u32>>());
        assert!(got[0].1.contains("Slide 1"));
        assert!(got[10].1.contains("Slide 11"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
