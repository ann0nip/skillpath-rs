# Learning Path Service

**Stack:** Rust

A learning path service built for the Proxify Agentic Engineering Hackathon (challenge: "Go beyond your stack"). Takes a developer's current skills and a goal, returns a personalized step-by-step learning path.

## Status

**Foundation batch (batch 1):** Complete
- ✅ Cargo crate skeleton with axum server
- ✅ Load and validate `skills.json` into typed skill graph
- ✅ Health endpoint
- ✅ Unit tests for skill graph

**Next batches:** Profile management, gap analysis, learning path generation, progress tracking, agent feature with LLM.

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
# Run the server
cargo run

# Server starts on http://localhost:3000
```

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
curl http://localhost:3000/health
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
├── skills.json          # Skill graph data (100 skills from starter kit)
├── src/
│   ├── main.rs          # Axum server entry point
│   ├── lib.rs           # Library root
│   ├── error.rs         # Error types (thiserror)
│   └── skill_graph.rs   # Skill graph with validation & tests
├── docs/                # Challenge docs from starter kit
├── .worklog/            # Decision log (judged artifact)
└── AGENTS.md            # Agent instructions
```

## Skills Data

The service loads a graph of 100 skills from `skills.json`. Each skill has:
- `id`: Unique identifier
- `name`: Skill name
- `parent_id`: Optional parent. Hierarchy only, not a prerequisite tree. Prerequisites live in `skill_meta.json` (DESIGN_v2 §6.4).

The skill graph validates all parent references at startup.

## Development

See [AGENTS.md](./AGENTS.md) for contribution guidelines, git identity requirements, and decision log rules.

Git hooks live in `.githooks`. Point Git at them once:

```bash
git config core.hooksPath .githooks
```
