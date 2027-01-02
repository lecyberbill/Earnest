import { KbView } from './components/kb-view.js';
import { initLspSettings } from './features/lsp-settings.js';
import { registerLspProviders, refreshLspDiagnostics } from './features/monaco-lsp.js';
import { startFileWatcher } from './features/file-watcher.js';
import { updateGovernanceContractsBar } from './features/governance-bar.js';
import { initChatFileLinks } from './features/chat-links.js';
import { createRunStateController } from './features/run-state.js';
import { createAtlasPanel } from './features/atlas-panel.js';
import { createStatsPanel } from './features/stats-panel.js';

function renderMermaidInContainer(container) {
    if (!container || typeof mermaid === 'undefined') return;
    try {
        if (!window.__mermaidInitialized) {
            mermaid.initialize({ startOnLoad: false, theme: 'dark', securityLevel: 'loose' });
            window.__mermaidInitialized = true;
        }
        const blocks = container.querySelectorAll('pre > code.language-mermaid, pre > code.mermaid');
        const nodes = [];
        blocks.forEach((codeEl) => {
            const pre = codeEl.parentElement;
            if (!pre) return;
            const div = document.createElement('div');
            div.className = 'mermaid';
            div.style.cssText = 'background: rgba(15, 23, 42, 0.7); padding: 0.75rem; border-radius: 6px; border: 1px solid var(--border-subtle); overflow-x: auto; margin: 0.4rem 0;';
            div.textContent = codeEl.textContent || '';
            pre.replaceWith(div);
            nodes.push(div);
        });
        if (nodes.length > 0 && typeof mermaid.run === 'function') {
            mermaid.run({ nodes }).catch(() => {});
        }
    } catch (_) {}
}

function renderSafeMarkdown(rawText) {
    const text = String(rawText || '');
    // Garde-fou : éviter de construire un DOM monstrueux sur une réponse géante
    if (text.length > 200000) {
        const cut = text.slice(0, 200000)
            .replace(/&/g, '&amp;')
            .replace(/</g, '&lt;')
            .replace(/>/g, '&gt;');
        return `<pre style="white-space:pre-wrap; word-break:break-word;">${cut}\n… (${text.length - 200000} caractères masqués)</pre>`;
    }
    const escaped = text.replace(/<\/?(?:think|thought)>/gi, (m) => `&lt;${m.slice(1, -1)}&gt;`);
    if (typeof marked !== 'undefined') return marked.parse(escaped);
    return escaped.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

document.addEventListener('DOMContentLoaded', () => {
    // ====================================================
    // 0. SPLITTERS / REDIMENSIONNEMENT & TOGGLES DES PANNEAUX
    // ====================================================
    const resizerLeft = document.getElementById('resizer-left');
    const resizerRight = document.getElementById('resizer-right');
    const mainGrid = document.querySelector('.ide-main-grid');
    const btnToggleSidebar = document.getElementById('btn-toggle-sidebar');
    const btnToggleAgent = document.getElementById('btn-toggle-agent');
    const sidebarPane = document.querySelector('.ide-sidebar-pane');
    const agentPane = document.querySelector('.ide-agent-pane');

    let isSidebarCollapsed = false;
    let isAgentCollapsed = false;
    let savedSidebarWidth = '280px';
    let savedAgentWidth = '420px';

    function toggleSidebar(forceState) {
        if (typeof forceState === 'boolean') {
            isSidebarCollapsed = !forceState;
        } else {
            isSidebarCollapsed = !isSidebarCollapsed;
        }

        if (isSidebarCollapsed) {
            mainGrid.style.setProperty('--sidebar-width', '0px');
            if (sidebarPane) sidebarPane.style.display = 'none';
            if (resizerLeft) resizerLeft.style.display = 'none';
            if (btnToggleSidebar) btnToggleSidebar.style.opacity = '0.6';
        } else {
            mainGrid.style.setProperty('--sidebar-width', savedSidebarWidth);
            if (sidebarPane) sidebarPane.style.display = 'flex';
            if (resizerLeft) resizerLeft.style.display = 'block';
            if (btnToggleSidebar) btnToggleSidebar.style.opacity = '1';
        }
        if (editorInstance) editorInstance.layout();
        if (diffEditorInstance) diffEditorInstance.layout();
    }

    function toggleAgent(forceState) {
        if (typeof forceState === 'boolean') {
            isAgentCollapsed = !forceState;
        } else {
            isAgentCollapsed = !isAgentCollapsed;
        }

        if (isAgentCollapsed) {
            mainGrid.style.setProperty('--agent-width', '0px');
            if (agentPane) agentPane.style.display = 'none';
            if (resizerRight) resizerRight.style.display = 'none';
            if (btnToggleAgent) btnToggleAgent.style.opacity = '0.6';
        } else {
            mainGrid.style.setProperty('--agent-width', savedAgentWidth);
            if (agentPane) agentPane.style.display = 'flex';
            if (resizerRight) resizerRight.style.display = 'block';
            if (btnToggleAgent) btnToggleAgent.style.opacity = '1';
        }
        if (editorInstance) editorInstance.layout();
        if (diffEditorInstance) diffEditorInstance.layout();
    }

    if (btnToggleSidebar) btnToggleSidebar.addEventListener('click', () => toggleSidebar());
    if (btnToggleAgent) btnToggleAgent.addEventListener('click', () => toggleAgent());

    if (resizerLeft && mainGrid) {
        let isDraggingLeft = false;
        resizerLeft.addEventListener('mousedown', (e) => {
            isDraggingLeft = true;
            resizerLeft.classList.add('dragging');
            document.body.style.cursor = 'col-resize';
            document.body.style.userSelect = 'none';
        });

        window.addEventListener('mousemove', (e) => {
            if (!isDraggingLeft) return;
            const newWidth = Math.max(160, Math.min(600, e.clientX - 50));
            savedSidebarWidth = `${newWidth}px`;
            mainGrid.style.setProperty('--sidebar-width', savedSidebarWidth);
            if (editorInstance) editorInstance.layout();
            if (diffEditorInstance) diffEditorInstance.layout();
        });

        window.addEventListener('mouseup', () => {
            if (isDraggingLeft) {
                isDraggingLeft = false;
                resizerLeft.classList.remove('dragging');
                document.body.style.cursor = '';
                document.body.style.userSelect = '';
                if (editorInstance) editorInstance.layout();
            }
        });
    }

    if (resizerRight && mainGrid) {
        let isDraggingRight = false;
        resizerRight.addEventListener('mousedown', (e) => {
            isDraggingRight = true;
            resizerRight.classList.add('dragging');
            document.body.style.cursor = 'col-resize';
            document.body.style.userSelect = 'none';
        });

        window.addEventListener('mousemove', (e) => {
            if (!isDraggingRight) return;
            const newWidth = Math.max(260, Math.min(750, window.innerWidth - e.clientX));
            savedAgentWidth = `${newWidth}px`;
            mainGrid.style.setProperty('--agent-width', savedAgentWidth);
            if (editorInstance) editorInstance.layout();
            if (diffEditorInstance) diffEditorInstance.layout();
        });

        window.addEventListener('mouseup', () => {
            if (isDraggingRight) {
                isDraggingRight = false;
                resizerRight.classList.remove('dragging');
                document.body.style.cursor = '';
                document.body.style.userSelect = '';
                if (editorInstance) editorInstance.layout();
            }
        });
    }

    // État global de Earnest IDE
    const state = {
        currentProjectId: 'earnest',
        currentProjectName: 'Earnest',
        currentRoot: '.',
        projects: [],
        openTabs: [],
        activeTabPath: null,
        isDiffMode: false,
        models: [],
        expandedDirs: new Set(['.']),
        activeSidebarTab: 'explorer', // 'explorer' | 'search' | 'git' | 'diagnostics'
        activeBottomTab: 'term-1',   // 'term-1' | 'term-2' | 'problems'
        allProjectFiles: [],
        diagnosticsList: [],
        gitStatus: { branch: 'master', files: [] }
    };

    let editorInstance = null;
    let diffEditorInstance = null;

    // DOM Elements - Sidebar Activity Bar
    const actBtnExplorer = document.getElementById('act-btn-explorer');
    const actBtnSearch = document.getElementById('act-btn-search');
    const actBtnGit = document.getElementById('act-btn-git');
    const actBtnDiagnostics = document.getElementById('act-btn-diagnostics');
    const actBtnAtlas = document.getElementById('act-btn-atlas');
    const actBtnStats = document.getElementById('act-btn-stats');
    const actBtnKb = document.getElementById('act-btn-kb');
    const actBtnSettings = document.getElementById('act-btn-settings');
    const btnOpenSettings = document.getElementById('btn-open-settings');
    let currentRunAbortController = null;
    let currentStreamReader = null;
    let chatScrollRaf = null;
    let chatAutoScroll = true;
    const chatArchiveCache = [];
    const MAX_LIVE_CHAT_BUBBLES = 20;
    const MAX_CACHED_CHAT_BUBBLES = 200;

    function updateChatCacheBanner() {
        if (!chatStream) return;
        let banner = chatStream.querySelector('#chat-load-older-banner');
        if (chatArchiveCache.length === 0) {
            if (banner) banner.remove();
            return;
        }
        if (!banner) {
            banner = document.createElement('button');
            banner.id = 'chat-load-older-banner';
            banner.type = 'button';
            banner.style.cssText = 'width:100%; padding:5px 10px; margin-bottom:6px; border-radius:4px; border:1px solid rgba(128,131,255,0.35); background:rgba(19,27,46,0.9); color:#c0c1ff; font-size:0.74rem; cursor:pointer; text-align:center;';
            banner.addEventListener('click', () => restoreOlderChatBatch(6));
            chatStream.insertBefore(banner, chatStream.firstChild);
        }
        banner.textContent = `⬆️ Charger les messages précédents (${chatArchiveCache.length} en cache)`;
    }

    function archiveOverflowBubbles() {
        if (!chatStream) return;
        const bubbles = Array.from(chatStream.children).filter(el => el.id !== 'chat-load-older-banner');
        while (bubbles.length > MAX_LIVE_CHAT_BUBBLES) {
            const oldest = bubbles.shift();
            if (!oldest) break;
            chatArchiveCache.push(oldest.outerHTML);
            if (chatArchiveCache.length > MAX_CACHED_CHAT_BUBBLES) {
                chatArchiveCache.shift();
            }
            oldest.remove();
        }
        updateChatCacheBanner();
    }

    let isRestoringCache = false;
    let dbRunHistoryOffset = 0;
    let dbRunHistoryExhausted = false;
    async function restoreOlderChatBatch(count = 6) {
        if (!chatStream || isRestoringCache) return;
        isRestoringCache = true;
        try {
            const prevHeight = chatStream.scrollHeight;
            const prevTop = chatStream.scrollTop;
            if (chatArchiveCache.length > 0) {
                const toRestore = chatArchiveCache.splice(-count);
                const frag = document.createDocumentFragment();
                const tmp = document.createElement('div');
                for (const html of toRestore) {
                    tmp.innerHTML = html;
                    while (tmp.firstElementChild) {
                        frag.appendChild(tmp.firstElementChild);
                    }
                }
                const banner = chatStream.querySelector('#chat-load-older-banner');
                const anchor = banner ? banner.nextSibling : chatStream.firstChild;
                chatStream.insertBefore(frag, anchor);
                updateChatCacheBanner();
                chatStream.scrollTop = prevTop + (chatStream.scrollHeight - prevHeight);
                return;
            }
            if (dbRunHistoryExhausted) return;
            const proj = encodeURIComponent(state.currentRoot || 'earnest_ide_workspace');
            const res = await fetch(`/api/ide/runs/recent?project=${proj}&limit=${count}&offset=${dbRunHistoryOffset}`);
            if (!res.ok) return;
            const data = await res.json();
            const runs = Array.isArray(data.runs) ? data.runs : [];
            if (runs.length === 0) {
                dbRunHistoryExhausted = true;
                return;
            }
            dbRunHistoryOffset += runs.length;
            const frag = document.createDocumentFragment();
            for (const r of runs) {
                if (r.prompt) {
                    const u = document.createElement('div');
                    u.className = 'chat-bubble user';
                    u.style.cssText = 'background:rgba(99,102,241,0.12);border:1px solid rgba(76,215,246,0.35);padding:0.55rem 0.7rem;border-radius:4px;font-size:0.76rem;align-self:flex-end;max-width:90%;opacity:0.88;';
                    u.textContent = r.prompt;
                    frag.appendChild(u);
                }
                if (r.final_answer) {
                    const a = document.createElement('div');
                    a.className = 'chat-bubble assistant markdown-body';
                    a.style.cssText = 'background:rgba(30,41,59,0.42);border:1px solid var(--border-subtle);padding:0.65rem;border-radius:4px;font-size:0.76rem;line-height:1.4;opacity:0.9;';
                    a.innerHTML = renderSafeMarkdown(r.final_answer);
                    frag.appendChild(a);
                }
            }
            const banner = chatStream.querySelector('#chat-load-older-banner');
            const anchor = banner ? banner.nextSibling : chatStream.firstChild;
            chatStream.insertBefore(frag, anchor);
            chatStream.scrollTop = prevTop + (chatStream.scrollHeight - prevHeight);
        } catch (_) {} finally {
            isRestoringCache = false;
        }
    }

    function scheduleChatScroll() {
        if (chatScrollRaf || !chatStream || !chatAutoScroll) return;
        chatScrollRaf = requestAnimationFrame(() => {
            chatScrollRaf = null;
            if (chatAutoScroll && chatStream) {
                chatStream.scrollTop = 1e9;
            }
        });
    }
    function showGovNotice(msg, isError = false) {
        console[isError ? 'error' : 'info']('[GOV]', msg);
        const toast = document.createElement('div');
        toast.textContent = msg;
        toast.style.cssText = `
            position: fixed; bottom: 28px; right: 20px; z-index: 99999;
            padding: 0.65rem 1rem; border-radius: 6px; font-size: 0.8rem;
            max-width: 420px; box-shadow: 0 8px 24px rgba(0,0,0,0.45);
            background: ${isError ? '#3f151b' : '#0f2922'};
            border: 1px solid ${isError ? '#f87171' : '#34d399'};
            color: ${isError ? '#fecaca' : '#d1fae5'};
        `;
        document.body.appendChild(toast);
        setTimeout(() => toast.remove(), 4500);
    }

    function stopCurrentRun() {
        fetch('/api/ide/run/cancel', { method: 'POST' }).catch(() => {});
        if (currentStreamReader) {
            try { currentStreamReader.cancel().catch(() => {}); } catch (e) {}
            currentStreamReader = null;
        }
        if (currentRunAbortController) {
            try { currentRunAbortController.abort(); } catch (e) {}
            currentRunAbortController = null;
        }
        if (typeof currentEventSource !== 'undefined' && currentEventSource) {
            try { currentEventSource.close(); } catch (e) {}
            currentEventSource = null;
        }
        runStateCtrl.setPhase('idle');
    }

    const btnAgentStop = document.getElementById('btn-agent-stop');
    if (btnAgentStop) {
        btnAgentStop.addEventListener('click', stopCurrentRun);
    }
    const chatModelSel = document.getElementById('chat-model-select');
    async function applyActiveModel(val) {
        if (!val) return;
        if (chatModelSel && chatModelSel.value !== val) chatModelSel.value = val;
        if (prefDefaultModel) prefDefaultModel.value = val;
        try {
            await fetch('/api/ide/settings', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ default_model: val })
            });
            const badge = document.getElementById('status-active-model');
            if (badge) badge.textContent = `Model: ${val}`;
            if (typeof refreshEffortDropdown === 'function') refreshEffortDropdown(val);
        } catch (e) {}
    }
    if (chatModelSel) {
        chatModelSel.addEventListener('change', () => applyActiveModel(chatModelSel.value));
    }
    const chatEffortSel = document.getElementById('chat-effort-select');
    async function refreshEffortDropdown(modelId) {
        if (!chatEffortSel) return;
        try {
            const resp = await fetch('/api/ide/models/capabilities', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ model: modelId || (chatModelSel ? chatModelSel.value : '') })
            });
            if (!resp.ok) return;
            const data = await resp.json();
            const vals = Array.isArray(data.values) && data.values.length ? data.values : ['off'];
            const saved = localStorage.getItem('earnest_effort_level');
            chatEffortSel.innerHTML = '';
            for (const v of vals) {
                const o = document.createElement('option');
                o.value = v;
                o.textContent = v.charAt(0).toUpperCase() + v.slice(1);
                chatEffortSel.appendChild(o);
            }
            if (saved && vals.includes(saved)) {
                chatEffortSel.value = saved;
            } else if (data.default && vals.includes(data.default)) {
                chatEffortSel.value = data.default;
            }
            chatEffortSel.disabled = false;
        } catch (e) {}
    }
    window.refreshEffortDropdown = refreshEffortDropdown;
    if (chatEffortSel) {
        const savedEffort = localStorage.getItem('earnest_effort_level');
        if (savedEffort) chatEffortSel.value = savedEffort;
        setTimeout(() => refreshEffortDropdown(chatModelSel ? chatModelSel.value : ''), 1200);
        chatEffortSel.addEventListener('change', () => {
            localStorage.setItem('earnest_effort_level', chatEffortSel.value);
            fetch('/api/ide/kv_state', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ key: 'earnest_effort_level', value: chatEffortSel.value })
            }).catch(() => {});
        });
    }
    const btnCloseSettings = document.getElementById('btn-close-settings');
    if (btnCloseSettings) {
        btnCloseSettings.addEventListener('click', () => {
            const explorerBtn = document.getElementById('act-btn-explorer');
            if (explorerBtn) explorerBtn.click();
        });
    }

    const viewExplorer = document.getElementById('view-explorer');
    const viewSearch = document.getElementById('view-search');
    const viewGit = document.getElementById('view-git');
    const viewDiagnostics = document.getElementById('view-diagnostics');
    const viewAtlas = document.getElementById('view-atlas');
    const viewStats = document.getElementById('view-stats');
    const viewKb = document.getElementById('view-kb');
    const viewSettings = document.getElementById('view-settings');

    let kbViewInstance = null;

    // DOM Elements - Preferences & Models Management
    const prefDefaultModel = document.getElementById('pref-default-model');
    const prefPythonPath = document.getElementById('pref-python-path');
    const prefEditorFontSize = document.getElementById('pref-editor-fontsize');
    const prefEditorTabSize = document.getElementById('pref-editor-tabsize');
    const btnSavePreferences = document.getElementById('btn-save-preferences');
    const prefStatusMsg = document.getElementById('pref-status-msg');

    const modelsCardsList = document.getElementById('models-cards-list');
    const btnToggleAddModel = document.getElementById('btn-toggle-add-model');
    const modelFormPane = document.getElementById('model-form-pane');
    const modelFormId = document.getElementById('model-form-id');
    const modelFormName = document.getElementById('model-form-name');
    const modelFormType = document.getElementById('model-form-type');
    const modelFormUrl = document.getElementById('model-form-url');
    const modelFormModel = document.getElementById('model-form-model');
    const modelFormKey = document.getElementById('model-form-key');
    const btnSaveModelItem = document.getElementById('btn-save-model-item');
    const btnCancelModelItem = document.getElementById('btn-cancel-model-item');

    // DOM Elements - Editor & Monaco
    const monacoEditorContainer = document.getElementById('monaco-editor-container');
    const monacoDiffContainer = document.getElementById('monaco-diff-container');
    const editorTabsContainer = document.getElementById('editor-tabs');
    const btnToggleDiff = document.getElementById('btn-toggle-diff');
    const btnSaveFile = document.getElementById('btn-save-file');
    const inlineAiWidget = document.getElementById('inline-ai-widget');
    const inlineAiInput = document.getElementById('inline-ai-input');
    const btnInlineAiSubmit = document.getElementById('btn-inline-ai-submit');
    const btnInlineAiCancel = document.getElementById('btn-inline-ai-cancel');
    const btnTriggerInlineAi = document.getElementById('btn-trigger-inline-ai');

    // DOM Elements - Bottom Panel & Terminals
    const centerPane = document.getElementById('center-pane');
    const btnToggleBottom = document.getElementById('btn-toggle-bottom');
    const btnCloseBottom = document.getElementById('btn-close-bottom');
    const btnClearTerminal = document.getElementById('btn-clear-terminal');
    const btnTabTerm1 = document.getElementById('btn-tab-term-1');
    const btnTabTerm2 = document.getElementById('btn-tab-term-2');
    const btnTabProblems = document.getElementById('btn-tab-problems');
    const btnTabLogs = document.getElementById('btn-tab-logs');
    const paneTerm1 = document.getElementById('pane-term-1');
    const paneTerm2 = document.getElementById('pane-term-2');
    const paneProblems = document.getElementById('pane-problems');
    const paneLogs = document.getElementById('pane-logs');
    const bottomLogsContent = document.getElementById('bottom-logs-content');
    const xtermContainer1 = document.getElementById('xterm-1');
    const xtermContainer2 = document.getElementById('xterm-2');
    const bottomProblemsContent = document.getElementById('bottom-problems-content');

    // DOM Elements - Palette & Quick Open (Ctrl+P)
    const paletteModal = document.getElementById('palette-modal');
    const paletteInput = document.getElementById('palette-input');
    const paletteList = document.getElementById('palette-list');
    const btnQuickOpenTop = document.getElementById('btn-quick-open-top');

    // DOM Elements - Git & Search Views
    const globalSearchInput = document.getElementById('global-search-input');
    const searchResultsList = document.getElementById('search-results-list');
    const gitBranchBadge = document.getElementById('git-branch-badge');
    const gitCommitMsg = document.getElementById('git-commit-msg');
    const btnGitCommit = document.getElementById('btn-git-commit');
    const gitFilesList = document.getElementById('git-files-list');
    const diagnosticsListEl = document.getElementById('diagnostics-list');
    const btnRefreshDiagnostics = document.getElementById('btn-refresh-diagnostics');

    // DOM Elements - Agent Copilote
    const agentPrompt = document.getElementById('agent-prompt');
    const btnAgentSend = document.getElementById('btn-agent-send');
    const runStateCtrl = createRunStateController({
        btnAgentSend,
        btnAgentStop: document.getElementById('btn-agent-stop'),
        btnEscalateArch: document.getElementById('btn-agent-escalate-arch'),
        showNotice: (msg, isErr) => { if (typeof showGovNotice === 'function') showGovNotice(msg, isErr); },
        onRecoveredFinish: async (govData) => {
            if (typeof loadTree === 'function') loadTree();
            if (typeof refreshGitStatus === 'function') refreshGitStatus();
            if (chatStream) {
                chatStream.innerHTML = '';
                await restoreRecentChatHistory();
            }
            updateGovernanceContractsBar(govData, state.currentRoot);
            if (govData && govData.pending_approval && govData.pending_approval.action && !currentPendingApproval) {
                openGovernanceApproval({ ...govData.pending_approval, type: govData.pending_approval.action });
            }
        },
    });
    const chatStream = document.getElementById('agent-chat-stream');
    if (chatStream) {
        chatStream.addEventListener('scroll', () => {
            const distanceFromBottom = chatStream.scrollHeight - chatStream.scrollTop - chatStream.clientHeight;
            chatAutoScroll = distanceFromBottom < 80;
            if (chatStream.scrollTop <= 20 && !isRestoringCache && (chatArchiveCache.length > 0 || !dbRunHistoryExhausted)) {
                restoreOlderChatBatch(6);
            }
        }, { passive: true });
    }
    const btnClearAgent = document.getElementById('btn-clear-agent');

    // DOM Elements - Status Bar
    const statusCursor = document.getElementById('status-cursor');
    const statusLang = document.getElementById('status-lang');
    const statusGitBranch = document.getElementById('status-git-branch');
    const statusProblemsCount = document.getElementById('status-problems-count');
    const statusActiveModel = document.getElementById('status-active-model');

    // ====================================================
    // 1. INITIALISATION DE MONACO EDITOR
    // ====================================================
    function getMonacoLanguage(filePath) {
        if (!filePath) return 'plaintext';
        const ext = filePath.split('.').pop().toLowerCase();
        const map = {
            'rs': 'rust', 'py': 'python', 'js': 'javascript', 'ts': 'typescript',
            'tsx': 'typescript', 'jsx': 'javascript', 'html': 'html', 'css': 'css',
            'json': 'json', 'sh': 'shell', 'bash': 'shell', 'sql': 'sql',
            'md': 'markdown', 'toml': 'ini', 'yaml': 'yaml', 'yml': 'yaml'
        };
        return map[ext] || 'plaintext';
    }

    function initMonaco(callback) {
        const origin = window.location.origin;
        window.MonacoEnvironment = {
            getWorkerUrl: function (moduleId, label) {
                if (label === 'typescript' || label === 'javascript') {
                    const tsWorker = `
                        self.MonacoEnvironment = { baseUrl: '${origin}/js/vendor/monaco/' };
                        importScripts('${origin}/js/vendor/monaco/vs/language/typescript/tsWorker.js');
                    `;
                    return URL.createObjectURL(new Blob([tsWorker], { type: 'application/javascript' }));
                }
                const proxyWorker = `
                    self.MonacoEnvironment = {
                        baseUrl: '${origin}/js/vendor/monaco/'
                    };
                    importScripts('${origin}/js/vendor/monaco/vs/base/worker/workerMain.js');
                `;
                return URL.createObjectURL(new Blob([proxyWorker], { type: 'application/javascript' }));
            }
        };

        require.config({ paths: { 'vs': '/js/vendor/monaco/vs' } });
        require(['vs/editor/editor.main'], function () {
            // Configuration TypeScript / JavaScript avancée (IntelliSense, JSX, ESNext)
            if (monaco.languages.typescript) {
                monaco.languages.typescript.javascriptDefaults.setDiagnosticsOptions({
                    noSemanticValidation: false,
                    noSyntaxValidation: false
                });
                monaco.languages.typescript.typescriptDefaults.setDiagnosticsOptions({
                    noSemanticValidation: false,
                    noSyntaxValidation: false
                });
                monaco.languages.typescript.typescriptDefaults.setCompilerOptions({
                    target: monaco.languages.typescript.ScriptTarget.ESNext,
                    allowNonTextExtensions: true,
                    moduleResolution: monaco.languages.typescript.ModuleResolutionKind.NodeJs,
                    module: monaco.languages.typescript.ModuleKind.CommonJS,
                    noEmit: true,
                    esModuleInterop: true,
                    jsx: monaco.languages.typescript.JsxEmit.React,
                    allowJs: true,
                    typeRoots: ["node_modules/@types"]
                });
            }

            // Enregistrement des providers LSP pour Python, Rust et langages courants
            registerUniversalLspProviders();

            // Thème Monaco aligné sur le Cockpit d'Ingénierie (Tour de Contrôle)
            monaco.editor.defineTheme('earnest-cockpit', {
                base: 'vs-dark',
                inherit: true,
                rules: [],
                colors: {
                    'editor.background': '#0b1326',
                    'editorGutter.background': '#060e20',
                    'editor.lineHighlightBackground': '#131b2e',
                    'editor.selectionBackground': '#8083ff38',
                    'editorCursor.foreground': '#4cd7f6',
                    'editorLineNumber.foreground': '#464554',
                    'editorLineNumber.activeForeground': '#4cd7f6',
                    'minimap.background': '#060e20'
                }
            });

            // S'assurer que le container a une géométrie calculée avant l'instanciation de Monaco
            requestAnimationFrame(() => {
                editorInstance = monaco.editor.create(monacoEditorContainer, {
                    value: '// Earnest IDE Pro • Monaco Editor Active\n',
                    language: 'rust',
                    theme: 'earnest-cockpit',
                    automaticLayout: true,
                    fontSize: 13,
                    fontFamily: "'JetBrains Mono', Consolas, monospace",
                    minimap: { enabled: true },
                    lineNumbers: 'on',
                    scrollBeyondLastLine: false,
                    tabSize: 4,
                    inlineSuggest: { enabled: true }
                });

                editorInstance.onDidChangeCursorPosition((e) => {
                    statusCursor.textContent = `Ligne ${e.position.lineNumber}, Col ${e.position.column}`;
                });

                editorInstance.onDidChangeModelContent(() => {
                    const tab = getActiveTab();
                    if (tab && !tab._suppressEvents) {
                        tab.content = editorInstance.getValue();
                        tab.isModified = tab.content !== tab.originalContent;
                        renderTabs();
                        if (state.isDiffMode) updateDiffModels();
                    }
                });

                // Action raccourci Ctrl+K dans Monaco
                editorInstance.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyK, () => {
                    showInlineAiWidget();
                });

                diffEditorInstance = monaco.editor.createDiffEditor(monacoDiffContainer, {
                    theme: 'earnest-cockpit',
                    automaticLayout: true,
                    fontSize: 13,
                    fontFamily: "'JetBrains Mono', Consolas, monospace",
                    originalEditable: false
                });

                if (callback) callback();
            });
        });
    }

    function registerUniversalLspProviders() {
        // P2 : Ghost Text / Inline Completion IA (Cursor-like)
        let ghostDebounceTimer = null;
        monaco.languages.registerInlineCompletionsProvider({ pattern: '**' }, {
            provideInlineCompletions: function (model, position, context, token) {
                return new Promise((resolve) => {
                    if (ghostDebounceTimer) clearTimeout(ghostDebounceTimer);
                    ghostDebounceTimer = setTimeout(async () => {
                        if (token.isCancellationRequested) return resolve({ items: [] });
                        try {
                            const lineText = model.getLineContent(position.lineNumber);
                            const prefix = lineText.slice(0, position.column - 1);
                            if (prefix.trim().length < 3) return resolve({ items: [] });

                            const tab = getActiveTab();
                            const startLine = Math.max(1, position.lineNumber - 25);
                            const contextCode = model.getValueInRange({
                                startLineNumber: startLine,
                                startColumn: 1,
                                endLineNumber: position.lineNumber,
                                endColumn: position.column
                            });

                            const res = await fetch('/api/ide/ai/inline_edit', {
                                method: 'POST',
                                headers: { 'Content-Type': 'application/json' },
                                body: JSON.stringify({
                                    prompt: 'Complete the code right after the cursor. Output ONLY the missing code continuation (1-3 lines max), no markdown fences, no explanation.',
                                    file_path: tab ? tab.path : 'snippet.txt',
                                    selected_code: '',
                                    entire_content: contextCode
                                })
                            });
                            if (token.isCancellationRequested) return resolve({ items: [] });
                            const data = await res.json();
                            if (data.status === 'success' && data.replacement) {
                                const clean = data.replacement.replace(/^```[\w]*\n?/, '').replace(/```$/, '');
                                if (clean.trim().length > 0) {
                                    return resolve({
                                        items: [{
                                            insertText: clean,
                                            range: new monaco.Range(position.lineNumber, position.column, position.lineNumber, position.column)
                                        }]
                                    });
                                }
                            }
                        } catch (e) { }
                        resolve({ items: [] });
                    }, 500);
                });
            },
            freeInlineCompletions: function () { }
        });

        registerLspProviders({
            state,
            getActiveTab,
            openFile,
            getEditor: () => editorInstance
        });
    }

    function updateDiffModels() {
        if (!diffEditorInstance || !window.monaco) return;
        const tab = getActiveTab();
        if (!tab) return;
        const lang = getMonacoLanguage(tab.path);
        diffEditorInstance.setModel({
            original: monaco.editor.createModel(tab.originalContent, lang),
            modified: monaco.editor.createModel(tab.content, lang)
        });
    }

    // ====================================================
    // 2. INLINE AI EDIT (CTRL + K - STYLE CURSOR)
    // ====================================================
    function showInlineAiWidget() {
        if (!editorInstance) return;
        const selection = editorInstance.getSelection();
        const selectedText = editorInstance.getModel().getValueInRange(selection);
        if (!selectedText.trim()) {
            alert('Veuillez d\'abord sélectionner un bloc de code pour utiliser Inline AI (Ctrl+K).');
            return;
        }

        // Positionnement au-dessus ou dans la zone sélectionnée
        inlineAiWidget.classList.add('visible');
        inlineAiWidget.style.top = '60px';
        inlineAiWidget.style.left = '320px';
        inlineAiInput.value = '';
        inlineAiInput.focus();
    }

    btnTriggerInlineAi.addEventListener('click', showInlineAiWidget);
    btnInlineAiCancel.addEventListener('click', () => {
        inlineAiWidget.classList.remove('visible');
    });

    btnInlineAiSubmit.addEventListener('click', async () => {
        const prompt = inlineAiInput.value.trim();
        if (!prompt || !editorInstance) return;

        const selection = editorInstance.getSelection();
        const selectedText = editorInstance.getModel().getValueInRange(selection);
        const entireContent = editorInstance.getValue();
        const tab = getActiveTab();

        btnInlineAiSubmit.textContent = 'Génération...';
        btnInlineAiSubmit.disabled = true;

        try {
            const res = await fetch('/api/ide/ai/inline_edit', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({
                    prompt,
                    file_path: tab ? tab.path : 'unknown.rs',
                    selected_code: selectedText,
                    entire_content: entireContent
                })
            });
            const data = await res.json();
            if (data.status === 'success' && data.replacement) {
                // Remplacement chirurgical dans Monaco avec revue Accepter / Rejeter (P3)
                const originalText = selectedText;
                editorInstance.executeEdits('inline-ai', [{
                    range: selection,
                    text: data.replacement,
                    forceMoveMarkers: true
                }]);
                inlineAiWidget.classList.remove('visible');
                showInlineDiffReviewBar(originalText);
            } else {
                alert(`Erreur IA Inline : ${data.error || 'Aucun remplacement généré'}`);
            }
        } catch (err) {
            alert(`Erreur réseau IA : ${err.message}`);
        } finally {
            btnInlineAiSubmit.textContent = 'Générer';
            btnInlineAiSubmit.disabled = false;
        }
    });

    function showInlineDiffReviewBar() {
        let bar = document.getElementById('inline-diff-review-bar');
        if (bar) bar.remove();
        bar = document.createElement('div');
        bar.id = 'inline-diff-review-bar';
        bar.style.cssText = `
            position: absolute; top: 46px; right: 24px; z-index: 950;
            background: #161b22; border: 1px solid var(--accent-cyan);
            border-radius: 6px; padding: 6px 10px; display: flex; align-items: center; gap: 8px;
            box-shadow: 0 6px 20px rgba(0,0,0,0.5); font-size: 0.76rem;
        `;
        bar.innerHTML = `
            <span style="color: var(--accent-cyan); font-weight: 600;">${window.t ? window.t('review.ai_applied') : '⚡ AI modification applied'}</span>
            <button id="btn-review-accept" style="background: rgba(16,185,129,0.2); color: #34d399; border: 1px solid #34d399; border-radius: 4px; padding: 2px 8px; cursor: pointer;">${window.t ? window.t('review.accept') : '✓ Accept'}</button>
            <button id="btn-review-reject" style="background: rgba(244,63,94,0.2); color: #fb7185; border: 1px solid #fb7185; border-radius: 4px; padding: 2px 8px; cursor: pointer;">${window.t ? window.t('review.reject') : '✕ Reject (Ctrl+Z)'}</button>
        `;
        const wrapper = document.getElementById('editor-section-wrapper');
        if (wrapper) wrapper.appendChild(bar);

        bar.querySelector('#btn-review-accept').addEventListener('click', () => bar.remove());
        bar.querySelector('#btn-review-reject').addEventListener('click', () => {
            if (editorInstance) editorInstance.trigger('inline-ai', 'undo', null);
            bar.remove();
        });
    }

    inlineAiInput.addEventListener('keydown', (e) => {
        if (e.key === 'Enter') btnInlineAiSubmit.click();
        if (e.key === 'Escape') inlineAiWidget.classList.remove('visible');
    });

    // ====================================================
    // 3. GESTION DES ONGLETS & FICHIERS
    // ====================================================
    function getActiveTab() {
        return state.openTabs.find(t => t.path === state.activeTabPath) || null;
    }

    function renderTabs() {
        editorTabsContainer.innerHTML = '';
        state.openTabs.forEach(tab => {
            const tabEl = document.createElement('div');
            tabEl.className = `editor-tab ${tab.path === state.activeTabPath ? 'active' : ''} ${tab.isModified ? 'modified' : ''}`;

            const titleSpan = document.createElement('span');
            titleSpan.textContent = tab.name;
            titleSpan.title = tab.path;
            tabEl.appendChild(titleSpan);

            const closeBtn = document.createElement('span');
            closeBtn.className = 'editor-tab-close';
            closeBtn.textContent = '✕';
            closeBtn.title = 'Fermer (Ctrl+W)';
            closeBtn.addEventListener('click', (e) => {
                e.stopPropagation();
                closeTab(tab.path);
            });
            tabEl.appendChild(closeBtn);

            tabEl.addEventListener('click', () => {
                switchTab(tab.path);
            });

            editorTabsContainer.appendChild(tabEl);
        });
    }

    async function openFile(filePath, silent = false) {
        // Normaliser les antislashs pour Windows
        const normalizedPath = filePath.replace(/\\/g, '/');
        let existing = state.openTabs.find(t => t.path === normalizedPath || t.path.replace(/\\/g, '/') === normalizedPath);
        if (!existing) {
            try {
                const res = await fetch(`/api/ide/file?path=${encodeURIComponent(normalizedPath)}`);
                const data = await res.json();
                if (data.error) throw new Error(data.error);

                const fileName = normalizedPath.split('/').pop();
                const lang = getMonacoLanguage(normalizedPath);

                let monacoModel = null;
                if (window.monaco) {
                    monacoModel = monaco.editor.createModel(data.content || '', lang);
                }

                existing = {
                    path: normalizedPath,
                    name: fileName,
                    content: data.content || '',
                    originalContent: data.content || '',
                    isModified: false,
                    lastMtime: data.mtime || 0,
                    monacoModel
                };
                state.openTabs.push(existing);
            } catch (err) {
                console.warn(`Read error: ${err.message}`);
                return;
            }
        }
        switchTab(existing.path);
        saveSessionState();
    }

    function closeCentralOverlays() {
        let restored = false;
        if (centralKbView && centralKbView.style.display === 'block') {
            centralKbView.style.display = 'none';
            if (btnOpenKbTab) btnOpenKbTab.style.background = 'rgba(244, 63, 94, 0.1)';
            restored = true;
        }
        if (centralGovView && centralGovView.style.display === 'block') {
            centralGovView.style.display = 'none';
            restored = true;
        }
        if (restored && monacoEditorContainer) {
            monacoEditorContainer.style.display = 'block';
            if (editorInstance) editorInstance.layout();
        }
    }

    function switchTab(filePath) {
        closeCentralOverlays();

        state.activeTabPath = filePath;
        const tab = getActiveTab();
        if (tab && editorInstance && window.monaco) {
            if (!tab.monacoModel) {
                const lang = getMonacoLanguage(tab.path);
                tab.monacoModel = monaco.editor.createModel(tab.content, lang);
            }
            editorInstance.setModel(tab.monacoModel);
            editorInstance.layout();
            statusLang.textContent = getMonacoLanguage(tab.path).toUpperCase();
            if (state.isDiffMode) updateDiffModels();
            checkLspForLanguage(getMonacoLanguage(tab.path));
            setTimeout(() => refreshLspDiagnostics(editorInstance, tab, state.currentRoot), 600);
        }
        renderTabs();
    }

    function closeTab(filePath) {
        const idx = state.openTabs.findIndex(t => t.path === filePath);
        if (idx === -1) return;
        const tab = state.openTabs[idx];
        if (tab.isModified) {
            if (!confirm(`Fermer "${tab.name}" sans sauvegarder ?`)) return;
        }
        if (tab.monacoModel) tab.monacoModel.dispose();
        state.openTabs.splice(idx, 1);
        if (state.activeTabPath === filePath) {
            if (state.openTabs.length > 0) {
                switchTab(state.openTabs[Math.max(0, idx - 1)].path);
            } else {
                state.activeTabPath = null;
                if (editorInstance) editorInstance.setValue('');
                renderTabs();
            }
        } else {
            renderTabs();
        }
        saveSessionState();
    }

    async function saveCurrentFile() {
        const tab = getActiveTab();
        if (!tab || !editorInstance) return;

        btnSaveFile.disabled = true;
        btnSaveFile.textContent = 'Sauvegarde...';

        const resetBtn = () => {
            btnSaveFile.innerHTML = `<svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M19 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11l5 5v11a2 2 0 0 1-2 2z"></path><polyline points="17 21 17 13 7 13 7 21"></polyline></svg> Sauvegarder (Ctrl+S)`;
            btnSaveFile.disabled = false;
        };

        const val = editorInstance.getValue();
        try {
            const res = await fetch('/api/ide/save_file', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ path: tab.path, content: val })
            });
            const data = await res.json();
            if (data.status === 'success') {
                tab.originalContent = val;
                tab.content = val;
                tab.isModified = false;
                if (data.mtime) tab.lastMtime = data.mtime;
                renderTabs();
                if (state.isDiffMode) updateDiffModels();
                refreshGitStatus();
                refreshDiagnostics();
                runIdeHooks('on_after_save', tab.path);

                btnSaveFile.textContent = 'Sauvegardé ✓';
                setTimeout(resetBtn, 1000);
            } else {
                alert(`Erreur sauvegarde: ${data.error || 'Erreur inconnue'}`);
                resetBtn();
            }
        } catch (e) {
            alert(`Erreur réseau: ${e.message}`);
            resetBtn();
        }
    }

    btnSaveFile.addEventListener('click', saveCurrentFile);

    async function runIdeHooks(eventName, filePath) {
        try {
            const res = await fetch('/api/ide/file?path=.ide/hooks.json');
            if (!res.ok) return;
            const data = await res.json();
            if (!data.content) return;
            const hooksConfig = JSON.parse(data.content);
            const hooks = hooksConfig[eventName];
            if (!Array.isArray(hooks)) return;

            for (const hook of hooks) {
                if (hook.pattern && !new RegExp(hook.pattern).test(filePath)) continue;
                if (!hook.command) continue;
                const cmd = hook.command.replace(/\{file\}/g, filePath);
                if (terminalOutput1) {
                    const info = document.createElement('div');
                    info.style.color = 'var(--accent-amber)';
                    info.textContent = `[Hook ${eventName}] > ${cmd}`;
                    terminalOutput1.appendChild(info);
                }
                const execRes = await fetch('/api/ide/terminal', {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify({ command: cmd })
                });
                const execData = await execRes.json();
                if (terminalOutput1 && (execData.stdout || execData.stderr)) {
                    const out = document.createElement('pre');
                    out.style.cssText = 'margin:2px 0; white-space:pre-wrap; font-size:0.72rem; color:var(--text-secondary);';
                    out.textContent = (execData.stdout || '') + (execData.stderr || '');
                    terminalOutput1.appendChild(out);
                    terminalOutput1.scrollTop = terminalOutput1.scrollHeight;
                }
            }
        } catch (_) { }
    }

    btnToggleDiff.addEventListener('click', () => {
        state.isDiffMode = !state.isDiffMode;
        if (state.isDiffMode) {
            btnToggleDiff.style.color = 'var(--accent-cyan)';
            monacoEditorContainer.style.display = 'none';
            monacoDiffContainer.style.display = 'block';
            updateDiffModels();
            if (diffEditorInstance) diffEditorInstance.layout();
        } else {
            btnToggleDiff.style.color = 'var(--text-muted)';
            monacoEditorContainer.style.display = 'block';
            monacoDiffContainer.style.display = 'none';
            if (editorInstance) editorInstance.layout();
        }
    });

    // ====================================================
    // 4. ACTIVITY BAR & COMMUTATION DES VUES LATÉRALES
    // ====================================================
    const atlasPanel = createAtlasPanel({
        getRoot: () => state.currentRoot || '.',
        getActiveTab: () => state.openTabs.find(t => t.path === state.activeTabPath) || null,
        openAt: async (filePath, line, col) => {
            await openFile(filePath, false, line);
            if (editorInstance && line) {
                editorInstance.revealLineInCenter(line);
                editorInstance.setPosition({ lineNumber: line, column: col || 1 });
                editorInstance.focus();
            }
        },
    });

    const statsPanel = createStatsPanel({
        summaryEl: document.getElementById('stats-summary-box'),
        listEl: document.getElementById('stats-projects-list'),
        btnRefresh: document.getElementById('btn-refresh-stats'),
        btnExpand: document.getElementById('btn-expand-stats'),
        excludeDefaultChk: document.getElementById('stats-exclude-default'),
        modalEl: document.getElementById('stats-full-modal'),
        modalBodyEl: document.getElementById('stats-modal-body'),
        btnCloseModal: document.getElementById('btn-close-stats-modal'),
    });

    function switchSidebarView(viewName) {
        state.activeSidebarTab = viewName;
        [actBtnExplorer, actBtnSearch, actBtnGit, actBtnDiagnostics, actBtnAtlas, actBtnStats, actBtnKb, actBtnSettings].forEach(btn => btn && btn.classList.remove('active'));
        [viewExplorer, viewSearch, viewGit, viewDiagnostics, viewAtlas, viewStats, viewKb, viewSettings].forEach(v => v && v.classList.remove('active'));

        if (viewName === 'explorer') {
            closeCentralOverlays();
            actBtnExplorer.classList.add('active');
            viewExplorer.classList.add('active');
        } else if (viewName === 'search') {
            actBtnSearch.classList.add('active');
            viewSearch.classList.add('active');
            globalSearchInput.focus();
        } else if (viewName === 'git') {
            actBtnGit.classList.add('active');
            viewGit.classList.add('active');
            refreshGitStatus();
        } else if (viewName === 'diagnostics') {
            actBtnDiagnostics.classList.add('active');
            viewDiagnostics.classList.add('active');
            refreshDiagnostics();
        } else if (viewName === 'atlas') {
            if (actBtnAtlas) actBtnAtlas.classList.add('active');
            if (viewAtlas) viewAtlas.classList.add('active');
            atlasPanel.refresh();
        } else if (viewName === 'stats') {
            if (actBtnStats) actBtnStats.classList.add('active');
            if (viewStats) viewStats.classList.add('active');
            statsPanel.refresh();
        } else if (viewName === 'kb') {
            if (actBtnKb) actBtnKb.classList.add('active');
            if (viewKb) {
                viewKb.classList.add('active');
                if (!kbViewInstance) {
                    kbViewInstance = new KbView('view-kb');
                } else {
                    kbViewInstance.loadEntries();
                }
            }
        } else if (viewName === 'settings') {
            if (actBtnSettings) actBtnSettings.classList.add('active');
            if (viewSettings) viewSettings.classList.add('active');
            loadLspCatalog();
            loadPreferences();
        }
    }

    actBtnExplorer.addEventListener('click', () => switchSidebarView('explorer'));
    actBtnSearch.addEventListener('click', () => switchSidebarView('search'));
    actBtnGit.addEventListener('click', () => switchSidebarView('git'));
    actBtnDiagnostics.addEventListener('click', () => switchSidebarView('diagnostics'));
    if (actBtnAtlas) actBtnAtlas.addEventListener('click', () => switchSidebarView('atlas'));
    if (actBtnStats) actBtnStats.addEventListener('click', () => switchSidebarView('stats'));

    if (sessionStorage.getItem('earnest_ask_mode_after_reset') === '1') {
        sessionStorage.removeItem('earnest_ask_mode_after_reset');
        const overlay = document.createElement('div');
        overlay.style.cssText = 'position:fixed;inset:0;background:rgba(2,6,23,0.78);z-index:9999;display:flex;align-items:center;justify-content:center;';
        overlay.innerHTML = `
            <div style="background:#0f172a;border:1px solid var(--border-subtle);border-radius:8px;padding:1.25rem;max-width:400px;width:90%;box-shadow:0 12px 32px rgba(0,0,0,0.6);">
                <div style="font-weight:700;font-size:0.95rem;color:#e2e8f0;margin-bottom:0.5rem;">🆕 Nouvelle Feature — Dossier .ide supprimé</div>
                <div style="font-size:0.8rem;color:#94a3b8;margin-bottom:1rem;">Dans quel mode voulez-vous poursuivre ?</div>
                <div style="display:flex;flex-direction:column;gap:0.5rem;">
                    <button data-pick-mode="architecture" style="padding:0.55rem 0.8rem;border-radius:6px;border:1px solid #38bdf8;background:rgba(56,189,248,0.14);color:#e0f2fe;cursor:pointer;text-align:left;font-weight:600;">🏛️ Mode 3 : Archi (Spec-First)</button>
                    <button data-pick-mode="constrained" style="padding:0.55rem 0.8rem;border-radius:6px;border:1px solid var(--border-subtle);background:rgba(255,255,255,0.04);color:#e2e8f0;cursor:pointer;text-align:left;">🔒 Mode 2 : Contraint (Invariants)</button>
                    <button data-pick-mode="normal" style="padding:0.55rem 0.8rem;border-radius:6px;border:1px solid var(--border-subtle);background:rgba(255,255,255,0.04);color:#e2e8f0;cursor:pointer;text-align:left;">⚡ Mode 1 : Libre</button>
                </div>
            </div>
        `;
        document.body.appendChild(overlay);
        overlay.querySelectorAll('[data-pick-mode]').forEach((b) => {
            b.addEventListener('click', async () => {
                const m = b.getAttribute('data-pick-mode');
                try {
                    await fetch('/api/ide/governance/set_mode', {
                        method: 'POST',
                        headers: { 'Content-Type': 'application/json' },
                        body: JSON.stringify({ root: (state && state.currentRoot) || '.', mode: m }),
                    });
                    if (typeof refreshGovernanceStatus === 'function') await refreshGovernanceStatus();
                } catch (_) {}
                overlay.remove();
            });
        });
    }

    const btnNewFeature = document.getElementById('btn-new-feature');
    if (btnNewFeature) {
        btnNewFeature.addEventListener('click', async () => {
            btnNewFeature.disabled = true;
            try {
                const wsParam = (state && state.currentRoot) ? `?workspace=${encodeURIComponent(state.currentRoot)}` : '';
                await fetch(`/api/ide/feature/reset${wsParam}`);
                if (state && state.copilotHistoryByRoot) {
                    const rootKey = state.currentRoot || 'default';
                    state.copilotHistoryByRoot[rootKey] = [];
                }
                const chatStream = document.getElementById('chat-stream');
                if (chatStream) chatStream.innerHTML = '';
                sessionStorage.setItem('earnest_ask_mode_after_reset', '1');
                sessionStorage.setItem('earnest_skip_history_once', '1');
                window.location.reload();
            } catch (e) {
                if (typeof showGovNotice === 'function') {
                    showGovNotice(`Erreur reset feature: ${e?.message || e}`, true);
                }
                btnNewFeature.disabled = false;
            }
        });
    }

    const btnDoctor = document.getElementById('btn-doctor-run');
    if (btnDoctor) {
        btnDoctor.addEventListener('click', async () => {
            const prev = btnDoctor.textContent;
            btnDoctor.disabled = true;
            btnDoctor.textContent = '⏳ Doctor...';
            try {
                const wsParam = (state && state.currentRoot) ? `?workspace=${encodeURIComponent(state.currentRoot)}` : '';
                const res = await fetch(`/api/ide/doctor${wsParam}`);
                const d = await res.json();
                const rep = d.report || {};
                const checks = Array.isArray(rep.checks) ? rep.checks : [];
                const summary = checks.length > 0
                    ? checks.map((c) => `${c.status === 'pass' ? '✅' : (c.status === 'skipped' ? '⏭️' : '❌')} ${c.name}: ${c.summary || c.status}`).join('\n')
                    : (d.error || JSON.stringify(d, null, 2));
                if (typeof showGovNotice === 'function') {
                    const title = d.status === 'ok' ? '🩺 Doctor : Tout est vert !' : '🩺 Doctor : Points à vérifier';
                    showGovNotice(`${title}\n${summary}`, d.status !== 'ok');
                } else {
                    alert(summary);
                }
            } catch (e) {
                if (typeof showGovNotice === 'function') {
                    showGovNotice('🩺 Doctor : Erreur', e?.message || String(e), 'warn');
                }
            } finally {
                btnDoctor.disabled = false;
                btnDoctor.textContent = prev;
            }
        });
    }

    setTimeout(async () => {
        try {
            const res = await fetch('/api/ide/update/check');
            if (!res.ok) return;
            const u = await res.json();
            const btnUpd = document.getElementById('btn-update-available');
            if (btnUpd && u.update_available && u.download_url) {
                btnUpd.textContent = `⬆️ v${u.latest_version}`;
                btnUpd.title = `Mise à jour v${u.latest_version} disponible (actuelle: v${u.current_version}). Cliquer pour installer.`;
                btnUpd.style.display = 'inline-block';
                btnUpd.addEventListener('click', async () => {
                    if (!confirm(`Installer la mise à jour v${u.latest_version} ? L'IDE va redémarrer.`)) return;
                    btnUpd.disabled = true;
                    btnUpd.textContent = '⏳ Téléchargement…';
                    try {
                        const r = await fetch('/api/ide/update/apply', {
                            method: 'POST',
                            headers: { 'Content-Type': 'application/json' },
                            body: JSON.stringify({ download_url: u.download_url }),
                        });
                        const d = await r.json();
                        if (!r.ok || d.error) throw new Error(d.error || `HTTP ${r.status}`);
                        btnUpd.textContent = '🚀 Installation…';
                    } catch (e) {
                        alert(`Erreur mise à jour : ${e.message}`);
                        btnUpd.disabled = false;
                        btnUpd.textContent = `⬆️ v${u.latest_version}`;
                    }
                });
            }
        } catch (_) {}
    }, 3000);
    const btnOpenKbTab = document.getElementById('btn-open-kb-tab');
    const centralKbView = document.getElementById('central-kb-view');
    const centralGovView = document.getElementById('central-gov-view');
    const btnCentralRunInvariants = document.getElementById('btn-central-run-invariants');
    const centralGovLockStatus = document.getElementById('central-gov-lock-status');
    const centralGovModeDisplay = document.getElementById('central-gov-mode-display');
    const centralGovContractsCount = document.getElementById('central-gov-contracts-count');
    const centralGovInvariantsList = document.getElementById('central-gov-invariants-list');
    let centralKbInstance = null;

    async function openCentralGovernanceView() {
        if (!centralGovView) return;
        if (centralKbView) centralKbView.style.display = 'none';
        if (monacoEditorContainer) monacoEditorContainer.style.display = 'none';
        if (monacoDiffContainer) monacoDiffContainer.style.display = 'none';
        centralGovView.style.display = 'block';

        // Charger et afficher les invariants
        refreshCentralGovernance();
    }

    async function refreshCentralGovernance() {
        if (!centralGovInvariantsList) return;
        centralGovInvariantsList.innerHTML = '<div style="color:var(--text-muted); padding:0.5rem;">Chargement des données de gouvernance...</div>';

        try {
            const res = await fetch(`/api/ide/governance/status?root=${encodeURIComponent(state.currentRoot || '.')}`);
            const data = await res.json();

            if (centralGovLockStatus) {
                const isLocked = data.integrity && data.integrity.status === 'locked';
                centralGovLockStatus.textContent = isLocked ? 'VERROUILLÉ ✓' : 'NON VERROUILLÉ';
                centralGovLockStatus.style.color = isLocked ? 'var(--accent-emerald)' : 'var(--accent-amber)';
            }
            if (centralGovModeDisplay) {
                centralGovModeDisplay.textContent = `Mode ${data.mode || 'normal'}`;
            }
            if (centralGovContractsCount) {
                const count = (data.contracts && data.contracts.count) ? data.contracts.count : 10;
                centralGovContractsCount.textContent = `${count} Invariants`;
            }

            // Récupérer la liste des invariants détaillés
            const invRes = await fetch(`/api/ide/invariants?root=${encodeURIComponent(state.currentRoot || '.')}`);
            const invData = await invRes.json();
            const contracts = (invData && (invData.invariants || invData.contracts)) ? (invData.invariants || invData.contracts) : [];

            if (contracts.length === 0) {
                centralGovInvariantsList.innerHTML = '<div style="color:var(--text-muted); padding:0.5rem;">Aucun contrat défini dans .ide/invariants.json</div>';
                return;
            }

            centralGovInvariantsList.innerHTML = '';
            contracts.forEach(c => {
                const item = document.createElement('div');
                item.style.cssText = 'background: rgba(30, 41, 59, 0.4); border: 1px solid var(--border-subtle); border-radius: 6px; padding: 0.75rem 1rem; display: flex; justify-content: space-between; align-items: center;';
                item.innerHTML = `
                    <div style="display:flex; flex-direction:column; gap:0.25rem;">
                        <div style="display:flex; align-items:center; gap:0.5rem;">
                            <span style="color:var(--accent-cyan); font-weight:700;">[${escapeHtml(c.id)}]</span>
                            <span style="color:#fff; font-weight:600;">${escapeHtml(c.title || c.statement || c.description || '')}</span>
                        </div>
                        <div style="color:var(--text-muted); font-size:0.72rem;">${escapeHtml(c.statement || c.description || '')}</div>
                    </div>
                    <div style="display:flex; align-items:center; gap:0.5rem;">
                        <span style="color:var(--accent-emerald); font-size:0.72rem; border:1px solid rgba(16,185,129,0.3); background:rgba(16,185,129,0.1); padding:2px 8px; border-radius:4px;">Actif (Exit 0)</span>
                    </div>
                `;
                centralGovInvariantsList.appendChild(item);
            });
        } catch (e) {
            centralGovInvariantsList.innerHTML = `<div style="color:var(--accent-rose); padding:0.5rem;">Erreur chargement gouvernance : ${e.message}</div>`;
        }
    }

    if (btnCentralRunInvariants) {
        btnCentralRunInvariants.addEventListener('click', async () => {
            btnCentralRunInvariants.disabled = true;
            btnCentralRunInvariants.textContent = 'Validation en cours...';
            try {
                const res = await fetch('/api/ide/governance/check_invariants', {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify({ root: state.currentRoot || '.' })
                });
                const data = await res.json();
                alert(`Résultat Invariants :\nSuccès : ${data.success ? '100% PASS' : 'ÉCHEC'}\n${data.output || ''}`);
                refreshCentralGovernance();
            } catch (err) {
                alert(`Erreur : ${err.message}`);
            } finally {
                btnCentralRunInvariants.disabled = false;
                btnCentralRunInvariants.textContent = window.t ? window.t('gov.revalidate_btn') : '⚡ Revalidate Invariants';
            }
        });
    }

    if (btnOpenKbTab) {
        btnOpenKbTab.addEventListener('click', () => {
            const isKbActive = centralKbView && centralKbView.style.display === 'block';
            if (isKbActive) {
                // Fermer la KB et restaurer Monaco
                closeCentralOverlays();
            } else {
                // Afficher la KB en plein panneau central
                monacoEditorContainer.style.display = 'none';
                if (monacoDiffContainer) monacoDiffContainer.style.display = 'none';
                if (centralGovView) centralGovView.style.display = 'none';
                centralKbView.style.display = 'block';
                btnOpenKbTab.style.background = 'rgba(244, 63, 94, 0.35)';
                if (!centralKbInstance) {
                    centralKbInstance = new KbView('central-kb-view');
                } else {
                    centralKbInstance.loadEntries();
                }
            }
        });
    }

    if (actBtnKb) {
        actBtnKb.addEventListener('click', () => {
            if (btnOpenKbTab) btnOpenKbTab.click();
        });
    }
    if (actBtnSettings) actBtnSettings.addEventListener('click', () => switchSidebarView('settings'));
    if (btnOpenSettings) btnOpenSettings.addEventListener('click', () => switchSidebarView('settings'));

    async function loadPreferences() {
        try {
            // 1. Charger la liste complète des fournisseurs de modèles
            const modelsRes = await fetch('/api/ide/models');
            state.models = await modelsRes.json();
            renderModelsList();

            // 2. Charger les paramètres généraux
            const res = await fetch('/api/ide/settings');
            const data = await res.json();
            if (data.default_model) {
                prefDefaultModel.value = data.default_model;
            }
            const cms = document.getElementById('chat-model-select');
            if (cms && cms.options.length === 0) {
                try {
                    const mRes = await fetch('/api/ide/models');
                    if (mRes.ok) {
                        const mList = await mRes.json();
                        state.models = Array.isArray(mList) ? mList : (mList.models || mList.providers || mList.data || []);
                        renderModelsList();
                    }
                } catch (e) {}
            }
            if (cms && prefDefaultModel) {
                if (cms.options.length === 0 && prefDefaultModel.options.length > 0) {
                    cms.innerHTML = prefDefaultModel.innerHTML;
                }
                if (data.default_model) cms.value = data.default_model;
            }
            if (data.python_interpreter) prefPythonPath.value = data.python_interpreter;
            if (data.editor_font_size) {
                prefEditorFontSize.value = data.editor_font_size;
                if (editorInstance) editorInstance.updateOptions({ fontSize: parseInt(data.editor_font_size) });
            }
            if (data.editor_tab_size) {
                prefEditorTabSize.value = data.editor_tab_size;
                if (editorInstance) editorInstance.updateOptions({ tabSize: parseInt(data.editor_tab_size) });
            }
            const prefLspEnabled = document.getElementById('pref-lsp-enabled');
            const prefLspAutoPrompt = document.getElementById('pref-lsp-auto-prompt');
            if (prefLspEnabled) prefLspEnabled.checked = data.lsp_enabled !== 'false';
            if (prefLspAutoPrompt) prefLspAutoPrompt.checked = data.lsp_auto_prompt !== 'false';
            loadLspCatalog();
        } catch (e) { }
    }

    function renderModelsList() {
        if (!modelsCardsList) return;
        modelsCardsList.innerHTML = '';
        prefDefaultModel.innerHTML = '';
        const chatModelSelect = document.getElementById('chat-model-select');
        if (chatModelSelect) chatModelSelect.innerHTML = '';

        if (!state.models || state.models.length === 0) {
            modelsCardsList.innerHTML = '<div style="color:var(--text-muted); font-size:0.72rem; text-align:center; padding:0.5rem;">Aucun modèle configuré</div>';
            return;
        }

        state.models.forEach(m => {
            // Remplir le select du modèle par défaut
            const opt = document.createElement('option');
            opt.value = m.id;
            opt.textContent = `${m.name} (${m.model || m.provider_type})`;
            prefDefaultModel.appendChild(opt);
            if (chatModelSelect) {
                const cOpt = opt.cloneNode(true);
                if (!m.is_enabled) {
                    cOpt.disabled = true;
                    cOpt.textContent += ' (désactivé)';
                }
                chatModelSelect.appendChild(cOpt);
            }

            // Carte du modèle style Multi-Model Hub (Cockpit)
            const card = document.createElement('div');
            const isOnline = !!m.is_online;
            const statusColor = !m.is_enabled ? 'var(--text-muted)' : (isOnline ? 'var(--accent-emerald)' : 'var(--accent-amber)');
            const statusLabel = !m.is_enabled ? '○ Disconnected' : (isOnline ? '● Active / Online' : '● Enabled');
            const protoBadgeBg = m.provider_type === 'ollama' ? 'rgba(245, 158, 11, 0.16)' : 'rgba(56, 189, 248, 0.16)';
            const protoBadgeColor = m.provider_type === 'ollama' ? 'var(--accent-amber)' : 'var(--accent-cyan)';
            card.style.cssText = `
                background: ${m.is_enabled ? 'rgba(20, 29, 48, 0.88)' : 'rgba(15, 23, 42, 0.5)'};
                border: 1px solid ${m.is_enabled ? 'rgba(56, 189, 248, 0.35)' : 'rgba(255,255,255,0.08)'};
                border-radius: 8px;
                padding: 0.75rem 0.85rem;
                display: flex;
                flex-direction: column;
                gap: 0.45rem;
                font-size: 0.74rem;
            `;

            const keyBadge = m.has_key
                ? '<span style="color:var(--accent-emerald); font-size:0.68rem;">🔑 Clé active</span>'
                : '<span style="color:var(--text-muted); font-size:0.68rem;">Local / sans clé</span>';

            card.innerHTML = `
                <div style="display:flex; justify-content:space-between; align-items:center; gap:0.5rem;">
                    <span style="font-weight:700; font-size:0.86rem; color:${m.is_enabled ? 'var(--text-primary)' : 'var(--text-muted)'}; overflow:hidden; text-overflow:ellipsis; white-space:nowrap;">${escapeHtml(m.name)}</span>
                    <span style="text-transform:uppercase; font-size:0.65rem; font-weight:700; padding:2px 7px; border-radius:4px; background:${protoBadgeBg}; color:${protoBadgeColor}; flex-shrink:0;">${escapeHtml(m.provider_type)}</span>
                </div>
                <div style="color:var(--text-secondary); font-size:0.71rem; display:flex; flex-direction:column; gap:2px;">
                    <div>Model: <span style="color:var(--accent-amber); font-weight:600;">${escapeHtml(m.model || 'default')}</span></div>
                    <div style="color:var(--text-muted); word-break:break-all;">${escapeHtml(m.base_url)}</div>
                </div>
                <div style="display:flex; justify-content:space-between; align-items:center; padding-top:2px;">
                    <span style="font-size:0.7rem; font-weight:600; color:${statusColor};">${statusLabel}</span>
                    ${keyBadge}
                </div>
                <div class="model-test-status" style="display:none; font-size:0.68rem; padding:3px 6px; border-radius:4px; background:rgba(15,23,42,0.75); word-break:break-word;"></div>
                <div style="display:flex; gap:6px; align-items:center; flex-wrap:wrap; margin-top:2px; padding-top:0.45rem; border-top:1px solid rgba(255,255,255,0.06);">
                    <button class="icon-btn btn-test-m" title="Tester la connexion (ping HTTP)" style="padding:3px 8px; font-size:0.7rem; border:1px solid rgba(56,189,248,0.45); border-radius:4px; color:var(--accent-cyan);">Tester</button>
                    <button class="icon-btn btn-probe-m" title="Sonder le dialecte d'appel d'outils" style="padding:3px 8px; font-size:0.7rem; border:1px solid rgba(148,163,184,0.3); border-radius:4px; color:var(--text-secondary);">Sonder</button>
                    <button class="icon-btn btn-edit-m" title="Modifier" style="padding:3px 8px; font-size:0.7rem; border:1px solid rgba(129,140,248,0.45); border-radius:4px; color:#a5b4fc;">Edit</button>
                    <button class="icon-btn btn-toggle-m" title="${m.is_enabled ? 'Désactiver' : 'Activer'}" style="padding:3px 8px; font-size:0.7rem; border:1px solid ${m.is_enabled ? 'rgba(244,63,94,0.45)' : 'rgba(16,185,129,0.45)'}; border-radius:4px; color:${m.is_enabled ? 'var(--accent-rose)' : 'var(--accent-emerald)'}; margin-left:auto;">
                        ${m.is_enabled ? 'Disconnect' : 'Connect'}
                    </button>
                    <button class="icon-btn btn-del-m" title="Supprimer" style="padding:3px 6px; font-size:0.72rem; color:var(--text-muted);">🗑</button>
                </div>
            `;

            // Tester la connexion réelle (/api/ide/model_providers/test)
            const btnTest = card.querySelector('.btn-test-m');
            const testStatus = card.querySelector('.model-test-status');
            if (btnTest && testStatus) {
                btnTest.addEventListener('click', async () => {
                    btnTest.disabled = true;
                    btnTest.textContent = '…';
                    testStatus.style.display = 'block';
                    testStatus.style.color = 'var(--text-secondary)';
                    testStatus.textContent = 'Ping en cours...';
                    try {
                        const res = await fetch('/api/ide/model_providers/test', {
                            method: 'POST',
                            headers: { 'Content-Type': 'application/json' },
                            body: JSON.stringify({ id: m.id })
                        });
                        const data = await res.json();
                        if (data.status === 'ok') {
                            testStatus.style.color = 'var(--accent-emerald)';
                            testStatus.textContent = `✓ OK · ${data.latency_ms} ms (${data.url})`;
                        } else {
                            testStatus.style.color = 'var(--accent-rose)';
                            testStatus.textContent = `✕ ${data.error || 'erreur inconnue'}`;
                        }
                    } catch (e) {
                        testStatus.style.color = 'var(--accent-rose)';
                        testStatus.textContent = `✕ Erreur réseau : ${e.message}`;
                    } finally {
                        btnTest.disabled = false;
                        btnTest.textContent = 'Tester';
                    }
                });
            }

            // Toggle actif/inactif
            card.querySelector('.btn-toggle-m').addEventListener('click', async () => {
                await fetch('/api/ide/model_providers/toggle', {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify({ id: m.id })
                });
                loadPreferences();
            });

            // Sonder dialecte
            const btnProbe = card.querySelector('.btn-probe-m');
            if (btnProbe) {
                btnProbe.addEventListener('click', async () => {
                    btnProbe.disabled = true;
                    btnProbe.textContent = '…';
                    try {
                        const res = await fetch('/api/ide/models/probe_dialect', {
                            method: 'POST',
                            headers: { 'Content-Type': 'application/json' },
                            body: JSON.stringify({ model: m.id })
                        });
                        const data = await res.json();
                        if (data.status === 'ok') {
                            const p = data.dialect_profile || {};
                            const aliases = Object.keys(p.aliases || {}).length ? JSON.stringify(p.aliases) : 'aucun alias';
                            alert(`Dialecte sondé pour ${m.name} :\n• Style : ${p.patch_style || 'standard'}\n• Outil testé : ${p.observed_tool || 'N/A'}\n• Alias détectés : ${aliases}`);
                        } else {
                            alert(`Erreur sonde dialecte : ${data.error || 'inconnue'}`);
                        }
                    } catch (e) {
                        alert(`Erreur réseau sonde dialecte : ${e.message}`);
                    } finally {
                        btnProbe.disabled = false;
                        btnProbe.textContent = 'Sonder';
                    }
                });
            }

            // Édition
            card.querySelector('.btn-edit-m').addEventListener('click', () => {
                modelFormId.value = m.id;
                modelFormName.value = m.name;
                modelFormType.value = m.provider_type || 'openai';
                modelFormUrl.value = m.base_url;
                modelFormModel.value = m.model;
                modelFormKey.value = '';
                modelFormKey.placeholder = m.has_key ? '(Inchangée - déjà enregistrée)' : 'Optionnel';
                modelFormPane.style.display = 'flex';
            });

            // Suppression
            card.querySelector('.btn-del-m').addEventListener('click', async () => {
                if (!confirm(`Supprimer le modèle "${m.name}" ?`)) return;
                await fetch('/api/ide/model_providers/delete', {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify({ id: m.id })
                });
                loadPreferences();
            });

            modelsCardsList.appendChild(card);
        });
    }

    // Gestion du formulaire d'ajout / édition de modèle
    if (btnToggleAddModel) {
        btnToggleAddModel.addEventListener('click', () => {
            modelFormId.value = '';
            modelFormName.value = '';
            modelFormType.value = 'openai';
            modelFormUrl.value = 'http://127.0.0.1:1234';
            modelFormModel.value = 'default';
            modelFormKey.value = '';
            modelFormKey.placeholder = 'Optionnel (laisser vide si local)';
            modelFormPane.style.display = modelFormPane.style.display === 'flex' ? 'none' : 'flex';
        });
    }

    if (btnCancelModelItem) {
        btnCancelModelItem.addEventListener('click', () => {
            modelFormPane.style.display = 'none';
        });
    }

    if (btnSaveModelItem) {
        btnSaveModelItem.addEventListener('click', async () => {
            const name = modelFormName.value.trim();
            const baseUrl = modelFormUrl.value.trim();
            const model = modelFormModel.value.trim();
            const apiKey = modelFormKey.value.trim();
            const providerType = modelFormType.value;
            const existingId = modelFormId.value;

            if (!name || !baseUrl) {
                alert('Veuillez spécifier au moins un nom et une URL.');
                return;
            }

            btnSaveModelItem.disabled = true;
            try {
                const payload = {
                    id: existingId || undefined,
                    name,
                    provider_type: providerType,
                    base_url: baseUrl,
                    model: model || 'default',
                    api_key: apiKey || undefined,
                    is_enabled: true
                };
                await fetch('/api/ide/model_providers', {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify(payload)
                });
                modelFormPane.style.display = 'none';
                await loadPreferences();
            } catch (err) {
                alert(`Erreur enregistrement modèle: ${err.message}`);
            } finally {
                btnSaveModelItem.disabled = false;
            }
        });
    }

    if (btnSavePreferences) {
        btnSavePreferences.addEventListener('click', async () => {
            btnSavePreferences.disabled = true;
            try {
                const prefLspEnabled = document.getElementById('pref-lsp-enabled');
                const prefLspAutoPrompt = document.getElementById('pref-lsp-auto-prompt');
                const payload = {
                    default_model: prefDefaultModel.value,
                    python_interpreter: prefPythonPath.value.trim(),
                    editor_font_size: prefEditorFontSize.value,
                    editor_tab_size: prefEditorTabSize.value,
                    lsp_enabled: prefLspEnabled ? String(prefLspEnabled.checked) : 'true',
                    lsp_auto_prompt: prefLspAutoPrompt ? String(prefLspAutoPrompt.checked) : 'true'
                };
                await fetch('/api/ide/settings', {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify(payload)
                });
                if (editorInstance) {
                    editorInstance.updateOptions({
                        fontSize: parseInt(payload.editor_font_size) || 13,
                        tabSize: parseInt(payload.editor_tab_size) || 4
                    });
                }
                const modelBadge = document.getElementById('status-active-model');
                if (modelBadge) modelBadge.textContent = `Model: ${payload.default_model}`;
                if (chatModelSel) chatModelSel.value = payload.default_model;
                if (typeof refreshEffortDropdown === 'function') refreshEffortDropdown(payload.default_model);
                if (prefStatusMsg) {
                    prefStatusMsg.style.display = 'block';
                    setTimeout(() => { prefStatusMsg.style.display = 'none'; }, 2000);
                }
            } catch (e) {
                alert(`Erreur sauvegarde préférences: ${e.message}`);
            } finally {
                btnSavePreferences.disabled = false;
            }
        });
    }

    const { loadLspCatalog, checkLspForLanguage } = initLspSettings(state);
    initChatFileLinks({
        chatStream,
        openFileAt: async (filePath, line) => {
            await openFile(filePath);
            if (line && editorInstance) {
                editorInstance.revealLineInCenter(line);
                editorInstance.setPosition({ lineNumber: line, column: 1 });
            }
        }
    });

    // ====================================================
    // 5. COMMAND PALETTE & QUICK FILE OPEN (CTRL + P)
    // ====================================================
    async function loadAllProjectFiles() {
        try {
            const res = await fetch(`/api/ide/all_files?root=${encodeURIComponent(state.currentRoot)}`);
            const data = await res.json();
            state.allProjectFiles = (data.files || []).filter(f => !f.is_dir);
        } catch (e) { }
    }

    function openQuickOpenPalette() {
        loadAllProjectFiles();
        paletteModal.classList.add('open');
        paletteInput.value = '';
        paletteInput.focus();
        filterPalette('');
    }

    function closeQuickOpenPalette() {
        paletteModal.classList.remove('open');
    }

    btnQuickOpenTop.addEventListener('click', openQuickOpenPalette);

    function filterPalette(query) {
        paletteList.innerHTML = '';
        const q = query.toLowerCase().trim();
        const filtered = state.allProjectFiles
            .filter(f => f.path.toLowerCase().includes(q))
            .slice(0, 30);

        if (filtered.length === 0) {
            paletteList.innerHTML = `<div style="color:var(--text-muted); padding:0.5rem; text-align:center;">Aucun fichier correspondant</div>`;
            return;
        }

        filtered.forEach((f, idx) => {
            const item = document.createElement('div');
            item.className = `palette-item ${idx === 0 ? 'active' : ''}`;
            item.innerHTML = `
                <div style="font-weight:600; color:var(--text-primary);">${f.name}</div>
                <div style="font-size:0.72rem; color:var(--text-muted);">${f.path}</div>
            `;
            item.addEventListener('click', () => {
                openFile(f.path);
                closeQuickOpenPalette();
            });
            paletteList.appendChild(item);
        });
    }

    paletteInput.addEventListener('input', (e) => filterPalette(e.target.value));
    paletteInput.addEventListener('keydown', (e) => {
        if (e.key === 'Escape') closeQuickOpenPalette();
        if (e.key === 'Enter') {
            const first = paletteList.querySelector('.palette-item');
            if (first) first.click();
        }
    });

    // ====================================================
    // 6. RECHERCHE GLOBALE REGEX (CTRL + SHIFT + F)
    // ====================================================
    let searchDebounce = null;
    globalSearchInput.addEventListener('input', () => {
        clearTimeout(searchDebounce);
        searchDebounce = setTimeout(performGlobalSearch, 300);
    });

    async function performGlobalSearch() {
        const query = globalSearchInput.value.trim();
        if (!query) {
            searchResultsList.innerHTML = `<div style="color:var(--text-muted); font-size:0.75rem; text-align:center; padding:1rem;">Tapez une requête</div>`;
            return;
        }
        searchResultsList.innerHTML = `<div style="color:var(--accent-cyan); font-size:0.75rem; padding:0.5rem;">Recherche en cours...</div>`;

        try {
            const res = await fetch('/api/ide/grep', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ query, root: state.currentRoot })
            });
            const data = await res.json();
            searchResultsList.innerHTML = '';

            if (data.matches && data.matches.length > 0) {
                searchResultsList.innerHTML = `<div style="font-size:0.72rem; color:var(--accent-emerald); margin-bottom:0.4rem;">${data.count} correspondances trouvées :</div>`;
                data.matches.forEach(m => {
                    const row = document.createElement('div');
                    row.className = 'palette-item';
                    row.style.flexDirection = 'column';
                    row.style.alignItems = 'flex-start';
                    row.innerHTML = `
                        <div style="font-weight:600; color:var(--accent-cyan);">${m.file.split('\\').pop()}:${m.line}</div>
                        <div style="font-size:0.72rem; color:var(--text-secondary); white-space:nowrap; overflow:hidden; text-overflow:ellipsis; width:100%;">${escapeHtml(m.text)}</div>
                    `;
                    row.addEventListener('click', async () => {
                        await openFile(m.file);
                        if (editorInstance) {
                            editorInstance.revealLineInCenter(m.line);
                            editorInstance.setPosition({ lineNumber: m.line, column: 1 });
                        }
                    });
                    searchResultsList.appendChild(row);
                });
            } else {
                searchResultsList.innerHTML = `<div style="color:var(--text-muted); font-size:0.75rem; text-align:center; padding:1rem;">Aucun résultat pour "${query}"</div>`;
            }
        } catch (e) {
            searchResultsList.innerHTML = `<div style="color:var(--accent-rose); font-size:0.75rem;">Erreur recherche: ${e.message}</div>`;
        }
    }

    // ====================================================
    // 7. SOURCE CONTROL GIT INTÉGRÉ
    // ====================================================
    async function refreshGitStatus() {
        try {
            const res = await fetch(`/api/ide/git/status?root=${encodeURIComponent(state.currentRoot)}`);
            const data = await res.json();
            state.gitStatus = data;
            gitBranchBadge.textContent = data.branch || 'master';
            statusGitBranch.textContent = `Git: ${data.branch || 'master'}`;

            gitFilesList.innerHTML = '';
            if (!data.files || data.files.length === 0) {
                gitFilesList.innerHTML = `<div style="color:var(--text-muted); font-size:0.75rem; text-align:center; padding:1rem;">Arbre de travail propre (aucun changement)</div>`;
                return;
            }

            data.files.forEach(f => {
                const row = document.createElement('div');
                row.className = 'palette-item';
                const statusColor = f.status === 'modified' ? 'var(--accent-amber)' : (f.status === 'added' ? 'var(--accent-emerald)' : 'var(--accent-rose)');
                row.innerHTML = `
                    <div style="overflow:hidden; text-overflow:ellipsis;">${f.path}</div>
                    <span style="color:${statusColor}; font-weight:700; font-size:0.72rem;">${f.raw_code}</span>
                `;
                row.addEventListener('click', async () => {
                    await openFile(f.path);
                    // Basculer sur Monaco Diff
                    btnToggleDiff.click();
                });
                gitFilesList.appendChild(row);
            });
            // Monaco Markers: Appliquer les marqueurs (soulignements ondulés)
            if (window.monaco && editorInstance && editorInstance.getModel()) {
                const model = editorInstance.getModel();
                const currentFilePath = (state.activeFile || '').replace(/\\/g, '/');
                const fileMarkers = state.diagnosticsList
                    .filter(d => (d.file.replace(/\\/g, '/')).endsWith(currentFilePath) || currentFilePath.endsWith(d.file.replace(/\\/g, '/')))
                    .map(d => ({
                        severity: d.severity === 'error' ? monaco.MarkerSeverity.Error : monaco.MarkerSeverity.Warning,
                        message: d.message,
                        startLineNumber: d.line || 1,
                        startColumn: d.column || 1,
                        endLineNumber: d.line || 1,
                        endColumn: (d.column || 1) + 10
                    }));
                monaco.editor.setModelMarkers(model, 'earnest-linter', fileMarkers);
            }
        } catch (e) { }
    }

    btnGitCommit.addEventListener('click', async () => {
        const msg = gitCommitMsg.value.trim();
        if (!msg) {
            alert('Veuillez entrer un message de commit.');
            return;
        }
        btnGitCommit.disabled = true;
        try {
            const res = await fetch('/api/ide/git/commit', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ root: state.currentRoot, message: msg })
            });
            const data = await res.json();
            if (data.status === 'success') {
                gitCommitMsg.value = '';
                refreshGitStatus();
            } else {
                alert(`Erreur git: ${data.error}`);
            }
        } finally {
            btnGitCommit.disabled = false;
        }
    });

    // ====================================================
    // 8. DIAGNOSTICS & LINTER RUST/PYTHON
    // ====================================================
    let diagnosticsAbortController = null;

    async function refreshDiagnostics() {
        if (diagnosticsAbortController) {
            try { diagnosticsAbortController.abort(); } catch (_) {}
        }
        diagnosticsAbortController = new AbortController();
        const ctrl = diagnosticsAbortController;
        const timer = setTimeout(() => { try { ctrl.abort(); } catch (_) {} }, 8000);
        try {
            const res = await fetch(`/api/ide/diagnostics?root=${encodeURIComponent(state.currentRoot)}`, {
                signal: ctrl.signal
            });
            const data = await res.json();
            state.diagnosticsList = data.diagnostics || [];
            statusProblemsCount.textContent = `${state.diagnosticsList.length} Problèmes`;

            diagnosticsListEl.innerHTML = '';
            bottomProblemsContent.innerHTML = '';

            if (state.diagnosticsList.length === 0) {
                diagnosticsListEl.innerHTML = `<div style="color:var(--accent-emerald); font-size:0.75rem; text-align:center; padding:1rem;">✓ Aucun problème détecté</div>`;
                bottomProblemsContent.innerHTML = `<div style="color:var(--accent-emerald); text-align:center; padding:1rem;">✓ Tout compile parfaitement</div>`;
                return;
            }

            state.diagnosticsList.forEach(diag => {
                const color = diag.severity === 'error' ? 'var(--accent-rose)' : 'var(--accent-amber)';
                const item = document.createElement('div');
                item.className = 'palette-item';
                item.style.flexDirection = 'column';
                item.style.alignItems = 'flex-start';
                item.innerHTML = `
                    <div style="display:flex; justify-content:space-between; align-items:center; width:100%;">
                        <div style="color:${color}; font-weight:700;">[${diag.severity.toUpperCase()}] ${diag.file.split('/').pop()}:${diag.line}</div>
                        <button class="btn-fix-with-ai" style="background:rgba(99,102,241,0.2); border:1px solid var(--accent-cyan); color:var(--accent-cyan); font-size:0.65rem; padding:1px 6px; border-radius:3px; cursor:pointer;" title="Demander au Pair Programmer de corriger ce problème">⚡ Corriger</button>
                    </div>
                    <div style="font-size:0.72rem; color:var(--text-secondary); margin-top:2px;">${escapeHtml(diag.message)}</div>
                    <div style="font-size:0.65rem; color:var(--text-muted); font-family:var(--font-mono); margin-top:1px;">${escapeHtml(diag.file)}</div>
                `;

                const attachEvents = (element) => {
                    // Clic n'importe où sur l'élément : Ouvre le fichier et saute à la ligne
                    element.addEventListener('click', async (e) => {
                        if (e.target.classList.contains('btn-fix-with-ai')) return;
                        await openFile(diag.file);
                        if (editorInstance) {
                            editorInstance.revealLineInCenter(diag.line);
                            editorInstance.setPosition({ lineNumber: diag.line, column: diag.column });
                        }
                    });

                    // Clic sur "⚡ Corriger" : Ouvre le fichier ET envoie la consigne au Copilote
                    const btnFix = element.querySelector('.btn-fix-with-ai');
                    if (btnFix) {
                        btnFix.addEventListener('click', async (e) => {
                            e.stopPropagation();
                            await openFile(diag.file);
                            if (editorInstance) {
                                editorInstance.revealLineInCenter(diag.line);
                                editorInstance.setPosition({ lineNumber: diag.line, column: diag.column });
                            }
                            if (agentPrompt) {
                                agentPrompt.value = `Corrige ce problème détecté dans ${diag.file} à la ligne ${diag.line} :\n[${diag.severity}] ${diag.message}`;
                                agentPrompt.focus();
                            }
                        });
                    }
                };

                const itemClone = item.cloneNode(true);
                attachEvents(item);
                attachEvents(itemClone);

                diagnosticsListEl.appendChild(item);
                bottomProblemsContent.appendChild(itemClone);
            });
            // Monaco Markers: Appliquer les marqueurs (soulignements ondulés)
            if (window.monaco && editorInstance && editorInstance.getModel()) {
                const model = editorInstance.getModel();
                const currentFilePath = (state.activeFile || '').replace(/\\/g, '/');
                const fileMarkers = state.diagnosticsList
                    .filter(d => (d.file.replace(/\\/g, '/')).endsWith(currentFilePath) || currentFilePath.endsWith(d.file.replace(/\\/g, '/')))
                    .map(d => ({
                        severity: d.severity === 'error' ? monaco.MarkerSeverity.Error : monaco.MarkerSeverity.Warning,
                        message: d.message,
                        startLineNumber: d.line || 1,
                        startColumn: d.column || 1,
                        endLineNumber: d.line || 1,
                        endColumn: (d.column || 1) + 10
                    }));
                monaco.editor.setModelMarkers(model, 'earnest-linter', fileMarkers);
            }
        } catch (e) { } finally {
            clearTimeout(timer);
            if (diagnosticsAbortController === ctrl) diagnosticsAbortController = null;
        }
    }

    btnRefreshDiagnostics.addEventListener('click', refreshDiagnostics);

    // ====================================================
    // 9. MULTI-TERMINAUX (SHELL 1 & SHELL 2)
    // ====================================================
    function switchBottomTab(tabName) {
        state.activeBottomTab = tabName;
        [btnTabTerm1, btnTabTerm2, btnTabProblems, btnTabLogs].forEach(b => b && b.classList.remove('active'));
        [paneTerm1, paneTerm2, paneProblems, paneLogs].forEach(p => p && p.classList.remove('active'));

        if (tabName === 'term-1') {
            btnTabTerm1.classList.add('active');
            paneTerm1.classList.add('active');
            if (ptyTerminals['term-1']) {
                ptyTerminals['term-1'].fit();
                ptyTerminals['term-1'].term.focus();
            }
        } else if (tabName === 'term-2') {
            btnTabTerm2.classList.add('active');
            paneTerm2.classList.add('active');
            if (!ptyTerminals['term-2'] && typeof Terminal !== 'undefined') {
                initPtyTerminal('term-2', xtermContainer2);
            }
            if (ptyTerminals['term-2']) {
                ptyTerminals['term-2'].fit();
                ptyTerminals['term-2'].term.focus();
            }
        } else if (tabName === 'problems') {
            btnTabProblems.classList.add('active');
            paneProblems.classList.add('active');
            refreshDiagnostics();
        } else if (tabName === 'logs') {
            if (btnTabLogs) btnTabLogs.classList.add('active');
            if (paneLogs) paneLogs.classList.add('active');
            pollIdeLogs();
        }
    }

    btnTabTerm1.addEventListener('click', () => switchBottomTab('term-1'));
    btnTabTerm2.addEventListener('click', () => switchBottomTab('term-2'));
    btnTabProblems.addEventListener('click', () => switchBottomTab('problems'));
    if (btnTabLogs) btnTabLogs.addEventListener('click', () => switchBottomTab('logs'));

    let lastIdeLogId = 0;
    let isPollingLogs = false;
    async function pollIdeLogs() {
        if (!bottomLogsContent || isPollingLogs || state.activeBottomTab !== 'logs') return;
        isPollingLogs = true;
        try {
            const res = await fetch(`/api/ide/logs?since=${lastIdeLogId}`);
            if (!res.ok) return;
            const entries = await res.json();
            if (!Array.isArray(entries) || entries.length === 0) return;

            if (lastIdeLogId === 0) bottomLogsContent.innerHTML = '';
            const levelColor = {
                INFO: '#60a5fa',
                STEP: '#a78bfa',
                TOOL: '#fbbf24',
                OUTPUT: '#94a3b8',
                WARN: '#f59e0b',
                ERROR: '#f87171',
                DONE: '#34d399',
            };
            const frag = document.createDocumentFragment();
            const recent = entries.length > 200 ? entries.slice(-200) : entries;
            for (const entry of entries) {
                lastIdeLogId = Math.max(lastIdeLogId, entry.id || 0);
            }
            for (const entry of recent) {
                const row = document.createElement('div');
                row.style.cssText = 'white-space: pre-wrap; word-break: break-word; margin-bottom: 2px;';
                const c = levelColor[entry.level] || '#cbd5e1';
                row.innerHTML = `<span style="color:#64748b;">[${escapeHtml(entry.timestamp || '')}]</span> <span style="color:${c};font-weight:600;">[${escapeHtml(entry.level || 'INFO')}]</span> ${escapeHtml(entry.message || '')}`;
                frag.appendChild(row);
            }
            bottomLogsContent.appendChild(frag);
            while (bottomLogsContent.children.length > 250) {
                bottomLogsContent.removeChild(bottomLogsContent.firstChild);
            }
            if (state.activeBottomTab === 'logs') {
                bottomLogsContent.scrollTop = bottomLogsContent.scrollHeight;
            }
        } catch (_) {} finally {
            isPollingLogs = false;
        }
    }
    setInterval(pollIdeLogs, 1000);

    const ptyTerminals = {};

    function decodeBase64ToBytes(b64) {
        const bin = atob(b64);
        const bytes = new Uint8Array(bin.length);
        for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
        return bytes;
    }

    function initPtyTerminal(ptyId, containerEl) {
        if (!containerEl) return null;
        if (typeof Terminal === 'undefined') {
            containerEl.innerHTML = '<div style="color:var(--accent-rose);padding:12px;font-family:var(--font-mono);font-size:12px;">xterm.js non chargé (Terminal undefined).</div>';
            return null;
        }
        const term = new Terminal({
            theme: {
                background: '#060e20',
                foreground: '#dae2fd',
                cursor: '#4cd7f6',
                selectionBackground: 'rgba(128, 131, 255, 0.35)',
                black: '#0b1326',
                brightBlack: '#464554',
                red: '#ffb4ab',
                green: '#4edea3',
                yellow: '#f59e0b',
                blue: '#8083ff',
                magenta: '#c0c1ff',
                cyan: '#4cd7f6',
                white: '#dae2fd'
            },
            fontFamily: "'JetBrains Mono', Consolas, monospace",
            fontSize: 13,
            cursorBlink: true,
            scrollback: 5000
        });
        const fitAddon = (typeof FitAddon !== 'undefined' && FitAddon.FitAddon) ? new FitAddon.FitAddon() : null;
        if (fitAddon) term.loadAddon(fitAddon);
        term.open(containerEl);
        containerEl.addEventListener('mousedown', () => term.focus());

        // Copier / Coller standard Windows Terminal (Ctrl+C avec sélection, Ctrl+V, Ctrl+Shift+C/V, clic droit)
        term.attachCustomKeyEventHandler((ev) => {
            if (ev.type !== 'keydown') return true;
            const key = ev.key.toLowerCase();
            if ((ev.ctrlKey || ev.metaKey) && key === 'c' && (ev.shiftKey || term.hasSelection())) {
                const sel = term.getSelection();
                if (sel && navigator.clipboard) {
                    navigator.clipboard.writeText(sel).catch(() => { });
                    term.clearSelection();
                }
                ev.preventDefault();
                return false;
            }
            if ((ev.ctrlKey || ev.metaKey) && key === 'v') {
                if (navigator.clipboard) {
                    navigator.clipboard.readText().then((txt) => {
                        if (txt) term.paste(txt);
                    }).catch(() => { });
                }
                ev.preventDefault();
                return false;
            }
            return true;
        });

        containerEl.addEventListener('contextmenu', (ev) => {
            ev.preventDefault();
            if (term.hasSelection()) {
                const sel = term.getSelection();
                if (sel && navigator.clipboard) navigator.clipboard.writeText(sel).catch(() => { });
                term.clearSelection();
            } else if (navigator.clipboard) {
                navigator.clipboard.readText().then((txt) => {
                    if (txt) term.paste(txt);
                }).catch(() => { });
            }
        });

        const fit = () => {
            if (!fitAddon || containerEl.offsetParent === null) return;
            try { fitAddon.fit(); } catch (_) { }
        };
        setTimeout(fit, 50);

        const apiBase = window.__EARNEST_IDE_API__ || '';
        const cols = term.cols || 100;
        const rows = term.rows || 24;
        const es = new EventSource(`${apiBase}/api/ide/pty/stream?id=${encodeURIComponent(ptyId)}&cols=${cols}&rows=${rows}`);
        es.onmessage = (ev) => {
            try {
                const payload = JSON.parse(ev.data);
                if (payload.b64) term.write(decodeBase64ToBytes(payload.b64));
            } catch (_) { }
        };

        term.onData((data) => {
            fetch('/api/ide/pty/write', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ id: ptyId, data })
            }).catch(() => { });
        });

        term.onResize(({ cols: c, rows: r }) => {
            fetch('/api/ide/pty/resize', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ id: ptyId, cols: c, rows: r })
            }).catch(() => { });
        });

        if (typeof ResizeObserver !== 'undefined') {
            new ResizeObserver(() => fit()).observe(containerEl);
        }

        ptyTerminals[ptyId] = { term, fit, es };
        return ptyTerminals[ptyId];
    }

    initPtyTerminal('term-1', xtermContainer1);
    // term-2 est initialisé à la demande (évite une connexion EventSource permanente inutile)

    btnToggleBottom.addEventListener('click', () => {
        centerPane.classList.toggle('bottom-panel-closed');
        if (editorInstance) editorInstance.layout();
        if (diffEditorInstance) diffEditorInstance.layout();
        if (ptyTerminals['term-1']) ptyTerminals['term-1'].fit();
        if (ptyTerminals['term-2']) ptyTerminals['term-2'].fit();
    });
    btnCloseBottom.addEventListener('click', () => {
        centerPane.classList.add('bottom-panel-closed');
        if (editorInstance) editorInstance.layout();
    });

    btnClearTerminal.addEventListener('click', async () => {
        if (state.activeBottomTab === 'term-1' && ptyTerminals['term-1']) ptyTerminals['term-1'].term.clear();
        if (state.activeBottomTab === 'term-2' && ptyTerminals['term-2']) ptyTerminals['term-2'].term.clear();
        if (state.activeBottomTab === 'logs' && bottomLogsContent) {
            bottomLogsContent.innerHTML = '<div style="color: var(--text-muted);">Logs effacés.</div>';
            await fetch('/api/ide/logs/clear', { method: 'POST' }).catch(() => {});
        }
    });

    // ====================================================
    // 10. RACCOURCIS CLAVIER GLOBAUX & MENU BAR DESKTOP
    // ====================================================
    // Fermeture de tous les menus déroulants lors d'un clic extérieur
    window.addEventListener('click', (e) => {
        if (!e.target.closest('.menu-dropdown')) {
            document.querySelectorAll('.menu-dropdown-content').forEach(d => d.classList.remove('show'));
            document.querySelectorAll('.menu-bar-btn').forEach(b => b.classList.remove('active'));
        }
    });

    function setupMenuDropdown(btnId, dropdownId) {
        const btn = document.getElementById(btnId);
        const dropdown = document.getElementById(dropdownId);
        if (!btn || !dropdown) return;

        btn.addEventListener('click', (e) => {
            e.stopPropagation();
            const isOpen = dropdown.classList.contains('show');
            document.querySelectorAll('.menu-dropdown-content').forEach(d => d.classList.remove('show'));
            document.querySelectorAll('.menu-bar-btn').forEach(b => b.classList.remove('active'));
            if (!isOpen) {
                dropdown.classList.add('show');
                btn.classList.add('active');
            }
        });
    }

    setupMenuDropdown('menu-btn-file', 'menu-dropdown-file');
    setupMenuDropdown('menu-btn-edit', 'menu-dropdown-edit');
    setupMenuDropdown('menu-btn-view', 'menu-dropdown-view');
    setupMenuDropdown('menu-btn-gov', 'menu-dropdown-gov');

    // Câblage des items du menu Fichier
    const mFileNew = document.getElementById('m-file-new');
    const mFileOpen = document.getElementById('m-file-open');
    const mFileSave = document.getElementById('m-file-save');
    const mFileClose = document.getElementById('m-file-close');
    const mFileProjects = document.getElementById('m-file-projects');

    if (mFileNew) mFileNew.addEventListener('click', () => {
        const btnNewFile = document.getElementById('btn-new-file');
        if (btnNewFile) btnNewFile.click();
        document.querySelectorAll('.menu-dropdown-content').forEach(d => d.classList.remove('show'));
    });
    if (mFileOpen) mFileOpen.addEventListener('click', () => {
        openQuickOpenPalette();
        document.querySelectorAll('.menu-dropdown-content').forEach(d => d.classList.remove('show'));
    });
    if (mFileSave) mFileSave.addEventListener('click', () => {
        saveCurrentFile();
        document.querySelectorAll('.menu-dropdown-content').forEach(d => d.classList.remove('show'));
    });
    if (mFileClose) mFileClose.addEventListener('click', () => {
        if (state.activeTabPath) closeTab(state.activeTabPath);
        document.querySelectorAll('.menu-dropdown-content').forEach(d => d.classList.remove('show'));
    });
    if (mFileProjects) mFileProjects.addEventListener('click', () => {
        const btnProj = document.getElementById('btn-project-manager');
        if (btnProj) btnProj.click();
        document.querySelectorAll('.menu-dropdown-content').forEach(d => d.classList.remove('show'));
    });

    // Câblage des items du menu Édition
    const mEditAi = document.getElementById('m-edit-ai');
    const mEditSearch = document.getElementById('m-edit-search');
    const mEditDiff = document.getElementById('m-edit-diff');

    if (mEditAi) mEditAi.addEventListener('click', () => {
        showInlineAiWidget();
        document.querySelectorAll('.menu-dropdown-content').forEach(d => d.classList.remove('show'));
    });
    if (mEditSearch) mEditSearch.addEventListener('click', () => {
        switchSidebarView('search');
        document.querySelectorAll('.menu-dropdown-content').forEach(d => d.classList.remove('show'));
    });
    if (mEditDiff) mEditDiff.addEventListener('click', () => {
        btnToggleDiff.click();
        document.querySelectorAll('.menu-dropdown-content').forEach(d => d.classList.remove('show'));
    });

    // Câblage des items du menu Affichage
    const mViewExplorer = document.getElementById('m-view-explorer');
    const mViewTerminal = document.getElementById('m-view-terminal');
    const mViewAgent = document.getElementById('m-view-agent');
    const mViewKbFull = document.getElementById('m-view-kb-full');
    const mViewDiagnostics = document.getElementById('m-view-diagnostics');

    if (mViewExplorer) mViewExplorer.addEventListener('click', () => {
        closeCentralOverlays();
        toggleSidebar(true);
        switchSidebarView('explorer');
        document.querySelectorAll('.menu-dropdown-content').forEach(d => d.classList.remove('show'));
    });
    if (mViewTerminal) mViewTerminal.addEventListener('click', () => {
        centerPane.classList.toggle('bottom-panel-closed');
        if (editorInstance) editorInstance.layout();
        document.querySelectorAll('.menu-dropdown-content').forEach(d => d.classList.remove('show'));
    });
    if (mViewAgent) mViewAgent.addEventListener('click', () => {
        toggleAgent();
        document.querySelectorAll('.menu-dropdown-content').forEach(d => d.classList.remove('show'));
    });
    if (mViewKbFull) mViewKbFull.addEventListener('click', () => {
        if (btnOpenKbTab) btnOpenKbTab.click();
        document.querySelectorAll('.menu-dropdown-content').forEach(d => d.classList.remove('show'));
    });
    if (mViewDiagnostics) mViewDiagnostics.addEventListener('click', () => {
        toggleSidebar(true);
        switchSidebarView('diagnostics');
        document.querySelectorAll('.menu-dropdown-content').forEach(d => d.classList.remove('show'));
    });

    // Câblage des items du menu Gouvernance
    const mGovCockpit = document.getElementById('m-gov-cockpit');
    const mGovKb = document.getElementById('m-gov-kb');
    const mGovRefresh = document.getElementById('m-gov-refresh');

    if (mGovCockpit) mGovCockpit.addEventListener('click', () => {
        openCentralGovernanceView();
        document.querySelectorAll('.menu-dropdown-content').forEach(d => d.classList.remove('show'));
    });
    if (mGovKb) mGovKb.addEventListener('click', () => {
        if (btnOpenKbTab) btnOpenKbTab.click();
        document.querySelectorAll('.menu-dropdown-content').forEach(d => d.classList.remove('show'));
    });
    if (mGovRefresh) mGovRefresh.addEventListener('click', async () => {
        document.querySelectorAll('.menu-dropdown-content').forEach(d => d.classList.remove('show'));
        openCentralGovernanceView();
        if (btnCentralRunInvariants) btnCentralRunInvariants.click();
    });

    window.addEventListener('keydown', (e) => {
        if ((e.ctrlKey || e.metaKey) && e.key === 'p') {
            e.preventDefault();
            openQuickOpenPalette();
        }
        if ((e.ctrlKey || e.metaKey) && e.shiftKey && (e.key === 'F' || e.key === 'f')) {
            e.preventDefault();
            toggleSidebar(true);
            switchSidebarView('search');
        }
        if ((e.ctrlKey || e.metaKey) && (e.key === 'b' || e.key === 'B')) {
            e.preventDefault();
            toggleSidebar();
        }
        if ((e.ctrlKey || e.metaKey) && (e.key === 'j' || e.key === 'J')) {
            e.preventDefault();
            toggleAgent();
        }
        if ((e.ctrlKey || e.metaKey) && (e.key === '`' || e.key === '~')) {
            e.preventDefault();
            centerPane.classList.toggle('bottom-panel-closed');
            if (editorInstance) editorInstance.layout();
        }
        if ((e.ctrlKey || e.metaKey) && e.key === 's') {
            e.preventDefault();
            saveCurrentFile();
        }
        if ((e.ctrlKey || e.metaKey) && e.key === 'w') {
            e.preventDefault();
            if (state.activeTabPath) closeTab(state.activeTabPath);
        }
    });

    function escapeHtml(str) {
        return (str || '').replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
    }

    // ====================================================
    // 11. RESTAURATION DE SESSION & INITIALISATION
    // ====================================================
    function saveSessionState() {
        const sessionData = {
            currentRoot: state.currentRoot,
            openTabsPaths: state.openTabs.map(t => t.path),
            activeTabPath: state.activeTabPath
        };
        try { localStorage.setItem('earnest_ide_session', JSON.stringify(sessionData)); } catch (e) { }
    }

    async function restoreSessionState() {
        try {
            const raw = localStorage.getItem('earnest_ide_session');
            if (!raw) return false;
            const data = JSON.parse(raw);
            if (data.currentRoot) state.currentRoot = data.currentRoot;
            if (Array.isArray(data.openTabsPaths) && data.openTabsPaths.length > 0) {
                for (const p of data.openTabsPaths) await openFile(p, true);
                if (data.activeTabPath) switchTab(data.activeTabPath);
                return true;
            }
        } catch (e) { }
        return false;
    }

    // Explorateur de base récursif (dossiers extensibles / refermables)
    let _treeLoadSeq = 0;
    let _treeReloadTimer = null;
    let _treeReloadPending = false;
    const MAX_TREE_ENTRIES = 1000;

    function scheduleTreeReload(delay = 250) {
        let agentRunning = false;
        try { agentRunning = runStateCtrl.getPhase() === 'running'; } catch (_) { }
        if (agentRunning) {
            // Ne pas reconstruire l'arborescence sous les doigts de l'utilisateur pendant un run
            _treeReloadPending = true;
            return;
        }
        if (_treeReloadTimer) clearTimeout(_treeReloadTimer);
        _treeReloadTimer = setTimeout(() => {
            _treeReloadTimer = null;
            loadTree();
        }, delay);
    }

    async function loadTree() {
        const treeRoot = document.getElementById('tree-root');
        if (!treeRoot) return;
        const seq = ++_treeLoadSeq;
        const frag = document.createDocumentFragment();
        const ok = await renderDirectoryNode(frag, state.currentRoot, 0);
        if (seq !== _treeLoadSeq) return; // Une requête plus récente est en cours
        if (ok) {
            treeRoot.replaceChildren(frag);
        } else if (treeRoot.children.length === 0) {
            treeRoot.textContent = '';
            const box = document.createElement('div');
            box.style.cssText = 'padding:12px; color:var(--text-muted); font-size:0.74rem; display:flex; flex-direction:column; gap:6px; align-items:flex-start;';
            const label = document.createElement('span');
            label.textContent = 'Arborescence indisponible.';
            const retry = document.createElement('button');
            retry.type = 'button';
            retry.className = 'btn-primary';
            retry.style.cssText = 'padding:3px 9px; font-size:0.72rem;';
            retry.textContent = 'Réessayer';
            retry.addEventListener('click', () => loadTree());
            box.appendChild(label);
            box.appendChild(retry);
            treeRoot.appendChild(box);
        }
    }

    async function renderDirectoryNode(containerEl, dirPath, depth) {
        try {
            const timeoutSignal = (typeof AbortSignal !== 'undefined' && AbortSignal.timeout)
                ? AbortSignal.timeout(8000)
                : undefined;
            const res = await fetch(`/api/ide/tree?root=${encodeURIComponent(dirPath)}`, { signal: timeoutSignal });
            if (!res.ok) return false;
            const data = await res.json();
            const entries = data.entries || [];

            // Trier les dossiers en premier puis fichiers
            entries.sort((a, b) => {
                if (a.is_dir === b.is_dir) return a.name.localeCompare(b.name);
                return a.is_dir ? -1 : 1;
            });

            const visibleEntries = entries.length > MAX_TREE_ENTRIES
                ? entries.slice(0, MAX_TREE_ENTRIES)
                : entries;

            visibleEntries.forEach(entry => {
                const nodeWrapper = document.createElement('div');
                nodeWrapper.className = 'tree-item-group';

                const row = document.createElement('div');
                row.className = 'tree-node-row';
                row.style.paddingLeft = `${depth * 14 + 10}px`;
                row.title = entry.path || entry.name || '';

                const isExpanded = state.expandedDirs.has(entry.path);

                const icon = document.createElement('span');
                icon.className = 'tree-icon';
                icon.textContent = entry.is_dir ? (isExpanded ? '📂' : '📁') : '📄';
                const nameEl = document.createElement('span');
                nameEl.style.cssText = 'flex:1; overflow:hidden; text-overflow:ellipsis;';
                nameEl.textContent = entry.name;
                row.appendChild(icon);
                row.appendChild(nameEl);

                row.addEventListener('contextmenu', (e) => {
                    e.preventDefault();
                    e.stopPropagation();
                    showTreeContextMenu(e.clientX, e.clientY, entry);
                });

                if (entry.is_dir) {
                    const childrenContainer = document.createElement('div');
                    childrenContainer.className = 'tree-children';
                    childrenContainer.style.display = isExpanded ? 'block' : 'none';

                    row.addEventListener('click', async (e) => {
                        e.stopPropagation();
                        if (state.expandedDirs.has(entry.path)) {
                            state.expandedDirs.delete(entry.path);
                            childrenContainer.style.display = 'none';
                            icon.textContent = '📁';
                        } else {
                            state.expandedDirs.add(entry.path);
                            childrenContainer.style.display = 'block';
                            icon.textContent = '📂';
                            if (childrenContainer.children.length === 0) {
                                await renderDirectoryNode(childrenContainer, entry.path, depth + 1);
                                if (!childrenContainer.isConnected) {
                                    loadTree();
                                }
                            }
                        }
                    });

                    nodeWrapper.appendChild(row);
                    nodeWrapper.appendChild(childrenContainer);

                    if (isExpanded) {
                        renderDirectoryNode(childrenContainer, entry.path, depth + 1);
                    }
                } else {
                    row.addEventListener('click', (e) => {
                        e.stopPropagation();
                        openFile(entry.path);
                    });
                    nodeWrapper.appendChild(row);
                }

                containerEl.appendChild(nodeWrapper);
            });

            if (entries.length > MAX_TREE_ENTRIES) {
                const more = document.createElement('div');
                more.style.cssText = `padding:4px 8px 4px ${depth * 14 + 24}px; color:var(--text-muted); font-size:0.7rem;`;
                more.textContent = `… ${entries.length - MAX_TREE_ENTRIES} entrée(s) supplémentaire(s) non affichée(s)`;
                containerEl.appendChild(more);
            }
            return true;
        } catch (e) {
            return false;
        }
    }

    document.getElementById('btn-refresh-tree').addEventListener('click', loadTree);

    // Menu contextuel de l'arborescence (P1)
    let treeCtxMenu = null;
    function hideTreeContextMenu() {
        if (treeCtxMenu) {
            treeCtxMenu.remove();
            treeCtxMenu = null;
        }
    }
    document.addEventListener('click', hideTreeContextMenu);
    document.addEventListener('keydown', (e) => {
        if (e.key === 'Escape') hideTreeContextMenu();
    });

    function showTreeContextMenu(x, y, entry) {
        hideTreeContextMenu();
        const menu = document.createElement('div');
        menu.id = 'tree-context-menu';
        menu.style.cssText = `
            position: fixed; left: ${x}px; top: ${y}px; z-index: 9999;
            background: #161b22; border: 1px solid var(--border-subtle);
            border-radius: 6px; padding: 4px 0; min-width: 185px;
            box-shadow: 0 8px 24px rgba(0,0,0,0.45); font-size: 0.78rem;
            color: var(--text-primary); font-family: var(--font-sans);
        `;

        const normPath = entry.path.replace(/\\/g, '/');
        const parentDir = entry.is_dir ? normPath : (normPath.includes('/') ? normPath.slice(0, normPath.lastIndexOf('/')) : '.');

        const addItem = (label, icon, onClick, danger = false) => {
            const btn = document.createElement('div');
            btn.style.cssText = `
                padding: 6px 12px; cursor: pointer; display: flex; align-items: center; gap: 8px;
                color: ${danger ? 'var(--accent-rose)' : 'var(--text-primary)'};
            `;
            btn.innerHTML = `<span>${icon}</span><span>${label}</span>`;
            btn.addEventListener('mouseenter', () => btn.style.background = 'rgba(99, 102, 241, 0.15)');
            btn.addEventListener('mouseleave', () => btn.style.background = 'transparent');
            btn.addEventListener('click', async (ev) => {
                ev.stopPropagation();
                hideTreeContextMenu();
                await onClick();
            });
            menu.appendChild(btn);
        };

        const addSep = () => {
            const sep = document.createElement('div');
            sep.style.cssText = 'height: 1px; background: var(--border-subtle); margin: 4px 0;';
            menu.appendChild(sep);
        };

        addItem('Nouveau fichier', '📄', async () => {
            const name = prompt(`Nom du nouveau fichier dans "${parentDir}" :`);
            if (!name || !name.trim()) return;
            const target = parentDir === '.' ? name.trim() : `${parentDir}/${name.trim()}`;
            const res = await fetch('/api/ide/create_item', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ path: target, is_dir: false })
            });
            const data = await res.json();
            if (data.error) return alert(`Erreur: ${data.error}`);
            if (entry.is_dir) state.expandedDirs.add(entry.path);
            await loadTree();
            await openFile(target);
        });

        addItem('Nouveau dossier', '📁', async () => {
            const name = prompt(`Nom du nouveau dossier dans "${parentDir}" :`);
            if (!name || !name.trim()) return;
            const target = parentDir === '.' ? name.trim() : `${parentDir}/${name.trim()}`;
            const res = await fetch('/api/ide/create_item', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ path: target, is_dir: true })
            });
            const data = await res.json();
            if (data.error) return alert(`Erreur: ${data.error}`);
            if (entry.is_dir) state.expandedDirs.add(entry.path);
            await loadTree();
        });

        addSep();

        addItem('Renommer', '✏️', async () => {
            const newName = prompt('Nouveau nom :', entry.name);
            if (!newName || !newName.trim() || newName.trim() === entry.name) return;
            const target = parentDir === '.' ? newName.trim() : `${parentDir}/${newName.trim()}`;
            const res = await fetch('/api/ide/rename', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ old_path: normPath, new_path: target })
            });
            const data = await res.json();
            if (data.error) return alert(`Erreur: ${data.error}`);
            const openTab = state.openTabs.find(t => t.path === normPath);
            if (openTab) {
                openTab.path = target;
                openTab.name = newName.trim();
                if (state.activeTabPath === normPath) state.activeTabPath = target;
                renderTabs();
            }
            await loadTree();
        });

        addItem('Copier le chemin', '📋', async () => {
            try {
                await navigator.clipboard.writeText(normPath);
            } catch (e) {
                prompt('Chemin :', normPath);
            }
        });

        addSep();

        addItem('Supprimer', '🗑️', async () => {
            if (!confirm(`Supprimer définitivement "${normPath}" ?`)) return;
            const res = await fetch('/api/ide/delete', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ path: normPath })
            });
            const data = await res.json();
            if (data.error) return alert(`Erreur: ${data.error}`);
            if (state.openTabs.some(t => t.path === normPath)) {
                closeTab(normPath);
            }
            await loadTree();
        }, true);

        document.body.appendChild(menu);
        treeCtxMenu = menu;
    }

    // ====================================================
    // 10. ASSISTANT RE-ACT COPILOTE / PAIR PROGRAMMER
    // ====================================================
    let pendingAgentImages = [];
    function renderAgentImagePreview() {
        const preview = document.getElementById('agent-image-preview');
        if (!preview) return;
        preview.innerHTML = '';
        if (pendingAgentImages.length === 0) {
            preview.style.display = 'none';
            return;
        }
        preview.style.display = 'flex';
        pendingAgentImages.forEach((img, idx) => {
            const chip = document.createElement('div');
            chip.style.cssText = 'position:relative; display:inline-block; border:1px solid var(--accent-cyan); border-radius:4px; overflow:hidden; background:rgba(15,23,42,0.8);';
            const thumb = document.createElement('img');
            thumb.src = img.dataUrl;
            thumb.style.cssText = 'height:48px; width:auto; max-width:96px; object-fit:cover; display:block;';
            const rm = document.createElement('button');
            rm.type = 'button';
            rm.textContent = '×';
            rm.title = 'Retirer';
            rm.style.cssText = 'position:absolute; top:1px; right:1px; width:16px; height:16px; line-height:14px; padding:0; border:none; border-radius:50%; background:rgba(15,23,42,0.85); color:#f87171; font-size:12px; cursor:pointer;';
            rm.addEventListener('click', () => {
                pendingAgentImages.splice(idx, 1);
                renderAgentImagePreview();
            });
            chip.appendChild(thumb);
            chip.appendChild(rm);
            preview.appendChild(chip);
        });
    }

    async function executeAgentPrompt() {
        if (runStateCtrl.getPhase() === 'running' || currentRunAbortController) {
            let backendActive = false;
            try {
                const stRes = await fetch(`/api/ide/governance/status?root=${encodeURIComponent(state.currentRoot || '.')}`, {
                    signal: (typeof AbortSignal !== 'undefined' && AbortSignal.timeout) ? AbortSignal.timeout(2000) : undefined
                });
                if (stRes.ok) {
                    const stData = await stRes.json();
                    backendActive = Boolean(stData && stData.active_run && stData.active_run.id);
                }
            } catch (_) {}
            if (backendActive) {
                showGovNotice("⏳ Un run est déjà en cours — clique sur Stop pour l'interrompre.", true);
                return;
            }
            if (currentStreamReader) {
                try { currentStreamReader.cancel().catch(() => {}); } catch (_) {}
                currentStreamReader = null;
            }
            if (currentRunAbortController) {
                try { currentRunAbortController.abort(); } catch (_) {}
                currentRunAbortController = null;
            }
            runStateCtrl.setPhase('idle');
        }
        const rawText = agentPrompt.value.trim();
        const attachedImages = pendingAgentImages.slice();
        if (!rawText && attachedImages.length === 0) return;
        const text = rawText || "Analyse cette capture d'écran.";

        agentPrompt.value = '';
        pendingAgentImages = [];
        renderAgentImagePreview();
        runStateCtrl.stopMonitor();
        runStateCtrl.setPhase('running');
        const escArchBtn = document.getElementById('btn-agent-escalate-arch');
        const activePair = getGovLlmPair();
        if (escArchBtn && activePair && activePair.arch_model && activePair.real_model && activePair.arch_model !== activePair.real_model) {
            escArchBtn.style.display = 'inline-block';
            escArchBtn.disabled = false;
            escArchBtn.textContent = '🏛️ Architecte';
        }

        // Bulle utilisateur
        chatAutoScroll = true;
        const userBubble = document.createElement('div');
        userBubble.className = 'chat-bubble user';
        userBubble.style.cssText = `
            background: rgba(99, 102, 241, 0.15);
            border: 1px solid var(--accent-cyan);
            padding: 0.65rem 0.75rem;
            border-radius: 4px;
            font-size: 0.78rem;
            align-self: flex-end;
            max-width: 90%;
        `;
        userBubble.textContent = text;
        if (attachedImages.length > 0) {
            const imgsRow = document.createElement('div');
            imgsRow.style.cssText = 'display:flex; flex-wrap:wrap; gap:6px; margin-top:6px;';
            attachedImages.forEach((img) => {
                const thumb = document.createElement('img');
                thumb.src = img.dataUrl;
                thumb.style.cssText = 'max-height:110px; max-width:180px; border-radius:4px; border:1px solid rgba(56,189,248,0.4); object-fit:contain;';
                imgsRow.appendChild(thumb);
            });
            userBubble.appendChild(imgsRow);
        }
        chatStream.appendChild(userBubble);

        // Bulle réponse assistant
        const assistantBubble = document.createElement('div');
        assistantBubble.className = 'chat-bubble assistant';
        assistantBubble.style.cssText = `
            background: rgba(30, 41, 59, 0.5);
            border: 1px solid var(--border-subtle);
            padding: 0.75rem;
            border-radius: 4px;
            font-size: 0.78rem;
            line-height: 1.45;
            display: flex;
            flex-direction: column;
            gap: 0.5rem;
        `;
        assistantBubble.innerHTML = `<div style="display:flex;align-items:center;justify-content:space-between;gap:8px;color:var(--accent-cyan); font-weight:600;"><span>⚡ ${t('chat.thinking')} <span class="run-model-badge" style="display:none; font-size:0.66rem; font-weight:500; padding:1px 6px; border-radius:4px; background:rgba(56,189,248,0.12); border:1px solid rgba(56,189,248,0.3); color:#bae6fd; margin-left:4px;"></span></span><button class="btn-inline-stop" style="background:rgba(239,68,68,0.18);color:#f87171;border:1px solid rgba(239,68,68,0.4);border-radius:4px;padding:2px 8px;font-size:0.72rem;cursor:pointer;">⏹️ Stop</button></div>`;
        let lastBackendName = '';
        const runModelBadge = assistantBubble.querySelector('.run-model-badge');
        const inlineStopBtn = assistantBubble.querySelector('.btn-inline-stop');
        if (inlineStopBtn) {
            inlineStopBtn.addEventListener('click', () => {
                inlineStopBtn.disabled = true;
                inlineStopBtn.textContent = '⏹️ Arrêté';
                stopCurrentRun();
            });
        }
        const hbEl = document.createElement('div');
        hbEl.className = 'agent-heartbeat';
        hbEl.style.cssText = 'font-size:0.75rem; color:var(--text-muted); font-style:italic; margin-top:0.25rem;';
        hbEl.textContent = '⏳ En cours… (0s)';
        assistantBubble.appendChild(hbEl);
        const hbStart = Date.now();
        const hbTimer = setInterval(() => {
            if (!assistantBubble.isConnected) {
                clearInterval(hbTimer);
                return;
            }
            const sec = Math.floor((Date.now() - hbStart) / 1000);
            if (!hbEl.isConnected) {
                assistantBubble.appendChild(hbEl);
            }
            hbEl.textContent = `⏳ En cours… (${sec}s)`;
        }, 1000);

        const stepsDetails = document.createElement('details');
        stepsDetails.className = 'ide-run-steps';
        stepsDetails.open = true;
        stepsDetails.style.cssText = 'margin:2px 0; border:1px solid rgba(255,255,255,0.06); border-radius:4px; padding:4px 6px; background:rgba(6,14,32,0.45);';
        const stepsSummary = document.createElement('summary');
        stepsSummary.style.cssText = 'cursor:pointer; font-size:0.72rem; color:var(--text-muted); user-select:none;';
        stepsSummary.textContent = 'Journal d\'exécution (0 étape)';
        stepsDetails.appendChild(stepsSummary);
        let stepNodeCount = 0;
        let archivedStepCount = 0;
        function appendStepNode(el) {
            if (!stepsDetails.isConnected) assistantBubble.appendChild(stepsDetails);
            stepsDetails.appendChild(el);
            stepNodeCount++;
            while (stepsDetails.children.length > 41) {
                const first = stepsDetails.children[1];
                if (!first || first === el) break;
                first.remove();
                archivedStepCount++;
            }
            stepsSummary.textContent = archivedStepCount > 0
                ? `Journal d'exécution (${stepNodeCount} étapes, ${archivedStepCount} anciennes masquées)`
                : `Journal d'exécution (${stepNodeCount} étape${stepNodeCount > 1 ? 's' : ''})`;
        }

        chatStream.appendChild(assistantBubble);
        archiveOverflowBubbles();
        scheduleChatScroll();

        currentRunAbortController = new AbortController();
        let probeEl = document.createElement('div');
        probeEl.className = 'ide-probe-status';
        probeEl.style.cssText = 'font-size:0.71rem; color:var(--text-muted); font-family:var(--font-mono, monospace);';
        probeEl.textContent = '[SONDE] Envoi POST /api/ide/run/stream…';
        assistantBubble.appendChild(probeEl);
        scheduleChatScroll();

        // --- Streaming token buffer : 2 spans au maximum, texte borné, flush ~80 ms ---
        const MAX_LIVE_TOKENS = 6000;
        const tokState = {
            think: '',
            content: '',
            timer: null,
            box: null,
            thinkEl: null,
            contentEl: null,
            renderedThink: '',
            renderedContent: '',
            hasData: false,
        };
        const ensureTokenStreamBox = () => {
            if (tokState.box) return;
            const box = document.createElement('div');
            box.className = 'live-token-stream';
            box.style.cssText = 'font-size:0.82rem; line-height:1.45; margin:4px 0; padding:6px 8px; background:rgba(255,255,255,0.03); border-radius:4px; max-height:14em; overflow-y:auto; white-space:pre-wrap; overflow-wrap:anywhere; word-break:break-word; contain:content;';
            const thinkEl = document.createElement('span');
            thinkEl.className = 'tok-think';
            thinkEl.style.cssText = 'color:var(--text-muted); font-style:italic;';
            const contentEl = document.createElement('span');
            contentEl.className = 'tok-content';
            contentEl.style.cssText = 'color:var(--text-primary);';
            box.appendChild(thinkEl);
            box.appendChild(contentEl);
            assistantBubble.appendChild(box);
            tokState.box = box;
            tokState.thinkEl = thinkEl;
            tokState.contentEl = contentEl;
        };
        const flushTokenStream = () => {
            tokState.timer = null;
            if (!tokState.hasData) return;
            ensureTokenStreamBox();
            if (tokState.think !== tokState.renderedThink) {
                tokState.thinkEl.textContent = tokState.think;
                tokState.renderedThink = tokState.think;
            }
            if (tokState.content !== tokState.renderedContent) {
                tokState.contentEl.textContent = tokState.content;
                tokState.renderedContent = tokState.content;
            }
            if (chatAutoScroll && tokState.box) tokState.box.scrollTop = 1e9;
            scheduleChatScroll();
        };
        const appendToken = (isThink, text) => {
            if (!text) return;
            tokState.hasData = true;
            if (isThink) {
                tokState.think += text;
                if (tokState.think.length > MAX_LIVE_TOKENS) {
                    tokState.think = '… ' + tokState.think.slice(-(MAX_LIVE_TOKENS - 2));
                }
            } else {
                tokState.content += text;
                if (tokState.content.length > MAX_LIVE_TOKENS) {
                    tokState.content = '… ' + tokState.content.slice(-(MAX_LIVE_TOKENS - 2));
                }
            }
            if (!tokState.timer) tokState.timer = setTimeout(flushTokenStream, 80);
        };
        const discardTokenStream = (removeBox) => {
            if (tokState.timer) {
                clearTimeout(tokState.timer);
                tokState.timer = null;
            }
            tokState.think = '';
            tokState.content = '';
            tokState.renderedThink = '';
            tokState.renderedContent = '';
            tokState.hasData = false;
            if (removeBox && tokState.box) {
                tokState.box.remove();
                tokState.box = null;
                tokState.thinkEl = null;
                tokState.contentEl = null;
            }
        };

        try {
            // P5 : Résolution des @mentions de fichiers dans le prompt
            let enrichedPrompt = text;
            const mentionMatches = [...text.matchAll(/@([^\s@]+)/g)].map(m => m[1]);
            if (mentionMatches.length > 0) {
                const uniqueMentions = [...new Set(mentionMatches)];
                const attachedContexts = [];
                for (const mPath of uniqueMentions) {
                    try {
                        const fRes = await fetch(`/api/ide/file?path=${encodeURIComponent(mPath)}`, {
                            signal: (typeof AbortSignal !== 'undefined' && AbortSignal.timeout) ? AbortSignal.timeout(4000) : undefined
                        });
                        if (fRes.ok) {
                            const fData = await fRes.json();
                            if (fData.content !== undefined) {
                                attachedContexts.push(`\n--- Contenu de @${mPath} ---\n\`\`\`\n${fData.content.slice(0, 12000)}\n\`\`\``);
                            }
                        }
                    } catch (_) { }
                }
                if (attachedContexts.length > 0) {
                    enrichedPrompt = `${text}\n\n[Fichiers mentionnés]${attachedContexts.join('\n')}`;
                }
            }

            if (!state.copilotHistoryByRoot) state.copilotHistoryByRoot = {};
            const projKey = state.currentRoot || 'earnest_ide_workspace';
            const prevTurns = state.copilotHistoryByRoot[projKey] || [];
            if (prevTurns.length > 0) {
                const recent = prevTurns.slice(-4).map(t => `[${t.role === 'user' ? 'Utilisateur' : 'Copilote'}]: ${t.text.slice(0, 1200)}`).join('\n');
                enrichedPrompt = `[Contexte récent de la session Copilote sur ${projKey}]\n${recent}\n\n[Nouvelle demande utilisateur]\n${enrichedPrompt}`;
            }
            prevTurns.push({ role: 'user', text });
            state.copilotHistoryByRoot[projKey] = prevTurns.slice(-8);

            if (diagnosticsAbortController) {
                try { diagnosticsAbortController.abort(); } catch (_) {}
                diagnosticsAbortController = null;
            }
            const apiBase = window.__EARNEST_IDE_API__ || '';
            const streamUrl = `${apiBase}/api/ide/run/stream`;

            let fetchTimer = null;
            const res = await Promise.race([
                fetch(streamUrl, {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    signal: currentRunAbortController.signal,
                    body: JSON.stringify({
                        prompt: enrichedPrompt,
                        project: state.currentRoot || 'earnest_ide_workspace',
                        effort: chatEffortSel ? chatEffortSel.value : 'medium',
                        images: attachedImages.map(i => i.b64)
                    })
                }),
                new Promise((_, reject) => {
                    fetchTimer = setTimeout(() => reject(new Error('FETCH_CONNECT_TIMEOUT')), 10000);
                })
            ]).finally(() => {
                if (fetchTimer) clearTimeout(fetchTimer);
            });
            if (probeEl && probeEl.isConnected) {
                probeEl.textContent = `[SONDE] Flux SSE ouvert (HTTP ${res.status}), attente du moteur…`;
            }

            if (!res.ok) {
                throw new Error(`HTTP ${res.status}`);
            }

            const reader = res.body.getReader();
            currentStreamReader = reader;
            const decoder = new TextDecoder('utf-8');
            let buffer = '';
            let streamEnded = false;
            let lastYieldAt = performance.now();
            const SSE_READ_TIMEOUT_MS = 25000;

            while (true) {
                let readTimer = null;
                const readResult = await Promise.race([
                    reader.read(),
                    new Promise((_, reject) => {
                        readTimer = setTimeout(() => reject(new Error('SSE_STALLED_TIMEOUT')), SSE_READ_TIMEOUT_MS);
                    })
                ]).finally(() => {
                    if (readTimer) clearTimeout(readTimer);
                });
                const { done, value } = readResult;
                if (value) {
                    buffer += decoder.decode(value, { stream: !done });
                } else if (done) {
                    buffer += decoder.decode();
                }

                // Normaliser les fins de ligne (proxys/serveurs en \r\n) et borner la mémoire
                if (buffer.indexOf('\r') !== -1) {
                    buffer = buffer.replace(/\r\n/g, '\n').replace(/\r/g, '\n');
                }
                if (buffer.length > 4 * 1024 * 1024) {
                    buffer = buffer.slice(-1024 * 1024);
                }

                const lines = buffer.split('\n\n');
                if (done) {
                    buffer = '';
                } else {
                    buffer = lines.pop() || ''; // Conserver le reliquat
                }

                for (const chunk of lines) {
                    // Laisser respirer la boucle d'événements (rendu, clics, fetch de l'arbre)
                    if (performance.now() - lastYieldAt > 12) {
                        await new Promise((resolve) => setTimeout(resolve, 0));
                        lastYieldAt = performance.now();
                    }
                    if (!chunk || !chunk.trim()) continue;
                    const rawLines = chunk.split('\n');
                    let eventType = '';
                    const dataParts = [];
                    for (const rawLine of rawLines) {
                        if (rawLine.startsWith('event:')) {
                            eventType = rawLine.slice(6).trim();
                        } else if (rawLine.startsWith('data:')) {
                            let part = rawLine.slice(5);
                            if (part.startsWith(' ')) part = part.slice(1);
                            dataParts.push(part);
                        }
                    }
                    if (dataParts.length === 0) continue;
                    try {
                        const payload = JSON.parse(dataParts.join('\n'));
                        if (probeEl && eventType !== 'init') {
                            probeEl.remove();
                            probeEl = null;
                        }
                        if (eventType === 'heartbeat') {
                            let hb = assistantBubble.querySelector('.ide-live-heartbeat');
                            if (!hb) {
                                hb = document.createElement('div');
                                hb.className = 'ide-live-heartbeat';
                                hb.style.cssText = 'margin:4px 0;padding:3px 8px;border-radius:4px;background:rgba(56,189,248,0.08);border:1px solid rgba(56,189,248,0.25);color:#7dd3fc;font-size:0.72rem;display:flex;justify-content:space-between;align-items:center;';
                            }
                            const phaseTxt = payload.phase || '⏳ En cours…';
                            const stepTxt = payload.step ? `étape ${payload.step}` : 'démarrage';
                            const elapsedTxt = typeof payload.elapsed_s === 'number' ? `${payload.elapsed_s}s` : '';
                            hb.textContent = `${phaseTxt} (${stepTxt}${elapsedTxt ? ` · ${elapsedTxt}` : ''})`;
                            if (hb.parentElement !== assistantBubble || assistantBubble.lastElementChild !== hb) {
                                assistantBubble.appendChild(hb);
                            }
                            scheduleChatScroll();
                            continue;
                        }
                        if (eventType === 'plan_update') {
                            let planBox = assistantBubble.querySelector('.ide-plan-panel');
                            if (!planBox) {
                                planBox = document.createElement('div');
                                planBox.className = 'ide-plan-panel';
                                planBox.style.cssText = 'margin:6px 0;padding:8px 10px;background:rgba(99,102,241,0.08);border:1px solid rgba(99,102,241,0.3);border-radius:6px;font-size:0.78rem;';
                                assistantBubble.appendChild(planBox);
                            }
                            const icons = { pending: '⏳', in_progress: '🔄', done: '✅', failed: '❌', skipped: '⏭️' };
                            const rows = (payload.steps || []).map(s =>
                                `<div style="display:flex;gap:6px;align-items:center;"><span>${icons[s.status] || '⏳'}</span><span style="${s.status === 'done' ? 'text-decoration:line-through;opacity:0.7;' : ''}">${escapeHtml(s.title)}</span></div>`
                            ).join('');
                            const planTitle = window.t ? window.t('run.plan_title') : '📋 Plan d\'exécution';
                            planBox.innerHTML = `<div style="display:flex;justify-content:space-between;font-weight:600;margin-bottom:4px;"><span>${escapeHtml(planTitle)}</span><span>${payload.done_count || 0}/${payload.total_count || 0}</span></div>${rows}${payload.note ? `<div style="margin-top:4px;color:var(--text-muted);font-size:0.72rem;">${escapeHtml(payload.note)}</div>` : ''}`;
                            scheduleChatScroll();
                            continue;
                        }
                        if (eventType === 'ask_user') {
                            const askBox = document.createElement('div');
                            askBox.className = 'ide-ask-user-box';
                            askBox.style.cssText = 'margin:8px 0;padding:10px;background:rgba(14,165,233,0.1);border:1px solid #38bdf8;border-radius:6px;font-size:0.82rem;';
                            const qid = payload.question_id || '';
                            const askTitle = window.t ? window.t('run.ask_user_title') : '💬 L\'agent demande une précision';
                            const askPlaceholder = window.t ? window.t('run.ask_user_placeholder') : 'Votre réponse...';
                            const askSend = window.t ? window.t('run.ask_user_send') : 'Envoyer';
                            const askSent = window.t ? window.t('run.ask_user_sent') : '💬 Réponse envoyée :';
                            askBox.innerHTML = `<div style="font-weight:700;color:#38bdf8;margin-bottom:4px;">${escapeHtml(askTitle)}</div>${payload.context ? `<div style="font-size:0.74rem;color:var(--text-muted);margin-bottom:4px;">${escapeHtml(payload.context)}</div>` : ''}<div style="margin-bottom:6px;white-space:pre-wrap;">${escapeHtml(payload.question || '')}</div><div class="ide-ask-opts" style="display:flex;flex-wrap:wrap;gap:6px;margin-bottom:6px;"></div><div style="display:flex;gap:6px;"><input type="text" class="ide-ask-input" placeholder="${escapeHtml(askPlaceholder)}" style="flex:1;background:rgba(0,0,0,0.35);border:1px solid var(--border-subtle);border-radius:4px;color:var(--text-primary);padding:4px 8px;font-size:0.8rem;" /><button class="ide-ask-send" style="padding:4px 10px;border-radius:4px;background:#0284c7;color:#fff;border:none;cursor:pointer;font-size:0.78rem;">${escapeHtml(askSend)}</button></div>`;
                            const submitAns = async (val) => {
                                const ans = (val !== undefined ? val : askBox.querySelector('.ide-ask-input').value).trim();
                                if (!ans) return;
                                askBox.innerHTML = `<div style="color:#38bdf8;font-size:0.78rem;">${escapeHtml(askSent)} <strong>${escapeHtml(ans)}</strong></div>`;
                                await fetch('/api/ide/run/answer', {
                                    method: 'POST',
                                    headers: {'Content-Type': 'application/json'},
                                    body: JSON.stringify({ question_id: qid, answer: ans })
                                });
                            };
                            const optsDiv = askBox.querySelector('.ide-ask-opts');
                            (payload.options || []).forEach(opt => {
                                const b = document.createElement('button');
                                b.textContent = opt;
                                b.style.cssText = 'padding:3px 8px;border-radius:4px;background:rgba(255,255,255,0.08);border:1px solid var(--border-subtle);color:var(--text-primary);cursor:pointer;font-size:0.75rem;';
                                b.addEventListener('click', () => submitAns(opt));
                                optsDiv.appendChild(b);
                            });
                            askBox.querySelector('.ide-ask-send').addEventListener('click', () => submitAns());
                            askBox.querySelector('.ide-ask-input').addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); submitAns(); } });
                            assistantBubble.appendChild(askBox);
                            scheduleChatScroll();
                            continue;
                        }
                        if (payload.backend && payload.backend !== lastBackendName) {
                            lastBackendName = payload.backend;
                            const modelBadge = document.getElementById('status-active-model');
                            if (modelBadge) modelBadge.textContent = `Modèle : ${payload.backend}`;
                            if (runModelBadge) {
                                runModelBadge.textContent = payload.backend;
                                runModelBadge.style.display = 'inline-block';
                            }
                        }

                        // Streaming token : simple accumulation JS + flush DOM ~80 ms (texte borné)
                        if (payload.step_type === 'token') {
                            appendToken(payload.tool_name === 'thinking', payload.payload || '');
                            continue;
                        }

                        // Événement d'exécution d'outil ou étape de pensée
                        if (payload.step_type === 'thought') {
                            discardTokenStream(true);
                            const oldHb = assistantBubble.querySelector('.ide-live-heartbeat');
                            if (oldHb) oldHb.remove();
                            const thoughtDiv = document.createElement('div');
                            thoughtDiv.classList.add('thought-block');
                            thoughtDiv.style.color = 'var(--text-muted)';
                            thoughtDiv.style.fontStyle = 'italic';
                            const rawThought = `💭 ${payload.payload || ''}`;
                            const contentEl = document.createElement('div');
                            contentEl.style.cssText = 'white-space:pre-wrap; word-break:break-word; font-size:0.76rem; line-height:1.4;';
                            const isLongThought = rawThought.split('\n').length > 8 || rawThought.length > 600;
                            const previewThought = rawThought.length > 700 ? rawThought.slice(0, 700) + '\n…' : rawThought;
                            contentEl.textContent = previewThought;
                            thoughtDiv.appendChild(contentEl);

                            if (isLongThought) {
                                contentEl.style.maxHeight = '10em';
                                contentEl.style.overflow = 'hidden';
                                const toggleBtn = document.createElement('button');
                                toggleBtn.textContent = '+ Voir plus';
                                toggleBtn.style.cssText = 'background:none; border:1px solid var(--border-subtle); color:var(--accent-cyan); font-size:0.72rem; padding:2px 8px; border-radius:4px; cursor:pointer; margin-top:4px;';
                                let fullRendered = false;
                                toggleBtn.addEventListener('click', () => {
                                    const expanded = contentEl.style.maxHeight === 'none';
                                    if (!expanded && !fullRendered) {
                                        contentEl.className = 'markdown-body';
                                        contentEl.innerHTML = renderSafeMarkdown(rawThought);
                                        fullRendered = true;
                                    }
                                    contentEl.style.maxHeight = expanded ? '10em' : 'none';
                                    toggleBtn.textContent = expanded ? '+ Voir plus' : '- Réduire';
                                });
                                thoughtDiv.appendChild(toggleBtn);
                            }
                            appendStepNode(thoughtDiv);
                        } else if (payload.step_type === 'tool_call' || payload.step_type === 'action') {
                            discardTokenStream(true);
                            const oldHb = assistantBubble.querySelector('.ide-live-heartbeat');
                            if (oldHb) oldHb.remove();
                            const actionDiv = document.createElement('div');
                            actionDiv.style.cssText = 'color:#fde68a; font-weight:500; font-size:0.8rem; padding:4px 8px; background:rgba(253,230,138,0.06); border-left:2px solid rgba(253,230,138,0.35); border-radius:3px;';
                            const rawAction = `⚙️ Outil : ${payload.tool_name} (${payload.payload || ''})`;
                            const actionText = document.createElement('div');
                            actionText.textContent = rawAction;
                            actionDiv.appendChild(actionText);

                            if (rawAction.length > 220 || rawAction.split('\n').length > 3) {
                                actionText.style.maxHeight = '4.5em';
                                actionText.style.overflow = 'hidden';
                                const toggleBtn = document.createElement('button');
                                toggleBtn.textContent = '+ Voir plus';
                                toggleBtn.style.cssText = 'background:none; border:1px solid rgba(253,230,138,0.3); color:#fde68a; font-size:0.7rem; padding:1px 7px; border-radius:4px; cursor:pointer; margin-top:4px;';
                                toggleBtn.addEventListener('click', () => {
                                    const expanded = actionText.style.maxHeight === 'none';
                                    actionText.style.maxHeight = expanded ? '4.5em' : 'none';
                                    toggleBtn.textContent = expanded ? '+ Voir plus' : '- Réduire';
                                });
                                actionDiv.appendChild(toggleBtn);
                            }
                            appendStepNode(actionDiv);
                        } else if (payload.step_type === 'tool_output') {
                            // Interception des interruptions d'approbation asynchrone (Contrainte 5)
                            try {
                                const outObj = JSON.parse(payload.payload);
                                if (outObj.architect_advice && typeof outObj.architect_advice === 'string' && outObj.architect_advice.trim()) {
                                    const archBox = document.createElement('div');
                                    archBox.className = 'ide-architect-advice';
                                    archBox.style.cssText = 'margin:6px 0; padding:8px 10px; background:rgba(56,189,248,0.08); border-left:3px solid #38bdf8; border-radius:4px; font-size:0.78rem;';
                                    archBox.innerHTML = `<div style="color:#38bdf8; font-weight:700; margin-bottom:4px;">🏛️ Avis Architecte (${escapeHtml(payload.tool_name || 'outil')})</div><div class="markdown-body">${renderSafeMarkdown(outObj.architect_advice)}</div>`;
                                    stepsDetails.insertAdjacentElement('beforebegin', archBox);
                                    scheduleChatScroll();
                                }
                                if (outObj.merged_to_workspace) {
                                    if (typeof scheduleTreeReload === 'function') scheduleTreeReload();
                                    refreshGovernanceStatus().catch(() => {});
                                }
                                if (outObj.status === 'awaiting_approval') {
                                    if (outObj.action === 'architecture_review') {
                                        if (typeof scheduleTreeReload === 'function') scheduleTreeReload();
                                        openGovernanceApproval({
                                            type: 'architecture_review',
                                            summary: outObj.summary,
                                            invariants_hash: outObj.invariants_hash
                                        });
                                    } else if (outObj.action === 'contract_mutation') {
                                        openGovernanceApproval({
                                            type: 'contract_mutation',
                                            target_contract_id: outObj.target_contract_id,
                                            reason: outObj.reason,
                                            diff: outObj.diff,
                                            updated_probes: outObj.updated_probes,
                                            architect_opinion: outObj.architect_opinion || null
                                        });
                                    } else if (outObj.action === 'shell_guard_blocked') {
                                        openGovernanceApproval({
                                            type: 'shell_guard_blocked',
                                            kind: outObj.kind,
                                            full_command: outObj.full_command,
                                            command_name: outObj.command_name,
                                            reason: outObj.reason,
                                            suggestion: outObj.suggestion,
                                            workspace: outObj.workspace
                                        });
                                    } else if (outObj.action === 'mode1_delegate') {
                                        openGovernanceApproval({
                                            type: 'mode1_delegate',
                                            brief: outObj.brief,
                                            target_files: outObj.target_files,
                                            verification_cmd: outObj.verification_cmd,
                                            worker_model: outObj.worker_model
                                        });
                                    }
                                }
                            } catch (_) { }
                        } else if (eventType === 'completed' || payload.status === 'completed' || payload.status === 'success' || (payload.status && payload.status.startsWith('awaiting_approval'))) {
                            // Réponse finale terminée ou interrompue pour approbation
                            discardTokenStream(true);
                            const oldHb = assistantBubble.querySelector('.ide-live-heartbeat');
                            if (oldHb) oldHb.remove();
                            const finalAnswer = document.createElement('div');
                            finalAnswer.className = 'markdown-body';
                            finalAnswer.style.color = 'var(--text-primary)';
                            const ansText = payload.answer || 'Tâche terminée avec succès.';
                            const isRawGovJson = ansText.trim().startsWith('{"action":');
                            if (!isRawGovJson && state.copilotHistoryByRoot && state.copilotHistoryByRoot[projKey]) {
                                state.copilotHistoryByRoot[projKey].push({ role: 'assistant', text: ansText });
                                state.copilotHistoryByRoot[projKey] = state.copilotHistoryByRoot[projKey].slice(-8);
                            }
                            finalAnswer.innerHTML = renderSafeMarkdown(ansText);
                            renderMermaidInContainer(finalAnswer);
                            assistantBubble.appendChild(finalAnswer);

                            const metaDiv = document.createElement('div');
                            metaDiv.style.cssText = 'display:flex; align-items:center; justify-content:space-between; flex-wrap:wrap; gap:6px; font-size:0.68rem; color:var(--text-muted); margin-top:4px; border-top:1px solid rgba(255,255,255,0.05); padding-top:4px;';
                            const usedModel = payload.backend || lastBackendName || (chatModelSel ? chatModelSel.value : '');
                            if (runModelBadge && usedModel) {
                                runModelBadge.textContent = usedModel;
                                runModelBadge.style.display = 'inline-block';
                            }
                            const fmtDur = (ms) => {
                                const t = Math.max(0, Math.round(Number(ms || 0) / 1000));
                                const h = Math.floor(t / 3600);
                                const m = Math.floor((t % 3600) / 60);
                                const s = t % 60;
                                if (h > 0) return `${h}h ${String(m).padStart(2, '0')}m ${String(s).padStart(2, '0')}s`;
                                if (m > 0) return `${m}m ${String(s).padStart(2, '0')}s`;
                                return `${s}s`;
                            };
                            const durStr = fmtDur(payload.duration_ms);
                            const locTok = Number(payload.local_tokens || 0);
                            const cldTok = Number(payload.cloud_tokens || 0);
                            let statsText = '';
                            if (locTok > 0 && cldTok > 0) {
                                statsText = `Durée: ${durStr} • Locaux (0 €): ${locTok.toLocaleString()} • Cloud: ${cldTok.toLocaleString()}`;
                            } else if (locTok > 0) {
                                statsText = `Durée: ${durStr} • Locaux (0 €): ${locTok.toLocaleString()}`;
                            } else {
                                statsText = `Durée: ${durStr} • Tokens: ${payload.tokens}`;
                            }
                            const metaText = document.createElement('span');
                            metaText.textContent = usedModel ? `Modèle: ${usedModel} • ${statsText}` : statsText;
                            const copyBtn = document.createElement('button');
                            copyBtn.type = 'button';
                            copyBtn.textContent = '📋 Copier résumé';
                            copyBtn.style.cssText = 'background:rgba(255,255,255,0.05); border:1px solid var(--border-subtle); color:#cbd5e1; border-radius:4px; padding:1px 7px; font-size:0.66rem; cursor:pointer;';
                            copyBtn.addEventListener('click', async () => {
                                const day = new Date().toISOString().slice(0, 10);
                                const firstLine = text.split('\n')[0].slice(0, 140);
                                const md = [
                                    `### Run \`${payload.run_id || 'local'}\` (${day})`,
                                    `- **Workspace**: \`${projKey}\``,
                                    `- **Modèle**: \`${usedModel || 'n/a'}\``,
                                    `- **Métriques**: ${statsText}`,
                                    `- **Prompt**: ${firstLine}`,
                                    `- **Résumé**:`,
                                    ansText.split('\n').slice(0, 12).map(l => `  ${l}`).join('\n')
                                ].join('\n');
                                try {
                                    await navigator.clipboard.writeText(md);
                                    copyBtn.textContent = '✓ Copié !';
                                    setTimeout(() => { copyBtn.textContent = '📋 Copier résumé'; }, 2000);
                                } catch (_) {}
                            });
                            metaDiv.appendChild(metaText);
                            metaDiv.appendChild(copyBtn);
                            assistantBubble.appendChild(metaDiv);

                            if (stepNodeCount > 8) {
                                stepsDetails.open = false;
                            }
                            streamEnded = true;
                            // Actualiser les vues au cas où des fichiers ont été modifiés
                            refreshGitStatus();
                            refreshDiagnostics();
                            scheduleTreeReload(120);
                            if (typeof refreshGovernanceStatus === 'function') refreshGovernanceStatus();
                        } else if (eventType === 'error' || payload.error) {
                            const oldHb = assistantBubble.querySelector('.ide-live-heartbeat');
                            if (oldHb) oldHb.remove();
                            const errDiv = document.createElement('div');
                            errDiv.style.color = 'var(--accent-rose)';
                            errDiv.textContent = `⚠️ Erreur : ${payload.error || 'Erreur inconnue'}`;
                            assistantBubble.appendChild(errDiv);
                            if (stepNodeCount > 8) {
                                stepsDetails.open = false;
                            }
                            streamEnded = true;
                        }
                    } catch (e) { }
                    scheduleChatScroll();
                }
                if (streamEnded || done) break;
            }
        } catch (err) {
            if (err && err.message === 'FETCH_CONNECT_TIMEOUT') {
                if (currentRunAbortController) {
                    try { currentRunAbortController.abort(); } catch (_) {}
                }
                const pEl = probeEl;
                if (pEl) {
                    pEl.remove();
                    probeEl = null;
                }
                const timeoutDiv = document.createElement('div');
                timeoutDiv.style.cssText = 'color:var(--accent-rose); font-size:0.78rem; margin-top:0.4rem;';
                timeoutDiv.textContent = '❌ Timeout connexion /api/ide/run/stream (10s) — le serveur ou le pool HTTP WebView2 ne répond pas.';
                assistantBubble.appendChild(timeoutDiv);
            } else if (err && err.message === 'SSE_STALLED_TIMEOUT') {
                if (currentRunAbortController) {
                    try { currentRunAbortController.abort(); } catch (_) {}
                }
                const oldHb = assistantBubble.querySelector('.ide-live-heartbeat');
                if (oldHb) oldHb.remove();
                const stallDiv = document.createElement('div');
                stallDiv.style.cssText = 'color:#fbbf24; font-size:0.78rem; margin-top:0.4rem;';
                stallDiv.textContent = '⚠️ Flux SSE interrompu (aucun signal depuis 25s). Vérification en arrière-plan activée — tu peux relancer sans rafraîchir.';
                assistantBubble.appendChild(stallDiv);
                refreshGovernanceStatus();
            } else if (err && err.name === 'AbortError') {
                if (stepNodeCount > 4) stepsDetails.open = false;
                const abortDiv = document.createElement('div');
                abortDiv.style.cssText = 'color:#fbbf24; font-size:0.78rem; margin-top:0.4rem;';
                abortDiv.textContent = '⏹️ Run interrompu par l\'utilisateur.';
                assistantBubble.appendChild(abortDiv);
            } else {
                assistantBubble.innerHTML = `<div style="color:var(--accent-rose);">❌ Erreur d'exécution Copilote: ${escapeHtml(err.message)}</div>`;
            }
        } finally {
            if (tokState.timer) {
                clearTimeout(tokState.timer);
                tokState.timer = null;
            }
            if (tokState.hasData) {
                try { flushTokenStream(); } catch (_) { }
            }
            if (currentStreamReader) {
                try { currentStreamReader.cancel().catch(() => { }); } catch (_) { }
                currentStreamReader = null;
            }
            currentRunAbortController = null;
            clearInterval(hbTimer);
            hbEl.remove();
            runStateCtrl.setPhase('idle');
            if (_treeReloadPending) {
                _treeReloadPending = false;
                scheduleTreeReload(120);
            }
        }
    }

    if (btnAgentSend) {
        btnAgentSend.addEventListener('click', executeAgentPrompt);
    }
    const btnEscalateArch = document.getElementById('btn-agent-escalate-arch');
    if (btnEscalateArch) {
        btnEscalateArch.addEventListener('click', async () => {
            btnEscalateArch.disabled = true;
            btnEscalateArch.textContent = '🏛️ Demandé...';
            try {
                await fetch('/api/ide/run/escalate_architect', {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify({})
                });
            } catch (_) {}
        });
    }
    if (agentPrompt) {
        let mentionPopup = null;
        function closeMentionPopup() {
            if (mentionPopup) {
                mentionPopup.remove();
                mentionPopup = null;
            }
        }

        function attachImageFiles(files) {
            Array.from(files || []).forEach((file) => {
                if (!file || !file.type || !file.type.startsWith('image/') || pendingAgentImages.length >= 4) return;
                const reader = new FileReader();
                reader.onload = () => {
                    const dataUrl = typeof reader.result === 'string' ? reader.result : '';
                    const comma = dataUrl.indexOf(',');
                    if (comma === -1) return;
                    const b64 = dataUrl.slice(comma + 1);
                    if (!b64 || pendingAgentImages.length >= 4) return;
                    pendingAgentImages.push({ dataUrl, b64 });
                    renderAgentImagePreview();
                };
                reader.readAsDataURL(file);
            });
        }

        agentPrompt.addEventListener('paste', (e) => {
            const items = e.clipboardData && e.clipboardData.items ? Array.from(e.clipboardData.items) : [];
            const files = items.filter(it => it.type && it.type.startsWith('image/')).map(it => it.getAsFile()).filter(Boolean);
            if (files.length === 0) return;
            e.preventDefault();
            attachImageFiles(files);
        });

        const inputBox = agentPrompt.closest('.agent-input-box') || agentPrompt;
        inputBox.addEventListener('dragover', (e) => {
            if (e.dataTransfer && Array.from(e.dataTransfer.types || []).includes('Files')) {
                e.preventDefault();
                inputBox.style.outline = '1px dashed var(--accent-cyan)';
            }
        });
        inputBox.addEventListener('dragleave', () => { inputBox.style.outline = ''; });
        inputBox.addEventListener('drop', (e) => {
            inputBox.style.outline = '';
            const files = e.dataTransfer && e.dataTransfer.files ? Array.from(e.dataTransfer.files).filter(f => f.type && f.type.startsWith('image/')) : [];
            if (files.length === 0) return;
            e.preventDefault();
            attachImageFiles(files);
        });

        const btnAttach = document.getElementById('btn-agent-attach');
        const fileAttachInput = document.getElementById('agent-image-file');
        if (btnAttach && fileAttachInput) {
            btnAttach.addEventListener('click', () => fileAttachInput.click());
            fileAttachInput.addEventListener('change', () => {
                attachImageFiles(fileAttachInput.files);
                fileAttachInput.value = '';
            });
        }

        const btnPreview = document.getElementById('btn-ide-preview');
        const previewModal = document.getElementById('ide-preview-modal');
        const previewFrame = document.getElementById('ide-preview-frame');
        const previewUrlEl = document.getElementById('ide-preview-url');
        const previewExtLink = document.getElementById('btn-ide-preview-ext');
        const btnPreviewReload = document.getElementById('btn-ide-preview-reload');
        const btnPreviewStop = document.getElementById('btn-ide-preview-stop');
        if (btnPreview && previewModal && previewFrame) {
            let previewAbort = null;
            const stopAndClosePreview = async () => {
                if (previewAbort) {
                    previewAbort.abort();
                    previewAbort = null;
                }
                previewModal.style.display = 'none';
                previewFrame.src = 'about:blank';
                btnPreview.disabled = false;
                btnPreview.textContent = '🌐 Preview';
                try {
                    await fetch('/api/ide/preview/stop', {
                        method: 'POST',
                        headers: { 'Content-Type': 'application/json' },
                        body: '{}'
                    });
                } catch (_) {}
            };

            btnPreview.addEventListener('click', async () => {
                if (previewAbort) previewAbort.abort();
                const controller = new AbortController();
                previewAbort = controller;
                const timer = setTimeout(() => controller.abort(), 8000);
                btnPreview.disabled = true;
                btnPreview.textContent = '⏳... (Échap)';
                try {
                    const res = await fetch('/api/ide/preview/start', {
                        method: 'POST',
                        headers: { 'Content-Type': 'application/json' },
                        body: JSON.stringify({ root: state.currentRoot || '.' }),
                        signal: controller.signal
                    });
                    const data = await res.json();
                    if (!res.ok || data.status === 'error') {
                        alert(data.error || 'Impossible de lancer la preview.');
                    } else {
                        if (previewUrlEl) previewUrlEl.textContent = `${data.url} (${data.cmd})`;
                        if (previewExtLink) previewExtLink.href = data.url;
                        previewFrame.src = data.url;
                        previewModal.style.display = 'flex';
                    }
                } catch (err) {
                    if (err.name === 'AbortError') {
                        fetch('/api/ide/preview/stop', {
                            method: 'POST',
                            headers: { 'Content-Type': 'application/json' },
                            body: '{}'
                        }).catch(() => {});
                        alert('Preview annulée ou délai dépassé (8s).');
                    } else {
                        alert('Erreur preview : ' + err.message);
                    }
                } finally {
                    clearTimeout(timer);
                    if (previewAbort === controller) previewAbort = null;
                    btnPreview.disabled = false;
                    btnPreview.textContent = '🌐 Preview';
                }
            });
            if (btnPreviewReload) {
                btnPreviewReload.addEventListener('click', () => {
                    if (previewFrame.src && previewFrame.src !== 'about:blank') previewFrame.src = previewFrame.src;
                });
            }
            if (btnPreviewStop) {
                btnPreviewStop.addEventListener('click', stopAndClosePreview);
            }
            window.addEventListener('keydown', (e) => {
                if (e.key === 'Escape' && (previewAbort || previewModal.style.display === 'flex')) {
                    stopAndClosePreview();
                }
            });
        }

        agentPrompt.addEventListener('input', () => {
            const val = agentPrompt.value;
            const cursor = agentPrompt.selectionStart || val.length;
            const before = val.slice(0, cursor);
            const match = before.match(/@([^\s@]*)$/);
            if (!match) return closeMentionPopup();

            const query = match[1].toLowerCase();
            const matches = (state.allProjectFiles || [])
                .filter(f => f.path.toLowerCase().includes(query))
                .slice(0, 8);

            if (matches.length === 0) return closeMentionPopup();

            closeMentionPopup();
            mentionPopup = document.createElement('div');
            mentionPopup.id = 'agent-mention-popup';
            const rect = agentPrompt.getBoundingClientRect();
            mentionPopup.style.cssText = `
                position: fixed; left: ${rect.left}px; bottom: ${window.innerHeight - rect.top + 6}px;
                width: ${Math.max(rect.width, 280)}px; max-height: 220px; overflow-y: auto;
                background: #161b22; border: 1px solid var(--accent-cyan); border-radius: 6px;
                box-shadow: 0 8px 24px rgba(0,0,0,0.5); z-index: 9999; font-size: 0.75rem;
            `;
            matches.forEach(f => {
                const item = document.createElement('div');
                item.style.cssText = 'padding: 6px 10px; cursor: pointer; color: var(--text-primary); border-bottom: 1px solid rgba(255,255,255,0.04);';
                item.textContent = `📄 ${f.path.replace(/\\/g, '/')}`;
                item.addEventListener('mouseenter', () => item.style.background = 'rgba(99,102,241,0.2)');
                item.addEventListener('mouseleave', () => item.style.background = 'transparent');
                item.addEventListener('mousedown', (ev) => {
                    ev.preventDefault();
                    const cleanPath = f.path.replace(/\\/g, '/');
                    const prefix = before.slice(0, match.index);
                    const suffix = val.slice(cursor);
                    agentPrompt.value = `${prefix}@${cleanPath} ${suffix}`;
                    closeMentionPopup();
                    agentPrompt.focus();
                });
                mentionPopup.appendChild(item);
            });
            document.body.appendChild(mentionPopup);
        });

        agentPrompt.addEventListener('keydown', (e) => {
            if (e.key === 'Escape') {
                closeMentionPopup();
                return;
            }
            if (e.key === 'Enter' && !e.shiftKey) {
                e.preventDefault();
                closeMentionPopup();
                executeAgentPrompt();
            }
        });
    }
    const btnToggleHistory = document.getElementById('btn-toggle-history');
    const agentHistoryPane = document.getElementById('agent-history-pane');

    if (agentHistoryPane) {
        document.addEventListener('click', (e) => {
            if (agentHistoryPane.style.display !== 'none'
                && !agentHistoryPane.contains(e.target)
                && (!btnToggleHistory || !btnToggleHistory.contains(e.target))) {
                agentHistoryPane.style.display = 'none';
            }
        });
        document.addEventListener('keydown', (e) => {
            if (e.key === 'Escape' && agentHistoryPane.style.display !== 'none') {
                agentHistoryPane.style.display = 'none';
            }
        });
    }

    async function loadAgentHistory() {
        if (!agentHistoryPane) return;
        agentHistoryPane.innerHTML = '<div style="color:var(--text-muted); padding:0.25rem;">Chargement historique...</div>';
        try {
            const projKey = encodeURIComponent(state.currentRoot || state.currentProjectName || 'earnest_ide_workspace');
            const [res, cpRes] = await Promise.all([
                fetch(`/api/ide/history?project=${projKey}`),
                fetch('/api/ide/checkpoints').catch(() => null),
            ]);
            const runs = await res.json();
            const cpJson = cpRes && cpRes.ok ? await cpRes.json() : { checkpoints: [] };
            const checkpointSet = new Set(cpJson.checkpoints || []);
            agentHistoryPane.innerHTML = '';

            if (!runs || runs.length === 0) {
                agentHistoryPane.innerHTML = `<div style="color:var(--text-muted); padding:0.25rem;">${t('history.empty')}</div>`;
                return;
            }

            runs.forEach(r => {
                const item = document.createElement('div');
                item.className = 'palette-item';
                item.style.cssText = 'padding: 0.35rem 0.5rem; border-radius: 4px; font-size: 0.72rem; cursor: pointer; display: flex; justify-content: space-between; align-items: center; gap: 6px;';
                const hasCp = checkpointSet.has(r.id);
                item.innerHTML = `
                    <div style="flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;">
                        <span style="color: var(--accent-cyan); font-weight: 600;">[${r.status}]</span> ${escapeHtml(r.prompt)}
                    </div>
                    ${hasCp ? `<button class="btn-restore-cp" title="Restaurer le workspace tel qu'il était avant ce run" style="background: rgba(245,158,11,0.14); border: 1px solid rgba(245,158,11,0.4); color: #fbbf24; border-radius: 4px; padding: 1px 6px; font-size: 0.65rem; cursor: pointer; flex-shrink: 0;">⏪ Restaurer</button>` : ''}
                    <span style="color: var(--text-muted); font-size: 0.65rem; flex-shrink: 0;">${r.created_at || ''}</span>
                `;
                if (hasCp) {
                    const restoreBtn = item.querySelector('.btn-restore-cp');
                    restoreBtn.addEventListener('click', async (ev) => {
                        ev.stopPropagation();
                        if (!confirm(`Restaurer le workspace à l'état d'avant le run ${r.id} ?`)) return;
                        restoreBtn.disabled = true;
                        restoreBtn.textContent = '⏳...';
                        try {
                            const rRes = await fetch('/api/ide/checkpoint/restore', {
                                method: 'POST',
                                headers: { 'Content-Type': 'application/json' },
                                body: JSON.stringify({ run_id: r.id })
                            });
                            const rData = await rRes.json();
                            if (rData.status === 'restored') {
                                appendChatBubble('system', `⏪ Workspace restauré au checkpoint d'avant ${r.id} (${rData.commit.slice(0, 8)}).`);
                                if (typeof loadFileTree === 'function') loadFileTree();
                                if (state.activeFile && typeof openFile === 'function') openFile(state.activeFile);
                            } else {
                                alert('Erreur restauration: ' + (rData.error || 'inconnue'));
                            }
                        } catch (err) {
                            alert('Erreur réseau restauration: ' + err.message);
                        } finally {
                            restoreBtn.disabled = false;
                            restoreBtn.textContent = '⏪ Restaurer';
                        }
                    });
                }
                item.addEventListener('click', async () => {
                    await restoreRunTraces(r.id, r.prompt);
                    agentHistoryPane.style.display = 'none';
                });
                agentHistoryPane.appendChild(item);
            });
        } catch (e) {
            agentHistoryPane.innerHTML = `<div style="color:var(--accent-rose); font-size:0.7rem;">Erreur historique: ${e.message}</div>`;
        }
    }

    async function restoreRunTraces(runId, promptText) {
        try {
            const res = await fetch(`/api/ide/run_detail?run_id=${encodeURIComponent(runId)}`);
            const data = await res.json();
            chatStream.innerHTML = '';

            // 1. Bulle prompt restaurée
            const userBubble = document.createElement('div');
            userBubble.className = 'chat-bubble user';
            userBubble.style.cssText = `
                background: rgba(99, 102, 241, 0.15);
                border: 1px solid var(--accent-cyan);
                padding: 0.65rem 0.75rem;
                border-radius: 4px;
                font-size: 0.78rem;
                align-self: flex-end;
                max-width: 90%;
            `;
            userBubble.textContent = promptText;
            chatStream.appendChild(userBubble);

            // 2. Bulle assistant restaurée
            const assistantBubble = document.createElement('div');
            assistantBubble.className = 'chat-bubble assistant';
            assistantBubble.style.cssText = `
                background: rgba(30, 41, 59, 0.5);
                border: 1px solid var(--border-subtle);
                padding: 0.75rem;
                border-radius: 4px;
                font-size: 0.78rem;
                line-height: 1.45;
                display: flex;
                flex-direction: column;
                gap: 0.5rem;
            `;

            let renderedCount = 0;
            const renderTraces = (traces) => {
                for (let i = renderedCount; i < traces.length; i++) {
                    const tr = traces[i];
                    if (tr.step_type === 'thought') {
                        const d = document.createElement('div');
                        d.className = 'markdown-body thought-block';
                        d.style.color = 'var(--text-muted)';
                        d.innerHTML = typeof marked !== 'undefined' ? marked.parse(`💭 ${tr.payload || ''}`) : escapeHtml(`💭 ${tr.payload || ''}`);
                        assistantBubble.appendChild(d);
                    } else if (tr.step_type === 'tool_call') {
                        const d = document.createElement('div');
                        d.style.cssText = 'color:var(--accent-amber); font-weight:600; padding:2px 6px; background:rgba(245,158,11,0.1); border-radius:3px;';
                        d.textContent = `⚙️ Outil : ${tr.tool_name || 'action'} (${tr.payload})`;
                        assistantBubble.appendChild(d);
                    } else if (tr.step_type === 'answer') {
                        const d = document.createElement('div');
                        d.className = 'markdown-body';
                        d.style.color = 'var(--text-primary)';
                        d.innerHTML = typeof marked !== 'undefined' ? marked.parse(tr.payload || '') : escapeHtml(tr.payload || '');
                        assistantBubble.appendChild(d);
                    }
                }
                renderedCount = traces.length;
                chatStream.scrollTop = chatStream.scrollHeight;
            };

            renderTraces(data.traces || []);
            chatStream.appendChild(assistantBubble);
            chatStream.scrollTop = chatStream.scrollHeight;

            const runStatus = data.run?.status || data.status || '';
            if (runStatus === 'running') {
                const liveBanner = document.createElement('div');
                liveBanner.style.cssText = 'font-size:0.74rem; color:var(--accent-cyan); font-style:italic;';
                liveBanner.textContent = '⏳ Run toujours en cours en arrière-plan…';
                assistantBubble.appendChild(liveBanner);
                const followTimer = setInterval(async () => {
                    if (!assistantBubble.isConnected) {
                        clearInterval(followTimer);
                        return;
                    }
                    try {
                        const r2 = await fetch(`/api/ide/run_detail?run_id=${encodeURIComponent(runId)}`);
                        if (!r2.ok) return;
                        const d2 = await r2.json();
                        renderTraces(d2.traces || []);
                        const st2 = d2.run?.status || d2.status || '';
                        if (st2 !== 'running') {
                            clearInterval(followTimer);
                            liveBanner.remove();
                        }
                    } catch (_) {}
                }, 1500);
            }
        } catch (e) {
            alert(`Impossible de charger les traces du run: ${e.message}`);
        }
    }

    if (btnToggleHistory) {
        btnToggleHistory.addEventListener('click', () => {
            const isVisible = agentHistoryPane.style.display === 'flex';
            agentHistoryPane.style.display = isVisible ? 'none' : 'flex';
            if (!isVisible) loadAgentHistory();
        });
    }

    if (btnClearAgent) {
        btnClearAgent.addEventListener('click', () => {
            stopCurrentRun();
            chatArchiveCache.length = 0;
            dbRunHistoryOffset = 0;
            dbRunHistoryExhausted = false;
            chatStream.innerHTML = `
                <div class="chat-bubble assistant" style="background: rgba(30, 41, 59, 0.4); border: 1px solid var(--border-subtle); padding: 0.75rem; border-radius: var(--radius-sm); font-size: 0.8rem; line-height: 1.45;">
                    👋 Prêt pour une nouvelle consigne. Vous pouvez également cliquer sur <strong>📜 Reprendre</strong> pour recharger une session passée.
                </div>
            `;
            if (agentHistoryPane) agentHistoryPane.style.display = 'none';
        });
    }

    // ====================================================
    // 12. GESTIONNAIRE DE PROJETS MULTI-ESPACES
    // ====================================================
    const btnProjectManager = document.getElementById('btn-project-manager');
    const projectModal = document.getElementById('project-modal');
    const projectList = document.getElementById('project-list');
    const projectInspector = document.getElementById('project-inspector');
    const projCountBadge = document.getElementById('proj-count-badge');
    const projSearchInput = document.getElementById('proj-search-input');
    const projStackFilter = document.getElementById('proj-stack-filter');
    const btnToggleNewProject = document.getElementById('btn-toggle-new-project');
    const newProjectForm = document.getElementById('new-project-form');
    const projNameInput = document.getElementById('proj-name-input');
    const projRootInput = document.getElementById('proj-root-input');
    const projDescInput = document.getElementById('proj-desc-input');
    const projTemplateSelect = document.getElementById('proj-template-select');
    const projGitInit = document.getElementById('proj-git-init');
    const btnBrowseProjRoot = document.getElementById('btn-browse-proj-root');
    let selectedInspectProjectId = null;
    if (projSearchInput) projSearchInput.addEventListener('input', () => renderProjectsModal());
    if (projStackFilter) projStackFilter.addEventListener('change', () => renderProjectsModal());
    if (btnBrowseProjRoot && projRootInput) {
        btnBrowseProjRoot.addEventListener('click', async () => {
            btnBrowseProjRoot.disabled = true;
            try {
                const res = await fetch('/api/ide/browse_folder');
                if (res.ok) {
                    const data = await res.json();
                    if (data.status === 'ok' && data.path) {
                        projRootInput.value = data.path;
                        if (projNameInput && !projNameInput.value.trim()) {
                            const parts = data.path.replace(/[\\/]+$/, '').split(/[\\/]/);
                            projNameInput.value = parts[parts.length - 1] || '';
                        }
                    }
                }
            } catch (e) { }
            finally { btnBrowseProjRoot.disabled = false; }
        });
    }
    const btnSubmitNewProject = document.getElementById('btn-submit-new-project');
    const btnCancelNewProject = document.getElementById('btn-cancel-new-project');
    const btnCloseProjectModal = document.getElementById('btn-close-project-modal');
    const topProjectName = document.getElementById('top-project-name');

    loadProjectsList();
    (async function syncChatModels() {
        const cms = document.getElementById('chat-model-select');
        if (!cms) return;
        try {
            const [mRes, sRes] = await Promise.all([
                fetch('/api/ide/models'),
                fetch('/api/ide/settings')
            ]);
            if (mRes.ok) {
                const mData = await mRes.json();
                const list = Array.isArray(mData) ? mData : (mData.models || mData.providers || mData.data || []);
                cms.innerHTML = '';
                list.forEach(m => {
                    const opt = document.createElement('option');
                    opt.value = m.id;
                    opt.textContent = `${m.name} (${m.model || m.provider_type || ''})`;
                    cms.appendChild(opt);
                });
            }
            if (sRes.ok) {
                const sData = await sRes.json();
                if (sData.default_model) cms.value = sData.default_model;
            }
            if (typeof refreshEffortDropdown === 'function' && cms.value) {
                refreshEffortDropdown(cms.value);
            }
        } catch (e) {
            console.warn('syncChatModels error:', e);
        }
    })();

    async function loadProjectsList() {
        try {
            const res = await fetch('/api/ide/projects');
            state.projects = await res.json();
            renderProjectsModal();
            if (!state.hasRestoredLastProject && Array.isArray(state.projects)) {
                state.hasRestoredLastProject = true;
                let lastId = null;
                try {
                    const bootRes = await fetch('/api/ide/bootstrap');
                    if (bootRes.ok) {
                        const bootData = await bootRes.json();
                        if (bootData.last_project_id) lastId = bootData.last_project_id;
                        if (bootData.ui_lang && typeof setLang === 'function') setLang(bootData.ui_lang);
                    }
                } catch (e) {}
                if (!lastId) lastId = localStorage.getItem('earnest_last_project_id');
                const saved = lastId && state.projects.find(p => p.id === lastId || p.name === lastId);
                if (saved) {
                    await switchProject(saved);
                }
            }
        } catch (e) { }
    }

    function stackBadgeHtml(stack) {
        const map = {
            'Rust': ['🦀 Rust', 'rgba(249,115,22,0.16)', '#fb923c'],
            'Node.js': ['🟩 Node.js', 'rgba(34,197,94,0.16)', '#4ade80'],
            'Python': ['🐍 Python', 'rgba(59,130,246,0.16)', '#60a5fa'],
            'Go': ['🐹 Go', 'rgba(6,182,212,0.16)', '#22d3ee'],
            'Web': ['🌐 Web', 'rgba(168,85,247,0.16)', '#c084fc'],
            'Missing': ['⚠️ Absent', 'rgba(244,63,94,0.18)', '#fb7185']
        };
        const [lbl, bg, fg] = map[stack] || ['📁 Projet', 'rgba(148,163,184,0.15)', '#94a3b8'];
        return `<span style="font-size:0.64rem;padding:1px 6px;border-radius:4px;background:${bg};color:${fg};font-weight:600;">${lbl}</span>`;
    }

    function renderProjectInspector(p) {
        if (!projectInspector) return;
        if (!p) {
            projectInspector.innerHTML = '<div style="color:var(--text-muted);font-size:0.75rem;">Sélectionne un projet à gauche pour inspecter son état, ses runs et ses actions rapides.</div>';
            return;
        }
        const m = p.meta || {};
        const isCurrent = p.id === state.currentProjectId;
        const govLabel = m.gov_mode === 'architecture' ? 'M3 Archi' : (m.gov_mode === 'constrained' ? 'M2 Contraint' : 'M1 Normal');
        const tokStr = Number(m.total_tokens || 0).toLocaleString();
        projectInspector.innerHTML = `
            <div style="display:flex;justify-content:space-between;align-items:flex-start;gap:8px;">
                <div style="flex:1;">
                    <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap;">
                        ${stackBadgeHtml(m.stack)}
                        <span style="font-size:0.66rem;padding:1px 6px;border-radius:4px;background:rgba(56,189,248,0.14);color:#38bdf8;">${escapeHtml(govLabel)}</span>
                        ${m.git_branch ? `<span style="font-size:0.66rem;padding:1px 6px;border-radius:4px;background:rgba(255,255,255,0.07);color:#cbd5e1;">🌿 ${escapeHtml(m.git_branch)}</span>` : ''}
                        ${isCurrent ? '<span style="font-size:0.66rem;color:#4ade80;font-weight:700;">● ACTIF</span>' : ''}
                    </div>
                </div>
                <button id="insp-btn-pin" class="icon-btn" title="Épingler / Favori" style="font-size:0.9rem;color:${p.pinned ? '#fbbf24' : '#64748b'};">${p.pinned ? '★' : '☆'}</button>
            </div>
            <div style="display:grid;gap:6px;">
                <div>
                    <label style="font-size:0.68rem;color:var(--text-muted);">Nom</label>
                    <input id="insp-edit-name" type="text" value="${escapeHtml(p.name)}" style="width:100%;box-sizing:border-box;background:#0b0f19;border:1px solid var(--border-subtle);color:#fff;padding:4px 7px;border-radius:4px;font-size:0.78rem;font-weight:600;" />
                </div>
                <div>
                    <label style="font-size:0.68rem;color:var(--text-muted);">Description</label>
                    <input id="insp-edit-desc" type="text" value="${escapeHtml(p.description || '')}" placeholder="Ajouter une note..." style="width:100%;box-sizing:border-box;background:#0b0f19;border:1px solid var(--border-subtle);color:#cbd5e1;padding:4px 7px;border-radius:4px;font-size:0.73rem;" />
                </div>
                <div style="font-family:var(--font-mono);font-size:0.7rem;color:var(--text-muted);background:#0b0f19;padding:4px 7px;border-radius:4px;border:1px solid rgba(255,255,255,0.06);word-break:break-all;">
                    ${escapeHtml(p.root_path)}
                </div>
            </div>
            <div style="display:grid;grid-template-columns:repeat(3,1fr);gap:6px;">
                <div style="background:rgba(255,255,255,0.03);border:1px solid var(--border-subtle);border-radius:4px;padding:6px;">
                    <div style="font-size:0.64rem;color:var(--text-muted);">Runs / Statut</div>
                    <div style="font-weight:700;color:#fff;font-size:0.76rem;">${m.runs_count || 0} ${m.last_run_status ? `(${escapeHtml(m.last_run_status)})` : ''}</div>
                </div>
                <div style="background:rgba(255,255,255,0.03);border:1px solid var(--border-subtle);border-radius:4px;padding:6px;">
                    <div style="font-size:0.64rem;color:var(--text-muted);">Tokens cumulés</div>
                    <div style="font-weight:700;color:#fff;font-size:0.76rem;">${tokStr}</div>
                </div>
                <div style="background:rgba(255,255,255,0.03);border:1px solid var(--border-subtle);border-radius:4px;padding:6px;">
                    <div style="font-size:0.64rem;color:var(--text-muted);">Invariants / Shadow</div>
                    <div style="font-weight:700;color:#fff;font-size:0.76rem;">${m.invariants_count || 0} contrat(s) ${m.shadow_exists ? '• 🌘' : ''}</div>
                </div>
            </div>
            <div style="display:flex;flex-wrap:wrap;gap:6px;margin-top:2px;">
                <button id="insp-btn-open" class="btn-primary" style="padding:5px 12px;font-size:0.74rem;font-weight:700;">🚀 Ouvrir dans l'IDE</button>
                <button id="insp-btn-save" class="icon-btn" style="border:1px solid var(--border-subtle);padding:5px 10px;font-size:0.72rem;color:#38bdf8;">💾 Sauvegarder</button>
                <button id="insp-btn-explorer" class="icon-btn" style="border:1px solid var(--border-subtle);padding:5px 10px;font-size:0.72rem;">📁 Explorateur</button>
                ${m.shadow_exists ? '<button id="insp-btn-clean-shadow" class="icon-btn" style="border:1px solid var(--border-subtle);padding:5px 10px;font-size:0.72rem;color:#fbbf24;">🧹 Nettoyer Shadow</button>' : ''}
                ${!m.git_branch && m.exists ? '<button id="insp-btn-git-init" class="icon-btn" style="border:1px solid var(--border-subtle);padding:5px 10px;font-size:0.72rem;color:#4ade80;">🌿 Git Init</button>' : ''}
                ${!isCurrent ? '<button id="insp-btn-delete" class="icon-btn" style="border:1px solid rgba(244,63,94,0.35);padding:5px 10px;font-size:0.72rem;color:#fb7185;">🗑️ Retirer</button>' : ''}
            </div>
        `;

        const runAction = async (action) => {
            const res = await fetch('/api/ide/projects/action', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ action, id: p.id, root_path: p.root_path })
            });
            return res.json().catch(() => ({}));
        };

        projectInspector.querySelector('#insp-btn-open')?.addEventListener('click', async () => {
            await switchProject(p);
            closeProjectModal();
        });
        projectInspector.querySelector('#insp-btn-pin')?.addEventListener('click', async () => {
            await runAction('toggle_pin');
            await loadProjectsList();
        });
        projectInspector.querySelector('#insp-btn-save')?.addEventListener('click', async () => {
            const newName = projectInspector.querySelector('#insp-edit-name').value.trim() || p.name;
            const newDesc = projectInspector.querySelector('#insp-edit-desc').value.trim();
            await fetch('/api/ide/projects', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ id: p.id, name: newName, root_path: p.root_path, description: newDesc })
            });
            await loadProjectsList();
        });
        projectInspector.querySelector('#insp-btn-explorer')?.addEventListener('click', () => runAction('open_explorer'));
        projectInspector.querySelector('#insp-btn-clean-shadow')?.addEventListener('click', async () => {
            await runAction('clean_shadow');
            await loadProjectsList();
        });
        projectInspector.querySelector('#insp-btn-git-init')?.addEventListener('click', async () => {
            await runAction('git_init');
            await loadProjectsList();
        });
        projectInspector.querySelector('#insp-btn-delete')?.addEventListener('click', async () => {
            if (!confirm(`Retirer "${p.name}" de la liste ? (Les fichiers sur le disque sont conservés.)`)) return;
            await fetch('/api/ide/projects/delete', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ id: p.id })
            });
            if (selectedInspectProjectId === p.id) selectedInspectProjectId = null;
            await loadProjectsList();
        });
    }

    function renderProjectsModal() {
        if (!projectList) return;
        projectList.innerHTML = '';

        if (!state.projects || state.projects.length === 0) {
            state.projects = [{
                id: 'earnest',
                name: 'Earnest',
                root_path: '.',
                description: 'Workspace principal',
                meta: { exists: true, stack: 'Rust', gov_mode: 'normal', runs_count: 0 }
            }];
        }

        const q = (projSearchInput ? projSearchInput.value : '').trim().toLowerCase();
        const stFilter = projStackFilter ? projStackFilter.value : 'all';

        const filtered = state.projects
            .filter(p => {
                const m = p.meta || {};
                if (stFilter === 'pinned' && !p.pinned) return false;
                if (stFilter !== 'all' && stFilter !== 'pinned' && m.stack !== stFilter) return false;
                if (q) {
                    const hay = `${p.name} ${p.root_path} ${p.description || ''} ${m.stack || ''} ${m.git_branch || ''}`.toLowerCase();
                    if (!hay.includes(q)) return false;
                }
                return true;
            })
            .sort((a, b) => {
                if (Boolean(a.pinned) !== Boolean(b.pinned)) return a.pinned ? -1 : 1;
                if ((a.id === state.currentProjectId) !== (b.id === state.currentProjectId)) {
                    return a.id === state.currentProjectId ? -1 : 1;
                }
                return String(b.updated_at || '').localeCompare(String(a.updated_at || ''));
            });

        if (projCountBadge) projCountBadge.textContent = String(filtered.length);
        if (!selectedInspectProjectId || !filtered.some(p => p.id === selectedInspectProjectId)) {
            selectedInspectProjectId = (filtered.find(p => p.id === state.currentProjectId) || filtered[0] || {}).id || null;
        }
        renderProjectInspector(filtered.find(p => p.id === selectedInspectProjectId) || null);

        if (filtered.length === 0) {
            projectList.innerHTML = '<div style="padding:1rem;color:var(--text-muted);font-size:0.75rem;">Aucun projet ne correspond au filtre.</div>';
            return;
        }

        filtered.forEach(p => {
            const m = p.meta || {};
            const isCurrent = p.id === state.currentProjectId;
            const isSelected = p.id === selectedInspectProjectId;
            const item = document.createElement('div');
            item.className = `palette-item ${isCurrent ? 'active' : ''}`;
            item.style.cssText = `padding:0.55rem 0.7rem;border-radius:5px;display:flex;flex-direction:column;gap:3px;margin-bottom:5px;cursor:pointer;border:1px solid ${isSelected ? 'var(--accent-cyan)' : 'rgba(255,255,255,0.06)'};background:${isSelected ? 'rgba(56,189,248,0.08)' : 'rgba(255,255,255,0.02)'};`;
            item.innerHTML = `
                <div style="display:flex;justify-content:space-between;align-items:center;gap:6px;">
                    <div style="font-weight:700;color:${isCurrent ? 'var(--accent-cyan)' : 'var(--text-primary)'};font-size:0.8rem;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">
                        ${p.pinned ? '★ ' : ''}${escapeHtml(p.name)}
                    </div>
                    <div style="display:flex;align-items:center;gap:4px;flex-shrink:0;">
                        ${stackBadgeHtml(m.stack)}
                    </div>
                </div>
                <div style="color:var(--text-muted);font-size:0.68rem;font-family:var(--font-mono);overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${escapeHtml(p.root_path)}</div>
                <div style="display:flex;gap:8px;font-size:0.65rem;color:#94a3b8;">
                    ${isCurrent ? '<span style="color:#4ade80;">● Actif</span>' : ''}
                    ${m.git_branch ? `<span>🌿 ${escapeHtml(m.git_branch)}</span>` : ''}
                    <span>${m.runs_count || 0} run(s)</span>
                </div>
            `;

            item.addEventListener('click', () => {
                selectedInspectProjectId = p.id;
                if (newProjectForm && newProjectForm.style.display === 'flex') {
                    newProjectForm.style.display = 'none';
                    if (btnSubmitNewProject) btnSubmitNewProject.style.display = 'none';
                    if (projectInspector) projectInspector.style.display = 'flex';
                }
                renderProjectsModal();
            });
            item.addEventListener('dblclick', () => {
                switchProject(p);
                closeProjectModal();
            });

            projectList.appendChild(item);
        });
    }

    async function switchProject(proj) {
        const nextRoot = proj.root_path || '.';
        if (state.currentRoot === nextRoot && state.currentProjectId === proj.id && state.openTabs) {
            return;
        }
        if (state.currentRoot && chatStream && chatStream.innerHTML.trim()) {
            try {
                localStorage.setItem(`earnest_chat_cache_${state.currentRoot}`, chatStream.innerHTML);
            } catch (_) {}
        }
        state.currentProjectId = proj.id;
        state.currentProjectName = proj.name;
        state.currentRoot = nextRoot;
        localStorage.setItem('earnest_last_project_id', proj.id || proj.name);
        fetch('/api/ide/kv_state', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ key: 'earnest_last_project_id', value: String(proj.id || proj.name) })
        }).catch(() => {});
        if (topProjectName) topProjectName.textContent = `Projet : ${proj.name}`;

        // Fermer tous les onglets du projet précédent
        state.openTabs.forEach(t => { if (t.monacoModel) t.monacoModel.dispose(); });
        state.openTabs = [];
        state.activeTabPath = null;
        if (editorInstance) editorInstance.setValue('');
        renderTabs();

        // Réinitialiser l'arborescence et les caches
        state.expandedDirs = new Set([state.currentRoot]);
        await loadTree();
        await loadAllProjectFiles();
        refreshGitStatus();
        refreshDiagnostics();
        refreshGovernanceStatus();

        // Restaurer le dernier historique de chat du projet si disponible
        let restored = false;
        try {
            const cachedChat = localStorage.getItem(`earnest_chat_cache_${state.currentRoot}`);
            if (cachedChat && cachedChat.trim()) {
                chatStream.innerHTML = cachedChat;
                chatStream.scrollTop = chatStream.scrollHeight;
                restored = true;
            }
        } catch (_) {}
        if (!restored) {
            try {
                const pParam = encodeURIComponent(state.currentRoot || state.currentProjectName || 'earnest_ide_workspace');
                const hRes = await fetch(`/api/ide/history?project=${pParam}`);
                if (hRes.ok) {
                    const hData = await hRes.json();
                    const runs = Array.isArray(hData) ? hData : (hData.runs || []);
                    if (runs.length > 0 && typeof restoreRunTraces === 'function') {
                        const latest = runs[0];
                        await restoreRunTraces(latest.id, latest.prompt);
                        restored = true;
                    }
                }
            } catch (e) {}
        }

        if (!restored) {
            chatStream.innerHTML = `
                <div class="chat-bubble assistant" style="background: rgba(30, 41, 59, 0.4); border: 1px solid var(--border-subtle); padding: 0.75rem; border-radius: var(--radius-sm); font-size: 0.8rem; line-height: 1.45;">
                    📁 Switched to <strong>${escapeHtml(proj.name)}</strong> (Root: <code>${escapeHtml(state.currentRoot)}</code>). Dedicated context, memory, and sessions.
                </div>
            `;
        }

        saveSessionState();
    }

    function openProjectModal() {
        if (!projectModal) return;
        projectModal.classList.add('open');
        newProjectForm.style.display = 'none';
        if (projectInspector) projectInspector.style.display = 'flex';
        if (btnSubmitNewProject) btnSubmitNewProject.style.display = 'none';
        loadProjectsList();
    (async function syncChatModels() {
        const cms = document.getElementById('chat-model-select');
        if (!cms) return;
        try {
            const [mRes, sRes] = await Promise.all([
                fetch('/api/ide/models'),
                fetch('/api/ide/settings')
            ]);
            if (mRes.ok) {
                const mData = await mRes.json();
                const list = Array.isArray(mData) ? mData : (mData.models || mData.providers || mData.data || []);
                cms.innerHTML = '';
                list.forEach(m => {
                    const opt = document.createElement('option');
                    opt.value = m.id;
                    opt.textContent = `${m.name} (${m.model || m.provider_type || ''})`;
                    cms.appendChild(opt);
                });
            }
            if (sRes.ok) {
                const sData = await sRes.json();
                if (sData.default_model) cms.value = sData.default_model;
            }
            if (typeof refreshEffortDropdown === 'function' && cms.value) {
                refreshEffortDropdown(cms.value);
            }
        } catch (e) {
            console.warn('syncChatModels error:', e);
        }
    })();
    }

    function closeProjectModal() {
        if (!projectModal) return;
        projectModal.classList.remove('open');
    }

    if (btnProjectManager) btnProjectManager.addEventListener('click', openProjectModal);
    if (btnCloseProjectModal) btnCloseProjectModal.addEventListener('click', closeProjectModal);
    if (btnToggleNewProject) {
        btnToggleNewProject.addEventListener('click', () => {
            const isShown = newProjectForm.style.display === 'flex';
            newProjectForm.style.display = isShown ? 'none' : 'flex';
            if (projectInspector) projectInspector.style.display = isShown ? 'flex' : 'none';
            if (btnSubmitNewProject) btnSubmitNewProject.style.display = isShown ? 'none' : 'inline-flex';
            if (!isShown) projNameInput.focus();
        });
    }
    if (btnCancelNewProject) {
        btnCancelNewProject.addEventListener('click', () => {
            newProjectForm.style.display = 'none';
            if (projectInspector) projectInspector.style.display = 'flex';
            if (btnSubmitNewProject) btnSubmitNewProject.style.display = 'none';
        });
    }

    if (btnSubmitNewProject) {
        btnSubmitNewProject.addEventListener('click', async () => {
            const name = projNameInput.value.trim();
            const root = projRootInput.value.trim() || '.';
            if (!name) {
                alert('Veuillez entrer un nom de projet.');
                return;
            }

            // Récupérer le mode de gouvernance choisi
            const selectedModeInput = document.querySelector('input[name="proj-gov-mode"]:checked');
            const govMode = selectedModeInput ? selectedModeInput.value : 'normal';

            const prevText = btnSubmitNewProject.textContent;
            btnSubmitNewProject.disabled = true;
            btnSubmitNewProject.textContent = '...';
            try {
                const descVal = projDescInput ? projDescInput.value.trim() : '';
                const tplVal = projTemplateSelect ? projTemplateSelect.value : 'empty';
                const gitInitVal = projGitInit ? Boolean(projGitInit.checked) : false;
                const res = await fetch('/api/ide/projects', {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify({
                        name,
                        root_path: root,
                        description: descVal || `Projet ${name}`,
                        template: tplVal,
                        init_git: gitInitVal
                    })
                });
                const data = await res.json();
                if (!res.ok || data.status === 'error') {
                    throw new Error(data.error || `HTTP ${res.status}`);
                }

                // Initialiser le mode de gouvernance choisi (.ide/policy.json)
                const govRes = await fetch('/api/ide/governance/init_mode', {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify({
                        root,
                        mode: govMode
                    })
                });
                const govData = await govRes.json().catch(() => ({}));
                if (!govRes.ok || govData.status === 'error') {
                    throw new Error(govData.error || `Init mode HTTP ${govRes.status}`);
                }

                projNameInput.value = '';
                projRootInput.value = '';
                if (projDescInput) projDescInput.value = '';
                newProjectForm.style.display = 'none';
                if (projectInspector) projectInspector.style.display = 'flex';

                // Rafraîchir la liste des projets et basculer directement sur le nouveau projet créé
                await loadProjectsList();
                await switchProject({ id: data.id, name, root_path: root });
                closeProjectModal();
            } catch (e) {
                alert(`Erreur création projet: ${e.message}`);
            } finally {
                btnSubmitNewProject.disabled = false;
                btnSubmitNewProject.textContent = prevText;
            }
        });
    }

    // ====================================================
    // GOUVERNANCE PAR INVARIANTS : BADGE & MODAL APPROBATION
    // ====================================================
    const govBadge = document.getElementById('governance-badge');
    const govIndicator = document.getElementById('gov-indicator');
    const govModeText = document.getElementById('gov-mode-text');
    const govApprovalModal = document.getElementById('governance-approval-modal');
    const govModalTitle = document.getElementById('gov-modal-title');
    const govModalBadge = document.getElementById('gov-modal-badge');
    const govModalBody = document.getElementById('gov-modal-body');
    const btnGovApprove = document.getElementById('btn-gov-approve');
    const btnGovReject = document.getElementById('btn-gov-reject');

    let currentPendingApproval = null;
    let currentGovMode = 'normal';
    const btnLlmChoose = document.getElementById('btn-llm-choose');
    const btnMode1Delegate = document.getElementById('btn-mode1-delegate');
    const llmChooseModal = document.getElementById('llm-choose-modal');
    const llmChooseArch = document.getElementById('llm-choose-arch');
    const llmChooseReal = document.getElementById('llm-choose-real');
    const btnLlmChooseCancel = document.getElementById('btn-llm-choose-cancel');
    const btnLlmChooseOk = document.getElementById('btn-llm-choose-ok');

    if (btnMode1Delegate) {
        btnMode1Delegate.addEventListener('click', () => {
            if (!agentPrompt) return;
            agentPrompt.value = "C'est bordé : appelle immédiatement `delegate_to_worker` avec un brief complet, les fichiers cibles et la commande de vérification pour lancer l'exécution autonome sur le Worker local.";
            executeAgentPrompt();
        });
    }

    function getGovLlmPair() {
        try {
            const raw = localStorage.getItem('earnest_gov_llm_pair');
            return raw ? JSON.parse(raw) : null;
        } catch (e) {
            return null;
        }
    }

    async function hydrateGovLlmPair() {
        const localPair = getGovLlmPair();
        if (localPair && localPair.arch_model && localPair.real_model) {
            if (!window.__govLlmPairSyncedToBackend) {
                window.__govLlmPairSyncedToBackend = true;
                fetch('/api/ide/kv_state', {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify({ key: 'earnest_gov_llm_pair', value: JSON.stringify(localPair) })
                }).catch(() => {});
            }
            return localPair;
        }
        try {
            const res = await fetch('/api/ide/kv_state?key=earnest_gov_llm_pair');
            if (res.ok) {
                const data = await res.json();
                if (data && typeof data.value === 'string' && data.value.trim()) {
                    const parsed = JSON.parse(data.value);
                    if (parsed && (parsed.arch_model || parsed.real_model)) {
                        localStorage.setItem('earnest_gov_llm_pair', JSON.stringify(parsed));
                        return parsed;
                    }
                }
            }
        } catch (_) {}
        return localPair;
    }

    function saveGovLlmPair(pair) {
        try {
            localStorage.setItem('earnest_gov_llm_pair', JSON.stringify(pair));
            fetch('/api/ide/kv_state', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ key: 'earnest_gov_llm_pair', value: JSON.stringify(pair) })
            }).catch(() => {});
        } catch (e) {}
    }

    function updateLlmChooseTooltip() {
        if (!btnLlmChoose) return;
        const pair = getGovLlmPair();
        if (pair && (pair.arch_model || pair.real_model)) {
            btnLlmChoose.title = `Architecture: ${pair.arch_model || '-'} | Réalisation: ${pair.real_model || '-'}`;
        }
    }

    if (btnLlmChoose && llmChooseModal) {
        const llmChooseExtAutonomy = document.getElementById('llm-choose-extended-autonomy');
        const llmChooseMode1Bi = document.getElementById('llm-choose-mode1-bicephale');
        const syncAutonomyCheckboxState = () => {
            if (!llmChooseArch || !llmChooseReal) return;
            const isBicephale = llmChooseArch.value && llmChooseReal.value && llmChooseArch.value !== llmChooseReal.value;
            if (llmChooseExtAutonomy) {
                llmChooseExtAutonomy.disabled = !isBicephale;
                if (!isBicephale) llmChooseExtAutonomy.checked = false;
            }
            if (llmChooseMode1Bi) {
                llmChooseMode1Bi.disabled = !isBicephale;
                if (!isBicephale) llmChooseMode1Bi.checked = false;
            }
        };
        if (llmChooseArch) llmChooseArch.addEventListener('change', syncAutonomyCheckboxState);
        if (llmChooseReal) llmChooseReal.addEventListener('change', syncAutonomyCheckboxState);

        btnLlmChoose.addEventListener('click', async () => {
            if (chatModelSel && llmChooseArch && llmChooseReal) {
                const optsHtml = chatModelSel.innerHTML;
                llmChooseArch.innerHTML = optsHtml;
                llmChooseReal.innerHTML = optsHtml;
                const pair = (await hydrateGovLlmPair()) || {};
                const cur = chatModelSel.value;
                if (pair.arch_model) llmChooseArch.value = pair.arch_model;
                else if (cur) llmChooseArch.value = cur;
                if (pair.real_model) llmChooseReal.value = pair.real_model;
                else if (cur) llmChooseReal.value = cur;
                if (llmChooseExtAutonomy) {
                    llmChooseExtAutonomy.checked = Boolean(pair.extended_autonomy);
                }
                if (llmChooseMode1Bi) {
                    llmChooseMode1Bi.checked = Boolean(pair.mode1_bicephale);
                }
                syncAutonomyCheckboxState();
            }
            llmChooseModal.style.display = 'flex';
        });
        if (btnLlmChooseCancel) {
            btnLlmChooseCancel.addEventListener('click', () => {
                llmChooseModal.style.display = 'none';
            });
        }
        if (btnLlmChooseOk) {
            btnLlmChooseOk.addEventListener('click', async () => {
                const archVal = llmChooseArch ? llmChooseArch.value : '';
                const realVal = llmChooseReal ? llmChooseReal.value : '';
                const isBicephale = Boolean(archVal && realVal && archVal !== realVal);
                const pair = {
                    arch_model: archVal,
                    real_model: realVal,
                    extended_autonomy: isBicephale && Boolean(llmChooseExtAutonomy && llmChooseExtAutonomy.checked),
                    mode1_bicephale: isBicephale && Boolean(llmChooseMode1Bi && llmChooseMode1Bi.checked),
                };
                saveGovLlmPair(pair);
                updateLlmChooseTooltip();
                llmChooseModal.style.display = 'none';
                const target = currentGovMode === 'architecture'
                    ? pair.arch_model
                    : (currentGovMode === 'constrained'
                        ? pair.real_model
                        : (pair.mode1_bicephale ? pair.arch_model : ''));
                if (target) await applyActiveModel(target);
                await refreshGovernanceStatus();
            });
        }
    }

    async function refreshGovernanceStatus() {
        if (!govBadge) return;
        try {
            const res = await fetch(`/api/ide/governance/status?root=${encodeURIComponent(state.currentRoot || '.')}`);
            const data = await res.json();
            const mode = data.mode || 'normal';
            currentGovMode = mode;

            if (btnLlmChoose) {
            const chatDualHeadBadge = document.getElementById('chat-dual-head-badge');
            if (chatDualHeadBadge) {
                chatDualHeadBadge.addEventListener('click', () => btnLlmChoose.click());
            }
                btnLlmChoose.style.display = 'inline-block';
                updateLlmChooseTooltip();
            }
            if (btnMode1Delegate) {
                const showDelegate = mode === 'normal' && Boolean(data.mode1_bicephale) && data.mode1_phase !== 'executing';
                btnMode1Delegate.style.display = showDelegate ? 'inline-block' : 'none';
            }

            const chatDualHeadBadge = document.getElementById('chat-dual-head-badge');
            if (mode === 'normal') {
                if (chatModelSel) chatModelSel.style.display = '';
                if (chatDualHeadBadge) chatDualHeadBadge.style.display = 'none';
            } else if (chatModelSel && chatDualHeadBadge) {
                chatModelSel.style.display = 'none';
                const pair = (await hydrateGovLlmPair()) || {};
                const arch = pair.arch_model || chatModelSel.value || 'auto';
                const real = pair.real_model || chatModelSel.value || 'auto';
                chatDualHeadBadge.textContent = mode === 'architecture'
                    ? `🏛️ ${arch} (Archi)`
                    : `⚙️ ${real} (Worker) • 🏛️ ${arch}`;
                chatDualHeadBadge.style.display = 'inline-block';
            }
            if (mode === 'normal') {
                const pair = await hydrateGovLlmPair();
                const mode1Bi = Boolean(data.mode1_bicephale || (pair && pair.mode1_bicephale && pair.arch_model && pair.real_model && pair.arch_model !== pair.real_model));
                if (mode1Bi && pair && pair.arch_model && pair.real_model && pair.arch_model !== pair.real_model) {
                    const isExec = data.mode1_phase === 'executing';
                    govIndicator.style.background = isExec ? '#4ade80' : '#38bdf8';
                    govModeText.textContent = isExec ? 'Mode 1: Autonome ⚡' : 'Mode 1: Bicéphale';
                    govBadge.title = isExec
                        ? 'Mode 1 Bicéphale Phase 2 : Exécution autonome supervisée sur Worker'
                        : 'Mode 1 Bicéphale Phase 1 : Cadrage Vibe Coding avec Architecte';
                    const target = isExec ? pair.real_model : pair.arch_model;
                    if (!chatModelSel || chatModelSel.value !== target || window.__lastDualHeadMode !== `${mode}:${data.mode1_phase || 'framing'}`) {
                        await applyActiveModel(target);
                        window.__lastDualHeadMode = `${mode}:${data.mode1_phase || 'framing'}`;
                    }
                } else {
                    govIndicator.style.background = '#94a3b8';
                    govModeText.textContent = window.t ? window.t('gov.mode_normal') : 'Mode 1: Normal';
                    govBadge.title = 'Mode normal : tous outils ouverts';
                }
            } else if (mode === 'architecture') {
                govIndicator.style.background = '#38bdf8';
                govModeText.textContent = window.t ? window.t('gov.mode_archi') : 'Mode 3: Archi';
                govBadge.title = 'Mode Architecture Spec-First : Zéro code, conception invariants';
                const pair = await hydrateGovLlmPair();
                if (pair && pair.arch_model && pair.real_model && pair.arch_model !== pair.real_model) {
                    if (!chatModelSel || chatModelSel.value !== pair.arch_model || window.__lastDualHeadMode !== mode) {
                        await applyActiveModel(pair.arch_model);
                        window.__lastDualHeadMode = mode;
                    }
                }
            } else if (mode === 'constrained') {
                const isVerified = data.integrity && data.integrity.status === 'verified';
                govIndicator.style.background = isVerified ? '#4ade80' : '#f87171';
                govModeText.textContent = isVerified
                    ? (window.t ? window.t('gov.mode_constrained') : 'Mode 2: Constrained 🔒')
                    : (window.t ? window.t('gov.mode_corrupted') : 'Mode 2: Corrupted ⚠️');
                govBadge.title = isVerified
                    ? `Mode Contraint : ${data.contracts.count} contrat(s) scellé(s) SHA-256`
                    : 'Alerte : Sceau cryptographique non vérifié !';
                const pair = await hydrateGovLlmPair();
                if (pair && pair.arch_model && pair.real_model && pair.arch_model !== pair.real_model) {
                    if (!chatModelSel || chatModelSel.value !== pair.real_model || window.__lastDualHeadMode !== mode) {
                        await applyActiveModel(pair.real_model);
                        window.__lastDualHeadMode = mode;
                    }
                }
            }
            updateGovernanceContractsBar(data, state.currentRoot);
            if (data.pending_approval && data.pending_approval.action && !currentPendingApproval && !(govApprovalModal && govApprovalModal.classList.contains('open'))) {
                const sig = JSON.stringify(data.pending_approval);
                if (window.__restoredApprovalSig !== sig) {
                    window.__restoredApprovalSig = sig;
                    openGovernanceApproval({ ...data.pending_approval, type: data.pending_approval.action });
                }
            }
            if (data.active_run && data.active_run.id && !currentRunAbortController) {
                runStateCtrl.attachBackgroundMonitor(data.active_run.id, () => state.currentRoot);
            } else if (!data.active_run && !currentRunAbortController && runStateCtrl.getPhase() === 'running') {
                runStateCtrl.setPhase(data.pending_approval ? 'awaiting_approval' : 'idle');
            }
        } catch (e) {
            console.error('Erreur refresh gouvernance:', e);
        }
    }

    function openGovernanceApproval(approvalData) {
        currentPendingApproval = approvalData;
        govModalBody.innerHTML = '';
        if (btnGovApprove) {
            btnGovApprove.style.display = '';
            btnGovApprove.disabled = false;
            btnGovApprove.style.pointerEvents = 'auto';
        }
        if (btnGovReject) {
            btnGovReject.disabled = false;
        }

        if (approvalData.type === 'architecture_review') {
            govModalTitle.textContent = window.t ? window.t('gov.modal_title_arch') : '🛡️ ARCHITECTURE & INVARIANTS REVIEW';
            govModalBadge.textContent = 'Mode 3 → Mode 2';
            govModalBadge.style.background = 'rgba(56, 189, 248, 0.2)';
            govModalBadge.style.color = '#38bdf8';
            btnGovApprove.textContent = window.t ? window.t('btn.approve_seal') : 'Approve & Seal (SHA-256)';

            const specFallback = window.t ? window.t('gov.spec_complete') : 'Full specification';
            govModalBody.innerHTML = `
                <div style="background: rgba(15, 23, 42, 0.6); padding: 0.75rem; border-radius: 4px; border-left: 3px solid #38bdf8;">
                    <div style="color: #38bdf8; font-weight: 700; margin-bottom: 0.25rem;">${window.t ? window.t('gov.summary_label') : 'Proposed executive summary:'}</div>
                    <div class="markdown-body">${typeof marked !== 'undefined' ? marked.parse(approvalData.summary || specFallback) : escapeHtml(approvalData.summary || specFallback)}</div>
                </div>
                <div style="color: var(--text-muted); font-size: 0.7rem;">
                    ${window.t ? window.t('gov.hash_label') : 'Computed hash:'} <code>${escapeHtml(approvalData.invariants_hash || 'SHA-256')}</code><br>
                    ${window.t ? window.t('gov.seal_notice_prefix') : 'By approving, files'} <code>.ide/invariants.json</code> ${window.t ? window.t('gov.seal_notice_mid') : 'and'} <code>.ide/invariants.lock</code> ${window.t ? window.t('gov.seal_notice_suffix') : 'will be sealed read-only (chmod 444) and the project will switch to'} <strong>${window.t ? window.t('gov.seal_notice_mode') : 'Mode 2 Constrained'}</strong>.
                </div>
            `;
        } else if (approvalData.type === 'contract_mutation') {
            govModalTitle.textContent = window.t ? window.t('gov.modal_title_mutation') : '⚡ CONTRACT MUTATION REQUEST';
            govModalBadge.textContent = window.t ? window.t('gov.badge_mutation') : 'Assisted Mutation';
            govModalBadge.style.background = 'rgba(251, 191, 36, 0.2)';
            govModalBadge.style.color = '#fbbf24';
            btnGovApprove.textContent = window.t ? window.t('gov.btn_validate_mutation') : 'Validate Mutation & Recompute Hash';

            const op = approvalData.architect_opinion;
            const opRec = op && op.recommendation === 'approve' ? 'approve' : (op ? 'reject' : '');
            const opBorder = opRec === 'approve' ? '#4ade80' : '#f87171';
            const opBadge = opRec === 'approve' ? '✅ Approuver recommandé' : '⛔ Refus recommandé';
            const opHtml = op && op.summary ? `
                <div style="background: rgba(15, 23, 42, 0.75); padding: 0.75rem; border-radius: 4px; border-left: 3px solid ${opBorder};">
                    <div style="display:flex; justify-content:space-between; align-items:center; gap:8px; margin-bottom:0.3rem;">
                        <span style="color:${opBorder}; font-weight:700;">🏛️ Avis de l'Architecte (${escapeHtml(op.model || 'Architecte')})</span>
                        <span style="font-size:0.68rem; color:${opBorder}; font-weight:700;">${opBadge}</span>
                    </div>
                    <div style="margin-bottom:0.35rem;">${escapeHtml(op.summary)}</div>
                    ${op.suggested_reject_reason ? `<button type="button" id="btn-fill-arch-reject" style="background:rgba(248,113,113,0.15); border:1px solid rgba(248,113,113,0.45); color:#fca5a5; border-radius:4px; padding:2px 8px; font-size:0.7rem; cursor:pointer;">📋 Remplir le motif de refus suggéré</button>` : ''}
                </div>
            ` : '';

            govModalBody.innerHTML = `
                ${opHtml}
                <div style="background: rgba(15, 23, 42, 0.6); padding: 0.75rem; border-radius: 4px; border-left: 3px solid #fbbf24;">
                    <div style="color: #fbbf24; font-weight: 700; margin-bottom: 0.25rem;">${window.t ? window.t('gov.target_contract') : 'Target contract:'} ${escapeHtml(approvalData.target_contract_id)}</div>
                    <div><strong>${window.t ? window.t('gov.reason_label') : 'Justification:'}</strong> ${escapeHtml(approvalData.reason)}</div>
                </div>
                <div>
                    <label style="color: var(--text-muted); font-size: 0.7rem; font-weight: 700;">${window.t ? window.t('gov.diff_label') : 'Proposed diff on invariants.json:'}</label>
                    <pre style="background: #0b0f19; padding: 0.5rem; border-radius: 4px; border: 1px solid var(--border-subtle); color: #4ade80; overflow-x: auto; max-height: 200px;">${escapeHtml(approvalData.diff || 'Diff unifié')}</pre>
                </div>
            `;
            if (op && op.suggested_reject_reason) {
                const fillBtn = govModalBody.querySelector('#btn-fill-arch-reject');
                if (fillBtn) {
                    fillBtn.addEventListener('click', () => {
                        const rInput = document.getElementById('gov-reject-reason-input');
                        if (rInput) {
                            rInput.style.display = '';
                            rInput.value = op.suggested_reject_reason;
                            rInput.focus();
                        }
                    });
                }
            }
        } else if (approvalData.type === 'mode1_delegate') {
            govModalTitle.textContent = '🚀 DÉLÉGATION AUTONOME (MODE 1 BICÉPHALE)';
            govModalBadge.textContent = 'Architecte → Worker';
            govModalBadge.style.background = 'rgba(74, 222, 128, 0.2)';
            govModalBadge.style.color = '#4ade80';
            btnGovApprove.style.display = '';
            btnGovApprove.textContent = `🚀 Lancer sur ${approvalData.worker_model || 'Worker'}`;

            govModalBody.innerHTML = `
                <div style="background: rgba(15, 23, 42, 0.6); padding: 0.75rem; border-radius: 4px; border-left: 3px solid #4ade80;">
                    <div style="color: #4ade80; font-weight: 700; margin-bottom: 0.35rem;">Brief d'exécution validé :</div>
                    <div class="markdown-body">${typeof marked !== 'undefined' ? marked.parse(approvalData.brief || '') : escapeHtml(approvalData.brief || '')}</div>
                </div>
                ${approvalData.target_files ? `<div style="font-size: 0.75rem;"><strong>Fichiers cibles :</strong> <code>${escapeHtml(approvalData.target_files)}</code></div>` : ''}
                ${approvalData.verification_cmd ? `<div style="font-size: 0.75rem;"><strong>Vérification attendue :</strong> <code>${escapeHtml(approvalData.verification_cmd)}</code></div>` : ''}
            `;
        } else if (approvalData.type === 'shell_guard_blocked') {
            const isDang = approvalData.kind === 'dangerous';
            const accent = isDang ? '#f87171' : '#fbbf24';
            govModalTitle.textContent = '🛡️ COMMANDE BLOQUÉE PAR SHELL-GUARD';
            govModalBadge.textContent = isDang ? 'Risque Critique' : 'Commande Interactive';
            govModalBadge.style.background = isDang ? 'rgba(239, 68, 68, 0.2)' : 'rgba(251, 191, 36, 0.2)';
            govModalBadge.style.color = accent;
            btnGovApprove.style.display = '';
            btnGovApprove.textContent = '🔓 Débloquer (session + ce dossier)';

            govModalBody.innerHTML = `
                <div style="background: rgba(15, 23, 42, 0.6); padding: 0.75rem; border-radius: 4px; border-left: 3px solid ${accent};">
                    <div style="color: ${accent}; font-weight: 700; margin-bottom: 0.35rem;">Programme intercepté : <code>${escapeHtml(approvalData.command_name || '')}</code></div>
                    <div style="margin-bottom: 0.35rem;"><strong>Motif :</strong> ${escapeHtml(approvalData.reason || '')}</div>
                    ${approvalData.suggestion ? `<div style="color: #4ade80;"><strong>Alternative non-interactive :</strong> ${escapeHtml(approvalData.suggestion)}</div>` : ''}
                </div>
                <div style="margin-top: 0.5rem;">
                    <label style="color: var(--text-muted); font-size: 0.7rem; font-weight: 700;">Commande complète demandée :</label>
                    <pre style="background: #0b0f19; padding: 0.5rem; border-radius: 4px; border: 1px solid var(--border-subtle); color: #fde68a; overflow-x: auto; white-space: pre-wrap;">${escapeHtml(approvalData.full_command || '')}</pre>
                </div>
                <div style="color: var(--text-muted); font-size: 0.72rem; margin-top: 0.35rem;">
                    📁 <strong>Portée stricte :</strong> ce déblocage s'applique uniquement en mémoire pour la <strong>session actuelle</strong> et le dossier <code>${escapeHtml(approvalData.workspace || state.currentRoot || '.')}</code>.
                </div>
            `;
        }

        const reasonInput = document.getElementById('gov-reject-reason-input');
        if (reasonInput) {
            const showReason = !!(currentPendingApproval && currentPendingApproval.type !== 'mode1_delegate' && currentPendingApproval.type !== 'shell_guard_blocked');
            reasonInput.style.display = showReason ? '' : 'none';
            reasonInput.value = '';
        }
        govApprovalModal.classList.add('open');
    }

    if (btnGovReject) {
        btnGovReject.addEventListener('click', async () => {
            const pending = currentPendingApproval;
            if (pending && pending.type === 'mode1_delegate') {
                await fetch('/api/ide/governance/mode1_delegate_cancel', {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify({ root: state.currentRoot || '.' })
                }).catch(() => {});
                govApprovalModal.classList.remove('open');
                currentPendingApproval = null;
                await refreshGovernanceStatus();
                return;
            }
            if (pending && pending.type === 'shell_guard_blocked') {
                govApprovalModal.classList.remove('open');
                currentPendingApproval = null;
                if (agentPrompt) {
                    const hint = pending.suggestion ? ` Suggestion : ${pending.suggestion}` : '';
                    agentPrompt.value = `L'utilisateur a maintenu le blocage de la commande \`${pending.full_command}\`.${hint} Ne relance pas cette commande bloquée : utilise une alternative non-interactive ou sûre.`;
                    executeAgentPrompt();
                }
                return;
            }
            const reasonInput = document.getElementById('gov-reject-reason-input');
            const reason = reasonInput ? reasonInput.value.trim() : '';
            govApprovalModal.classList.remove('open');
            currentPendingApproval = null;
            if (pending && reason && agentPrompt) {
                agentPrompt.value = `Revue refusée par l'utilisateur. Motif : ${reason}`;
                executeAgentPrompt();
            }
        });
    }

    if (btnGovApprove) {
        btnGovApprove.addEventListener('click', async () => {
            if (!currentPendingApproval) {
                try {
                    const r = await fetch(`/api/ide/governance/status?root=${encodeURIComponent(state.currentRoot || '.')}`);
                    const d = await r.json();
                    if (d && d.pending_approval && d.pending_approval.action) {
                        currentPendingApproval = { ...d.pending_approval, type: d.pending_approval.action };
                    }
                } catch (_) {}
            }
            if (!currentPendingApproval) {
                showGovNotice('Aucune approbation en attente active.', true);
                return;
            }
            const pending = currentPendingApproval;
            const root = state.currentRoot || '.';
            let resumePrompt = "Approbation validée et scellée. Poursuis l'exécution.";
            btnGovApprove.disabled = true;
            if (btnGovReject) btnGovReject.disabled = true;

            const fetchWithTimeout = (url, opts, timeoutMs = 8000) => {
                const ctrl = new AbortController();
                const timer = setTimeout(() => ctrl.abort(), timeoutMs);
                return fetch(url, { ...opts, signal: ctrl.signal }).finally(() => clearTimeout(timer));
            };

            try {
                if (pending.type === 'architecture_review') {
                    const res = await fetchWithTimeout('/api/ide/governance/review_approve', {
                        method: 'POST',
                        headers: { 'Content-Type': 'application/json' },
                        body: JSON.stringify({ root })
                    }, 15000);
                    const d = await res.json();
                    if (d.status === 'SEALED') {
                        if (d.active_model) {
                            await applyActiveModel(d.active_model);
                        }
                        showGovNotice(`Architecture validée et scellée (${d.sealed_hash.substring(0, 12)}…) — Mode 2 Contraint.`);
                    } else {
                        showGovNotice(`Erreur scellement : ${d.error || JSON.stringify(d)}`, true);
                    }
                } else if (pending.type === 'contract_mutation') {
                    const res = await fetchWithTimeout('/api/ide/governance/mutation_approve', {
                        method: 'POST',
                        headers: { 'Content-Type': 'application/json' },
                        body: JSON.stringify({
                            root,
                            target_contract_id: pending.target_contract_id,
                            reason: pending.reason,
                            diff: pending.diff,
                            updated_probes: pending.updated_probes
                        })
                    }, 15000);
                    const d = await res.json();
                    if (d.status === 'MUTATION_SEALED') {
                        showGovNotice(`Mutation scellée (hash : ${d.new_hash.substring(0, 12)}…).`);
                    }
                } else if (pending.type === 'mode1_delegate') {
                    const res = await fetchWithTimeout('/api/ide/governance/mode1_delegate_approve', {
                        method: 'POST',
                        headers: { 'Content-Type': 'application/json' },
                        body: JSON.stringify({
                            root,
                            brief: pending.brief || '',
                            target_files: pending.target_files || '',
                            verification_cmd: pending.verification_cmd || ''
                        })
                    });
                    const d = await res.json();
                    if (d.active_model) {
                        await applyActiveModel(d.active_model);
                    }
                    resumePrompt = `Exécute maintenant le brief validé de bout en bout et lance la vérification (${pending.verification_cmd || 'tests appropriés'}).`;
                } else if (pending.type === 'shell_guard_blocked') {
                    const targetWs = pending.workspace || root;
                    const cmdToRetry = pending.full_command || '';
                    await fetchWithTimeout('/api/ide/shell_guard/allow', {
                        method: 'POST',
                        headers: { 'Content-Type': 'application/json' },
                        body: JSON.stringify({
                            root: targetWs,
                            full_command: cmdToRetry,
                            command_name: pending.command_name || '',
                            kind: pending.kind || 'interactive'
                        })
                    });
                    resumePrompt = `Commande débloquée par l'utilisateur pour cette session dans le dossier courant : tu peux relancer \`${cmdToRetry}\` via terminal_exec et poursuivre.`;
                }
            } catch (err) {
                showGovNotice(`Erreur validation gouvernance : ${err.message}`, true);
            } finally {
                govApprovalModal.classList.remove('open');
                currentPendingApproval = null;
                btnGovApprove.disabled = false;
                if (btnGovReject) btnGovReject.disabled = false;
                refreshGovernanceStatus().catch(() => {});
                if (agentPrompt) {
                    agentPrompt.value = resumePrompt;
                    executeAgentPrompt();
                }
            }
        });
    }

    if (govBadge) {
        govBadge.addEventListener('click', async () => {
            const root = state.currentRoot || '.';
            try {
                const r = await fetch(`/api/ide/governance/status?root=${encodeURIComponent(root)}`);
                const d = await r.json();
                currentPendingApproval = null;
                govModalTitle.textContent = '🛡️ GOUVERNANCE EARNEST';
                govModalBadge.textContent = `Mode : ${d.mode}`;
                govModalBadge.style.background = 'rgba(56, 189, 248, 0.2)';
                govModalBadge.style.color = '#38bdf8';
                btnGovApprove.style.display = 'none';
                const reasonInput = document.getElementById('gov-reject-reason-input');
                if (reasonInput) reasonInput.style.display = 'none';

                govModalBody.innerHTML = `
                    <div style="display:flex; flex-direction:column; gap:0.75rem;">
                        <div style="background: rgba(15, 23, 42, 0.6); padding: 0.75rem; border-radius: 6px; font-size: 0.85rem; line-height: 1.6;">
                            <div><strong>Contrats :</strong> ${d.contracts?.count ?? 0}</div>
                            <div><strong>Intégrité :</strong> ${escapeHtml(d.integrity?.status || 'unknown')} <code>${escapeHtml((d.integrity?.sha256 || 'N/A').slice(0, 16))}</code></div>
                            <div><strong>Journal d'audit :</strong> ${d.audit_entries_count ?? 0} entrée(s)</div>
                        </div>
                        <div style="font-weight:600; font-size:0.85rem;">Basculer de mode :</div>
                        <div style="display:flex; gap:0.5rem; flex-wrap:wrap;">
                            <button class="btn-mode-switch" data-mode="normal" style="flex:1; padding:0.5rem; border-radius:6px; border:1px solid var(--border-subtle); background:rgba(255,255,255,0.06); color:var(--text-primary); cursor:pointer;">Mode 1 : Normal</button>
                            <button class="btn-mode-switch" data-mode="constrained" style="flex:1; padding:0.5rem; border-radius:6px; border:1px solid #fbbf24; background:rgba(251,191,36,0.12); color:#fbbf24; cursor:pointer;">Mode 2 : Contraint</button>
                            <button class="btn-mode-switch" data-mode="architecture" style="flex:1; padding:0.5rem; border-radius:6px; border:1px solid #38bdf8; background:rgba(56,189,248,0.12); color:#38bdf8; cursor:pointer;">Mode 3 : Archi</button>
                        </div>
                    </div>
                `;
                govModalBody.querySelectorAll('.btn-mode-switch').forEach(btn => {
                    btn.addEventListener('click', async () => {
                        const mode = btn.getAttribute('data-mode');
                        const swRes = await fetch('/api/ide/governance/set_mode', {
                            method: 'POST',
                            headers: { 'Content-Type': 'application/json' },
                            body: JSON.stringify({ root, mode })
                        });
                        const swData = await swRes.json().catch(() => ({}));
                        if (swData.active_model) {
                            await applyActiveModel(swData.active_model);
                        }
                        govApprovalModal.classList.remove('open');
                        btnGovApprove.style.display = '';
                        await refreshGovernanceStatus();
                    });
                });
                govApprovalModal.classList.add('open');
            } catch (e) {
                console.error('Erreur statut gouvernance:', e);
            }
        });
    }


    startFileWatcher({ state, updateDiffModels, intervalMs: 4000 });

    async function restoreRecentChatHistory() {
        if (sessionStorage.getItem('earnest_skip_history_once') === '1') {
            sessionStorage.removeItem('earnest_skip_history_once');
            return;
        }
        if (!chatStream || chatStream.children.length > 0) return;
        const proj = state.currentRoot || 'earnest_ide_workspace';
        try {
            const res = await fetch(`/api/ide/runs/recent?project=${encodeURIComponent(proj)}&limit=4`);
            if (!res.ok) return;
            const data = await res.json();
            const runs = Array.isArray(data.runs) ? data.runs : [];
            if (runs.length === 0) return;

            const sep = document.createElement('div');
            sep.style.cssText = 'text-align:center; font-size:0.68rem; color:var(--text-muted); margin:4px 0 8px 0; opacity:0.75;';
            sep.textContent = '🕘 Historique récent restauré';
            chatStream.appendChild(sep);

            for (const r of runs) {
                const rawPrompt = (r.prompt || '').replace(/^\[Contexte récent[^\]]*\][\s\S]*?\[Nouvelle demande utilisateur\]\s*/i, '').trim();
                if (rawPrompt) {
                    const ub = document.createElement('div');
                    ub.className = 'chat-bubble user';
                    ub.style.cssText = 'background: rgba(99, 102, 241, 0.12); border: 1px solid rgba(56, 189, 248, 0.45); padding: 0.55rem 0.7rem; border-radius: 4px; font-size: 0.76rem; align-self: flex-end; max-width: 90%; opacity: 0.85;';
                    ub.textContent = rawPrompt.slice(0, 600);
                    chatStream.appendChild(ub);
                }
                if (r.final_answer) {
                    const ab = document.createElement('div');
                    ab.className = 'chat-bubble assistant';
                    ab.style.cssText = 'background: rgba(30, 41, 59, 0.4); border: 1px solid var(--border-subtle); padding: 0.65rem; border-radius: 4px; font-size: 0.76rem; line-height: 1.45; opacity: 0.88;';
                    const body = document.createElement('div');
                    body.className = 'markdown-body';
                    body.innerHTML = renderSafeMarkdown(r.final_answer);
                    renderMermaidInContainer(body);
                    ab.appendChild(body);
                    const meta = document.createElement('div');
                    meta.style.cssText = 'font-size:0.66rem; color:var(--text-muted); margin-top:4px;';
                    const _durSec = Math.max(0, Math.round(Number(r.duration_ms || 0) / 1000));
                    const _durH = Math.floor(_durSec / 3600);
                    const _durM = Math.floor((_durSec % 3600) / 60);
                    const _durS = _durSec % 60;
                    const _durStr = _durH > 0 ? `${_durH}h ${String(_durM).padStart(2, '0')}m ${String(_durS).padStart(2, '0')}s` : (_durM > 0 ? `${_durM}m ${String(_durS).padStart(2, '0')}s` : `${_durS}s`);
                    meta.textContent = `Durée: ${_durStr} • Tokens: ${r.total_tokens || 0}`;
                    ab.appendChild(meta);
                    chatStream.appendChild(ab);
                }
            }
            chatStream.scrollTop = chatStream.scrollHeight;
        } catch (_) {}
    }

    // Bascule afficher / masquer la réflexion (💭) — persistée en localStorage
    const btnToggleThoughts = document.getElementById('btn-toggle-thoughts');
    if (btnToggleThoughts) {
        const applyThoughtsState = (hidden) => {
            document.body.classList.toggle('hide-thoughts', hidden);
            btnToggleThoughts.style.opacity = hidden ? '0.45' : '1';
            btnToggleThoughts.style.borderColor = hidden ? 'rgba(148, 163, 184, 0.3)' : 'rgba(56, 189, 248, 0.5)';
            btnToggleThoughts.title = hidden
                ? (window.t ? window.t('chat.toggle_thoughts_show') : 'Show reasoning (💭 hidden)')
                : (window.t ? window.t('chat.toggle_thoughts_hide') : 'Hide reasoning (💭 visible)');
        };
        applyThoughtsState(localStorage.getItem('earnest_hide_thoughts') === '1');
        btnToggleThoughts.addEventListener('click', () => {
            const nextHidden = !document.body.classList.contains('hide-thoughts');
            localStorage.setItem('earnest_hide_thoughts', nextHidden ? '1' : '0');
            applyThoughtsState(nextHidden);
        });
    }

    // Démarrage initial
    initMonaco(async () => {
        loadAllProjectFiles();
        refreshGitStatus();
        refreshDiagnostics();
        refreshGovernanceStatus();
        const restored = await restoreSessionState();
        await loadTree();
        restoreRecentChatHistory();
        if (!restored) {
            openFile('earnest-ide/README.md');
        }
    });
});
