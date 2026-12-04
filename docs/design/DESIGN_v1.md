# SkillPath (skillpath-rs) — Design for review

Context: Proxify "Agentic Engineering Hackathon", challenge "Go beyond your stack".
Brief: build a service that takes a developer's current skills and a goal (a role, a project or a new stack)
and returns a personal learning path they can work through step by step. Built with coding agents,
in a stack outside the developer's own, in five days. Home stack: TypeScript. Chosen stack: **Rust**
(all five core capabilities must be in Rust; extras may use any tech).

Deadline: Wed Dec 9, 09:00 CET. Demo video max 3 min, screen recording only.

## Judging (as published)
- All five core capabilities working in the video.
- Idiomatic code in the chosen stack.
- An agent feature that holds up, even when an LLM call fails.
- Also required: agent files, decision log (.worklog, < 200 lines, ID per decision, `Decision: Dn`
  commit trailers, logged as you go), no squash/rebase/force-push, redact paths/emails/account IDs, no secrets.
- No published weights or tie-breakers. Extensions only break ties.
- Hints on the challenge page: "what to skip because you already know it from another language",
  "an agent that argues with you about the order of the steps", "fits in 20 minutes before standup
  and still works after a missed day".

## Product
A Rust web app. You tell it what you know and where you want to go; it builds a personal study plan that
skips what you already bring, fits short sessions, and re-plans when life gets in the way.

## The five capabilities
1. **Skill profile** (skills, levels, experience, goal) — two steps:
   - Quick: free-text input ("tell us what you know") plus the goal. The LLM proposes a profile
     (skills mapped to `skills.json`, level, years); the user reviews/edits before saving.
   - Optional (3–4 min): adaptive interview. Concept questions about the home stack
     (stack-agnostic, e.g. shared mutable state), plus one entry question on the target language
     ("have you used Rust?" — if no, target starts at zero; if yes, 1–2 target questions).
     Difficulty goes up on a good answer, down on a bad one. One good answer can mark a concept as known.
   - Without LLM: manual form. No file uploads (no PDF, no LinkedIn URL).
2. **Gap analysis** over the provided `skills.json` (flat list of 100 `{id, name, parent_id}`;
   no levels, prerequisites or durations — we model those). Shows missing skills for the goal;
   skills can be added/removed and the gap recalculates.
3. **Learning path**: ordered steps, each tagged skip / review / learn, with durations, split into
   20-minute blocks (configurable).
4. **Progress check**: done vs next. Missed day or goal change → re-plan with a visible diff
   ("what changes if the path changes"). Marking a step "easy, already knew it" pulls similar steps forward.
5. **Agent feature**:
   - Builds the profile from free text and runs the interview.
   - Decides what to skip because you already know it from TypeScript, with reasons.
   - Lets the user argue the order ("I want async before ownership"): it answers and re-orders.

## LLM failure handling (core of the judging)
- LLM behind a trait; OpenAI-compatible HTTP client (any provider via base URL + key + model env vars).
- Timeout, retry with backoff, strict serde validation of responses.
- On failure: deterministic fallback (manual form, fixed multiple-choice question bank, rule-based
  skip/order), "degraded mode" banner in the UI, and each degraded artefact is marked.
- Recovery: when the LLM answers again, on the next action the app upgrades the marked parts,
  shows a diff and offers undo. No silent background changes.
- Demo: cut the LLM on purpose, show degraded mode, reconnect, show the plan fix itself.

## Stack
- Rust, axum, askama + htmx (server-rendered UI, all Rust). JSON file storage.
- LLM: mock implementation in tests; local Ollama (`qwen2.5:14b-instruct`) for dev; xAI for the video.
- Quality gates: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`.
- Everything in the repo in English.

## Batches (implemented by a cloud coding agent, small closed briefs, PR per batch)
- Batch 1 (done): starter kit files, crate with skills.json loading/validation, axum `/health`,
  AGENTS.md, README, .env.example, worklog D1 (Rust) and D2 (axum + JSON storage).
- Batch 2: capabilities 1–4 with the web UI and manual profile, no LLM.
- Batch 3: agent feature (profile from text, interview, skip decisions, argue order), failure handling, recovery.
- Batch 4: polish, README (how to run, env vars, Ollama/xAI, tests, forcing degraded mode), worklog cleanup.
- Then: 3-minute video script.

## Out of scope
PDF/CV upload, LinkedIn by URL, a self-rewriting algorithm or learning across all users.

## Questions for the reviewer
1. Is the scope realistic for ~4.5 days with a coding agent? What would you cut first?
2. Does the agent feature do enough "real work" and is the failure/recovery story convincing to judges?
3. Is axum + askama + htmx + JSON files the most idiomatic, lowest-risk Rust choice here?
4. How would you model levels, prerequisites and durations on top of the flat skills.json?
5. Anything in the rules (worklog, redaction, git history) we are at risk of breaking?
6. How would you structure the 3-minute video so all five capabilities and the failure case are visible?
