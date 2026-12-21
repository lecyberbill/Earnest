//! Agrégats statistiques par modèle sur la table `runs` : filtre temporel
//! optionnel (`?days=7|30`), métriques (runs, taux de succès %, durée moyenne
//! ms, moyenne de jetons) et rendu CSV propre.
//!
//! Toute la logique de calcul / parsing / rendu est ici, **indépendante de
//! rusqlite**, afin d'être testable unitairement (parsing, agrégation, CSV)
//! sans connexion DB. Le handler HTTP se contente d'exécuter [`stats_query`]
//! puis d'appliquer [`build_model_stats`] et [`stats_to_csv`].

/// Fenêtres temporelles autorisées par le filtre `?days`.
pub const ALLOWED_DAYS: &[u32] = &[7, 30];

/// En-têtes de colonnes CSV (ordre fixe, partagé par [`stats_to_csv`] et les tests).
pub const CSV_HEADER: &str = "model,runs,success_rate,avg_duration_ms,avg_tokens";

/// Une ligne de statistiques agrégée par modèle.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelStats {
    /// Nom du modèle LLM (`runs.model`).
    pub model: String,
    /// Nombre total de runs pour ce modèle.
    pub runs: i64,
    /// Taux de succès en pourcentage (0.0–100.0), arrondi à 2 décimales.
    pub success_rate: f64,
    /// Durée moyenne en millisecondes (entière, arrondie).
    pub avg_duration_ms: i64,
    /// Moyenne de jetons (`total_tokens`) par run, arrondie à 2 décimales.
    pub avg_tokens: f64,
}

/// Arrondit un `f64` à 2 décimales (représentation déterministe).
fn round2(value: f64) -> f64 {
    if value.is_finite() {
        (value * 100.0).round() / 100.0
    } else {
        0.0
    }
}

/// Valide le paramètre `days` : soit absent (`None` → pas de filtre), soit une
/// fenêtre parmi [`ALLOWED_DAYS`].
///
/// Retourne `Err(&'static str)` avec un message explicite si la valeur est
/// inconnue ou non numérique, afin que le handler puisse répondre 400.
pub fn parse_days(raw: Option<&str>) -> Result<Option<u32>, &'static str> {
    let Some(value) = raw else {
        return Ok(None);
    };
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let parsed: u32 = trimmed
        .parse()
        .map_err(|_| "days invalide : doit être un entier positif")?;
    if ALLOWED_DAYS.contains(&parsed) {
        Ok(Some(parsed))
    } else {
        Err("days invalide : valeurs autorisées 7 ou 30")
    }
}

/// Échappe un champ CSV au format RFC 4180 : entoure de guillemets si le champ
/// contient une virgule, un guillemet, un retour de ligne ou un CR ; double alors
/// les guillemets internes.
pub fn escape_csv_field(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

/// Rend une liste de [`ModelStats`] en CSV (en-tête + une ligne par modèle),
/// lignes CRLF (RFC 4180). Ne produit qu'un en-tête si `rows` est vide.
pub fn stats_to_csv(rows: &[ModelStats]) -> String {
    let mut out = String::new();
    out.push_str(CSV_HEADER);
    out.push_str("\r\n");
    for row in rows {
        out.push_str(&escape_csv_field(&row.model));
        out.push(',');
        out.push_str(&row.runs.to_string());
        out.push(',');
        out.push_str(&format!("{:.2}", row.success_rate));
        out.push(',');
        out.push_str(&row.avg_duration_ms.to_string());
        out.push(',');
        out.push_str(&format!("{:.2}", row.avg_tokens));
        out.push_str("\r\n");
    }
    out
}

/// Transforme les lignes brutes d'un `GROUP BY model`
/// `(model, runs, success, avg_duration_ms, avg_tokens)` en [`ModelStats`]
/// normalisées (arrondies) et triées par runs décroissant puis nom de modèle.
pub fn build_model_stats(
    rows: impl IntoIterator<Item = (String, i64, i64, i64, f64)>,
) -> Vec<ModelStats> {
    let mut stats: Vec<ModelStats> = rows
        .into_iter()
        .map(|(model, runs, success, avg_duration_ms, avg_tokens)| {
            let success_rate = if runs > 0 {
                round2(success as f64 * 100.0 / runs as f64)
            } else {
                0.0
            };
            ModelStats {
                model,
                runs,
                success_rate,
                avg_duration_ms,
                avg_tokens: round2(avg_tokens),
            }
        })
        .collect();
    stats.sort_by(|a, b| b.runs.cmp(&a.runs).then_with(|| a.model.cmp(&b.model)));
    stats
}

/// Requête SQL d'agrégation par modèle, avec filtre `days` optionnel.
///
/// Retourne 5 colonnes par ligne : `model, runs, success, avg_duration_ms,
/// avg_tokens`. La clause temporelle utilise un **paramètre lié**
/// (`created_at >= datetime('now', '-' || ?1 || ' days')`) — jamais de
/// concaténation SQL — afin d'empêcher toute injection.
pub fn stats_query(days: Option<u32>) -> String {
    let filter = if days.is_some() {
        " WHERE created_at >= datetime('now', '-' || ?1 || ' days')"
    } else {
        ""
    };
    format!(
        "SELECT model, \
                COUNT(*) AS runs, \
                COALESCE(SUM(CASE WHEN status = 'success' THEN 1 ELSE 0 END), 0) AS success, \
                COALESCE(AVG(duration_ms), 0) AS avg_duration_ms, \
                COALESCE(AVG(total_tokens), 0) AS avg_tokens \
         FROM runs{filter} \
         GROUP BY model \
         ORDER BY runs DESC, model ASC;"
    )
}

/// Valide le paramètre `format` de `/api/export` : seule `csv` est accepté
/// (une valeur absente équivaut à `csv`).
pub fn parse_export_format(raw: Option<&str>) -> Result<(), &'static str> {
    match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("csv") | None => Ok(()),
        Some(_) => Err("format invalide : seule la valeur 'csv' est supportée"),
    }
}

/// Agrège les stats par modèle à partir d'une connexion SQLite ouverte, en
/// appliquant le filtre `days` (paramètre lié) via [`stats_query`].
///
/// Cette fonction est la seule dépendante de `rusqlite` ; les tests HTTP
/// l'utilisent avec une base dédiée (`get_connection(Some(path))`).
pub fn stats_by_model(
    conn: &rusqlite::Connection,
    days: Option<u32>,
) -> Result<Vec<ModelStats>, rusqlite::Error> {
    let sql = stats_query(days);
    let mut stmt = conn.prepare(&sql)?;

    // Closure générique unique partagée par les deux branches : la différence de
    // type entre `query_map([params])` et `query_map([])` vient de ce que
    // rusqlite infère le type des paramètres depuis l'itérateur, deux branches
    // distinctes produiraient donc deux types de fermeture incompatibles. On
    // neutralise cette différence en passant un itérateur de types homogène.
    fn collect(
        stmt: &mut rusqlite::Statement<'_>,
    ) -> Result<Vec<ModelStats>, rusqlite::Error> {
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, f64>(3)?.round() as i64,
                row.get::<_, f64>(4)?,
            ))
        })?;
        let mut collected = Vec::new();
        for r in rows {
            collected.push(r?);
        }
        Ok(build_model_stats(collected))
    }

    if days.is_some() {
        // Filtre temporel : le paramètre lié ?1 est requis, mais comme la clause
        // SQL utilise déjà `datetime('now', '-' || ?1 || ' days')`, on passe la
        // valeur via un paramètre nommé en réexécutant une requête liée.
        return stats_by_model_filtered(conn, days);
    }
    collect(&mut stmt)
}

/// Variante liée : exécute [`stats_query`] en bindant `?1 = days`.
fn stats_by_model_filtered(
    conn: &rusqlite::Connection,
    days: Option<u32>,
) -> Result<Vec<ModelStats>, rusqlite::Error> {
    let sql = stats_query(days);
    let mut stmt = conn.prepare(&sql)?;
    let days_val = days.unwrap_or(0) as i64;
    let rows = stmt.query_map(rusqlite::params![days_val], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, f64>(3)?.round() as i64,
            row.get::<_, f64>(4)?,
        ))
    })?;
    let mut collected = Vec::new();
    for r in rows {
        collected.push(r?);
    }
    Ok(build_model_stats(collected))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_days_accepts_allowed_and_rejects_invalid() {
        assert_eq!(parse_days(None), Ok(None));
        assert_eq!(parse_days(Some("")), Ok(None));
        assert_eq!(parse_days(Some("   ")), Ok(None));
        assert_eq!(parse_days(Some("7")), Ok(Some(7)));
        assert_eq!(parse_days(Some("30")), Ok(Some(30)));
        assert!(parse_days(Some("15")).is_err());
        assert!(parse_days(Some("0")).is_err());
        assert!(parse_days(Some("abc")).is_err());
        assert!(parse_days(Some("-7")).is_err());
    }

    #[test]
    fn build_model_stats_computes_and_rounds_metrics() {
        // avg_duration_ms et avg_tokens arrivent déjà d'AVG SQL ; on normalise.
        let rows = vec![(
            "gpt-x".to_string(),
            4,           // runs
            2,           // success → 50 %
            250,         // avg_duration_ms
            25.006,      // avg_tokens → 25.01
        )];
        let stats = build_model_stats(rows);
        assert_eq!(stats.len(), 1);
        assert_eq!(stats[0].model, "gpt-x");
        assert_eq!(stats[0].runs, 4);
        assert!((stats[0].success_rate - 50.0).abs() < 1e-9);
        assert_eq!(stats[0].avg_duration_ms, 250);
        assert!((stats[0].avg_tokens - 25.01).abs() < 1e-9);
    }

    #[test]
    fn build_model_stats_sorts_by_runs_desc_then_model() {
        let rows = vec![
            ("b".to_string(), 5, 5, 0, 0.0),
            ("a".to_string(), 5, 0, 0, 0.0),
            ("c".to_string(), 1, 1, 0, 0.0),
        ];
        let stats = build_model_stats(rows);
        let models: Vec<&str> = stats.iter().map(|s| s.model.as_str()).collect();
        // même nombre de runs (5) → ordre alphabétique ; puis runs=1.
        assert_eq!(models, vec!["a", "b", "c"]);
    }

    #[test]
    fn build_model_stats_handles_zero_runs() {
        let stats = build_model_stats(vec![("empty".to_string(), 0, 0, 0, 0.0)]);
        assert_eq!(stats[0].success_rate, 0.0);
        assert_eq!(stats[0].avg_duration_ms, 0);
        assert_eq!(stats[0].avg_tokens, 0.0);
    }

    #[test]
    fn csv_escapes_special_fields() {
        assert_eq!(escape_csv_field("plain"), "plain");
        assert_eq!(escape_csv_field("a,b"), "\"a,b\"");
        assert_eq!(escape_csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(escape_csv_field("line\nbreak"), "\"line\nbreak\"");
    }

    #[test]
    fn stats_to_csv_renders_header_and_rows() {
        let stats = build_model_stats(vec![
            ("gpt-x".to_string(), 4, 2, 250, 25.0),
            ("llama".to_string(), 2, 2, 200, 30.0),
        ]);
        let csv = stats_to_csv(&stats);
        let lines: Vec<&str> = csv.split("\r\n").filter(|l| !l.is_empty()).collect();
        assert_eq!(lines[0], CSV_HEADER);
        // gpt-x a le plus de runs (4) → première ligne de données.
        assert_eq!(lines[1], "gpt-x,4,50.00,250,25.00");
        assert_eq!(lines[2], "llama,2,100.00,200,30.00");
    }

    #[test]
    fn stats_to_csv_quotes_model_with_comma() {
        let stats = build_model_stats(vec![("foo,bar".to_string(), 1, 1, 10, 5.0)]);
        let csv = stats_to_csv(&stats);
        assert!(csv.contains("\"foo,bar\",1,"));
    }

    #[test]
    fn stats_to_csv_empty_only_header() {
        let csv = stats_to_csv(&[]);
        assert_eq!(csv, format!("{CSV_HEADER}\r\n"));
    }

    #[test]
    fn stats_query_has_filter_only_when_days_present() {
        let with_filter = stats_query(Some(7));
        assert!(with_filter.contains("created_at >= datetime('now', '-' || ?1 || ' days')"));
        assert!(with_filter.contains("GROUP BY model"));
        assert!(!with_filter.contains("'15'"));

        let without_filter = stats_query(None);
        assert!(!without_filter.contains("WHERE"));
        assert!(without_filter.contains("GROUP BY model"));
    }

    #[test]
    fn export_format_validation() {
        assert!(parse_export_format(None).is_ok());
        assert!(parse_export_format(Some("csv")).is_ok());
        assert!(parse_export_format(Some(" CSV ")).is_ok());
        assert!(parse_export_format(Some("json")).is_err());
        assert!(parse_export_format(Some("")).is_err());
    }
}