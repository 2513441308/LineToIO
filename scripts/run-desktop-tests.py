"""诊断入口的真实子进程测试；只清理测试自己创建的进程。"""
import importlib.util
from pathlib import Path
import sys
import tempfile
import unittest

sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location('desktop', Path(__file__).with_name('run-desktop.py'))
desktop = importlib.util.module_from_spec(spec)
spec.loader.exec_module(desktop)


class DesktopTests(unittest.TestCase):
    def run_probe(self, code, windows=lambda pid: None, timeout=0.3):
        folder = tempfile.TemporaryDirectory(prefix='lineto-diagnostic-test-')
        self.addCleanup(folder.cleanup)
        result = desktop.probe(Path(sys.executable), ['-I', '-c', code], Path(folder.name), timeout, windows)
        pid = result.get('pid')
        if result['status'] in ('not_ready', 'ready') and pid:
            self.addCleanup(self.stop_owned_process, result.process)
        return result

    @staticmethod
    def stop_owned_process(process):
        if process.poll() is None:
            process.terminate()
        process.wait(timeout=5)

    def test_early_nonzero_exit_keeps_real_code_and_stderr(self):
        result = self.run_probe('import sys; print("diagnostic marker",file=sys.stderr);sys.exit(7)', timeout=3)
        self.assertEqual(result['status'], 'exited')
        self.assertEqual(result['exit_code'], 7)
        self.assertIn('diagnostic marker', result['log_tail'])

    def test_successful_process_exit_is_not_window_readiness(self):
        result = self.run_probe('pass', timeout=3)
        self.assertEqual(result['status'], 'exited')
        self.assertEqual(result['exit_code'], 0)

    def test_living_without_window_is_not_success_and_is_not_killed(self):
        result = self.run_probe('import time;time.sleep(30)')
        self.assertEqual(result['status'], 'not_ready')
        self.assertIsNone(result['exit_code'])
        self.assertIn('sha256', result)
        self.assertTrue(Path(result['exe']).is_absolute())
        self.assertEqual(len(result['sha256']), 64)

    def test_ready_requires_window_query_evidence(self):
        result = self.run_probe('import time;time.sleep(30)', lambda pid: {'hwnd': 123, 'pid': pid, 'title': 'test', 'responding': True})
        self.assertEqual(result['status'], 'ready')
        self.assertEqual(result['window']['pid'], result['pid'])

    def test_missing_exe_is_explicit_without_launching(self):
        with tempfile.TemporaryDirectory(prefix='lineto-diagnostic-test-') as folder:
            result = desktop.probe(Path(folder)/'missing.exe', [], Path(folder), 0.1)
            self.assertEqual(result['status'], 'missing_executable')
            self.assertNotIn('pid', result)


if __name__ == '__main__':
    unittest.main()
