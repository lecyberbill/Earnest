## Étape 1 — Créer `crates/earnest-svg/src/layout.rs`

Nouveau fichier, **std uniquement**, aucune dépendance. Contenu exact :

```rust
//! Métrique de texte interne et découpage multi-lignes (std uniquement).
//! Aucune de ces fonctions n'est exposée hors du crate.

/// Ratio conservatif largeur/caractère pour police sans-serif.
const RATIO_REGULAR: f32 = 0.54;
const RATIO_BOLD: f32 = 0.60;
/// Marge de sécurité additive (px) pour absorber les glyphes larges (W, M, @).
const SAFETY_MARGIN: f32 = 2.0;

/// Estime la largeur en pixels d'un texte rendu en sans-serif.
/// Conservateur : surestime légèrement pour éviter tout débordement.
pub(crate) fn estimate_text_width(text: &str, font_size: f32, bold: bool) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let ratio = if bold { RATIO_BOLD } else { RATIO_REGULAR };
    let n = text.chars().count() as f32;
    n * font_size * ratio + SAFETY_MARGIN
}

/// Découpe `text` au mot près pour que chaque ligne respecte `max_width`.
/// - Un mot seul plus large que `max_width` reste seul sur sa ligne (jamais coupé).
/// - Retourne au moins un élément (chaîne vide si `text` est vide).
/// - La concaténation des lignes avec un espace restitue le texte normalisé.
pub(crate) fn wrap_text(text: &str, max_width: f32, font_size: f32, bold: bool) -> Vec<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return vec![String::new()];
    }
    let limit = max_width.max(font_size);
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in trimmed.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_string()
        } else {
            format!("{current} {word}")
        };
        if estimate_text_width(&candidate, font_size, bold) <= limit || current.is_empty() {
            current = candidate;
        } else {
            lines.push(std::mem::take(&mut current));
            current = word.to_string();
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_and_wrap_respect_max_width() {
        assert_eq!(estimate_text_width("", 14.0, false), 0.0);
        let a = estimate_text_width("abc", 14.0, false);
        let b = estimate_text_width("abcdef", 14.0, false);
        assert!(b > a && a > 0.0);
        assert!(estimate_text_width("abc", 14.0, true) > estimate_text_width("abc", 14.0, false));

        let text = "Gestionnaire de tâches asynchrones avec réveil réactif mpsc";
        let max_w = 180.0;
        let lines = wrap_text(text, max_w, 13.5, false);
        assert!(!lines.is_empty());
        for line in &lines {
            let words: Vec<&str> = line.split_whitespace().collect();
            if words.len() > 1 {
                assert!(
                    estimate_text_width(line, 13.5, false) <= max_w + 0.01,
                    "ligne trop large: {line:?}"
                );
            }
        }
        assert_eq!(lines.join(" "), text);
        assert_eq!(wrap_text("", 100.0, 12.0, false), vec![String::new()]);
        let long = "Supercalifragilisticexpialidocious";
        assert_eq!(wrap_text(long, 20.0, 12.0, false), vec![long.to_string()]);
    }

    #[test]
    fn longest_crate_name_fits_min_card_width() {
        // Calibrage MIN_CARD_W : le plus long nom de crate du workspace
        // (earnest-subagent-bus, 20 chars) doit tenir en gras 17px dans la
        // largeur utile d'une carte minimale (260 - 2*18 = 224 px).
        let w = estimate_text_width("earnest-subagent-bus", 17.0, true);
        assert!(w <= 224.0, "earnest-subagent-bus = {w} px > 224 px utile");
    }
}
```

