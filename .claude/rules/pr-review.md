# Publishing PR reviews

Every time you finish a PR review or re-review for this repo, publish it on
the PR as a review comment. This overrides step 5 of
`.claude/skills/review-pr/SKILL.md` (ask first, and its heading).

- Write the review to a temp file outside the repo (the session scratchpad),
  with a shell heredoc (the review-pr skill disallows Write), then run
  `gh pr review <number> --comment --body-file <file>`. Never use
  `--approve` or `--request-changes`; the developer decides merges.
- Start the body with "Review by Claude Code (independent reviewer)", then
  the verdict (merge / merge after fixes / block) and the head commit hash
  you reviewed.
- Keep it in English, with the same content you give the developer in chat.
- Before posting, strip absolute paths, emails, usernames, machine names,
  account IDs, tokens and any value from `.env`. Never open `.env`; scan
  the body for key-shaped strings (`sk-`, `xai-`, `Bearer`, long tokens,
  long hex or base64 runs). If anything sensitive remains, don't post; tell
  the developer instead.
- If `gh` fails, show the real error and don't retry another way.
- Post only after the review is finished, then give the comment URL.
