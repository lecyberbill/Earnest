export function createStatsPanel({
    summaryEl,
    listEl,
    btnRefresh,
    btnExpand,
    excludeDefaultChk,
    modalEl,
    modalBodyEl,
    btnCloseModal,
}) {
    let lastData = null;
    let activeFilter = 'all'; // 'all' | 'delivered' | 'undelivered'
    let activeModel = null;
    let selectedProjectId = null;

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

    function fmtDuration(ms) {
        const totalSec = Math.max(0, Math.round(Number(ms || 0) / 1000));
        const h = Math.floor(totalSec / 3600);
        const m = Math.floor((totalSec % 3600) / 60);
        const s = totalSec % 60;
        if (h > 0) return `${h}h ${String(m).padStart(2, '0')}m ${String(s).padStart(2, '0')}s`;
        if (m > 0) return `${m}m ${String(s).padStart(2, '0')}s`;
        return `${s}s`;
    }

    function renderSidebar(data) {
        if (!summaryEl || !listEl) return;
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
            const dur = fmtDuration(p.duration_ms);
            return `
                <div class="stats-sidebar-proj" data-pid="${escapeHtml(p.project_id)}" title="${escapeHtml(p.project_id)}" style="cursor:pointer; padding:0.35rem 0.4rem; border-bottom:1px solid rgba(255,255,255,0.05); font-size:0.73rem;">
                    <div style="display:flex; justify-content:space-between; align-items:center; gap:4px;">
                        <span style="font-weight:600; color:var(--text-main); white-space:nowrap; overflow:hidden; text-overflow:ellipsis;">${icon} ${escapeHtml(name)}</span>
                        <span style="font-size:0.66rem; color:var(--text-muted); white-space:nowrap;">${p.runs} runs</span>
                    </div>
                    <div style="display:flex; justify-content:space-between; font-size:0.66rem; color:var(--text-muted); margin-top:2px;">
                        <span>${fmtNum(p.tokens)} tok · ${dur}</span>
                        <span>${escapeHtml(p.primary_model || '-')}</span>
                    </div>
                </div>
            `;
        }).join('');

        listEl.querySelectorAll('.stats-sidebar-proj').forEach((el) => {
            el.addEventListener('click', () => {
                selectedProjectId = el.getAttribute('data-pid');
                openFullModal();
            });
        });
    }

    async function loadProjectDetail(pid, detailEl) {
        if (!pid || !detailEl) return;
        detailEl.innerHTML = `<div style="color:var(--text-muted); padding:1rem; font-size:0.8rem;">Chargement des runs de <code>${escapeHtml(pid)}</code>…</div>`;
        try {
            const res = await fetch(`/api/ide/stats/project?project_id=${encodeURIComponent(pid)}`);
            const d = await res.json();
            if (!res.ok || d.error) throw new Error(d.error || `HTTP ${res.status}`);
            const runs = d.runs || [];
            const rows = runs.map((r) => {
                const stColor = r.status === 'success' ? '#4ade80' : (r.status === 'failed' ? '#f87171' : '#fbbf24');
                const dur = fmtDuration(r.duration_ms);
                return `
                    <tr style="border-bottom:1px solid rgba(255,255,255,0.05);">
                        <td style="padding:5px 6px; font-family:var(--font-mono); font-size:0.7rem; color:#94a3b8;">${escapeHtml(r.id)}</td>
                        <td style="padding:5px 6px; color:${stColor}; font-weight:600; font-size:0.72rem;">${escapeHtml(r.status)}</td>
                        <td style="padding:5px 6px; font-size:0.72rem;">${escapeHtml(r.model)}</td>
                        <td style="padding:5px 6px; text-align:right; font-size:0.72rem;">${fmtNum(r.tokens)}</td>
                        <td style="padding:5px 6px; text-align:right; font-size:0.72rem;">${dur}</td>
                        <td style="padding:5px 6px; font-size:0.7rem; color:var(--text-muted); max-width:260px; white-space:nowrap; overflow:hidden; text-overflow:ellipsis;" title="${escapeHtml(r.prompt)}">${escapeHtml(r.prompt)}</td>
                    </tr>
                `;
            }).join('');
            detailEl.innerHTML = `
                <div style="font-weight:700; font-size:0.84rem; margin-bottom:0.5rem; color:#e2e8f0;">📁 ${escapeHtml(pid)} <span style="color:var(--text-muted); font-weight:400;">(${runs.length} runs)</span></div>
                <div style="overflow:auto; flex:1;">
                    <table style="width:100%; border-collapse:collapse;">
                        <thead>
                            <tr style="text-align:left; font-size:0.68rem; color:var(--text-muted); border-bottom:1px solid var(--border);">
                                <th style="padding:4px 6px;">Run</th><th style="padding:4px 6px;">Statut</th><th style="padding:4px 6px;">Modèle</th><th style="padding:4px 6px; text-align:right;">Tokens</th><th style="padding:4px 6px; text-align:right;">Durée</th><th style="padding:4px 6px;">Prompt</th>
                            </tr>
                        </thead>
                        <tbody>${rows}</tbody>
                    </table>
                </div>
            `;
        } catch (err) {
            detailEl.innerHTML = `<div style="color:var(--accent-rose); padding:1rem;">❌ ${escapeHtml(err.message)}</div>`;
        }
    }

    function renderFullModal() {
        if (!modalBodyEl || !lastData) return;
        const s = lastData.summary || {};
        const allProjects = lastData.projects || [];
        const filtered = allProjects.filter((p) => {
            if (activeFilter === 'delivered' && !p.delivered) return false;
            if (activeFilter === 'undelivered' && p.delivered) return false;
            if (activeModel && p.primary_model !== activeModel) return false;
            return true;
        });

        const tileStyle = (active) => `cursor:pointer; padding:0.55rem 0.75rem; border-radius:6px; border:1px solid ${active ? '#38bdf8' : 'var(--border)'}; background:${active ? 'rgba(56,189,248,0.12)' : 'var(--bg-app)'};`;
        const modelBtns = Object.entries(s.models || {})
            .sort((a, b) => b[1] - a[1])
            .map(([m, c]) => `<button class="stats-model-chip" data-model="${escapeHtml(m)}" style="cursor:pointer; padding:2px 8px; border-radius:4px; font-size:0.72rem; border:1px solid ${activeModel === m ? '#38bdf8' : 'var(--border)'}; background:${activeModel === m ? 'rgba(56,189,248,0.18)' : 'rgba(255,255,255,0.03)'}; color:#bae6fd;">${escapeHtml(m)} (${c})</button>`)
            .join('');

        modalBodyEl.innerHTML = `
            <div style="display:grid; grid-template-columns:repeat(4, 1fr); gap:0.5rem;">
                <div class="stats-kpi-tile" data-filter="all" style="${tileStyle(activeFilter === 'all')}">
                    <div style="font-size:0.68rem; color:var(--text-muted);">TOTAL PROJETS</div>
                    <div style="font-size:1.1rem; font-weight:700;">${s.total_projects || 0}</div>
                </div>
                <div class="stats-kpi-tile" data-filter="delivered" style="${tileStyle(activeFilter === 'delivered')}">
                    <div style="font-size:0.68rem; color:var(--text-muted);">LIVRÉS</div>
                    <div style="font-size:1.1rem; font-weight:700; color:#4ade80;">${s.delivered_projects || 0}</div>
                </div>
                <div class="stats-kpi-tile" data-filter="undelivered" style="${tileStyle(activeFilter === 'undelivered')}">
                    <div style="font-size:0.68rem; color:var(--text-muted);">NON LIVRÉS</div>
                    <div style="font-size:1.1rem; font-weight:700; color:#fbbf24;">${s.undelivered_projects || 0}</div>
                </div>
                <div style="${tileStyle(false)} cursor:default;">
                    <div style="font-size:0.68rem; color:var(--text-muted);">MOY. / PROJET LIVRÉ</div>
                    <div style="font-size:0.95rem; font-weight:700;">${fmtNum(Math.round(s.avg_tokens_per_delivered || 0))} tok</div>
                </div>
            </div>
            <div style="display:flex; flex-wrap:wrap; gap:6px; align-items:center;">${modelBtns}</div>
            <div style="display:grid; grid-template-columns:340px 1fr; gap:0.75rem; flex:1; min-height:0;">
                <div id="stats-modal-proj-list" style="overflow-y:auto; border:1px solid var(--border); border-radius:6px; background:var(--bg-app);">
                    ${filtered.map((p) => {
                        const sel = selectedProjectId === p.project_id;
                        const name = p.project_id.split(/[\\/]/).filter(Boolean).pop() || p.project_id;
                        return `<div class="stats-modal-proj" data-pid="${escapeHtml(p.project_id)}" style="cursor:pointer; padding:0.45rem 0.6rem; border-bottom:1px solid rgba(255,255,255,0.05); background:${sel ? 'rgba(56,189,248,0.14)' : 'transparent'};">
                            <div style="display:flex; justify-content:space-between; font-size:0.78rem; font-weight:600;"><span>${p.delivered ? '✅' : '⏳'} ${escapeHtml(name)}</span><span>${p.runs} runs</span></div>
                            <div style="display:flex; justify-content:space-between; font-size:0.68rem; color:var(--text-muted); margin-top:2px;"><span>${fmtNum(p.tokens)} tok</span><span>${escapeHtml(p.primary_model || '-')}</span></div>
                        </div>`;
                    }).join('')}
                </div>
                <div id="stats-modal-detail" style="overflow:hidden; display:flex; flex-direction:column; border:1px solid var(--border); border-radius:6px; background:var(--bg-app); padding:0.65rem;">
                    <div style="color:var(--text-muted); font-size:0.8rem; margin:auto;">Clique sur un projet à gauche pour voir le détail de ses runs.</div>
                </div>
            </div>
        `;

        modalBodyEl.querySelectorAll('.stats-kpi-tile[data-filter]').forEach((el) => {
            el.addEventListener('click', () => {
                activeFilter = el.getAttribute('data-filter');
                renderFullModal();
            });
        });
        modalBodyEl.querySelectorAll('.stats-model-chip').forEach((el) => {
            el.addEventListener('click', () => {
                const m = el.getAttribute('data-model');
                activeModel = activeModel === m ? null : m;
                renderFullModal();
            });
        });
        const detailEl = modalBodyEl.querySelector('#stats-modal-detail');
        modalBodyEl.querySelectorAll('.stats-modal-proj').forEach((el) => {
            el.addEventListener('click', () => {
                selectedProjectId = el.getAttribute('data-pid');
                renderFullModal();
            });
        });
        if (selectedProjectId) {
            loadProjectDetail(selectedProjectId, detailEl);
        }
    }

    function openFullModal() {
        if (!modalEl) return;
        modalEl.style.display = 'flex';
        if (lastData) renderFullModal();
        else refresh().then(renderFullModal);
    }

    async function refresh() {
        if (!summaryEl || !listEl) return;
        const ex = excludeDefaultChk ? excludeDefaultChk.checked : true;
        listEl.innerHTML = `<div style="color:var(--text-muted); font-size:0.75rem; padding:0.75rem; text-align:center;">Chargement…</div>`;
        try {
            const res = await fetch(`/api/ide/stats/deliveries?exclude_default=${ex ? 'true' : 'false'}`);
            const data = await res.json();
            if (!res.ok || data.error) throw new Error(data.error || `HTTP ${res.status}`);
            lastData = data;
            renderSidebar(data);
            if (modalEl && modalEl.style.display === 'flex') renderFullModal();
        } catch (err) {
            listEl.innerHTML = `<div style="color:var(--accent-rose); font-size:0.75rem; padding:0.75rem;">❌ ${escapeHtml(err.message)}</div>`;
        }
    }

    if (btnRefresh) btnRefresh.addEventListener('click', refresh);
    if (btnExpand) btnExpand.addEventListener('click', openFullModal);
    if (excludeDefaultChk) excludeDefaultChk.addEventListener('change', refresh);
    if (btnCloseModal && modalEl) {
        btnCloseModal.addEventListener('click', () => { modalEl.style.display = 'none'; });
    }

    return { refresh, openFullModal };
}
