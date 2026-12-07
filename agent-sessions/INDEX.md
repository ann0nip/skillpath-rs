# Session index

| session file | tool | batch | PR | notes |
| --- | --- | --- | --- | --- |
| 2026-12-04_batch-1_cursor.jsonl | cursor | 1 | #1 | First Rust foundation run; PR #1 was closed unmerged |
| 2026-12-04_batch-1_cursor_2.jsonl | cursor | 1 | #2 | errored run, on the PR #2 branch |
| 2026-12-04_batch-1_cursor_3.jsonl | cursor | 1 | #2 | Batch 1 scaffold, design v1/v2/v2.1, work log and agent rules |
| 2026-12-04_batch-1_claude.jsonl | claude | 1 | #2 | PR #2 review and blocking-items re-review |
| 2026-12-04_batch-setup_cursor.jsonl | cursor | setup | #4 | CI, hooks, lint and session export, with the review fix rounds |
| 2026-12-04_batch-setup_claude.jsonl | claude | setup | #4 | PR #4 review start, interrupted |
| 2026-12-04_batch-setup_claude_2.jsonl | claude | setup | #4 | PR #4 review and re-review rounds |
| 2026-12-04_batch-setup_claude_3.jsonl | claude | setup | #5 | SessionEnd hook and gitleaks beta-flag allowlist |
| 2026-12-05_batch-setup_claude.jsonl | claude | setup | #5 | PR #5 review and review fixes |
| 2026-12-05_batch-setup_cursor.jsonl | cursor | setup | #6 | Session export fixes: session date, account ids, size limit |
| 2026-12-05_batch-setup_claude_2.jsonl | claude | setup | #6 | Plan review for the session export fixes, and the PR #6 review |
| 2026-12-05_batch-setup_claude_3.jsonl | claude | setup | #7 | PR #7 review |
| 2026-12-05_batch-2_claude.jsonl | claude | 2 | #9 | S0: build plan review, then the S0 foundation PR; the hook rejected the batch name S0, so it was exported later as batch 2 |
| 2026-12-05_batch-2a_claude.jsonl | claude | 2a | #10 | PR #10 review (Step A), posted on the PR |
| 2026-12-05_batch-2a_claude_2.jsonl | claude | 2a | #10 | PR #10 re-review of the fix commits |
| 2026-12-05_batch-2c_claude.jsonl | claude | 2c | #11 | Brief C review, then PR #11 review and re-review |
| 2026-12-05_batch-2b_claude.jsonl | claude | 2b | #12 | PR #12 review (Step B) |
| 2026-12-06_batch-2c_claude.jsonl | claude | 2c | #13 | PR #13 review (Step C2) |
| 2026-12-06_batch-2b_claude.jsonl | claude | 2b | #12 | PR #12 re-reviews, two rounds |
| 2026-12-06_batch-2c_claude_2.jsonl | claude | 2c | #13 | PR #13 re-review of the fix commits |
| 2026-12-06_batch-2c_claude_3.jsonl | claude | 2c | #13 | PR #13 re-review after Step B was merged into C2 |
| 2026-12-06_batch-2d_claude.jsonl | claude | 2d | #14 | Brief D review before the cloud agent run |
| 2026-12-06_batch-2d_claude_2.jsonl | claude | 2d | #14 | PR #14 review (Step D, path coach) |
| 2026-12-06_batch-2d_claude_3.jsonl | claude | 2d | #14 | PR #14 re-review |
| 2026-12-06_batch-2f_claude.jsonl | claude | 2f | #15 | Brief F review before the cloud agent run |
| 2026-12-06_batch-2f_claude_2.jsonl | claude | 2f | #15, #16 | PR #15 review and re-review, posted on the PR; the PR review rule for PR #16 |
| 2026-12-06_batch-2g_claude.jsonl | claude | 2g | none | Read-only audit of main at d528aee before the demo video |
| 2026-12-06_batch-2h_claude_2.jsonl | claude | 2h | #17 | Compliance batch: redaction rules, session re-export, work log and README fixes |
| 2026-12-06_batch-2i_claude.jsonl | claude | 2i | #18 | Idiomatic Rust refactor, one commit per item |
| 2026-12-06_batch-2i_claude_2.jsonl | claude | 2i | #18 | PR #18 first review, posted on the PR; exported later because its batch name was rejected |
| 2026-12-06_batch-2i_claude_3.jsonl | claude | 2i | #18 | PR #18 blocking fix (cancelled store edit) and three nits |
| 2026-12-06_batch-2j_claude.jsonl | claude | 2j | #19 | PR #19 review and re-review, posted on the PR; also the export fix that drops prompt records and the re-redaction of the Claude logs |
| 2026-12-06_batch-2j_claude_2.jsonl | claude | 2j | #19 | UI polish work session; exported later from a hand-edited copy (see REDACTION.md) |
| 2026-12-06_batch-2k_claude.jsonl | claude | 2k | #20, #21 | Coach fix with the real model, the demo recording script, and the 2j and 2k log export; exported later from a hand-edited copy (see REDACTION.md) |
| 2026-12-07_batch-2k_claude.jsonl | claude | 2k | #20 | PR #20 first review, posted on the PR |
| 2026-12-07_batch-2k_claude_2.jsonl | claude | 2k | #20 | PR #20 re-review after the fixes, posted on the PR; re-exported from its transcript because the hook ran an older script |
| 2026-12-07_batch-2m_claude.jsonl | claude | 2m | #23 | The Step C, D and F briefs and the review list in the README; exported from a hand-edited copy (see REDACTION.md) |
| 2026-12-07_batch-2m_claude_2.jsonl | claude | 2m | #23 | PR #23 review, posted on the PR |
| 2026-12-07_batch-2n_claude.jsonl | claude | 2n | #24 | Mutation run and its tests, the live coach eval on three local models, and D10 (a cited skill needs two years); exported from a hand-edited copy (see REDACTION.md) |

Every Claude log above was re-redacted on 2026-12-06 by re-exporting it from its transcript, after the PR #19 review: the remote session id in `bridgeSessionId` became `<id>`, and the `api-request-shape` and `api-request-blob` records, which held the harness system prompt and the global user instructions, were dropped. That did not remove everything: in the logs that include the start of their session, `attachment` records of type `instructions` still hold the global user instructions and the memory index, and other `attachment` records hold the tool, skill and connector lists. The export script keeps them.

There is no `2026-12-06_batch-2h_claude.jsonl`: the session-end hook wrote a session from another tool, unrelated to this repo, under that name, and it was not committed.

PR #7 sessions that discuss the account-object rules are not included: their synthetic test data is blocked by the scan by design. The PR #8 backfill session is not included either: account objects and git SSH signature blocks nested in its JSON fail the scan.

Cursor cloud agent sessions for PRs #10-#15 are not exportable; their trail is in the PR bodies and the `Agent: Cursor cloud agent` trailers.
