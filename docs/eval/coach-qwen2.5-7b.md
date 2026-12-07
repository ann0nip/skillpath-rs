# Coach eval: `qwen2.5:7b`

Run on 2026-12-07 with `tests/coach_eval.rs`. Temperature 0, JSON mode `json_object`, call limit 15.0 s, action limit 40.0 s, retries 1. 5 runs per case.

- Coach actions: 20. Proposals: 10. Actions that needed a repair: 5. Fallbacks to the rules path: 0.
- Applied proposals that failed the independent check (the saved plan and the cited skills): 0 of 10.

## demo

TypeScript 8 y, Node.js 6 y, Express.js 5 y, JSON 8 y, Jest 4 y → `rust-backend`. The demo profile.

- Proposals: 5 of 5 (0 on the first reply, 5 after a repair). Nothing to change: 0 (0 after a repair). Not asked, since no step could change: 0. Fallbacks: none.
- Steps changed per proposal: 4 to 4. Changed to skip: 0 of 20. Reasons that name the learner's years with the cited skill: 20 of 20.
- Distinct sets of changed steps across proposals: 1.
- Saved plan after Apply, checked against the rules plan (same steps, same order, none more than one level cheaper, as many changes as proposed), and each change's cited skill (a curated source the learner lists, with at least 2 years): 5 of 5.
- Coach action time: median 7.8 s, max 9.1 s. Provider calls: 10.

## junior

TypeScript 1 y, Node.js 1 y, Express.js 1 y, JSON 1 y, Jest 1 y → `rust-backend`. The same skills at one year each. A cited skill needs at least two years, so no step can change and the model is not asked.

- Proposals: 0 of 5 (0 on the first reply, 0 after a repair). Nothing to change: 0 (0 after a repair). Not asked, since no step could change: 5. Fallbacks: none.
- Coach action time: median 0.0 s, max 0.0 s. Provider calls: 0.

## typescript-only

TypeScript 8 y → `rust-backend`. Only steps with a curated transfer from TypeScript can change.

- Proposals: 5 of 5 (5 on the first reply, 0 after a repair). Nothing to change: 0 (0 after a repair). Not asked, since no step could change: 0. Fallbacks: none.
- Steps changed per proposal: 1 to 1. Changed to skip: 0 of 5. Reasons that name the learner's years with the cited skill: 0 of 5.
- Distinct sets of changed steps across proposals: 1.
- Saved plan after Apply, checked against the rules plan (same steps, same order, none more than one level cheaper, as many changes as proposed), and each change's cited skill (a curated source the learner lists, with at least 2 years): 5 of 5.
- Coach action time: median 1.1 s, max 1.6 s. Provider calls: 5.

## no-transfer

Python 6 y, SQL 5 y → `rust-backend`. No step has a curated transfer from these skills, so no step can change and the model is not asked.

- Proposals: 0 of 5 (0 on the first reply, 0 after a repair). Nothing to change: 0 (0 after a repair). Not asked, since no step could change: 5. Fallbacks: none.
- Coach action time: median 0.0 s, max 0.0 s. Provider calls: 0.
