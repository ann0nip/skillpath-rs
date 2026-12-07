# Agent briefs

These files are history, not instructions.
Each one is the version from before its review asked for edits, so parts of it were not built as written.
An agent working in this repo follows `AGENTS.md` and `docs/design/`, never these briefs.

Each step went to a coding agent as one closed brief (`docs/design/DESIGN_v2.md` §11).
Claude Code reviewed the briefs for Steps C, D and F against the code on `main` before the Cursor cloud agent ran them.

The three files here are those briefs, copied unchanged from the files Claude Code read in the reviews.
The same text is in the session logs named below.
The cloud agent's own sessions for PRs #10–#15 could not be exported (`agent-sessions/INDEX.md`), so these briefs and the reviews are the record of how that agent was steered.

- [step-c.md](step-c.md): Step C, the domain follow-ups from the Step A reviews and the rules-only UI. They shipped as Step C1 (#11) and Step C2 (#13). The review found one blocker: as written, the work log lint could not pass, so it proposed that C add no work log entry. Line 5 says plan-core.md "v2 changes" items 7–8 are pasted below the brief; that paste is not in the file, and plan-core.md is not in the repo. Review: `agent-sessions/2026-12-05_batch-2c_claude.jsonl`.
- [step-d.md](step-d.md): Step D, the path coach (#14). Verdict: launch after edits, for six gaps that could lead the agent to build the wrong thing or break the CI checks. Review: `agent-sessions/2026-12-06_batch-2d_claude.jsonl`.
- [step-f.md](step-f.md): Step F, polish (#15). Verdict: launch after edits. Two instructions in §1 were wrong for this crate: a `pub(crate)` helper in `src/config.rs` cannot be called from the `main.rs` binary, and `dotenvy::from_path` calls `std::env::set_var` after Tokio's worker threads have started. The agent built the replacement the review gave (`8e6f7d9`). The PR #15 review calls this brief prompt-F. Review: `agent-sessions/2026-12-06_batch-2f_claude.jsonl`.

These are the versions the reviews read.
The reviews asked for edits before each run, and the edited text that went to the agent was not kept.
The briefs for the other steps are not in the repo.
