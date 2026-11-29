use lettre::message::{Attachment, MultiPart, SinglePart, header::ContentType};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{Message, SmtpTransport, Transport};
use rusqlite::Connection;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
    pub from: String,
    pub default_to: String,
    pub auto_notify: bool,
}

fn read_setting(conn: &Connection, key: &str) -> String {
    conn.query_row(
        "SELECT value FROM app_settings WHERE key = ?1",
        rusqlite::params![key],
        |r| r.get::<_, String>(0),
    )
    .unwrap_or_default()
    .trim()
    .to_string()
}

pub fn load_smtp_config(conn: &Connection) -> SmtpConfig {
    let host = read_setting(conn, "smtp_host");
    let port = read_setting(conn, "smtp_port").parse::<u16>().unwrap_or(587);
    let user = read_setting(conn, "smtp_user");
    let mut password = read_setting(conn, "smtp_password");
    if password == "__vault__" || password.is_empty() {
        let vaults_dir = chromatix_vault::resolve_vaults_dir();
        if let Ok(vault) = chromatix_vault::TenantVault::from_env(&vaults_dir) {
            if let Ok(Some(secret)) = vault.get("default", "smtp_password") {
                password = secret;
            }
        }
        if password == "__vault__" {
            password.clear();
        }
    }
    let from = read_setting(conn, "smtp_from");
    let default_to = read_setting(conn, "smtp_default_to");
    let auto_notify = read_setting(conn, "smtp_auto_notify") == "true";
    SmtpConfig {
        host,
        port,
        user: user.clone(),
        password,
        from: if from.is_empty() { user } else { from },
        default_to,
        auto_notify,
    }
}

pub fn send_smtp_email(
    conn: &Connection,
    to: Option<&str>,
    subject: &str,
    body: &str,
    attachments: &[String],
) -> Result<String, String> {
    let cfg = load_smtp_config(conn);
    if cfg.host.is_empty() {
        return Err("SMTP non configuré (smtp_host vide dans Settings)".to_string());
    }
    let target = to
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(cfg.default_to.as_str());
    if target.is_empty() {
        return Err("Aucun destinataire précisé (to / smtp_default_to vide)".to_string());
    }
    if cfg.from.is_empty() {
        return Err("Adresse expéditeur vide (smtp_from / smtp_user)".to_string());
    }

    let from_mb = cfg
        .from
        .parse()
        .map_err(|e| format!("Expéditeur invalide '{}': {}", cfg.from, e))?;
    let to_mb = target
        .parse()
        .map_err(|e| format!("Destinataire invalide '{}': {}", target, e))?;

    let builder = Message::builder().from(from_mb).to(to_mb).subject(subject);

    let mut has_files = false;
    let mut mp = MultiPart::mixed().singlepart(SinglePart::plain(body.to_string()));
    for p_str in attachments {
        let p = Path::new(p_str.trim());
        if p.is_file() {
            if let Ok(bytes) = fs::read(p) {
                let fname = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("attachment.bin")
                    .to_string();
                let ct = ContentType::parse("application/octet-stream").unwrap();
                mp = mp.singlepart(Attachment::new(fname).body(bytes, ct));
                has_files = true;
            }
        }
    }

    let email = if has_files {
        builder.multipart(mp).map_err(|e| e.to_string())?
    } else {
        builder.body(body.to_string()).map_err(|e| e.to_string())?
    };

    let mut mailer_builder = if cfg.port == 465 {
        SmtpTransport::relay(&cfg.host).map_err(|e| format!("SMTP relay: {}", e))?
    } else {
        SmtpTransport::starttls_relay(&cfg.host).map_err(|e| format!("SMTP STARTTLS: {}", e))?
    };
    mailer_builder = mailer_builder.port(cfg.port);
    if !cfg.user.is_empty() && !cfg.password.is_empty() {
        mailer_builder = mailer_builder.credentials(Credentials::new(cfg.user.clone(), cfg.password.clone()));
    }
    let mailer = mailer_builder.build();
    mailer
        .send(&email)
        .map_err(|e| format!("Échec envoi SMTP: {}", e))?;

    Ok(format!("Email envoyé à {}", target))
}
