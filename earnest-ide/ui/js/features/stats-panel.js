export function createStatsPanel({
    summaryEl,
    listEl,
    btnRefresh,
    excludeDefaultChk,
}) {
    function escapeHtml(s) {
        return String(s ?? '')
            .replace(/&/g, '&amp;')
            .replace(/</g, '&lt;')
            .replace(/>/g, '&gt;')
            .replace(/"/g, '&quot;');
    }

    function fmtNum(n) {
        return Number(n || 0).toLocaleString('fr-FR');
    }

    async function refresh() {
        if (!summaryEl || !listEl) return;
        const ex = excludeDefaultChk ? excludeDefaultChk.checked : true;
        listEl.innerHTML = `<div style="color:var(--text-muted); font-size:0.75rem; padding:0.75rem; text-align:center;">Chargement…</div>`;
        try {
            const res = await fetch(`/api/ide/stats/deliveries?exclude_default=${ex ? 'true' : 'false'}`);
            const data = await res.json();
            if (!res.ok || data.error) {
                throw new Error(data.error || `HTTP ${res.status}`);
            }
            const s = data.summary || {};
            const pct = s.total_projects ? Math.round((s.delivered_projects / s.total_projects) * 100) : 0;
            const modelChips = Object.entries(s.models || {})
                .sort((a, b) => b[1] - a[1])
                .slice(0, 6)
                .map(([m, c]) => `<span style="background:rgba(56,189,248,0.1);border:1px solid rgba(56,189,248,0.28);color:#bae6fd;border-radius:4px;padding:1px 5px;font-size:0.65rem;">${escapeHtml(m)}: ${c}</span>`)
                .join(' ');

            summaryEl.innerHTML = `
                <div style="display:grid; grid-template-columns:1fr 1fr; gap:0.35rem;">
                    <div style="background:var(--bg-app); border:1px solid var(--border); border-radius:4px; padding:0.35rem 0.45rem;">
                        <div style="font-size:0.65rem; color:var(--text-muted);">PROJETS LIVRÉS</div>
                        <div style="font-size:0.88rem; font-weight:700; color:#4ade80;">${s.delivered_projects || 0} / ${s.total_projects || 0} (${pct}%)</div>
                    </div>
                    <div style="background:var(--bg-app); border:1px solid var(--border); border-radius:4px; padding:0.35rem 0.45rem;">
                        <div style="font-size:0.65rem; color:var(--text-muted);">MOY. / PROJET</div>
                        <div style="font-size:0.78rem; font-weight:600; color:var(--text-main);">${fmtNum(Math.round(s.avg_tokens_per_delivered || 0))} tok</div>
                        <div style="font-size:0.66rem; color:var(--text-muted);">${(s.avg_runs_per_project || 0).toFixed(1)} relances</div>
                    </div>
                </div>
                ${modelChips ? `<div style="display:flex; flex-wrap:wrap; gap:4px; margin-top:0.35rem;">${modelChips}</div>` : ''}
            `;

            const projects = data.projects || [];
            if (projects.length === 0) {
                listEl.innerHTML = `<div style="color:var(--text-muted); font-size:0.75rem; padding:1rem; text-align:center;">Aucun projet enregistré</div>`;
                return;
            }
            listEl.innerHTML = projects.map((p) => {
                const icon = p.delivered ? '✅' : '⏳';
                const name = p.project_id.split(/[\\/]/).filter(Boolean).pop() || p.project_id;
                const mins = Math.round((p.duration_ms || 0) / 60000);
                return `
                    <div title="${escapeHtml(p.project_id)}" style="padding:0.35rem 0.4rem; border-bottom:1px solid rgba(255,255,255,0.05); font-size:0.73rem;">
                        <div style="display:flex; justify-content:space-between; align-items:center; gap:4px;">
                            <span style="font-weight:600; color:var(--text-main); white-space:nowrap; overflow:hidden; text-overflow:ellipsis;">${icon} ${escapeHtml(name)}</span>
                            <span style="font-size:0.66rem; color:var(--text-muted); white-space:nowrap;">${p.runs} runs</span>
                        </div>
                        <div style="display:flex; justify-content:space-between; font-size:0.66rem; color:var(--text-muted); margin-top:2px;">
                            <span>${fmtNum(p.tokens)} tok · ${mins} min</span>
                            <span>${escapeHtml(p.primary_model || '-')}</span>
                        </div>
                    </div>
                `;
            }).join('');
        } catch (err) {
            listEl.innerHTML = `<div style="color:var(--accent-rose); font-size:0.75rem; padding:0.75rem;">❌ ${escapeHtml(err.message)}</div>`;
        }
    }

    if (btnRefresh) btnRefresh.addEventListener('click', refresh);
    if (excludeDefaultChk) excludeDefaultChk.addEventListener('change', refresh);

    return { refresh };
}
