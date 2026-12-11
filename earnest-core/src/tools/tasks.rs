use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use serde_json::Value;

const MAX_BUFFER_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone)]
pub struct TaskEvent {
    pub task_id: String,
    pub command: String,
    pub status: String,
    pub exit_code: i32,
    pub duration_ms: u128,
    pub tail: String,
}

#[derive(Default)]
struct TaskBuffer {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

impl TaskBuffer {
    fn append_capped(target: &mut Vec<u8>, chunk: &[u8]) {
        target.extend_from_slice(chunk);
        if target.len() > MAX_BUFFER_BYTES {
            let excess = target.len() - MAX_BUFFER_BYTES;
            target.drain(..excess);
        }
    }

    fn tail_string(&self, max_chars: usize) -> String {
        let out = String::from_utf8_lossy(&self.stdout);
        let err = String::from_utf8_lossy(&self.stderr);
        let combined = if err.trim().is_empty() {
            out.to_string()
        } else if out.trim().is_empty() {
            err.to_string()
        } else {
            format!("{}\n[stderr]\n{}", out, err)
        };
        let total = combined.chars().count();
        if total <= max_chars {
            combined
        } else {
            let skip = total - max_chars;
            format!("...{}", combined.chars().skip(skip).collect::<String>())
        }
    }
}

struct TaskEntry {
    command: String,
    status: String,
    exit_code: Option<i32>,
    started_at: Instant,
    duration_ms: Option<u128>,
    pid: u32,
    killed: Arc<AtomicBool>,
    buffer: Arc<Mutex<TaskBuffer>>,
}

pub struct TaskManager {
    tasks: Arc<Mutex<HashMap<String, TaskEntry>>>,
    next_id: AtomicUsize,
    event_tx: mpsc::Sender<TaskEvent>,
    event_rx: Mutex<mpsc::Receiver<TaskEvent>>,
}

impl Default for TaskManager {
    fn default() -> Self {
        Self::new()
    }
}

impl TaskManager {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tasks: Arc::new(Mutex::new(HashMap::new())),
            next_id: AtomicUsize::new(1),
            event_tx: tx,
            event_rx: Mutex::new(rx),
        }
    }

    pub fn has_running_tasks(&self) -> bool {
        let guard = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        guard.values().any(|t| t.status == "running")
    }

    pub fn drain_completed_events(&self) -> Vec<TaskEvent> {
        let rx = self.event_rx.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = Vec::new();
        while let Ok(ev) = rx.try_recv() {
            out.push(ev);
        }
        out
    }

    pub fn wait_for_event(&self, timeout: Duration) -> Option<TaskEvent> {
        let rx = self.event_rx.lock().unwrap_or_else(|e| e.into_inner());
        rx.recv_timeout(timeout).ok()
    }

    pub fn kill_all(&self) {
        let pids: Vec<(u32, Arc<AtomicBool>)> = {
            let mut guard = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .values_mut()
                .filter(|t| t.status == "running")
                .map(|t| {
                    t.status = "killed".to_string();
                    t.killed.store(true, Ordering::SeqCst);
                    (t.pid, t.killed.clone())
                })
                .collect()
        };
        for (pid, _) in pids {
            kill_pid_tree(pid);
        }
    }

    pub fn run_command_with_handoff(
        &self,
        command: &str,
        timeout_secs: u64,
        wait_ms: u64,
        cwd: Option<&Path>,
    ) -> Result<Value, String> {
        let mut cmd = crate::hidden_command(if cfg!(target_os = "windows") { "powershell" } else { "sh" });
        if cfg!(target_os = "windows") {
            cmd.args(["-NoProfile", "-NonInteractive", "-Command", command]);
        } else {
            cmd.args(["-c", command]);
        }

        if let Some(dir) = cwd {
            if dir.is_dir() {
                cmd.current_dir(dir);
            }
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let start = Instant::now();
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Échec du lancement du sous-processus : {}", e))?;
        let pid = child.id();

        let buffer = Arc::new(Mutex::new(TaskBuffer::default()));
        let killed = Arc::new(AtomicBool::new(false));
        let mut child_out = child.stdout.take();
        let mut child_err = child.stderr.take();

        let buf_out = buffer.clone();
        let out_handle = std::thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            if let Some(ref mut r) = child_out {
                while let Ok(n) = r.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    let mut b = buf_out.lock().unwrap_or_else(|e| e.into_inner());
                    TaskBuffer::append_capped(&mut b.stdout, &chunk[..n]);
                }
            }
        });

        let buf_err = buffer.clone();
        let err_handle = std::thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            if let Some(ref mut r) = child_err {
                while let Ok(n) = r.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    let mut b = buf_err.lock().unwrap_or_else(|e| e.into_inner());
                    TaskBuffer::append_capped(&mut b.stderr, &chunk[..n]);
                }
            }
        });

        let task_id = format!("task_{}", self.next_id.fetch_add(1, Ordering::SeqCst));
        let effective_secs = if timeout_secs == 0 {
            600
        } else {
            timeout_secs.clamp(1, 1800)
        };
        let effective_wait = wait_ms.clamp(200, 30_000);
        let (done_tx, done_rx) = mpsc::channel::<(String, i32, u128)>();

        {
            let mut guard = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
            guard.insert(
                task_id.clone(),
                TaskEntry {
                    command: command.to_string(),
                    status: "running".to_string(),
                    exit_code: None,
                    started_at: start,
                    duration_ms: None,
                    pid,
                    killed: killed.clone(),
                    buffer: buffer.clone(),
                },
            );
        }

        let tasks_ref = self.tasks.clone();
        let event_tx = self.event_tx.clone();
        let tid_bg = task_id.clone();
        let cmd_bg = command.to_string();
        let buf_bg = buffer.clone();
        let killed_bg = killed.clone();

        std::thread::spawn(move || {
            let (status_str, exit_code) = wait_child_until(
                &mut child,
                start,
                Duration::from_secs(effective_secs),
                &killed_bg,
            );
            let _ = out_handle.join();
            let _ = err_handle.join();
            let duration_ms = start.elapsed().as_millis();

            let tail = {
                let b = buf_bg.lock().unwrap_or_else(|e| e.into_inner());
                b.tail_string(4000)
            };

            let was_still_running = {
                let mut guard = tasks_ref.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(entry) = guard.get_mut(&tid_bg) {
                    let prev_running = entry.status == "running";
                    if entry.status != "killed" {
                        entry.status = status_str.clone();
                    }
                    entry.exit_code = Some(exit_code);
                    entry.duration_ms = Some(duration_ms);
                    prev_running
                } else {
                    false
                }
            };

            let _ = done_tx.send((status_str.clone(), exit_code, duration_ms));

            if was_still_running {
                let _ = event_tx.send(TaskEvent {
                    task_id: tid_bg,
                    command: cmd_bg,
                    status: status_str,
                    exit_code,
                    duration_ms,
                    tail,
                });
            }
        });

        match done_rx.recv_timeout(Duration::from_millis(effective_wait)) {
            Ok((status_str, exit_code, duration_ms)) => {
                let (stdout, stderr) = {
                    let mut guard = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
                    guard.remove(&task_id);
                    let b = buffer.lock().unwrap_or_else(|e| e.into_inner());
                    (
                        String::from_utf8_lossy(&b.stdout).to_string(),
                        String::from_utf8_lossy(&b.stderr).to_string(),
                    )
                };
                // Vider l'éventuel événement déjà émis juste avant le remove
                let _ = self.drain_completed_events();
                Ok(serde_json::json!({
                    "status": status_str,
                    "exit_code": exit_code,
                    "stdout": stdout,
                    "stderr": stderr,
                    "duration_ms": duration_ms
                }))
            }
            Err(_) => {
                let tail = {
                    let b = buffer.lock().unwrap_or_else(|e| e.into_inner());
                    b.tail_string(1500)
                };
                Ok(serde_json::json!({
                    "status": "running",
                    "task_id": task_id,
                    "command": command,
                    "wait_ms": effective_wait,
                    "tail": tail,
                    "message": format!(
                        "Commande toujours en cours après {} ms, basculée en tâche de fond ({}). Tu peux continuer un autre travail ou rendre la main : tu seras réveillé automatiquement à la fin.",
                        effective_wait, task_id
                    )
                }))
            }
        }
    }

    pub fn manage_task(&self, action: &str, task_id: Option<&str>) -> Value {
        match action {
            "list" => {
                let guard = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
                let items: Vec<Value> = guard
                    .iter()
                    .map(|(id, t)| {
                        serde_json::json!({
                            "task_id": id,
                            "command": t.command,
                            "status": t.status,
                            "exit_code": t.exit_code,
                            "elapsed_ms": t.duration_ms.unwrap_or_else(|| t.started_at.elapsed().as_millis()),
                        })
                    })
                    .collect();
                serde_json::json!({ "status": "ok", "tasks": items })
            }
            "status" => {
                let tid = task_id.unwrap_or("").trim();
                let guard = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(t) = guard.get(tid) {
                    let tail = {
                        let b = t.buffer.lock().unwrap_or_else(|e| e.into_inner());
                        b.tail_string(4000)
                    };
                    serde_json::json!({
                        "status": t.status,
                        "task_id": tid,
                        "command": t.command,
                        "exit_code": t.exit_code,
                        "elapsed_ms": t.duration_ms.unwrap_or_else(|| t.started_at.elapsed().as_millis()),
                        "tail": tail,
                    })
                } else {
                    serde_json::json!({ "status": "not_found", "task_id": tid })
                }
            }
            "kill" => {
                let tid = task_id.unwrap_or("").trim();
                let pid_opt = {
                    let mut guard = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(t) = guard.get_mut(tid) {
                        t.killed.store(true, Ordering::SeqCst);
                        t.status = "killed".to_string();
                        Some(t.pid)
                    } else {
                        None
                    }
                };
                if let Some(pid) = pid_opt {
                    kill_pid_tree(pid);
                    serde_json::json!({ "status": "killed", "task_id": tid })
                } else {
                    serde_json::json!({ "status": "not_found", "task_id": tid })
                }
            }
            other => serde_json::json!({
                "status": "error",
                "error": format!("Action inconnue '{}' (attendu: list, status, kill)", other)
            }),
        }
    }
}

impl Drop for TaskManager {
    fn drop(&mut self) {
        self.kill_all();
    }
}

fn wait_child_until(
    child: &mut Child,
    start: Instant,
    limit: Duration,
    killed: &AtomicBool,
) -> (String, i32) {
    loop {
        if killed.load(Ordering::SeqCst) {
            kill_pid_tree(child.id());
            let _ = child.kill();
            let _ = child.wait();
            return ("killed".to_string(), -1);
        }
        match child.try_wait() {
            Ok(Some(st)) => {
                let code = st.code().unwrap_or(-1);
                let status = if code == 0 { "success" } else { "error" };
                return (status.to_string(), code);
            }
            Ok(None) => {
                if start.elapsed() >= limit {
                    kill_pid_tree(child.id());
                    let _ = child.kill();
                    let _ = child.wait();
                    return ("timeout".to_string(), -1);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => return ("error".to_string(), -1),
        }
    }
}

fn kill_pid_tree(pid: u32) {
    #[cfg(target_os = "windows")]
    {
        let pid_s = pid.to_string();
        let _ = crate::hidden_command("taskkill")
            .args(["/T", "/F", "/PID", &pid_s])
            .output();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = pid;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_command_completes_synchronously() {
        let mgr = TaskManager::new();
        let cmd = if cfg!(windows) { "Write-Output 'hello-sync'" } else { "echo hello-sync" };
        let res = mgr.run_command_with_handoff(cmd, 15, 5000, None).unwrap();
        assert_eq!(res["status"], "success");
        assert!(res["stdout"].as_str().unwrap_or("").contains("hello-sync"));
        assert!(!mgr.has_running_tasks());
    }

    #[test]
    fn slow_command_hands_off_async_and_emits_completion_event() {
        let mgr = TaskManager::new();
        let cmd = if cfg!(windows) {
            "Start-Sleep -Milliseconds 600; Write-Output 'done-async'"
        } else {
            "sleep 0.6; echo done-async"
        };
        let res = mgr.run_command_with_handoff(cmd, 15, 250, None).unwrap();
        assert_eq!(res["status"], "running");
        let tid = res["task_id"].as_str().unwrap().to_string();
        assert!(mgr.has_running_tasks());

        let ev = mgr.wait_for_event(Duration::from_secs(5)).expect("expected completion event");
        assert_eq!(ev.task_id, tid);
        assert_eq!(ev.status, "success");
        assert!(ev.tail.contains("done-async"));
        assert!(!mgr.has_running_tasks());
    }

    #[test]
    fn manage_task_unknown_action_returns_error() {
        let mgr = TaskManager::new();
        let res = mgr.manage_task("bogus", None);
        assert_eq!(res["status"], "error");
    }
}