# Learning Path Service

**Stack:** Rust

A learning path service built for the Proxify Agentic Engineering Hackathon (challenge: "Go beyond your stack"). Takes a developer's current skills and a goal, returns a personalized step-by-step learning path.

## Status

**Foundation batch (batch 1):** Complete
- ✅ Cargo crate skeleton with axum server
- ✅ Health endpoint

**Domain core:** `main` loads a `Catalog` from the embedded JSON. Gap analysis, the learning path, and re-planning are pure functions in `src/domain`. A missed day pushes the ETA. Changing the goal re-plans and keeps completed steps.

**Rules-only UI:** Profile, gap, learning path, and today. Saving a skill updates the gap and leaves the plan until you update it. No LLM calls.

**Next:** wiring the LLM advisor into the pages.

## Stack Choice

**Rust** was chosen over Elixir for:
- Idiomatic type-safe error handling (Result/thiserror) perfect for robust LLM failure handling
- Clippy and rustfmt enforce idiomatic code (required by judges)
- Compiler catches agent mistakes early
- **Trade-off:** Steeper learning curve, slower compile times

## Prerequisites

- Rust 1.85+ (install via [rustup](https://rustup.rs/)). That is the minimum the current dependency tree builds with.

## Running Locally

```bash
# Rules only. Loads var/ when it already exists.
cargo run

# TypeScript-developer preset, goal rust-backend, Today on /
SKILLPATH_SEED=demo cargo run
```

The server listens on `http://127.0.0.1:3000`. Leave `LLM_API_KEY` unset: the banner says "LLM not configured, running on rules", and profile, gap, path, and today still work.

## Configuration

Every setting is an environment variable, read once at startup in `src/config.rs`. An unset or blank variable uses its default, and a bad value stops startup with a message that names the variable. The app does not load `.env` by itself: copy `.env.example` to `.env`, fill it in, and run `set -a; . ./.env; set +a; cargo run`.

The LLM stack lives in `src/llm/`. The pages do not call it yet. With no key, no client is built and the status is "LLM not configured, running on rules". An HTTP 401, 403, or a 400 that names an API key is not retried; later calls stop until the process restarts, and the status is "LLM key rejected, running on rules". The provider's error body is never logged or shown. JSON mode is sent when configured, and replies are parsed either way. Startup still logs whether a key is set.

| Variable | Default | What it does |
|---|---|---|
| `LLM_API_KEY` | none | Key for the LLM provider. Without it no client is built and the status is "LLM not configured, running on rules". A keyless local endpoint still needs this set to any value. It is never logged. |
| `LLM_BASE_URL` | `https://api.x.ai/v1` | Base URL of an OpenAI-compatible chat completions API. |
| `LLM_MODEL` | `grok-4.20-0309-non-reasoning` | Model id sent with each request. Must be set for a local endpoint. The default is a dated xAI release, so the model does not change under the app. |
| `LLM_TIMEOUT_MS` | `8000` | Time limit for one LLM attempt, in milliseconds. |
| `LLM_ACTION_TIMEOUT_MS` | `25000` | Time limit for one coach action, including retries and one repair, in milliseconds. |
| `LLM_TEMPERATURE` | `0` | Sampling temperature, from 0 to 2. 0 keeps answers as repeatable as the provider allows. |
| `LLM_JSON_MODE` | `json_object` | How the request asks for JSON: `none`, `json_object` or `json_schema`. Replies are parsed and checked either way. |
| `LLM_RETRIES` | `1` | Extra attempts after a timeout, an HTTP 429 or an HTTP 5xx. A whole number from 0 to 5. Other failures are not retried. |
| `LLM_BREAKER_THRESHOLD` | `2` | Consecutive transport failures (timeout, connection error, HTTP 5xx) before calls stop. An HTTP 429 is retried and does not count. |
| `LLM_BREAKER_COOLDOWN_S` | `30` | Seconds the breaker stays open. The next call is one trial. |
| `LLM_CHAOS` | `ok` | Initial fault injection: `ok`, `timeout`, `error`, `garbage`, `bad_ids`, `slow` or `unauthorized`. There is no runtime toggle yet, so the chaos mode and a rejected key both last until the process restarts. The Step D toggle will change the mode, close the breaker and clear a rejected key. |
| `SKILLPATH_BLOCK_MINUTES` | `20` | The longest study block, in minutes. A longer step is split into parts. |
| `SKILLPATH_SEED` | none | `demo` replaces saved state with the TypeScript-developer profile, goal `rust-backend`, and a plan that starts today, so `/` opens on Today. Any other value stops startup. Unset loads `var/`. |

## LLM failure tests

| Failure | What happens | Test |
|---|---|---|
| Timeout | One retry, then the rules fallback | `llm_timeout_falls_back` |
| HTTP 5xx or 429 | One retry, then the rules fallback | `llm_server_error_retries_then_falls_back` |
| Connection refused | Rules fallback, and the breaker counts it | `llm_unreachable_falls_back` |
| Reply is not JSON | One repair, then the rules fallback | `llm_garbage_repairs_then_falls_back` |
| Breaker open | Rules fallback, and the provider is not called | `breaker_open_skips_llm` |
| No API key | No client is built. Status: "LLM not configured, running on rules" | `llm_not_configured_runs_on_rules` |
| HTTP 401, 403, or a 400 that names an API key | No retry. Later calls stop until the process restarts. Status: "LLM key rejected, running on rules" | `llm_key_rejected_falls_back`, `http_400_invalid_api_key_is_rejected` |

## Verification

```bash
# Format check
cargo fmt --check

# Lints (must pass with zero warnings)
cargo clippy --all-targets -- -D warnings

# Tests
cargo test
```

## API Endpoints

### Health Check

```bash
curl http://127.0.0.1:3000/health
```

**Response:**
```json
{
  "status": "healthy",
  "service": "learning_path_service"
}
```

## Project Structure

```
.
├── skills.json          # Skills (100 starter entries plus the Rust track)
├── data/
│   ├── skill_meta.json  # Minutes, hard and soft prerequisites, transfers
│   └── goals.json       # Goal presets; the demo preset is first
├── src/
│   ├── main.rs          # Axum server entry point
│   ├── lib.rs           # Library root
│   ├── config.rs        # Environment variables, read once at startup
│   ├── domain/          # Catalog, gap, plan, revisions, and semantic diff
│   ├── web/             # Pages, handlers, and JSON storage
│   └── llm/             # LLM advisor: client, decorators, parser, agent loop
├── templates/           # Askama pages
├── assets/              # Vendored htmx
├── docs/                # Challenge docs from starter kit
├── .worklog/            # Decision log (judged artifact)
└── AGENTS.md            # Agent instructions
```

## Skills Data

The service loads `skills.json`. Each skill has exactly three fields:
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

See [AGENTS.md](./AGENTS.md) for contribution guidelines, git identity requirements, and decision log rules.

Git hooks live in `.githooks`. Point Git at them once:

```bash
git config core.hooksPath .githooks
```
