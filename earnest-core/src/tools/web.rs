use crate::llm::client::{ChatMessage, LLMClient};
use crate::llm::router::{BackendConfig, LLMRouter};
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::io::Read;
use std::net::IpAddr;
use std::time::Duration;

const MAX_FETCH_BYTES: usize = 1_024 * 1_024;
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";

fn build_http_client(timeout_secs: u64) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| format!("Erreur initialisation client HTTP: {}", e))
}

/// Bloque les hôtes loopback / LAN / link-local pour éviter le SSRF lors des deep-fetchs automatiques.
pub fn is_safe_public_http_url(url: &str) -> bool {
    let rest = if let Some(r) = url.strip_prefix("https://") {
        r
    } else if let Some(r) = url.strip_prefix("http://") {
        r
    } else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or("");
    let host_port = authority.rsplit('@').next().unwrap_or("");
    let host = if host_port.starts_with('[') {
        host_port
            .trim_start_matches('[')
            .split(']')
            .next()
            .unwrap_or("")
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    let low = host.trim().to_ascii_lowercase();
    if low.is_empty()
        || low == "localhost"
        || low.ends_with(".local")
        || low.ends_with(".internal")
    {
        return false;
    }
    if let Ok(ip) = low.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v4) => {
                !(v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || v4.is_multicast())
            }
            IpAddr::V6(v6) => {
                let seg0 = v6.segments()[0];
                !(v6.is_loopback()
                    || v6.is_unspecified()
                    || (seg0 & 0xfe00) == 0xfc00
                    || (seg0 & 0xffc0) == 0xfe80)
            }
        };
    }
    true
}

fn canonicalize_url(raw: &str) -> String {
    let trimmed = raw.trim();
    let (base, query) = match trimmed.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (trimmed, None),
    };
    let clean_base = base.trim_end_matches('/');
    match query {
        Some(q) => {
            let kept: Vec<&str> = q
                .split('&')
                .filter(|p| {
                    let k = p.split('=').next().unwrap_or("").to_ascii_lowercase();
                    !k.is_empty()
                        && !k.starts_with("utm_")
                        && k != "fbclid"
                        && k != "gclid"
                        && k != "ref"
                })
                .collect();
            if kept.is_empty() {
                clean_base.to_string()
            } else {
                format!("{}?{}", clean_base, kept.join("&"))
            }
        }
        None => clean_base.to_string(),
    }
}

fn rrf_merge(ranked_lists: Vec<(&str, Vec<Value>)>, max_results: usize) -> (Vec<String>, Vec<Value>) {
    struct Agg {
        title: String,
        url: String,
        snippet: String,
        sources: Vec<String>,
        score: f64,
    }

    let mut by_url: HashMap<String, Agg> = HashMap::new();
    let mut engines_used = Vec::new();

    for (engine, items) in ranked_lists {
        if items.is_empty() {
            continue;
        }
        engines_used.push(engine.to_string());
        for (idx, item) in items.into_iter().enumerate() {
            let url = item["url"].as_str().unwrap_or("").trim().to_string();
            let title = item["title"].as_str().unwrap_or("").trim().to_string();
            let snippet = item["snippet"].as_str().unwrap_or("").trim().to_string();
            if url.is_empty() || title.is_empty() {
                continue;
            }
            let key = canonicalize_url(&url);
            let boost = 1.0 / (60.0 + (idx + 1) as f64);
            let entry = by_url.entry(key).or_insert_with(|| Agg {
                title: title.clone(),
                url: url.clone(),
                snippet: snippet.clone(),
                sources: Vec::new(),
                score: 0.0,
            });
            entry.score += boost;
            if !entry.sources.iter().any(|s| s == engine) {
                entry.sources.push(engine.to_string());
            }
            if snippet.len() > entry.snippet.len() {
                entry.snippet = snippet;
            }
            if title.len() > entry.title.len() && entry.title.len() < 12 {
                entry.title = title;
            }
        }
    }

    let mut merged: Vec<Agg> = by_url.into_values().collect();
    merged.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let results = merged
        .into_iter()
        .take(max_results.max(1))
        .map(|a| {
            serde_json::json!({
                "title": a.title,
                "url": a.url,
                "snippet": a.snippet,
                "sources": a.sources,
                "rrf_score": (a.score * 10000.0).round() / 10000.0
            })
        })
        .collect();

    (engines_used, results)
}

fn search_ddg(query: &str, max_results: usize) -> Vec<Value> {
    let Ok(client) = build_http_client(7) else {
        return Vec::new();
    };
    let encoded_q = urlencoding::encode(query);
    let url = format!("https://html.duckduckgo.com/html/?q={}", encoded_q);
    match client.get(&url).send() {
        Ok(resp) if resp.status().is_success() => resp
            .text()
            .map(|html| parse_ddg_html(&html, max_results))
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn significant_query_terms(query: &str) -> Vec<String> {
    query
        .split(|c: char| !c.is_alphanumeric())
        .map(|w| w.to_ascii_lowercase())
        .filter(|w| w.len() >= 4)
        .filter(|w| !matches!(w.as_str(), "with" | "from" | "that" | "this" | "pour" | "avec" | "dans" | "plus" | "http" | "https"))
        .collect()
}

fn filter_relevant_results(query: &str, items: Vec<Value>) -> Vec<Value> {
    let terms = significant_query_terms(query);
    if terms.is_empty() {
        return items;
    }
    let min_hits = if terms.len() >= 4 { 2 } else { 1 };
    items
        .into_iter()
        .filter(|it| {
            let hay = format!(
                "{} {} {}",
                it["title"].as_str().unwrap_or(""),
                it["snippet"].as_str().unwrap_or(""),
                it["url"].as_str().unwrap_or("")
            )
            .to_ascii_lowercase();
            let hits = terms.iter().filter(|t| hay.contains(t.as_str())).count();
            hits >= min_hits
        })
        .collect()
}

fn search_bing_rss(query: &str, max_results: usize) -> Vec<Value> {
    let Ok(client) = build_http_client(7) else {
        return Vec::new();
    };
    let encoded_q = urlencoding::encode(query);
    let url = format!("https://www.bing.com/search?q={}&format=rss", encoded_q);
    match client.get(&url).send() {
        Ok(resp) if resp.status().is_success() => resp
            .text()
            .map(|xml| filter_relevant_results(query, parse_bing_rss(&xml, max_results * 2)))
            .unwrap_or_default()
            .into_iter()
            .take(max_results)
            .collect(),
        _ => Vec::new(),
    }
}

fn search_wikipedia_once(client: &reqwest::blocking::Client, query: &str, lang: &str, max_results: usize) -> Vec<Value> {
    let encoded_q = urlencoding::encode(query);
    let url = format!(
        "https://{}.wikipedia.org/w/api.php?action=query&list=search&format=json&srlimit={}&srsearch={}",
        lang,
        max_results.max(1),
        encoded_q
    );
    let Ok(resp) = client.get(&url).send() else {
        return Vec::new();
    };
    let Ok(data) = resp.json::<Value>() else {
        return Vec::new();
    };
    let re_tags = Regex::new(r"<[^>]+>").unwrap();
    data["query"]["search"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .take(max_results)
                .map(|item| {
                    let title = item["title"].as_str().unwrap_or("").to_string();
                    let snippet = re_tags
                        .replace_all(item["snippet"].as_str().unwrap_or(""), "")
                        .trim()
                        .to_string();
                    let page_url = format!(
                        "https://{}.wikipedia.org/wiki/{}",
                        lang,
                        title.replace(' ', "_")
                    );
                    serde_json::json!({
                        "title": title,
                        "url": page_url,
                        "snippet": snippet
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn search_wikipedia(query: &str, lang: &str, max_results: usize) -> Vec<Value> {
    let Ok(client) = build_http_client(6) else {
        return Vec::new();
    };
    let hits = search_wikipedia_once(&client, query, lang, max_results);
    if !hits.is_empty() {
        return hits;
    }
    let clean_words: Vec<&str> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(4)
        .collect();
    if clean_words.len() >= 2 {
        let short_q = clean_words.join(" ");
        if short_q != query {
            return search_wikipedia_once(&client, &short_q, lang, max_results);
        }
    }
    Vec::new()
}

fn parse_hn_algolia_json(data: &Value, max_results: usize) -> Vec<Value> {
    data["hits"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|hit| {
                    let title = hit["title"].as_str()?.trim().to_string();
                    let object_id = hit["objectID"].as_str().unwrap_or("");
                    let url = hit["url"]
                        .as_str()
                        .filter(|s| !s.trim().is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("https://news.ycombinator.com/item?id={}", object_id));
                    let points = hit["points"].as_u64().unwrap_or(0);
                    let comments = hit["num_comments"].as_u64().unwrap_or(0);
                    let snippet = format!("Hacker News ({} pts, {} commentaires)", points, comments);
                    Some(serde_json::json!({
                        "title": title,
                        "url": url,
                        "snippet": snippet
                    }))
                })
                .take(max_results)
                .collect()
        })
        .unwrap_or_default()
}

fn search_hn_algolia(query: &str, max_results: usize) -> Vec<Value> {
    let Ok(client) = build_http_client(6) else {
        return Vec::new();
    };
    let encoded_q = urlencoding::encode(query);
    let url = format!(
        "https://hn.algolia.com/api/v1/search?query={}&tags=story&hitsPerPage={}",
        encoded_q,
        max_results.max(1)
    );
    let Ok(resp) = client.get(&url).send() else {
        return Vec::new();
    };
    let Ok(data) = resp.json::<Value>() else {
        return Vec::new();
    };
    parse_hn_algolia_json(&data, max_results)
}

fn parse_github_repos_json(data: &Value, max_results: usize) -> Vec<Value> {
    data["items"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|repo| {
                    let name = repo["full_name"].as_str()?.trim();
                    let url = repo["html_url"].as_str()?.trim();
                    let desc = repo["description"].as_str().unwrap_or("").trim();
                    let stars = repo["stargazers_count"].as_u64().unwrap_or(0);
                    let snippet = if desc.is_empty() {
                        format!("GitHub repo ({} ★)", stars)
                    } else {
                        format!("{} ({} ★)", desc, stars)
                    };
                    Some(serde_json::json!({
                        "title": name,
                        "url": url,
                        "snippet": snippet
                    }))
                })
                .take(max_results)
                .collect()
        })
        .unwrap_or_default()
}

fn search_github_repos(query: &str, max_results: usize) -> Vec<Value> {
    let Ok(client) = build_http_client(6) else {
        return Vec::new();
    };
    let encoded_q = urlencoding::encode(query);
    let url = format!(
        "https://api.github.com/search/repositories?q={}&per_page={}",
        encoded_q,
        max_results.min(5).max(1)
    );
    let Ok(resp) = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
    else {
        return Vec::new();
    };
    if !resp.status().is_success() {
        return Vec::new();
    }
    let Ok(data) = resp.json::<Value>() else {
        return Vec::new();
    };
    parse_github_repos_json(&data, max_results)
}

fn looks_like_rust_query(query: &str) -> bool {
    let q = query.to_ascii_lowercase();
    ["rust", "cargo", "crate", "crates.io", "tokio", "serde", "reqwest", "tauri"]
        .iter()
        .any(|kw| q.contains(kw))
}

fn search_crates_io(query: &str, max_results: usize) -> Vec<Value> {
    if !looks_like_rust_query(query) {
        return Vec::new();
    }
    let Ok(client) = build_http_client(6) else {
        return Vec::new();
    };
    let encoded_q = urlencoding::encode(query);
    let url = format!(
        "https://crates.io/api/v1/crates?q={}&per_page={}",
        encoded_q,
        max_results.min(5).max(1)
    );
    let Ok(resp) = client.get(&url).send() else {
        return Vec::new();
    };
    let Ok(data) = resp.json::<Value>() else {
        return Vec::new();
    };
    data["crates"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|c| {
                    let id = c["id"].as_str()?;
                    let ver = c["newest_version"].as_str().unwrap_or("");
                    let desc = c["description"].as_str().unwrap_or("").trim();
                    Some(serde_json::json!({
                        "title": format!("{} ({})", id, ver),
                        "url": format!("https://crates.io/crates/{}", id),
                        "snippet": desc
                    }))
                })
                .take(max_results)
                .collect()
        })
        .unwrap_or_default()
}

pub fn search_web(query: &str, max_results: usize) -> Result<Value, String> {
    if query.trim().is_empty() {
        return Err("Requête de recherche vide.".to_string());
    }
    let cap = max_results.clamp(1, 15);

    let (ddg, bing, wiki_en, hn, gh, crates) = std::thread::scope(|s| {
        let t_ddg = s.spawn(|| search_ddg(query, cap));
        let t_bing = s.spawn(|| search_bing_rss(query, cap));
        let t_wiki = s.spawn(|| search_wikipedia(query, "en", cap.min(3)));
        let t_hn = s.spawn(|| search_hn_algolia(query, cap.min(3)));
        let t_gh = s.spawn(|| search_github_repos(query, cap.min(3)));
        let t_crates = s.spawn(|| search_crates_io(query, cap.min(3)));

        (
            t_ddg.join().unwrap_or_default(),
            t_bing.join().unwrap_or_default(),
            t_wiki.join().unwrap_or_default(),
            t_hn.join().unwrap_or_default(),
            t_gh.join().unwrap_or_default(),
            t_crates.join().unwrap_or_default(),
        )
    });

    let (engines_used, results) = rrf_merge(
        vec![
            ("duckduckgo_html", ddg),
            ("bing_rss", bing),
            ("hackernews_algolia", hn),
            ("github_repos", gh),
            ("crates_io", crates),
            ("wikipedia_en", wiki_en),
        ],
        cap,
    );

    Ok(serde_json::json!({
        "status": "success",
        "engine": engines_used.first().cloned().unwrap_or_else(|| "none".to_string()),
        "engines_used": engines_used,
        "query": query,
        "count": results.len(),
        "results": results
    }))
}

fn fetch_markdown_fast(url: &str, max_chars: usize) -> Result<String, String> {
    if !is_safe_public_http_url(url) {
        return Err("URL non publique ou protocole non autorisé.".to_string());
    }
    let client = build_http_client(7)?;
    let resp = client
        .get(url)
        .send()
        .map_err(|e| format!("Erreur téléchargement: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("Statut HTTP {}", resp.status().as_u16()));
    }
    let mut buf = Vec::new();
    resp.take(MAX_FETCH_BYTES as u64)
        .read_to_end(&mut buf)
        .map_err(|e| format!("Erreur lecture flux: {}", e))?;
    let html = String::from_utf8_lossy(&buf);
    let extracted = web_reader::extract_markdown(&html, max_chars);
    Ok(extracted.markdown)
}

fn pick_synthesis_backend(router: &LLMRouter) -> Option<&BackendConfig> {
    let is_local = |b: &BackendConfig| {
        b.provider_type == "ollama"
            || b.base_url.contains("127.0.0.1")
            || b.base_url.contains("localhost")
            || b.base_url.contains("192.168.")
    };
    router
        .backends
        .iter()
        .find(|b| b.is_enabled && is_local(b))
        .or_else(|| router.backends.iter().find(|b| b.is_enabled))
}

fn strip_think_blocks(raw: &str) -> String {
    if !raw.contains("<think>") {
        return raw.trim().to_string();
    }
    let re = Regex::new(r"(?is)<think>.*?</think>").unwrap();
    re.replace_all(raw, "").trim().to_string()
}

/// Méta-recherche parallèle + deep-fetch `web_reader` + synthèse RAG locale en 1 appel (style GhostQuery natif).
pub fn fact_check(
    query: &str,
    max_results: usize,
    deep_fetch: bool,
    router: Option<&LLMRouter>,
) -> Result<Value, String> {
    let search = search_web(query, max_results)?;
    let mut items = search["results"].as_array().cloned().unwrap_or_default();

    if deep_fetch && !items.is_empty() {
        let fetch_count = items.len().min(3);
        let urls: Vec<String> = items
            .iter()
            .take(fetch_count)
            .map(|it| it["url"].as_str().unwrap_or("").to_string())
            .collect();

        let fetched: Vec<Option<String>> = std::thread::scope(|s| {
            let handles: Vec<_> = urls
                .iter()
                .map(|u| s.spawn(move || fetch_markdown_fast(u, 2_500).ok()))
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().ok().flatten())
                .collect()
        });

        for (idx, md_opt) in fetched.into_iter().enumerate() {
            let snippet = items[idx]["snippet"].as_str().unwrap_or("").to_string();
            let content = match md_opt {
                Some(md) if md.trim().len() >= 120 => md,
                _ => snippet,
            };
            if let Some(obj) = items[idx].as_object_mut() {
                obj.insert("content".to_string(), Value::String(content));
            }
        }
        for item in items.iter_mut().skip(fetch_count) {
            let snippet = item["snippet"].as_str().unwrap_or("").to_string();
            if let Some(obj) = item.as_object_mut() {
                obj.insert("content".to_string(), Value::String(snippet));
            }
        }
    } else {
        for item in items.iter_mut() {
            let snippet = item["snippet"].as_str().unwrap_or("").to_string();
            if let Some(obj) = item.as_object_mut() {
                obj.insert("content".to_string(), Value::String(snippet));
            }
        }
    }

    let mut synthesis_backend = String::new();
    let mut answer = items
        .first()
        .and_then(|it| it["content"].as_str())
        .unwrap_or("")
        .chars()
        .take(500)
        .collect::<String>();

    if let Some(r) = router {
        if !items.is_empty() {
            if let Some(backend) = pick_synthesis_backend(r) {
                let mut ctx = String::new();
                for it in items.iter().take(3) {
                    let title = it["title"].as_str().unwrap_or("");
                    let url = it["url"].as_str().unwrap_or("");
                    let body = it["content"].as_str().unwrap_or("");
                    let clipped: String = body.chars().take(1_600).collect();
                    ctx.push_str(&format!("Source [{}] ({}):\n{}\n\n", title, url, clipped));
                }
                let client = LLMClient::new(
                    &backend.provider_type,
                    &backend.base_url,
                    &backend.model,
                    backend.api_key.clone(),
                );
                let msgs = vec![
                    ChatMessage {
                        role: "system".to_string(),
                        content: "Tu es un assistant de fact-checking. Synthétise de manière factuelle, objective et concise (3 à 5 phrases max, chiffres/dates exacts uniquement) les sources fournies pour répondre à la requête. N'invente rien.".to_string(),
                        images: None,
                    },
                    ChatMessage {
                        role: "user".to_string(),
                        content: format!("Requête: {}\n\nSources:\n{}", query, ctx),
                        images: None,
                    },
                ];
                if let Ok(resp) = client.chat_completion(&msgs, None, "off") {
                    let cleaned = strip_think_blocks(&resp.content);
                    if !cleaned.is_empty() {
                        answer = cleaned;
                        synthesis_backend = format!("{}/{}", backend.id, backend.model);
                    }
                }
            }
        }
    }

    Ok(serde_json::json!({
        "status": "success",
        "query": query,
        "engines_used": search["engines_used"],
        "synthesis_backend": synthesis_backend,
        "count": items.len(),
        "answer": answer,
        "results": items
    }))
}

fn clean_html_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&nbsp;", " ")
        .trim()
        .to_string()
}

fn decode_ddg_href(raw_href: &str) -> String {
    let href = clean_html_entities(raw_href);
    if let Some(pos) = href.find("uddg=") {
        let rest = &href[pos + 5..];
        let encoded = rest.split('&').next().unwrap_or(rest);
        if let Ok(decoded) = urlencoding::decode(encoded) {
            return decoded.into_owned();
        }
    }
    if href.starts_with("//") {
        return format!("https:{}", href);
    }
    href
}

fn parse_ddg_html(html: &str, max_results: usize) -> Vec<Value> {
    let re_link = Regex::new(r#"(?is)<a[^>]*class="[^"]*result__a[^"]*"[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#).unwrap();
    let re_snip = Regex::new(r#"(?is)class="[^"]*result__snippet[^"]*"[^>]*>(.*?)</(?:a|div|span)>"#).unwrap();
    let re_tags = Regex::new(r"<[^>]+>").unwrap();

    let links: Vec<(String, String)> = re_link
        .captures_iter(html)
        .take(max_results)
        .map(|c| {
            let url = decode_ddg_href(&c[1]);
            let title = clean_html_entities(&re_tags.replace_all(&c[2], ""));
            (title, url)
        })
        .collect();

    let snips: Vec<String> = re_snip
        .captures_iter(html)
        .take(max_results)
        .map(|c| clean_html_entities(&re_tags.replace_all(&c[1], "")))
        .collect();

    links
        .into_iter()
        .enumerate()
        .filter(|(_, (t, u))| !t.is_empty() && u.starts_with("http"))
        .map(|(i, (title, url))| {
            let snippet = snips.get(i).cloned().unwrap_or_default();
            serde_json::json!({
                "title": title,
                "url": url,
                "snippet": snippet
            })
        })
        .collect()
}

fn parse_bing_rss(xml: &str, max_results: usize) -> Vec<Value> {
    let re_item = Regex::new(r"(?s)<item>(.*?)</item>").unwrap();
    let re_title = Regex::new(r"(?s)<title>(.*?)</title>").unwrap();
    let re_link = Regex::new(r"(?s)<link>(.*?)</link>").unwrap();
    let re_desc = Regex::new(r"(?s)<description>(.*?)</description>").unwrap();
    let unescape_xml = |s: &str| -> String {
        s.replace("&amp;", "&")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&#39;", "'")
            .trim()
            .to_string()
    };

    let mut results = Vec::new();
    for cap in re_item.captures_iter(xml).take(max_results) {
        let block = &cap[1];
        let title = re_title.captures(block).map(|c| unescape_xml(&c[1])).unwrap_or_default();
        let url = re_link.captures(block).map(|c| unescape_xml(&c[1])).unwrap_or_default();
        let snippet = re_desc.captures(block).map(|c| unescape_xml(&c[1])).unwrap_or_default();
        if !title.is_empty() || !url.is_empty() {
            results.push(serde_json::json!({
                "title": title,
                "url": url,
                "snippet": snippet
            }));
        }
    }
    results
}

pub fn fetch_web_page(url: &str, max_chars: usize) -> Result<Value, String> {
    if !is_safe_public_http_url(url) {
        return Err("Seules les URLs HTTP/HTTPS publiques sont autorisées.".to_string());
    }

    let client = build_http_client(12)?;
    let resp = client.get(url).send().map_err(|e| format!("Erreur téléchargement page: {}", e))?;
    let status = resp.status().as_u16();
    let text = resp.text().map_err(|e| format!("Erreur lecture contenu: {}", e))?;

    let extracted = web_reader::extract_markdown(&text, max_chars);
    let looks_like_spa = extracted.markdown.trim().len() < 220
        || (extracted.markdown.trim().len() < 400
            && (text.contains("Enable JavaScript")
                || text.contains("id=\"root\"")
                || text.contains("id=\"app\"")));

    if looks_like_spa {
        if let Ok(rendered) = earnest_browser::fetch_rendered_text(url, max_chars) {
            let cdp_len = rendered["content"].as_str().map(str::len).unwrap_or(0);
            if cdp_len > extracted.markdown.trim().len() {
                return Ok(serde_json::json!({
                    "status_code": status,
                    "title": rendered["title"],
                    "description": extracted.metadata.description,
                    "truncated": rendered["truncated"],
                    "rendered_via_cdp": true,
                    "content": rendered["content"]
                }));
            }
        }
    }

    Ok(serde_json::json!({
        "status_code": status,
        "title": extracted.metadata.title,
        "description": extracted.metadata.description,
        "truncated": extracted.truncated,
        "content": extracted.markdown
    }))
}

#[cfg(test)]
mod tests {
    use super::{
        filter_relevant_results, is_safe_public_http_url, parse_bing_rss, parse_ddg_html,
        parse_github_repos_json, parse_hn_algolia_json, rrf_merge, strip_think_blocks,
    };

    #[test]
    fn parse_ddg_html_extracts_clean_results() {
        let html = r###"<div class="result"><a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fwww.allocine.fr%2Ffilm%2Faucinema%2F&amp;rut=1">Sorties Cinéma</a><a class="result__snippet" href="#">Les prochains films en salle</a></div>"###;
        let items = parse_ddg_html(html, 5);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["title"], "Sorties Cinéma");
        assert_eq!(items[0]["url"], "https://www.allocine.fr/film/aucinema/");
        assert_eq!(items[0]["snippet"], "Les prochains films en salle");
    }

    #[test]
    fn parse_bing_rss_extracts_items() {
        let xml = r#"<rss><channel><item><title>FLUX.2 &amp; Dev</title><link>https://bfl.ai/flux2</link><description>32B flow matching model</description></item></channel></rss>"#;
        let items = parse_bing_rss(xml, 5);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["title"], "FLUX.2 & Dev");
        assert_eq!(items[0]["url"], "https://bfl.ai/flux2");
    }

    #[test]
    fn rrf_merge_deduplicates_and_boosts_multi_engine_hits() {
        let ddg = vec![
            serde_json::json!({"title": "Alpha", "url": "https://example.com/a/", "snippet": "short"}),
            serde_json::json!({"title": "Beta", "url": "https://example.com/b?utm_source=x", "snippet": "b1"}),
        ];
        let bing = vec![
            serde_json::json!({"title": "Beta Long", "url": "https://example.com/b", "snippet": "much longer snippet"}),
        ];
        let (engines, merged) = rrf_merge(vec![("ddg", ddg), ("bing", bing)], 5);
        assert_eq!(engines, vec!["ddg", "bing"]);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0]["url"], "https://example.com/b?utm_source=x");
        assert_eq!(merged[0]["snippet"], "much longer snippet");
        assert_eq!(merged[0]["sources"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn ssrf_guard_blocks_private_and_loopback_hosts() {
        assert!(!is_safe_public_http_url("http://127.0.0.1:8080/secret"));
        assert!(!is_safe_public_http_url("http://localhost:11434/api/tags"));
        assert!(!is_safe_public_http_url("http://192.168.1.165:11434"));
        assert!(!is_safe_public_http_url("http://169.254.169.254/latest"));
        assert!(!is_safe_public_http_url("file:///etc/passwd"));
        assert!(is_safe_public_http_url("https://api-docs.deepseek.com/quick_start/pricing"));
    }

    #[test]
    fn parse_hn_and_github_json_extract_clean_items() {
        let hn = serde_json::json!({
            "hits": [{"title": "Llama.cpp v1.1", "objectID": "42", "url": "", "points": 120, "num_comments": 15}]
        });
        let hn_items = parse_hn_algolia_json(&hn, 3);
        assert_eq!(hn_items[0]["url"], "https://news.ycombinator.com/item?id=42");

        let gh = serde_json::json!({
            "items": [{"full_name": "ollama/ollama", "html_url": "https://github.com/ollama/ollama", "description": "Run local LLMs", "stargazers_count": 1000}]
        });
        let gh_items = parse_github_repos_json(&gh, 3);
        assert_eq!(gh_items[0]["title"], "ollama/ollama");
        assert_eq!(strip_think_blocks("<think>abc</think>Resultat"), "Resultat");
    }

    #[test]
    fn filter_relevant_results_drops_unrelated_bing_noise() {
        let items = vec![
            serde_json::json!({"title": "Super U | Magasin U", "url": "https://magasins-u.com", "snippet": "Courses en ligne"}),
            serde_json::json!({"title": "Super Mario Bros. NES Palette", "url": "https://lospec.com/smb", "snippet": "Exact NES color palette"}),
        ];
        let kept = filter_relevant_results("Super Mario Bros NES color palette", items);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0]["title"], "Super Mario Bros. NES Palette");
    }
}
