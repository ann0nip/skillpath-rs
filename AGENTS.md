# Agent Instructions

## Project

Learning path service for the Proxify Agentic Engineering Hackathon "Go beyond your stack" challenge. Takes a developer's current skills and goal, returns a step-by-step learning path.

**Stack:** Rust (all 5 core capabilities MUST be implemented in idiomatic Rust)

**Current status:** Foundation batch complete. Capabilities 1-3 (profile, gap analysis, learning path) and capabilities 4-5 (progress tracking, agent feature) are implemented in future batches.

Design source of truth: docs/design/ (v2 + v2.1 delta; v2.1 wins).

## Conventions

- **Language:** Rust only for core capabilities. Idiomatic Rust required: use `Result` and `thiserror` for errors, no `unwrap()` outside tests, follow clippy lints.
- **Style:** Run `cargo fmt` before every commit. All code must pass `cargo clippy --all-targets -- -D warnings`.
- **Testing:** Unit tests in module files. Integration tests in `tests/`. All tests must pass: `cargo test`.
- **Dependencies:** Keep minimal. Current: axum, serde, tokio, thiserror, tracing.

## Git Identity (MANDATORY)

Every commit MUST have:
- Author AND committer name: "Juan Martin Gimenez"
- Author AND committer email: 2248100+ann0nip@users.noreply.github.com

Set before first commit:
```bash
git config user.name "Juan Martin Gimenez"
git config user.email "2248100+ann0nip@users.noreply.github.com"
```

Verify every commit:
```bash
git log --format='%h %an <%ae> | %cn <%ce>'
```

Every commit message ends with a trailer that names the tool: `Agent: Cursor cloud agent`. Do not add Co-authored-by trailers.

## Decision Log Rules

From `.worklog/README.md`:

1. **Give each decision an ID:** D1, D2, D3... in order
2. **Log it when you make it:** Add entry to `.worklog/README.md` in the same commit as the first code carrying it out (or earlier), never at the end
3. **Tag every commit** that carries out the decision with a trailer:
   ```
   Add skill graph validation

   Decision: D2
   ```

A commit implementing multiple decisions gets one trailer line per decision.

Don't squash, rebase, or force-push history.

## Verification Commands

Before every commit:
```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Development Workflow

1. Create feature branch: `git checkout -b cursor/<descriptive-name>-81fd`
2. Make small, frequent commits with clear messages
3. Each decision-carrying commit ends with `Decision: Dn` trailer
4. Push to branch (never to main): `git push -u origin <branch-name>`
5. Open PR to main
6. Never rewrite history / force-push

## Secrets

No secrets in code, commits, or configuration. Future LLM API keys go in `.env` (gitignored), referenced via `.env.example`.

## Architecture Notes

- `src/skill_graph.rs`: Load and validate skills.json into typed graph
- Future modules: profile storage, gap analyzer, path planner, progress tracker
- PathPlanner will be a trait: deterministic impl now, LLM-backed impl with fallback later
