# Work log

Record the decisions that shaped your solution, and why you made them. Pick real choices you had to weigh, not every small step. Judges and reviewers read this alongside your code, demo and agent files.

Keep it short: a few lines per field is enough. Don't put your name or other personal details in this file.

## Linking decisions to your git history

Every decision must be traceable in your commits. Follow these three rules:

1. **Give each decision an ID**: `D1`, `D2`, `D3`, and so on, in the order you make them.
2. **Log it when you make it.** Add the entry to this file in the same commit as the first code that carries the decision out, or in an earlier commit. Don't write the log at the end.
3. **Tag every commit that carries the decision out** with a trailer on the last line of the commit message:

   ```
   Add retry wrapper for outbound HTTP calls

   Decision: D4
   ```

   A commit that carries out more than one decision gets one trailer line per decision.

Don't squash, rebase or force-push your history, because that removes the link between this log and your code.

Check your links before you submit:

```
git log --grep="Decision: D4" --oneline
git log --oneline -- .worklog/README.md
```

The first command should list the commits for that decision. The second should show this file growing over the five days, not appearing in one commit at the end.

## About your build

| | |
|---|---|
| Stack you built in | Rust |
| Interface (API, CLI, UI, other) | JSON REST API (axum) |
| Coding agent(s) and model(s) | Cursor cloud agent, Claude Sonnet 4.5 |
| LLM used in the agent feature | TBD (batch 5) |
| Extensions built, if any | None |

## Decisions

### D1. Rust over Elixir

- **When:** day 1
- **Area:** stack choice
- **Context:** Challenge required learning a stack far from home stack (TypeScript). Agent recommended both Rust and Elixir as FAR tier options. Need idiomatic code for judges, robust LLM failure handling for capability 5, and compiler help catching agent mistakes.
- **Options considered:** Rust (systems language, strong typing, Result types, clippy/rustfmt for idiomatic code); Elixir (functional, OTP for resilience, pattern matching).
- **Choice:** Rust.
- **Why:** Result+thiserror give typed, idiomatic error handling perfect for LLM failures. Clippy enforces idiomatic patterns judges require. Compiler catches agent mistakes early in unfamiliar territory. Trade-off: steeper learning curve, slower iteration, longer compile times vs Elixir's fast feedback.
- **Agent's role:** Human brief: Rust over Elixir chosen by human on agent's recommendation. Agent set up project structure and implemented foundation.
- **Commits:** `ed0f5d0`, `ad10fdd`, `f75361d`, `d8dd090`
- **Looking back:** Too early to assess. Foundation batch complete.

---

### D2. Axum + JSON file storage for foundation

- **When:** day 1
- **Area:** architecture
- **Context:** Foundation batch needs HTTP server and profile persistence. Future batches add domain logic. Keep dependencies minimal while enabling incremental growth.
- **Options considered:** axum (tokio-native, composable); actix-web (mature, fastest benchmarks); JSON files (zero setup); SQLite (structured queries, concurrent access).
- **Choice:** axum + JSON file storage.
- **Why:** axum integrates with tokio ecosystem (consistency), async-first matches Rust async patterns, middleware composition enables future auth/validation layers. JSON files defer database choice until domain model stabilizes (batch 2+). Trade-off: JSON file locks limit concurrency, but profile operations are low-volume in a learning hackathon service.
- **Agent's role:** Agent proposed this stack, human accepted. Agent implemented server skeleton and health endpoint.
- **Commits:** `ed0f5d0`, `ad10fdd`, `f75361d`, `d8dd090`
- **Looking back:** Too early to assess. JSON storage deferred to batch 2 when domain model is finalized.

## Anything else

Optional: known limitations, shortcuts you took because of the five-day window, or what you'd build next.
