---
name: pull-request
description: Takes a change in rork-markdown from a branch to a pull request that is ready to merge, through the local checks, local Codex review rounds, the description check and CI. Use when asked to open, update or finish a pull request, or to answer review findings on one.
---

# Pull request

1. Start a branch from `origin/main` with `git switch -c <type>/<short-name> origin/main`. Run `make setup` once per clone so the hooks run.
2. Make the change and prove it on its real surface, as [Docs/Testing.md](../../../Docs/Testing.md) describes. Run `make check`.
3. Commit with a subject and body that follow [CONTRIBUTING.md](../../../CONTRIBUTING.md#commits). The hooks lint the staged files and check the message. When a hook fails, fix what it reports.
4. Write the title and description into a file outside the repository and check them.

   ```sh
   xcrun swift run --package-path Tools check-text pull-request --title "<title>" --body-file <file>
   ```

   Then read the description once as the reviewer will. The check catches the shape, not whether the outcome you lead with is the one that matters. Check the message of every commit on the branch as well. A maintainer merges with a merge commit, so each commit lands in `main` as it is and needs a Conventional Commits subject, a body that says why, and nothing internal. A message cannot change after the push without a force-push, and the `pre-push` hook runs the same check on every push.

   ```sh
   make check-commits
   ```

5. Run `codex review --base origin/main`. It reads [AGENTS.md](../../../AGENTS.md#review-guidelines) and reviews the branch against `main`. Fix each finding in a new commit, or decline it with a reason. A declined finding that is an edge case of a check goes in [issue #2](https://github.com/rorkai/rork-markdown/issues/2), not in the pull request. Run the review again after the fixes, and repeat until a round on the head comes back clean, which means it reports nothing you have not fixed or declined.
6. Search the diff, every commit message and the description for internal names, as [AGENTS.md](../../../AGENTS.md#nothing-internal) requires, and remove each one you find. Then push with `git push -u origin HEAD` and open the pull request, ready for review, with `gh pr create --title "<title>" --body-file <file>`.
7. Wait until CI finishes on the head commit. Answer every comment a person leaves. Fix it in a new commit and reply `Fixed in <sha>` with what changed, or reply with the reason you did not change it. Resolve a thread only after GitHub shows the fixing commit as the head, and leave a thread you declined open for the person who started it. Once review has started, never amend, rebase or force-push the branch.
8. Before every later push, repeat step 5 on the new head. When the change no longer matches the description, update the description and check it again.

## Ready

A pull request is ready when all of these hold on its head commit.

- CI is green, including the check of the title, the description and every commit message.
- The last round of `codex review --base origin/main` on the head came back clean.
- No review thread is open, except declined comments that wait for the person who started them.
- The description matches the head.

## Report

Open the report with the pull request link and its outcome. Give the share of the task that is done as a percentage, and name each part you skipped, narrowed or checked with a cheaper stand-in, and why. Call it done only at 100%. If a step is blocked by a missing permission or approval, say that first.
