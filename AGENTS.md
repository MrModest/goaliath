Read [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) before changing code, running the app, or testing in a browser.

# Commit and PR titles
Use type(scope): summary (scope is optional), with type fix, feat, chore, or refactor.
Examples: fix(web): …, feat(mcp): …, fix(cli): …, chore(ci): …, chore(docs): ….

PRs are squash-merged: the PR title becomes the main commit subject and its description becomes the body. Direct pushes to main follow the same subject rules, one commit per change.
Don't hard-wrap PR descriptions or commit bodies at a fixed width; GitHub pre-fills the squash commit from the PR body, so wrapped lines end up in history. Break lines only where the meaning needs it: between paragraphs, list items and headings.

Subjects decide the release. On every push to main, the workflow reads all main commit subjects since the last v* tag and releases once: any feat publishes a minor, otherwise any fix or refactor publishes a patch, and chore alone publishes nothing. One version covers the server, web app, CLI and Docker image. Pick honestly: user-visible changes to any of them are fix or feat. Use chore for CI, tests, docs, and tooling that do not affect what ships. Use refactor for internal changes that ship but do not change behaviour; it publishes a patch.

Never edit version.txt or create v* tags or releases by hand; the workflow owns them.
Keep one topic per PR. Describe the final change in the PR description.
