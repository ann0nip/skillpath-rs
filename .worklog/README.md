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
| Interface (API, CLI, UI, other) | Web UI (axum + askama + htmx) |
| Coding agent(s) and model(s) | Cursor cloud agents (grok-4.7) for batch 1, the feature batches (PRs #10–#15) and setup PRs #4 and #6; Claude Code (Claude Opus 5.5) for setup PRs #5, #7 and #8, S0 (#9), PRs #16 onward, reviews and audits |
| LLM used in the agent feature | OpenAI-compatible client: local Ollama qwen2.5:7b for the demo and development; OpenRouter x-ai/grok-4.20 set up (D9) but not used for the video; mock in tests |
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
- **Commits:** `ed0f5d0`, `ad10fdd`, `f75361d`, `d8dd090`, `a469e08`
- **Looking back:** It held: all five capabilities shipped in Rust with typed errors and no unwrap outside tests, and the compiler, clippy -D warnings and the tests (217 by the end) gated every agent PR.

---

### D2. Axum + JSON file storage for foundation

- **When:** day 1
- **Area:** architecture
- **Context:** Foundation batch needs HTTP server and profile persistence. Future batches add domain logic. Keep dependencies minimal while enabling incremental growth.
- **Options considered:** axum (tokio-native, composable); actix-web (mature, fastest benchmarks); JSON files (zero setup); SQLite (structured queries, concurrent access).
- **Choice:** axum + JSON file storage.
- **Why:** axum integrates with tokio ecosystem (consistency), async-first matches Rust async patterns, middleware composition enables future auth/validation layers. JSON files defer database choice until domain model stabilizes (batch 2+). Trade-off: JSON file locks limit concurrency, but profile operations are low-volume in a learning hackathon service.
- **Agent's role:** Agent proposed this stack, human accepted. Agent implemented server skeleton and health endpoint.
- **Commits:** `ed0f5d0`, `ad10fdd`, `f75361d`, `d8dd090`, `a469e08`, `ab12fdd`, `bd84c85`, `e79d81d`
- **Looking back:** It held: axum stayed (0.7.5 became 0.8 in S0) and one JSON file under var/ still holds the profile and plan revisions, though the 2g audit found it written inside async handlers while a std RwLock guard is held; PR #18 moved the write to `spawn_blocking`, outside that lock (3e4ee23, f74c9d4).

---

### D3. Server-rendered UI supersedes the JSON API

- **When:** day 1
- **Area:** interface
- **Context:** D2 started a JSON health endpoint. The demo has to show all five capabilities on screen. An API-only service still needs another client.
- **Options considered:** JSON REST API only; a separate front-end; server-rendered askama templates with htmx in the same axum app.
- **Choice:** Server-rendered askama + htmx UI. This supersedes the interface part of D2. JSON files remain the storage format.
- **Why:** One Rust process renders the pages and the partial updates. No second codebase, and degraded mode can show badges in the same UI.
- **Agent's role:** The design reviews picked this interface. The agent records the decision; the pages are not part of this change.
- **Commits:** `4786f6c`, `2ffeb22`, `738286e`, `15dd207`, `32d4861`, `f6d8370`, `d9c53a3`, `b25b4ec`, `95ca158`, `91a506a`, `6c804ab`, `866479f`, `6630383`, `a0e0a73`, `e203415`, `8870521`, `b539e53`, `b93162f`, `c6e1c29`, `51beec2`, `849eca7`, `7be95be`, `652eaa5`
- **Looking back:** It held: the askama + htmx pages shipped in PR #13 and the path coach in #14, and the only JavaScript is the vendored htmx file plus a short htmx config.

---

### D4. Two-round design review, kept in docs/design

- **When:** day 1
- **Area:** design
- **Context:** The design was reviewed in two rounds by two agents, then closed. Versions run v1 → v2 → v2.1 and stay in `docs/design/`.
- **Options considered:** Implement v1 as first written; fold the review into code without keeping the documents; adopt v2 plus the v2.1 delta.
- **Choice:** Keep all three documents. v2 replaces v1, and the v2.1 delta wins wherever it conflicts with v2.
- **Why:** Key outcomes: a deterministic core with the LLM as advisor, and the adaptive interview cut to stretch. The review stays in history because commits are never rewritten.
- **Agent's role:** Two agents wrote the review. The developer closed the design. The implementing agent commits the files unchanged.
- **Commits:** `556acca`, `f7c02f7`, `4b20aea`, `4786f6c`, `2ffeb22`
- **Looking back:** It worked as the reference the briefs and reviews cited, but two parts changed in code: the string `SkillId` (D6) and the provider plan (D7 to D9).

---

### D5. Automated guards

- **When:** day 1
- **Area:** process
- **Context:** History cannot be rewritten, so a leaked path, email, token, or a work log that drifts from its commits has to fail before it is pushed.
- **Options considered:** A manual checklist before each push; CI jobs plus a pre-commit hook and a scripted session export.
- **Choice:** CI gates, a redaction scan, a work log lint, and scripted session export. The hook runs the fast checks locally.
- **Why:** A checklist is easy to skip. The scripts fail the commit and the PR when a guard breaks, and session files are redacted the same way every time.
- **Agent's role:** The developer asked for these guards. The agent wrote the scripts, the workflow, the hook, and the export.
- **Commits:** `5fba51f`, `b64190e`, `4d8c895`, `38f1b89`, `c81f31f`, `e0535e1`, `597ff38`, `4d7c877`, `a126cf9`, `7731f6a`, `55a989d`, `3794a51`, `7d585b1`, `b2e3692`, `93012db`, `48afe24`, `8ff7e25`, `39bcadd`, `89b6850`, `1cb02a1`, `b4ea8e5`, `27887b4`, `6420f62`, `08d8e0e`, `f15a260`, `66f2aef`, `4991661`, `bdda7d1`, `bab7630`, `e00a3be`, `983e726`
- **Looking back:** The rules missed leaks twice: the first backfill dry run found an account hash and an SSH signing key that no rule covered (27887b4, 6420f62), and the 2g audit found macOS temp paths, the Claude project folder name and a Claude session id that the scan had passed into committed logs (f2889b7, 1e3edc8, 649b3ee).

---

### D6. Deterministic domain core

- **When:** day 2
- **Area:** domain
- **Context:** The starter graph has no Rust skills, and its ids are numbers. The design sketched a string id and a curated sidecar the LLM does not invent.
- **Choice:** Add the Rust track in a free id range and keep the original 100 entries byte-for-byte. `SkillId` is a `u32` newtype. Curated prerequisites and Full/Partial transfers live in `skill_meta.json`; everything else gets defaults. Plans are append-only revisions with one semantic diff.
- **Why:** The demo is a TypeScript developer aiming at a Rust backend. Numeric ids match the file. The same inputs always yield the same gap, order, durations and diff, with or without the LLM.
- **Agent's role:** The agent wrote the skills, the catalog checks, and the pure functions. The developer reviews the curated graph.
- **Commits:** `3d48ae4`, `9b3354f`, `875e4fa`, `5a1e04f`, `9ab2f3f`, `4cd3c0b`, `89167eb`, `474eee4`, `afb4822`, `ead2920`, `8b35d81`, `4c281eb`, `ecbcc69`, `1828c2d`, `0ddec52`, `caf69c7`, `9f6bbcd`, `23cb835`, `8514437`, `411edb8`, `acde8b3`, `b454f28`, `ac20b44`, `af2335b`, `afcfd71`, `c778716`, `13d965a`, `63972e1`, `2cfc73a`, `b1ced21`, `3bd17ec`, `489d113`, `72ac89e`, `b4c76d2`, `a1bd017`, `0cc6379`
- **Looking back:** It held: the pages (#13) and the path coach (#14) both run on it, and the coach can only make a planned step cheaper, never add steps or replace the plan.

---

### D7. LLM stack, hand-rolled, xAI only

- **When:** day 2
- **Area:** LLM integration
- **Context:** The advisor has to fail soft. v2.1 fixed async-trait and hand-rolled decorators; Ollama was still in the plan, and a rejected key was not its own case.
- **Options considered:** tower middleware; generics with no trait object; async-trait plus Arc<dyn Llm>. Ollama beside xAI, or xAI only.
- **Choice:** #[async_trait] trait Llm: Send + Sync, decorators generic over the inner client. No key builds no client ("LLM not configured, running on rules"). HTTP 401/403 is not retried and calls stop until restart or the chaos reset ("LLM key rejected, running on rules"). The provider body is never logged. xAI only; Ollama is dropped. The client stays OpenAI-compatible.
- **Why:** The decorators stay small and testable with a mock, and async-trait is what lets AppState hold Arc<dyn Llm>. A missing or rejected key must not panic. One provider keeps the demo on the same path as the client.
- **Agent's role:** The brief fixed the decision. The agent wrote the stack and the mock tests. The developer makes the one real xAI call before merge.
- **Commits:** `9f64c0a`, `20abbba`, `367d811`, `a1cc0d4`, `692bc3f`, `30f4208`, `f2fc8fd`, `0bd3a3b`, `43acb47`, `856a3c3`, `5a213e3`, `0cb44f7`, `1419e39`, `1458de3`, `9199d3f`, `9ac8bc7`, `2cdd499`, `058b256`, `070a562`, `9c0b42e`, `c734ec0`, `c7371a5`, `45b9b5d`, `9aae83a`, `7cf4a8c`
- **Looking back:** Partly: the async-trait decorators and the no-key and rejected-key paths held, but a live call in the PR #12 review showed a wrong xAI key comes back as HTTP 400, not 401/403 (692bc3f), and the xAI-only choice gave way to local Ollama in D8 and OpenRouter in D9.
- **Design:** DESIGN_v2 no longer lists Ollama as a provider. The client stays OpenAI-compatible.

---

### D8. Path coach on curated transfers

- **When:** day 3
- **Area:** agent feature
- **Context:** The model has to change the learner's path in a way a judge can see, and the page has to stay up when the call fails.
- **Options considered:** Free-form chat; the LLM builds the whole plan; auto-apply; reorder or argue.
- **Choice:** The rules path renders first. The coach may only cheapen a step by one level, and only when a curated transfer comes from a skill the learner already knows. Rust checks the reply, allows one repair, then keeps the rules path. The learner presses Apply. The same OpenAI-compatible client can point at local Ollama, OpenRouter, or xAI. The demo model is local Ollama `qwen2.5:7b`, unless an OpenRouter key is used. This replaces D7's provider choice (xAI only; Ollama is dropped).
- **Why:** Grounded, bounded, easy to show, and safe to fail. A bad reply cannot add steps or replace the plan.
- **Agent's role:** The brief fixed the scope. The agent wired the coach into `/path`, the checks, and a notice for each failure. The developer runs the local model.
- **Commits:** `7540725`, `2cdd499`, `42b68f8`, `7ef53a0`, `cd24c3c`, `0cc6379`, `9cf02f1`, `91d90fa`, `3770722`, `738a34d`, `0d0f6ef`, `afcb344`, `15f5a0d`, `c734ec0`, `082580d`, `18d3d93`, `254e0ac`, `c33838c`, `c7371a5`, `9aae83a`, `7cf4a8c`
- **Looking back:** It shipped in PR #14 after a live run against local `qwen2.5:7b` in its review showed two Apply rounds could take a step from Learn to Skip, past the one-level rule; the fix refuses a step the coach already changed, with tests.
- **Fallback:** Rules first, one repair, a typed notice per failure, an overall time limit, the banner read from the stack, and a chaos toggle that resets the breaker.

---

### D9. Demo provider is OpenRouter with an xAI model

- **When:** day 3
- **Area:** demo
- **Context:** The recorded demo needs a hosted xAI model. The developer has an OpenRouter key and no direct xAI API key. The client in `src/llm/` already speaks this API.
- **Options considered:** Keep local Ollama as the demo; call xAI directly; OpenRouter with an xAI model.
- **Choice:** OpenRouter with `x-ai/grok-4.20`: `LLM_BASE_URL=https://openrouter.ai/api/v1`, `LLM_MODEL=x-ai/grok-4.20`, `LLM_API_KEY` from the environment. Local Ollama stays for development and tests. Mocks in tests stay unchanged. No key is stored in the repo, the logs, or the agent environment. This replaces D8's demo-provider sentence (local Ollama `qwen2.5:7b`, unless an OpenRouter key is used).
- **Why:** The video needs a hosted xAI model, the developer has an OpenRouter key, and the client already speaks the OpenAI-compatible API. Compiled defaults stay `https://api.x.ai/v1` and `grok-4.20-0309-non-reasoning`. The id was taken from the OpenRouter models list on 2026-12-06 (canonical slug `x-ai/grok-4.20-20260309`). Confirm it before recording.
- **Agent's role:** The brief fixed the provider. The developer confirms the model id and supplies the key only when recording.
- **Commits:** `70302e3`, `8e6f7d9`, `2feb821`, `33df7ee`, `6451894`, `db764f7`
- **Looking back:** It did not hold for the video. It is set up in PR #15, and the 2g audit found `x-ai/grok-4.20` live on OpenRouter on 2026-12-06, but no review or audit ran a live call through it. Before the recording, the Grok agent that coordinated the work, and was to record the demo, ran out of tokens; the developer had Claude Code record it on local `qwen2.5:7b`, D8's demo model.

---

### D10. A cited skill needs two years

- **When:** day 4
- **Area:** agent feature
- **Context:** The live coach eval (`docs/eval/`) gave a learner with one year in each skill the same four cuts as the demo profile, on all three local models, though the prompt asks the model to weigh years.
- **Options considered:** Leave it as a known limit; ask for it more firmly in the prompt; a rule in Rust.
- **Choice:** A cited skill must be known and, when years are set, have at least 2 (`MIN_SOURCE_YEARS`). Rust refuses a newer source with a repair message that names its years, and the prompt does not offer a step whose only sources are newer. A skill without years is judged by its level, as before.
- **Why:** In the same eval the model's first reply broke the prompt's own rules in 15 of 20 actions, so only a rule holds. It keeps D8's split: rules decide what may change, and the model explains why.
- **Agent's role:** Claude Code found the gap with the eval, proposed the rule, and wrote it with tests. The developer chose the 2-year threshold and kept skills without years working as before.
- **Commits:** `cb2b857`, `eba3da3`, `52b3b15`, `4bfc11b`, `4f6725d`, `3356639`

---

## Anything else

Permanent history slips, left as committed:

- D1, D2, and D4 entries landed after their first trailer commits, and hash-fill commits `a469e08` and `2ffeb22` carry Decision trailers.
- Batch 1 commits have no Agent trailer, and `597ff38` and `2fe92a4` carry `Agent: claude-code` instead of `Agent: Claude Code`, a slip in the brief; not amended.
- An unanchored decision search also matches `b7adb99` for D3 and D4.
- The commit on main that added the Claude Code review skill (`2c13339`) carries `Agent: Grok`, but Claude Code wrote it; kept as is because history is not rewritten.
- These commits carry out D5 without a `Decision: D5` trailer, so D5's Commits list leaves them out: `9bc9249` (the pre-commit hook); review fixes `32b8ef9` through `85fc26d` (10 commits; an earlier line about them was added in `fb1a264` and removed in `48acb8a`); and `f2889b7`, `1e3edc8` and `c5c6509`, which extend the redaction guards.
- The `Decision:` trailer is not always the last line. In most `Decision:` commits the next line is `Agent:`, as AGENTS.md asks, and a platform-added `Co-authored-by` line may come after it; only the batch 1 commits, which have no `Agent:` trailer, have `Co-authored-by` right after `Decision:`. The anchored grep (`Decision: Dn$`) still finds them all.
- D6 lists no options. Those discussed: the LLM plans with rules as fallback (v1) or a deterministic core with the LLM as advisor (v2); `SkillId(String)` as the design sketched or a `u32` newtype that follows the starter ids; v1's auto-upgrade with undo or append-only revisions with one semantic diff; a flat Rust track with a narrower Easy rule or grouping parents 2011-2013.
- Two GitHub-made commits, the initial commit `5954dd7` and the PR #3 merge `bce0b0e`, carry a personal author email; left as is because rewriting history is forbidden.
- D10's Context says the one-year profile got the same four cuts on all three models. Only qwen2.5:7b gave four; llama3.2 and mistral gave one, as they did for the demo profile (the reports in `dc49b3f`).
