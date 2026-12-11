use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use serde_json::Value;
use crate::db::connection::get_data_dir;

#[derive(Debug, Clone, PartialEq)]
pub struct TranscriptSegment {
    pub start_secs: f64,
    pub end_secs: f64,
    pub text: String,
}

pub fn format_timestamp_hms(secs: f64) -> String {
    let total = secs.max(0.0).floor() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    format!("{:02}:{:02}:{:02}", h, m, s)
}

pub fn format_timestamp_srt(secs: f64) -> String {
    let ms_total = (secs.max(0.0) * 1000.0).round() as u64;
    let h = ms_total / 3_600_000;
    let m = (ms_total % 3_600_000) / 60_000;
    let s = (ms_total % 60_000) / 1000;
    let ms = ms_total % 1000;
    format!("{:02}:{:02}:{:02},{:03}", h, m, s, ms)
}

pub fn render_transcript(segments: &[TranscriptSegment], format: &str, title: &str) -> String {
    match format.to_ascii_lowercase().as_str() {
        "srt" => {
            let mut out = String::new();
            for (i, seg) in segments.iter().enumerate() {
                out.push_str(&format!(
                    "{}\n{} --> {}\n{}\n\n",
                    i + 1,
                    format_timestamp_srt(seg.start_secs),
                    format_timestamp_srt(seg.end_secs),
                    seg.text.trim()
                ));
            }
            out
        }
        "txt" => segments
            .iter()
            .map(|s| s.text.trim())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => {
            let mut out = format!("# Transcription : {}\n\n", title);
            for seg in segments {
                let t = seg.text.trim();
                if !t.is_empty() {
                    out.push_str(&format!("- **[{}]** {}\n", format_timestamp_hms(seg.start_secs), t));
                }
            }
            out
        }
    }
}

fn hidden_cmd(prog: &str) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(prog);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

fn ensure_whisper_server_running(bin_path: &Path, model_path: &Path) -> Result<(), String> {
    if std::net::TcpStream::connect("127.0.0.1:8089").is_ok() {
        return Ok(());
    }
    let mut srv = hidden_cmd(&bin_path.to_string_lossy());
    srv.args([
        "-m",
        &model_path.to_string_lossy(),
        "--port",
        "8089",
        "-l",
        "auto",
        "-t",
        "8",
    ]);
    srv.spawn()
        .map_err(|e| format!("Impossible de démarrer whisper-server : {}", e))?;

    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if std::net::TcpStream::connect("127.0.0.1:8089").is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err("whisper-server n'a pas répondu sur 127.0.0.1:8089 dans le délai imparti.".to_string())
}

fn prepare_wav_chunks(source: &str, temp_dir: &Path) -> Result<Vec<PathBuf>, String> {
    fs::create_dir_all(temp_dir).map_err(|e| format!("Création dossier temp impossible : {}", e))?;
    let mut input_path = PathBuf::from(source);

    if source.starts_with("http://") || source.starts_with("https://") {
        let dl_target = temp_dir.join("downloaded_media.%(ext)s");
        let ytdlp = hidden_cmd("yt-dlp")
            .args([
                "-x",
                "--audio-format",
                "wav",
                "-o",
                &dl_target.to_string_lossy(),
                source,
            ])
            .output()
            .map_err(|e| format!("yt-dlp requis pour les URLs vidéo/audio ({})", e))?;
        if !ytdlp.status.success() {
            return Err(format!(
                "Échec yt-dlp : {}",
                String::from_utf8_lossy(&ytdlp.stderr)
            ));
        }
        input_path = fs::read_dir(temp_dir)
            .map_err(|e| e.to_string())?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.is_file())
            .ok_or_else(|| "Aucun fichier audio téléchargé par yt-dlp.".to_string())?;
    }

    if !input_path.exists() {
        return Err(format!("Fichier média introuvable : {}", input_path.display()));
    }

    let chunk_pattern = temp_dir.join("chunk_%03d.wav");
    let ff = hidden_cmd("ffmpeg")
        .args([
            "-y",
            "-i",
            &input_path.to_string_lossy(),
            "-vn",
            "-ac",
            "1",
            "-ar",
            "16000",
            "-c:a",
            "pcm_s16le",
            "-f",
            "segment",
            "-segment_time",
            "600",
            "-reset_timestamps",
            "1",
            &chunk_pattern.to_string_lossy(),
        ])
        .output();

    match ff {
        Ok(out) if out.status.success() => {
            let mut chunks: Vec<PathBuf> = fs::read_dir(temp_dir)
                .map_err(|e| e.to_string())?
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.starts_with("chunk_") && n.ends_with(".wav"))
                        .unwrap_or(false)
                })
                .collect();
            chunks.sort();
            if chunks.is_empty() {
                return Err("ffmpeg n'a produit aucun segment audio.".to_string());
            }
            Ok(chunks)
        }
        Ok(out) => {
            if input_path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("wav")).unwrap_or(false) {
                Ok(vec![input_path])
            } else {
                Err(format!("Échec ffmpeg : {}", String::from_utf8_lossy(&out.stderr)))
            }
        }
        Err(e) => {
            if input_path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("wav")).unwrap_or(false) {
                Ok(vec![input_path])
            } else {
                Err(format!(
                    "ffmpeg requis pour convertir '{}' en WAV 16kHz ({}).",
                    input_path.display(),
                    e
                ))
            }
        }
    }
}

pub fn transcribe_media(
    source: &str,
    language: &str,
    format: &str,
    out_path: &Path,
) -> Result<Value, String> {
    let wdir = get_data_dir().join("whisper");
    let bin_name = if cfg!(windows) { "whisper-server.exe" } else { "whisper-server" };
    let bin_path = wdir.join(bin_name);
    let model_path = wdir.join("ggml-large-v3-turbo-q5_0.bin");
    if !bin_path.exists() || !model_path.exists() {
        return Err(
            "Whisper n'est pas installé. Installe-le depuis Paramètres → Dictée vocale ou via l'installeur Earnest."
                .to_string(),
        );
    }

    let temp_dir = std::env::temp_dir().join(format!(
        "earnest_transcribe_{}",
        &uuid::Uuid::new_v4().to_string().replace('-', "")[..8]
    ));
    let chunks_res = prepare_wav_chunks(source, &temp_dir);
    let chunks = match chunks_res {
        Ok(c) => c,
        Err(e) => {
            let _ = fs::remove_dir_all(&temp_dir);
            return Err(e);
        }
    };

    if let Err(e) = ensure_whisper_server_running(&bin_path, &model_path) {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err(e);
    }

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|e| e.to_string())?;

    let mut all_segments: Vec<TranscriptSegment> = Vec::new();
    let mut offset_secs: f64 = 0.0;
    let lang = if language.trim().is_empty() { "auto" } else { language.trim() };

    for chunk in &chunks {
        let form = reqwest::blocking::multipart::Form::new()
            .text("response_format", "verbose_json")
            .text("language", lang.to_string())
            .file("file", chunk)
            .map_err(|e| format!("Lecture segment WAV impossible : {}", e))?;

        let resp = client
            .post("http://127.0.0.1:8089/inference")
            .multipart(form)
            .send()
            .map_err(|e| format!("Erreur requête whisper-server : {}", e))?;
        let status = resp.status();
        let body_txt = resp.text().unwrap_or_default();
        if !status.is_success() {
            let _ = fs::remove_dir_all(&temp_dir);
            return Err(format!("whisper-server HTTP {} : {}", status, body_txt));
        }

        let parsed: Value = serde_json::from_str(&body_txt).unwrap_or_else(|_| serde_json::json!({ "text": body_txt }));
        if let Some(segs) = parsed["segments"].as_array() {
            let mut max_end = 0.0f64;
            for s in segs {
                let st = s["start"].as_f64().unwrap_or(0.0);
                let en = s["end"].as_f64().unwrap_or(st);
                if en > max_end {
                    max_end = en;
                }
                let txt = s["text"].as_str().unwrap_or("").trim().to_string();
                if !txt.is_empty() {
                    all_segments.push(TranscriptSegment {
                        start_secs: offset_secs + st,
                        end_secs: offset_secs + en,
                        text: txt,
                    });
                }
            }
            offset_secs += if max_end > 0.0 { max_end } else { 600.0 };
        } else if let Some(txt) = parsed["text"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
            all_segments.push(TranscriptSegment {
                start_secs: offset_secs,
                end_secs: offset_secs + 600.0,
                text: txt.to_string(),
            });
            offset_secs += 600.0;
        }
    }

    let _ = fs::remove_dir_all(&temp_dir);

    let title = Path::new(source)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(source);
    let rendered = render_transcript(&all_segments, format, title);

    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }
    fs::write(out_path, rendered.as_bytes())
        .map_err(|e| format!("Écriture transcription impossible : {}", e))?;

    let preview: String = rendered.chars().take(1500).collect();
    Ok(serde_json::json!({
        "status": "ok",
        "path": out_path.display().to_string(),
        "segments_count": all_segments.len(),
        "chunks_processed": chunks.len(),
        "bytes": rendered.len(),
        "preview": preview,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_timestamps_and_renders_srt_and_md() {
        assert_eq!(format_timestamp_hms(3665.4), "01:01:05");
        assert_eq!(format_timestamp_srt(65.25), "00:01:05,250");

        let segs = vec![
            TranscriptSegment {
                start_secs: 0.0,
                end_secs: 4.5,
                text: "Bonjour à tous.".into(),
            },
            TranscriptSegment {
                start_secs: 5.0,
                end_secs: 9.25,
                text: "Bienvenue dans cette interview.".into(),
            },
        ];
        let srt = render_transcript(&segs, "srt", "interview");
        assert!(srt.contains("00:00:00,000 --> 00:00:04,500"));
        assert!(srt.contains("Bienvenue dans cette interview."));

        let md = render_transcript(&segs, "md", "interview.mp3");
        assert!(md.contains("# Transcription : interview.mp3"));
        assert!(md.contains("**[00:00:05]** Bienvenue dans cette interview."));
    }
}
