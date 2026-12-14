import importlib.util
import base64
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).parents[1]))

spec = importlib.util.spec_from_file_location("sync", Path(__file__).parents[1] / "sync-upstream.py")
sync = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sync)


def pr(state="open", merged=None, number=1):
    return {"number": number, "state": state, "merged_at": merged,
            "body": sync.MARKER, "base": {"ref": "zen3"},
            "head": {"ref": "sync/upstream-zen3-abc", "repo": {"full_name": sync.REPO}}}


class SelectionTests(unittest.TestCase):
    def test_separate_destinations(self):
        self.assertIsNone(sync.active_pr([pr()], "main"))

    def test_closed_pr_pauses_even_with_newer_merged_pr(self):
        self.assertEqual(sync.active_pr([pr("closed"), pr("closed", "date", 2)], "zen3")["number"], 1)

    def test_merged_pr_does_not_pause(self):
        self.assertIsNone(sync.active_pr([pr("closed", "date")], "zen3"))

    def test_duplicate_open_prs_fail(self):
        with self.assertRaises(RuntimeError):
            sync.active_pr([pr(), pr(number=2)], "zen3")

    def test_unrelated_pr_not_adopted(self):
        other = pr()
        other["head"]["repo"]["full_name"] = "someone/fork"
        self.assertIsNone(sync.active_pr([other], "zen3"))


class GitTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.repo = self.temp.name
        sync.git(self.repo, "init", "-q", "-b", "main")
        sync.git(self.repo, "config", "user.name", "Test")
        sync.git(self.repo, "config", "user.email", "test@example.invalid")
        self.commit("shared", "base\n")
        self.base = sync.git(self.repo, "rev-parse", "HEAD")
        sync.git(self.repo, "branch", "upstream")

    def commit(self, name, content):
        Path(self.repo, name).write_text(content)
        sync.git(self.repo, "add", name)
        sync.git(self.repo, "commit", "-qm", name)

    def test_clean_merge_preserves_independent_files(self):
        self.commit("linux", "port\n")
        sync.git(self.repo, "checkout", "-q", "upstream")
        self.commit("windows", "update\n")
        self.assertEqual(sync.conflicts(self.repo, "main", "upstream"), [])
        self.assertTrue(sync.ancestor(self.repo, self.base, "main"))
        self.assertFalse(sync.ancestor(self.repo, "upstream", "main"))

    def test_conflict_reports_path_without_changing_branches(self):
        self.commit("shared", "linux\n")
        before = sync.git(self.repo, "rev-parse", "main")
        sync.git(self.repo, "checkout", "-q", "upstream")
        self.commit("shared", "windows\n")
        self.assertEqual(sync.conflicts(self.repo, "main", "upstream"), ["shared"])
        self.assertEqual(sync.git(self.repo, "rev-parse", "main"), before)


class FlowTests(unittest.TestCase):
    @patch.object(sync, "report")
    @patch.object(sync, "api")
    @patch.object(sync, "git", return_value="sha")
    @patch.object(sync, "ancestor", return_value=True)
    def test_current_branch_is_noop(self, ancestor, git, api, report):
        sync.sync("repo", "main", "sha", [], False)
        api.assert_not_called()

    @patch.object(sync, "report")
    @patch.object(sync, "api")
    def test_closed_pr_does_not_mutate(self, api, report):
        sync.sync("repo", "zen3", "new-upstream", [pr("closed")], False)
        api.assert_not_called()

    @patch.object(sync, "report")
    @patch.object(sync, "run")
    @patch.object(sync, "api", return_value={"protected": True})
    @patch.object(sync, "conflicts", return_value=["file.rs"])
    @patch.object(sync, "git", return_value="manual-fix-sha")
    def test_existing_conflict_preserves_head(self, git, conflicts, api, run, report):
        sync.sync("repo", "zen3", "new-upstream", [pr()], False)
        self.assertFalse(any(c.args[1] == "push" for c in git.call_args_list))
        run.assert_not_called()
        self.assertEqual(api.call_count, 1)

    @patch.object(sync, "report")
    @patch.object(sync, "run")
    @patch.object(sync, "api", return_value={"protected": True})
    @patch.object(sync, "conflicts", return_value=[])
    @patch.object(sync, "ancestor", return_value=False)
    @patch.object(sync, "git", return_value="manual-fix-sha")
    def test_base_refresh_defers_readmes_and_auto_merge_until_new_head(self, git, ancestor, conflicts, api, run, report):
        sync.sync("repo", "zen3", "new-upstream", [pr()], False)
        api.assert_any_call("pulls/1/update-branch", "PUT", {"expected_head_sha": "manual-fix-sha"})
        run.assert_not_called()

    @patch.object(sync, "report")
    @patch.object(sync, "api")
    @patch.object(sync, "conflicts", return_value=[])
    @patch.object(sync, "ancestor", return_value=False)
    @patch.object(sync, "git", return_value="sha")
    def test_dry_run_never_calls_mutating_api(self, git, ancestor, conflicts, api, report):
        sync.sync("repo", "main", "upstream", [], True)
        api.assert_not_called()

    @patch.object(sync, "report")
    @patch.object(sync, "run")
    @patch.object(sync, "api", side_effect=[{"protected": True}, RuntimeError("head changed")])
    @patch.object(sync, "conflicts", return_value=[])
    @patch.object(sync, "ancestor", return_value=False)
    @patch.object(sync, "git", return_value="old-head")
    def test_concurrent_push_stops_auto_merge(self, git, ancestor, conflicts, api, run, report):
        with self.assertRaises(RuntimeError):
            sync.sync("repo", "zen3", "upstream", [pr()], False)
        run.assert_not_called()


class ReadmeSyncTests(unittest.TestCase):
    def setUp(self):
        self.pr = pr()
        self.snapshot = "a" * 40
        self.pr["body"] += f"\nMerge skuza-oss/vodka commit `{self.snapshot}` into `zen3`."

    @patch.object(sync, "report")
    @patch.object(sync, "run")
    @patch.object(sync, "readme_updates", return_value={"README.md": "updated source version\n"})
    @patch.object(sync, "release_info", return_value=("0.7.1", "Title", "anchor"))
    @patch.object(sync, "ancestor", return_value=True)
    def test_doc_commit_is_atomic_and_keeps_snapshot_and_manual_head(self, ancestor, info, updates, run, report):
        run.return_value = json.dumps({"data": {"createCommitOnBranch": {"commit": {"oid": "new-head"}}}})
        self.assertEqual(sync.refresh_readmes("repo", "zen3", "manual-fix", self.pr), "new-head")
        ancestor.assert_called_once_with("repo", self.snapshot, "manual-fix")
        self.assertEqual(updates.call_args.args[1:], ("zen3", self.snapshot))
        payload = json.loads(run.call_args.kwargs["data"])["variables"]["input"]
        self.assertEqual(payload["expectedHeadOid"], "manual-fix")
        self.assertEqual(payload["branch"], {"repositoryNameWithOwner": sync.REPO,
                                          "branchName": self.pr["head"]["ref"]})
        self.assertEqual(payload["fileChanges"], {"additions": [{"path": "README.md", "contents":
            base64.b64encode(b"updated source version\n").decode()}]})
        self.assertNotIn("author", payload)
        self.assertNotIn("committer", payload)

    @patch.object(sync, "run")
    @patch.object(sync, "readme_updates", return_value={})
    @patch.object(sync, "release_info", return_value=("0.7.1", "Title", "anchor"))
    @patch.object(sync, "ancestor", return_value=True)
    def test_current_readmes_do_not_create_a_commit(self, ancestor, info, updates, run):
        self.assertEqual(sync.refresh_readmes("repo", "zen3", "head", self.pr), "head")
        run.assert_not_called()

    @patch.object(sync, "run")
    @patch.object(sync, "ancestor", return_value=False)
    def test_snapshot_must_be_included_in_pr(self, ancestor, run):
        with self.assertRaisesRegex(RuntimeError, "included upstream snapshot"):
            sync.refresh_readmes("repo", "zen3", "head", self.pr)
        run.assert_not_called()

    @patch.object(sync, "run")
    @patch.object(sync, "release_info", side_effect=[("0.8.0", "", ""), ("0.7.1", "", "")])
    @patch.object(sync, "ancestor", return_value=True)
    def test_snapshot_version_cannot_be_replaced_with_newest_upstream(self, ancestor, info, run):
        with self.assertRaisesRegex(RuntimeError, "fixed upstream snapshot"):
            sync.refresh_readmes("repo", "zen3", "head", self.pr)
        run.assert_not_called()

    @patch.object(sync, "run", return_value='{"errors":[{"message":"head changed"}]}')
    @patch.object(sync, "readme_updates", return_value={"README.md": "changed"})
    @patch.object(sync, "release_info", return_value=("0.7.1", "", ""))
    @patch.object(sync, "ancestor", return_value=True)
    def test_concurrent_push_rejects_the_readme_commit(self, ancestor, info, updates, run):
        with self.assertRaisesRegex(RuntimeError, "head changed"):
            sync.refresh_readmes("repo", "zen3", "old-head", self.pr)

    @patch.object(sync, "report")
    @patch.object(sync, "api", return_value={"protected": True})
    @patch.object(sync, "run")
    @patch.object(sync, "refresh_readmes", return_value="docs-head")
    @patch.object(sync, "conflicts", return_value=[])
    @patch.object(sync, "ancestor", return_value=True)
    @patch.object(sync, "git", return_value="manual-head")
    def test_auto_merge_matches_the_updated_documentation_head(self, git, ancestor, conflicts, refresh, run, api, report):
        sync.sync("repo", "zen3", "newer-upstream", [self.pr], False)
        refresh.assert_called_once_with("repo", "zen3", "manual-head", self.pr)
        run.assert_called_once_with("gh", "pr", "merge", "1", "--repo", sync.REPO,
                                    "--auto", "--merge", "--match-head-commit", "docs-head")

    @patch.object(sync, "report")
    @patch.object(sync, "api", return_value={"protected": True})
    @patch.object(sync, "run")
    @patch.object(sync, "refresh_readmes", side_effect=RuntimeError("head changed"))
    @patch.object(sync, "conflicts", return_value=[])
    @patch.object(sync, "ancestor", return_value=True)
    @patch.object(sync, "git", return_value="old-head")
    def test_rejected_doc_commit_never_enables_auto_merge(self, git, ancestor, conflicts, refresh, run, api, report):
        with self.assertRaisesRegex(RuntimeError, "head changed"):
            sync.sync("repo", "zen3", "newer-upstream", [self.pr], False)
        run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
