## Étape 7 — `manip.rs` : tests C3 + C4

- **C3** `#[test] fn split_pdf_respects_requested_order()` : `synth_pdf(2, "ORD", false)` → `split_pdf(&p, "2,1", &out)` → `Ok(2)` ; fichier contient `"/Count 2"` ; `pos("ORD text 2") < pos("ORD text 1")`.
- **C4** `#[test] fn rejects_encrypted_objstm_out_of_bounds_and_empty_spec()` :
  * `/Encrypt` : `synth_pdf(1,...)` + injecter ` /Encrypt << /Filter /Standard >>` dans le trailer avant `trailer` → `merge_pdfs` → `Err` contenant `Encrypt`.
  * `/Type /ObjStm` : injecter un objet `<< /Type /ObjStm /N 1 /First 0 /Length 0 >>` → `Err` contenant `ObjStm`.
  * hors bornes : `split_pdf(&p, "5", &out)` sur 2 pages → `Err` contenant `hors bornes`.
  * spec vide : `split_pdf(&p, "   ", &out)` → `Err` ; `merge_pdfs(&[], &out)` → `Err`.

