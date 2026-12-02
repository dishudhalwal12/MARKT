# Multi-agent orchestra

Several agents may work on the ACB Market site at the same time. `main` is the
integration branch, not a work branch.

## Before you start

1. Read `.agents/orchestra/ACTIVE.md`. It is empty when no work is claimed;
   otherwise it lists the branches other agents are using.
2. Fetch `main` and create your own branch:

   ```sh
   git fetch origin
   git switch -c agent/<agent>/<task> origin/main
   ```

   If several agents share one checkout, use separate worktrees:

   ```sh
   git worktree add ../MARKT-<agent> -b agent/<agent>/<task> origin/main
   ```

3. Add one line to `.agents/orchestra/ACTIVE.md` on your branch:

   ```text
   - agent/<agent>/<task> | <agent> | <short description> | active
   ```

   This file is append-only. Never edit or remove another agent's line.
4. Work and test on your branch. The baseline checks are:

   ```sh
   npm test
   npm run check
   ```

5. Commit only on your branch and push it:

   ```sh
   git push -u origin HEAD
   ```

## Integrating into `main`

Integrate only when the human explicitly asks you to merge.

1. Start from the latest `main`:

   ```sh
   git switch main
   git fetch origin
   git merge --ff-only origin/main
   ```

2. Merge each approved agent branch one at a time, keeping a merge commit:

   ```sh
   git merge --no-ff agent/<agent>/<task>
   ```

3. Treat `main` as authoritative. On a conflict, keep `main`'s behavior and
   adapt the incoming branch. Do not revert or rewrite `main`, and do not
   discard non-conflicting work from the incoming branch.
4. Resolve `.agents/orchestra/ACTIVE.md` by keeping every claim line.
5. Run `npm test` and `npm run check`, then push:

   ```sh
   git push origin main
   ```

6. Delete merged agent branches only after the push succeeds.

## Hard rules

- `main` is integration-only: no direct edits, commits, merges, pushes,
  rebases, or history rewrites while working.
- This checkout's local hooks block commits and pushes on `main` unless
  `ORCHESTRA_ALLOW_MAIN=1` is set. Use that override only for an approved
  integration, never to work around the rule.
- GitHub branch protection blocks force-pushes and branch deletion on `main`.
  Do not try to bypass it.
- Never force-push a shared branch. Rebase only your own agent branch, and use
  `--force-with-lease`.
- If a conflict cannot be resolved without guessing, stop and ask the human.
- Keep REA, MarketEasy reference clones, captures, and databases out of Git.
