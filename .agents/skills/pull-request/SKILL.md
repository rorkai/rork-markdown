---
name: pull-request
description: Takes a change in rork-markdown from a branch to a pull request that is ready to merge, through the local checks, the description check, CI and review. Use when asked to open, update or finish a pull request, or to answer review findings on one.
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
5. Push with `git push -u origin HEAD` and open the pull request, ready for review, with `gh pr create --title "<title>" --body-file <file>`.
6. Wait until CI and CodeRabbit finish on the head commit. If CodeRabbit has not started after the other checks finish, comment `@coderabbitai review`. A passing CodeRabbit check can still carry findings, so read the inline threads and the review body.
7. Answer every finding. Fix it in a new commit, push, and reply `Fixed in <sha>` with what changed, or reply with the reason you did not change it. Resolve a thread only after GitHub shows the fixing commit as the head. If you decline a finding that CodeRabbit rated Critical or Major, leave its thread open for a maintainer.
8. Repeat steps 6 and 7 after every push. When the change no longer matches the description, update the description and check it again.

## Ready

A pull request is ready when all of these hold on its head commit.

- CI is green, including the check of the title, the description and every commit message.
- CodeRabbit has reviewed the head, and every finding is fixed or answered.
- No review thread is open, except declined Critical or Major findings that wait for a maintainer.
- The description matches the head.

## Report

Open the report with the pull request link and its outcome. Give the share of the task that is done as a percentage, and name each part you skipped, narrowed or checked with a cheaper stand-in, and why. Call it done only at 100%. If a step is blocked by a missing permission or approval, say that first.
