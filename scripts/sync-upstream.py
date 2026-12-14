#!/usr/bin/env python3
"""Open ancestry-preserving upstream PRs. Never run candidate code with write credentials."""
import argparse
import base64
import json
import os
import re
import subprocess
import tempfile

from readme_versions import release_info, updates as readme_updates

REPO = "totallynotdot/vodka-linux-amd"
UPSTREAM = "https://github.com/skuza-oss/vodka.git"
MARKER = "<!-- vodka-upstream-sync -->"


def run(*args, cwd=None, data=None, strip=True):
    result = subprocess.run(args, cwd=cwd, input=data, text=True, capture_output=True)
    if result.returncode:
        raise RuntimeError(f"{args[0]} failed: {result.stderr.strip()}")
    return result.stdout.strip() if strip else result.stdout


def api(path, method="GET", payload=None):
    args = ["gh", "api", "--method", method, f"repos/{REPO}/{path}"]
    if payload is not None:
        args += ["--input", "-"]
    return json.loads(run(*args, data=json.dumps(payload) if payload is not None else None) or "null")


def git(repo, *args):
    return run("git", *args, cwd=repo)


def ancestor(repo, older, newer):
    result = subprocess.run(["git", "merge-base", "--is-ancestor", older, newer], cwd=repo)
    if result.returncode not in (0, 1):
        raise RuntimeError("Cannot determine commit ancestry")
    return result.returncode == 0


def conflicts(repo, target, source):
    result = subprocess.run(["git", "merge-tree", "--write-tree", "--name-only", target, source],
                            cwd=repo, capture_output=True, text=True)
    if result.returncode not in (0, 1):
        raise RuntimeError(result.stderr)
    return result.stdout.split("\n\n", 1)[0].splitlines()[1:] if result.returncode else []


def active_pr(prs, branch):
    matching = [p for p in prs if p["base"]["ref"] == branch
                and p["head"]["ref"].startswith(f"sync/upstream-{branch}-")
                and p["head"].get("repo") and p["head"]["repo"]["full_name"] == REPO
                and MARKER in (p.get("body") or "")]
    opened = [p for p in matching if p["state"] == "open"]
    if len(opened) > 1:
        raise RuntimeError(f"Multiple sync PRs for {branch}; resolve them manually")
    if opened:
        return opened[0]
    # A closed, unmerged PR is an explicit pause, even if upstream advances.
    closed = [p for p in matching if not p.get("merged_at")]
    return max(closed, key=lambda p: p["number"]) if closed else None


def report(message):
    print(message, flush=True)
    if os.getenv("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as out:
            out.write(message + "\n\n")


def refresh_readmes(repo, branch, source, pr):
    """Read candidate data, but run only this trusted default-branch code."""
    snapshot = re.search(r"Merge skuza-oss/vodka commit `([0-9a-f]{40})`", pr.get("body") or "")
    if not snapshot or not ancestor(repo, snapshot[1], source):
        raise RuntimeError("Sync PR has no valid, included upstream snapshot")
    read = lambda path: run("git", "show", f"{source}:{path}", cwd=repo, strip=False)
    upstream_read = lambda path: run("git", "show", f"{snapshot[1]}:{path}", cwd=repo, strip=False)
    if release_info(read)[0] != release_info(upstream_read)[0]:
        raise RuntimeError("PR version differs from its fixed upstream snapshot")
    changed = readme_updates(read, branch, snapshot[1])
    if not changed:
        return source
    # GitHub attributes this commit to the authenticated App. No Git identity
    # overrides, candidate checkout, force push, or non-atomic ref update.
    payload = {
        "query": "mutation($input: CreateCommitOnBranchInput!) { createCommitOnBranch(input: $input) { commit { oid } } }",
        "variables": {"input": {
            "branch": {"repositoryNameWithOwner": REPO, "branchName": pr["head"]["ref"]},
            "expectedHeadOid": source,
            "message": {"headline": f"docs: refresh {branch} source version after upstream sync"},
            "fileChanges": {"additions": [
                {"path": path, "contents": base64.b64encode(text.encode()).decode()}
                for path, text in changed.items()
            ]},
        }},
    }
    result = json.loads(run("gh", "api", "graphql", "--input", "-", data=json.dumps(payload)))
    if result.get("errors"):
        raise RuntimeError(f"README commit failed: {result['errors']}")
    commit = result["data"]["createCommitOnBranch"]["commit"]["oid"]
    report(f"{branch}: refreshed README source versions on PR #{pr['number']}; checks will rerun.")
    return commit


def sync(repo, branch, upstream, prs, dry_run):
    pr = active_pr(prs, branch)
    if pr and pr["state"] == "closed":
        report(f"{branch}: paused by closed PR #{pr['number']}; reopen it to resume.")
        return
    target = git(repo, "rev-parse", f"refs/remotes/origin/{branch}")
    if not pr and ancestor(repo, upstream, target):
        report(f"{branch}: already contains {upstream}.")
        return
    source = upstream
    if pr:
        git(repo, "fetch", "--no-tags", "origin", pr["head"]["ref"])
        source = git(repo, "rev-parse", "FETCH_HEAD")
    files = conflicts(repo, target, source)
    if dry_run:
        report(f"{branch}: {'existing PR #' + str(pr['number']) if pr else 'would open PR'}; "
               f"conflicts: {', '.join(files) or 'none'}.")
        return
    if not api(f"branches/{branch}")["protected"]:
        raise RuntimeError(f"{branch} is not protected; refusing to enable auto-merge")
    if not pr:
        head = f"sync/upstream-{branch}-{upstream[:12]}"
        # Idempotent after a push succeeded but PR creation failed. No force pushes.
        git(repo, "push", "origin", f"{upstream}:refs/heads/{head}")
        body = (f"{MARKER}\nMerge skuza-oss/vodka commit `{upstream}` into `{branch}`.\n\n"
                "This snapshot stays fixed until resolved. Closing this PR pauses this destination.\n\n"
                "For conflicts: fetch this head branch, merge the destination into it locally, "
                "resolve conflicts while retaining Linux/AMD and branch-specific changes, "
                "then commit and push to this same head. Never force-push. "
                "The next sync run enables auto-merge after resolution.\n")
        if files:
            body += "\nInitial conflicts:\n" + "\n".join(f"- `{f}`" for f in files)
        pr = api("pulls", "POST", {"title": f"Sync upstream into {branch} ({upstream[:12]})",
                                    "head": head, "base": branch, "body": body})
    if files:
        report(f"{branch}: PR #{pr['number']} blocked by conflicts: {', '.join(files)}.")
        return
    # Keep manual fixes and merge the current base, never replace the PR head.
    # expected_head_sha rejects a concurrent contributor push.
    if not ancestor(repo, target, source):
        api(f"pulls/{pr['number']}/update-branch", "PUT", {"expected_head_sha": source})
        report(f"{branch}: refreshed PR #{pr['number']} with current destination; checks will rerun.")
        # update-branch is asynchronous. Process its new head on the next run
        # before writing README blocks or enabling auto-merge.
        return
    source = refresh_readmes(repo, branch, source, pr)
    # Native auto-merge enforces required checks; never use --admin.
    run("gh", "pr", "merge", str(pr["number"]), "--repo", REPO, "--auto", "--merge",
        "--match-head-commit", source)
    report(f"{branch}: auto-merge requested for PR #{pr['number']} (required checks must pass).")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", choices=("both", "main", "zen3"), default="both")
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args()
    if not args.dry_run and os.getenv("UPSTREAM_SYNC_ENABLED") != "true":
        raise SystemExit("Set UPSTREAM_SYNC_ENABLED=true only after configuring required checks.")
    # Paginate instead of silently losing a paused or long-running PR.
    pages = json.loads(run("gh", "api", "--method", "GET", "--paginate", "--slurp",
                          f"repos/{REPO}/pulls?state=all&per_page=100"))
    prs = [pr for page in pages for pr in page]
    failures = []
    with tempfile.TemporaryDirectory(prefix="vodka-sync-") as directory:
        git(directory, "init", "--bare", "--quiet")
        git(directory, "remote", "add", "origin", f"https://github.com/{REPO}.git")
        git(directory, "fetch", "--no-tags", "origin",
            "refs/heads/main:refs/remotes/origin/main", "refs/heads/zen3:refs/remotes/origin/zen3")
        git(directory, "fetch", "--no-tags", UPSTREAM, "main")
        upstream = git(directory, "rev-parse", "FETCH_HEAD")
        for branch in ("main", "zen3") if args.target == "both" else (args.target,):
            try:
                sync(directory, branch, upstream, prs, args.dry_run)
            except (RuntimeError, KeyError, ValueError) as error:
                failures.append(branch)
                report(f"{branch}: ERROR: {error}")
    if failures:
        raise SystemExit("Sync failed for: " + ", ".join(failures))


if __name__ == "__main__":
    main()
