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
- After `ad40dc5`: 141 caught, 12 missed, 3 timeouts.

Most of the 44 were in the prompt. No test read the text the model gets, so the claim in the README that a step without a curated transfer is not sent was not checked. `ad40dc5` adds tests for the prompt, for the repair message when a cited skill is neither a source nor known, and for the retry backoff.

The 12 that are left, and why each stays:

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

Each run builds the profile, makes the rules plan, asks the coach, and applies any proposal. A recording provider under the real stack counts first replies and repairs. After Apply the test reads the saved plans from disk and checks them without the app's own checks: the same steps in the same order, no step more than one level cheaper, and as many changes as the panel proposed.

The profiles:

- **demo:** the demo profile, a TypeScript developer with 4 to 8 years in each skill.
- **junior:** the same skills at one year each.
- **typescript-only:** TypeScript, 8 years.
- **no-transfer:** Python and SQL. No step has a curated transfer from them, so the right answer is an empty list.

Reports, one per local model: [qwen2.5:7b](coach-qwen2.5-7b.md) (the demo model), [llama3.2](coach-llama3.2-latest.md) (3B), and [mistral](coach-mistral-latest.md) (7B).

What they show:

- **No applied proposal broke the plan.** That held for all 35 proposals across the three models. Every fallback ended on the rules path with a notice that names the failure.
- **The repair does most of the work for qwen2.5:7b.** Its first reply failed the checks in 15 of 20 actions: every run of demo, junior, and no-transfer. After the one repair all 15 were usable, and none fell back. The eval does not record why a first reply failed; `tests/coach_replies.rs` keeps the demo case, two steps moved from learn straight to skip.
- **The demo model is the right one of the three.** qwen2.5:7b proposes 4 cheaper steps on the demo profile, the same 4 every run, with no fallbacks. llama3.2 and mistral propose one step. On typescript-only both name skills that are not in the catalog, so the action falls back, and mistral does the same on no-transfer.
- **The models ignore years.** The junior profile gets the same cuts as the demo profile on all three models, even though the prompt asks the model to weigh years. The curated transfers and the one-level rule decide what may change; the model's sense of years does not.
