---
name: review-pr
description: Review a SkillPath pull request against the closed design, the hackathon rules and idiomatic Rust, then post the review on the PR if the developer approves.
argument-hint: [pr-number]
disable-model-invocation: true
disallowed-tools: Write Edit
allowed-tools: Bash(gh pr view *) Bash(gh pr diff *) Bash(gh pr checks *) Bash(gh pr checkout *) Bash(git log *) Bash(git diff *) Bash(git show *) Bash(git grep *) Bash(git switch *) Bash(git fetch *) Bash(cargo fmt *) Bash(cargo clippy *) Bash(cargo test *)
---

# Review PR #$ARGUMENTS

You are the reviewer, not the implementer. Don't edit files, commit, push or merge. Your output is a review.
Verify every finding before you report it (run the command, grep the code, read the test). Mark anything you couldn't verify as **unverified**. Don't trust the PR description; check the diff.

## 0. Load context

1. `git fetch origin`, then `gh pr view $ARGUMENTS --json number,title,body,author,baseRefName,headRefName,commits,files`
2. `gh pr checkout $ARGUMENTS`, then `git log --oneline origin/main..HEAD`
3. Read, in this order of authority:
   - `docs/CHALLENGE.md` and the other starter kit docs. The starter kit wins over the design.
   - `docs/design/DESIGN_v2.md` and `docs/design/DESIGN_v2.1.md`. Where they conflict, v2.1 wins.
   - `AGENTS.md`, `.worklog/README.md`.
4. Identify the batch from the PR title or body, and find its row in DESIGN_v2 §11 ("Done when").
5. Never read `.env`.

## 1. Quality gates

Run all three and report exact failures:
- `cargo fmt --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test` (report the number of tests)

## 2. Design conformance

- **Scope:** does the PR do what its batch says? Flag missing acceptance criteria (DESIGN_v2 §5) and scope creep.
- **Architecture:** one deterministic core; the LLM is an advisor. The LLM returns edits, not documents. The core computes the counter-offer. Nothing from the LLM is stored without validation.
- **Failure handling** (§7 + v2.1):
  - Decorator order: Breaker(Retry(Timeout(Chaos(provider)))).
  - The breaker counts transport failures only.
  - The chaos mode is shared runtime state, not read once from env.
  - Every new LLM path has tests for its §7.6 rows.
- **Determinism:** no output depends on `HashMap`/`HashSet` iteration order. Same input → same plan.
- **Pushback:** if the PR body has a `## Pushback` section, assess it and say whether the design should change.

## 3. Idiomatic Rust (§8 + v2.1)

- `thiserror` in the domain, `anyhow` only in `main`. Use `#[from]` variants instead of errors flattened to `String`.
- Newtypes for ids, enums for states. No stringly-typed status.
- No `unwrap()`/`expect()` outside tests and startup validation.
- Pure core without IO. `Clock` is injected.
- axum 0.8 routes use `/{id}`. Templates implement `IntoResponse`. `#[async_trait] trait Llm`, `Arc<dyn Llm>` in state, decorators generic over the inner `L`.
- Data validation rejects duplicate ids, unknown ids, and cycles (both `parent_id` and hard prerequisites).
- Tests assert behaviour and cover edge cases, not only the happy path.

## 4. Hackathon rules (blocking if broken)

- **Identity:** `git log --format='%h %ae %ce' origin/main..HEAD`. Author and committer must be the GitHub noreply address.
- **Redaction:** no absolute paths, emails, account IDs, tokens or keys in changed files or commit messages. Check `git diff origin/main...HEAD` and `git log --format=%B origin/main..HEAD`. If `agent-sessions/` changed, only placeholders may remain.
- **No force-push on this PR:** `gh api repos/{owner}/{repo}/issues/$ARGUMENTS/timeline --paginate --jq '.[] | select(.event=="head_ref_force_pushed") | .created_at'` must print nothing.
- **Worklog:**
  - New decisions are appended. Existing decision text is unchanged; only `Commits:` values may change. Check `git diff origin/main...HEAD -- .worklog/README.md`.
  - An entry lands in the same commit as the first code that carries it out, or earlier.
  - For every `Dn` the PR touches, `Commits:` equals `git log --format=%h --grep="Decision: Dn$"`.
  - Bookkeeping commits (only filling in hashes) carry no `Decision:` trailer.
  - The file stays under 200 lines. Report how many lines are left.
- **Attribution:** commits written by an agent carry the `Agent:` trailer.
- **AGENTS.md:** still matches the design. Flag any rule that this PR's own history breaks.

## 5. Output

Show the review to the developer in this shape:

```
Review by Claude Code (/review-pr) — PR #<n>

Verdict: Merge | Merge after fixes | Don't merge
Gates: fmt ✓/✗ · clippy ✓/✗ · test ✓/✗ (<n> tests)

Blocking
1. <what> — <where: file:line or commit> — <why it matters> — <fix>

Should fix
1. ...

Nits
- ...

For the next brief
- <items to carry into the next batch's brief>
```

Then ask the developer whether to post it. Only if they say yes, post it as a comment (GitHub doesn't allow approving or requesting changes on your own PR):

```
gh pr review $ARGUMENTS --comment --body-file - <<'EOF'
<the review>
EOF
```

Finish with `git switch main`.
