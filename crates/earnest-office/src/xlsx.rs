use crate::xml::{escape_xml, write_zip_entries};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;
use std::path::Path;

#[derive(Debug, Clone, Deserialize)]
pub struct XlsxSheet {
    pub name: String,
    #[serde(default)]
    pub headers: Vec<String>,
    #[serde(default)]
    pub rows: Vec<Vec<Value>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct XlsxSpec {
    pub sheets: Vec<XlsxSheet>,
}

fn sanitize_sheet_name(raw: &str, used: &mut HashSet<String>, fallback_idx: usize) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !matches!(c, '[' | ']' | ':' | '*' | '?' | '/' | '\\'))
        .collect();
    let base = cleaned.trim();
    let mut name: String = if base.is_empty() {
        format!("Sheet{}", fallback_idx)
    } else {
        base.chars().take(31).collect()
    };
    if !used.insert(name.clone()) {
        let suffix = format!("_{}", fallback_idx);
        let max_len = 31usize.saturating_sub(suffix.len());
        name = format!("{}{}", name.chars().take(max_len).collect::<String>(), suffix);
        used.insert(name.clone());
    }
    name
}

fn col_letter(mut idx: usize) -> String {
    let mut s = String::new();
    idx += 1;
    while idx > 0 {
        let rem = (idx - 1) % 26;
        s.insert(0, (b'A' + rem as u8) as char);
        idx = (idx - 1) / 26;
    }
    s
}

fn cell_xml(coord: &str, val: &Value, style_idx: usize) -> (String, usize) {
    match val {
        Value::Null => (format!(r#"<c r="{}" s="{}"/>"#, coord, style_idx), 0),
        Value::Bool(b) => (
            format!(
                r#"<c r="{}" s="{}" t="b"><v>{}</v></c>"#,
                coord,
                style_idx,
                if *b { 1 } else { 0 }
            ),
            5,
        ),
        Value::Number(n) => {
            let s = n.to_string();
            let len = s.chars().count();
            (format!(r#"<c r="{}" s="{}"><v>{}</v></c>"#, coord, style_idx, s), len)
        }
        Value::String(s) => {
            if let Some(formula) = s.strip_prefix('=') {
                (
                    format!(
                        r#"<c r="{}" s="{}"><f>{}</f></c>"#,
                        coord,
                        style_idx,
                        escape_xml(formula)
                    ),
                    12,
                )
            } else {
                let len = s.chars().count();
                (
                    format!(
                        r#"<c r="{}" s="{}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
                        coord,
                        style_idx,
                        escape_xml(s)
                    ),
                    len,
                )
            }
        }
        other => {
            let s = other.to_string();
            let len = s.chars().count();
            (
                format!(
                    r#"<c r="{}" s="{}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
                    coord,
                    style_idx,
                    escape_xml(&s)
                ),
                len,
            )
        }
    }
}

pub fn create_xlsx(path: &Path, spec: &XlsxSpec) -> Result<u64, String> {
    if spec.sheets.is_empty() {
        return Err("XlsxSpec.sheets ne peut pas être vide".to_string());
    }

    let mut used_names = HashSet::new();
    let mut sheet_names = Vec::with_capacity(spec.sheets.len());
    for (i, s) in spec.sheets.iter().enumerate() {
        sheet_names.push(sanitize_sheet_name(&s.name, &mut used_names, i + 1));
    }

    let mut ct_overrides = String::new();
    let mut wb_sheets = String::new();
    let mut wb_rels = String::from(
        r#"  <Relationship Id="rIdStyles" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#,
    );

    let mut entries: Vec<(String, String)> = Vec::new();

    for (idx, sheet) in spec.sheets.iter().enumerate() {
        let num = idx + 1;
        ct_overrides.push_str(&format!(
            r#"  <Override PartName="/xl/worksheets/sheet{}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#,
            num
        ));
        wb_sheets.push_str(&format!(
            r#"    <sheet name="{}" sheetId="{}" r:id="rId{}"/>"#,
            escape_xml(&sheet_names[idx]),
            num,
            num
        ));
        wb_rels.push_str(&format!(
            r#"  <Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{}.xml"/>"#,
            num, num
        ));

        let col_count = sheet
            .headers
            .len()
            .max(sheet.rows.iter().map(|r| r.len()).max().unwrap_or(1))
            .max(1);
        let mut col_widths = vec![10usize; col_count];
        let mut sheet_data = String::new();
        let mut row_num = 1usize;

        if !sheet.headers.is_empty() {
            sheet_data.push_str(&format!(r#"<row r="{}" ht="22" customHeight="1">"#, row_num));
            for (c_idx, h) in sheet.headers.iter().enumerate() {
                let coord = format!("{}{}", col_letter(c_idx), row_num);
                let (xml, len) = cell_xml(&coord, &Value::String(h.clone()), 1);
                sheet_data.push_str(&xml);
                col_widths[c_idx] = col_widths[c_idx].max(len + 4).min(60);
            }
            sheet_data.push_str("</row>");
            row_num += 1;
        }

        for row in &sheet.rows {
            sheet_data.push_str(&format!(r#"<row r="{}">"#, row_num));
            for (c_idx, val) in row.iter().enumerate() {
                let coord = format!("{}{}", col_letter(c_idx), row_num);
                let (xml, len) = cell_xml(&coord, val, 0);
                sheet_data.push_str(&xml);
                if c_idx < col_widths.len() {
                    col_widths[c_idx] = col_widths[c_idx].max(len + 3).min(60);
                }
            }
            sheet_data.push_str("</row>");
            row_num += 1;
        }

        let mut cols_xml = String::from("<cols>");
        for (c_idx, w) in col_widths.iter().enumerate() {
            cols_xml.push_str(&format!(
                r#"<col min="{}" max="{}" width="{}" customWidth="1"/>"#,
                c_idx + 1,
                c_idx + 1,
                w
            ));
        }
        cols_xml.push_str("</cols>");

        let sheet_xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  {}
  <sheetData>{}</sheetData>
</worksheet>"#,
            cols_xml, sheet_data
        );
        entries.push((format!("xl/worksheets/sheet{}.xml", num), sheet_xml));
    }

    let content_types = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>
{}
</Types>"#,
        ct_overrides
    );

    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#.to_string();

    let workbook_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets>
{}
  </sheets>
</workbook>"#,
        wb_sheets
    );

    let workbook_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
{}
</Relationships>"#,
        wb_rels
    );

    let styles_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <fonts count="2">
    <font><sz val="11"/><color rgb="FF1E293B"/><name val="Calibri"/></font>
    <font><b/><sz val="11"/><color rgb="FFFFFFFF"/><name val="Calibri"/></font>
  </fonts>
  <fills count="3">
    <fill><patternFill patternType="none"/></fill>
    <fill><patternFill patternType="gray125"/></fill>
    <fill><patternFill patternType="solid"><fgColor rgb="FF1E3A5F"/><bgColor indexed="64"/></patternFill></fill>
  </fills>
  <borders count="2">
    <border><left/><right/><top/><bottom/><diagonal/></border>
    <border><left style="thin"><color rgb="FFCBD5E1"/></left><right style="thin"><color rgb="FFCBD5E1"/></right><top style="thin"><color rgb="FFCBD5E1"/></top><bottom style="thin"><color rgb="FFCBD5E1"/></bottom><diagonal/></border>
  </borders>
  <cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>
  <cellXfs count="2">
    <xf numFmtId="0" fontId="0" fillId="0" borderId="1" xfId="0"/>
    <xf numFmtId="0" fontId="1" fillId="2" borderId="1" xfId="0" applyFont="1" applyFill="1" applyBorder="1"/>
  </cellXfs>
</styleSheet>"#.to_string();

    entries.push(("[Content_Types].xml".to_string(), content_types));
    entries.push(("_rels/.rels".to_string(), rels));
    entries.push(("xl/workbook.xml".to_string(), workbook_xml));
    entries.push(("xl/_rels/workbook.xml.rels".to_string(), workbook_rels));
    entries.push(("xl/styles.xml".to_string(), styles_xml));

    let refs: Vec<(&str, String)> = entries.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    write_zip_entries(path, &refs)
}
