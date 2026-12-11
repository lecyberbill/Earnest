//! Sonde statique : aucun `unwrap`, `expect` ni `panic!` dans les sources de production.

use std::path::Path;

#[test]
fn production_sources_have_no_unwrap_expect_or_panic() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let entries = std::fs::read_dir(&src).expect("lire src");
    let mut scanned = 0usize;
    for entry in entries {
        let path = entry.expect("lire entrée").path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let code = std::fs::read_to_string(&path).expect("lire fichier");
        scanned += 1;
        assert!(!code.contains(".unwrap()"), "{:?} contient .unwrap()", path);
        assert!(!code.contains(".expect("), "{:?} contient .expect(", path);
        assert!(!code.contains("panic!"), "{:?} contient panic!", path);
    }
    assert!(scanned >= 4, "moins de 4 sources scannees: {scanned}");
}
