# Brief — Step D: the path coach, an LLM agent wired into the pages (skillpath-rs)

Read first: AGENTS.md, README.md, .worklog/README.md (D1–D7), src/llm/ (advise.rs, stack.rs,
decorate.rs, error.rs, mock.rs), src/web/ (banner.rs, view.rs, actions.rs, handlers.rs, store.rs),
src/domain/ (plan.rs, revision.rs, types.rs), tests/ui.rs, tests/llm_failures.rs, tests/common/mod.rs.
Follow AGENTS.md git, attribution and redaction rules. Everything you write is English.

Branch: `feat/d-agent` from main `e66893f` (Step B LLM stack + Step C2 UI merged). Push the branch
only. No PR, no merge, never push to main. Session batch name is `2d` (do not create session files).
Never amend, rebase, squash or force-push. Never touch `.claude/`. Never create `CLAUDE.md`.

## Why this exists
Capability 5: an LLM does real work on the user's data, and the app survives every LLM failure.
Judges see only the video and the code. They weigh: it works on screen, idiomatic Rust, and the
quality of the agent feature including when the LLM fails. So: one small feature, shown clearly,
with a visible and specific message for each failure and the rules result always on screen.

## The feature (scope, minimal)
**Path coach, on `/path`.** The rules path is rendered first and is always complete. A button
"Review my path with the agent" sends the profile (skills, levels, years) and the rules plan to the
LLM. The LLM may only propose to make a step **cheaper by one level** where the user's experience
justifies it, each with a reason that cites a skill the user already knows:
`Learn -> Review` or `Review -> Skip`. Nothing else (no new steps, no reordering, no `Learn -> Skip`).
The page shows the proposal with "With the agent: N min (saves X more)" and an **Apply** button.
Nothing changes without Apply (same rule as C2). Apply records one new `PlanRevision` and the
existing diff component shows it. Rules stay the source of truth: the LLM proposes, Rust validates.

Reuse what is there; do not build a parallel stack:
- `llm::run_task(llm, &validator, Task::new(system, user, fallback))` with one `ProposalValidator`
  (the propose -> parse -> validate -> one repair -> rules fallback loop already exists).
- `Reason::Advisor { text }`, `Origin::Llm`, `render_reason`, the totals component (`TotalLine`,
  built so D can add "With the agent"), `revision_diff`, `record`.
- `LlmStack` (`from_config`, `with_provider`, `llm()`, `set_chaos`, `notice`, `breaker_open`).

### Wire types and validation (Rust types, not strings)
- `src/web/agent.rs` (new): `AgentReply { adjustments: Vec<WireAdjustment> }` with
  `#[serde(deny_unknown_fields)]`, **no** `#[serde(default)]` on `adjustments`, so a reply in the wrong
  shape is a parse/validation failure, never an empty success. `WireAdjustment { skill_id: u32,
  action: Action, because_skill_id: u32, reason: String }`. The prompt builder
  (`system` + `user` text, short: small local models are the demo target) and the
  `ProposalValidator<AgentReply>` adapter live here.
- `src/domain/adjust.rs` (new, pure, no IO, unit tested; `Decision: D6`): `Adjustment { skill_id:
  SkillId, action: Action, because: SkillId, reason: String }`, `check_adjustments(plan, profile,
  catalog, &[Adjustment]) -> Result<(), Vec<AdjustmentProblem>>` and `apply_adjustments(latest:
  &PlanRevision, profile, &[Adjustment], catalog, block_minutes, clock) -> Result<PlanRevision,
  PlanError>`. `AdjustmentProblem` is a thiserror enum whose `Display` is what the repair prompt
  shows the model (e.g. "skill 999999 is not in the catalog"). Rules, each with a failing-first test:
  skill id exists in the catalog (use `Catalog::skill_id`, never trust a raw u32) and is a step of the
  latest plan; step is not done, not started (`done_blocks == 0`), not `kept_from_previous_goal`;
  new action is exactly one level cheaper than the current one; `because` is in the profile at
  `Level::is_known` (Working or better) and differs from the target; reason is non-empty and at most
  200 chars; no skill listed twice; at most 8 adjustments. An empty list is valid ("nothing to change").
- `apply_adjustments` recomputes minutes with `duration_minutes`, blocks with `blocks` (respect the
  capped block size), sets `Reason::Advisor { text: reason }` and `Origin::Llm`, keeps every other
  step field, finalizes through `plan::finalize`, and returns a revision with source
  `RevisionSource::Agent` (add that variant; old saved files still load because they never contain it).
  `diff_html` in view.rs must show the diff for `Replan` and `Agent`.
- The proposal is held server-side, not round-tripped through the browser: `AppState` gets
  `llm: LlmStack` and one `Mutex<Option<Proposal>>` slot (`Proposal { revision_id, adjustments }`;
  never held across `.await`; poisoned lock is an `AppError`). `POST /path/agent/apply` takes only a
  `revision_id`; if it is not the latest revision, or the slot is empty, re-render with the stale
  notice. Apply re-runs `check_adjustments` against the current plan before recording. Re-planning
  (Update my path, goal change) runs on rules and drops agent changes: say so in the README.
  Add `AppState::new(...)` if it keeps `main.rs` and the tests tidy.

### Routes and pages
- `POST /path/agent` (form: `revision_id`): runs the coach and returns the **panel fragment**
  (`#agent-panel`) for htmx; a plain POST (no `hx-request`) re-renders the whole path page. Stale id:
  stale notice, no LLM call. HTTP status 200 for every handled outcome (success or fallback), 422
  only for a bad form.
- `POST /path/agent/apply` as above, then redirect to `/path` (diff shown).
- `POST /dev/chaos` (form: `mode` = ok|timeout|error|garbage|bad_ids|slow|unauthorized): calls
  `LlmStack::set_chaos` (which also closes the breaker and clears a rejected key), redirects back.
  Unknown mode is a 422. A "Demo controls" footer in `templates/layout.html` shows the current mode
  and one button per mode; render it only when `config.llm.is_configured()`. Chrome grows an
  `Option<DemoControls>`; keep the one `Chrome` struct from C2.
- Path template: panel with button (`hx-post`, `hx-target="#agent-panel"`, `hx-indicator`,
  `hx-disabled-elt="this"`), a "Asking the agent… (up to N s)" indicator, and the rules path below it,
  untouched while the call runs. Origin badge on agent-changed steps (`origin_label` exists) with the
  step's reason. Totals: pass a `With the agent` `TotalLine` in the preview only.
- Banner: `Status` gets `KeyRejected` and `Degraded` next to `LlmNotConfigured`, built from the stack
  (`Status::from_stack(&LlmStack)` using `LlmStack::notice()` and the `llm::NOTICE_*` constants), so
  the banner on every page reflects a rejected key or an open breaker. Text lives only in
  `src/llm/advise.rs`; templates and `banner.rs` never repeat it.

## Failure handling (the part judges weigh)
Every failure shows a **specific** notice in the panel plus the unchanged rules path; none is a 500.
Today `Advice` carries only a coarse `notice`. Add a typed `failure: Option<AdviceFailure>` to
`Advice` in `src/llm/advise.rs` (Decision: D7, cite "Step D" in the body) with variants
`NotConfigured, KeyRejected, Timeout, Unreachable, Unavailable, BreakerOpen, BadReply`, set by
`run_task`, and one distinct `NOTICE_*` constant per user-visible case. Keep the three existing
constants and their text (tests use them). Required distinct messages:

| Case | Message says |
|---|---|
| no key | `NOTICE_NOT_CONFIGURED` (existing); button still works and explains |
| key rejected (401/403/400 key) | `NOTICE_KEY_REJECTED` (existing); later clicks make no provider call |
| one call timed out | the model took too long |
| provider unreachable / 5xx / 429 | provider unavailable, try again |
| breaker open | agent paused after repeated failures, retry in a moment |
| action cap hit | the agent took too long (see below) |
| invalid JSON, wrong shape, hallucinated ids, rule violations (after one repair) | the reply was not usable |

**Overall time limit per action.** The chain can take 16–32 s (timeout x retries, plus the repair
call). Wrap the whole `run_task` in `tokio::time::timeout(config.llm.action_timeout, ...)`; on
expiry return the rules result with the "took too long" notice. New env var `LLM_ACTION_TIMEOUT_MS`
(default 25000, positive whole number) in `LlmConfig` and `config::from_lookup` (read with every var,
before any is rejected), README table, `.env.example`, and the README-lists-every-var test. Dropping
the future cancels the in-flight call; the breaker's in-flight guard from B already handles that
(add one test that a cancelled call leaves the breaker usable). The rules path is on screen the
whole time, so the user is never blocked. Log error kinds only, never a response body, key or URL.

**Chaos payloads.** `CHAOS_BAD_IDS` is `{"ids":[999999]}`, which no longer matches any real task's
shape. Change it to a reply in the Step D shape with one unknown skill id
(`{"adjustments":[{"skill_id":999999,...}]}`) so the toggle exercises the hallucinated-id path, not a
schema miss (D7 trailer, update its tests). `garbage` covers invalid JSON, `slow` the action cap
(set `LLM_TIMEOUT_MS` above `LLM_ACTION_TIMEOUT_MS` to see it), `timeout`/`error` the call failures,
`unauthorized` the rejected key.

## Prompt guidance
Short system prompt: role, the exact JSON shape, the one-level-down rule, "cite a skill from the
profile the learner already knows", "reply with one JSON object only; `{"adjustments":[]}` if
nothing is justified". User text lists only **adjustable** steps (skill id, name, current action,
minutes, curated transfer note when the step has one) and the profile skills (id, name, level, years
when present). Clip lists; no free-form user text goes in (profile is picked from the catalog, so
there is no injection surface beyond skill names). Temperature comes from config.
Give the seeded demo profile years of experience (TypeScript 8, Node.js 6, Express.js 5, JSON 8,
Jest 4) in `demo_profile` so the model has something to weigh; the planner ignores years. If a test
asserts the exact profile, update it and say so under Pushback.

## Tests (no network in CI)
New `tests/agent.rs` through the web layer (`tower::oneshot`, `FixedClock` Monday 2026-12-07, fresh
temp dir, `LlmStack::with_provider` + `ScriptedLlm`, `tests/common` helpers). Cover, each asserting
HTTP status, the specific notice text, the number of provider calls, and that the revision log did
not change on any failure:
success then Apply (new revision, source Agent, totals, origin badge, diff, minutes lower); empty
adjustments; no key (zero calls); key rejected (banner on the next page, second click makes zero
calls, `set_chaos` clears it); timeout; 5xx and 429; breaker open; action cap with chaos `slow`
and a small `LLM_ACTION_TIMEOUT_MS`; invalid JSON; wrong shape; hallucinated id recovered by the
repair; hallucinated id twice; each domain rule rejected (Learn->Skip, started step, unknown
`because`, `because` not known, duplicate); stale revision id on both routes; Apply twice; chaos
route (mode changes, breaker resets, unknown mode 422); rules path HTML identical before and after a
failed call; no response body contains the API key. Domain unit tests for `check_adjustments` and
`apply_adjustments` (each rule fails without its check). Optional: one test through the real
`OpenAiCompat` against the fake axum provider in `tests/llm_http.rs` if its helper is reusable.
Existing 144 tests keep passing; `AppState` literals in tests/ui.rs and main.rs change.

## Docs, worklog, config
- **Worklog: one new entry, D8** (area: agent feature), written in the first commit that carries
  `Decision: D8` (or before). Content: what the agent does (propose cheaper steps, rules validate,
  user applies), why (grounded, bounded, easy to show, safe to fail), options considered (free-form
  chat; LLM builds the whole plan; auto-apply; reorder/argue), fallback design (rules first, one
  repair, typed failure, action cap, banner from the stack, chaos toggle), demo provider: chosen
  after this step with the real prompt, local `qwen2.5:7b` via Ollama or an OpenRouter model, same
  code and different env. Agent's role; `Looking back: Too early to assess.` Keep it ~14 lines. Also
  update the "LLM used in the agent feature" row of the About table. Never edit any existing
  decision's text (only `Commits:`). Worklog stays under 200 lines (157 now).
- **Trailers:** agent code, routes, templates, tests and docs: `Decision: D8`. Domain adjust code:
  `Decision: D6`. `src/llm` changes: `Decision: D7` (review-style body citing Step D). A commit that
  does two things gets two trailer lines. Trailer block ends with `Agent: Cursor cloud agent`. Final
  commit: hash fill only, no Decision trailer, updates `Commits:` for D6, D7, D8 so
  `git log --grep="Decision: Dn$"` matches each list.
- **README:** new section "What the LLM is for" (the one capability, what is sent, what is never
  sent, how it is validated) and a failure table with one row per case above naming its test; add
  `LLM_ACTION_TIMEOUT_MS`; rewrite the `LLM_CHAOS` row (the runtime toggle exists now); "Using a
  local model" block (`LLM_BASE_URL=http://localhost:11434/v1`, `LLM_MODEL=qwen2.5:7b`, any
  `LLM_API_KEY` value, `LLM_TIMEOUT_MS=20000`). `.env.example` gets the new var. Update the
  AGENTS.md status line (LLM now wired into `/path`) and the architecture notes (add `src/web/`).
- **Secrets:** keys only through env. No key, URL with credentials, path, email or id in any file,
  commit message or log.

## Out of scope (do not build)
Loading `.env` automatically (`dotenvy` is Step F: add no dependency, run
`set -a; . ./.env; set +a; cargo run`), profile from free text, argue or counter-offers, recovery
Apply/Keep, undo UI, reordering, new steps, "Easy" pull-forward, missed-day options, llm-eval,
streaming, auth, persistence of proposals, the interview. No new crate; if one seems necessary,
explain it under `## Pushback` first and do not add it. No change to `.claude/`, CI or toolchain.

## Done when
`cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked`,
`scripts/check-redaction.sh` and `scripts/check-worklog.sh` all pass. `SKILLPATH_SEED=demo cargo run`
starts with and without a key (no key: banner says not configured, the button explains, the rules
path works). The cloud agent has no Ollama and no real key: say so, and do not claim a real-model
call. Give the developer these manual steps for a local check: run Ollama with `qwen2.5:7b`, export
the four variables, `SKILLPATH_SEED=demo cargo run`, open `/path`, click the button, Apply, then
flip each chaos mode and click again.

Report: HEAD hash, a table of commits (hash, subject, Decision trailer), test count before and
after, the gates output summary, the worklog line count, what each failure row shows, and
`## Pushback` (including any test you had to change and why).

Model params for the cloud agent: grok-4.7, context 500k, reasoning xhigh, fast off.

## Hard rules (repeat of AGENTS.md)
- Author and committer: copy name and noreply email from `git log` on main. Trailer `Agent: Cursor cloud agent`.
- Never amend, rebase, squash or force-push. Never push to main. Never merge. Do not open or edit PRs.
- No absolute paths, emails, account IDs or secrets in files, commit messages or logs.
- Do not touch `.claude/`. Small commits; run fmt, clippy -D warnings and tests (--locked) before each push.
- If time runs short, cut in this order: the real-client web test, demo-controls styling, the
  empty-adjustments test. Never cut: the failure messages, the action cap, the stale checks, the
  README table, the D8 entry.
