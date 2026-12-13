#![allow(clippy::collapsible_if, clippy::collapsible_match, clippy::manual_div_ceil, clippy::unused_io_amount, clippy::needless_range_loop)]
//! # earnest-office
//!
//! Générateur OpenXML natif (`.docx`, `.xlsx`, `.pptx`) sans dépendance Python.
//! Conçu pour offrir aux modèles locaux et cloud des outils déclaratifs fiables
//! garantissant des documents Office valides à 100 %.

pub mod docx;
pub mod pptx;
pub mod reader;
pub mod xlsx;
pub mod xml;

pub use docx::{DocxImage, DocxSection, DocxSpec, DocxTable, create_docx};
pub use pptx::{PptxSlide, PptxSpec, PptxTable, create_pptx};
pub use reader::{read_docx, read_pptx, read_xlsx};
pub use xlsx::{XlsxSheet, XlsxSpec, create_xlsx};