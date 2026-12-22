"""非激活桌面诊断：核对二进制身份、进程日志和本次 PID 的响应窗口，不终止进程。"""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time


DEFAULT_TIMEOUT = 12.0


def window_for_pid(pid):
    if os.name != 'nt':
        return None
    import ctypes
    from ctypes import wintypes as wt
    user = ctypes.WinDLL('user32', use_last_error=True)
    user.GetWindowThreadProcessId.argtypes = [wt.HWND, ctypes.POINTER(wt.DWORD)]
    user.IsWindowVisible.argtypes = [wt.HWND]
    user.IsHungAppWindow.argtypes = [wt.HWND]
    user.GetWindowTextLengthW.argtypes = [wt.HWND]
    user.GetWindowTextW.argtypes = [wt.HWND, wt.LPWSTR, ctypes.c_int]
    user.GetClientRect.argtypes = [wt.HWND, ctypes.POINTER(wt.RECT)]
    found = []
    callback_type = ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)

    @callback_type
    def visit(hwnd, _):
        owner = wt.DWORD()
        user.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if owner.value != pid or not user.IsWindowVisible(hwnd):
            return True
        rect = wt.RECT()
        if not user.GetClientRect(hwnd, ctypes.byref(rect)) or rect.right <= 0 or rect.bottom <= 0:
            return True
        text = ctypes.create_unicode_buffer(user.GetWindowTextLengthW(hwnd) + 1)
        user.GetWindowTextW(hwnd, text, len(text))
        if not text.value or user.IsHungAppWindow(hwnd):
            return True
        found.append({'hwnd': int(hwnd), 'pid': pid, 'title': text.value, 'responding': True,
                      'client_size': [rect.right, rect.bottom]})
        return False

    user.EnumWindows.argtypes = [callback_type, wt.LPARAM]
    user.EnumWindows(visit, 0)
    return found[0] if found else None


def process_path(pid):
    if os.name != 'nt':
        return None
    import ctypes
    from ctypes import wintypes as wt
    kernel = ctypes.WinDLL('kernel32', use_last_error=True)
    kernel.OpenProcess.argtypes = [wt.DWORD, wt.BOOL, wt.DWORD]
    kernel.OpenProcess.restype = wt.HANDLE
    kernel.QueryFullProcessImageNameW.argtypes = [wt.HANDLE, wt.DWORD, wt.LPWSTR, ctypes.POINTER(wt.DWORD)]
    kernel.CloseHandle.argtypes = [wt.HANDLE]
    handle = kernel.OpenProcess(0x1000, False, pid)
    if not handle:
        return None
    try:
        buffer = ctypes.create_unicode_buffer(32768)
        length = wt.DWORD(len(buffer))
        return buffer.value if kernel.QueryFullProcessImageNameW(handle, 0, buffer, ctypes.byref(length)) else None
    finally:
        kernel.CloseHandle(handle)


class ProbeResult(dict):
    """JSON 报告之外保留本次 Popen 所有权，供测试显式清理自己的进程。"""
    process = None


def probe(exe, args, folder, timeout=DEFAULT_TIMEOUT, query_window=None):
    exe = Path(exe).resolve()
    folder = Path(folder).resolve()
    folder.mkdir(parents=True, exist_ok=True)
    log = folder / 'startup.log'
    # 探针的子进程输出；应用正式日志写入同目录 logs/，不混入 startup.log。
    log_dir = folder / 'logs'
    result = ProbeResult(exe=str(exe), started_at=datetime.now(timezone.utc).isoformat(), log=str(log),
                         log_dir=str(log_dir))
    if not exe.is_file():
        return dict(result, status='missing_executable')
    result['sha256'] = hashlib.sha256(exe.read_bytes()).hexdigest()
    options = {}
    if os.name == 'nt':
        startup = subprocess.STARTUPINFO()
        startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        startup.wShowWindow = 4  # SW_SHOWNOACTIVATE: no keyboard/mouse takeover.
        options.update(startupinfo=startup, creationflags=subprocess.CREATE_NO_WINDOW)
    try:
        env = dict(os.environ)
        env['LINETO_LOG_DIR'] = str(log_dir)
        with log.open('wb') as output:
            process = subprocess.Popen([str(exe), *args], cwd=exe.parent, stdin=subprocess.DEVNULL,
                                       stdout=output, stderr=subprocess.STDOUT, env=env, **options)
    except OSError as error:
        return dict(result, status='launch_error', error=str(error))
    result.process = process
    result['pid'] = process.pid
    result['process_path'] = process_path(process.pid)
    if result['process_path'] and os.path.normcase(str(exe)) != os.path.normcase(result['process_path']):
        return dict(result, status='identity_mismatch', exit_code=process.poll())
    query_window = query_window or window_for_pid
    deadline = time.monotonic() + timeout
    while True:
        code = process.poll()
        result['exit_code'] = code
        if code is not None:
            result['status'] = 'exited'
            break
        window = query_window(process.pid)
        if window and window.get('pid') == process.pid and window.get('responding'):
            result.update(status='ready', window=window)
            break
        if time.monotonic() >= deadline:
            result['status'] = 'not_ready'
            break
        time.sleep(0.1)
    result['log_tail'] = log.read_text(encoding='utf-8', errors='replace')[-4000:]
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--exe', type=Path)
    parser.add_argument('--release', action='store_true')
    parser.add_argument('--arg', action='append', default=[])
    parser.add_argument('--timeout', type=float, default=DEFAULT_TIMEOUT)
    args = parser.parse_args()
    if not 0 < args.timeout <= 120:
        parser.error('--timeout must be > 0 and <= 120')
    root = Path(__file__).resolve().parent.parent
    exe = args.exe or root / 'target' / ('release' if args.release else 'debug') / ('lineto.exe' if os.name == 'nt' else 'lineto')
    folder = Path(tempfile.mkdtemp(prefix='lineto-desktop-'))
    result = probe(exe, args.arg, folder, args.timeout)
    report = folder / 'report.json'
    result['report'] = str(report)
    report.write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding='utf-8')
    print(json.dumps(result, ensure_ascii=False, indent=2))
    return 0 if result['status'] == 'ready' else 1


if __name__ == '__main__':
    raise SystemExit(main())
