# SkillPath — Design v2.1 delta

> v2.1, 2026-12-04, after the second review round. Applies on top of `DESIGN_v2.md`; where they conflict, this file wins.
> Both reviewers agreed on these 15 changes, and the developer closed the design.

> Note, 2026-12-06: Ollama was dropped as a supported and tested provider. The client stays OpenAI-compatible, so a local OpenAI-compatible endpoint works by configuration only. `LLM_API_KEY` must be set to any value, because an empty key builds no client, and `LLM_MODEL` must be set. Raise `LLM_TIMEOUT_MS` for a large model. Items 7 and 8 below are unchanged.

> Note, 2026-12-07: D8 and D9 in `.worklog/README.md` supersede the note above. Local Ollama `qwen2.5:7b` is supported again as the path coach's demo model, and the video uses it. D9's OpenRouter setup is not used for the video.

1. **§12 Stretch order:** objective + doc link → `proptest` → block-length UI → adaptive interview.
   Build the interview only after 3b is merged and the video rehearsal is done, and only as an LLM-free
   micro version: a fixed multiple-choice bank, one question per claimed Working/Fluent skill, and a wrong
   answer lowers the level by one.
2. **§5.5 / §7.3 The LLM returns edits, not documents.** Profile: `[{id, level, years?}]` + goal.
   Transfers: `[{skill_id, action, from, reason}]`. Argue: `[{step, before|after}]` + explanation.
   The core applies the edits.
3. **§5.5 The core computes the counter-offer:** the earliest position after all hard prerequisites.
   The LLM writes only the explanation; the fallback uses a template message.
4. **§7.3 Transfer validation:** `from` must be a profile skill at Working or above. The LLM can lower a
   step by only one level (Learn→Review or Review→Skip), never Learn→Skip.
5. **§6.4 Durations:** Learn 1.0, Learn with Partial transfer 0.75, Review 0.35, Skip 0; round up to 5 min;
   named consts.
6. **§7.2 Breaker:** only transport failures count; threshold 2, cooldown 30 s. Chaos mode is shared
   runtime state in `AppState` (`Arc<AtomicU8>`), not read once from env. The dev toggle resets the
   breaker and says so in the UI.
7. **§7.1 Per-provider env:** `LLM_TIMEOUT_MS` (8000 for xAI; `.env.example` shows 60000 for Ollama),
   `LLM_JSON_MODE=none|json_object|json_schema`, `LLM_TEMPERATURE=0`. Pin the exact xAI model ID and
   record it in the README.
8. **New: eval harness.** `cargo run --bin llm-eval`, about 8 fixed scenarios (including the demo persona
   and "async before ownership"), run locally by the developer against both providers. It reports parse,
   validate, repair and fallback rates plus p50 latency. Results go in the 3a/3b PRs. Never runs in CI.
   The cloud coding agent never holds the xAI key.
9. **§8 Decisions on the §15 questions:**
   - Hand-rolled decorators, not `tower` (each about 40 lines, easy to test with the mock).
   - `#[async_trait] trait Llm: Send + Sync`; decorators generic over the inner `L`; `AppState` holds `Arc<dyn Llm>`.
   - `include_str!` for `skills.json`, `skill_meta.json` and `goals.json`, parsed into a validated
     `Catalog` at startup, plus a unit test that the embedded data validates; `Catalog::from_strs` for
     test data. No file paths in error messages.
   - Four levels; years are informational only (unless the starter kit defines levels).
     D10 (`.worklog/README.md`) replaces this for the coach: a cited source skill with years set needs
     at least 2 years. The planner still ignores years.
   - Today view is home when a plan exists; otherwise `/` goes to onboarding.
10. **§8 Clippy:** `clippy.toml` with `allow-unwrap-in-tests = true` and `allow-expect-in-tests = true`;
    `#![warn(clippy::unwrap_used, clippy::expect_used)]`, enforced by `-D warnings`.
11. **§9.2 Worklog:** `Commits:` values may be corrected in a new commit whose message says what and why;
    decision text is never edited. The CI lint cross-checks `Commits:` against
    `git log --grep "Decision: Dn"`. CI checkout uses `fetch-depth: 0`.
12. **§9.4 Session logs, treated as mandatory:** `agent-sessions/` in each tool's native format, named
    `YYYY-MM-DD_batch-<n>_<tool>.<ext>`, with `INDEX.md` (session → batch → PR) and `REDACTION.md`
    (placeholders `<path>`, `<email>`, `<id>`, `<secret>`). Redact with a script, run gitleaks, then skim
    by eye. Redact, don't prune. Committed through a PR per batch. Includes the review sessions.
13. **§9.1 GitHub:** a ruleset on all branches blocking force-push; linear history off; no bypass actors;
    auto-delete of head branches off; push protection on. The agent never merges its own PRs.
14. **§9.3 Attribution and secrets:** the developer stays author and committer; agent commits add a
    trailer naming the tool. The noreply email is fine in commit metadata, never in file contents.
    `.claude/settings.json` denies `Read(./.env)`.
15. **Process:** commit DESIGN v1, v2 and v2.1 as separate commits so the review shows in the history,
    and add a worklog entry recording that the design was reviewed by two agents.
