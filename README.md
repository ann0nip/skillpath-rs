# Learning Path Service

A learning path service: a developer's current skills and a goal in, a step-by-step path out. Built for the Proxify Agentic Engineering Hackathon challenge "Go beyond your stack", in Rust.

A judge can run it from [Run locally](#run-locally). How the work was steered is in [How the agent was steered](#how-the-agent-was-steered). A coding agent should start at [Set up with an agent](#set-up-with-an-agent).

## Stack

Rust, axum 0.8, askama 0.14, and htmx. Rust gives typed errors (`Result` and `thiserror`) for LLM failures, and clippy plus the compiler catch mistakes in an unfamiliar stack. The trade-off is a steeper learning curve and slower compiles.

## Run locally

Rust 1.85 or newer ([rustup](https://rustup.rs/)). That is the minimum the current dependency tree builds with. `rust-toolchain.toml` pins 1.85.0, so rustup builds this repo with that version whatever your default is.

```bash
# Rules only. Loads var/ when it already exists.
cargo run

# TypeScript-developer preset, goal rust-backend. `/` opens on Today.
SKILLPATH_SEED=demo cargo run
```

The server listens on `http://127.0.0.1:3000`.

Copy `.env.example` to `.env` (gitignored). The app loads `.env` from the current directory when that file is present. A variable already set in the process wins, including a blank one.

## Environment variables

Every setting is read once at startup in `src/main.rs`: a process variable wins, then the same name from `./.env`. `Config` in `src/config.rs` parses that value. An unset or blank variable uses its default, and a bad value stops startup with a message that names the variable.

The compiled defaults for `LLM_BASE_URL` and `LLM_MODEL` are `https://api.x.ai/v1` and `grok-4.20-0309-non-reasoning`. The recorded demo runs on local Ollama `qwen2.5:7b`, with the values in [Provider options](#provider-options).

The LLM stack lives in `src/llm/`. `/path` calls it when you ask the coach to review the path. With no key, no client is built and the status is "LLM not configured, running on rules". An HTTP 401, 403, or a 400 that names an API key is not retried; later calls stop until chaos is changed or the process restarts, and the status is "LLM key rejected, running on rules". The provider's error body is never logged or shown. JSON mode is sent when configured, and replies are parsed either way. Startup still logs whether a key is set. It never logs the key.

| Variable | Default | What it does |
|---|---|---|
| `LLM_API_KEY` | none | Key for the LLM provider. Without it no client is built and the status is "LLM not configured, running on rules". A keyless local endpoint still needs this set to any value. It is never logged. |
| `LLM_BASE_URL` | `https://api.x.ai/v1` | Base URL of an OpenAI-compatible chat completions API. |
| `LLM_MODEL` | `grok-4.20-0309-non-reasoning` | Model id sent with each request. Must be set for a local endpoint. The default is a dated xAI release, so the model does not change under the app. |
| `LLM_TIMEOUT_MS` | `15000` | Time limit for one LLM attempt, in milliseconds. The design set 8000 for direct xAI (DESIGN_v2.1 #7); the default is higher because a cold local `qwen2.5:7b` call took about 9 s. A direct-xAI setup can set `8000` to keep the design's value. |
| `LLM_ACTION_TIMEOUT_MS` | `40000` | Time limit for one coach action, including retries and one repair, in milliseconds. Keep it above `LLM_TIMEOUT_MS` times the number of tries. |
| `LLM_TEMPERATURE` | `0` | Sampling temperature, from 0 to 2. 0 keeps answers as repeatable as the provider allows. |
| `LLM_JSON_MODE` | `json_object` | How the request asks for JSON: `none`, `json_object` or `json_schema`. Replies are parsed and checked either way. |
| `LLM_RETRIES` | `1` | Extra attempts after a timeout, an HTTP 429 or an HTTP 5xx. A whole number from 0 to 5. Other failures are not retried. |
| `LLM_BREAKER_THRESHOLD` | `2` | Consecutive transport failures (timeout, connection error, HTTP 5xx) before calls stop. An HTTP 429 is retried and does not count. |
| `LLM_BREAKER_COOLDOWN_S` | `30` | Seconds the breaker stays open. The next call is one trial. |
| `LLM_CHAOS` | `ok` | Initial fault injection: `ok`, `timeout`, `error`, `garbage`, `bad_ids`, `slow` or `unauthorized`. The Demo controls footer (`POST /dev/chaos`, shown when a key is set) changes the mode, closes the breaker, and clears a rejected key. With the defaults (`LLM_TIMEOUT_MS=15000`, one retry), `slow` sleeps 60 s and hits the per-call timeout at about 30 s, not the 40 s overall cap. For a short `slow` demo, set `LLM_ACTION_TIMEOUT_MS=8000` and keep `LLM_TIMEOUT_MS` larger (the default is) so `slow` stops with "Stopped at the 8 s limit." Remove that cap afterwards: a real coach action takes about 8 s warm and 13 s cold on local `qwen2.5:7b`. Do not change mode between the two `error` clicks that open the breaker. |
| `SKILLPATH_BLOCK_MINUTES` | `20` | The longest study block, in minutes. A longer step is split into parts. |
| `SKILLPATH_SEED` | none | `demo` replaces saved state with the TypeScript-developer profile (TypeScript 8 years, Node.js 6, Express.js 5, JSON 8, Jest 4), goal `rust-backend`, and a plan that starts today, so `/` opens on Today. Any other value stops startup. Unset loads `var/`. |

## Provider options

The same OpenAI-compatible client in `src/llm/` covers all three. Mocks in tests stay mocks.

### No key

Leave `LLM_API_KEY` unset. The banner says "LLM not configured, running on rules". "Review my path with the agent" explains the same thing. Profile, gap, path, and today still work.

### Local Ollama

The recorded demo, and the development setup. Any non-empty `LLM_API_KEY` is enough when the server does not check it.

```bash
LLM_BASE_URL=http://localhost:11434/v1
LLM_MODEL=qwen2.5:7b
LLM_API_KEY=local
```

The default limits fit `qwen2.5:7b`. Measured on 2026-12-06 over eight coach actions: a cold first call took about 9 s and a warm one about 4 s, the repair about 4 s, and a whole action about 8 s warm and 13 s cold. For a short `slow` demo, also set `LLM_ACTION_TIMEOUT_MS=8000`, and remove it before you ask the coach for real.

### OpenRouter with an xAI model

Set up for a hosted xAI model (D9), but the video does not use it, and no review or audit made a live call through it. Confirm the model id before you use it. Put the key in `.env` only.

```bash
LLM_BASE_URL=https://openrouter.ai/api/v1
LLM_MODEL=x-ai/grok-4.20
LLM_API_KEY=
```

`LLM_API_KEY` is blank in that sketch. Paste the real key into `.env`. This model may reason before it replies. Raise `LLM_TIMEOUT_MS` (for example `20000`) if calls time out, and keep `LLM_ACTION_TIMEOUT_MS` above twice that (for example `45000`). The client sends no OpenRouter-only headers.

## What the LLM is for

One capability. On `/path`, "Review my path with the agent" sends the profile skills (id, name, level, and years when they are set) and the adjustable steps of the rules plan (id, name, current action, minutes, and the curated transfer note). It does not send the API key, the saved file, or a step whose only curated transfers come from skills the learner does not know, or knows with fewer than 2 years when years are set.

The model may only make a step one level cheaper (`learn` to `review`, or `review` to `skip`) and must cite that known source skill. A cited skill with years set needs at least 2 years (`MIN_SOURCE_YEARS`, D10). When no step can change, the model is not asked. Rust checks the reply, allows one repair, then keeps the rules path. A failed call or an unusable reply leaves the plan unchanged and the panel says which failure it was. Nothing is stored until Apply, which records one revision. Re-planning drops an unapplied proposal, and drops an applied coach change unless that step already has finished blocks. The rules path stays on screen the whole time.

## Five capabilities

1. **Skill profile.** `GET /profile`, `POST /profile`, `POST /profile/skill`, `POST /profile/skill/remove`, `POST /profile/availability`, `POST /profile/goal`. `src/web/`, `templates/profile.html`.
2. **Gap analysis.** Over `skills.json`, plus the embedded `data/skill_meta.json` and `data/goals.json`. Adding or removing a skill on the profile updates the gap. `GET /gap`. `src/domain/gap.rs`, `templates/gap.html`.
3. **Learning path.** Steps and durations. `GET /path`, `POST /plan`, `POST /plan/update`. `src/domain/plan.rs`, `src/domain/revision.rs`, `templates/path.html`.
4. **Progress.** `GET /` is Today when a plan exists, and profile setup otherwise. `GET /progress`, `GET /today/start`, `POST /today/done`, `POST /today/cant`. `templates/today.html`, `templates/progress.html`. Update my path, a goal change, and an availability change rebuild from the rules and drop an applied coach change unless that step already has finished blocks.
5. **Agent feature, with failure handling.** `POST /path/agent`, `POST /path/agent/apply`. `src/web/agent.rs`, `src/domain/adjust.rs`, `src/llm/`.

`GET /health` returns `{"service":"learning_path_service","status":"healthy"}`.

## LLM failure tests

| Failure | What happens | Test |
|---|---|---|
| Timeout | One retry, then the rules fallback | `llm_timeout_falls_back` |
| HTTP 5xx or 429 | One retry, then the rules fallback | `llm_server_error_retries_then_falls_back` |
| Connection refused | Rules fallback, and the breaker counts it | `llm_unreachable_falls_back` |
| Reply is not JSON | One repair, then the rules fallback | `llm_garbage_repairs_then_falls_back` |
| Breaker open | Rules fallback, and the provider is not called | `breaker_open_skips_llm` |
| No API key | No client is built. Status: "LLM not configured, running on rules" | `llm_not_configured_runs_on_rules` |
| HTTP 401, 403, or a 400 that names an API key | No retry. Later calls stop until chaos is changed or the process restarts. Status: "LLM key rejected, running on rules" | `llm_key_rejected_falls_back`, `http_400_invalid_api_key_is_rejected` |
| No API key, on the page | Panel uses "LLM not configured, running on rules". No proposal is stored | `no_key_explains_and_stores_nothing` |
| Key rejected, on the page | Panel and the next page's banner. A second click does not call the provider. Chaos clears it | `a_rejected_key_stops_until_chaos_clears_it` |
| Per-call timeout, on the page | Panel: "The model call timed out (limit N s, M tries)." One try stays singular. The rules steps stay the same | `a_timeout_names_the_per_call_limit` |
| HTTP 5xx, 429, or unreachable, on the page | Panel: "The provider is unavailable. Try again." | `unavailable_names_5xx_and_429`, `llm_unreachable_falls_back` |
| HTTP 404 or another refusal (`BadStatus`) | Panel: "The provider refused the request (HTTP status). Check LLM_MODEL." | `a_refused_status_names_the_code` |
| Breaker open, on the page | Banner and panel share "The agent is paused after repeated failures. Retry in a moment." | `an_open_breaker_shares_its_notice` |
| Action cap | Panel: "Stopped at the N s limit." A cancelled call leaves the breaker usable | `the_action_cap_names_the_overall_limit`, `action_timeout_leaves_the_breaker_usable` |
| Invalid JSON, on the page | One repair, then "The reply was not usable." The rules steps stay the same | `invalid_json_keeps_the_rules_path` |
| Wrong JSON shape | "The reply was not usable." An empty list is not assumed | `a_wrong_shape_is_not_usable` |
| Hallucinated skill id, then a valid repair | The repair prompt names the unknown id, then the proposal is shown | `a_hallucinated_id_can_be_repaired` |
| Hallucinated skill id twice | "The agent named a skill that is not in the catalog. Nothing was changed." | `a_hallucinated_id_twice_is_not_usable` |
| Chaos `bad_ids` | The same unknown-skill notice. The provider is not called | `chaos_bad_ids_names_an_unknown_skill` |
| Rule violation (two levels, a started step, no curated transfer, a bad source, a duplicate) | "The reply was not usable." | `adjustments_that_break_the_rules_are_not_usable` |
| Two-level jump, then a repair that fixes or leaves out the item | The first reply goes back as the model's own turn. The repaired proposal is shown with Apply | `a_two_level_jump_is_repaired_and_the_proposal_shows` |
| The same two-level jump after the repair | "The reply was not usable." | `the_same_jump_after_the_repair_is_still_not_usable` |
| A repair that leaves out every item | "The agent found nothing to change." No Apply and no new revision | `a_repair_that_leaves_out_every_item_changes_nothing` |

## Demo controls

`POST /dev/chaos` takes a form field `mode`: `ok`, `timeout`, `error`, `garbage`, `bad_ids`, `slow`, or `unauthorized`. A known mode responds 303 to `/path`, closes the breaker, and clears a rejected key. The Demo controls footer is shown only when a key is set. An unknown mode is 422.

`bad_ids` does not call the provider. The panel says "The agent named a skill that is not in the catalog. Nothing was changed."

## Tests and gates

```bash
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
scripts/check-redaction.sh
scripts/check-worklog.sh
```

CI also runs `scripts/tests/run.sh` (session export tests), gitleaks, and `scripts/check-redaction.sh` plus `scripts/check-worklog.sh` on macOS bash 3.2.

Two checks run outside CI; [docs/eval/](docs/eval/README.md) has the commands and results. A `cargo-mutants` run over the coach and failure-handling files catches 154 mutants and misses 12, and the page explains each of the 12. The live coach eval, `tests/coach_eval.rs`, is ignored by default. It asks a real model about four profiles and checks every applied proposal against the rules plan and the skill it cites.

## How the agent was steered

The developer's home stack is TypeScript (D1 in `.worklog/README.md`).
They do not write the Rust. Coding agents write it: the Cursor cloud agent wrote batch 1 and the feature batches (PRs #10–#15), and Claude Code wrote S0 (#9) and PRs #16 onward, including the Rust refactor (#18) and the coach fixes (#20).
Claude Code also reviews pull requests against idiomatic Rust and the brief.
Reviews are posted on GitHub for PRs #2, #4–#7, #10, #15 and #18–#20; the reviews of #11–#14 are in the session logs (`agent-sessions/INDEX.md`).

Steps arrive as closed briefs.
`docs/design/DESIGN_v2.md` records each batch as one pull request with a closed brief.
The briefs for Steps C, D and F are in [docs/briefs/](docs/briefs/), as Claude Code reviewed them before each run.
The Cursor cloud agent's sessions for PRs #10–#15 could not be exported, so those briefs and the reviews are the record of how it was steered.

A review fix is a new commit, and the body cites the review.
For example, the body of `692bc3f` says "PR #12 review, item 1".

Decisions live in `.worklog/README.md`, tagged with a `Decision: Dn` trailer.
`scripts/check-worklog.sh` matches each Commits list to those trailers.

`AGENTS.md` forbids rewriting history, requires the attribution trailers, and keeps secrets out of the tree.

CI (`.github/workflows/ci.yml`) runs `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked`, `scripts/check-redaction.sh`, `scripts/check-worklog.sh`, and gitleaks.
Session logs are under `agent-sessions/`.

### What the reviews caught

- **Brief F, before the run.** The draft loaded `.env` with `dotenvy::from_path`, which calls `std::env::set_var` after Tokio's worker threads have started; Rust 2024 marks `set_var` `unsafe` for that reason. The review asked for `dotenvy::from_path_iter` into a map, all or nothing, in `main.rs`, and the agent built that (`8e6f7d9`). Review: `agent-sessions/2026-12-06_batch-2f_claude.jsonl`.
- **PR #18, blocking.** When axum dropped an edit's future, for example on a client disconnect, `state.json` could get the edit while memory kept the old state. The writer guard is now taken with `lock_owned()` and moves into the blocking task, which does both the write and the swap (`f74c9d4`). [Review](../../pull/18#pullrequestreview-6212767277).
- **PR #14 re-review.** The agent loop found an unknown skill by matching the text "is not in the catalog". The Step F brief carried it as a nit, and a repair issue is now an enum with an `UnknownSkill` variant (`738a34d`). Review: `agent-sessions/2026-12-06_batch-2d_claude_3.jsonl`.
- **PR #14, live run.** Against local `qwen2.5:7b`, two Apply rounds took a step from Learn to Skip, past the one-level rule. A step the coach already changed is now refused (`0cc6379`). Review: `agent-sessions/2026-12-06_batch-2d_claude_2.jsonl`.
- **PR #12, live call.** A wrong xAI key comes back as HTTP 400, not 401 or 403, so the client did not treat it as a rejected key. A 400 that names the API key now does (`692bc3f`). Review: `agent-sessions/2026-12-05_batch-2b_claude.jsonl`.
- **Audit 2g, then PR #18.** A read-only audit of `main` rated idiomatic Rust a risk: file writes under a std `RwLock` guard in async handlers, too many clones, and a `ParseError` with neither `Display` nor `Error`. PR #18 is the refactor that followed, one commit per item ([reviews](../../pull/18)). Audit: `agent-sessions/2026-12-06_batch-2g_claude.jsonl`.
- **Mutation run, batch 2n.** `cargo-mutants` left 44 of 206 mutants alive in the coach and failure-handling files. Most were in the prompt the model sees, which no test read. `1c9dc8c` adds those tests ([docs/eval](docs/eval/README.md)).
- **Coach eval, batch 2n.** Across 3 local models, no applied proposal broke the plan. The models gave a learner with one year in each skill the same cuts as the demo profile, so D10 makes two years a rule, and that learner now gets no cuts ([docs/eval](docs/eval/README.md)).
- **PR #24, before merge.** The coach still called the model when no step could change; in the eval, 25 of those 30 runs failed or needed a repair. The model is now asked only when a step can change (`52b3b15`). A nit asked to state the years rule in the system prompt; the eval showed it cut the demo proposal from 4 steps to 1, so it was taken out again (`4f6725d`).

## Set up with an agent

Read [AGENTS.md](./AGENTS.md) before editing. It covers git identity, `Decision:` and `Agent:` trailers, and the rule that history is never rewritten. Do not touch `.claude/`. Do not create `CLAUDE.md`.

Run the gates above before a push. Copy `.env.example` to `.env`. The app loads `.env` when that file is present, and a variable already set in the process wins. The human pastes any API key into `.env`, never into chat.

Demo seed:

```bash
SKILLPATH_SEED=demo cargo run
```

That listens on `http://127.0.0.1:3000`, with Today on `/`.

Copy-paste prompt:

```
You are working in the skillpath-rs repo. Read AGENTS.md and follow it: git identity from git log, Decision and Agent trailers, never rewrite history, never touch .claude/, never create CLAUDE.md. Run cargo fmt --check, cargo clippy --all-targets --locked -- -D warnings, cargo test --locked, scripts/check-redaction.sh, and scripts/check-worklog.sh before you push. Copy .env.example to .env if you need settings. The human pastes any API key into .env, never into chat. The app loads .env from the current directory; a variable already set in the process wins. Run the demo with SKILLPATH_SEED=demo cargo run (http://127.0.0.1:3000, Today on /). Do not open or merge pull requests, push to main, or export sessions unless the human asks.
```

## Session logs

Committed sessions are listed in [agent-sessions/INDEX.md](agent-sessions/INDEX.md). Export is [agent-sessions/README.md](agent-sessions/README.md) and [scripts/export-session.sh](scripts/export-session.sh). Placeholders are in [agent-sessions/REDACTION.md](agent-sessions/REDACTION.md).

```bash
scripts/export-session.sh --tool cursor --batch 2 --input session.jsonl
scripts/export-session.sh --tool claude --batch setup --input session.jsonl
```

`--tool` is `cursor` or `claude`. `--batch` is `setup` or a number with an optional letter. Prefer `--input`. An export larger than 12 MB fails (12000000 bytes, or `SKILLPATH_EXPORT_MAX_BYTES`).

Review the file by eye, then commit it. `scripts/check-redaction.sh` scans tracked files, including session logs. `Cargo.lock` and `scripts/tests/session-sample.jsonl` are skipped. `scripts/tests/run.sh` is the CI job "session export tests". The developer extends the index from their machine.

## Project structure

```
.
├── skills.json          # Skills (100 starter entries plus the Rust track)
├── data/
│   ├── skill_meta.json  # Minutes, hard and soft prerequisites, transfers
│   └── goals.json       # Goal presets; the demo preset is first
├── src/
│   ├── main.rs          # Server entry. Loads ./.env, then the config
│   ├── lib.rs           # Library root
│   ├── config.rs        # Parses the environment that main.rs reads
│   ├── domain/          # Catalog, gap, plan, revisions, and semantic diff
│   ├── web/             # Pages, handlers, the path coach, and JSON storage
│   └── llm/             # LLM advisor: client, decorators, parser, agent loop
├── templates/           # Askama pages
├── assets/              # Vendored htmx
├── tests/               # Page, agent, and LLM failure tests; the ignored live coach eval
├── docs/                # Challenge docs, the design, three agent briefs, and the eval results
├── agent-sessions/      # Exported session logs and the index
├── scripts/             # Redaction, work log, and session export
├── .worklog/            # Decision log (judged artifact)
├── .env.example         # Variable names and the two provider sketches
└── AGENTS.md            # Agent instructions
```

## Skills data

`skills.json` is compiled into the binary with `include_str!` (`src/domain/catalog.rs`). Each skill has exactly three fields:
- `id`: Unique identifier
- `name`: Skill name
- `parent_id`: Optional parent. Hierarchy only, not a prerequisite tree. Prerequisites live in `skill_meta.json` (DESIGN_v2 §6.4).

The first 100 entries are the starter-kit graph, unchanged and in the original order. The starter ids already run past 1000 (the highest is 1628), so the Rust track uses a free range starting at 2000. Skills 2000–2010 are the demo goal "TypeScript developer to Rust backend". Skills 2011–2013 only group that track, so skills that share a parent are siblings. They are not prerequisites and they are not goal targets.

| Id | Name | Parent |
|---|---|---|
| 2000 | Rust | — |
| 2001 | Ownership | Language core |
| 2002 | Borrowing | Language core |
| 2003 | Lifetimes | Language core |
| 2004 | Traits | Language core |
| 2005 | Error handling | Language core |
| 2006 | Async/await in Rust | Async |
| 2007 | Tokio | Async |
| 2008 | Axum | Web and tooling |
| 2009 | Serde | Web and tooling |
| 2010 | Cargo and testing | Web and tooling |
| 2011 | Language core | Rust |
| 2012 | Async | Rust |
| 2013 | Web and tooling | Rust |

The catalog validates all parent references at startup. `data/skill_meta.json` and `data/goals.json` are embedded with it. Startup rejects an unknown id, a hard-prerequisite cycle, or a lesson length outside 10–240 minutes, and the error does not name a file path. Skills with no curated row get a 60 minute lesson and no prerequisites or transfers.

Goal presets, demo first:

| Id | Name |
|---|---|
| `rust-backend` | TypeScript developer to Rust backend |
| `rust-fundamentals` | Rust fundamentals |
| `rust-async` | Async Rust |
| `rust-web` | Rust web service |

## Development

See [AGENTS.md](./AGENTS.md) for git identity, trailers, and the decision log.

Git hooks live in `.githooks`. Point Git at them once:

```bash
git config core.hooksPath .githooks
```
