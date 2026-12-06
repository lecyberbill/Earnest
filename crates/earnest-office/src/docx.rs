use crate::xml::{escape_xml, write_zip_bytes};
use serde::Deserialize;
use std::path::Path;

#[derive(Debug, Clone, Deserialize)]
pub struct DocxImage {
    pub path: String,
    #[serde(default)]
    pub caption: Option<String>,
    #[serde(default)]
    pub max_width_inches: Option<f64>,
    #[serde(skip)]
    pub bytes: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DocxTable {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DocxSection {
    #[serde(default)]
    pub heading: Option<String>,
    #[serde(default = "default_level")]
    pub level: u8,
    #[serde(default)]
    pub paragraphs: Vec<String>,
    #[serde(default)]
    pub bullets: Vec<String>,
    #[serde(default)]
    pub table: Option<DocxTable>,
    #[serde(default)]
    pub images: Vec<DocxImage>,
}

fn default_level() -> u8 {
    1
}

#[derive(Debug, Clone, Deserialize)]
pub struct DocxSpec {
    pub title: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub sections: Vec<DocxSection>,
    #[serde(default)]
    pub images: Vec<DocxImage>,
}

struct EmbeddedMedia {
    rel_id: String,
    zip_path: String,
    rel_target: String,
    bytes: Vec<u8>,
}

fn parse_png_dims(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() >= 24 && &data[0..8] == b"\x89PNG\r\n\x1a\n" && &data[12..16] == b"IHDR" {
        let w = u32::from_be_bytes([data[16], data[17], data[18], data[19]]);
        let h = u32::from_be_bytes([data[20], data[21], data[22], data[23]]);
        if w > 0 && h > 0 {
            return Some((w, h));
        }
    }
    None
}

fn parse_jpeg_dims(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return None;
    }
    let mut i = 2usize;
    while i + 3 < data.len() {
        if data[i] != 0xFF {
            i += 1;
            continue;
        }
        while i < data.len() && data[i] == 0xFF {
            i += 1;
        }
        if i >= data.len() {
            break;
        }
        let marker = data[i];
        i += 1;
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        if (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
            continue;
        }
        if i + 1 >= data.len() {
            break;
        }
        let seg_len = usize::from(u16::from_be_bytes([data[i], data[i + 1]]));
        if seg_len < 2 || i + seg_len > data.len() {
            break;
        }
        if matches!(marker, 0xC0..=0xC3) && seg_len >= 8 {
            let h = u32::from(u16::from_be_bytes([data[i + 3], data[i + 4]]));
            let w = u32::from(u16::from_be_bytes([data[i + 5], data[i + 6]]));
            if w > 0 && h > 0 {
                return Some((w, h));
            }
            return None;
        }
        i += seg_len;
    }
    None
}

fn append_docx_image(
    body: &mut String,
    media: &mut Vec<EmbeddedMedia>,
    img: &DocxImage,
    doc_pr_id: &mut usize,
) -> Result<(), String> {
    let bytes = match &img.bytes {
        Some(b) => b.clone(),
        None => std::fs::read(&img.path)
            .map_err(|e| format!("Lecture image '{}' impossible : {}", img.path, e))?,
    };
    let (ext, (px_w, px_h)) = if let Some(d) = parse_png_dims(&bytes) {
        ("png", d)
    } else if let Some(d) = parse_jpeg_dims(&bytes) {
        ("jpg", d)
    } else {
        return Err(format!("Format image non supporté (PNG/JPEG requis) : '{}'", img.path));
    };

    let idx = media.len() + 1;
    let rel_id = format!("rId{}", idx + 1);
    let filename = format!("image{}.{}", idx, ext);
    let rel_target = format!("media/{}", filename);
    let zip_path = format!("word/{}", rel_target);
    media.push(EmbeddedMedia {
        rel_id: rel_id.clone(),
        zip_path,
        rel_target,
        bytes,
    });

    const EMU_PER_INCH: f64 = 914_400.0;
    let max_w_in = img.max_width_inches.unwrap_or(6.2).clamp(0.5, 6.8);
    let natural_w_in = (px_w as f64) / 96.0;
    let w_in = natural_w_in.min(max_w_in);
    let h_in = w_in * (px_h as f64 / px_w as f64);
    let cx = (w_in * EMU_PER_INCH).round() as u64;
    let cy = (h_in * EMU_PER_INCH).round() as u64;
    let id = *doc_pr_id;
    *doc_pr_id += 1;

    body.push_str(&format!(
        r#"<w:p><w:pPr><w:jc w:val="center"/><w:spacing w:before="120" w:after="60"/></w:pPr><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="{id}" name="Image {id}"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:nvPicPr><pic:cNvPr id="{id}" name="{name}"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="{rel_id}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#,
        cx = cx,
        cy = cy,
        id = id,
        name = escape_xml(&filename),
        rel_id = rel_id,
    ));

    if let Some(cap) = &img.caption {
        if !cap.trim().is_empty() {
            body.push_str(&format!(
                r#"<w:p><w:pPr><w:jc w:val="center"/><w:spacing w:after="160"/></w:pPr><w:r><w:rPr><w:i/><w:sz w:val="18"/><w:color w:val="64748B"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
                escape_xml(cap)
            ));
        }
    }
    Ok(())
}

pub fn create_docx(path: &Path, spec: &DocxSpec) -> Result<u64, String> {
    if spec.title.trim().is_empty() {
        return Err("DocxSpec.title ne peut pas être vide".to_string());
    }

    let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="png" ContentType="image/png"/>
  <Default Extension="jpg" ContentType="image/jpeg"/>
  <Default Extension="jpeg" ContentType="image/jpeg"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
  <Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
  <Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/>
</Types>"#.to_string();

    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/>
</Relationships>"#.to_string();

    let author = escape_xml(spec.author.as_deref().unwrap_or("Earnest"));
    let core_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/">
  <dc:title>{}</dc:title>
  <dc:creator>{}</dc:creator>
</cp:coreProperties>"#,
        escape_xml(&spec.title),
        author
    );

    let styles_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:docDefaults>
    <w:rPrDefault>
      <w:rPr>
        <w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:cs="Calibri"/>
        <w:sz w:val="22"/>
        <w:color w:val="1E293B"/>
      </w:rPr>
    </w:rPrDefault>
    <w:pPrDefault>
      <w:pPr>
        <w:spacing w:after="120" w:line="276" w:lineRule="auto"/>
      </w:pPr>
    </w:pPrDefault>
  </w:docDefaults>
  <w:style w:type="paragraph" w:default="1" w:styleId="Normal">
    <w:name w:val="Normal"/>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Title">
    <w:name w:val="Title"/>
    <w:pPr><w:spacing w:before="0" w:after="120"/></w:pPr>
    <w:rPr><w:b/><w:sz w:val="44"/><w:color w:val="0F172A"/></w:rPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Subtitle">
    <w:name w:val="Subtitle"/>
    <w:pPr><w:spacing w:after="240"/></w:pPr>
    <w:rPr><w:i/><w:sz w:val="24"/><w:color w:val="64748B"/></w:rPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Heading1">
    <w:name w:val="heading 1"/>
    <w:pPr><w:spacing w:before="280" w:after="100"/><w:keepNext/></w:pPr>
    <w:rPr><w:b/><w:sz w:val="30"/><w:color w:val="1E3A5F"/></w:rPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Heading2">
    <w:name w:val="heading 2"/>
    <w:pPr><w:spacing w:before="200" w:after="80"/><w:keepNext/></w:pPr>
    <w:rPr><w:b/><w:sz w:val="25"/><w:color w:val="2563EB"/></w:rPr>
  </w:style>
</w:styles>"#.to_string();

    let mut body = String::with_capacity(4096);
    let mut media: Vec<EmbeddedMedia> = Vec::new();
    let mut doc_pr_id: usize = 1;
    body.push_str(&format!(
        r#"<w:p><w:pPr><w:pStyle w:val="Title"/></w:pPr><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
        escape_xml(&spec.title)
    ));
    if let Some(sub) = &spec.subtitle {
        if !sub.trim().is_empty() {
            body.push_str(&format!(
                r#"<w:p><w:pPr><w:pStyle w:val="Subtitle"/></w:pPr><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
                escape_xml(sub)
            ));
        }
    }

    for sec in &spec.sections {
        if let Some(h) = &sec.heading {
            if !h.trim().is_empty() {
                let style = if sec.level <= 1 { "Heading1" } else { "Heading2" };
                body.push_str(&format!(
                    r#"<w:p><w:pPr><w:pStyle w:val="{}"/></w:pPr><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
                    style,
                    escape_xml(h)
                ));
            }
        }
        for p in &sec.paragraphs {
            body.push_str(&format!(
                r#"<w:p><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
                escape_xml(p)
            ));
        }
        for b in &sec.bullets {
            body.push_str(&format!(
                r#"<w:p><w:pPr><w:ind w:left="420" w:hanging="220"/><w:spacing w:after="60"/></w:pPr><w:r><w:rPr><w:b/><w:color w:val="1E3A5F"/></w:rPr><w:t xml:space="preserve">•  </w:t></w:r><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
                escape_xml(b)
            ));
        }
        if let Some(tbl) = &sec.table {
            let col_count = tbl
                .headers
                .len()
                .max(tbl.rows.iter().map(|r| r.len()).max().unwrap_or(1))
                .max(1);
            let col_w = 9000 / col_count;

            body.push_str(
                r#"<w:tbl><w:tblPr><w:tblW w:w="9000" w:type="dxa"/><w:tblBorders><w:top w:val="single" w:sz="6" w:space="0" w:color="CBD5E1"/><w:bottom w:val="single" w:sz="6" w:space="0" w:color="CBD5E1"/><w:left w:val="single" w:sz="4" w:space="0" w:color="E2E8F0"/><w:right w:val="single" w:sz="4" w:space="0" w:color="E2E8F0"/><w:insideH w:val="single" w:sz="4" w:space="0" w:color="E2E8F0"/><w:insideV w:val="single" w:sz="4" w:space="0" w:color="E2E8F0"/></w:tblBorders></w:tblPr><w:tblGrid>"#,
            );
            for _ in 0..col_count {
                body.push_str(&format!(r#"<w:gridCol w:w="{}"/>"#, col_w));
            }
            body.push_str("</w:tblGrid>");

            if !tbl.headers.is_empty() {
                body.push_str("<w:tr><w:trPr><w:tblHeader/></w:trPr>");
                for idx in 0..col_count {
                    let text = tbl.headers.get(idx).map(|s| s.as_str()).unwrap_or("");
                    body.push_str(&format!(
                        r#"<w:tc><w:tcPr><w:tcW w:w="{}" w:type="dxa"/><w:shd w:val="clear" w:color="auto" w:fill="1E3A5F"/><w:tcMar><w:top w:w="90" w:type="dxa"/><w:bottom w:w="90" w:type="dxa"/><w:left w:w="120" w:type="dxa"/><w:right w:w="120" w:type="dxa"/></w:tcMar></w:tcPr><w:p><w:pPr><w:spacing w:after="0"/></w:pPr><w:r><w:rPr><w:b/><w:color w:val="FFFFFF"/><w:sz w:val="20"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p></w:tc>"#,
                        col_w,
                        escape_xml(text)
                    ));
                }
                body.push_str("</w:tr>");
            }

            for (r_idx, row) in tbl.rows.iter().enumerate() {
                let fill = if r_idx % 2 == 1 { "F8FAFC" } else { "FFFFFF" };
                body.push_str("<w:tr>");
                for idx in 0..col_count {
                    let text = row.get(idx).map(|s| s.as_str()).unwrap_or("");
                    body.push_str(&format!(
                        r#"<w:tc><w:tcPr><w:tcW w:w="{}" w:type="dxa"/><w:shd w:val="clear" w:color="auto" w:fill="{}"/><w:tcMar><w:top w:w="80" w:type="dxa"/><w:bottom w:w="80" w:type="dxa"/><w:left w:w="120" w:type="dxa"/><w:right w:w="120" w:type="dxa"/></w:tcMar></w:tcPr><w:p><w:pPr><w:spacing w:after="0"/></w:pPr><w:r><w:rPr><w:sz w:val="20"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p></w:tc>"#,
                        col_w,
                        fill,
                        escape_xml(text)
                    ));
                }
                body.push_str("</w:tr>");
            }
            body.push_str("</w:tbl><w:p/>");
        }
        for img in &sec.images {
            append_docx_image(&mut body, &mut media, img, &mut doc_pr_id)?;
        }
    }

    for img in &spec.images {
        append_docx_image(&mut body, &mut media, img, &mut doc_pr_id)?;
    }

    let mut doc_rels = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#,
    );
    for m in &media {
        doc_rels.push_str(&format!(
            r#"
  <Relationship Id="{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="{}"/>"#,
            m.rel_id, m.rel_target
        ));
    }
    doc_rels.push_str("\n</Relationships>");

    let document_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <w:body>
    {}
    <w:sectPr>
      <w:pgSz w:w="11906" w:h="16838"/>
      <w:pgMar w:top="1134" w:right="1134" w:bottom="1134" w:left="1134" w:header="708" w:footer="708" w:gutter="0"/>
    </w:sectPr>
  </w:body>
</w:document>"#,
        body
    );

    let mut entries: Vec<(&str, &[u8])> = vec![
        ("[Content_Types].xml", content_types.as_bytes()),
        ("_rels/.rels", rels.as_bytes()),
        ("docProps/core.xml", core_xml.as_bytes()),
        ("word/_rels/document.xml.rels", doc_rels.as_bytes()),
        ("word/styles.xml", styles_xml.as_bytes()),
        ("word/document.xml", document_xml.as_bytes()),
    ];
    for m in &media {
        entries.push((&m.zip_path, &m.bytes));
    }

    write_zip_bytes(path, &entries)
}
