# Multi-agent orchestra

Several agents may work in this repository at the same time. `main` is the
integration branch, not a work branch.

## Before you start

1. Read `.agents/orchestra/ACTIVE.md`. It is intentionally empty when no work
   is active; otherwise it lists the branches other agents have claimed.
2. Fetch the latest `main` and create your own branch:

   ```sh
   git fetch origin
   git switch -c agent/<agent>/<task> origin/main
   ```

   If several agents share one checkout, give each agent its own worktree:

   ```sh
   git worktree add ../MARKT-<agent> -b agent/<agent>/<task> origin/main
   ```

3. Add one line to `.agents/orchestra/ACTIVE.md` on your branch:

   ```text
   - agent/<agent>/<task> | <agent> | <short description> | active
   ```

   This file is append-only. Never edit or remove another agent's line.
4. Commit only on your branch and push it:

   ```sh
   git push -u origin HEAD
   ```

## Integrating into `main`

Integrate only when the human explicitly asks you to merge. The integrating
agent then:

1. Starts from the latest `main`:

   ```sh
   git switch main
   git fetch origin
   git merge --ff-only origin/main
   ```

2. Merges each approved agent branch one at a time, keeping a merge commit:

   ```sh
   ORCHESTRA_ALLOW_MAIN=1 git merge --no-ff agent/<agent>/<task>
   ```

3. Treats `main` as authoritative. On a conflict, keep `main`'s behavior and
   adapt the incoming branch. Do not revert or rewrite `main`, and do not
   discard the incoming branch's non-conflicting work.
4. Resolves `.agents/orchestra/ACTIVE.md` by keeping every claim line.
5. Runs the checks that cover the merged changes, then pushes:

   ```sh
   ORCHESTRA_ALLOW_MAIN=1 git push origin main
   ```

6. Deletes merged agent branches only after the push succeeds.

## Hard rules

- `main` is integration-only: no direct edits, commits, merges, pushes,
  rebases, or history rewrites while working.
- The local hooks block commits and pushes on `main` unless
  `ORCHESTRA_ALLOW_MAIN=1` is set. Use that override only for an approved
  integration, never to work around the rule.
- Never force-push a shared branch. Rebase only your own agent branch, and use
  `--force-with-lease`.
- If a conflict cannot be resolved without guessing, stop and ask the human.
