//! # earnest-office
//!
//! Générateur OpenXML natif (`.docx`, `.xlsx`, `.pptx`) sans dépendance Python.
//! Conçu pour offrir aux modèles locaux et cloud des outils déclaratifs fiables
//! garantissant des documents Office valides à 100 %.

pub mod docx;
pub mod pptx;
pub mod xlsx;
pub mod xml;

pub use docx::{DocxSection, DocxSpec, DocxTable, create_docx};
pub use pptx::{PptxSlide, PptxSpec, PptxTable, create_pptx};
pub use xlsx::{XlsxSheet, XlsxSpec, create_xlsx};
