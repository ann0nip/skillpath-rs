# Brief — Step F: polish (dotenv, demo provider, README, session-log docs) (skillpath-rs)

Read first: AGENTS.md, README.md, .worklog/README.md (D1–D8, 174 lines, limit under 200),
.env.example, Cargo.toml, Cargo.lock, src/main.rs, src/config.rs, src/llm/advise.rs
(ProposalValidator, names_unknown_skill), src/domain/adjust.rs (AdjustmentProblem),
src/web/handlers.rs, agent-sessions/README.md, INDEX.md, REDACTION.md,
scripts/export-session.sh, scripts/check-redaction.sh, scripts/check-worklog.sh,
scripts/tests/run.sh, .github/workflows/ci.yml, .gitignore. Follow AGENTS.md git,
attribution and redaction rules. Everything you write is English.

Branch: `feat/f-polish` from main `7bc1355` (merge of PR #14; main holds B + C2 + D). Push the
branch only, once, after the hash-fill commit. No PR, no merge, never push to main. Session
batch name is `2f` (do not create or edit session files). Never amend, rebase, squash or
force-push. Never touch `.claude/`. Never create `CLAUDE.md`.

## Why this exists
The five capabilities are on `main`. This step is docs and startup polish so a judge (and a
coding agent) can set up, run, and understand the service from the README alone. The recorded
demo uses OpenRouter with an xAI model; local Ollama stays for development and tests. Video
script and submission text are a later pass, not this brief.

## Scope (minimal; reuse what is there)

### 1. Load `.env` at startup (`dotenvy`)
Add `dotenvy` in Cargo.toml and update Cargo.lock in a `--locked`-friendly way (`cargo add
dotenvy`, rust-version 1.85). No other new crate. If one seems necessary, explain it under
`## Pushback` and do not add it.

Load **only** in `src/main.rs`, **before** `Config::from_env()`, and only from `./.env` in the
process current directory (do not walk parents). Do not call the loader from
`Config::from_env()` or from tests' default path: a developer's `.env` must never leak into
`cargo test`. Missing file: continue, no warning required. Variables already set in the
process environment are never overridden (`dotenvy::from_path` / iter, not `*_override`). A
malformed file: log a static warning (for example "ignoring malformed .env") and continue;
**never panic**, and **never log the `dotenvy` error, the bad line, or any values** (`Display`
may contain them). Startup still fails as today on a bad *environment* value after the load.

Extract a small `pub(crate)` helper (in `src/config.rs` is fine) so this is unit-testable
without going through `main`. Prefer tests that feed a temp file through `from_path_iter` (or
the helper) and check which keys would be applied, without mutating the process environment.
If a process-env case is needed, use a unique name, a mutex, and restore it. Cover: missing
file is ok; a set variable wins over `.env`; a var only in `.env` is applied; malformed does
not panic and does not expose values. Drop every `set -a; . ./.env; set +a` workaround in
README.md and `.env.example`. Say the app loads `.env` if present, and already-set variables
win.

### 2. Decision D9: demo provider
One new worklog entry, **D9**, in the first commit that carries `Decision: D9` (or before).
Do not edit D8's (or D7's) decision text; only `Commits:` lines may change, plus the About
table row "LLM used in the agent feature" (it currently says Ollama is the demo). Same pattern
D8 used for D7.

Keep D9 ~12 lines (the file is 174 lines and must stay under 200; add nothing under "Anything
else"). Choice: the demo provider is OpenRouter with an xAI model, through the same
OpenAI-compatible client in `src/llm/`. Set `LLM_BASE_URL=https://openrouter.ai/api/v1`,
`LLM_MODEL=x-ai/grok-4.20` (**confirm before recording**), `LLM_API_KEY` from the environment.
Local Ollama stays for development and tests. Mocks in tests stay unchanged. No key in the
repo, logs, or the agent's environment. State clearly that **this replaces D8's demo-provider
sentence** (local Ollama `qwen2.5:7b`, unless an OpenRouter key is used). Options: keep Ollama
as the demo; call xAI directly; OpenRouter with an xAI model. Why: the video needs a hosted
xAI model; the client already speaks this API. Agent's role: the brief fixed the provider;
the developer confirms the model id and supplies the key only when recording. `Looking back:
Too early to assess.` Use the calendar day you land the entry.

The model id was read from `https://openrouter.ai/api/v1/models` (ids starting `x-ai/`) on
2026-12-06. Exact id: `x-ai/grok-4.20` (canonical slug `x-ai/grok-4.20-20260309`). Current
flagship on that list is `x-ai/grok-4.7` (costlier). There is no `non-reasoning` OpenRouter
id. Do not use `~x-ai/grok-latest` (unpinned). Leave compiled defaults in `src/config.rs`
(`DEFAULT_BASE_URL=https://api.x.ai/v1`, `DEFAULT_MODEL=grok-4.20-0309-non-reasoning`)
unchanged unless a test forces it; README must distinguish those defaults from the demo
values. Do not add OpenRouter-only headers or reasoning parameters to the client.

### 3. `.env.example`
Placeholders only, never a real key. Document two filled-in variants as comments: local
Ollama (`LLM_BASE_URL=http://localhost:11434/v1`, `LLM_MODEL=qwen2.5:7b`, any `LLM_API_KEY`
value, `LLM_TIMEOUT_MS=20000`) and OpenRouter (`LLM_BASE_URL=https://openrouter.ai/api/v1`,
`LLM_MODEL=x-ai/grok-4.20`, `LLM_API_KEY` empty). Comment every variable `src/config.rs`
actually reads, with the same defaults as the README table: `LLM_API_KEY`, `LLM_BASE_URL`,
`LLM_MODEL`, `LLM_TIMEOUT_MS`, `LLM_ACTION_TIMEOUT_MS`, `LLM_TEMPERATURE`, `LLM_JSON_MODE`,
`LLM_RETRIES`, `LLM_BREAKER_THRESHOLD`, `LLM_BREAKER_COOLDOWN_S`, `LLM_CHAOS`,
`SKILLPATH_BLOCK_MINUTES`, `SKILLPATH_SEED`. Keep the 8 s action-timeout tip for a short
`slow` demo. Do not invent a port variable (listen address is `127.0.0.1:3000` in `src/main.rs`).

### 4. README polish (English, accurate to the code)
Rewrite for a judge who only has the video and the repo. Trim stale text (the "Foundation
batch / health endpoint" status block, repeated `.env` workarounds, any claim that Ollama is
the demo provider). Keep facts that are still true (Rust track ids, failure table, catalog
notes). Suggested shape, still one file:

- **What it is:** two lines (a learning path service; skills + goal in, a step-by-step path
  out; Proxify "Go beyond your stack", built in Rust).
- **Stack:** Rust, axum 0.8, askama 0.14, htmx; why Rust, briefly.
- **Run locally:** Rust 1.85+; `cargo run` (loads `var/` if present); `SKILLPATH_SEED=demo cargo run`
  (TypeScript-developer preset, goal `rust-backend`, `/` opens on Today); listens on
  `http://127.0.0.1:3000`; copy `.env.example` to `.env` (gitignored); the app loads `.env` if
  present; already-set variables win.
- **Environment variable table:** keep the existing table, complete and accurate (including
  the `LLM_CHAOS` / 8 s tip). Label compiled defaults as defaults, not as the demo provider.
- **Provider options:** (1) no key: rules only, banner "LLM not configured, running on rules",
  the coach button explains, profile/gap/path/today still work; (2) local Ollama, the block
  already in "Using a local model"; (3) OpenRouter with the xAI model, the three variables
  above. Keep the LLM purpose section: one capability, what is sent, what is never sent, Rust
  validates, Apply records one revision, re-planning drops unapplied/unfinished coach changes.
- **Map of the five core capabilities** to routes and source (cite these real paths, do not
  invent): (1) skill profile — `GET/POST /profile`, `POST /profile/skill`,
  `/profile/skill/remove`, `/profile/availability`, `/profile/goal`; `src/web/`,
  `templates/profile.html`; (2) gap analysis over `skills.json` (plus embedded
  `data/skill_meta.json` / `data/goals.json`) with add/remove — `GET /gap`; `src/domain/gap.rs`,
  `templates/gap.html`; (3) learning path with steps and durations — `GET /path`, `POST /plan`,
  `POST /plan/update`; `src/domain/plan.rs`, `revision.rs`, `templates/path.html`; (4) progress
  check, including what happens when the path changes — `GET /` (Today when a plan exists,
  otherwise profile setup), `GET /progress`, `GET /today/start`, `POST /today/done`,
  `POST /today/cant`; `templates/today.html`, `progress.html`; Update my path, a goal change,
  and an availability change rebuild from the rules and drop an applied coach change unless
  that step already has finished blocks; (5) agent feature with failure handling —
  `POST /path/agent`, `POST /path/agent/apply`; `src/web/agent.rs`, `src/domain/adjust.rs`,
  `src/llm/`.
- **Failure table and demo controls:** keep the existing "LLM failure tests" table (do not add
  a second one). Document `POST /dev/chaos` (`mode` = `ok|timeout|error|garbage|bad_ids|slow|
  unauthorized`), 303 to `/path`, Demo controls footer only when a key is set, unknown mode
  422. `bad_ids` still shows "The agent named a skill that is not in the catalog. Nothing was
  changed."
- **Tests and gates:** `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`,
  `cargo test --locked`, `scripts/check-redaction.sh`, `scripts/check-worklog.sh`. CI also runs
  `scripts/tests/run.sh` (session export tests), gitleaks, and those scripts on macOS bash 3.2.
- **"Set up with an agent":** a short section a coding agent can follow, with a copy-paste
  prompt and a link to it near the top of the README. Point at AGENTS.md (git identity,
  trailers, no history rewrite, do not touch `.claude/`), the gates above, and env setup
  (copy `.env.example` to `.env`; the human pastes any key into `.env`, never into chat). How
  to run the demo seed. Do not tell an agent to open or merge PRs, push to main, or export
  sessions unless the human asks.

Update AGENTS.md: status line if needed; the dependencies list (add `dotenvy`, used from
`main`; drop the stale "Steps A and B add none" sentence). Architecture notes stay accurate.

### 5. Session-log export (document only)
The repo already has this. Do not add a new exporter, hook, or CI job. Document it in the
README (the project tree currently omits `agent-sessions/`). Point at
`agent-sessions/README.md`, `scripts/export-session.sh` (`--tool cursor|claude`, `--batch`,
prefer `--input`; 12 MB / `SKILLPATH_EXPORT_MAX_BYTES` limit), `REDACTION.md` placeholders,
and `INDEX.md`. Review by eye, then commit. `scripts/check-redaction.sh` already scans
tracked files, including session logs (Cargo.lock and `scripts/tests/session-sample.jsonl`
are skipped). `scripts/tests/run.sh` is the CI "session export tests" job. Do not create,
rewrite, or invent session files or INDEX rows (INDEX stops at the setup-batch / PR #7
backfill; the developer will extend it later from their machine). Do not change `.claude/`.

### 6. Optional nit (cheap only)
`names_unknown_skill` in `src/llm/advise.rs` matches the substring "is not in the catalog" on
`Vec<String>` from `ProposalValidator`. If cheap, select `AdviceFailure::UnknownSkill` by a
typed variant (for example wrap `AdjustmentProblem::NotInCatalog`, or a small repair-issue
enum whose `Display` stays exactly `skill {id} is not in the catalog`) instead of string
matching. Keep every test that pins that text, the panel sentence, and the garbage vs
`bad_ids` split. If it forces a wide trait change, leave it and say so under `## Pushback`.

## Docs, trailers, push
- Trailer block, in this order: `Decision: Dn` (one line per decision), then `Agent: Cursor
  cloud agent`, then a platform `Co-authored-by` if one is added. dotenvy, D9, README,
  `.env.example`, AGENTS.md, session-log docs: `Decision: D9`. The typed-error nit, if done:
  `Decision: D8`, body cites "PR #14 re-review nit". A commit that does two things gets two
  trailer lines. Review-fix commits must cite the review in the body. Author and committer:
  copy name and noreply from a non-merge commit on main (`git log`). Never write that address
  into a file.
- Final commit: hash fill only, **no** `Decision:` trailer, updates `Commits:` for D8 (if
  touched) and D9 so each list matches `git log --grep="Decision: Dn$"`. Worklog stays under
  200 lines. `scripts/check-worklog.sh` fails until this fill lands.
- **Push once, after that hash-fill commit.** Commit locally as you go; run fmt, clippy
  `-D warnings`, and `cargo test --locked` before the push. Then run
  `scripts/check-redaction.sh` and `scripts/check-worklog.sh` and push the branch once.
- **Secrets:** keys only through env. No key, URL with credentials, path, email or id in any
  file, commit message or log. The cloud agent has no key and no Ollama: say so, and do not
  claim a real-model call.

## Out of scope (do not build)
Video script, submission form text, Step E, recording, calling OpenRouter, adding or rewriting
session logs, changing compiled `DEFAULT_*` unless a test forces it, new LLM client features
(headers, reasoning flags), profile-from-text, undo UI, the interview, CI, toolchain, or
`.claude/`. The five capabilities stay in Rust.

## Done when
`cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked`
(192 tests on `main` plus any you add), `scripts/check-redaction.sh` and
`scripts/check-worklog.sh` all pass. `.env` is loaded from `main` with the rules in §1. README
has the capability map, the three provider options, the failure table, the session export
path, and "Set up with an agent". D9 is in the worklog, D8's text is untouched, the About
table matches D9, and `.env.example` has both variants. `SKILLPATH_SEED=demo cargo run` still
starts with and without a key.

## Report back
HEAD hash; a table of commits (hash, subject, Decision trailer); test count before and after;
gates summary; worklog line count; the model id written in D9 / README / `.env.example`;
confirmation that no session files were added; anything not done; and `## Pushback` (including
any test you had to change and why). Model params for the cloud agent: grok-4.7, context 500k,
reasoning xhigh, fast off.

## Hard rules (repeat of AGENTS.md)
Author and committer: copy name and noreply from a non-merge commit on main (`git log`); never
write that address into a file. Trailer `Agent: Cursor cloud agent`. Never amend, rebase,
squash or force-push. Never push to main. Never merge. Do not open or edit PRs. No absolute
paths, emails, account IDs or secrets in files, commit messages or logs. Do not touch
`.claude/`. Small commits. Push the branch once, after the hash-fill commit, with fmt, clippy
`-D warnings`, tests (`--locked`), `check-redaction.sh` and `check-worklog.sh` all passing.
If time runs short, cut in this order: the typed-error nit, extra dotenv process-env tests.
Never cut: the `.env` load rules, D9, the README provider options and capability map,
`.env.example`, the session-export README section, the gates.
