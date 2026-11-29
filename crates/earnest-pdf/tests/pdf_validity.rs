//! Tests de validite structurelle du PDF 1.4 engendre.
//!
//! Couvre : header / trailer / marqueur de fin, exactitude de chaque offset de
//! la table xref, encodage WinAnsiEncoding des accents francais et echappement
//! des delimiteurs de chaine litterale (parentheses et antislash).
//!
//! Aucun antislash n'est ecrit en dur dans ce fichier : les octets sensibles
//! sont references par leur code (`BACKSLASH`, `LPAREN`, `RPAREN`) afin que les
//! assertions ne puissent pas etre faussees par l'echappement du source Rust.

use earnest_pdf::{create_pdf, PdfSection, PdfSpec};

const BACKSLASH: u8 = 0x5C;
const LPAREN: u8 = 0x28;
const RPAREN: u8 = 0x29;
const LF: u8 = 0x0A;
const CR: u8 = 0x0D;
const TAB: u8 = 0x09;

fn render(name: &str, spec: &PdfSpec) -> Vec<u8> {
    let mut path = std::env::temp_dir();
    path.push(format!("earnest-pdf-{}-{}.pdf", name, std::process::id()));
    let written = create_pdf(&path, spec).expect("le PDF doit etre genere");
    let bytes = std::fs::read(&path).expect("le PDF doit etre relu");
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        written as usize,
        bytes.len(),
        "le nombre d'octets retourne doit egaler la taille du fichier"
    );
    bytes
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    find(haystack, needle).is_some()
}

fn sample_spec() -> PdfSpec {
    PdfSpec {
        title: "Rapport annuel".to_string(),
        subtitle: Some("Synthese des indicateurs".to_string()),
        author: Some("Equipe Earnest".to_string()),
        sections: vec![PdfSection {
            heading: Some("Introduction".to_string()),
            level: 1,
            paragraphs: vec![
                "Caracteres accentues : é è ê à ç ù et le montant de 12 € HT.".to_string(),
                "Deuxieme paragraphe de controle.".to_string(),
            ],
            bullets: vec!["Premier point".to_string()],
            table: None,
        }],
    }
}

fn parse_startxref(bytes: &[u8]) -> usize {
    let marker = b"startxref";
    let at = bytes
        .windows(marker.len())
        .rposition(|w| w == marker)
        .expect("le trailer doit contenir startxref");
    let digits: Vec<u8> = bytes[at + marker.len()..]
        .iter()
        .copied()
        .skip_while(u8::is_ascii_whitespace)
        .take_while(u8::is_ascii_digit)
        .collect();
    std::str::from_utf8(&digits)
        .expect("offset ASCII")
        .parse()
        .expect("offset numerique")
}

/// Offsets declares par la table xref, index 0 = entree libre (ignored).
fn xref_offsets(bytes: &[u8]) -> Vec<usize> {
    let start = parse_startxref(bytes);
    assert_eq!(
        &bytes[start..start + 4],
        b"xref",
        "startxref doit pointer exactement sur la table xref"
    );
    assert!(
        matches!(bytes[start + 4], LF | CR | b' '),
        "le mot cle xref doit etre suivi d'un separateur"
    );

    // Le mot cle est suivi d'un saut de ligne : on le consomme avant l'en-tete.
    let mut cursor = start + 4;
    while cursor < bytes.len() && matches!(bytes[cursor], LF | CR) {
        cursor += 1;
    }
    let tail = &bytes[cursor..];
    let line_end = tail
        .iter()
        .position(|b| *b == LF)
        .expect("ligne d'en-tete xref terminee par un saut de ligne");
    let header = std::str::from_utf8(&tail[..line_end]).expect("en-tete xref ASCII");
    let mut parts = header.split_whitespace();
    assert_eq!(parts.next(), Some("0"), "la sous-section doit demarrer a 0");
    let size: usize = parts
        .next()
        .expect("nombre d'objets declare")
        .parse()
        .expect("nombre d'objets numerique");
    assert_eq!(parts.next(), None, "en-tete xref exactement '0 N'");

    let entries = &tail[line_end + 1..];
    assert!(
        entries.len() >= size * 20,
        "la table xref doit contenir {size} entrees de 20 octets"
    );

    let mut offsets = Vec::with_capacity(size);
    for index in 0..size {
        let entry = &entries[index * 20..index * 20 + 20];
        let text = std::str::from_utf8(entry).expect("entree xref ASCII");
        assert_eq!(
            text.len(),
            20,
            "chaque entree xref fait exactement 20 octets (objet {index})"
        );
        assert_eq!(
            &entry[10..11],
            b" ",
            "l'offset doit etre suivi d'un espace (objet {index})"
        );
        assert_eq!(
            &entry[18..20],
            &[b' ', LF],
            "l'entree doit se terminer par espace + saut de ligne (objet {index})"
        );
        let offset: usize = text[..10].parse().expect("offset numerique");
        let generation = &text[11..16];
        let kind = text[17..18].to_ascii_lowercase();
        if index == 0 {
            assert_eq!(offset, 0, "l'entree libre a l'offset zero");
            assert_eq!(generation, "65535", "la generation libre vaut 65535");
            assert_eq!(kind, "f", "l'entree libre est marquee f");
        } else {
            assert_eq!(generation, "00000", "la generation vaut 00000");
            assert_eq!(kind, "n", "tout objet reel est marque n");
            assert!(
                offset > 0 && offset < bytes.len(),
                "l'offset de l'objet {index} doit tomber dans le fichier"
            );
        }
        offsets.push(offset);
    }
    offsets
}

#[test]
fn pdf_header_and_eof_are_valid() {
    let bytes = render("header", &sample_spec());

    assert!(
        bytes.starts_with(b"%PDF-1.4"),
        "le fichier doit commencer par le header PDF 1.4"
    );
    let tail = &bytes[bytes.len() - 6..];
    assert_eq!(
        tail,
        b"%%EOF\n".as_slice(),
        "le fichier doit se terminer par le marqueur de fin"
    );
    assert_eq!(
        bytes.windows(5).filter(|w| *w == b"%%EOF").count(),
        1,
        "le marqueur de fin doit apparaitre une seule fois"
    );
    assert!(contains(&bytes, b"trailer"), "le trailer doit etre present");
    assert!(
        contains(&bytes, b"/Type /Catalog"),
        "le catalogue doit etre declare"
    );
    assert!(
        contains(&bytes, b"/Type /Pages"),
        "l'arbre des pages doit etre declare"
    );
    assert!(
        contains(&bytes, b"/MediaBox [0 0 595 842]"),
        "le format doit etre A4 en points"
    );
    assert!(
        contains(&bytes, b"/Size"),
        "le trailer doit declarer /Size"
    );
    assert!(
        contains(&bytes, b"/Root 1 0 R"),
        "le trailer doit referencer le catalogue"
    );
}

#[test]
fn xref_offsets_point_to_object_headers() {
    let bytes = render("xref", &sample_spec());
    let offsets = xref_offsets(&bytes);
    assert!(
        offsets.len() >= 8,
        "un document avec une page expose au moins 8 objets"
    );

    for (id, offset) in offsets.iter().enumerate().skip(1) {
        assert!(
            *offset < bytes.len(),
            "l'offset de l'objet {id} doit rester dans le fichier"
        );
        let expected = format!("{id} 0 obj");
        let found = &bytes[*offset..];
        assert!(
            found.starts_with(expected.as_bytes()),
            "l'offset de l'objet {id} doit pointer exactement sur '{expected}'"
        );
        let after = *offset + expected.len();
        assert!(
            after >= bytes.len() || matches!(bytes[after], LF | CR | b' '),
            "le header d'objet {id} doit etre suivi d'un separateur"
        );
    }

    // Le startxref, relu, doit retomber sur le meme point d'entree.
    let start = parse_startxref(&bytes);
    assert!(bytes[start..].starts_with(b"xref"));
    // Chaque objet annonce est unique et ordonne dans le fichier.
    let mut sorted = offsets[1..].to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(
        sorted.len(),
        offsets.len() - 1,
        "deux objets ne peuvent pas partager le meme offset"
    );
}

#[test]
fn french_accents_use_winansi_single_bytes() {
    let bytes = render("accents", &sample_spec());

    assert_eq!(
        bytes
            .windows(b"/Encoding /WinAnsiEncoding".len())
            .filter(|w| *w == b"/Encoding /WinAnsiEncoding")
            .count(),
        3,
        "F1, F2 et F3 doivent toutes declarer WinAnsiEncoding"
    );

    for code in [0xE9u8, 0xE8, 0xEA, 0xE0, 0xE7, 0xF9, 0x80] {
        assert!(
            bytes.contains(&code),
            "l'octet WinAnsi 0x{code:02X} doit etre present dans le flux"
        );
    }

    assert_eq!(
        find(&bytes, &[0xC3]),
        None,
        "aucun accent ne doit etre encode en UTF-8 (0xC3)"
    );
    assert_eq!(
        find(&bytes, &[0xE2, 0x82, 0xAC]),
        None,
        "l'euro ne doit pas etre encode en UTF-8"
    );
    // Le mot accentue doit etre retrouve octet par octet en WinAnsi.
    assert!(
        contains(&bytes, b"Caract"),
        "le texte des paragraphes doit etre present"
    );
    assert!(
        contains(&bytes, &[0xE9, b' ', 0xE8, b' ', 0xEA]),
        "la suite e-aigu, e-grave, e-circonflexe doit etre encodee en mono-octet"
    );
}

/// Verifie la bonne formation de toutes les chaines litterales `( ... )`
/// du fichier : parentheses equilibrees, delimiteurs internes echappes,
/// aucun octet de controle brut.
fn check_string_literals(bytes: &[u8]) {
    let mut index = 0;
    let mut open_literal = false;
    while index < bytes.len() {
        let byte = bytes[index];
        if open_literal {
            match byte {
                BACKSLASH => {
                    let escaped = *bytes
                        .get(index + 1)
                        .expect("un antislash ne peut pas clore le fichier");
                    assert!(
                        matches!(escaped, LPAREN | RPAREN | BACKSLASH),
                        "seuls les delimiteurs et l'antislash sont echappes (vu 0x{escaped:02X})"
                    );
                    index += 2;
                    continue;
                }
                LPAREN => panic!("parenthese ouvrante non echappee a l'index {index}"),
                RPAREN => open_literal = false,
                _ => {}
            }
        } else if byte == LPAREN {
            open_literal = true;
        }
        index += 1;
    }
    assert!(!open_literal, "une chaine litterale reste ouverte en fin de fichier");

    for (index, byte) in bytes.iter().enumerate() {
        assert!(
            *byte >= 0x20 || matches!(*byte, LF | CR | TAB),
            "aucun octet de controle brut a la position {index} (0x{byte:02X})"
        );
    }
}

#[test]
fn pdf_special_chars_are_escaped() {
    let paren_open = char::from(LPAREN);
    let paren_close = char::from(RPAREN);
    let mark = char::from(BACKSLASH);

    let mut spec = sample_spec();
    spec.title = format!("Rapport {paren_open}annuel{paren_close} {mark} 2024");
    spec.sections[0].paragraphs = vec![format!(
        "Total {paren_open}brut{paren_close} : 100 % {mark} net"
    )];
    let bytes = render("escape", &spec);

    // Attendu : chaque caractere special precede d'un antislash.
    let mut title_needle: Vec<u8> = Vec::new();
    title_needle.extend_from_slice(b"Rapport ");
    title_needle.extend_from_slice(&[BACKSLASH, LPAREN]);
    title_needle.extend_from_slice(b"annuel");
    title_needle.extend_from_slice(&[BACKSLASH, RPAREN]);
    title_needle.push(b' ');
    title_needle.extend_from_slice(&[BACKSLASH, BACKSLASH]);
    title_needle.extend_from_slice(b" 2024");
    assert!(
        contains(&bytes, &title_needle),
        "les delimiteurs et l'antislash du titre doivent etre echappes"
    );

    let mut body_needle: Vec<u8> = Vec::new();
    body_needle.extend_from_slice(b"Total ");
    body_needle.extend_from_slice(&[BACKSLASH, LPAREN]);
    body_needle.extend_from_slice(b"brut");
    body_needle.extend_from_slice(&[BACKSLASH, RPAREN]);
    body_needle.extend_from_slice(b" : 100 % ");
    body_needle.extend_from_slice(&[BACKSLASH, BACKSLASH]);
    body_needle.extend_from_slice(b" net");
    assert!(
        contains(&bytes, &body_needle),
        "les delimiteurs du paragraphe doivent etre echappes"
    );

    // Aucune parenthese interne non echappee ne doit subsister.
    assert_eq!(
        find(&bytes, b"(annuel)"),
        None,
        "aucune parenthese non echappee ne doit subsister dans le titre"
    );
    assert_eq!(
        find(&bytes, b"(brut)"),
        None,
        "aucune parenthese non echappee ne doit subsister dans le corps"
    );

    check_string_literals(&bytes);
}
