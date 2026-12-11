import { store } from '../store.js';
import { renderMarkdown } from '../markdown.js';
import './pixel-agent-stage.js';
import './agent-mascot.js';

export class RunConsole extends HTMLElement {
    connectedCallback() {
        this.innerHTML = `
            <div style="display: flex; flex-direction: column; gap: 1rem;">
                <!-- Widget Cyber-Atelier 16-Bit -->
                <pixel-agent-stage id="pixel-stage"></pixel-agent-stage>

                <div class="card" style="margin-bottom: 0;">
                    <div style="display: flex; justify-content: space-between; align-items: center; gap: 1rem;">
                        <div>
                            <h2>
                                <span style="display: inline-flex; align-items: center; justify-content: center; width: 24px; height: 24px; background: rgba(255,255,255,0.08); border-radius: 4px; color: #ffffff;">
                                    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2"></polygon></svg>
                                </span>
                                <span data-i18n="run.title">Console Opérationnelle & Streaming ReAct</span>
                            </h2>
                            <p class="card-desc" data-i18n="run.desc">Exécution d'instructions agentiques avec traçabilité complète et monitoring des modèles en direct.</p>
                        </div>
                        <div style="display: flex; align-items: center; gap: 0.75rem;">
                            <span id="run-status-pill" style="font-size: 0.72rem; font-family: var(--font-mono); padding: 0.2rem 0.6rem; border-radius: 999px; border: 1px solid var(--border-subtle); background: rgba(15, 23, 42, 0.75); color: var(--text-muted);">Prêt</span>
                            <agent-mascot id="run-mascot"></agent-mascot>
                        </div>
                    </div>
                    
                    <!-- Ligne 1 : Zone de saisie large et confortable -->
                    <div style="margin-bottom: 0.85rem; position: relative;">
                        <textarea id="prompt-input" rows="3" data-i18n-placeholder="run.prompt_placeholder" placeholder="Saisissez une instruction ou collez votre consigne ici (ex: Analyse ce rapport de synthèse, identifie les points clés et génère un livrable)..." style="width: 100%; min-height: 80px; padding: 0.85rem 1rem; background: rgba(15, 23, 42, 0.7); border: 1px solid var(--border-accent); border-radius: var(--radius-sm); color: var(--text-primary); font-family: var(--font-sans); font-size: 0.92rem; line-height: 1.5; outline: none; resize: vertical; box-sizing: border-box; transition: border-color var(--transition-fast);"></textarea>
                    </div>

                    <!-- Ligne 2 : Barre d'actions & Contrôle de Routage -->
                    <div style="display: flex; gap: 0.75rem; align-items: center; justify-content: space-between; flex-wrap: wrap; margin-bottom: 1rem; background: rgba(0, 0, 0, 0.25); border: 1px solid var(--border-subtle); padding: 0.6rem 0.85rem; border-radius: var(--radius-sm);">
                        
                        <!-- Groupe Gauche : Choix du Mode & Moteur -->
                        <div style="display: flex; align-items: center; gap: 0.6rem; flex-wrap: wrap;">
                            <span data-i18n="run.routing_label" style="font-size: 0.78rem; font-weight: 600; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.05em;">Modèle :</span>
                            <select id="backend-selector" style="background: rgba(15, 23, 42, 0.9); border: 1px solid var(--border-subtle); color: var(--accent-cyan); border-radius: var(--radius-sm); height: 36px; padding: 0 0.85rem; font-family: var(--font-mono); font-size: 0.82rem; cursor: pointer; outline: none; max-width: 280px;">
                                <option value="multiagent" data-i18n="run.route_multiagent">Mode Multi-Agents (Architecte + Worker + Critique)</option>
                            </select>
                            <select id="effort-selector" data-i18n-title="run.effort_title" title="Niveau de réflexion (Thinking / Reasoning)" style="background: rgba(15, 23, 42, 0.9); border: 1px solid var(--border-subtle); color: #a5b4fc; border-radius: var(--radius-sm); height: 36px; padding: 0 0.75rem; font-family: var(--font-mono); font-size: 0.82rem; cursor: pointer; outline: none;">
                                <option value="off" selected>Effort : Off</option>
                                <option value="low">Effort : Low</option>
                                <option value="medium">Effort : Medium</option>
                                <option value="high">Effort : High</option>
                                <option value="xhigh">Effort : XHigh</option>
                            </select>
                            <div title="Budget de contexte alloué au run (caractères avant compaction / alerte, jusqu'à 4M ≈ 1M tokens)" style="display: inline-flex; align-items: center; gap: 0.45rem; background: rgba(15, 23, 42, 0.9); border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); height: 36px; padding: 0 0.65rem;">
                                <span style="font-size: 0.72rem; font-family: var(--font-mono); color: var(--text-muted);">Ctx:</span>
                                <input type="range" id="context-budget-slider" min="16000" max="4000000" step="16000" value="64000" style="width: 105px; accent-color: var(--accent-cyan); cursor: pointer;" />
                                <span id="context-budget-label" style="font-size: 0.72rem; font-family: var(--font-mono); color: var(--accent-cyan); min-width: 52px; text-align: right;">64k</span>
                            </div>
                            <input type="text" id="output-dir-input" data-i18n-placeholder="run.output_dir_ph" data-i18n-title="run.output_dir_title" placeholder="Dossier cible (défaut : Documents\\Earnest)" title="Dossier de sortie optionnel pour les livrables (laisser vide pour Documents\\Earnest)" style="background: rgba(15, 23, 42, 0.9); border: 1px solid var(--border-subtle); color: var(--text-primary); border-radius: var(--radius-sm); height: 36px; padding: 0 0.75rem; font-family: var(--font-mono); font-size: 0.78rem; width: 220px; outline: none;" />
                        </div>

                        <!-- Groupe Droit : Pièce jointe, Micro et Boutons d'Exécution -->
                        <div style="display: flex; align-items: center; gap: 0.6rem;">
                            <label class="btn-attach" data-i18n-title="run.attach_title" title="Joindre un fichier (Image, PDF, Word, Code)" style="height: 36px; display: inline-flex; align-items: center; justify-content: center; padding: 0 0.85rem; color: #ffffff;">
                                <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21.44 11.05l-9.19 9.19a6 6 0 0 1-8.49-8.49l9.19-9.19a4 4 0 0 1 5.66 5.66l-9.2 9.19a2 2 0 0 1-2.83-2.83l8.49-8.48"></path></svg>
                                <input type="file" id="file-input" style="display: none;" />
                            </label>
                            
                            <button id="btn-run-mic" class="btn-attach" style="cursor: pointer; height: 36px; display: inline-flex; align-items: center; justify-content: center; padding: 0 0.85rem; color: #ffffff;" data-i18n-title="run.mic_title" title="Dictée Vocale du Prompt">
                                <span id="run-mic-icon" style="display: inline-flex; align-items: center;">
                                    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 1a3 3 0 0 0-3 3v8a3 3 0 0 0 6 0V4a3 3 0 0 0-3-3z"></path><path d="M19 10v2a7 7 0 0 1-14 0v-2"></path><line x1="12" y1="19" x2="12" y2="23"></line><line x1="8" y1="23" x2="16" y2="23"></line></svg>
                                </span>
                            </button>

                            <button class="btn-secondary" id="btn-cancel" style="display: none; height: 36px; padding: 0 1rem; background: rgba(244, 63, 94, 0.15); border-color: var(--accent-rose); color: var(--accent-rose); cursor: pointer;" data-i18n-title="run.stop_title" title="Interrompre le run en cours">
                                <span style="display: inline-flex; align-items: center; gap: 0.35rem;">
                                    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="2" ry="2"></rect></svg>
                                    <span data-i18n="run.stop">Arrêter</span>
                                </span>
                            </button>

                            <button class="btn-secondary" id="btn-notify-email" type="button" style="height: 36px; padding: 0 0.75rem; cursor: pointer; border-color: var(--border-subtle); color: var(--text-muted);" title="Envoyer le résultat par email à la fin du run">
                                <span>📧</span>
                            </button>

                            <button class="btn-secondary" id="btn-goal-mode" type="button" style="height: 36px; padding: 0 0.85rem; cursor: pointer; border-color: var(--border-subtle); color: var(--text-muted);" data-i18n-title="run.goal_title" title="Mode Goal : exécution autonome avec vérification finale obligatoire">
                                <span data-i18n="run.goal_btn">⚽ Goal</span>
                            </button>

                            <button class="btn-primary" id="btn-run" style="height: 36px; padding: 0 1.25rem;">
                                <span style="display: inline-flex; align-items: center; gap: 0.4rem;">
                                    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="5 3 19 12 5 21 5 3"></polygon></svg>
                                    <span data-i18n="run.execute">Exécuter</span>
                                </span>
                            </button>
                        </div>
                    </div>

                    <div id="attachment-preview" style="display: none; align-items: center; gap: 0.5rem; background: rgba(99, 102, 241, 0.1); border: 1px dashed var(--primary); padding: 0.4rem 0.85rem; border-radius: var(--radius-sm); margin-bottom: 1rem; font-size: 0.82rem;">
                        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21.44 11.05l-9.19 9.19a6 6 0 0 1-8.49-8.49l9.19-9.19a4 4 0 0 1 5.66 5.66l-9.2 9.19a2 2 0 0 1-2.83-2.83l8.49-8.48"></path></svg>
                        <span data-i18n="run.attached_label">Fichier joint :</span>
                        <strong id="attachment-name" style="color: var(--accent-cyan);"></strong>
                        <button id="btn-remove-att" style="background: none; border: none; color: var(--accent-rose); cursor: pointer; margin-left: auto; display: flex; align-items: center; gap: 0.25rem;">
                            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="18" y1="6" x2="6" y2="18"></line><line x1="6" y1="6" x2="18" y2="18"></line></svg>
                            <span data-i18n="run.remove_att">Retirer</span>
                        </button>
                    </div>

                    <!-- Bannière d'approbation Human-In-The-Loop (HITL / Shell-Guard) -->
                    <div id="approval-banner" class="hitl-banner" style="display: none;">
                        <div style="display: flex; align-items: center; gap: 0.5rem; color: var(--error); font-weight: 700; margin-bottom: 0.4rem; font-family: var(--font-mono); font-size: 0.85rem;">
                            <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10.29 3.86L1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z"></path><line x1="12" y1="9" x2="12" y2="13"></line><line x1="12" y1="17" x2="12.01" y2="17"></line></svg>
                            <span id="approval-title" data-i18n="run.hitl_title">COMMANDE INTERCEPTÉE PAR SHELL-GUARD</span>
                        </div>
                        <div id="approval-reason-text" style="color: var(--text-primary); font-size: 0.82rem; margin-bottom: 0.4rem;">
                            L'agent souhaite exécuter une commande bloquée :
                        </div>
                        <pre id="approval-command-text" style="background: rgba(0,0,0,0.5); padding: 0.5rem; border-radius: 4px; color: #fde68a; overflow-x: auto; font-size: 0.78rem; margin-bottom: 0.45rem; white-space: pre-wrap;"></pre>
                        <div id="approval-scope-note" style="color: var(--text-muted); font-size: 0.74rem; margin-bottom: 0.65rem;"></div>
                        <div style="display: flex; gap: 0.65rem;">
                            <button id="btn-approve" class="btn-primary" style="background: var(--accent-emerald); border-color: var(--accent-emerald); font-size: 0.78rem; padding: 0.35rem 0.85rem; cursor: pointer; display: inline-flex; align-items: center; gap: 0.35rem;">
                                <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12"></polyline></svg>
                                🔓 Débloquer (session + ce dossier)
                            </button>
                            <button id="btn-reject" class="btn-secondary" style="background: rgba(244, 63, 94, 0.2); border-color: var(--accent-rose); color: var(--accent-rose); font-size: 0.78rem; padding: 0.35rem 0.85rem; cursor: pointer; display: inline-flex; align-items: center; gap: 0.35rem;">
                                <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><line x1="18" y1="6" x2="6" y2="18"></line><line x1="6" y1="6" x2="18" y2="18"></line></svg>
                                Refuser (forcer alternative)
                            </button>
                        </div>
                    </div>

                    <!-- Bannière ask_user (question/rectification en cours de run) -->
                    <div id="ask-user-banner" class="hitl-banner" style="display: none; border-color: var(--accent-cyan); background: rgba(14, 165, 233, 0.08);">
                        <div style="display: flex; align-items: center; gap: 0.5rem; color: var(--accent-cyan); font-weight: 700; margin-bottom: 0.4rem; font-family: var(--font-mono); font-size: 0.85rem;">
                            <span>💬 L'AGENT DEMANDE UNE PRÉCISION / RECTIFICATION</span>
                        </div>
                        <div id="ask-user-context" style="color: var(--text-muted); font-size: 0.76rem; margin-bottom: 0.35rem; display: none;"></div>
                        <div id="ask-user-question" style="color: var(--text-primary); font-size: 0.86rem; font-weight: 600; margin-bottom: 0.55rem; white-space: pre-wrap;"></div>
                        <div id="ask-user-options" style="display: flex; flex-wrap: wrap; gap: 0.4rem; margin-bottom: 0.55rem;"></div>
                        <div style="display: flex; gap: 0.5rem; align-items: center;">
                            <input id="ask-user-input" type="text" placeholder="Votre réponse ou instruction pour rectifier le run..." style="flex: 1; background: rgba(0,0,0,0.35); border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); color: var(--text-primary); padding: 0.4rem 0.65rem; font-size: 0.82rem;" />
                            <button id="btn-ask-send" class="btn-primary" style="font-size: 0.78rem; padding: 0.4rem 0.9rem; cursor: pointer;">Envoyer</button>
                        </div>
                    </div>

                    <!-- Panneau Plan d'étapes en direct (update_plan) -->
                    <div id="plan-panel" style="display: none; margin-bottom: 0.75rem; padding: 0.6rem 0.85rem; background: rgba(99, 102, 241, 0.07); border: 1px solid var(--border-subtle); border-radius: var(--radius-sm); font-size: 0.8rem;">
                        <div style="display: flex; justify-content: space-between; align-items: center; margin-bottom: 0.4rem; font-weight: 600; color: var(--text-primary);">
                            <span>📋 Plan d'exécution</span>
                            <span id="plan-progress" style="font-family: var(--font-mono); color: var(--accent-cyan); font-size: 0.75rem;"></span>
                        </div>
                        <div id="plan-steps-list" style="display: flex; flex-direction: column; gap: 0.25rem;"></div>
                        <div id="plan-note" style="margin-top: 0.35rem; color: var(--text-muted); font-size: 0.74rem; display: none;"></div>
                    </div>

                    <div class="terminal-box" id="terminal">
                        <div style="color: var(--text-muted); display: flex; align-items: center; gap: 0.5rem;">
                            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="opacity: 0.6;"><polyline points="9 18 15 12 9 6"></polyline></svg>
                            En attente d'une tâche. Saisissez une instruction ci-dessus.
                        </div>
                    </div>
                </div>
            </div>
        `;

        const terminal = this.querySelector('#terminal');
        if (window.__earnest_terminal_html) {
            terminal.innerHTML = window.__earnest_terminal_html;
        } else {
            this.renderStartupHealthCheck();
        }

        const btn = this.querySelector('#btn-run');
        const backendSel = this.querySelector('#backend-selector');
        const effortSel = this.querySelector('#effort-selector');
        const budgetSlider = this.querySelector('#context-budget-slider');
        const budgetLabel = this.querySelector('#context-budget-label');

        const updateBudgetUI = (val) => {
            const num = parseInt(val, 10) || 64000;
            if (budgetSlider) budgetSlider.value = String(num);
            if (budgetLabel) {
                budgetLabel.textContent = num >= 1000000
                    ? `${(num / 1000000).toFixed(1)}M`
                    : `${Math.round(num / 1000)}k`;
            }
        };
        const savedBudget = localStorage.getItem('earnest_context_budget_chars');
        updateBudgetUI(savedBudget || 64000);
        if (budgetSlider) {
            budgetSlider.addEventListener('input', () => {
                updateBudgetUI(budgetSlider.value);
                localStorage.setItem('earnest_context_budget_chars', budgetSlider.value);
            });
        }

        const loadProviderOptions = async () => {
            if (!backendSel) return;
            const prev = (backendSel.value && backendSel.value !== 'auto')
                ? backendSel.value
                : (localStorage.getItem('earnest_ops_backend') || '');
            try {
                const res = await fetch('/api/model_providers');
                const list = await res.json();
                if (!Array.isArray(list)) return;
                const enabled = list.filter(p => p.is_enabled);
                backendSel.innerHTML = '';
                const roleTag = (r) => r === 'architect' ? '🧠 Architecte' : (r === 'critic' ? '🔍 Critique' : '⚙️ Worker');
                enabled.forEach(p => {
                    const opt = document.createElement('option');
                    opt.value = p.id;
                    opt.textContent = `${p.name} (${p.model}) · ${roleTag(p.role)}`;
                    backendSel.appendChild(opt);
                });
                const multiOpt = document.createElement('option');
                multiOpt.value = 'multiagent';
                multiOpt.textContent = 'Mode Multi-Agents (Architecte + Worker + Critique)';
                backendSel.appendChild(multiOpt);

                const hasPrev = prev && prev !== 'auto' && Array.from(backendSel.options).some(o => o.value === prev);
                if (hasPrev) {
                    backendSel.value = prev;
                } else {
                    const defaultWorker = enabled.find(p => (p.role || 'worker') === 'worker') || enabled[0];
                    if (defaultWorker) backendSel.value = defaultWorker.id;
                }
            } catch (_) {}
        };
        if (backendSel) {
            backendSel.addEventListener('change', () => {
                localStorage.setItem('earnest_ops_backend', backendSel.value);
            });
        }
        window.addEventListener('earnest:models_updated', loadProviderOptions);
        loadProviderOptions();
        const formatEffortLabel = (v) => {
            const labels = { off: 'Off', on: 'On', low: 'Low', medium: 'Medium', high: 'High', xhigh: 'XHigh', max: 'Max' };
            return `Effort : ${labels[v] || v.toUpperCase()}`;
        };
        const refreshEffortOptions = async () => {
            if (!effortSel) return;
            const routing = backendSel ? backendSel.value : 'auto';
            const prev = effortSel.value || localStorage.getItem('earnest_ops_effort') || 'off';
            try {
                const res = await fetch(`/api/models/effort?routing=${encodeURIComponent(routing)}`);
                if (!res.ok) return;
                const data = await res.json();
                const levels = Array.isArray(data.levels) && data.levels.length > 0 ? data.levels : ['off', 'low', 'medium', 'high'];
                effortSel.innerHTML = '';
                for (const lvl of levels) {
                    const opt = document.createElement('option');
                    opt.value = lvl;
                    opt.textContent = formatEffortLabel(lvl);
                    effortSel.appendChild(opt);
                }
                if (levels.includes(prev)) {
                    effortSel.value = prev;
                } else {
                    effortSel.value = levels.includes('off') ? 'off' : levels[0];
                }
                if (data.model) {
                    effortSel.title = `Niveau de réflexion pour ${data.model} (${levels.join(', ')})`;
                }
            } catch (_) {}
        };
        if (effortSel) {
            effortSel.addEventListener('change', () => {
                localStorage.setItem('earnest_ops_effort', effortSel.value);
            });
        }
        if (backendSel) {
            backendSel.addEventListener('change', refreshEffortOptions);
        }
        refreshEffortOptions();
        this.notifyEmail = false;
        const mailBtn = this.querySelector('#btn-notify-email');
        if (mailBtn) {
            mailBtn.addEventListener('click', () => {
                this.notifyEmail = !this.notifyEmail;
                mailBtn.style.borderColor = this.notifyEmail ? '#38bdf8' : 'var(--border-subtle)';
                mailBtn.style.background = this.notifyEmail ? 'rgba(56, 189, 248, 0.18)' : '';
                mailBtn.style.color = this.notifyEmail ? '#7dd3fc' : 'var(--text-muted)';
            });
        }
        this.goalMode = false;
        const goalBtn = this.querySelector('#btn-goal-mode');
        if (goalBtn) {
            goalBtn.addEventListener('click', () => {
                this.goalMode = !this.goalMode;
                goalBtn.style.borderColor = this.goalMode ? '#22c55e' : 'var(--border-subtle)';
                goalBtn.style.background = this.goalMode ? 'rgba(34, 197, 94, 0.18)' : '';
                goalBtn.style.color = this.goalMode ? '#4ade80' : 'var(--text-muted)';
                const mascot = this.querySelector('#run-mascot');
                if (mascot) mascot.setState(this.goalMode ? 'goal' : (localStorage.getItem('earnest_paranoid_mode') === 'true' ? 'paranoid' : 'sleep'));
            });
        }
        const btnCancel = this.querySelector('#btn-cancel');
        const input = this.querySelector('#prompt-input');
        const fileInput = this.querySelector('#file-input');
        const removeAttBtn = this.querySelector('#btn-remove-att');
        const approvalBanner = this.querySelector('#approval-banner');
        const btnApprove = this.querySelector('#btn-approve');
        const btnReject = this.querySelector('#btn-reject');

        this.currentAttachment = null;
        this.currentRunId = null;
        this.currentApprovalId = null;
        this.currentQuestionId = null;

        const askBanner = this.querySelector('#ask-user-banner');
        const askInput = this.querySelector('#ask-user-input');
        const btnAskSend = this.querySelector('#btn-ask-send');
        const sendAskAnswer = async (ansText) => {
            const answer = (ansText !== undefined ? ansText : (askInput ? askInput.value : '')).trim();
            if (!answer || !this.currentQuestionId) return;
            if (askBanner) askBanner.style.display = 'none';
            if (askInput) askInput.value = '';
            const qid = this.currentQuestionId;
            this.currentQuestionId = null;
            await fetch('/api/run/answer', {
                method: 'POST',
                headers: {'Content-Type': 'application/json'},
                body: JSON.stringify({ question_id: qid, answer })
            });
            this.appendTrace('thought', `💬 Réponse envoyée à l'agent : "${answer}"`);
        };
        if (btnAskSend) {
            btnAskSend.addEventListener('click', () => sendAskAnswer());
        }
        if (askInput) {
            askInput.addEventListener('keydown', (e) => {
                if (e.key === 'Enter') {
                    e.preventDefault();
                    sendAskAnswer();
                }
            });
        }
        this._sendAskAnswer = sendAskAnswer;

        if (btnApprove) {
            btnApprove.addEventListener('click', async () => {
                approvalBanner.style.display = 'none';
                await fetch('/api/run/approve', {
                    method: 'POST',
                    headers: {'Content-Type': 'application/json'},
                    body: JSON.stringify({
                        run_id: this.currentRunId || '',
                        approval_id: this.currentApprovalId || '',
                        approved: true
                    })
                });
                this.currentApprovalId = null;
            });
        }

        if (btnReject) {
            btnReject.addEventListener('click', async () => {
                approvalBanner.style.display = 'none';
                await fetch('/api/run/approve', {
                    method: 'POST',
                    headers: {'Content-Type': 'application/json'},
                    body: JSON.stringify({
                        run_id: this.currentRunId || '',
                        approval_id: this.currentApprovalId || '',
                        approved: false
                    })
                });
                this.currentApprovalId = null;
            });
        }

        if (btnCancel) {
            btnCancel.addEventListener('click', async () => {
                if (this.currentRunId) {
                    btnCancel.disabled = true;
                    btnCancel.textContent = 'Arrêt...';
                    try {
                        await fetch('/api/run/abort', {
                            method: 'POST',
                            headers: {'Content-Type': 'application/json'},
                            body: JSON.stringify({ run_id: this.currentRunId })
                        });
                    } catch (e) {
                        console.error('Abort error', e);
                    }
                }
            });
        }

        fileInput.addEventListener('change', (e) => {
            const file = e.target.files[0];
            if (!file) return;

            const reader = new FileReader();
            reader.onload = () => {
                this.currentAttachment = {
                    name: file.name,
                    data: reader.result
                };
                this.querySelector('#attachment-name').textContent = `${file.name} (${Math.round(file.size/1024)} KB)`;
                this.querySelector('#attachment-preview').style.display = 'flex';
            };
            reader.readAsDataURL(file);
        });

        removeAttBtn.addEventListener('click', () => {
            this.currentAttachment = null;
            fileInput.value = '';
            this.querySelector('#attachment-preview').style.display = 'none';
        });

        btn.addEventListener('click', () => this.startRun());
        input.addEventListener('keydown', (e) => {
            if (e.key === 'Enter' && (e.ctrlKey || !e.shiftKey)) {
                e.preventDefault();
                this.startRun();
            }
        });

        // Dictée vocale universelle (MediaRecorder + Whisper local, compatible Firefox, Chrome, Edge)
        const micBtn = this.querySelector('#btn-run-mic');
        const micIcon = this.querySelector('#run-mic-icon');
        let mediaRecorder = null;
        let audioChunks = [];
        let isRecording = false;

        if (micBtn) {
            micBtn.addEventListener('click', async () => {
                if (!isRecording) {
                    if (window.ensureWhisperReady && !(await window.ensureWhisperReady())) return;
                    try {
                        const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
                        audioChunks = [];
                        mediaRecorder = new MediaRecorder(stream);
                        mediaRecorder.ondataavailable = (e) => {
                            if (e.data.size > 0) audioChunks.push(e.data);
                        };
                        mediaRecorder.onstop = async () => {
                            stream.getTracks().forEach(t => t.stop());
                            const audioBlob = new Blob(audioChunks, { type: 'audio/webm' });
                            micIcon.innerHTML = `<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="animation: spin 1s linear infinite;"><path d="M21.5 2v6h-6M21.34 15.57a10 10 0 1 1-.57-8.38l5.67-5.67"/></svg>`;
                            micBtn.style.borderColor = 'var(--accent-amber)';

                            // Conversion en WAV 16kHz base64 pour /api/transcribe
                            try {
                                const base64Audio = window.blobToWavBase64
                                    ? await window.blobToWavBase64(audioBlob)
                                    : await new Promise(r => { const fr = new FileReader(); fr.onloadend = () => r(fr.result); fr.readAsDataURL(audioBlob); });
                                const res = await fetch('/api/transcribe', {
                                    method: 'POST',
                                    headers: {'Content-Type': 'application/json'},
                                    body: JSON.stringify({ audio_base64: base64Audio })
                                });
                                const data = await res.json();
                                if (data.status === 'ok' && data.text) {
                                    input.value = (input.value ? input.value + ' ' : '') + data.text;
                                } else if (data.error) {
                                    alert(`Erreur Whisper: ${data.error}`);
                                }
                            } catch (err) {
                                alert(`Erreur transcription réseau: ${err.message}`);
                            } finally {
                                micIcon.innerHTML = `<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 1a3 3 0 0 0-3 3v8a3 3 0 0 0 6 0V4a3 3 0 0 0-3-3z"></path><path d="M19 10v1a7 7 0 0 1-14 0v-1"></path><line x1="12" y1="19" x2="12" y2="23"></line><line x1="8" y1="23" x2="16" y2="23"></line></svg>`;
                                micBtn.style.borderColor = 'var(--border-subtle)';
                            }
                        };

                        mediaRecorder.start();
                        isRecording = true;
                        micBtn.style.borderColor = 'var(--accent-rose)';
                        micIcon.innerHTML = `<span style="display:inline-block; width:10px; height:10px; border-radius:50%; background:var(--accent-rose); animation: pulse 1s infinite;"></span>`;
                    } catch (err) {
                        alert(`Accès microphone impossible : ${err.name} - ${err.message}`);
                        micIcon.innerHTML = `<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 1a3 3 0 0 0-3 3v8a3 3 0 0 0 6 0V4a3 3 0 0 0-3-3z"></path><path d="M19 10v1a7 7 0 0 1-14 0v-1"></path><line x1="12" y1="19" x2="12" y2="23"></line><line x1="8" y1="23" x2="16" y2="23"></line></svg>`;
                        micBtn.style.borderColor = 'var(--border-subtle)';
                    }
                } else {
                    if (mediaRecorder && mediaRecorder.state !== 'inactive') {
                        mediaRecorder.stop();
                    }
                    isRecording = false;
                }
            });
        }
    }

    async startRun() {
        const promptInput = this.querySelector('#prompt-input');
        const terminal = this.querySelector('#terminal');
        const btn = this.querySelector('#btn-run');
        this.notifyEmail = false;
        const mailBtn = this.querySelector('#btn-notify-email');
        if (mailBtn) {
            mailBtn.addEventListener('click', () => {
                this.notifyEmail = !this.notifyEmail;
                mailBtn.style.borderColor = this.notifyEmail ? '#38bdf8' : 'var(--border-subtle)';
                mailBtn.style.background = this.notifyEmail ? 'rgba(56, 189, 248, 0.18)' : '';
                mailBtn.style.color = this.notifyEmail ? '#7dd3fc' : 'var(--text-muted)';
            });
        }
        this.goalMode = false;
        const goalBtn = this.querySelector('#btn-goal-mode');
        if (goalBtn) {
            goalBtn.addEventListener('click', () => {
                this.goalMode = !this.goalMode;
                goalBtn.style.borderColor = this.goalMode ? '#22c55e' : 'var(--border-subtle)';
                goalBtn.style.background = this.goalMode ? 'rgba(34, 197, 94, 0.18)' : '';
                goalBtn.style.color = this.goalMode ? '#4ade80' : 'var(--text-muted)';
                const mascot = this.querySelector('#run-mascot');
                if (mascot) mascot.setState(this.goalMode ? 'goal' : (localStorage.getItem('earnest_paranoid_mode') === 'true' ? 'paranoid' : 'sleep'));
            });
        }
        const btnCancel = this.querySelector('#btn-cancel');
        const pixelStage = this.querySelector('#pixel-stage');
        const mascot = this.querySelector('#run-mascot');
        const selector = this.querySelector('#backend-selector');
        const prompt = promptInput.value.trim();
        if (!prompt) return;

        const setStatusPill = (text, tone = 'idle') => {
            const pill = this.querySelector('#run-status-pill');
            if (!pill) return;
            pill.textContent = text;
            const tones = {
                idle: { color: 'var(--text-muted)', border: 'var(--border-subtle)', bg: 'rgba(15, 23, 42, 0.75)' },
                thinking: { color: '#fbbf24', border: 'rgba(251, 191, 36, 0.45)', bg: 'rgba(251, 191, 36, 0.12)' },
                tool: { color: '#38bdf8', border: 'rgba(56, 189, 248, 0.45)', bg: 'rgba(56, 189, 248, 0.12)' },
                warning: { color: '#fb923c', border: 'rgba(251, 146, 60, 0.6)', bg: 'rgba(251, 146, 60, 0.16)' },
                done: { color: '#34d399', border: 'rgba(52, 211, 153, 0.45)', bg: 'rgba(52, 211, 153, 0.12)' },
                error: { color: '#f87171', border: 'rgba(248, 113, 113, 0.5)', bg: 'rgba(248, 113, 113, 0.14)' },
            };
            const st = tones[tone] || tones.idle;
            pill.style.color = st.color;
            pill.style.borderColor = st.border;
            pill.style.background = st.bg;
        };
        this._setStatusPill = setStatusPill;

        btn.disabled = true;
        setStatusPill('En réflexion…', 'thinking');
        btn.innerHTML = `<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="animation: spin 1s linear infinite;"><path d="M21.5 2v6h-6M21.34 15.57a10 10 0 1 1-.57-8.38l5.67-5.67"/></svg> Inférence...`;
        if (btnCancel) {
            btnCancel.style.display = 'inline-flex';
            btnCancel.disabled = false;
            btnCancel.innerHTML = `<svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor"><rect x="6" y="6" width="12" height="12" rx="2"></rect></svg> Stop`;
        }
        terminal.innerHTML = '';
        this.appendTrace('thought', `Démarrage de la tâche : "${prompt}"`);
        if (pixelStage) pixelStage.setAgentState('thought', '', selector ? selector.value : 'ollama');
        const isParanoid = localStorage.getItem('earnest_paranoid_mode') === 'true';
        document.body.classList.toggle('paranoid-mode', isParanoid);
        if (mascot) mascot.setState(this.goalMode ? 'goal' : (isParanoid ? 'paranoid' : 'think'));

        try {
            const effortSelector = this.querySelector('#effort-selector');
            const budgetSliderEl = this.querySelector('#context-budget-slider');
            const outputDirInput = this.querySelector('#output-dir-input');
            const outputDirVal = outputDirInput ? outputDirInput.value.trim() : '';
            const defaultDir = localStorage.getItem('earnest_default_output_dir') || '';
            const paranoidMode = localStorage.getItem('earnest_paranoid_mode') === 'true';
            const selectedBackend = selector ? selector.value : 'auto';
            const payload = {
                prompt,
                project_id: 'default_workspace',
                backend: selectedBackend,
                provider_id: (selectedBackend && selectedBackend !== 'auto' && selectedBackend !== 'multiagent') ? selectedBackend : null,
                max_context_chars: budgetSliderEl ? parseInt(budgetSliderEl.value, 10) : 64000,
                think_effort: effortSelector ? effortSelector.value : 'off',
                output_dir: outputDirVal || defaultDir || null,
                paranoid_mode: paranoidMode,
                goal_mode: !!this.goalMode,
                notify_email: !!this.notifyEmail,
                attachment: this.currentAttachment
            };

            const response = await fetch('/api/run/stream', {
                method: 'POST',
                headers: {'Content-Type': 'application/json'},
                body: JSON.stringify(payload)
            });

            if (!response.ok) {
                const err = await response.json();
                this.appendTrace('error', `Erreur: ${err.detail || err.error}`);
                if (pixelStage) pixelStage.setAgentState('error');
                return;
            }

            const reader = response.body.getReader();
            const decoder = new TextDecoder('utf-8');
            let buffer = '';

            sseLoop: while (true) {
                const { done, value } = await reader.read();
                if (done) break;

                buffer += decoder.decode(value, { stream: true });
                const parts = buffer.split('\n\n');
                buffer = parts.pop(); // Conserver le fragment incomplet

                for (const part of parts) {
                    if (!part.trim()) continue;
                    const lines = part.split('\n');
                    let eventType = 'message';
                    let dataText = '';

                    for (const line of lines) {
                        if (line.startsWith('event: ')) eventType = line.substring(7).trim();
                        else if (line.startsWith('data: ')) dataText = line.substring(6).trim();
                    }

                    if (!dataText) continue;
                    const data = JSON.parse(dataText);

                    if (eventType === 'init') {
                        this.currentRunId = data.run_id;
                    } else if (eventType === 'approval_request') {
                        this.currentApprovalId = data.approval_id || '';
                        const banner = this.querySelector('#approval-banner');
                        const cmdText = this.querySelector('#approval-command-text');
                        const reasonText = this.querySelector('#approval-reason-text');
                        const scopeNote = this.querySelector('#approval-scope-note');
                        const titleEl = this.querySelector('#approval-title');
                        if (banner && cmdText) {
                            if (titleEl) {
                                titleEl.textContent = data.kind === 'dangerous'
                                    ? '🛑 COMMANDE CRITIQUE INTERCEPTÉE PAR SHELL-GUARD'
                                    : '🛡️ COMMANDE INTERACTIVE INTERCEPTÉE PAR SHELL-GUARD';
                            }
                            if (reasonText) {
                                reasonText.textContent = `${data.reason || 'Commande bloquée'}${data.suggestion ? ' — Alternative : ' + data.suggestion : ''}`;
                            }
                            if (scopeNote) {
                                scopeNote.textContent = `📁 Portée du déblocage : session en cours uniquement, limitée au dossier ${data.workspace || '.'}`;
                            }
                            cmdText.textContent = data.command;
                            banner.style.display = 'block';
                        }
                        this.appendTrace('thought', `⏸️ Shell-Guard attend votre décision pour \`${data.command}\` (${data.workspace || '.'})`);
                    } else if (eventType === 'ask_user') {
                        this.currentQuestionId = data.question_id || '';
                        const banner = this.querySelector('#ask-user-banner');
                        const qEl = this.querySelector('#ask-user-question');
                        const ctxEl = this.querySelector('#ask-user-context');
                        const optsEl = this.querySelector('#ask-user-options');
                        const inp = this.querySelector('#ask-user-input');
                        if (banner && qEl) {
                            qEl.textContent = data.question || '';
                            if (ctxEl) {
                                ctxEl.textContent = data.context || '';
                                ctxEl.style.display = data.context ? 'block' : 'none';
                            }
                            if (optsEl) {
                                optsEl.innerHTML = '';
                                (data.options || []).forEach((opt) => {
                                    const b = document.createElement('button');
                                    b.className = 'btn-secondary';
                                    b.style.cssText = 'font-size:0.75rem;padding:0.28rem 0.65rem;cursor:pointer;';
                                    b.textContent = opt;
                                    b.addEventListener('click', () => this._sendAskAnswer && this._sendAskAnswer(opt));
                                    optsEl.appendChild(b);
                                });
                            }
                            banner.style.display = 'block';
                            if (inp) inp.focus();
                        }
                        this.appendTrace('thought', `💬 En attente de votre réponse : ${data.question || ''}`);
                    } else if (eventType === 'plan_update') {
                        this._lastPlan = data;
                        this.renderPlanPanel(data);
                    } else if (eventType === 'trace') {
                        const t = data;
                        const prefix = t.tool_name ? `[${t.tool_name}]` : `[${t.step_type.toUpperCase()}]`;
                        this.appendTrace(t.step_type, `${prefix} ${t.payload}`, t.timestamp);
                        if (this._setStatusPill) {
                            if (t.step_type === 'context_warning') {
                                this._setStatusPill('⚠️ Contexte saturé', 'warning');
                            } else if (t.step_type === 'tool_call') {
                                this._setStatusPill(`Outil : ${t.tool_name || 'action'}`, 'tool');
                            } else if (t.step_type === 'thought') {
                                this._setStatusPill('En réflexion…', 'thinking');
                            } else if (t.step_type === 'answer') {
                                this._setStatusPill('Terminé', 'done');
                            }
                        }
                        if (pixelStage) pixelStage.setAgentState(t.step_type, t.tool_name || '', t.active_backend || 'ollama');
                    } else if (eventType === 'completed') {
                        if (this._setStatusPill) this._setStatusPill('Terminé', 'done');
                        if (this._lastPlan && Array.isArray(this._lastPlan.steps) && this._lastPlan.steps.length > 0) {
                            const finalizedSteps = this._lastPlan.steps.map((s) =>
                                (s.status === 'pending' || s.status === 'in_progress') ? { ...s, status: 'done' } : s
                            );
                            const doneCount = finalizedSteps.filter((s) => s.status === 'done').length;
                            this.renderPlanPanel({
                                ...this._lastPlan,
                                steps: finalizedSteps,
                                done_count: doneCount,
                                total_count: finalizedSteps.length,
                            });
                            this._lastPlan = null;
                        }
                        if (pixelStage) pixelStage.setAgentState('answer', '', data.backend || 'ollama');
                        if (data.usage) {
                            this.appendUsageBanner(data.usage, data.backend);
                        }
                        reader.cancel().catch(() => {});
                        break sseLoop;
                    } else if (eventType === 'error') {
                        if (this._setStatusPill) this._setStatusPill('Erreur', 'error');
                        this.appendTrace('error', `Erreur: ${data.error}`);
                        if (pixelStage) pixelStage.setAgentState('error');
                        if (mascot) mascot.setState('sleep');
                        reader.cancel().catch(() => {});
                        break sseLoop;
                    }
                }
            }

            // Notifier le rafraîchissement des télémétries et des runs
            window.dispatchEvent(new CustomEvent('earnest:run_completed'));
        } catch (e) {
            this.appendTrace('error', `Erreur de communication : ${e.message}`);
            if (pixelStage) pixelStage.setAgentState('error');
        } finally {
            this._lastPlan = null;
            this.currentRunId = null;
            btn.disabled = false;
            btn.innerHTML = `<svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor"><polygon points="5 3 19 12 5 21 5 3"></polygon></svg> Exécuter`;
            if (btnCancel) btnCancel.style.display = 'none';
            const banner = this.querySelector('#approval-banner');
            if (banner) banner.style.display = 'none';
            const askBannerEl = this.querySelector('#ask-user-banner');
            if (askBannerEl) askBannerEl.style.display = 'none';
            // Conserver le contenu terminal en mémoire session
            window.__earnest_terminal_html = terminal.innerHTML;
        }
    }

    renderPlanPanel(data) {
        const panel = this.querySelector('#plan-panel');
        const listEl = this.querySelector('#plan-steps-list');
        const progEl = this.querySelector('#plan-progress');
        const noteEl = this.querySelector('#plan-note');
        if (!panel || !listEl) return;
        const icons = { pending: '⏳', in_progress: '🔄', done: '✅', failed: '❌', skipped: '⏭️' };
        listEl.innerHTML = (data.steps || []).map((s) =>
            `<div style="display:flex;gap:0.45rem;align-items:center;"><span>${icons[s.status] || '⏳'}</span><span style="${s.status === 'done' ? 'text-decoration:line-through;opacity:0.7;' : ''}">${this.escapeHtml ? this.escapeHtml(s.title) : s.title}</span></div>`
        ).join('');
        if (progEl) progEl.textContent = `${data.done_count || 0}/${data.total_count || 0}`;
        if (noteEl) {
            noteEl.textContent = data.note || '';
            noteEl.style.display = data.note ? 'block' : 'none';
        }
        panel.style.display = 'block';
    }

    appendUsageBanner(usage, backend) {
        const terminal = this.querySelector('#terminal');
        const banner = document.createElement('div');
        banner.style.marginTop = '0.75rem';
        banner.style.padding = '0.5rem 0.85rem';
        banner.style.background = 'rgba(15, 23, 42, 0.7)';
        banner.style.border = '1px solid rgba(99, 102, 241, 0.3)';
        banner.style.borderRadius = 'var(--radius-sm)';
        banner.style.display = 'flex';
        banner.style.gap = '1.25rem';
        banner.style.fontSize = '0.78rem';
        banner.style.fontFamily = 'var(--font-mono)';
        banner.style.color = 'var(--text-secondary)';

        banner.innerHTML = `
            <span>Ouvrier: <strong style="color: var(--accent-cyan);">${(backend || 'ollama').toUpperCase()}</strong></span>
            <span>Durée: <strong style="color: var(--accent-emerald);">${usage.duration_ms || 0} ms</strong></span>
            <span>Tokens Prompt: <strong style="color: var(--text-primary);">${usage.prompt_tokens || 0}</strong></span>
            <span>Tokens Réponse: <strong style="color: var(--text-primary);">${usage.completion_tokens || 0}</strong></span>
            <span>Total Tokens: <strong style="color: var(--accent-amber);">${usage.total_tokens || 0}</strong></span>
        `;
        terminal.appendChild(banner);
        terminal.scrollTop = terminal.scrollHeight;
    }

    async renderStartupHealthCheck() {
        const terminal = this.querySelector('#terminal');
        try {
            const telemetry = await store.getTelemetry();
            const backends = telemetry.backends || [];

            const card = document.createElement('div');
            card.style.cssText = `
                margin-top: 0.75rem;
                padding: 0.85rem 1rem;
                background: rgba(15, 23, 42, 0.65);
                border: 1px solid rgba(99, 102, 241, 0.3);
                border-radius: var(--radius-sm);
                font-family: var(--font-mono);
                font-size: 0.78rem;
                line-height: 1.45;
                box-shadow: 0 4px 12px rgba(0,0,0,0.25);
            `;

            let bRows = '';
            for (const b of backends) {
                const isOk = b.is_online;
                const statusBadge = isOk 
                    ? `<span style="color: var(--accent-emerald); font-weight: bold;">EN LIGNE (${b.latency_ms} ms)</span>`
                    : `<span style="color: var(--accent-rose); font-weight: bold;">HORS-LIGNE</span>`;
                
                let modelsList = '';
                if (isOk && b.available_models && b.available_models.length > 0) {
                    const topModels = b.available_models.slice(0, 4).join(', ');
                    const extra = b.available_models.length > 4 ? ` <em style="color: var(--text-muted);">(+${b.available_models.length - 4} autres)</em>` : '';
                    modelsList = `<div style="padding-left: 1.2rem; color: #94a3b8; font-size: 0.72rem;">└─ Modèles : <span style="color: var(--accent-cyan);">${topModels}</span>${extra}</div>`;
                }

                bRows += `
                    <div style="margin-top: 0.35rem;">
                        <div style="display: flex; justify-content: space-between; align-items: center;">
                            <span><strong>${b.name}</strong></span>
                            ${statusBadge}
                        </div>
                        ${modelsList}
                    </div>
                `;
            }

            card.innerHTML = `
                <div style="display: flex; align-items: center; justify-content: space-between; border-bottom: 1px solid rgba(255,255,255,0.08); padding-bottom: 0.4rem; margin-bottom: 0.4rem;">
                    <div style="font-weight: 700; color: var(--accent-cyan); display: flex; align-items: center; gap: 0.4rem;">
                        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4.9 19.1C1 15.2 1 8.8 4.9 4.9"/><path d="M7.8 16.2c-2.3-2.3-2.3-6.1 0-8.5"/><circle cx="12" cy="12" r="2"/><path d="M16.2 7.8c2.3 2.3 2.3 6.1 0 8.5"/><path d="M19.1 4.9C23 8.8 23 15.2 19.1 19.1"/></svg>
                        BILAN SYSTÈME & MODÈLES EN LIGNE
                    </div>
                    </div>
                    <span style="font-size: 0.7rem; color: var(--text-muted);">${new Date().toLocaleTimeString('fr-FR')}</span>
                </div>
                <div style="margin-bottom: 0.35rem; color: var(--text-muted); font-size: 0.72rem;">
                    Hôte GPU : <span style="color: #cbd5e1;">${telemetry.gpu_target || 'Local'}</span> | Modèle actif par défaut : <span style="color: var(--primary); font-weight: 600;">${telemetry.current_model}</span>
                </div>
                ${bRows}
            `;

            terminal.appendChild(card);
            terminal.scrollTop = terminal.scrollHeight;
        } catch (e) {
            console.error('Erreur lors du bilan de démarrage', e);
        }
    }

    appendTrace(type, text, timestamp = null) {
        const terminal = this.querySelector('#terminal');
        const item = document.createElement('div');

        const now = timestamp || new Date().toLocaleTimeString('fr-FR', { hour: '2-digit', minute: '2-digit', second: '2-digit' });
        const timeBadge = `<span style="font-family: var(--font-mono); font-size: 0.7rem; color: var(--outline); margin-left: auto;">[${now}]</span>`;

        if (type === 'answer') {
            item.className = 'react-step-node react-node-answer';
            const cleanText = text.replace(/^\[ANSWER\]\s*/, '').replace(/^🏁 Réponse finale : \n?/, '');
            item.innerHTML = `
                <div class="react-node-header">
                    <div class="react-node-title">
                        <span class="react-node-pip"></span>
                        <span>RÉPONSE FINALE</span>
                    </div>
                    ${timeBadge}
                </div>
                <div class="react-node-body"></div>
            `;
            const bodyEl = item.querySelector('.react-node-body');
            if (bodyEl && bodyEl.attachShadow) {
                const shadow = bodyEl.attachShadow({ mode: 'open' });
                shadow.innerHTML = `<style>:host{display:block;color:#e2e8f0;font-family:var(--font-sans,sans-serif);line-height:1.55;} a{color:#38bdf8;} pre,code{background:rgba(15,23,42,0.8);border-radius:4px;padding:2px 5px;} table{border-collapse:collapse;width:100%;} th,td{border:1px solid rgba(148,163,184,0.25);padding:6px 10px;text-align:left;}</style>${renderMarkdown(cleanText)}`;
            } else if (bodyEl) {
                bodyEl.innerHTML = renderMarkdown(cleanText);
            }
        } else if (type === 'thought') {
            item.className = 'react-step-node react-node-thought';
            const cleanText = text.replace(/^\[THOUGHT\]\s*/, '');
            item.innerHTML = `
                <div class="react-node-header">
                    <div class="react-node-title">
                        <span class="react-node-pip"></span>
                        <span>CHAIN OF THOUGHT • PENSÉE</span>
                    </div>
                    ${timeBadge}
                </div>
                <div class="react-node-body">${renderMarkdown(cleanText)}</div>
            `;
        } else if (type === 'tool_call') {
            item.className = 'react-step-node react-node-tool-call';
            const toolName = text.split(']')[0].replace('[', '') || 'ACTION';
            const rawPayload = text.split(']').slice(1).join(']').trim();
            item.innerHTML = `
                <div class="react-node-header">
                    <div class="react-node-title">
                        <span class="react-node-pip"></span>
                        <span>TOOL CALL • ${toolName}</span>
                    </div>
                    ${timeBadge}
                </div>
                <div class="react-code-snippet">${rawPayload}</div>
            `;
        } else if (type === 'tool_output') {
            item.className = 'react-step-node react-node-tool-output';
            const toolName = text.split(']')[0].replace('[', '') || 'OUTPUT';
            const rawPayload = text.split(']').slice(1).join(']').trim();
            item.innerHTML = `
                <details style="cursor: pointer;" open>
                    <summary class="react-node-header" style="outline: none;">
                        <div class="react-node-title">
                            <span class="react-node-pip"></span>
                            <span>TOOL OUTPUT • ${toolName} (${rawPayload.length} octets)</span>
                        </div>
                        ${timeBadge}
                    </summary>
                    <div class="react-code-snippet" style="margin-top: 0.5rem; max-height: 250px; overflow-y: auto; white-space: pre-wrap; font-size: 0.78rem;">${rawPayload}</div>
                </details>
            `;
        } else if (type === 'context_warning') {
            item.className = 'react-step-node react-node-error';
            item.style.borderColor = 'rgba(251, 146, 60, 0.7)';
            item.style.background = 'rgba(251, 146, 60, 0.1)';
            item.innerHTML = `
                <div class="react-node-header">
                    <div class="react-node-title" style="color: #fb923c;">
                        <span class="react-node-pip" style="background: #fb923c;"></span>
                        <span>⚠️ ALERTE CONTEXTE</span>
                    </div>
                    ${timeBadge}
                </div>
                <div class="react-node-body" style="color: #fed7aa;">${text.replace(/^\[CONTEXT_WARNING\]\s*/, '')}</div>
            `;
        } else if (type === 'error') {
            item.className = 'react-step-node react-node-error';
            item.innerHTML = `
                <div class="react-node-header">
                    <div class="react-node-title">
                        <span class="react-node-pip"></span>
                        <span>ERREUR D'EXÉCUTION</span>
                    </div>
                    ${timeBadge}
                </div>
                <div class="react-node-body" style="color: var(--error);">${text}</div>
            `;
        } else {
            item.className = 'react-step-node';
            item.textContent = text;
        }

        terminal.appendChild(item);
        terminal.scrollTop = terminal.scrollHeight;
        window.__earnest_terminal_html = terminal.innerHTML;
    }
}
customElements.define('run-console', RunConsole);
