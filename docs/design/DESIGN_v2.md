# SkillPath (skillpath-rs) — Design v2

> v2, 2026-12-04, after design review. Replaces v1. Changes are summarized in §1.
> **Implementing agent: read §0 first.** You are expected to push back on anything here you think is wrong (§0.2, §15).

## TL;DR for the implementing agent

- The **deterministic planner is the core**; the LLM only proposes, and the core validates. An LLM failure must never break the plan.
- Every LLM task runs the same loop: propose → parse (tolerant) → validate (strict) → one repair → deterministic fallback, marked as degraded.
- One `PlanRevision` model and one semantic `diff` power re-plan, argue, recovery and undo.
- **Hard rules (§9):** merge commits only; never amend, rebase or force-push; append-only worklog with `Decision: Dn` trailers; no paths, emails, account IDs or secrets, ever. History can't be rewritten, so mistakes are permanent.
- Work in the batches of §11, one PR each. If you disagree with a decision, say so in the PR under `## Pushback` before building on it.

---

## 0. How to use this document

### 0.1 Source of truth
1. **The starter kit spec** (full brief, skill graph, work log template, submission checklist). If this design conflicts with it, the spec wins. Stop, flag the conflict in the PR description, and propose the smallest change.
2. This document.
3. The brief for the current batch.

This design makes assumptions about the starter kit that you must **verify before Batch 2a** (flag any mismatch):
- `skills.json` is a flat list of ~100 `{id, name, parent_id}`, with no levels, prerequisites or durations.
- The spec does not prescribe a goal format (we define `goals.json`).
- The format of the work log template (follow it over the format suggested in §9.2).
- The submission checklist, in particular whether **agent session logs** are required. The challenge FAQ asks "What if my tool keeps no session logs?", which suggests they are.

### 0.2 Challenging decisions
Everything in §§3–8 and §§11–13 is a decision, not a law. If you think one is wrong, costs more than it's worth, or has a simpler alternative:
- Say so **before** building on it, in a `## Pushback` section of the PR description (or in your first message for the batch): what you would change, why, and what it costs.
- If the developer isn't available to answer, implement the documented choice and leave the objection in the PR. Don't deviate silently.
- An accepted pushback becomes a new worklog entry that supersedes the original. Old entries are never edited.

**Not negotiable:** §9 (git, worklog, redaction) and the five core capabilities in §5. Those are competition rules.

---

## 1. What changed from v1

| v1 | v2 | Why |
|---|---|---|
| Adaptive interview (3–4 min) | **Cut** | It was the most expensive item, and none of the five capabilities needs it. Free text plus review covers capability 1. |
| Rules as a fallback for the LLM | **Deterministic planner is the core; the LLM is an advisor** | An LLM failure degrades explanations and extras, never the plan. |
| Strict serde validation | Tolerant parsing + **strict semantic validation** + one repair attempt | Most real LLM failures are valid JSON with wrong content. |
| Timeout + retry | Adds a **circuit breaker** and a **fault-injection decorator** | Without a breaker, every click waits out the timeouts while the LLM is down. |
| Recovery: auto-upgrade + undo | **Proposed diff with Apply / Keep** | Simpler, a stricter "no silent changes", and user edits are never overwritten. |
| Prerequisites unspecified | **Hard / Soft prerequisites** in a curated sidecar file | Lets the agent actually argue: accept, warn, or counter-offer. |
| — | **Availability** (minutes/day, days/week, optional target date) | Makes "missed a day" re-planning meaningful. |
| — | **Goal presets** (`goals.json`) | Capability 2 needs a target skill set, which v1 didn't define. |
| — | **Today view** as the home page | Answers the "20 minutes before standup" hint directly. |
| — | **Origin badges** (AI / Rules / You) | Makes degraded mode visible and protects user edits. |
| — | **Plan revisions + one semantic diff** | One mechanism for re-plan, argue, recovery and undo. |
| Batches 2 and 3 | Split into 2a/2b and 3a/3b | Smaller, closed briefs. |
| "Worklog cleanup" in Batch 4 | **Worklog review, append-only** | Rewriting contradicts "logged as you go", and history can't be rewritten. |

---

## 2. Context and constraints

- **Challenge:** Proxify "Agentic Engineering" hackathon, challenge "Go beyond your stack". Build a service that takes a developer's current skills and a goal (a role, a project or a new stack) and returns a personal learning path they can work through step by step. Solo, built with coding agents, in a stack outside the developer's own.
- **Home stack:** TypeScript. **Built in:** Rust. All five core capabilities must be in Rust; extras may use any tech.
- **Deadline:** Wed Dec 9, 09:00 CET. The developer works in UTC−3, where that is 05:00, so **the effective deadline is Tuesday night**.
- **Scoring, as published:** the video must show the five core capabilities working. Judges then score how idiomatic the code is in the chosen stack, and how well the agent feature works, **including when an LLM call fails**. Extensions add no points: they only break ties between shortlisted entries, and only count if they appear in the video.
- **Submission:** code, the stack built in, a demo video of up to 3 minutes (screen recording), the work log and the agent configuration. The full checklist is in the starter kit.
- **Other rules:** no code written before kick-off. Public templates, generators and libraries are fine.
- **Challenge hints we design for:**
  1. What to skip because you already know it from another language.
  2. An agent that argues with you about the order of the steps.
  3. A path that fits in the 20 minutes before standup and still works after a missed day.
- The hackathon gives participants feedback on **how they work with coding agents**. The repo's agent configuration and history are evaluated, not only the product (§9.4).

---

## 3. Product

A Rust web app. You tell it what you know and where you want to go. It builds a study plan that skips what you already bring, fits short sessions, argues with you about the order, and re-plans when life gets in the way.

The engine is generic: any home stack → any goal that can be expressed in `skills.json`. The demo persona is a TypeScript developer moving to Rust backend work.

Single local user. No auth, no deploy.

---

## 4. Architecture principle: deterministic core, LLM as advisor

```
            ┌──────────── deterministic core (pure Rust, no IO) ─────────────┐
 profile ──►│ gap(profile, goal, meta) ─► plan(gap, profile, meta) ─► blocks │──► PlanRevision
            └─────────────────────────────▲──────────────────────────────────┘
                                          │ proposals (validated)
            ┌──────────── LLM advisor ────┴────────────────┐
            │ free text → profile draft                     │
            │ transfer-based skips + reasons                │
            │ argue order (accept / warn / counter)         │
            └───────────────────────────────────────────────┘
```

- The planner always produces a valid plan without the LLM.
- The LLM proposes and the core validates. Nothing from the LLM reaches storage without passing validation.
- When the LLM is down, the user loses three things. Each has a fallback:

  | Lost | Fallback |
  |---|---|
  | Free-text profile | Manual form |
  | Extra transfer-based skips and their natural-language reasons | Rule-based skips and reasons |
  | Free-text arguing | Move up/down controls with rule-based messages |

  The plan itself is always there.
- The headline the video should show: *"Rules only: 14 h. With the agent: 9 h 20, with 6 steps skipped because you already know X from TypeScript."* (Numbers are illustrative.)

---

## 5. Core capabilities

Each capability lists its behaviour, the LLM's role, the fallback, and acceptance criteria (AC). Batch PRs are checked against the AC.

### 5.1 Skill profile
- The user writes free text ("tell us what you know") and a goal. The LLM proposes skills (mapped to `skills.json` ids), a `Level` for each, and years of experience. The user reviews and edits before saving. Every field carries an `Origin`.
- Availability: minutes per day, days per week, optional target date.
- Fallback: a manual form (searchable skill picker + level select). No file uploads.
- **AC:**
  - The profile can be created entirely by hand with the LLM disabled.
  - LLM-proposed skills with unknown ids are dropped and reported, never saved.
  - User edits are `Origin::User`.

### 5.2 Gap analysis
- The goal becomes a target set `[(SkillId, Level)]`, either from a preset in `goals.json` or mapped from free text by the LLM (and validated against the ids).
- Gap = target skills where the current level is below the required level, plus their unmet hard prerequisites.
- Adding or removing a profile skill recalculates the gap (htmx partial).
- Fallback: a preset picker.
- **AC:**
  - Removing a skill updates the gap without a full page reload.
  - The gap is identical for identical inputs (pure function, tested).

### 5.3 Learning path
- Ordered steps. Each has an `Action` (Skip / Review / Learn), a reason and a duration, and is split into blocks of N minutes (default 20, configurable by setting or env var).
- Totals and an ETA derived from availability.
- **AC:**
  - The order respects every hard prerequisite.
  - No block is longer than N minutes.
  - Skip steps take 0 minutes and have a reason.
  - The total equals the sum of the steps.

### 5.4 Progress check
- **Today view (home page):** shows only the next block, with Start / Done / "Easy, already knew it" / "Can't today".
- An overview of what's done and what's next.
- **Missed a day** (a button, plus detection from the clock) triggers a re-plan. With a target date, the re-plan offers three options: move the date, add a block, or downgrade some Learn steps to Review. The result is shown as a semantic diff.
- **Goal change** triggers a re-plan, shown as a diff.
- **"Easy, already knew it"** on a step downgrades its siblings (same `parent_id`) from Learn to Review and moves them forward, respecting hard prerequisites.
- **AC:**
  - A re-plan never loses or un-completes done steps.
  - Every re-plan creates a `PlanRevision` and shows its diff.
  - Nothing changes without a user action.

### 5.5 Agent feature
Three LLM tasks, all run through the same loop (§7.4):
1. **Profile from free text** (§5.1).
2. **Transfer skips:** decides what to skip or review because the user already knows a related skill from their home stack, with a reason for each decision.
3. **Argue the order:** the user writes something like "I want async before ownership". There are three outcomes:
   - `Accept`: the reorder is valid and is applied as a new revision.
   - `AcceptWithWarning`: it violates only soft prerequisites. It is applied and a warning is shown.
   - `Counter`: it violates a hard prerequisite. The agent explains why and proposes the closest valid order, which the user can accept.
   - Fallback without the LLM: move up/down controls, checked by the same validator, with rule-based messages.

Prompts are versioned files (`prompts/` or askama templates). Mapping prompts include the full skill list (id + name; 100 entries is small) and ask for ids only.

- **AC:**
  - Each task works, in degraded form, with the LLM disabled.
  - Each task has tests for every relevant failure mode in §7.6.

---

## 6. Data model

### 6.1 Files
- `data/skills.json`: provided by the starter kit, read-only.
- `data/skill_meta.json`: a curated sidecar file (drafted by the agent, reviewed by the developer). Only skills reachable from the goal presets need full metadata. The rest get defaults: default `minutes`, no prerequisites, no transfers.
- `data/goals.json`: 3–5 goal presets.
- `var/`: user state (profile, plan revisions) as JSON, git-ignored.
- Demo seed: `SKILLPATH_SEED=demo` loads a pre-built demo profile for the video.

### 6.2 Types (sketch)

```rust
pub struct SkillId(String);                       // newtype, validated against skills.json

pub enum Level { None, Aware, Working, Fluent }
pub enum Action { Skip, Review, Learn }
pub enum Origin { Llm, Rules, User }

pub struct SkillMeta {
    pub id: SkillId,
    pub minutes: u16,                             // base cost of Learn
    pub requires: Vec<Prereq>,
    pub transfers_from: Vec<Transfer>,
}
pub struct Prereq   { pub id: SkillId, pub kind: PrereqKind }                       // Hard | Soft
pub struct Transfer { pub from: SkillId, pub strength: Strength, pub why: String } // Full | Partial

pub struct Goal { pub id: String, pub name: String, pub required: Vec<(SkillId, Level)> }

pub struct PlanRevision {
    pub id: RevisionId,
    pub parent: Option<RevisionId>,
    pub source: RevisionSource,                   // Initial | Replan | Argue | Recovery | UserEdit
    pub created_at: DateTime<Utc>,
    pub plan: Plan,
}
```

Transfers are generic links between skills (for example `Promises` → `async/await`, Partial), never "TypeScript" hard-coded.

### 6.3 Validation (at startup and in a test)
- Every id in `skill_meta.json` and `goals.json` exists in `skills.json`.
- The hard-prerequisite graph is acyclic.
- `minutes` is within a sane range (for example 10–240).

Startup fails with a clear error if any check fails.

### 6.4 Planning rules
- **Action:** `Fluent` → Skip. `Working`, or a `Full` transfer from a known skill → Review. Otherwise → Learn. The LLM can propose more Review or Skip steps through transfer reasoning; its proposals are validated.
- **Duration:** Learn = `minutes`. Review ≈ 35 % of `minutes` (a constant you can tune). Skip = 0.
- **Order:** topological sort over hard prerequisites. Ties are broken by goal priority, then by `parent_id` cluster (so related steps stay together), then by id (stable).
- **Blocks:** each step is split into blocks of at most N minutes. A step has at least one block; long steps become "Part 1/3", and so on.
- **Similarity:** steps are similar when they share a `parent_id`.
- **The LLM never infers prerequisites at runtime.** Prerequisites live only in `skill_meta.json`, so plans stay deterministic and testable.

### 6.5 Revisions and diff
- Plans are stored as an append-only list of `PlanRevision`. Undo creates a new revision equal to an earlier one.
- `diff(a, b)` describes changes in plan terms, not text: a step added, removed or moved (±N places); an action changed (Learn → Review, −25 min); the change in the total time and the ETA. The same diff component renders re-plan, argue, recovery and undo.

### 6.6 Storage
- JSON files with atomic writes (temp file + rename), with state behind a `RwLock`. Use `tokio::sync` only if the lock is held across an `.await`.
- No SQLite.

---

## 7. LLM integration and failure handling

### 7.1 Client
- A `Llm` trait with an async `complete` method, and one OpenAI-compatible HTTP implementation configured by `LLM_BASE_URL`, `LLM_API_KEY` and `LLM_MODEL`.
- Use the provider's JSON mode (`response_format`) where it is supported, but never depend on it.
- Providers: a mock in tests, local Ollama for offline development, xAI for the video. **Test against xAI from Batch 3a onwards**, not only Ollama: JSON behaviour differs between models.

### 7.2 Decorator stack

```rust
// Innermost = provider. Chaos wraps the provider, so the outer layers react
// to simulated failures exactly as they would to real ones.
let provider = Chaos::from_env(OpenAiCompat::from_env()?);
let llm = Breaker::from_env(Retry::from_env(Timeout::from_env(provider)));
```

| Layer | Default | Env |
|---|---|---|
| Timeout | 8 s per attempt | `LLM_TIMEOUT_MS` |
| Retry | 1 retry with jittered backoff; only on timeout, 5xx or 429 | `LLM_RETRIES` |
| Breaker | opens after 2 consecutive failed calls; half-open after 60 s | `LLM_BREAKER_THRESHOLD`, `LLM_BREAKER_COOLDOWN_S` |
| Chaos | `ok` | `LLM_CHAOS` = `ok`, `timeout`, `error`, `garbage`, `bad_ids` or `slow` |

While the breaker is open, LLM-backed actions go straight to the fallback with no waiting.

### 7.3 Parsing and validation
- **Syntax, tolerant:** strip code fences, extract the first JSON object, and deserialize into typed structs (unknown fields are ignored).
- **Semantics, strict,** per task:
  - Every id exists in `skills.json`.
  - A reorder loses and duplicates no steps.
  - Hard prerequisites are respected. A violation is not an error in an argue task: it produces a `Counter` outcome.
  - Durations and levels are within range.
  - Reasons are not empty.

### 7.4 Agent loop (every LLM task)
1. Propose (the LLM returns JSON).
2. Parse (tolerant).
3. Validate (strict).
4. If the proposal is invalid, make one repair call with the validator's errors as feedback.
5. If it is still invalid, or on any transport error, use the deterministic fallback. The artefact is marked `Origin::Rules` and the degraded banner turns on.

At most 2 LLM calls per user action.

### 7.5 Degraded mode and recovery
- A banner reads "Agent unavailable — showing rule-based results". The affected artefacts carry the Rules badge.
- Recovery happens **on the next user action**, never in the background. If the breaker is closed and Rules-origin artefacts exist, the app computes the enriched version and shows "Agent is back — here's what would change", with the diff and **Apply / Keep** buttons.
- Recovery never overwrites `Origin::User` values.
- A dev toggle in the UI (only when `SKILLPATH_DEV=1`) switches chaos modes live; it is used in the video.

### 7.6 Failure matrix (goes into the README; one test per row)

| Failure | Behaviour | Test (suggested name) |
|---|---|---|
| Timeout | Fallback after at most 1 retry; banner | `llm_timeout_falls_back` |
| HTTP 5xx / 429 | Retry once, then fallback | `llm_server_error_retries_then_falls_back` |
| Connection refused | Fallback; the breaker counts the failure | `llm_unreachable_falls_back` |
| Non-JSON / garbage | Repair once, then fallback | `llm_garbage_repairs_then_falls_back` |
| Valid JSON with unknown ids | Invalid ids dropped and reported; repair once | `llm_unknown_ids_rejected` |
| Reorder violates a hard prerequisite | `Counter` outcome, not an error | `argue_hard_prereq_counters` |
| Reorder drops or duplicates steps | Repair once, then fallback | `argue_lost_step_rejected` |
| Breaker open | Immediate fallback, no network call | `breaker_open_skips_llm` |
| LLM back after degraded mode | Diff offered with Apply/Keep; user edits kept | `recovery_offers_diff_and_keeps_user_edits` |

---

## 8. Stack and Rust conventions

- **Stack:** axum 0.8, askama (compile-time templates), htmx (server-rendered UI, no JS framework), serde, tokio, reqwest, JSON file storage.
- **Gotchas** (copy these into `AGENTS.md`):
  - axum 0.8 path parameters are written `/{id}`. The old `/:id` syntax panics at startup.
  - Recent askama versions have no `askama_axum`. Implement `IntoResponse` for templates by hand (render to `Html`), or use `askama_web`. Pin versions in `Cargo.toml`.
  - An `async fn` in a trait doesn't work with `dyn`. Either use generics for the decorator stack, or `async-trait` for `Arc<dyn Llm>`. Pick one and log the choice.
- **What reads as idiomatic Rust:**
  - `thiserror` for domain errors; `anyhow` only in `main` and the binary.
  - Newtypes for ids, enums for states, no stringly-typed status.
  - A pure core (`gap`, `plan`, `diff`, the validators) with no IO; IO only at the edges.
  - No `unwrap()` or `expect()` outside tests and startup validation.
  - An injected `Clock` trait for "missed a day" (a fake clock in tests).
  - Unit tests for the core, and integration tests with the mock LLM for every row in §7.6.
  - Stretch goal: `proptest` for the planner's invariants (hard prerequisites respected, done steps never lost on re-plan, blocks ≤ N, total = sum of steps).
- **Quality gates:** `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`.

---

## 9. Repo, git, worklog and redaction — hard rules (not negotiable)

### 9.1 Git
- **Merge commits only.** The repo settings allow only "Create a merge commit"; squash and rebase merges are disabled. Branch protection on `main` blocks force-pushes.
- Never `git commit --amend`, `git rebase`, `git push --force` or `--force-with-lease`, on any branch, including agent branches. Fix mistakes with new commits.
- History can't be rewritten, so **anything committed is permanent**. Prevention is the only defence (§9.3).

### 9.2 Worklog (`.worklog`)
- Follow the starter kit's template. Fewer than 200 lines in total. One ID per decision (`D1`, `D2`, …), sequential.
- Logged **as you go**: an entry lands in the same PR as the change it describes. Commits that implement a decision carry a trailer in the last paragraph of the message, after a blank line:
  ```
  feat: deterministic planner

  Decision: D4
  ```
- **Append-only.** Never edit or delete an entry. A changed decision gets a new entry: "D11 — supersedes D6 because …".
- Budget: about 12–14 entries of about 10–12 lines each. Combine related decisions where it's natural. Log the cuts and the corrections you make to the agent too: they show judgment.
- Batch 4 does a **review** (typos, line count), not a rewrite.

### 9.3 Redaction and secrets
- No absolute paths (`/Users/…`, `/home/…`), emails, account IDs, API keys, tokens or hostnames anywhere in the repo.
- The commit author email is the GitHub noreply address.
- Check what trailers and links the coding agent adds to commits and PR descriptions (session URLs, for example). Decide whether they count as account IDs **before** they land.
- `.env` is git-ignored; `.env.example` holds placeholders only.
- A pre-commit hook and CI enforce this (§10).
- In the video: a clean browser profile, a terminal prompt without the user or host name, and `.env` never on screen.

### 9.4 Agent configuration as a living artefact
- `AGENTS.md` holds the project's rules for coding agents: this section, the §8 gotchas and the quality gates.
- **When the developer corrects the agent, the rule goes into `AGENTS.md` in the same PR**, so the same correction is never needed twice. The hackathon gives feedback on how participants work with coding agents, and the history of `AGENTS.md` is the evidence.
- If the submission checklist requires session logs, export them after each batch, redact them, and commit them where the checklist says.

---

## 10. CI (GitHub Actions)

One workflow that runs on every push and PR:
1. `cargo fmt --check`
2. `cargo clippy --all-targets -- -D warnings`
3. `cargo test`
4. **Worklog lint:** `.worklog` has fewer than 200 lines; IDs are sequential and unique; every `Decision: Dn` trailer in `git log` refers to an existing entry.
5. **Redaction scan:** gitleaks, plus a grep for absolute home paths and email patterns (allow-listing the noreply address).

Shell scripts are fine for steps 4–5 ("extras may use any tech").

---

## 11. Batches and schedule

Each batch is one PR with a closed brief, merged with a merge commit and carrying its worklog entries and trailers.

| When | Batch | Scope | Done when |
|---|---|---|---|
| Fri (today), before 2a | **Setup** (developer) | Repo merge settings, branch protection, pre-commit hook, CI skeleton with redaction scan and worklog lint | CI is green on `main` |
| Fri | **2a — Domain core** | `skill_meta.json` + `goals.json` + validation; `gap`, `plan`, `blocks`, `PlanRevision`, `diff`; `Clock`; unit tests. No UI. | Core tests are green; startup validation works |
| Sat | **2b — UI, no LLM** | askama + htmx pages: manual profile with availability, gap (add/remove), path, Today view, progress, missed day, "easy", goal change, diff component; demo seed | Capabilities 1–4 work end to end with no LLM |
| Sun | **3a — LLM infrastructure** | `Llm` trait, OpenAI-compatible client, Timeout/Retry/Breaker/Chaos, tolerant parsing, validators, agent loop, origin badges, degraded banner, dev chaos toggle; profile from text; transfer skips with reasons | §7.6 rows 1–5 and 8 are tested; works against xAI |
| Mon | **3b — Argue + recovery** | Argue the order (Accept / Warn / Counter, with fallback controls); recovery with diff and Apply/Keep | Every §7.6 row is tested. **Features freeze Monday night**; rehearse the video |
| Tue | **4 — Polish and submit** | README (how to run, env vars, Ollama/xAI, tests, forcing degraded mode, failure matrix), worklog review, final recording | Submitted Tuesday night (local time) |

If a day slips, cut from the stretch list (§12), never from §9.

---

## 12. Scope

**Cut** (log it as a decision): the adaptive interview.

**Out of scope:** PDF/CV upload, LinkedIn by URL, auth, multiple users, deploy, learning across users, a self-rewriting algorithm, LLM-inferred prerequisites, background jobs.

**Stretch** (only if ahead of schedule): a one-line objective per step plus a link to the official docs, in `skill_meta.json`; `proptest` invariants; a block-length setting in the UI.

---

## 13. Video (up to 3 minutes, screen recording)

Pre-seeded demo profile (`SKILLPATH_SEED=demo`), xAI with a fast model, about 400 words of voice-over. For the live failure segment, use chaos mode `error` (instant), not `timeout`; timeouts are covered by the tests. Label each extension on screen ("Extension: …") so the judges can count them for tie-breaks.

| Time | On screen | Covers |
|---|---|---|
| 0:00–0:15 | The problem and the headline number ("14 h → 9 h 20 because you know TypeScript") | — |
| 0:15–0:40 | Paste free text → proposed profile → edit one level → save | Capability 1, agent |
| 0:40–1:00 | Gap: remove a skill and the gap recalculates | Capability 2 |
| 1:00–1:25 | Path with Skip/Review/Learn, reasons, 20-minute blocks, ETA | Capability 3, agent |
| 1:25–1:50 | "I want async before ownership" → counter-offer → reorder with diff | Agent |
| 1:50–2:15 | Today view: Done; "Easy" pulls similar steps forward; "Missed a day" → diff | Capability 4, extensions |
| 2:15–2:50 | Chaos toggle → banner, and everything still works with Rules badges; the LLM comes back → "Apply" with diff | Failure handling |
| 2:50–3:00 | `cargo test` green, including the failure tests; close | Code quality |

**Extensions to label:** Today view, missed-day options with a target date, "Easy" pull-forward, recovery diff with Apply/Keep, origin badges, live chaos toggle.

---

## 14. Proposed decisions to log

Assign the next free `Dn` when each decision lands, in the PR that implements it. Combine entries where it's natural, to stay under the line budget.

- Deterministic core, LLM as advisor (§4).
- Cut the adaptive interview (§12).
- Curated `skill_meta.json` with hard/soft prerequisites and transfers; the LLM never infers prerequisites (§6).
- Four named levels (§6.2).
- Plan revisions + a single semantic diff (§6.5).
- Decorator stack with a circuit breaker and chaos injection (§7.2).
- Tolerant parsing, strict semantic validation, one repair attempt (§7.3–7.4).
- Recovery on the next user action with Apply/Keep; user edits never overwritten (§7.5).
- Generics vs `async-trait` (§8): the implementing agent decides and logs it.
- Merge commits only; append-only worklog (§9).

---

## 15. Open questions — your opinion is wanted

Push back on any of these if you see a better option (§0.2):

1. Hand-rolled decorators vs `tower` layers (`tower::timeout`, `tower::retry`) for the LLM stack. Tower is more idiomatic in the axum ecosystem, but its retry-policy API costs time.
2. Generics for the decorator stack vs `Arc<dyn Llm>` with `async-trait`.
3. `skill_meta.json` loaded at runtime vs embedded with `include_str!` at compile time (validated in a test either way).
4. Four levels: are they enough, or does the starter kit spec imply more?
5. The 35 % review factor and the breaker thresholds (2 failed calls / 60 s).
6. Apply/Keep vs auto-apply + undo for recovery.
7. Today view as the home page, or as a tab.
8. Keep Ollama at all, or develop only against xAI (one model means one set of prompt behaviours)?
9. Any requirement in the starter kit spec that this design misses?
