use std::collections::HashMap;
use std::sync::{mpsc, Mutex, OnceLock};
use std::thread::ThreadId;
use std::time::{Duration, Instant};
use serde_json::Value;

static LIVE_STREAMS: OnceLock<Mutex<HashMap<ThreadId, mpsc::Sender<Vec<u8>>>>> = OnceLock::new();
static PENDING_QUESTIONS: OnceLock<Mutex<HashMap<String, mpsc::Sender<String>>>> = OnceLock::new();

pub struct LiveStreamGuard {
    tid: ThreadId,
}

impl Drop for LiveStreamGuard {
    fn drop(&mut self) {
        if let Some(lock) = LIVE_STREAMS.get() {
            if let Ok(mut map) = lock.lock() {
                map.remove(&self.tid);
            }
        }
    }
}

pub fn attach_live_stream(tx: mpsc::Sender<Vec<u8>>) -> LiveStreamGuard {
    let tid = std::thread::current().id();
    let lock = LIVE_STREAMS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut map) = lock.lock() {
        map.insert(tid, tx);
    }
    LiveStreamGuard { tid }
}

pub fn emit_live_sse(event_name: &str, payload: &Value) -> bool {
    let tid = std::thread::current().id();
    let Some(sse_tx) = LIVE_STREAMS
        .get()
        .and_then(|l| l.lock().ok())
        .and_then(|m| m.get(&tid).cloned())
    else {
        return false;
    };
    sse_tx
        .send(format!("event: {}\ndata: {}\n\n", event_name, payload).into_bytes())
        .is_ok()
}

pub fn resolve_pending_question(question_id: &str, answer: &str) -> bool {
    let lock = PENDING_QUESTIONS.get_or_init(|| Mutex::new(HashMap::new()));
    let sender = if let Ok(mut map) = lock.lock() {
        if question_id.is_empty() {
            let first_key = map.keys().next().cloned();
            first_key.and_then(|k| map.remove(&k))
        } else {
            map.remove(question_id)
        }
    } else {
        None
    };
    if let Some(tx) = sender {
        let _ = tx.send(answer.to_string());
        true
    } else {
        false
    }
}

pub fn ask_user_live(question: &str, options: &[String], context: Option<&str>) -> Value {
    let tid = std::thread::current().id();
    let Some(sse_tx) = LIVE_STREAMS
        .get()
        .and_then(|l| l.lock().ok())
        .and_then(|m| m.get(&tid).cloned())
    else {
        return serde_json::json!({
            "status": "unavailable",
            "message": "Mode non interactif (aucun flux UI connecté). Poursuis avec l'hypothèse la plus sûre et signale-la."
        });
    };

    let question_id = format!("ask_{}", &uuid::Uuid::new_v4().to_string().replace('-', "")[..10]);
    let (ans_tx, ans_rx) = mpsc::channel::<String>();
    {
        let lock = PENDING_QUESTIONS.get_or_init(|| Mutex::new(HashMap::new()));
        if let Ok(mut map) = lock.lock() {
            map.insert(question_id.clone(), ans_tx);
        }
    }

    let event_payload = serde_json::json!({
        "question_id": question_id,
        "question": question,
        "options": options,
        "context": context.unwrap_or("")
    });
    if sse_tx
        .send(format!("event: ask_user\ndata: {}\n\n", event_payload).into_bytes())
        .is_err()
    {
        if let Some(lock) = PENDING_QUESTIONS.get() {
            if let Ok(mut map) = lock.lock() {
                map.remove(&question_id);
            }
        }
        return serde_json::json!({
            "status": "unavailable",
            "message": "Flux UI fermé avant la réponse."
        });
    }

    let deadline = Instant::now() + Duration::from_secs(300);
    while Instant::now() < deadline {
        if crate::llm::client::CANCEL_LLM.load(std::sync::atomic::Ordering::SeqCst) {
            break;
        }
        match ans_rx.recv_timeout(Duration::from_millis(200)) {
            Ok(answer) => {
                return serde_json::json!({
                    "status": "answered",
                    "question_id": question_id,
                    "answer": answer
                });
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    if let Some(lock) = PENDING_QUESTIONS.get() {
        if let Ok(mut map) = lock.lock() {
            map.remove(&question_id);
        }
    }
    serde_json::json!({
        "status": "timeout",
        "message": "Aucune réponse reçue dans le délai imparti (300s) ou run annulé."
    })
}
