//! Métrique de texte interne et découpage multi-lignes (std uniquement).
//!
//! Aucune de ces fonctions n'est exposée hors du crate : tout le calcul de
//! layout reste déterministe, encapsulé et invisible pour l'appelant (les
//! petits modèles LLM ne fournissent que de la sémantique).

/// Ratio conservatif largeur/caractère pour une police sans-serif (regular).
const RATIO_REGULAR: f64 = 0.54;
/// Ratio largeur/caractère pour un texte en gras.
const RATIO_BOLD: f64 = 0.60;
/// Marge de sécurité additive (px) pour absorber les glyphes larges (W, M, @).
const SAFETY_MARGIN: f64 = 2.0;

/// Estime la largeur en pixels d'un texte rendu en sans-serif.
///
/// Volontairement conservateur : la valeur retournée surestime légèrement la
/// largeur réelle afin qu'aucun texte ne déborde de son conteneur.
pub(crate) fn estimate_text_width(text: &str, font_size: f64, bold: bool) -> f64 {
    if text.is_empty() {
        return 0.0;
    }
    let ratio = if bold { RATIO_BOLD } else { RATIO_REGULAR };
    text.chars().count() as f64 * font_size * ratio + SAFETY_MARGIN
}

/// Découpe `text` au mot près pour que chaque ligne respecte `max_width`.
///
/// - Un mot seul plus large que `max_width` reste seul sur sa ligne (jamais coupé).
/// - Retourne au moins un élément (chaîne vide si `text` est vide).
/// - La concaténation des lignes avec une espace restitue le texte normalisé.
pub(crate) fn wrap_text(text: &str, max_width: f64, font_size: f64, bold: bool) -> Vec<String> {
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
        assert!(b > a && a > 0.0, "la largeur doit croître avec la longueur");
        assert!(
            estimate_text_width("abc", 14.0, true) > estimate_text_width("abc", 14.0, false),
            "le gras doit être estimé plus large que le regular"
        );

        let text = "Gestionnaire de tâches asynchrones avec réveil réactif mpsc";
        let max_w = 180.0;
        let lines = wrap_text(text, max_w, 13.5, false);
        assert!(!lines.is_empty());
        for line in &lines {
            let words: Vec<&str> = line.split_whitespace().collect();
            if words.len() > 1 {
                assert!(
                    estimate_text_width(line, 13.5, false) <= max_w + 0.01,
                    "ligne trop large: {line:?} ({} px > {max_w})",
                    estimate_text_width(line, 13.5, false)
                );
            }
        }
        assert_eq!(lines.join(" "), text, "aucun mot ne doit être perdu");

        assert_eq!(wrap_text("", 100.0, 12.0, false), vec![String::new()]);

        // Un mot unique trop large n'est jamais coupé : il reste seul.
        let long = "Supercalifragilisticexpialidocious";
        assert_eq!(wrap_text(long, 20.0, 12.0, false), vec![long.to_string()]);
    }

    #[test]
    fn longest_crate_name_fits_min_card_width() {
        // Calibrage de la largeur minimale de carte : le plus long nom de crate
        // du workspace (`earnest-subagent-bus`, 20 caractères) doit tenir en gras
        // 17 px sur une seule ligne dans la largeur utile d'une carte minimale
        // (260 - 2 * 18 = 224 px), sinon le moteur le wrapperait inutilement.
        let w = estimate_text_width("earnest-subagent-bus", 17.0, true);
        assert!(
            w <= 224.0,
            "earnest-subagent-bus = {w} px > 224 px de largeur utile"
        );
    }
}
