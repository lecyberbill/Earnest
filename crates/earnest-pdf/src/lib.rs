#![forbid(unsafe_code)]
//! `earnest-pdf` — generation de fichiers PDF 1.4 valides au format A4 (595 x 842 pt).
//!
//! La crate n'a aucune dependance externe : la structure PDF, la table `xref`,
//! l'encodage `WinAnsiEncoding`, le word-wrap et la pagination sont implementes
//! integralement dans ce crate.
//!
//! ```
//! use earnest_pdf::{create_pdf, PdfSection, PdfSpec};
//!
//! let spec = PdfSpec {
//!     title: "Rapport trimestriel".to_string(),
//!     subtitle: Some("Synthese".to_string()),
//!     author: Some("Equipe Earnest".to_string()),
//!     sections: vec![PdfSection {
//!         heading: Some("Introduction".to_string()),
//!         level: 1,
//!         paragraphs: vec!["Texte accentue : e é è ê à ç ù et euro €.".to_string()],
//!         bullets: vec!["Premier point".to_string()],
//!         table: None,
//!     }],
//! };
//!
//! let path = std::env::temp_dir().join("earnest-pdf-exemple.pdf");
//! let octets = create_pdf(&path, &spec).expect("PDF genere");
//! assert!(octets > 0);
//! ```

mod fonts;
mod layout;
mod writer;

/// Tableau de donnees : une ligne d'en-tete et des lignes de cellules.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PdfTable {
    /// Libelles de colonnes.
    pub headers: Vec<String>,
    /// Lignes du tableau (chaque ligne contient ses cellules).
    pub rows: Vec<Vec<String>>,
}

/// Section du document : titre optionnel, paragraphes, puces et tableau optionnel.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PdfSection {
    /// Titre de section, absent pour un bloc anonyme.
    pub heading: Option<String>,
    /// Niveau hierarchique du titre (0 = le plus haut).
    pub level: u8,
    /// Paragraphes de texte libre.
    pub paragraphs: Vec<String>,
    /// Elements de liste a puces.
    pub bullets: Vec<String>,
    /// Tableau optionnel affiche apres les paragraphes et les puces.
    pub table: Option<PdfTable>,
}

/// Description complete du document a generer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PdfSpec {
    /// Titre principal du document.
    pub title: String,
    /// Sous-titre optionnel.
    pub subtitle: Option<String>,
    /// Auteur optionnel.
    pub author: Option<String>,
    /// Sections composant le corps du document.
    pub sections: Vec<PdfSection>,
}

/// Genere un fichier PDF 1.4 a l'emplacement `path`.
///
/// Retourne le nombre d'octets ecrits, ou un message d'erreur lisible
/// (composition, serialisation ou ecriture disque).
pub fn create_pdf(path: &std::path::Path, spec: &PdfSpec) -> Result<u64, String> {
    let pages = layout::compose(spec);
    let bytes = writer::render(&pages, spec);
    std::fs::write(path, &bytes)
        .map_err(|err| format!("ecriture impossible de {} : {err}", path.display()))?;
    Ok(bytes.len() as u64)
}
