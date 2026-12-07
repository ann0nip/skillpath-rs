# Checks on the agents' work

Two checks beyond the test suite, run by Claude Code on 2026-12-07 (batch 2n). Neither runs in CI.

## Mutation testing

`cargo-mutants` makes one small change at a time, such as `<` to `<=` or a function that returns `""`, and runs the suite. A change that no test notices is a gap. Agents wrote most of the tests here, so this checks the tests rather than the code.

```bash
cargo install cargo-mutants --version 26.0.0 --locked   # 27.x needs rustc 1.88; this repo builds with 1.85
cargo mutants -f src/domain/adjust.rs -f src/llm/parse.rs -f src/llm/advise.rs \
  -f src/web/agent.rs -f src/llm/decorate.rs
```

The five files are the coach's checks and the failure stack. They give 206 mutants, and 50 of them do not compile.

- Before, on `main` at `de019a1`: 108 caught, 44 missed, 4 timeouts.
- After `1c9dc8c`: 141 caught, 12 missed, 3 timeouts.
- After D10 and its tests, the same files give 214 mutants: 149 caught, 12 missed, 3 timeouts. The 4 mutants of the new `Profile::years` are caught too.
- After the PR #24 review fixes: 219 mutants, 154 caught, 12 missed, 3 timeouts. The one new survivor, in the check that tells a too-new source from an unknown one, got a test.

Most of the 44 were in the prompt. No test read the text the model gets, so the claim in the README that a step without a curated transfer is not sent was not checked. `1c9dc8c` adds tests for the prompt, for the repair message when a cited skill is neither a source nor known, and for the retry backoff.

The 12 that are left, the same in every run since `1c9dc8c`, and why each stays:

- `apply_adjustments`, the partial-transfer flag (2). It changes only the minutes of a learn step, and the coach only sets review or skip.
- `interpret`, the guard for an empty problem list (1). `repair_user` already writes "the reply failed validation" for an empty list.
- `review`, `origin != Llm || degraded` (1). The two always change together.
- `apply_proposal`, the stale checks (2). An empty proposal, or one for another revision, is never stored. A proposal left after Apply names an older revision, and the page and Apply both ignore it.
- `Flight::disarm` (1). Once a call is recorded, the breaker is never half-open, so the drop guard has nothing to undo.
- `is_open` and `before_call`, `<` against `<=` (2). They differ only at the instant the cooldown ends.
- `Retry`, `attempt += 1` against `attempt *= 1` (1). With the default of one retry the delay is the same. With more retries the delay would stop growing; no test covers that.
- `AdviceFailure::kind` (2). A log label only.

## Coach eval

`tests/coach_eval.rs` asks a real model about four profiles, five times each, through the same pages a learner uses. It is ignored by default and reads its settings from the process environment, not `.env`.

```bash
LLM_BASE_URL=http://localhost:11434/v1 LLM_MODEL=qwen2.5:7b LLM_API_KEY=local \
  COACH_EVAL_RUNS=5 COACH_EVAL_OUT=docs/eval/coach-qwen2.5-7b.md \
  cargo test --test coach_eval -- --ignored --nocapture
```

Each run builds the profile, makes the rules plan, asks the coach, and applies any proposal. A recording provider under the real stack counts first replies and repairs. After Apply the test reads the saved plans from disk and checks them without the app's own checks: the same steps in the same order, no step more than one level cheaper, and as many changes as the panel proposed. It also checks the skill each change cites, read from the accepted reply: it must be a curated source of that step in the catalog, and a skill the learner lists with at least `MIN_SOURCE_YEARS` years.

The profiles:

- **demo:** the demo profile, a TypeScript developer with 4 to 8 years in each skill.
- **junior:** the same skills at one year each.
- **typescript-only:** TypeScript, 8 years.
- **no-transfer:** Python and SQL. No step has a curated transfer from them.

Reports, one per local model, from after the PR #24 review fixes: [qwen2.5:7b](coach-qwen2.5-7b.md) (the demo model), [llama3.2](coach-llama3.2-latest.md) (3B), and [mistral](coach-mistral-latest.md) (7B). The reports from before D10 are in commit `dc49b3f`, and those from after D10 but before the fixes are in `eba3da3`.

What they show:

- **No applied proposal failed the independent check.** That held for 35 of 35 proposals before D10, 20 of 20 after it, and 20 of 20 after the review fixes, when the check also reads the cited skill. Every fallback ended on the rules path with a notice that names the failure.
- **The models ignored years, so D10 made it a rule.** Before D10 the junior profile got the same cuts as the demo profile on all three models, even though the prompt asks the model to weigh years. Since D10 a cited skill with years set needs at least 2.
- **When no step can change, the model is not asked.** The PR #24 review found that the coach still called the model with an empty list of steps. Across the three models, the junior and no-transfer runs made 55 provider calls, and 15 of the 30 runs fell back with a failure notice. Now those 30 runs make no call and all answer that nothing can change.
- **Stating the years rule in the system prompt hurt.** A review nit asked for it. With that line, qwen2.5:7b's demo proposal dropped from 4 steps to 1 in 5 of 5 runs, and mistral's demo replies became unusable in 5 of 5. Without it, both went back to their earlier results. The rule stays in Rust: the prompt offers only sources that meet it, and the checks refuse the rest. The runs with the line are described in `4f6725d`; their reports were not kept.
- **The repair does most of the work for qwen2.5:7b.** Its first reply failed the checks in 15 of 20 actions before D10, in 10 of 20 after it, and now in 5 of the 10 actions that reach the model: every demo run. After the one repair each of them gave the same 4 cuts, and none fell back. The eval does not record why a first reply failed; `tests/coach_replies.rs` keeps the demo case, two steps moved from learn straight to skip.
- **The demo model is the right one of the three.** qwen2.5:7b proposes the same 4 cheaper steps on the demo profile every run, with no fallbacks. llama3.2 and mistral propose one step there, and fall back on the typescript-only profile because they name skills that are not in the catalog.
