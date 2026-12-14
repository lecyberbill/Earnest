//! Manipulation de PDF 1.4 classiques : fusion et decoupe, 100 % natif.
//!
//! Aucune dependance externe, aucun `unsafe`. Le parseur scanne les objets
//! `N G obj ... endobj` a plat (la table `xref` n'est pas utilisee pour la
//! localisation), resout `/Root -> /Pages -> /Kids` dans l'ordre, renumeroie
//! de maniere deterministe toutes les references indirectes **hors des flux
//! binaires** `stream ... endstream`, et preserve l'heritage `/Resources` et
//! `/MediaBox`. Les PDF chiffres (`/Encrypt`), a objets compresses
//! (`/Type /ObjStm`) ou a table xref compresssee (`/Type /XRef`) sont rejetes
//! explicitement.

use std::collections::{BTreeMap, HashMap};
use std::io::Write as _;
use std::path::Path;

// ---------------------------------------------------------------------------
// Types de base
// ---------------------------------------------------------------------------

/// Objet indirect : `dict` ne contient JAMAIS le mot-cle `stream`,
/// `stream` ne contient JAMAIS les octets du dictionnaire.
struct Obj {
    dict: Vec<u8>,
    stream: Option<Vec<u8>>,
}

/// Document analyse : objets indexes par numero + racine du catalogue.
struct Doc {
    objs: BTreeMap<u32, Obj>,
    root: u32,
}

/// Reference de page avec heritage resolu.
struct PageRef {
    num: u32,
    resources: Option<Vec<u8>>,
    mediabox: Option<Vec<u8>>,
}

// ---------------------------------------------------------------------------
// Helpers de scan
// ---------------------------------------------------------------------------

fn find_sub(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from >= hay.len() {
        return None;
    }
    if needle.is_empty() {
        return Some(from);
    }
    let end = hay.len().checked_sub(needle.len())?;
    let mut i = from;
    while i <= end {
        if hay[i..i + needle.len()] == *needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn skip_ws(d: &[u8], mut i: usize) -> usize {
    while i < d.len() && matches!(d[i], b'\0' | b'\t' | b'\n' | b'\x0c' | b'\r' | b' ') {
        i += 1;
    }
    i
}

fn parse_uint(d: &[u8], i: usize) -> Option<(u64, usize)> {
    let start = i;
    let mut j = i;
    while j < d.len() && d[j].is_ascii_digit() {
        j += 1;
    }
    if j == start {
        return None;
    }
    let s = std::str::from_utf8(&d[start..j]).ok()?;
    let v = s.parse::<u64>().ok()?;
    Some((v, j))
}

fn is_delim(b: u8) -> bool {
    matches!(b, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}

/// Matche `N ws G ws R` en `i` et renvoie `(n, g, index_apres_R)`.
fn match_ref(d: &[u8], i: usize) -> Option<(u32, u16, usize)> {
    let (n, j) = parse_uint(d, i)?;
    let j = skip_ws(d, j);
    let (g, k) = parse_uint(d, j)?;
    let k = skip_ws(d, k);
    if k + 1 > d.len() || d[k] != b'R' {
        return None;
    }
    let after = k + 1;
    if after < d.len() && d[after].is_ascii_alphanumeric() {
        return None;
    }
    Some((n as u32, g as u16, after))
}

/// Matche `N ws G ws obj` en `i` et renvoie `(n, g, index_apres_obj)`.
fn match_obj_header(d: &[u8], i: usize) -> Option<(u32, u16, usize)> {
    let (n, j) = parse_uint(d, i)?;
    let j = skip_ws(d, j);
    let (g, k) = parse_uint(d, j)?;
    let k = skip_ws(d, k);
    if k + 3 <= d.len() && &d[k..k + 3] == b"obj" {
        let after = k + 3;
        if after >= d.len() || d[after].is_ascii_alphanumeric() {
            return None;
        }
        return Some((n as u32, g as u16, after));
    }
    None
}

/// Prefasse : tout objet dont le corps est exclusivement un entier -> num => valeur.
/// Sert a resoudre un `/Length` indirect.
fn scan_int_objects(d: &[u8]) -> HashMap<u32, u32> {
    let mut map = HashMap::new();
    let mut i = 0usize;
    while i < d.len() {
        if let Some((num, _, after)) = match_obj_header(d, i) {
            let j = skip_ws(d, after);
            if let Some((v, k)) = parse_uint(d, j) {
                let k = skip_ws(d, k);
                if k + 6 <= d.len() && &d[k..k + 6] == b"endobj" && v <= u32::MAX as u64 {
                    map.insert(num, v as u32);
                }
            }
            i = after;
        } else {
            i += 1;
        }
    }
    map
}

// ---------------------------------------------------------------------------
// Extraction de valeurs dans un dictionnaire
// ---------------------------------------------------------------------------

fn dict_value_raw(dict: &[u8], key: &[u8]) -> Option<Vec<u8>> {
    let mut needle = Vec::with_capacity(key.len() + 1);
    needle.push(b'/');
    needle.extend_from_slice(key);
    let mut from = 0usize;
    while let Some(pos) = find_sub(dict, &needle, from) {
        let after_name = pos + needle.len();
        let c = dict.get(after_name).copied();
        let boundary_ok = match c {
            None => true,
            Some(b) => !(b.is_ascii_alphanumeric() || b == b'_' || b == b'.'),
        };
        if boundary_ok {
            let i = skip_ws(dict, after_name);
            if let Some(raw) = value_token(dict, i) {
                return Some(raw);
            }
        }
        from = pos + 1;
    }
    None
}

/// Lit un nom `/Type` et renvoie le nom brut (sans le `/`).
fn dict_name(dict: &[u8], key: &[u8]) -> Option<Vec<u8>> {
    let mut needle = Vec::with_capacity(key.len() + 1);
    needle.push(b'/');
    needle.extend_from_slice(key);
    let pos = find_sub(dict, &needle, 0)?;
    // Le nom ne doit pas etre la prefixe d'un nom plus long (ex: /Typeface).
    let after_name = pos + needle.len();
    if let Some(&c) = dict.get(after_name) {
        if c.is_ascii_alphanumeric() || c == b'_' {
            return None;
        }
    }
    let mut i = skip_ws(dict, after_name);
    if dict.get(i) == Some(&b'/') {
        i += 1;
    }
    let start = i;
    while i < dict.len() && (dict[i].is_ascii_alphanumeric() || dict[i] == b'_') {
        i += 1;
    }
    if i == start {
        return None;
    }
    Some(dict[start..i].to_vec())
}

/// Renvoie le token brut complet a partir de la position `i` :
/// `N G R` | `<< ... >>` equilibre | `[ ... ]` equilibre | `( ... )` echappe | nombre | nom.
fn value_token(d: &[u8], i: usize) -> Option<Vec<u8>> {
    if i >= d.len() {
        return None;
    }
    if let Some((_, _, after)) = match_ref(d, i) {
        return Some(d[i..after].to_vec());
    }
    let c = d[i];
    if c == b'<' && d.get(i + 1) == Some(&b'<') {
        return balanced(d, i, b'<', b'>');
    }
    if c == b'[' {
        return balanced(d, i, b'[', b']');
    }
    if c == b'(' {
        return literal_str(d, i);
    }
    if c.is_ascii_digit() || c == b'-' || c == b'+' || c == b'.' {
        let start = i;
        let mut j = i;
        while j < d.len() && (d[j].is_ascii_digit() || d[j] == b'.' || d[j] == b'-' || d[j] == b'+') {
            j += 1;
        }
        if j > start {
            return Some(d[start..j].to_vec());
        }
    }
    let start = i;
    let mut j = i;
    while j < d.len() && !(is_delim(d[j]) || d[j] == b' ' || d[j] == b'\n' || d[j] == b'\r' || d[j] == b'\t' || d[j] == 0) {
        j += 1;
    }
    if j > start {
        Some(d[start..j].to_vec())
    } else {
        None
    }
}

fn balanced(d: &[u8], start: usize, open: u8, close: u8) -> Option<Vec<u8>> {
    let mut depth = 0usize;
    let mut i = start;
    while i < d.len() {
        let c = d[i];
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return Some(d[start..=i].to_vec());
            }
        }
        i += 1;
    }
    None
}

fn literal_str(d: &[u8], start: usize) -> Option<Vec<u8>> {
    let mut depth = 0usize;
    let mut i = start;
    while i < d.len() {
        let c = d[i];
        if c == b'\\' {
            i += 2;
            continue;
        }
        if c == b'(' {
            depth += 1;
        } else if c == b')' {
            depth -= 1;
            if depth == 0 {
                return Some(d[start..=i].to_vec());
            }
        }
        i += 1;
    }
    None
}

// ---------------------------------------------------------------------------
// Analyse du document
// ---------------------------------------------------------------------------

type RawBody = (Vec<u8>, Option<Vec<u8>>, usize);

fn parse_body(
    d: &[u8],
    after: usize,
    ints: &HashMap<u32, u32>,
    num: u32,
) -> Result<RawBody, String> {
    let endobj = find_sub(d, b"endobj", after).ok_or_else(|| {
        format!("pdf: objet {num} non termine (endobj manquant)")
    })?;
    let stream_pos = find_sub(d, b"stream", after);
    if let Some(sp) = stream_pos {
        if sp < endobj {
            let dict = d[after..sp].to_vec();
            let mut start = sp + 6;
            if d.get(start) == Some(&b'\r') {
                start += 1;
            }
            if d.get(start) == Some(&b'\n') {
                start += 1;
            }
            let len = dict_value_raw(&dict, b"Length")
                .and_then(|raw| parse_uint(&raw, 0))
                .map(|(v, _)| v)
                .or_else(|| {
                    ints.get(&num)
                        .copied()
                        .map(u64::from)
                        .filter(|v| *v > 0)
                })
                .ok_or_else(|| format!("pdf: /Length irre solu pour l'objet {num}"))?;
            let len = len as usize;
            let end = start + len;
            if end > d.len() {
                return Err(format!("pdf: /Length de l'objet {num} depasse la fin du fichier"));
            }
            return Ok((dict, Some(d[start..end].to_vec()), end));
        }
    }
    Ok((d[after..endobj].to_vec(), None, endobj + 6))
}

fn parse_doc(path: &Path) -> Result<Doc, String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("pdf: lecture impossible de {} : {e}", path.display()))?;
    if !bytes.starts_with(b"%PDF") {
        return Err(format!(
            "pdf: {} n'est pas un fichier PDF (en-tete %PDF absent)",
            path.display()
        ));
    }
    let ints = scan_int_objects(&bytes);
    let mut objs: BTreeMap<u32, Obj> = BTreeMap::new();
    let mut i = 0usize;
    while i < bytes.len() {
        match match_obj_header(&bytes, i) {
            Some((num, _, after)) => {
                let (dict, stream, next) = parse_body(&bytes, after, &ints, num)?;
                objs.insert(num, Obj { dict, stream });
                i = next;
            }
            None => i += 1,
        }
    }
    // Rejets explicites : ObjStm / XRef / Encrypt.
    for (num, obj) in &objs {
        if dict_name(&obj.dict, b"Type").as_deref() == Some(b"ObjStm") {
            return Err(format!(
                "pdf: flux d'objets compresses (/Type /ObjStm) non supporte (objet {num})"
            ));
        }
        if dict_name(&obj.dict, b"Type").as_deref() == Some(b"XRef") {
            return Err(format!(
                "pdf: flux xref compresse (/Type /XRef) non supporte (objet {num})"
            ));
        }
        if dict_value_raw(&obj.dict, b"Encrypt").is_some() {
            return Err("pdf: document chiffre (/Encrypt) non supporte".to_string());
        }
    }
    // Racine du catalogue : via le trailer, sinon dernier recours /Type /Catalog.
    let root = if let Some(tr) = find_sub(&bytes, b"trailer", 0) {
        let zone_end = (tr + 4096).min(bytes.len());
        let zone = &bytes[tr..zone_end];
        if dict_value_raw(zone, b"Encrypt").is_some() {
            return Err("pdf: document chiffre (/Encrypt) non supporte".to_string());
        }
        dict_value_raw(zone, b"Root")
            .and_then(|raw| match_ref(&raw, 0))
            .map(|(n, _, _)| n)
    } else {
        None
    };
    let root = root.or_else(|| {
        objs.iter()
            .find(|(_, o)| dict_name(&o.dict, b"Type").as_deref() == Some(b"Catalog"))
            .map(|(n, _)| *n)
    });
    let root = root.ok_or_else(|| "pdf: catalogue /Root introuvable".to_string())?;
    if !objs.contains_key(&root) {
        return Err(format!("pdf: reference /Root {root} 0 R non resolvable"));
    }
    Ok(Doc { objs, root })
}

// ---------------------------------------------------------------------------
// Arbre de pages
// ---------------------------------------------------------------------------

fn kid_refs(dict: &[u8], key: &[u8]) -> Result<Vec<u32>, String> {
    let raw = dict_value_raw(dict, key).ok_or_else(|| "pdf: /Kids absent".to_string())?;
    // Le token doit etre un tableau equilibre.
    let inner = if raw.first() == Some(&b'[') && raw.last() == Some(&b']') {
        &raw[1..raw.len() - 1]
    } else {
        return Err("pdf: /Kids n'est pas un tableau".to_string());
    };
    let mut refs = Vec::new();
    let mut i = 0usize;
    while i < inner.len() {
        i = skip_ws(inner, i);
        if i >= inner.len() {
            break;
        }
        match match_ref(inner, i) {
            Some((n, _, after)) => {
                refs.push(n);
                i = after;
            }
            None => i += 1,
        }
    }
    Ok(refs)
}

fn collect_pages(
    doc: &Doc,
    node: u32,
    res: Option<Vec<u8>>,
    mb: Option<Vec<u8>>,
    out: &mut Vec<PageRef>,
) -> Result<(), String> {
    let obj = doc
        .objs
        .get(&node)
        .ok_or_else(|| format!("pdf: reference {node} 0 R non resolvable"))?;
    let dict = &obj.dict;
    let res = dict_value_raw(dict, b"Resources").or(res);
    let mb = dict_value_raw(dict, b"MediaBox").or(mb);
    let ty = dict_name(dict, b"Type");
    if ty.as_deref() == Some(b"Pages") {
        let kids = kid_refs(dict, b"Kids")?;
        for k in kids {
            collect_pages(doc, k, res.clone(), mb.clone(), out)?;
        }
    } else if ty.as_deref() == Some(b"Page") {
        out.push(PageRef {
            num: node,
            resources: res,
            mediabox: mb,
        });
    } else {
        return Err(format!("pdf: noeud {node} ni /Page ni /Pages"));
    }
    Ok(())
}

fn document_pages(doc: &Doc) -> Result<Vec<PageRef>, String> {
    let cat = doc
        .objs
        .get(&doc.root)
        .ok_or_else(|| format!("pdf: catalogue {root} introuvable", root = doc.root))?;
    let pages_id = dict_value_raw(&cat.dict, b"Pages")
        .and_then(|raw| match_ref(&raw, 0))
        .map(|(n, _, _)| n)
        .ok_or_else(|| "pdf: /Pages absent du catalogue".to_string())?;
    let mut out = Vec::new();
    collect_pages(doc, pages_id, None, None, &mut out)?;
    if out.is_empty() {
        return Err("pdf: aucune page trouvee".to_string());
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Greffe : renumerotation deterministe + serialisation
// ---------------------------------------------------------------------------

struct Graft {
    next_id: u32,
    map: HashMap<(usize, u32), u32>,
    queue: Vec<(usize, u32)>,
    out: BTreeMap<u32, Obj>,
}

impl Graft {
    fn slot(&mut self, doc: usize, num: u32) -> u32 {
        if let Some(&id) = self.map.get(&(doc, num)) {
            return id;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.map.insert((doc, num), id);
        self.queue.push((doc, num));
        id
    }

    fn rewrite(&mut self, doc: usize, raw: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(raw.len());
        let mut i = 0usize;
        while i < raw.len() {
            let at_boundary = i == 0 || matches!(raw[i - 1], b' ' | b'\t' | b'\r' | b'\n' | b'\x0c' | 0) || is_delim(raw[i - 1]);
            if at_boundary {
                if let Some((n, _, after)) = match_ref(raw, i) {
                    let id = self.slot(doc, n);
                    let _ = write!(out, "{id} 0 R");
                    i = after;
                    continue;
                }
            }
            out.push(raw[i]);
            i += 1;
        }
        out
    }

    fn drain(&mut self, docs: &[Doc]) -> Result<(), String> {
        while let Some((doc_idx, num)) = self.queue.pop() {
            let obj = docs[doc_idx]
                .objs
                .get(&num)
                .ok_or_else(|| format!("pdf: objet {num} 0 R absent du document {doc_idx}"))?;
            let id = self.map[&(doc_idx, num)];
            let rewritten = self.rewrite(doc_idx, &obj.dict);
            let final_dict = if let Some(s) = &obj.stream {
                ensure_stream_length(&rewritten, s.len())
            } else {
                rewritten
            };
            self.out.insert(
                id,
                Obj {
                    dict: final_dict,
                    stream: obj.stream.clone(),
                },
            );
        }
        Ok(())
    }
}

/// Retire l'entree exacte `/Length ...` (jamais `/Length1`, `/Length2`, etc.) d'un dictionnaire stream et reinjecte `/Length {len}` en direct.
fn ensure_stream_length(dict: &[u8], len: usize) -> Vec<u8> {
    let mut cleaned = dict.to_vec();
    let mut from = 0usize;
    while let Some(pos) = find_sub(&cleaned, b"/Length", from) {
        let after_name = pos + 7;
        let boundary_ok = match cleaned.get(after_name).copied() {
            None => true,
            Some(b) => !(b.is_ascii_alphanumeric() || b == b'_' || b == b'.'),
        };
        if !boundary_ok {
            from = after_name;
            continue;
        }
        let mut end = skip_ws(&cleaned, after_name);
        if let Some((_, _, after_ref)) = match_ref(&cleaned, end) {
            end = after_ref;
        } else if let Some((_, after_num)) = parse_uint(&cleaned, end) {
            end = after_num;
        }
        let mut next = Vec::with_capacity(cleaned.len());
        next.extend_from_slice(&cleaned[..pos]);
        next.extend_from_slice(&cleaned[end..]);
        cleaned = next;
        from = pos;
    }
    let trimmed_end = cleaned
        .iter()
        .rposition(|b| !matches!(*b, b' ' | b'\t' | b'\r' | b'\n' | b'\x0c' | 0))
        .map(|i| i + 1)
        .unwrap_or(0);
    let body = &cleaned[..trimmed_end];
    if let Some(close_at) = body.windows(2).rposition(|w| w == b">>") {
        let mut out = Vec::with_capacity(body.len() + 24);
        out.extend_from_slice(&body[..close_at]);
        let _ = write!(out, " /Length {len} ");
        out.extend_from_slice(&body[close_at..]);
        out
    } else {
        format!("<< /Length {len} >>").into_bytes()
    }
}

fn serialize(out: &BTreeMap<u32, Obj>) -> Vec<u8> {
    let mut buf: Vec<u8> = Vec::new();
    buf.extend_from_slice(b"%PDF-1.4\n");
    buf.extend_from_slice(&[0x25, 0xE2, 0xE3, 0xCF, 0xD3, 0x0A]);
    let mut offsets: BTreeMap<u32, usize> = BTreeMap::new();
    for (id, obj) in out {
        offsets.insert(*id, buf.len());
        let _ = writeln!(buf, "{id} 0 obj");
        buf.extend_from_slice(&obj.dict);
        buf.extend_from_slice(b"\n");
        if let Some(stream) = &obj.stream {
            buf.extend_from_slice(b"stream\n");
            buf.extend_from_slice(stream);
            buf.extend_from_slice(b"\nendstream\n");
        }
        buf.extend_from_slice(b"endobj\n");
    }
    let xref_off = buf.len();
    let max_id = offsets.keys().copied().max().unwrap_or(0);
    let size = max_id + 1;
    let _ = write!(buf, "xref\n0 {size}\n");
    buf.extend_from_slice(b"0000000000 65535 f \n");
    for id in 1..=max_id {
        if let Some(off) = offsets.get(&id) {
            let _ = writeln!(buf, "{:010} 00000 n ", off);
        } else {
            buf.extend_from_slice(b"0000000000 65535 f \n");
        }
    }
    let _ = write!(
        buf,
        "trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref_off}\n%%EOF\n"
    );
    buf
}

fn write_pdf(bytes: &[u8], output: &Path) -> Result<(), String> {
    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("pdf: creation du dossier impossible : {e}"))?;
        }
    }
    std::fs::write(output, bytes)
        .map_err(|e| format!("pdf: ecriture impossible de {} : {e}", output.display()))
}

/// Options de post-traitementappliquees aux pages lors du graft.
///
/// Chaque option porte une valeur scalaire associee a un sous-ensemble de pages
/// (`None` = toutes les pages). Cela permet d'etaler recadrage et rotation
/// sans dupliquer la boucle de graft.
#[derive(Default)]
struct PageOverrides<'a> {
    crop: Option<([f64; 4], Option<&'a std::collections::HashSet<usize>>)>,
    rotate: Option<(i32, Option<&'a std::collections::HashSet<usize>>)>,
}

fn build(
    docs: &[Doc],
    selection: &[(usize, usize)],
    output: &Path,
) -> Result<usize, String> {
    build_with_crop(docs, selection, PageOverrides::default(), output)
}

fn build_with_crop(
    docs: &[Doc],
    selection: &[(usize, usize)],
    overrides: PageOverrides<'_>,
    output: &Path,
) -> Result<usize, String> {
    let mut graft = Graft {
        next_id: 3,
        map: HashMap::new(),
        queue: Vec::new(),
        out: BTreeMap::new(),
    };
    let mut kids: Vec<u32> = Vec::new();
    for (out_idx, (doc_idx, page_idx)) in selection.iter().enumerate() {
        let pages = document_pages(&docs[*doc_idx])?;
        let page = pages
            .get(*page_idx)
            .ok_or_else(|| format!("pdf: page {} hors bornes", page_idx + 1))?;
        let page_id = graft.next_id;
        graft.next_id += 1;
        graft.map.insert((*doc_idx, page.num), page_id);
        let src = docs[*doc_idx]
            .objs
            .get(&page.num)
            .ok_or_else(|| format!("pdf: page {} introuvable", page.num))?;
        let contents_ref = dict_value_raw(&src.dict, b"Contents")
            .and_then(|raw| match_ref(&raw, 0))
            .map(|(n, _, _)| n)
            .ok_or_else(|| format!("pdf: page {} sans /Contents resolvable", page.num))?;
        let crop_box_bytes = overrides.crop.and_then(|(b, subset)| {
            let apply = match subset {
                Some(set) => set.contains(page_idx),
                None => true,
            };
            let _ = out_idx;
            apply.then(|| format!("[{:.2} {:.2} {:.2} {:.2}]", b[0], b[1], b[2], b[3]).into_bytes())
        });
        let mb = if let Some(ref cb) = crop_box_bytes {
            Some(cb.clone())
        } else {
            page.mediabox.as_ref().map(|raw| graft.rewrite(*doc_idx, raw))
        };
        let res = page.resources.as_ref().map(|raw| graft.rewrite(*doc_idx, raw));
        let mut dict: Vec<u8> = Vec::new();
        dict.extend_from_slice(b"<< /Type /Page /Parent 2 0 R");
        if let Some(mb) = &mb {
            dict.extend_from_slice(b" /MediaBox ");
            dict.extend_from_slice(mb);
        }
        if let Some(ref cb) = crop_box_bytes {
            dict.extend_from_slice(b" /CropBox ");
            dict.extend_from_slice(cb);
        }
        if let Some((deg, subset)) = overrides.rotate {
            let apply = match subset {
                Some(set) => set.contains(page_idx),
                None => true,
            };
            if apply {
                dict.extend_from_slice(format!(" /Rotate {deg}").as_bytes());
            }
        }
        if let Some(res) = &res {
            dict.extend_from_slice(b" /Resources ");
            dict.extend_from_slice(res);
        }
        let content_id = graft.slot(*doc_idx, contents_ref);
        dict.extend_from_slice(b" /Contents ");
        dict.extend_from_slice(content_id.to_string().as_bytes());
        dict.extend_from_slice(b" 0 R >>");
        graft.out.insert(page_id, Obj { dict, stream: None });
        kids.push(page_id);
    }
    graft.drain(docs)?;
    graft.out.insert(
        1,
        Obj {
            dict: b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            stream: None,
        },
    );
    let kids_str: Vec<String> = kids.iter().map(|k| format!("{k} 0 R")).collect();
    graft.out.insert(
        2,
        Obj {
            dict: format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids_str.join(" "), kids.len())
                .into_bytes(),
            stream: None,
        },
    );
    let bytes = serialize(&graft.out);
    write_pdf(&bytes, output)?;
    Ok(kids.len())
}

// ---------------------------------------------------------------------------
// API publique
// ---------------------------------------------------------------------------

/// Fusionne plusieurs PDF en un seul document, dans l'ordre des `inputs`.
/// Retourne le nombre total de pages fusionnees.
pub fn merge_pdfs(inputs: &[&Path], output: &Path) -> Result<usize, String> {
    if inputs.is_empty() {
        return Err("pdf_merge: aucun fichier d'entree fourni".to_string());
    }
    let docs: Vec<Doc> = inputs.iter().map(|p| parse_doc(p)).collect::<Result<_, _>>()?;
    let mut selection: Vec<(usize, usize)> = Vec::new();
    for (doc_idx, doc) in docs.iter().enumerate() {
        let pages = document_pages(doc)?;
        for page_idx in 0..pages.len() {
            selection.push((doc_idx, page_idx));
        }
    }
    if selection.is_empty() {
        return Err("pdf_merge: aucune page a fusionner".to_string());
    }
    build(&docs, &selection, output)
}

fn parse_page_spec(spec: &str, total: usize) -> Result<Vec<usize>, String> {
    if spec.trim().is_empty() {
        return Err("pdf_split: page_spec vide".to_string());
    }
    let mut pages: Vec<usize> = Vec::new();
    for part in spec.split(',') {
        let part = part.trim();
        if part.is_empty() {
            return Err("pdf_split: segment vide dans page_spec".to_string());
        }
        if let Some((a_s, b_s)) = part.split_once('-') {
            let a: usize = a_s.trim().parse().map_err(|_| {
                format!("pdf_split: plage invalide '{part}'")
            })?;
            let b: usize = b_s.trim().parse().map_err(|_| {
                format!("pdf_split: plage invalide '{part}'")
            })?;
            if a == 0 || b == 0 || b < a {
                return Err(format!("pdf_split: plage invalide '{part}'"));
            }
            for p in a..=b {
                pages.push(p);
            }
        } else {
            let n: usize = part
                .parse()
                .map_err(|_| format!("pdf_split: segment invalide '{part}'"))?;
            if n == 0 {
                return Err(format!("pdf_split: segment invalide '{part}'"));
            }
            pages.push(n);
        }
    }
    if pages.is_empty() {
        return Err("pdf_split: aucune page demandee".to_string());
    }
    for p in &pages {
        if *p > total {
            return Err(format!(
                "pdf_split: page {p} hors bornes (document de {total} page(s))"
            ));
        }
    }
    Ok(pages)
}

/// Extrait une selection de pages (`page_spec` 1-based, ex `"1-2,4"`).
/// Retourne le nombre de pages ecrites.
pub fn split_pdf(input: &Path, page_spec: &str, output: &Path) -> Result<usize, String> {
    let doc = parse_doc(input)?;
    let pages = document_pages(&doc)?;
    let wanted = parse_page_spec(page_spec, pages.len())?;
    let selection: Vec<(usize, usize)> = wanted.iter().map(|p| (0usize, p - 1)).collect();
    build(&[doc], &selection, output)
}

/// Recadre (crop) les pages d'un PDF au rectangle `[x0, y0, x1, y1]` en points PDF (origine en bas a gauche).
/// Si `page_spec` est `None` ou `"all"`, toutes les pages sont recadrees ; sinon seules les pages
/// demandees (ex: `"1-2,4"`) sont recadrees tout en conservant l'ensemble du document.
pub fn crop_pdf(
    input: &Path,
    box_pts: [f64; 4],
    page_spec: Option<&str>,
    output: &Path,
) -> Result<usize, String> {
    if box_pts.iter().any(|v| !v.is_finite())
        || box_pts[0] < 0.0
        || box_pts[1] < 0.0
        || box_pts[2] <= box_pts[0]
        || box_pts[3] <= box_pts[1]
    {
        return Err(format!(
            "pdf_crop: rectangle invalide {:?} (requis: valeurs finies >= 0 avec x1 > x0 et y1 > y0)",
            box_pts
        ));
    }
    let doc = parse_doc(input)?;
    let pages = document_pages(&doc)?;
    let selection: Vec<(usize, usize)> = (0..pages.len()).map(|idx| (0, idx)).collect();
    let subset: Option<std::collections::HashSet<usize>> = match page_spec.map(str::trim) {
        None | Some("") | Some("all") => None,
        Some(spec) => {
            let nums = parse_page_spec(spec, pages.len())?;
            Some(nums.into_iter().map(|n| n - 1).collect())
        }
    };
    build_with_crop(
        &[doc],
        &selection,
        PageOverrides {
            crop: Some((box_pts, subset.as_ref())),
            ..Default::default()
        },
        output,
    )
}

/// Pivot (`/Rotate`) de `degrees` degres des pages d'un PDF.
///
/// `degrees` doit valoir 90, 180 ou 270 ; toute autre valeur est rejetee
/// explicitement (aucun fallback silencieux). Si `page_spec` vaut `None`,
/// `Some("")` ou `Some("all")`, toutes les pages sont pivotées ; sinon seules
/// les pages demandees (ex: `"1-2,4"`) le sont, l'ensemble du document etant
/// conserve.
pub fn rotate_pdf(
    input: &Path,
    degrees: i32,
    page_spec: Option<&str>,
    output: &Path,
) -> Result<usize, String> {
    if !matches!(degrees, 90 | 180 | 270) {
        return Err(format!(
            "pdf_rotate: angle invalide {degrees} (valeurs acceptees : 90, 180, 270)"
        ));
    }
    let doc = parse_doc(input)?;
    let pages = document_pages(&doc)?;
    let selection: Vec<(usize, usize)> = (0..pages.len()).map(|idx| (0, idx)).collect();
    let subset: Option<std::collections::HashSet<usize>> = match page_spec.map(str::trim) {
        None | Some("") | Some("all") => None,
        Some(spec) => {
            let nums = parse_page_spec(spec, pages.len())?;
            Some(nums.into_iter().map(|n| n - 1).collect())
        }
    };
    build_with_crop(
        &[doc],
        &selection,
        PageOverrides {
            rotate: Some((degrees, subset.as_ref())),
            ..Default::default()
        },
        output,
    )
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// PDF minimal valide produit en dur.
    ///
    /// ids : `1 = Catalog`, `2 = Pages`, puis pour `i in 1..=pages` :
    /// `page_id = 1 + 2*i`, `content_id = 2 + 2*i`.
    /// `inherit = true` : le dictionnaire `/Pages` porte `/MediaBox` et
    /// `/Resources`, chaque `/Page` n'en porte aucun (heritage a resilver).
    /// `broken_contents = true` : chaque page pointe `/Contents 99 0 R`
    /// (99 inexistant) -> doit faire echouer la fusion.
    fn synth_pdf(pages: usize, marker: &str, inherit: bool, broken_contents: bool) -> Vec<u8> {
        let n = pages;
        let total_ids = 2 + 2 * (n as u32);
        let mut objs: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
        let mut kids: Vec<u32> = Vec::new();
        for i in 1..=n {
            let page_id = 1 + 2 * (i as u32);
            let content_id = 2 + 2 * (i as u32);
            kids.push(page_id);
            let contents_ref = if broken_contents {
                "/Contents 99 0 R".to_string()
            } else {
                format!("/Contents {content_id} 0 R")
            };
            let page_dict = if inherit {
                format!("<< /Type /Page /Parent 2 0 R {contents_ref} >>")
            } else {
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> {contents_ref} >>"
                )
            };
            objs.insert(page_id, page_dict.into_bytes());
            let stream = format!("BT /F1 12 Tf 72 700 Td ({marker} text {i}) Tj ET");
            objs.insert(content_id, {
                let mut v = b"<< ".to_vec();
                v.extend_from_slice(format!("/Length {}", stream.len()).as_bytes());
                v.extend_from_slice(b" >>\nstream\n");
                v.extend_from_slice(stream.as_bytes());
                v
            });
        }
        let pages_dict = if inherit {
            format!(
                "<< /Type /Pages /Kids [{}] /Count {n} /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> >>",
                kids.iter().map(|k| format!("{k} 0 R")).collect::<Vec<_>>().join(" ")
            )
        } else {
            format!(
                "<< /Type /Pages /Kids [{}] /Count {n} >>",
                kids.iter().map(|k| format!("{k} 0 R")).collect::<Vec<_>>().join(" ")
            )
        };
        objs.insert(2, pages_dict.into_bytes());
        objs.insert(1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());

        let mut buf: Vec<u8> = Vec::new();
        buf.extend_from_slice(b"%PDF-1.4\n");
        buf.extend_from_slice(&[0x25, 0xE2, 0xE3, 0xCF, 0xD3, 0x0A]);
        let mut offsets: BTreeMap<u32, usize> = BTreeMap::new();
        for id in 1..=total_ids {
            offsets.insert(id, buf.len());
            let _ = writeln!(buf, "{id} 0 obj");
            let dict = &objs[&id];
            if let Some(pos) = find_sub(dict, b"stream", 0) {
                buf.extend_from_slice(&dict[..pos]);
                buf.extend_from_slice(b"stream\n");
                buf.extend_from_slice(&dict[pos + 7..]);
            } else {
                buf.extend_from_slice(dict);
                buf.extend_from_slice(b"\n");
            }
            buf.extend_from_slice(b"endobj\n");
        }
        let xref_off = buf.len();
        let _ = write!(buf, "xref\n0 {}\n", total_ids + 1);
        buf.extend_from_slice(b"0000000000 65535 f \n");
        for id in 1..=total_ids {
            let _ = writeln!(buf, "{:010} 00000 n ", offsets[&id]);
        }
        let _ = write!(
            buf,
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_off}\n%%EOF\n",
            total_ids + 1
        );
        buf
    }

    fn pos(hay: &[u8], needle: &[u8]) -> usize {
        find_sub(hay, needle, 0).unwrap_or_else(|| panic!("motif absent : {}", String::from_utf8_lossy(needle)))
    }

    fn tmp_path(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("earnest_pdf_manip_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        dir.join(name)
    }

    /// C1 : fusion de deux PDF multi-pages avec earnest_pdf.
    #[test]
    fn merge_two_multipage_pdfs_keeps_all_pages_and_markers() {
        let a_bytes = synth_pdf(2, "DOCA", false, false);
        let a_path = tmp_path("a.pdf");
        std::fs::write(&a_path, &a_bytes).unwrap();

        let spec = crate::PdfSpec {
            title: "DOCBRAVO".to_string(),
            subtitle: Some("Synthese".to_string()),
            author: Some("Earnest".to_string()),
            sections: vec![crate::PdfSection {
                heading: Some("Introduction".to_string()),
                level: 1,
                paragraphs: vec!["Contenu bravo".to_string()],
                bullets: vec!["Point".to_string()],
                table: None,
            }],
        };
        let b_path = tmp_path("b.pdf");
        let written = crate::create_pdf(&b_path, &spec).unwrap();
        assert!(written > 0);
        let b_bytes = std::fs::read(&b_path).unwrap();
        // Nombre de pages reel du document B genere par earnest_pdf.
        let b_pages = count_pages_of(&b_bytes);
        assert!(b_pages >= 1);

        let out = tmp_path("merged.pdf");
        let total = merge_pdfs(&[a_path.as_path(), b_path.as_path()], &out).unwrap();
        assert_eq!(total, 2 + b_pages);

        let merged = std::fs::read(&out).unwrap();
        // Compte de pages : /Type /Page (pas /Pages).
        let page_objs = count_occurrences(&merged, b"/Type /Page ");
        assert_eq!(page_objs, total, "objet /Type /Page attendu {total}");
        let count_str = format!("/Count {total}");
        assert!(
            merged.windows(count_str.len()).any(|w| w == count_str.as_bytes()),
            "/Count {total} attendu"
        );
        // Ordre : document A complet avant B.
        let p1 = pos(&merged, b"DOCA text 1");
        let p2 = pos(&merged, b"DOCA text 2");
        let pb = pos(&merged, b"DOCBRAVO");
        assert!(p1 < p2, "DOCA text 1 avant DOCA text 2");
        assert!(p2 < pb, "document A complet avant DOCBRAVO");
        // Table xref : chaque entree (index >= 1) pointe exactement sur `{n} 0 obj`.
        let xref_at = pos(&merged, b"xref\n0 ");
        let mut cursor = xref_at + 5; // juste apres "xref\n"
        while cursor < merged.len() && merged[cursor] != b'\n' {
            cursor += 1;
        }
        cursor += 1; // debut entree 0
        let mut verified = 0usize;
        let mut obj_num = 0u32;
        while cursor < merged.len() && merged[cursor].is_ascii_digit() {
            let line_end = find_sub(&merged, b"\n", cursor).unwrap_or(merged.len());
            let entry = std::str::from_utf8(&merged[cursor..line_end]).unwrap().trim();
            let mut parts = entry.split_whitespace();
            let off: usize = parts.next().unwrap().parse().unwrap();
            let _gen = parts.next().unwrap();
            let flag = parts.next().unwrap();
            if obj_num >= 1 && flag == "n" {
                let header = format!("{obj_num} 0 obj");
                assert_eq!(
                    &merged[off..off + header.len()],
                    header.as_bytes(),
                    "xref entete {obj_num} pointe au mauvais offset"
                );
                verified += 1;
            }
            obj_num += 1;
            cursor = line_end + 1;
        }
        assert!(verified >= total, "au moins {total} objets xref verifies, obtenu {verified}");
    }

    fn count_occurrences(hay: &[u8], needle: &[u8]) -> usize {
        let mut count = 0;
        let mut from = 0;
        while let Some(p) = find_sub(hay, needle, from) {
            count += 1;
            from = p + 1;
        }
        count
    }

    fn count_pages_of(bytes: &[u8]) -> usize {
        count_occurrences(bytes, b"/Type /Page ")
    }

    /// C2 : preservation de l'heritage /Resources et /MediaBox.
    #[test]
    fn merge_preserves_inherited_resources_and_mediabox() {
        let src = synth_pdf(2, "INH", true, false);
        let p = tmp_path("inh.pdf");
        std::fs::write(&p, &src).unwrap();
        let out = tmp_path("inh_merged.pdf");
        let total = merge_pdfs(&[p.as_path()], &out).unwrap();
        assert_eq!(total, 2);
        let merged = std::fs::read(&out).unwrap();

        // Chaque objet /Type /Page fusionne porte /MediaBox ET /Resources
        // dans son propre dictionnaire (pas un contains global).
        let mut from = 0;
        let mut checked = 0;
        while let Some(p) = find_sub(&merged, b"/Type /Page ", from) {
            // Remonter au debut du dictionnaire de l'objet.
            let obj_start = merged[..p]
                .iter()
                .rposition(|&b| b == b'\n')
                .map(|nl| nl + 1)
                .unwrap_or(0);
            let obj_end = find_sub(&merged, b"endobj", p).unwrap_or(merged.len());
            let dict = &merged[obj_start..obj_end];
            assert!(
                dict.windows(9).any(|w| w == b"/MediaBox"),
                "chaque /Page doit porter /MediaBox"
            );
            assert!(
                dict.windows(10).any(|w| w == b"/Resources"),
                "chaque /Page doit porter /Resources"
            );
            checked += 1;
            from = p + 1;
        }
        assert_eq!(checked, 2, "deux pages fusionnees");

        // Flux binaire present a l'identique (aucune reecriture dans le stream).
        assert!(
            merged.windows(b"BT /F1 12 Tf 72 700 Td (INH text 1) Tj ET".len())
                .any(|w| w == b"BT /F1 12 Tf 72 700 Td (INH text 1) Tj ET"),
            "flux INH text 1 intact"
        );
        assert!(
            merged.windows(b"BT /F1 12 Tf 72 700 Td (INH text 2) Tj ET".len())
                .any(|w| w == b"BT /F1 12 Tf 72 700 Td (INH text 2) Tj ET"),
            "flux INH text 2 intact"
        );

        // /Contents 99 0 R inexistant -> rejet explicite.
        let broken = synth_pdf(2, "BROKEN", false, true);
        let bp = tmp_path("broken.pdf");
        std::fs::write(&bp, &broken).unwrap();
        let bout = tmp_path("broken_merged.pdf");
        let err = merge_pdfs(&[bp.as_path()], &bout);
        assert!(err.is_err(), "un /Contents 99 0 R inexistant doit etre rejete");
        assert!(!err.unwrap_err().is_empty());
    }

    /// C3 : split_pdf respecte l'ordre demande.
    #[test]
    fn split_pdf_respects_requested_order() {
        let src = synth_pdf(2, "ORD", false, false);
        let p = tmp_path("ord.pdf");
        std::fs::write(&p, &src).unwrap();
        let out = tmp_path("ord_split.pdf");
        let n = split_pdf(&p, "2,1", &out).unwrap();
        assert_eq!(n, 2);
        let bytes = std::fs::read(&out).unwrap();
        assert!(bytes.windows(8).any(|w| w == b"/Count 2"), "/Count 2 attendu");
        let p2 = pos(&bytes, b"ORD text 2");
        let p1 = pos(&bytes, b"ORD text 1");
        assert!(p2 < p1, "page 2 avant page 1 (ordre demande 2,1)");
    }

    /// C4 : rejets explicites.
    #[test]
    fn rejects_encrypted_objstm_out_of_bounds_and_empty_spec() {
        // /Encrypt injecte dans le dictionnaire trailer << ... >>.
        let base = synth_pdf(1, "ENC", false, false);
        let trailer_pos = find_sub(&base, b"trailer", 0).unwrap();
        let dict_open = find_sub(&base, b"<<", trailer_pos).unwrap() + 2;
        let mut with_encrypt = Vec::new();
        with_encrypt.extend_from_slice(&base[..dict_open]);
        with_encrypt.extend_from_slice(b" /Encrypt << /Filter /Standard >> ");
        with_encrypt.extend_from_slice(&base[dict_open..]);
        let ep = tmp_path("enc.pdf");
        std::fs::write(&ep, &with_encrypt).unwrap();
        let eout = tmp_path("enc_merged.pdf");
        let err = merge_pdfs(&[ep.as_path()], &eout);
        let msg = err.unwrap_err();
        assert!(msg.contains("Encrypt"), "rejet /Encrypt attendu, obtenu : {msg}");

        // /Type /ObjStm injecte.
        let mut objstm = base.clone();
        let eof = find_sub(&objstm, b"%%EOF", 0).unwrap();
        objstm.truncate(eof);
        objstm.extend_from_slice(b"\n7 0 obj\n<< /Type /ObjStm /N 1 /First 0 /Length 0 >>\nendobj\n");
        let op = tmp_path("objstm.pdf");
        std::fs::write(&op, &objstm).unwrap();
        let oout = tmp_path("objstm_merged.pdf");
        let err = merge_pdfs(&[op.as_path()], &oout);
        let msg = err.unwrap_err();
        assert!(msg.contains("ObjStm"), "rejet /ObjStm attendu, obtenu : {msg}");

        // Page hors bornes.
        let p = tmp_path("oob.pdf");
        std::fs::write(&p, &base).unwrap();
        let out = tmp_path("oob_out.pdf");
        let err = split_pdf(&p, "5", &out);
        let msg = err.unwrap_err();
        assert!(msg.contains("hors bornes"), "rejet hors bornes attendu, obtenu : {msg}");

        // page_spec vide.
        let err = split_pdf(&p, "   ", &out);
        assert!(err.is_err(), "page_spec vide doit etre rejetee");
        // inputs vides.
        let err = merge_pdfs(&[], &out);
        assert!(err.is_err(), "inputs vides doit etre rejete");
    }

    #[test]
    fn crop_pdf_sets_mediabox_and_cropbox_and_rejects_invalid_box() {
        let raw = synth_pdf(2, "CRP", false, false);
        let inp = tmp_path("crop_in.pdf");
        std::fs::write(&inp, &raw).unwrap();
        let out = tmp_path("crop_out.pdf");

        let count = crop_pdf(&inp, [40.0, 50.0, 500.0, 750.0], Some("2"), &out).unwrap();
        assert_eq!(count, 2);
        let bytes = std::fs::read(&out).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("/MediaBox [40.00 50.00 500.00 750.00]"), "MediaBox recadree attendue");
        assert!(text.contains("/CropBox [40.00 50.00 500.00 750.00]"), "CropBox recadree attendue");
        assert!(text.contains("/MediaBox [0 0 595 842]"), "page 1 non recadree doit garder son format");

        assert!(crop_pdf(&inp, [100.0, 100.0, 50.0, 200.0], None, &tmp_path("bad_crop.pdf")).is_err());
    }

    /// pdf_rotate : pose `/Rotate 90` sur la page cible, conserve les pages non
    /// ciblees, rejette explicitement un angle invalide (45).
    #[test]
    fn rotate_pdf_sets_rotate_and_rejects_invalid_angle() {
        let raw = synth_pdf(2, "ROT", false, false);
        let inp = tmp_path("rot_in.pdf");
        std::fs::write(&inp, &raw).unwrap();
        let out = tmp_path("rot_out.pdf");

        let count = rotate_pdf(&inp, 90, Some("1"), &out).unwrap();
        assert_eq!(count, 2, "toutes les pages du document sont conservees");
        let bytes = std::fs::read(&out).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert_eq!(
            count_occurrences(&bytes, b"/Rotate 90"),
            1,
            "seule la page ciblee porte /Rotate 90"
        );
        assert!(text.contains("ROT text 1"), "marqueur page 1 present");
        assert!(text.contains("ROT text 2"), "marqueur page 2 present (non ciblee conservee)");
        assert!(!text.contains("/Rotate 180"), "la page non ciblee n'est pas tournee");

        // page_spec None => toutes les pages pivotent
        let out_all = tmp_path("rot_all.pdf");
        let all_count = rotate_pdf(&inp, 270, None, &out_all).unwrap();
        assert_eq!(all_count, 2);
        let all = std::fs::read(&out_all).unwrap();
        assert_eq!(count_occurrences(&all, b"/Rotate 270"), 2, "les 2 pages portent /Rotate 270");

        // angle invalide rejete explicitement, sans ecrire de fichier
        let bad = tmp_path("rot_bad.pdf");
        let err = rotate_pdf(&inp, 45, None, &bad).unwrap_err();
        assert!(err.contains("45"), "rejet de 45 degres attendu, obtenu : {err}");
        assert!(!bad.exists(), "aucun fichier ne doit etre produit sur angle invalide");
    }
}