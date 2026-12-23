"""自动归档的隔离 Git 回归；远端均为临时本地裸仓库，不访问网络。"""
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
sys.dont_write_bytecode = True
import tempfile
import unittest

SCRIPT = Path(__file__).with_name('auto-version.py').resolve()


class AutoVersionTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix='lineto-version-')
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name) / 'work'
        self.remote = Path(self.temp.name) / 'remote.git'
        self.root.mkdir()
        self.git('init', '-b', 'fix/test')
        self.git('config', 'user.name', 'Local Test')
        self.git('config', 'user.email', 'test@example.invalid')
        self.git('config', 'commit.gpgsign', 'false')
        self.git('config', 'core.autocrlf', 'false')
        self.git('config', 'core.hooksPath', '.git/hooks')
        (self.root / 'scripts').mkdir()
        (self.root / 'scripts/check-all.sh').write_text(
            '#!/bin/sh\nprintf "%s\\n" "$@" > .check-all-args\nexit 0\n', encoding='utf-8')
        self.change('initial', 'baseline')
        self.git('add', '.')
        self.git('commit', '-m', 'baseline')
        self.base = self.git('rev-parse', 'HEAD').strip()
        subprocess.run(['git', 'init', '--bare', str(self.remote)], check=True, capture_output=True)
        self.git('remote', 'add', 'origin', str(self.remote))
        spec = importlib.util.spec_from_file_location('auto_version', SCRIPT)
        self.module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.module)
        self.auto = self.module.Automation(self.root)
        self.auto.initialize()
        hook = self.root / '.git/hooks/post-commit'
        command = f'#!/bin/sh\n"{Path(sys.executable).as_posix()}" "{SCRIPT.as_posix()}" after-commit\n'
        hook.write_text(command, encoding='utf-8')
        hook.chmod(0o755)

    def git(self, *args):
        return subprocess.run(['git', *args], cwd=self.root, check=True, capture_output=True, text=True).stdout

    def change(self, name, content):
        (self.root / name).write_text(content, encoding='utf-8')

    def finish(self, name):
        self.change(name, name)
        self.auto.prepare('test: ' + name, [name])
        self.auto.complete()
        return self.git('rev-parse', 'HEAD').strip()

    def remote_head(self):
        return self.git('ls-remote', 'origin', 'refs/heads/fix/test').split()

    def gate_args(self):
        return (self.root / '.check-all-args').read_text(encoding='utf-8').splitlines()

    def test_push_only_every_second_commit_and_reset_after_success(self):
        first = self.finish('one')
        self.assertNotEqual(first, self.base)
        self.assertEqual(self.remote_head(), [])
        self.assertEqual(self.auto.sync_receipt(first)['status'], 'deferred')
        second = self.finish('two')
        self.assertEqual(self.remote_head()[0], second)
        self.assertEqual(self.git('rev-parse', '@{upstream}').strip(), second)
        self.assertEqual(self.auto.sync_receipt(first), {})
        self.assertEqual(self.auto.sync_receipt(second)['remote_head'], second)
        self.assertEqual(self.auto.sync_receipt(second)['pending'], 0)
        self.finish('three')
        self.assertEqual(self.remote_head()[0], second)
        fourth = self.finish('four')
        self.assertEqual(self.remote_head()[0], fourth)

    def test_failed_push_retains_count_and_retry_pushes_same_head(self):
        self.finish('one')
        reject = self.remote / 'hooks/pre-receive'
        reject.write_text('#!/bin/sh\nexit 1\n')
        reject.chmod(0o755)
        with self.assertRaises(RuntimeError):
            self.finish('two')
        self.assertEqual(self.auto.pending(), 2)
        self.assertEqual(self.remote_head(), [])
        head = self.git('rev-parse', 'HEAD').strip()
        self.assertEqual(self.auto.sync_receipt(head)['status'], 'unverified')
        reject.unlink()
        self.auto.after_commit()
        self.assertEqual(self.auto.sync_receipt(head)['status'], 'verified')
        self.assertEqual(self.auto.pending(), 0)
        self.assertEqual(self.remote_head()[0], self.git('rev-parse', 'HEAD').strip())

    def test_readback_uses_configured_push_origin(self):
        other = self.remote.with_name('fetch.git')
        subprocess.run(['git', 'init', '--bare', str(other)], check=True, capture_output=True)
        self.git('remote', 'set-url', '--push', 'origin', str(self.remote))
        self.git('remote', 'set-url', 'origin', str(other))
        self.finish('one')
        head = self.finish('two')
        self.assertEqual(self.remote_head(), [])
        self.assertEqual(self.auto.sync_receipt(head)['remote_head'], head)

    def test_multiple_push_destinations_block_push_and_keep_pending_commits(self):
        other = self.remote.with_name('extra.git')
        subprocess.run(['git', 'init', '--bare', str(other)], check=True, capture_output=True)
        self.finish('one')
        self.git('remote', 'set-url', '--push', 'origin', str(self.remote))
        self.git('remote', 'set-url', '--add', '--push', 'origin', str(other))
        with self.assertRaisesRegex(RuntimeError, '本地提交已成功，但推送未确认'):
            self.finish('two')
        with self.assertRaisesRegex(RuntimeError, '有且仅有一个推送地址'):
            self.auto.after_commit()
        head = self.git('rev-parse', 'HEAD').strip()
        self.assertEqual(self.auto.pending(), 2)
        self.assertEqual(self.auto.sync_receipt(head)['status'], 'unverified')
        self.assertEqual(self.git('ls-remote', str(self.remote)).split(), [])
        self.assertEqual(self.git('ls-remote', str(other)).split(), [])
        self.git('remote', 'set-url', '--delete', '--push', 'origin', 'extra[.]git$')
        self.auto.after_commit()
        self.assertEqual(self.auto.sync_receipt(head)['status'], 'verified')
        self.assertEqual(self.remote_head()[0], head)
        self.assertEqual(self.git('ls-remote', str(other)).split(), [])

    def test_never_stages_unlisted_files_or_existing_index(self):
        self.change('unrelated', 'keep private')
        self.finish('one')
        self.assertNotIn('unrelated', self.git('show', '--name-only', '--format=', 'HEAD'))
        self.git('add', 'unrelated')
        with self.assertRaises(RuntimeError):
            self.auto.prepare('test: refuse', ['one'])
        self.assertEqual(self.git('diff', '--cached', '--name-only').strip(), 'unrelated')

    def test_refuses_private_and_temporary_paths(self):
        for name in ['.env', 'credentials.json', 'tmp_probe.py', 'debug_trace.log', '.claude/settings.local.json']:
            with self.subTest(name=name), self.assertRaises(RuntimeError):
                self.auto.prepare('test: refuse', [name])

    def test_changed_ready_file_and_failed_gate_never_commit(self):
        self.change('one', 'before')
        self.auto.prepare('test: one', ['one'])
        self.change('one', 'after')
        with self.assertRaises(RuntimeError):
            self.auto.complete()
        self.assertEqual(self.git('rev-parse', 'HEAD').strip(), self.base)
        self.assertEqual(self.git('diff', '--cached', '--name-only'), '')
        self.auto.prepare('test: one', ['one'])
        (self.root / 'scripts/check-all.sh').write_text('#!/bin/sh\nexit 1\n')
        with self.assertRaises(RuntimeError):
            self.auto.complete()
        self.assertEqual(self.git('rev-parse', 'HEAD').strip(), self.base)

    def test_gate_receives_explicit_files_and_optional_full_flag(self):
        self.change('one', 'one')
        self.auto.prepare('test: scoped', ['one'])
        self.auto.complete()
        self.assertEqual(self.gate_args(), ['one'])
        self.change('two', 'two')
        default_message = self.git('log', '-1', '--format=%B')
        self.assertNotIn('Co-Authored-By:', default_message)
        self.auto.prepare('test: full', ['two'], full=True, co_author='Contributor <test@example.invalid>')
        self.auto.complete()
        self.assertEqual(self.gate_args(), ['--full', 'two'])
        self.assertIn('Co-Authored-By: Contributor <test@example.invalid>', self.git('log', '-1', '--format=%B'))

    def test_remote_change_blocks_push_without_losing_pending_commits(self):
        self.finish('one')
        self.git('remote', 'set-url', 'origin', str(self.remote) + '.other')
        with self.assertRaises(RuntimeError):
            self.finish('two')
        self.assertEqual(self.auto.pending(), 2)
        self.git('remote', 'set-url', 'origin', str(self.remote))
        self.auto.after_commit()
        self.assertEqual(self.auto.pending(), 0)

    def test_cli_and_stop_hook_leave_unfinished_work_untouched(self):
        self.change('unfinished', 'not approved')
        command = [sys.executable, '-I', str(SCRIPT)]
        result = subprocess.run(command + ['hook'], cwd=self.root, input='{}',
                                capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout), {})
        self.assertEqual(self.git('rev-parse', 'HEAD').strip(), self.base)
        self.change('approved', 'ready')
        result = subprocess.run(command + ['finish', 'approved', '--message', 'test: CLI'],
                                cwd=self.root, capture_output=True, text=True, encoding='utf-8')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.git('show', '--name-only', '--format=', 'HEAD').strip(), 'approved')
        self.assertIn('unfinished', self.git('status', '--porcelain'))

    def test_stop_hook_reports_failure_and_does_not_recurse(self):
        self.change('approved', 'ready')
        self.auto.prepare('test: ready', ['approved'])
        self.change('approved', 'changed after review')
        for active in (False, True):
            result = subprocess.run([sys.executable, '-I', str(SCRIPT), 'hook'],
                                    cwd=self.root, input=json.dumps({'stop_hook_active': active}),
                                    capture_output=True, text=True, encoding='utf-8')
            self.assertEqual(result.returncode, 0, result.stderr)
            response = json.loads(result.stdout)
            self.assertIn('systemMessage', response)
            self.assertEqual(response.get('decision'), None if active else 'block')
        self.assertEqual(self.git('rev-parse', 'HEAD').strip(), self.base)


if __name__ == '__main__':
    unittest.main()
