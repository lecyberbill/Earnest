/**
 * Panneau Atlas LSP : cartographie hiérarchique des symboles du fichier actif,
 * documentation (hover) et navigation vers les appelants (references).
 */
export function createAtlasPanel({ getRoot, getActiveTab, openAt }) {
    const listEl = document.getElementById('atlas-symbols-list');
    const detailEl = document.getElementById('atlas-detail-box');
    const filterInput = document.getElementById('atlas-filter-input');
    const btnRefresh = document.getElementById('btn-refresh-atlas');
    const fileLabel = document.getElementById('atlas-active-file');

    let lastSymbols = [];
    let lastFilePath = '';

    const KIND_COLORS = {
        function: '#38bdf8',
        method: '#60a5fa',
        struct: '#4ade80',
        class: '#4ade80',
        enum: '#fbbf24',
        constant: '#c084fc',
        variable: '#94a3b8',
        module: '#f472b6',
        other: '#cbd5e1',
    };

    const KIND_SHORT = {
        function: 'fn',
        method: 'meth',
        struct: 'struct',
        class: 'class',
        enum: 'enum',
        constant: 'const',
        variable: 'var',
        module: 'mod',
        other: 'sym',
    };

    function escapeHtml(s) {
        return String(s || '').replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
    }

    async function loadSymbolDetails(sym) {
        if (!detailEl) return;
        const tab = getActiveTab();
        const root = getRoot() || '.';
        detailEl.style.display = 'block';
        detailEl.innerHTML = `<div style="color:var(--text-muted); font-size:0.72rem;">Chargement doc &amp; références pour <code>${escapeHtml(sym.name)}</code>…</div>`;

        const line = sym.sel_line || sym.start_line || 1;
        const col = sym.sel_col || 1;
        const code = tab ? (tab.content || '') : '';
        const lang = tab ? (tab.lang || 'rust') : 'rust';

        try {
            const [hoverRes, refsRes] = await Promise.all([
                fetch('/api/ide/lsp/hover', {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify({ language: lang, code, line, column: col, path: sym.file }),
                }).then(r => r.json()).catch(() => ({})),
                fetch('/api/ide/atlas/refs', {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify({ root, path: sym.file, line, column: col, code }),
                }).then(r => r.json()).catch(() => ({})),
            ]);

            const docs = Array.isArray(hoverRes.contents) ? hoverRes.contents.join('\n').trim() : '';
            const refs = Array.isArray(refsRes.references) ? refsRes.references : [];

            const refsHtml = refs.length
                ? refs.slice(0, 30).map((r) => {
                    const shortName = String(r.file || '').split('/').pop();
                    return `<button type="button" class="atlas-ref-btn" data-file="${escapeHtml(r.file)}" data-line="${r.line}" data-col="${r.column || 1}" style="display:block; width:100%; text-align:left; background:rgba(255,255,255,0.03); border:1px solid var(--border-subtle); color:#cbd5e1; border-radius:4px; padding:3px 6px; margin-top:3px; font-family:var(--font-mono); font-size:0.7rem; cursor:pointer;">↳ ${escapeHtml(shortName)}:${r.line}</button>`;
                }).join('')
                : '<div style="color:var(--text-muted); font-size:0.7rem;">Aucune référence trouvée.</div>';

            detailEl.innerHTML = `
                <div style="font-weight:700; color:${KIND_COLORS[sym.kind] || '#fff'}; font-size:0.78rem; margin-bottom:4px;">${escapeHtml(sym.name)} <span style="color:var(--text-muted); font-weight:400;">L${sym.start_line}–L${sym.end_line}</span></div>
                ${sym.detail ? `<pre style="margin:0 0 6px; padding:4px 6px; background:#0b0f19; border-radius:4px; font-size:0.7rem; color:#93c5fd; white-space:pre-wrap;">${escapeHtml(sym.detail)}</pre>` : ''}
                ${docs ? `<div style="margin-bottom:6px; padding:4px 6px; background:rgba(56,189,248,0.06); border-left:2px solid #38bdf8; font-size:0.71rem; color:var(--text-secondary); white-space:pre-wrap; max-height:110px; overflow-y:auto;">${escapeHtml(docs)}</div>` : ''}
                <div style="font-size:0.7rem; color:var(--text-muted); font-weight:600; margin-top:4px;">Appelants / Références (${refs.length})</div>
                <div style="max-height:130px; overflow-y:auto;">${refsHtml}</div>
            `;

            detailEl.querySelectorAll('.atlas-ref-btn').forEach((btn) => {
                btn.addEventListener('click', () => {
                    const f = btn.getAttribute('data-file');
                    const ln = Number(btn.getAttribute('data-line') || 1);
                    const cl = Number(btn.getAttribute('data-col') || 1);
                    if (f && typeof openAt === 'function') {
                        openAt(f, ln, cl);
                    }
                });
            });
        } catch (e) {
            detailEl.innerHTML = `<div style="color:var(--accent-rose); font-size:0.72rem;">Erreur détails LSP: ${escapeHtml(e.message)}</div>`;
        }
    }

    function renderTree(symbols, query) {
        if (!listEl) return;
        const q = (query || '').trim().toLowerCase();
        listEl.innerHTML = '';

        function filterMatches(sym) {
            if (!q) return true;
            if ((sym.name || '').toLowerCase().includes(q)) return true;
            return Array.isArray(sym.children) && sym.children.some(filterMatches);
        }

        function appendNode(sym, depth) {
            if (!filterMatches(sym)) return;
            const row = document.createElement('div');
            row.className = 'tree-node-row';
            row.style.paddingLeft = `${depth * 12 + 8}px`;
            row.style.display = 'flex';
            row.style.alignItems = 'center';
            row.style.gap = '6px';
            row.style.cursor = 'pointer';
            const color = KIND_COLORS[sym.kind] || '#cbd5e1';
            const tag = KIND_SHORT[sym.kind] || sym.kind || 'sym';
            row.innerHTML = `
                <span style="font-family:var(--font-mono); font-size:0.64rem; color:${color}; border:1px solid ${color}44; padding:0 4px; border-radius:3px; flex-shrink:0;">${escapeHtml(tag)}</span>
                <span style="flex:1; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; font-size:0.76rem;">${escapeHtml(sym.name)}</span>
                <span style="font-family:var(--font-mono); font-size:0.65rem; color:var(--text-muted);">L${sym.start_line}</span>
            `;
            row.title = sym.detail ? `${sym.detail} (L${sym.start_line}–L${sym.end_line})` : `L${sym.start_line}–L${sym.end_line}`;
            row.addEventListener('click', () => {
                if (typeof openAt === 'function') {
                    openAt(sym.file, sym.start_line, sym.sel_col || 1);
                }
                loadSymbolDetails(sym);
            });
            listEl.appendChild(row);
            if (Array.isArray(sym.children)) {
                sym.children.forEach((ch) => appendNode(ch, depth + 1));
            }
        }

        const visible = (symbols || []).filter(filterMatches);
        if (visible.length === 0) {
            listEl.innerHTML = '<div style="color:var(--text-muted); font-size:0.74rem; padding:0.75rem; text-align:center;">Aucun symbole trouvé.</div>';
            return;
        }
        visible.forEach((sym) => appendNode(sym, 0));
    }

    async function refresh() {
        const tab = getActiveTab();
        if (!tab || !tab.path) {
            if (fileLabel) fileLabel.textContent = 'Aucun fichier ouvert';
            if (listEl) listEl.innerHTML = '<div style="color:var(--text-muted); font-size:0.74rem; padding:0.75rem; text-align:center;">Ouvre un fichier source pour afficher sa cartographie.</div>';
            if (detailEl) detailEl.style.display = 'none';
            return;
        }
        lastFilePath = tab.path;
        if (fileLabel) fileLabel.textContent = tab.path.split('/').pop();
        if (listEl) listEl.innerHTML = '<div style="color:var(--text-muted); font-size:0.74rem; padding:0.75rem; text-align:center;">Indexation LSP…</div>';

        try {
            const root = getRoot() || '.';
            const res = await fetch(`/api/ide/atlas/file?root=${encodeURIComponent(root)}&path=${encodeURIComponent(tab.path)}`);
            const data = await res.json();
            if (data.error && (!data.symbols || data.symbols.length === 0)) {
                lastSymbols = [];
                if (listEl) listEl.innerHTML = `<div style="color:var(--accent-rose); font-size:0.72rem; padding:0.75rem;">${escapeHtml(data.error)}</div>`;
                return;
            }
            lastSymbols = Array.isArray(data.symbols) ? data.symbols : [];
            renderTree(lastSymbols, filterInput ? filterInput.value : '');
        } catch (e) {
            if (listEl) listEl.innerHTML = `<div style="color:var(--accent-rose); font-size:0.72rem; padding:0.75rem;">Erreur Atlas: ${escapeHtml(e.message)}</div>`;
        }
    }

    if (filterInput) {
        filterInput.addEventListener('input', () => {
            renderTree(lastSymbols, filterInput.value);
        });
    }
    if (btnRefresh) {
        btnRefresh.addEventListener('click', refresh);
    }

    return {
        refresh,
        getLastFile: () => lastFilePath,
    };
}
