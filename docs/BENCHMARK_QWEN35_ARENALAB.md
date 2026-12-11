# Benchmark — `LLM ArenaLab` en 100 % Local (`Qwen3.5-35B-A3B`)

> **Date** : 2026-12-08  
> **Modèle** : `provider_qwen4_35b_a3b` (local, contexte `131K`)  
> **Projet cible** : `D:\Projet\LLM_ArenaLab` (Rust + SQLite + Axum + UI Vanilla HTML/CSS/JS, zéro Python)  
> **Mode Earnest IDE** : Mode 1 (Normal)

---

## 1. Résumé exécutif

Sur un projet greenfield complexe (~30 fichiers applicatifs, `2 784` lignes dans `src/` + `tests/` + `ui/`, 5 suites JSON), le modèle local `provider_qwen4_35b_a3b` piloté par Earnest IDE a :
1. Conçu et implémenté l'application complète (`backends/`, `evals/`, `scoring/`, `db/`, `server/`, `ui/`, `suites/`, `tests/`).
2. Diagnostiqué et corrigé de lui-même plusieurs bugs système et concurrence réels.
3. Créé un test d'intégration dédié (`tests/ui_contract.rs`) pour détecter et éliminer une désynchronisation DOM entre `ui/index.html` et `ui/app.js`, puis validé les routes HTTP en live (`200 OK`).
4. Capitalisé les pièges rencontrés dans la base d'expérience **BCPE** (`entry_id: 37` et `38`).

---

## 2. Périmètre livré (vérifié sur disque)

- **`src/backends/`** (`client.rs`, `stream.rs`, `loop_detect.rs`, `ollama.rs`, `openai.rs`, `mod.rs`) : streaming unifié Ollama `/api/chat` + OpenAI/DeepSeek `/v1/chat/completions`, TTFT/tok-s, séparation `thinking`/`content`, annulation/timeout.
- **`src/evals/`** (`deterministic.rs`, `judge.rs`, `runner.rs`, `suite.rs`, `mod.rs`) : évaluateurs déterministes (JSON strict, regex, `contains_all`/`forbids`, `tool_call`, compilation `rustc --crate-type lib`, `Pass@k`) + `llm_judge`.
- **`src/scoring/`** (`elo.rs`, `mod.rs`) : classement Elo + Bradley-Terry après duels A/B.
- **`src/db/mod.rs`** : persistance SQLite WAL (modèles, runs, verdicts, historique Elo).
- **`src/server/`** (`mod.rs`, `routes.rs`, `state.rs`) + **`ui/`** (`index.html`, `app.js`, `style.css`) : serveur `axum` + UI sombre 3 onglets (Batteries, Arène A/B blind, Leaderboard).
- **`suites/`** : 5 batteries JSON (`json_strict`, `tool_calling`, `reasoning`, `needle_haystack`, `rust_code`).
- **`tests/`** : `integration.rs` + `ui_contract.rs`.

---

## 3. Chronologie des passes observées dans les logs IDE

| Run | Durée | Étapes | Ce qui a été accompli |
| :--- | :--- | :--- | :--- |
| **Passe 1 — Build initial** | — | — | Génération des 29 premiers fichiers, résolution de `rustc -o NUL` (`os error 17` Windows → `.rmeta` local), correction d'un underflow `usize` dans `loop_detect` et d'un double-lock `conn.lock()` dans `db/mod.rs`. |
| **Passe 2 — `run_28e53b6bbd6f`** | `122.3 s` | `57` | Réalignement backend/state (`state.rs`) et premiers ajustements UI (`app.js`). |
| **Passe 3 — `run_64508e3413dc`** | `239.2 s` | `110` | Reconstruction cohérente `ui/index.html` + `ui/app.js` + `ui/style.css`, `node --check` OK, `taskkill` propre avant rebuild, test HTTP live (`200` sur `/`, `/app.js`, `/style.css`) et proposition BCPE (`entry_id: 37`). |
| **Passe 4 — `run_5c5f49b52210`** | `166.2 s` | `100` | Correction du `TypeError: $(...) is null` à `app.js:110`, **création autonome de `tests/ui_contract.rs`** (scan statique `$('#...')` vs `id="..."` dans `index.html`), résolution d'un panic UTF-8 char-boundary dans le scanner, validation HTTP `200` (`/`, `/api/suites`, `/api/models`) et capitalisation BCPE (`entry_id: 38`). |
| **Passe 5 — `run_bc85941e5846` & suite** | `74.1 s` + fix | `44` + fix | Ajout panneau UI **Modèles** + persistance SQLite, correction `Step::Eof` + `classify_error` dans `src/backends/client.rs`, capitalisation BCPE (`entry_id: 39`), compilation et lancement fonctionnel du serveur. |

---

## 4. Validation E2E réelle (2 backends hétérogènes)

L'application générée a été exécutée en conditions réelles contre **Ollama LAN** (`qwen4:35b-a3b` sur `192.168.1.165:11434`) et **LM Studio local** (`prism-ml/bonsai-27b` sur `127.0.0.1:1234/v1`) :

| Suite | `qwen4` (Ollama LAN) | `bonsai-27b` (LM Studio) | Observations |
| :--- | :--- | :--- | :--- |
| `json_strict` (3 cas ×3) | **100 %** (`97 ms` TTFT, `4.9 tok/s`) | **100 %** (`356 ms` TTFT, `0.2 tok/s`) | Assertions `json_strict`, `forbids`, `contains_all` vertes |
| `needle_haystack` (1 cas) | **100 %** (`424 ms` TTFT, `0.6 tok/s`) | **100 %** (`444 ms` TTFT, `0.1 tok/s`) | `BLUEFIN-7742` extrait sur les deux |
| `reasoning` (2 cas) | **100 %** (`152 ms` TTFT, `24.2 tok/s`) | **100 %** (`344 ms` TTFT, `0.6 tok/s`) | Piège batte/balle (`0.05`) réussi par les deux |
| `rust_code` (2 cas) | **100 %** (`210 ms` TTFT, `27.8 tok/s`) | **100 %** (`579 ms` TTFT, `0.5 tok/s`) | Compilation réelle via `rustc --crate-type lib` |
| `tool_calling` (2 cas) | **100 %** (`209 ms` TTFT, `9.5 tok/s`) | **50 %** (`546 ms` TTFT, `0.2 tok/s`) | `bonsai-27b` a émis `"  DIRECT"` (espaces en tête) rejeté par `regex_match` |

- **Arène A/B (Blind Mode)** : duel rédactionnel réel (« description de la mer ») avec vote à l'aveugle et mise à jour SQLite de l'Elo : **`bonsai-27b` (`1016.0`)** vs **`qwen4` (`984.0`)**.

---

## 5. Faits marquants & Limites observées

- **Auto-gouvernance en Mode 1** : face à un bug runtime navigateur (`$(...) is null`), le modèle local ne s'est pas contenté d'un patch au jugé — il a écrit un **test de contrat DOM déterministe** (`tests/ui_contract.rs`) pour prouver qu'aucun sélecteur `$('#id')` ne manquait dans `index.html`.
- **Sécurité `shell-guard` validée en conditions réelles** : une tentative d'exécution de `cargo build ... | more +0` a été interceptée proprement comme pagineur interactif, évitant un gel de `terminal_exec`.
- **Capitalisation BCPE active** : les pièges Windows (`os error 17`, `os error 5` sur binaire verrouillé), front (`app.js` désynchronisé), UTF-8 (`char boundary`) et PowerShell (`&&`, `cd /d`, `more`) ont été enregistrés (`entry_id: 34–39`).
- **Limites d'un run solo sans Architecte (Mode 1)** :
  - L'UI initiale manquait du formulaire d'ajout de modèles (ajouté ensuite), et a conservé des `<input>` texte libre dans Batteries/Arène au lieu de cases à cocher/listes alimentées par `/api/models`.
  - `estimate_tokens` ne compte que `content` (hors `thinking`), sous-estimant le `tok/s` des modèles *thinking*.

---

## 6. Pistes d'amélioration IDE issues de ce run

1. **Cohérence HTML↔JS en Mode 1** : exécuter `check_html_js_dom_coherence` automatiquement en Mode 1 dès qu'un run modifie à la fois des fichiers `.html` et `.js`.
2. **Suggestions `shell-guard` sous Windows** : ajouter `Select-Object -First 100` (PowerShell) dans l'alternative non-interactive lorsque `more` est bloqué.
3. **Voir aussi** : [IDE_TODO.md](file:///d:/Projet/Hernest/docs/IDE_TODO.md).
