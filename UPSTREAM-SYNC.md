# Maintaining the Linux/AMD branches

`main` starts at Mhyster/vodka-linux-amd `f0054074d57208c3b8537abefbf163ed9c7629f4`
(upstream v0.6.3). `zen3` starts at zValiant/vodka-linux-amd-zen3
`6dbe0766ff62d012abafcec06b28f3d7612569bb`, then incorporates upstream v0.6.3
(`b41937665944205050d39aca516887a53b2796c9`) as its initial caught-up baseline.
Both retain full history.
Only skuza-oss/vodka's `main` is tracked after initialization. Neither destination
is merged into the other. The existing `previous` remote is not used by automation.

Sync runs from this repository's default `main` branch hourly at minute 17 UTC.
Each destination gets at most one temporary sync branch and PR. The upstream
snapshot stays fixed while that PR is open. Merge commits preserve ancestry;
the bot never force-pushes or chooses conflict resolutions. Closing a sync PR
without merging pauses that destination until you reopen it.

The initial Zen 3 catch-up conflicts have been resolved in the branch baseline,
retaining Zen 3 and XeFG changes alongside the v0.6.3 Linux integration. Future
conflicts block only the affected destination. Tests do not establish
GPU/gameplay compatibility. No game files or GPU are required by CI.

## One-time owner setup

The CLI account used during implementation (`dotaxis`) has no write/admin access.
Log in as `totallynotdot` (commit name/email do not authenticate GitHub):

```bash
gh auth login --hostname github.com --web --git-protocol https
gh auth setup-git
gh api repos/totallynotdot/vodka-linux-amd --jq .permissions
git push --atomic origin main zen3
```

1. In your GitHub account Settings → Developer settings → GitHub Apps, create
   `totallynotdot-vodka-sync` (choose another unique name if taken). Homepage:
   `https://github.com/totallynotdot/vodka-linux-amd`. Disable webhooks. Allow
   installation only on your account.
2. Grant repository **Contents: read/write**, **Pull requests: read/write**, and
   **Workflows: read/write**, **Checks: read**, and **Commit statuses: read**.
   Install only on `vodka-linux-amd`. No administration
   permission or branch-protection bypass is needed.
3. Generate a private key. Under repository Settings → Secrets and variables →
   Actions, add variable `UPSTREAM_SYNC_APP_CLIENT_ID` (the App's Client ID) and
   secret `UPSTREAM_SYNC_APP_PRIVATE_KEY` (the complete PEM contents). Never commit
   the PEM. A GitHub App is used so bot PRs trigger CI without recurring approvals.
4. Enable Actions in this fork's Actions tab. Under Settings → Actions → General,
   allow the GitHub-owned actions used here. Keep the default GITHUB_TOKEN read-only;
   the sync job obtains its own short-lived App token. CI never receives it.
5. Run **Fork checks** manually once on each branch. Fix baseline failures before
   activating synchronization. Under Settings → General → Pull Requests, enable
   **Allow merge commits**, **Allow auto-merge**, and **Automatically delete head
   branches**. Keep `main` as the default branch.
6. Under Settings → Branches, create protection rules separately for `main` and
   `zen3`: require a pull request, zero required approvals, require the status
   check **fork-checks**, and require branches up to date. Enable enforcement for
   administrators. Leave force pushes, deletion, bypasses, and linear-history
   requirements disabled. Select the `fork-checks` check from GitHub Actions.
7. Add Actions variable `UPSTREAM_SYNC_ENABLED=true`. In Actions → Sync upstream
   → Run workflow, choose branch `main`, target `both`, and uncheck `dry_run`.
   Inspect the run summary; both branches should be current at upstream v0.6.3.
   Later upstream changes create independent sync PRs.

The setting names and behavior are documented in
[GitHub App authentication](https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/making-authenticated-api-requests-with-a-github-app-in-a-github-actions-workflow),
[workflow triggering](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/trigger-a-workflow),
and [branch protection](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-protected-branches/about-protected-branches).

## Preview, conflicts, and failures

Run a preview without App credentials or enabling writes:

```bash
python3 scripts/sync-upstream.py --dry-run --target both
```

GitHub CLI authentication and Git network access are required. Preview fetches
into a temporary bare repository; it does not change your branches or GitHub.
Manual Actions dispatch also defaults to a dry run.

For a conflicted PR, first ensure your working tree is clean. Substitute the PR
number and its destination (`main` or `zen3`):

```bash
gh pr checkout PR_NUMBER --repo totallynotdot/vodka-linux-amd
git fetch origin
git merge origin/zen3
# Resolve each conflict, preserving the Linux port and Zen 3 changes as applicable.
git add PATHS_YOU_RESOLVED
git commit
git push
```

CI runs after the resolution is pushed. The next hourly sync refreshes the base
if necessary. Once the destination is included, it updates the generated source
version blocks in `README.md`, `README-LINUX-AMD.md` and `linux/README.md`, then
enables auto-merge. An asynchronous base refresh defers the README update to the
following run. The README commit triggers CI again before merge.

Source versions come from the three launcher manifests and the matching changelog
heading in the PR's fixed upstream snapshot, not the newest upstream release.
Each README describes only its own destination; one branch can lag behind the
other. Archive examples, benchmark results and historical credits are not rewritten.
The sync job reads candidate files as data using `git show`; it does not run
candidate code with its write token. GitHub creates the documentation commit as
the authenticated App, atomically requiring the expected PR head. A concurrent
push stops the update and auto-merge request. Git identities are not overridden.

The required automation check rejects stale source-version blocks. To refresh
them manually from a checkout containing the upstream snapshot:

```bash
python3 scripts/readme_versions.py --branch main --upstream FULL_UPSTREAM_COMMIT_SHA
python3 scripts/readme_versions.py --check --branch main
```

Use `--branch zen3` for that destination. These commands modify or check only
the marked README blocks; missing markers or inconsistent manifests fail clearly.

For failed checks, fix the existing PR head
and push normally. New upstream commits wait until that PR finishes. If a push
or base update races another change, the run fails safely and retries next hour.
If a PR was closed accidentally, reopen it; do not create replacement sync PRs.
Initial conflict lists in PR descriptions are historical; the latest run summary
and GitHub merge status show current blockers.

Disable **Sync upstream** or set `UPSTREAM_SYNC_ENABLED=false` to stop new sync
operations. This does not cancel already enabled PR auto-merges: disable those
in each PR's merge box as well. Rotate the App private key by updating the secret
before revoking the old key. Uninstalling the App revokes its repository access.
GitHub can disable schedules after 60 days of inactivity; re-enable the workflow
in Actions when needed. See [scheduled workflow behavior](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#schedule).

## Local automation verification

```bash
python3 -m unittest discover -s scripts/tests -p 'test_sync_upstream.py' -v
python3 -m unittest discover -s scripts/tests -p 'test_readme_versions.py' -v
python3 scripts/readme_versions.py --check --branch main
go run github.com/rhysd/actionlint/cmd/actionlint@v1.7.7 .github/workflows/sync-upstream.yml .github/workflows/fork-checks.yml
```
