"""显式验收清单自动提交；默认只跑受影响包测试，默认每两次成功提交推送当前功能分支；lineto.local-only 可在当前仓库关闭推送。仅使用标准库。"""
import argparse
import hashlib
import json
import os
import re
from pathlib import Path
import shutil
import subprocess
import sys
from urllib.parse import quote

if hasattr(sys.stdout, 'reconfigure'):
    sys.stdout.reconfigure(encoding='utf-8', errors='replace')
    sys.stderr.reconfigure(encoding='utf-8', errors='replace')


class GitCommandError(RuntimeError):
    def __init__(self, result):
        super().__init__(result.stderr.strip() or result.stdout.strip() or 'git command failed')
        self.returncode = result.returncode


def github_remote_tip(target, ref):
    """仅对明确的 GitHub HTTPS 仓库，通过只读 API 查询完整分支引用。"""
    match = re.fullmatch(r'https://github\.com/([\w-]+/[\w.-]+?)(?:\.git)?/?', target, re.ASCII)
    if not match or not ref.startswith('refs/heads/'):
        raise RuntimeError('目标不是可用 GitHub API 核对的 HTTPS 分支')
    endpoint = 'repos/' + match[1] + '/git/ref/' + quote(ref.removeprefix('refs/'), safe='/')
    try:
        result = subprocess.run(
            ['gh', 'api', '--hostname', 'github.com', '--method', 'GET', endpoint, '--jq', '.object.sha'],
            capture_output=True, text=True, encoding='utf-8', errors='replace', timeout=15,
            env=dict(os.environ, GH_PROMPT_DISABLED='1'),
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        raise RuntimeError('GitHub API 无法运行或查询超时') from error
    tip = result.stdout.strip()
    if result.returncode or not re.fullmatch(r'[a-f0-9]{40}|[a-f0-9]{64}', tip):
        raise RuntimeError('GitHub API 未返回可用的分支提交号')
    return tip

def find_bash():
    """在 Windows/PowerShell 环境中也能找到 Git Bash。"""
    found = shutil.which('bash')
    if found:
        return found
    roots = []
    git = shutil.which('git')
    if git:
        roots.extend(Path(git).resolve().parents)
    if os.name == 'nt':
        roots.append(Path(os.environ.get('ProgramFiles', r'C:\Program Files')) / 'Git')
    for root in roots:
        for relative in ('bin/bash.exe', 'usr/bin/bash.exe'):
            candidate = root / relative
            if candidate.is_file():
                return str(candidate)
    return 'bash'


class Automation:
    def __init__(self, root):
        self.root = Path(root).resolve()
        self.branch = self.git('symbolic-ref', '--quiet', '--short', 'HEAD').strip()
        if self.branch in ('main', 'master'):
            raise RuntimeError('自动归档必须在功能分支执行，不直接提交主分支')
        gitdir = Path(self.git('rev-parse', '--git-path', 'lineto-version').strip())
        self.folder = gitdir if gitdir.is_absolute() else self.root / gitdir
        self.folder.mkdir(parents=True, exist_ok=True)
        key = hashlib.sha256(self.branch.encode()).hexdigest()[:16]
        self.state = self.folder / (key + '.json')
        self.ready = self.folder / (key + '-ready.json')
        self.receipt = self.folder / (key + '-sync.json')

    def git(self, *args):
        p = subprocess.run(['git', *args], cwd=self.root, capture_output=True, text=True, encoding='utf-8', errors='replace')
        if p.returncode:
            raise GitCommandError(p)
        return p.stdout

    @staticmethod
    def save(path, data):
        temp = path.with_suffix('.new')
        temp.write_text(json.dumps(data, ensure_ascii=False, indent=2), encoding='utf-8')
        os.replace(temp, path)

    def initialize(self):
        if not self.state.exists():
            self.save(self.state, {'base': self.git('rev-parse', 'HEAD').strip(),
                                   'remote': self.push_url()})

    def push_url(self):
        urls = self.git('remote', 'get-url', '--push', '--all', 'origin').splitlines()
        if len(urls) != 1 or not urls[0].strip():
            raise RuntimeError('origin 需要有且仅有一个推送地址，暂停自动推送；计数未清零')
        return urls[0]

    def pending(self):
        state = json.loads(self.state.read_text(encoding='utf-8'))
        self.git('merge-base', '--is-ancestor', state['base'], 'HEAD')
        return int(self.git('rev-list', '--count', state['base'] + '..HEAD').strip())

    def sync_receipt(self, head):
        if not self.receipt.exists():
            return {}
        receipt = json.loads(self.receipt.read_text(encoding='utf-8'))
        if receipt.get('head') == head and receipt.get('branch') == self.branch:
            return receipt
        return {}

    def local_only(self):
        return self.git('config', '--local', '--type=bool', '--default=false',
                        '--get', 'lineto.local-only').strip() == 'true'

    def after_commit(self):
        if not self.state.exists():
            raise RuntimeError('先运行 auto-version.py init，不能推测历史计数起点')
        head = self.git('rev-parse', 'HEAD').strip()
        count = self.pending()
        report = {'branch': self.branch, 'head': head, 'pending': count, 'status': 'unverified'}
        if self.local_only():
            self.save(self.receipt, dict(report, status='local-only'))
            print(f'自动同步：仅本地提交，累计 {count} 次；未访问远端')
            return
        if count < 2:
            previous = self.sync_receipt(head)
            if previous.get('status') == 'verified' and count == 0:
                return
            self.save(self.receipt, dict(report, status='deferred'))
            print(f'自动同步：当前累计 {count}/2 次提交，暂不推送')
            return
        self.save(self.receipt, report)
        state = json.loads(self.state.read_text(encoding='utf-8'))
        actual = self.push_url()
        if actual != state['remote']:
            raise RuntimeError('origin 推送地址已变化，暂停自动推送；计数未清零')
        # 确认查询使用实际推送地址，避免拉取地址不同时读到另一个仓库。
        if self.git('ls-remote', '--get-url', actual).strip() != actual:
            raise RuntimeError('远端查询地址被重写，无法核对推送目标；计数未清零')
        ref = 'refs/heads/' + self.branch
        if self.git('symbolic-ref', '--quiet', '--short', 'HEAD').strip() != self.branch \
                or self.git('rev-parse', 'HEAD').strip() != head:
            raise RuntimeError('分支或 HEAD 已变化，暂停自动推送；计数未清零')
        self.git('push', '--set-upstream', 'origin', ref + ':' + ref)
        try:
            remote = self.git('ls-remote', '--exit-code', '--refs', '--', actual, ref).split()
        except GitCommandError as error:
            if error.returncode in (2, 130, -2):
                raise
            try:
                remote = [github_remote_tip(actual, ref), ref]
            except RuntimeError as fallback:
                raise RuntimeError(f'远端核对失败：{error}；备用查询：{fallback}') from fallback
        if remote != [head, ref]:
            raise RuntimeError('推送后远端提交号不一致，计数未清零')
        if (self.git('symbolic-ref', '--quiet', '--short', 'HEAD').strip() != self.branch
                or self.git('rev-parse', 'HEAD').strip() != head or self.push_url() != actual):
            raise RuntimeError('分支、提交号或推送地址已变化，计数未清零')
        state['base'] = head
        self.save(self.state, state)
        self.save(self.receipt, dict(report, status='verified', pending=0, remote_head=head))
        print(f'自动同步：已核实 origin/{self.branch} = {head}，计数清零')

    def ensure_index_empty(self):
        if self.git('diff', '--cached', '--name-only', '-z'):
            raise RuntimeError('暂存区已有内容，拒绝混入或覆盖，请先核对归属')

    def validate_path(self, name):
        p = Path(name)
        parts = p.as_posix().lower().split('/')
        forbidden = any(x.startswith(('.env', 'tmp_', 'test_', 'debug_')) or x in
                        ('.git', 'target', 'exports', 'credentials.json', 'settings.local.json') for x in parts)
        if p.is_absolute() or '..' in parts or forbidden or p.suffix.lower() in ('.exe', '.pdb', '.log', '.pem', '.key'):
            raise RuntimeError('拒绝自动提交私有、临时或非明确相对路径：' + name)
        resolved = (self.root / p).resolve()
        if not resolved.is_relative_to(self.root) or (self.root / p).is_symlink():
            raise RuntimeError('拒绝仓库外路径或符号链接：' + name)
        return p.as_posix()

    def fingerprint(self, name):
        if not (self.root / name).exists():
            self.git('ls-files', '--error-unmatch', '--', name)
            return None
        return self.git('hash-object', '--path=' + name, '--', name).strip()

    def prepare(self, message, files, full=False, co_author=None):
        self.ensure_index_empty()
        if not message.strip() or not files:
            raise RuntimeError('需要提交说明和明确文件清单')
        if co_author is not None and not re.fullmatch(r'[^<>\r\n]+ <[^<>\s]+>', co_author):
            raise RuntimeError('共同作者需使用“名字 <邮箱>”格式')
        self.initialize()
        names = [self.validate_path(name) for name in files]
        self.save(self.ready, {'head': self.git('rev-parse', 'HEAD').strip(), 'message': message,
                               'files': {name: self.fingerprint(name) for name in names},
                               'full': bool(full), 'co_author': co_author})

    def complete(self):
        if not self.ready.exists():
            return
        ready = json.loads(self.ready.read_text(encoding='utf-8'))
        def validate():
            self.ensure_index_empty()
            if self.git('rev-parse', 'HEAD').strip() != ready['head']:
                raise RuntimeError('HEAD 已变化，需要重新审查完成清单')
            for name, oid in ready['files'].items():
                self.validate_path(name)
                if self.fingerprint(name) != oid:
                    raise RuntimeError('验收清单建立后文件已变化：' + name)
        validate()
        command = [find_bash(), 'scripts/check-all.sh']
        if ready.get('full'):
            command.append('--full')
        command.extend(ready['files'].keys())
        try:
            subprocess.run(command, cwd=self.root, check=True)
        except subprocess.CalledProcessError as error:
            raise RuntimeError('项目门禁失败，未提交') from error
        validate()
        self.git('add', '--', *ready['files'])
        staged = self.git('diff', '--cached', '--name-only', '-z').strip('\0').split('\0')
        if staged == ['']:
            self.ready.unlink()
            return
        if not set(staged).issubset(ready['files']):
            raise RuntimeError('暂存区出现清单外文件，停止提交')
        for name in staged:
            if ready['files'][name] is not None and self.git('rev-parse', ':' + name).strip() != ready['files'][name]:
                raise RuntimeError('暂存内容与已验收内容不同：' + name)
        message = ready['message'].rstrip()
        if co_author := ready.get('co_author'):
            message += '\n\nCo-Authored-By: ' + co_author
        local_only = self.local_only()
        print(self.git('commit', '-m', message))
        self.ready.unlink()
        # Git 不传播 post-commit 的失败状态，必须独立核对尚待推送的数量。
        if local_only:
            head = self.git('rev-parse', 'HEAD').strip()
            if self.sync_receipt(head).get('status') != 'local-only':
                raise RuntimeError('本地提交已成功，但缺少仅本地回执；请检查 post-commit 钩子')
        elif self.pending() >= 2:
            raise RuntimeError('本地提交已成功，但推送未确认；计数保留，执行 after-commit 重试')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action', choices=['init', 'prepare', 'finish', 'complete', 'after-commit', 'sync-receipt', 'hook', 'github-remote-tip'])
    parser.add_argument('--message', default='')
    parser.add_argument('--co-author', metavar='NAME <EMAIL>')
    parser.add_argument('--head', help='查询同步回执时预期的提交号')
    parser.add_argument('--status-only', action='store_true', help='只打印状态代码')
    parser.add_argument('--full', action='store_true', help='运行工作区全量测试；默认只跑受影响包')
    parser.add_argument('files', nargs='*')
    args = parser.parse_intermixed_args()
    payload = json.load(sys.stdin) if args.action == 'hook' else {}
    if args.action == 'hook':
        result = subprocess.run([sys.executable, __file__, 'complete'], capture_output=True, text=True, encoding='utf-8', errors='replace')
        output = {}
        if result.returncode:
            reason = (result.stderr or result.stdout)[-1600:]
            output = {'systemMessage': reason}
            if not payload.get('stop_hook_active'):
                output.update(decision='block', reason=reason)
        print(json.dumps(output, ensure_ascii=False))
        return 0
    try:
        if args.action == 'github-remote-tip':
            if len(args.files) != 2:
                parser.error('github-remote-tip 需要远端地址和完整分支引用')
            print(github_remote_tip(*args.files))
            return 0
        root = subprocess.run(['git', 'rev-parse', '--show-toplevel'], check=True, capture_output=True, text=True).stdout.strip()
        auto = Automation(root)
        if args.action == 'init':
            auto.initialize()
        elif args.action in ('prepare', 'finish'):
            auto.prepare(args.message, args.files, full=args.full, co_author=args.co_author)
            if args.action == 'finish':
                auto.complete()
        elif args.action == 'after-commit':
            auto.after_commit()
        elif args.action == 'sync-receipt':
            report = auto.sync_receipt(args.head or auto.git('rev-parse', 'HEAD').strip())
            print(report.get('status', '') if args.status_only else json.dumps(report, ensure_ascii=False))
        else:
            # 没有明确完成清单时绝不自动打包工作区。
            auto.complete()
            if auto.state.exists():
                auto.after_commit()
    except (RuntimeError, OSError, subprocess.CalledProcessError) as error:
        print('自动归档失败：' + str(error), file=sys.stderr)
        return 1
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
