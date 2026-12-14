/**
 * Machine à états explicite du run Copilote + suivi après rechargement (F5).
 * Évite que le bouton Envoyer reste bloqué ou que l'UI paraisse figée si le flux SSE coupe.
 */
export function createRunStateController({
    btnAgentSend,
    btnAgentStop,
    btnEscalateArch,
    showNotice,
    onRecoveredFinish,
}) {
    let phase = 'idle'; // 'idle' | 'running' | 'awaiting_approval'
    let pollTimer = null;
    let monitoredRunId = null;
    let lastLogId = 0;

    function syncButtons() {
        const isRunning = phase === 'running';
        if (btnAgentSend) btnAgentSend.disabled = isRunning;
        if (btnAgentStop) btnAgentStop.style.display = isRunning ? 'inline-block' : 'none';
        if (!isRunning && btnEscalateArch) {
            btnEscalateArch.style.display = 'none';
        }
    }

    function setPhase(next) {
        phase = next;
        syncButtons();
    }

    function getPhase() {
        return phase;
    }

    function stopMonitor() {
        if (pollTimer) {
            clearInterval(pollTimer);
            pollTimer = null;
        }
        monitoredRunId = null;
    }

    function attachBackgroundMonitor(runId, getRoot) {
        if (!runId || phase === 'running' || monitoredRunId === runId) return;
        stopMonitor();
        monitoredRunId = runId;
        if (typeof showNotice === 'function') {
            showNotice(`Run actif en arrière-plan (${runId}) — suivi automatique activé.`);
        }

        const tick = async () => {
            try {
                const root = typeof getRoot === 'function' ? (getRoot() || '.') : '.';
                const [statusRes, logsRes] = await Promise.all([
                    fetch(`/api/ide/governance/status?root=${encodeURIComponent(root)}`),
                    fetch(`/api/ide/logs?since=${lastLogId}`).catch(() => null),
                ]);
                if (logsRes && logsRes.ok) {
                    const entries = await logsRes.json().catch(() => []);
                    if (Array.isArray(entries) && entries.length > 0) {
                        const tail = entries[entries.length - 1];
                        if (tail && typeof tail.id === 'number') lastLogId = tail.id;
                    }
                }
                if (!statusRes.ok) return;
                const d = await statusRes.json();
                if (!d.active_run || d.active_run.id !== runId) {
                    stopMonitor();
                    setPhase(d.pending_approval ? 'awaiting_approval' : 'idle');
                    if (typeof onRecoveredFinish === 'function') {
                        await onRecoveredFinish(d);
                    }
                }
            } catch (_) {}
        };

        pollTimer = setInterval(tick, 2500);
    }

    return {
        getPhase,
        setPhase,
        syncButtons,
        attachBackgroundMonitor,
        stopMonitor,
    };
}
