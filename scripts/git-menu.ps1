#Requires -Version 7.3

[CmdletBinding()]
param(
    [string]$Repository = (Split-Path -Parent $PSScriptRoot),
    [switch]$NoColor
)

$ErrorActionPreference = 'Stop'
$inputReader = if ([Console]::IsInputRedirected) {
    [IO.StreamReader]::new([Console]::OpenStandardInput(), [Text.Encoding]::UTF8, $true, 1024, $true)
}

function Write-MenuLine($Text, $Color = 'Cyan') {
    if ($NoColor -or (Test-Path Env:NO_COLOR) -or [Console]::IsOutputRedirected) {
        Write-Host $Text
    } else {
        Write-Host $Text -ForegroundColor $Color
    }
}

function Format-GitArgument([string]$Value) {
    if ($Value -match '^[a-zA-Z0-9_./:@+=-]+$') { return $Value }
    return "'" + $Value.Replace("'", "''") + "'"
}

function Invoke-MenuGit([string[]]$GitArguments, [switch]$Show) {
    $arguments = @('-C', $script:Root, '-c', 'core.quotePath=false') + $GitArguments
    if ($Show) {
        Write-MenuLine ('[命令] git ' + (($arguments | ForEach-Object { Format-GitArgument $_ }) -join ' '))
    }

    # 保留参数边界和 UTF-8 路径，分开捕获 Git 的正常输出与错误输出。
    $info = [Diagnostics.ProcessStartInfo]::new($script:GitExecutable)
    $info.UseShellExecute = $false
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.StandardOutputEncoding = [Text.Encoding]::UTF8
    $info.StandardErrorEncoding = [Text.Encoding]::UTF8
    $info.Environment['GIT_PAGER'] = 'cat'
    foreach ($argument in $arguments) { $info.ArgumentList.Add($argument) }

    $process = [Diagnostics.Process]::Start($info)
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        $process.WaitForExit()
        return @{
            Code = $process.ExitCode
            Output = $stdout.GetAwaiter().GetResult()
            Error = $stderr.GetAwaiter().GetResult()
        }
    } finally {
        $process.Dispose()
    }
}

function Write-GitOutput($Result) {
    if ($Result.Output.Trim()) { Write-Host $Result.Output.TrimEnd() }
    if ($Result.Error.Trim()) { Write-Host $Result.Error.TrimEnd() }
}

function Assert-GitSuccess($Result, $Operation) {
    if ($Result.Code -ne 0) {
        Write-GitOutput $Result
        throw "$Operation（Git 退出码 $($Result.Code)）"
    }
}

function Get-MenuGitText([string[]]$GitArguments, [string]$Operation) {
    $result = Invoke-MenuGit $GitArguments
    Assert-GitSuccess $result $Operation
    return $result.Output
}

function Read-MenuValue($Prompt) {
    if ($inputReader) {
        Write-Host $Prompt
        return $inputReader.ReadLine()
    }
    return Read-Host $Prompt
}

function Confirm-MenuAction($Prompt) {
    if ((Read-MenuValue "$Prompt 输入 y 继续，回车取消") -eq 'y') { return $true }
    Write-MenuLine '[取消] 已返回菜单。' Yellow
    return $false
}

function Get-CurrentBranch {
    $ref = (Get-MenuGitText @('symbolic-ref', '--quiet', 'HEAD') '请先切换到一个本地分支').Trim()
    if (-not $ref.StartsWith('refs/heads/', [StringComparison]::Ordinal)) { throw '请先切换到一个本地分支。' }
    $branch = $ref.Substring('refs/heads/'.Length)
    if ($branch -in @('main', 'master')) { throw '当前是主分支，请先切换到功能分支。' }
    return $branch
}

function Get-OriginTarget([string]$Branch, [switch]$ForPush) {
    $arguments = @('remote', 'get-url', '--all')
    if ($ForPush) { $arguments += '--push' }
    $urls = (Get-MenuGitText ($arguments + 'origin') '找不到 origin 远端').TrimEnd() -split '\r?\n'
    if ($urls.Count -ne 1 -or -not $urls[0]) { throw 'origin 必须只有一个适用的地址，请先检查远端配置。' }
    return @{ Branch = $Branch; Url = $urls[0]; Ref = "refs/heads/$Branch" }
}

function Show-OriginTarget($Target, $Action) {
    $url = $Target.Url -replace '^([a-zA-Z][a-zA-Z0-9+.-]*://)[^/@]+@', '$1***@'
    Write-MenuLine "[目标] $Action origin/$($Target.Branch)  ($url)" Yellow
}

function Assert-OriginTarget($Target, [switch]$ForPush) {
    $current = Get-OriginTarget (Get-CurrentBranch) -ForPush:$ForPush
    if ($current.Branch -cne $Target.Branch -or $current.Url -cne $Target.Url) {
        throw '当前分支或 origin 地址已变化，请重新选择操作。'
    }
}

function Get-GitPaths([string[]]$GitArguments, [string]$Operation) {
    $value = Get-MenuGitText $GitArguments $Operation
    return $value.Split([char]0, [StringSplitOptions]::RemoveEmptyEntries)
}

function Format-MenuLabel([string]$Value) {
    return [regex]::Replace($Value, '[\x00-\x1f\x7f]', { param($m) '\u{0:x4}' -f [int][char]$m.Value })
}

function Read-MenuSelection([string[]]$Items, [string]$Operation, [switch]$Single) {
    for ($i = 0; $i -lt $Items.Count; $i++) {
        Write-Host ('  {0,3}. {1}' -f ($i + 1), (Format-MenuLabel $Items[$i]))
    }
    $hint = if ($Single) { '' } else { '，可用空格或逗号分隔' }
    $inputText = Read-MenuValue "输入要$($Operation)的编号$hint。回车取消"
    if ([string]::IsNullOrWhiteSpace($inputText)) {
        Write-MenuLine '[取消] 已返回菜单。' Yellow
        return
    }
    $selected = [Collections.Generic.List[string]]::new()
    foreach ($token in ($inputText.Trim() -split '[\s,，]+')) {
        $number = 0
        if (-not [int]::TryParse($token, [ref]$number) -or $number -lt 1 -or $number -gt $Items.Count) {
            throw '编号无效，未执行操作。'
        }
        if (-not $selected.Contains($Items[$number - 1])) { $selected.Add($Items[$number - 1]) }
    }
    if ($Single -and $selected.Count -ne 1) { throw '每次只能选择一个分支。' }
    return $selected.ToArray()
}

function Assert-ShareablePaths([string[]]$Files) {
    foreach ($file in $Files) {
        if ($file -match '(^|/)(\.env|tmp_|test_|debug_)|(^|/)(\.tmp|\.git|target|exports|credentials\.json|settings\.local\.json)(/|$)|\.(exe|pdb|log|pem|key)$') {
            throw "发现本地设置、私有或临时文件，请先移出提交范围。$(Format-MenuLabel $file)"
        }
    }
}

function Edit-MenuIndex([switch]$Unstage) {
    $operation = '取消暂存'
    $action = @('reset', '--quiet')
    if ($Unstage) {
        $files = @(Get-GitPaths @('diff', '--cached', '--no-renames', '--name-only', '-z') '读取暂存区失败')
    } else {
        $operation = '暂存'
        $action = @('add')
        $files = @(Get-GitPaths @('diff', '--no-renames', '--name-only', '-z') '读取改动失败') +
                 @(Get-GitPaths @('ls-files', '--others', '--exclude-standard', '-z') '读取未跟踪文件失败')
    }
    if (-not $files.Count) { Write-MenuLine "[提示] 没有可$($operation)的文件。" Yellow; return }
    $selected = @(Read-MenuSelection $files $operation)
    if (-not $selected.Count) { return }
    if (-not $Unstage) { Assert-ShareablePaths $selected }
    $result = Invoke-MenuGit (@('--literal-pathspecs') + $action + '--' + $selected) -Show
    Assert-GitSuccess $result "$operation 失败"
    Write-GitOutput $result
    Write-MenuLine "[成功] 已$operation $($selected.Count) 个文件。" Green
}

function Invoke-MenuPush($Target, [string]$CommitId, [switch]$AfterCommit) {
    $short = $CommitId.Substring(0, 8)
    try {
        Assert-OriginTarget $Target -ForPush
        $current = (Get-MenuGitText @('rev-parse', '--verify', 'HEAD') '读取当前提交失败').Trim()
        if ($current -cne $CommitId) { throw '当前提交已变化，请重新确认推送。' }
        if ($AfterCommit) {
            # post-commit 可能已经推送。若跟踪分支已更新，再读回远端，避免重复推送。
            $tracking = Invoke-MenuGit @('rev-parse', '--verify', "refs/remotes/origin/$($Target.Branch)")
            $fetchUrls = Invoke-MenuGit @('remote', 'get-url', '--all', 'origin')
            if ($tracking.Code -eq 0 -and $tracking.Output.Trim() -ceq $CommitId -and
                $fetchUrls.Code -eq 0 -and $fetchUrls.Output.TrimEnd() -ceq $Target.Url) {
                $remote = Invoke-MenuGit @('ls-remote', '--exit-code', '--refs', 'origin', $Target.Ref) -Show
                if ($remote.Code -eq 0 -and ($remote.Output -split '\s+', 2)[0] -ceq $CommitId) {
                    Write-MenuLine "[成功] 已核实 origin/$($Target.Branch) 同步到 $short。" Green
                    return
                }
                Write-GitOutput $remote
            }
        }
        $refspec = '{0}:{0}' -f $Target.Ref
        $result = Invoke-MenuGit @('push', '--no-follow-tags', '--recurse-submodules=no', '--set-upstream', 'origin', $refspec) -Show
        Assert-GitSuccess $result '推送失败'
        Write-GitOutput $result
        Write-MenuLine "[成功] origin/$($Target.Branch) 已同步到 $short。" Green
    } catch {
        if (-not $AfterCommit) { throw }
        Write-MenuLine "[部分成功] 本地提交 $short 已保存，远端未确认。$($_.Exception.Message)" Yellow
    }
}

function Invoke-MenuCommit([switch]$AndPush) {
    $branch = Get-CurrentBranch
    $snapshotArgs = @('diff', '--cached', '--raw', '--no-abbrev', '--no-renames', '-z')
    $before = (Invoke-MenuGit @('rev-parse', '--verify', 'HEAD')).Output.Trim()
    $snapshot = Get-MenuGitText $snapshotArgs '读取暂存内容失败'
    $files = @(Get-GitPaths @('diff', '--cached', '--no-renames', '--name-only', '-z') '读取暂存区失败')
    if (-not $files.Count) { Write-MenuLine '[提示] 没有已暂存的改动。请先用 4 选择文件。' Yellow; return }
    Assert-ShareablePaths $files
    Write-Host "将提交 $($files.Count) 个文件"
    foreach ($file in $files) { Write-Host "  - $(Format-MenuLabel $file)" }
    $target = $null
    if ($AndPush) {
        $target = Get-OriginTarget $branch -ForPush
        Show-OriginTarget $target '推送到'
    } elseif ((Invoke-MenuGit @('remote', 'get-url', '--push', 'origin')).Code -eq 0) {
        $target = Get-OriginTarget $branch -ForPush
        Show-OriginTarget $target '项目钩子达到条件时会自动推送到'
    }
    $message = Read-MenuValue '输入提交说明，回车取消'
    if ([string]::IsNullOrWhiteSpace($message)) {
        Write-MenuLine '[取消] 未创建提交。' Yellow
        return
    }
    $label = if ($AndPush) { '确认提交并推送？' } else { '确认提交？' }
    if (-not (Confirm-MenuAction $label)) { return }
    if ((Get-CurrentBranch) -cne $branch -or
        (Invoke-MenuGit @('rev-parse', '--verify', 'HEAD')).Output.Trim() -cne $before -or
        (Get-MenuGitText $snapshotArgs '重新读取暂存内容失败') -cne $snapshot) {
        throw '分支、提交位置或暂存内容已变化，请重新检查后再提交。'
    }
    if ($target) { Assert-OriginTarget $target -ForPush }
    $result = Invoke-MenuGit @('commit', '-m', $message) -Show
    Assert-GitSuccess $result '提交失败'
    Write-GitOutput $result
    $commit = (Get-MenuGitText @('rev-parse', '--verify', 'HEAD') '提交已结束，读取提交号失败').Trim()
    Write-MenuLine "[成功] 本地已提交 $($commit.Substring(0, 8))，共 $($files.Count) 个文件。" Green
    if ($AndPush) { Invoke-MenuPush $target $commit -AfterCommit }
    elseif ($result.Error -match '自动归档失败') {
        Write-MenuLine '[部分成功] 本地提交已保存，项目自动同步未确认。' Yellow
    }
}

function Invoke-MenuQuery([string[]]$GitArguments, [string]$EmptyMessage) {
    $result = Invoke-MenuGit $GitArguments -Show
    Assert-GitSuccess $result '查询失败'
    Write-GitOutput $result
    if (-not $result.Output.Trim()) { Write-MenuLine "[提示] $EmptyMessage" Yellow }
}

try {
    $script:GitExecutable = (Get-Command git -CommandType Application | Select-Object -First 1).Source
    $script:Root = (Resolve-Path -LiteralPath $Repository).ProviderPath
    $script:Root = (Get-MenuGitText @('rev-parse', '--show-toplevel') '所选路径不在 Git 工作区内').TrimEnd()
} catch {
    Write-MenuLine "[失败] 无法启动 Git 菜单。$($_.Exception.Message)" Red
    exit 1
}

Write-MenuLine 'LineToIO Git 助手'
Write-Host "工作区  $script:Root"
while ($true) {
    Write-Host @'

 查看                   整理文件             提交与同步           分支
  1  工作区状态          4  暂存文件          6  提交               10  查看分支
  2  查看改动            5  取消暂存          7  推送               11  新建并切换分支
  3  最近提交                                 8  提交并推送         12  切换分支
                                              9  拉取
  0  退出
'@
    $choice = Read-MenuValue '请选择编号'
    if ($null -eq $choice -or $choice.Trim() -eq '0') { break }
    try {
        switch ($choice.Trim()) {
            '1' { Invoke-MenuQuery @('status', '--short', '--branch') '没有状态信息。' }
            '2' {
                Write-Host '未暂存的改动'
                Invoke-MenuQuery @('diff', '--no-ext-diff', '--no-textconv') '没有未暂存的已跟踪改动。'
                Write-Host '已暂存的改动'
                Invoke-MenuQuery @('diff', '--cached', '--no-ext-diff', '--no-textconv') '没有已暂存改动。'
                Write-Host '还未加入 Git 的文件'
                Invoke-MenuQuery @('ls-files', '--others', '--exclude-standard') '没有未跟踪文件。'
            }
            '3' {
                if ((Invoke-MenuGit @('rev-parse', '--verify', 'HEAD')).Code -eq 0) {
                    Invoke-MenuQuery @('log', '-12', '--oneline', '--decorate') '暂无提交。'
                } else { Write-MenuLine '[提示] 暂无提交。' Yellow }
            }
            '4' { Edit-MenuIndex }
            '5' { Edit-MenuIndex -Unstage }
            '6' { Invoke-MenuCommit }
            '7' {
                $target = Get-OriginTarget (Get-CurrentBranch) -ForPush
                $commit = (Get-MenuGitText @('rev-parse', '--verify', 'HEAD') '请先创建提交').Trim()
                Show-OriginTarget $target '推送到'
                if (Confirm-MenuAction "确认推送 $($commit.Substring(0, 8))？") { Invoke-MenuPush $target $commit }
            }
            '8' { Invoke-MenuCommit -AndPush }
            '9' {
                $target = Get-OriginTarget (Get-CurrentBranch)
                Show-OriginTarget $target '从这里拉取'
                if (Confirm-MenuAction '确认拉取？只允许快进，分支分叉时会停止。') {
                    Assert-OriginTarget $target
                    $result = Invoke-MenuGit @('pull', '--no-rebase', '--ff-only', '--no-tags', '--no-recurse-submodules', 'origin', $target.Ref) -Show
                    Assert-GitSuccess $result '拉取失败'
                    Write-GitOutput $result
                    $head = (Get-MenuGitText @('rev-parse', '--short', 'HEAD') '读取当前提交号失败').Trim()
                    Write-MenuLine "[成功] 拉取完成，当前提交 $head。" Green
                }
            }
            '10' { Invoke-MenuQuery @('branch', '--all', '--verbose') '暂无分支。' }
            '11' {
                $name = Read-MenuValue '输入新分支名，回车取消'
                if ([string]::IsNullOrWhiteSpace($name)) { Write-MenuLine '[取消] 未创建分支。' Yellow; break }
                $name = $name.Trim()
                if ($name -in @('main', 'master') -or $name.StartsWith('-') -or $name.Contains('@{')) { throw '请输入有效的功能分支名。' }
                $result = Invoke-MenuGit @('switch', '-c', $name) -Show
                Assert-GitSuccess $result '新建分支失败'
                Write-GitOutput $result
                Write-MenuLine "[成功] 已新建并切换到 $name。" Green
            }
            '12' {
                $names = (Get-MenuGitText @('for-each-ref', '--format=%(refname:lstrip=2)', 'refs/heads/') '读取本地分支失败').TrimEnd()
                if (-not $names) { Write-MenuLine '[提示] 暂无本地分支。' Yellow; break }
                $selected = @(Read-MenuSelection ($names -split '\r?\n') '切换到' -Single)
                if ($selected.Count) {
                    $result = Invoke-MenuGit @('switch', '--', $selected[0]) -Show
                    Assert-GitSuccess $result '切换失败'
                    Write-GitOutput $result
                    Write-MenuLine "[成功] 当前分支为 $($selected[0])。" Green
                }
            }
            default { Write-MenuLine '[提示] 请输入菜单里的编号。' Yellow }
        }
    } catch {
        Write-MenuLine "[失败] $($_.Exception.Message)" Red
    }
}
if ($inputReader) { $inputReader.Dispose() }
Write-Host '已退出 Git 助手。'
