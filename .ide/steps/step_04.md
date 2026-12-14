## Étape 3 — `crates/earnest-pdf/src/manip.rs` : test `rotate_pdf_sets_rotate_and_rejects_invalid_angle`

Fichier : `crates/earnest-pdf/src/manip.rs`, dans `mod tests` (après `crop_pdf_sets_mediabox_and_cropbox_and_rejects_invalid_box`, l.1145+). `stage_only: true`.

Utiliser les helpers existants `synth_pdf(pages, marker, inherit, broken_contents)`, `tmp_path`, `count_pages_of`, `count_occurrences`.

```rust
#[test]
fn rotate_pdf_sets_rotate_and_rejects_invalid_angle() {
    let src = tmp_path("rot_src.pdf");
    let out = tmp_path("rot_out.pdf");
    std::fs::write(&src, synth_pdf(3, "ROTMARK", true, false)).unwrap();

    // (a) rotation ciblée sur la page 2 uniquement
    let n = rotate_pdf(&src, 90, Some("2"), &out).expect("rotate ok");
    assert_eq!(n, 3, "toutes les pages doivent être conservées");
    let bytes = std::fs::read(&out).unwrap();
    assert_eq!(count_pages_of(&bytes), 3);
    assert_eq!(count_occurrences(&bytes, b"/Rotate 90"), 1, "une seule page ciblée");
    assert!(count_occurrences(&bytes, b"ROTMARK") >= 3, "contenus préservés");

    // (b) toutes les pages via "all"
    let out_all = tmp_path("rot_all.pdf");
    rotate_pdf(&src, 180, Some("all"), &out_all).expect("rotate all ok");
    let all = std::fs::read(&out_all).unwrap();
    assert_eq!(count_occurrences(&all, b"/Rotate 180"), 3);

    // (c) None = toutes les pages
    let out_none = tmp_path("rot_none.pdf");
    rotate_pdf(&src, 270, None, &out_none).expect("rotate none ok");
    let none = std::fs::read(&out_none).unwrap();
    assert_eq!(count_occurrences(&none, b"/Rotate 270"), 3);

    // (d) angle invalide rejeté explicitement
    let err = rotate_pdf(&src, 45, None, &out).unwrap_err();
    assert!(err.contains("angle invalide"), "message attendu, obtenu: {err}");

    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&out_all);
    let _ = std::fs::remove_file(&out_none);
}
```

**Vérification (sonde C1)** :
`cargo test --manifest-path crates/earnest-pdf/Cargo.toml --lib manip::tests::rotate_pdf_sets_rotate_and_rejects_invalid_angle`

---

