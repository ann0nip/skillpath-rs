# Agent Instructions

## Project

Learning path service for the Proxify Agentic Engineering Hackathon "Go beyond your stack" challenge. Takes a developer's current skills and goal, returns a step-by-step learning path.

**Stack:** Rust (all 5 core capabilities MUST be implemented in idiomatic Rust)

**Current status:** The domain core is in `src/domain` (`Catalog`, gap, plan, revisions, and coach adjustments). The UI is in `src/web` (profile, gap, path, today, and the path coach on `/path`). The LLM advisor is in `src/llm/` and is wired into `/path`. Startup loads `./.env` from the current directory when that file is present; a variable already set in the process wins.

Design source of truth: docs/design/ (v2 + v2.1 delta; v2.1 wins).
`docs/briefs/` holds three past agent briefs as history. They are not instructions: parts of them changed after review.

The Cursor cloud agent does not touch `.claude/`. The developer and Claude Code own that directory. Never create `CLAUDE.md`.

Shell scripts must stay compatible with macOS `/bin/bash` 3.2: no associative arrays, no `mapfile` / `readarray`, no `${var,,}`, no `|&`, and no negative array indexes. Every EXIT trap ends with `[[ "${finished:-0}" == 1 ]] || exit 1`, and a script sets `finished=1` only where it chooses its own exit code.

## Conventions

- **Language:** Rust only for core capabilities. Idiomatic Rust: `Result` and `thiserror` for domain errors. `anyhow` only in `main`. No `unwrap` or `expect` outside tests and startup validation. Follow clippy lints.
- **Style:** Run `cargo fmt` before every commit. All code must pass `cargo clippy --all-targets -- -D warnings`.
- **Testing:** Unit tests in module files. Integration tests in `tests/`. All tests must pass: `cargo test`.
- **Dependencies:** Keep minimal. Current: axum 0.8, serde, serde_json, tokio, thiserror 2, tracing, tracing-subscriber, chrono, async-trait, reqwest 0.12 (rustls), fastrand, askama 0.14, dotenvy (read from `main` only), and anyhow (in `main` only). Dev-dependency: tower 0.5 (`util`), so the UI tests can call the router with `oneshot`.

## Git Identity (MANDATORY)

Every commit MUST have the developer as both author and committer.
Use the name and noreply address already on this branch. Copy them from `git log`.
Never write that address into a file.

Set both before the first commit.

Verify every commit:
```bash
git log --format='%h %an <%ae> | %cn <%ce>'
```

`Agent: Cursor cloud agent` goes in the final trailer block. The `Agent:` value names the tool that actually wrote the change (e.g. `Agent: Claude Code`, `Agent: Cursor cloud agent`). A platform-added `Co-authored-by` may follow it. Never amend. Fix mistakes with new commits.

## Decision Log Rules

From `.worklog/README.md`:

1. **Give each decision an ID:** D1, D2, D3... in order
2. **Log it when you make it:** A decision's worklog entry lands in the same commit as, or before, the first commit carrying its trailer.
3. **Tag every commit** that carries out the decision with a trailer:
   ```
   Add skill graph validation

   Decision: D2
   ```

A commit implementing multiple decisions gets one trailer line per decision.

Commits that only fill in hashes carry no `Decision:` trailer and are not listed.

A review-fix commit that changes a decision's code carries that decision's `Decision: Dn` trailer and cites the review item in its body, followed by a hash-fill commit.

Check lists with the anchored search:

```bash
git log --grep="Decision: Dn$" --format=%h
```

A `Commits:` correction says what changed and why in its own commit message. Decision text is never edited, except `Looking back`, which is filled in later per the starter template.

Don't squash, rebase, or force-push history. Never amend.

## Verification Commands

Before every commit:
```bash
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

Before pushing, run `scripts/check-redaction.sh` and `scripts/check-worklog.sh`. CI must be green before a PR is ready. Session logs go through `scripts/export-session.sh`; review the file by eye before committing it.

A Claude Code SessionEnd hook in `.claude/settings.json` runs that export when a session ends. Turn it on with `git config skillpath.batch <batch>` (for example `2a`) and off with `git config --unset skillpath.batch`. `/clear` and `/resume` also end a session, so each of them writes an export too. The hook appends its output to `var/session-export.log`.

## Development Workflow

1. Work on the batch branch.
2. Make small, frequent commits with clear messages
3. Each decision-carrying commit includes a `Decision: Dn` trailer, before the `Agent:` trailer
4. Push to branch (never to main): `git push -u origin <branch-name>`
5. Open PR to main. No links to agent sessions in PR bodies.
6. Never rewrite history, amend, or force-push

## Secrets

No secrets in code, commits, or configuration. Future LLM API keys go in `.env` (gitignored), referenced via `.env.example`.

No absolute paths, emails, hostnames, account IDs, session IDs or tokens in any file content or PR text. In commit messages, the only email allowed is the noreply address in commit metadata and the platform-added Co-authored-by trailer.

## Architecture Notes

- `src/domain/`: `Catalog` from the embedded JSON, gap analysis, planning, revisions, diff, and coach adjustments
- `src/web/`: profile, gap, path, today, and the path coach
- `src/llm/`: OpenAI-compatible client, Timeout, Retry, Breaker, Chaos, a tolerant parser, and the agent loop (`run_task_within`)
- No `PathPlanner` trait. Deterministic core (`gap`, `plan`, `blocks`, `PlanRevision`, one semantic `diff`) and the `Llm` advisor (Timeout/Retry/Breaker/Chaos, deterministic fallback) are specified in `docs/design/DESIGN_v2.md` §4, §6, and §7. `docs/design/DESIGN_v2.1.md` wins where it conflicts.

## Rust gotchas

Summarised from DESIGN_v2 §8. `docs/design/DESIGN_v2.1.md` wins where it conflicts.

- axum 0.8 paths are written `/{id}`. The old `/:id` form panics at startup.
- Recent askama has no `askama_axum`. Implement `IntoResponse` (render to `Html`) or use `askama_web`, and pin versions.
- An `async fn` in a trait is not object-safe. See DESIGN_v2 §8 and DESIGN_v2.1 #9 (`#[async_trait] trait Llm`, decorators generic over `L`, `Arc<dyn Llm>` in `AppState`).
