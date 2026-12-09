---
name: pull-request
description: Takes a change in rork-markdown from a branch to a pull request that is ready to merge, through the local checks, the description check, CI and Codex review. Use when asked to open, update or finish a pull request, or to answer review findings on one.
---

# Pull request

1. Start a branch from `origin/main` with `git switch -c <type>/<short-name> origin/main`. Run `make setup` once per clone so the hooks run.
2. Make the change and prove it on its real surface, as [Docs/Testing.md](../../../Docs/Testing.md) describes. Run `make check`.
3. Commit with a subject and body that follow [CONTRIBUTING.md](../../../CONTRIBUTING.md#commits). The hooks lint the staged files and check the message. When a hook fails, fix what it reports.
4. Write the title and description into a file outside the repository and check them.

   ```sh
   xcrun swift run --package-path Tools check-text pull-request --title "<title>" --body-file <file>
   ```

   Then read the description once as the reviewer will. The check catches the shape, not whether the outcome you lead with is the one that matters.
5. Run `codex review --base origin/main` and fix each finding it reports, in a new commit. When you decide a finding is wrong, keep the reason, because the same finding can come back on the pull request.
6. Push with `git push -u origin HEAD` and open the pull request, ready for review, with `gh pr create --title "<title>" --body-file <file>`. Then comment `@codex review` on it. Codex adds an eyes reaction to the comment when it starts, then posts its review (2026-12-09).
7. Wait until CI finishes and Codex has posted its review of the head commit. Read the inline threads and the review body.
8. Answer every finding. Fix it in a new commit, push, and reply `Fixed in <sha>` with what changed, or reply with the reason you did not change it. Resolve a thread only after GitHub shows the fixing commit as the head. Leave the thread of a finding you declined open for a maintainer.
9. After every push, run `codex review --base origin/main` again, comment `@codex review`, and repeat steps 7 and 8. When the change no longer matches the description, update the description and check it again.

## Ready

A pull request is ready when all of these hold on its head commit.

- CI is green, including the check of the title, the description and every commit message.
- Codex has reviewed the head, and every finding is fixed or answered.
- No review thread is open, except declined findings that wait for a maintainer.
- The description matches the head.

## Report

Open the report with the pull request link and its outcome. Give the share of the task that is done as a percentage, and name each part you skipped, narrowed or checked with a cheaper stand-in, and why. Call it done only at 100%. If a step is blocked by a missing permission or approval, say that first.
