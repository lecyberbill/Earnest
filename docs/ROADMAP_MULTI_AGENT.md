# Roadmap — Délégation Multi-Agent (Copilote & Earnest IDE)

## 0. État actuel (socle déjà en place)
- **Bicéphale séquentiel** : `ask_architect` (escalade Mode 2 → Mode 3) et `delegate_to_worker` + `mode1_delegate_approve` (passage Architecte → Worker en Mode 1).
- **Isolation Git** : gestion de worktree shadow (`shadow_check`, `shadow_validate_and_merge`).
- **Briques prêtes** : base maison **`earnest-db`** (`crates/earnest-db`), `agent-scheduler`, `earnest-wf-engine` (`wf-core` / `wf-mcp`), base d'expérience `earnest-bcpe` (`kb.exe` / HTTP `:4190`), routage multi-backends (`Ollama` local + `DeepSeek` / OpenAI cloud).
- **Limite actuelle** : exécution **mono-worker séquentielle** (un seul agent actif dans Pair Programmer, pas de fan-out parallèle ni de supervision visuelle des sous-agents).

---

## Phase 1 — Sous-agents de recherche en parallèle (`read-only`)
**Objectif** : désengorger le contexte du Copilote principal (`131K`) et accélérer l'exploration.
- Ajouter un outil `spawn_subagent` (mode `read-only` sans écriture) avec types prédéfinis : `research` (codebase), `kb_auditor` (BCPE + mémoire), `test_inspector` (logs & diagnostics).
- Exécution concurrente bornée (2 à 4 workers) via threads / `agent-scheduler`, avec budget de steps/tokens par sous-agent.
- Retour d'un **résumé structuré** (fichiers, symboles, preuves) au Copilote coordinateur plutôt que des dumps bruts.

---

## Phase 2 — Workers d'écriture parallèles sur Shadow Worktrees
**Objectif** : paralléliser les tâches multi-fichiers sans conflit ni corruption du workspace.
- Étendre `delegate_to_worker` en `delegate_batch` / `shard_tasks` :
  - Chaque worker reçoit un **worktree shadow dédié** (`shadow/<run_id>/<worker_id>`) et un **périmètre de fichiers** (`owned_paths`) vérifié par `tool-guard`.
  - Possibilité de mixer les backends : ex. `Qwen4` local pour un shard + `DeepSeek` cloud pour un autre (ou file ordonnée si un seul GPU Ollama).
- Validation unitaire par worker (`shadow_check`) avant intégration séquentielle dans le workspace principal + détection automatique de chevauchement de fichiers.

---

## Phase 3 — Supervision, Reviewer indépendant & Bus inter-agents
**Objectif** : fiabiliser la qualité du code généré avant fusion.
- **Bus d'état léger** sur la base maison **`earnest-db`** (`crates/earnest-db`) pour tracer les échanges et statuts Coordinateur ↔ Workers ↔ Architecte (tables/collections `run_subagents`, `run_messages`).
- **Agent Reviewer** optionnel : lit le diff shadow d'un worker et les invariants du contrat (`Mode 2`) avant d'autoriser `shadow_validate_and_merge`.
- **Escalade ciblée** : si un worker boucle (`loop-detector` / `retry-budget`), pause du seul worker concerné et demande d'arbitrage au Coordinateur ou à l'utilisateur.

---

## Phase 4 — Interface Multi-Agent dans Earnest IDE
**Objectif** : rendre la délégation lisible et pilotable en un coup d'œil dans Tauri.
- **Arbre des agents actifs** dans Pair Programmer (et vue détaillée dans **Earnest Cockpit**) :
  - Statut live (`thinking`, `tool_call`, `shadow_check`, `awaiting_approval`, `done`, `failed`).
  - Modèle utilisé (`local` vs `cloud`), tokens, durée, worktree associé.
  - Clic sur un worker → affiche son journal repliable et son diff shadow.
- **Contrôles unitaires** : `Stop` / `Relancer` par worker sans tuer les autres branches saines.

---

## Phase 5 — Pont WFL (Orchestration répétable)
**Objectif** : transformer une délégation réussie en pipeline déterministe.
- Génération automatique d'un brouillon `.wfl` via `earnest-wf-engine` à partir d'un run multi-agent validé (étapes parallèles + `phase` de vérification + rapport final).
- Ré-exécution en 1 clic ou sur planning cron.
