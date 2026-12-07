# Brief — Step C: rules-only UI for capabilities 1–4 (skillpath-rs)

Read first: AGENTS.md, docs/CHALLENGE.md, docs/design/DESIGN_v2.md §5.1–5.4 and §6,
docs/design/DESIGN_v2.1.md (v2.1 wins; Today view is home when a plan exists, otherwise
`/` is onboarding), and plan-core.md "v2 changes" items 7–8 (pasted below the brief).
Follow AGENTS.md git, attribution and redaction rules.

Branch: feat/c-ui from current main (81eb5ad, Step A merged). Push the branch only.
Do not open a PR, do not edit any PR. You may start before B merges; see the decision
note for the merge order. Session batch name is `2c` (export later; do not invent
session files).
Decision id: D8 for the UI (see the note below). One worklog entry, ~13 lines,
covering: askama + htmx pages for capabilities 1–4, JSON state under `var/`,
`SKILLPATH_SEED=demo`, rules-only banner when no key. Hash-fill commit after
(D8 `Commits:` and the new D6 hashes).
You may add askama, pinned in Cargo.toml. Prefer a hand-written `IntoResponse`
(render to `Html`) as AGENTS.md says; add `askama_web` or `tower-http` only if
needed, and explain why under ## Pushback — do not stop the work. Vendor a pinned
`htmx.js` and serve it from the app (an axum route plus `include_bytes!` is enough).
Update the AGENTS.md dependency list and the stale "foundation batch" / `skill_graph`
lines.
Do not touch `src/llm/` or anything on `feat/b-llm-stack`. C must not depend on B's
code. Read `src/config.rs` for values (`is_configured`, `block_minutes`). New env
vars (at least `SKILLPATH_SEED`) go in `config::from_lookup` (every var on every
call), the README, and `.env.example`; the existing README table test must keep
passing. "What the LLM is for" stays for Step D.

Decision id note: plan-core reserved D8 for Step D and D9 for freeze, and forgot C.
Use D8 here so ids stay sequential (D6 is on main, D7 is B's). Step D will be D9
and freeze D10. Domain follow-ups below are review fixes of A: they carry
`Decision: D6`, cite the review item in the body, and a hash-fill updates D6's
`Commits:` list. Do not add a new Anything else item. Worklog is 142/200 lines.
Do not merge this branch before B (D7) is on main: `check-worklog` forbids a D8
entry while D7 is missing. Starting and pushing the branch now is fine.

## Scope
1. First commits: the domain follow-ups below, before any templates.
2. Server-rendered UI (askama + htmx, no JS framework) for capabilities 1–4, rules
   only, no LLM. Extract a `Router` (or a `ui` module) that tests can drive without
   binding a port.
3. Manual profile + availability: searchable skill picker and level select,
   minutes/day, days/week (Monday-first, 5 = Monday–Friday), optional target date,
   goal preset picker (`rust-backend` first). No file uploads, no free-text profile
   (that is D), no custom goal builder.
4. Gap analysis: adding or removing a profile skill recalculates the gap as an
   htmx partial (no full page reload).
5. Learning path: steps with Skip/Review/Learn, reasons, durations, blocks of
   `SKILLPATH_BLOCK_MINUTES`, total and ETA. On the seeded path, show the demo
   numbers from A: 660 minutes for the TypeScript-developer profile vs 810 for the
   same goal with an empty profile.
6. Today view is `/` when a plan exists (next block only: Start / Done / "Can't
   today"). No "Easy, already knew it" button (Step E). Progress overview of what
   is done and what is next. Done on Today calls `complete_block` (not only
   `complete_step`). "Can't today" calls `replan_missed_day` (pushes the ETA only)
   and shows the semantic diff. A goal change calls `replan_goal` and shows the
   same diff component. Every re-plan is a new `PlanRevision`; done steps are
   never lost or un-completed; nothing changes without a user action.
7. Persistence: profile and revision log as JSON under `var/` (already gitignored),
   atomic write (temp file + rename), state behind a lock. No file paths in errors
   or logs. `SKILLPATH_SEED=demo` loads a pre-built profile matching the Step A
   demo test: skills 26 (TypeScript), 33 (Node.js), 49 (Express.js), 256 (JSON),
   452 (Jest) at Working, 60 minutes/day, 5 days/week, goal `rust-backend`.
8. When `LLM_API_KEY` is unset, the UI shows "LLM not configured, running on rules"
   and all four capabilities still work. Do not wire the LLM client, the chaos
   toggle, argue, or recovery.
9. Integration tests in `tests/` for the public HTTP API of these pages: onboarding
   vs Today, gap partial updates, demo seed totals 660 vs 810, `complete_block`
   reduces remaining minutes, missed day and goal change render a diff.
10. After C the developer does a timed click-through of the script, no recording.
    In the report, include exact `cargo run` steps for the seeded demo (no key).

## Domain follow-ups
Do these first, each with a regression test where one is named. Keep the demo
totals at 660 and 810 (grouping is hierarchy only; do not add prerequisites).

1. Diff `places` counted among steps both plans share only (`src/domain/diff.rs`
   ~97). `[1,2] -> [9,2,1]` currently gives `Moved { 2, places: 0 }`;
   `[1,2,3,4] -> [0,4,1,2,3]` reports -2 though step 4 jumped 3. Add the first
   case as a test; the expected -2 in `diff_reports_added_removed_and_moved_steps`
   becomes -1.
2. Test that `Clock` is `Send + Sync`: `fn shared<T: Send + Sync + ?Sized>() {}`
   and `shared::<dyn Clock>()`.
3. Local-date conversion: move it into a function that takes the tz offset and
   test at 00:00 UTC with -3h, so the test catches a UTC revert regardless of the
   runner's TZ. Fix the `at_offset` doc, which says "seconds" but takes a
   `TimeDelta` (`revision.rs` ~63).
4. Diff JSON round-trip with a non-empty diff (`revision.rs` ~576 currently
   compares a revision with itself).
5. A parent-cycle error should name a skill in the loop (`catalog.rs` ~158,
   return `current` not `start`). For 1→5→6→5 it should report 5 or 6, not 1.
6. Doc comments still say "fluent" at `gap.rs:8` and `plan.rs:120`. Met goal
   skills at the required level are zero-minute Skips, not only Fluent ones.
7. Progress per block: `done_blocks: u16` on `Step`, `complete_block`, and
   `remaining_minutes` counts unfinished blocks (`plan.rs` ~45). Today view
   depends on this.
8. Fields needed by the UI and by later steps: goal id on `PlanRevision`,
   `origin: Origin` on `Step` (the existing enum: `Llm` / `Rules` / `User`; in C,
   planned steps are `Origin::Rules`), and `target_date: Option<NaiveDate>` on
   `Availability`. The target date is collected and shown but does not change
   missed-day behaviour.
9. The Rust track is flat (`skills.json` ~508–553, all parent 2000). Append 2–3
   grouping skills (language core, async, web and tooling) in the same id range
   (e.g. 2011–2013), re-parent the ten existing skills, keep the original 100
   starter entries unchanged, and list the new rows in the README. Do this rather
   than a narrower "Easy" rule: Easy (Step E) treats same-`parent_id` skills as
   siblings, and a flat tree would downgrade the whole track; grouping also makes
   the path easier to scan. Do not change curated minutes or hard/soft
   prerequisites, so 660 vs 810 stay put.
10. A day shorter than a block: block size = `min(block length, daily minutes)`,
    or reject it in `validate_availability`. Pick `min(...)` so a 15-minute day
    still plans under a 20-minute default block. No block may be longer than the
    day's minutes or than `SKILLPATH_BLOCK_MINUTES`.
11. Delete `src/skill_graph.rs` (duplicate loader; its error names `skills.json`).
    Move the two skills.json tests (`original_hundred_entries_are_byte_for_byte_unchanged`
    and `added_skills_are_listed_in_the_readme`) into `catalog.rs`. Update
    AGENTS.md around lines 9 and 98–99 (status and the skill_graph architecture
    note). `main` must use only `Catalog`.
12. Nits, only if cheap: `#[source] serde_json::Error` in `src/domain/error.rs`;
    private `SkillId` field plus `Catalog::skill_id(u32) -> Option<SkillId>`; a
    `Reason` enum rendered at the edge; remove the silent skip at `plan.rs` ~146
    and the `SkillId(0)` fallback at `plan.rs` ~390.

## Out of scope
"Easy" pull-forward, the three missed-day options, argue, recovery, chaos toggle,
profile from free text, LLM wiring, undo UI, custom goals, session-log files, and
any edit to `.claude/`.

## Done when
`cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`,
`cargo test --locked`, `scripts/check-redaction.sh` and `scripts/check-worklog.sh`
all pass. `cargo run` with `SKILLPATH_SEED=demo` and no `LLM_API_KEY` serves the
four capabilities for the TypeScript-developer preset and shows 660 vs 810.
Worklog stays under 200 lines. Report the commits, how to run the local demo,
and any pushback.

Model params for the cloud agent: grok-4.7, context 500k, reasoning xhigh, fast off.
