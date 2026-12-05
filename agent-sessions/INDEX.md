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

PR #7 sessions that discuss the account-object rules are not included: their synthetic test data is blocked by the scan by design.
