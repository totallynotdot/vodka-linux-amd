import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).parents[1]))
import readme_versions as versions

SHA = 'a' * 40
NEXT_SHA = 'b' * 40
HISTORY = '\nBenchmark v0.6.3; download vodka-v0.6.1-linux-amd-zen3.tar.gz; FSR 4.1.1.\n'


def files(version='0.7.1'):
    return {
        'launcher/package.json': json.dumps({'version': version}),
        'launcher/src-tauri/tauri.conf.json': json.dumps({'version': version}),
        'launcher/src-tauri/Cargo.toml': f'[package]\nversion = "{version}"\n',
        'CHANGELOG.md': f'# Changelog\n\n## {version} - Particle fix, Linux & shaders\n',
        **{path: f'# Branch-specific heading\n\n{versions.START}\n{versions.END}\n{HISTORY}'
           for path in versions.READMES},
    }


class VersionTests(unittest.TestCase):
    def test_bump_updates_all_readmes_and_preserves_history_and_branch_text(self):
        data = files()
        data.update(versions.updates(data.__getitem__, 'zen3', SHA))
        self.assertEqual(versions.updates(data.__getitem__, 'zen3'), {})
        newer = files('0.8.0')
        data.update({k: v for k, v in newer.items() if k not in versions.READMES})
        changed = versions.updates(data.__getitem__, 'zen3', NEXT_SHA)
        self.assertEqual(set(changed), set(versions.READMES))
        for text in changed.values():
            self.assertIn('Current source on `zen3`: VODKA v0.8.0', text)
            self.assertIn(NEXT_SHA, text)
            self.assertNotIn(SHA, text)
            self.assertTrue(text.startswith('# Branch-specific heading\n'))
            self.assertTrue(text.endswith(HISTORY))
            self.assertNotIn('`main`', text)
        self.assertIn('../CHANGELOG.md#080---particle-fix-linux--shaders', changed['linux/README.md'])

    def test_branch_status_is_independent(self):
        data = files()
        for branch in ['main', 'zen3']:
            result = versions.updates(data.__getitem__, branch, SHA)['README.md']
            self.assertIn(f'Current source on `{branch}`', result)
            self.assertNotIn('Both `main` and `zen3`', result)

    def test_manifest_mismatch_and_missing_changelog_fail(self):
        for path, content in [('launcher/package.json', '{"version":"0.7.0"}'),
                              ('CHANGELOG.md', '# Changelog\n## 0.7.0 - Old\n')]:
            data = files()
            data[path] = content
            with self.assertRaises(ValueError):
                versions.updates(data.__getitem__, 'main', SHA)

    def test_missing_duplicate_and_reversed_markers_fail_without_guessing(self):
        for text in ['# no markers', versions.END + versions.START,
                     versions.START + versions.START + versions.END]:
            data = files()
            data['README.md'] = text
            with self.assertRaisesRegex(ValueError, 'source-version block'):
                versions.updates(data.__getitem__, 'main', SHA)

    def test_invalid_snapshot_and_unknown_branch_fail(self):
        for branch, snapshot in [('main', 'abc'), ('dev', SHA), ('main', 'x' * 40)]:
            with self.assertRaises(ValueError):
                versions.updates(files().__getitem__, branch, snapshot)

    def test_ci_check_fails_on_drift_without_writing(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for path, text in files().items():
                target = root / path
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_text(text)
            command = [sys.executable, str(Path(versions.__file__)), '--root', tmp,
                       '--branch', 'main', '--upstream', SHA]
            result = subprocess.run([*command, '--check'], capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('Stale README', result.stderr)
            self.assertEqual((root / 'README.md').read_text(), files()['README.md'])
            subprocess.run(command, check=True, capture_output=True)
            subprocess.run([*command, '--check'], check=True, capture_output=True)
            (root / 'README-LINUX-AMD.md').write_text(files()['README-LINUX-AMD.md'])
            result = subprocess.run([*command, '--check'], capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('README-LINUX-AMD.md', result.stderr)


if __name__ == '__main__':
    unittest.main()
