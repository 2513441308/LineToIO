#!/usr/bin/env bash
# 用方向键或数字操作当前仓库。需要 Bash 4.4+（Windows 使用 Git Bash）。
set -uo pipefail
export GIT_PAGER=cat

cyan='' green='' yellow='' red='' reset=''
if [[ -t 1 && ${TERM:-} != dumb && ! -v NO_COLOR ]]; then
  cyan=$'\e[36m' green=$'\e[32m' yellow=$'\e[33m' red=$'\e[31m' reset=$'\e[0m'
fi

line() { printf '%s[%s] %s%s\n' "$1" "$2" "$3" "$reset"; }
info() { line "$yellow" '提示' "$*"; }
ok() { line "$green" '成功' "$*"; }
fail() { line "$red" '失败' "$*"; return 1; }
cancel() { line "$yellow" '取消' '未执行操作，已返回。'; }
git_cmd=(git -c core.quotePath=false)

show_command() {
  printf '%s[命令]' "$cyan"
  printf ' %q' "${git_cmd[@]}" "$@"
  printf '%s\n' "$reset"
}

# 用固定语言识别 Git 原始报错，界面提示由助手提供。
invoke_git() { LC_ALL=C "${git_cmd[@]}" "$@"; }
readonly max_attempts=3

classify_git_error() {
  local message=${1,,}
  case $message in
    *'提交被阻止：'*|*'pre-commit hook failed'*|*'commit-msg hook failed'*|*'husky - pre-commit'*|\
    *'hook declined'*|*'hook rejected'*|*'gh006'*|*'gh013'*) error_kind=hook ;;
    *'author identity unknown'*|*'unable to auto-detect email address'*) error_kind=author ;;
    *'permission denied (publickey'*|*'authentication failed'*|*'invalid username or token'*|\
    *'could not read username'*|*'could not read password'*|*'terminal prompts disabled'*|\
    *'returned error: 401'*) error_kind=identity ;;
    *'repository not found'*|*'does not appear to be a git repository'*|*'not a git repository'*) error_kind=repository ;;
    *'write access to repository not granted'*|*'returned error: 403'*) error_kind=permission ;;
    *'ssl certificate'*|*'certificate verification failed'*|*'certificate verify failed'*|\
    *'unable to get local issuer certificate'*|*'schannel:'*'cert_'*|*'host key verification failed'*) error_kind=trust ;;
    *'could not resolve proxy'*|*'failed to connect to proxy'*|*'proxy connect aborted'*|\
    *'connect tunnel failed'*|*'returned error: 407'*) error_kind=proxy ;;
    *'could not resolve host'*|*'could not resolve hostname'*|*'name or service not known'*) error_kind=dns ;;
    *'timed out'*|*'operation too slow'*|*'timeout was reached'*) error_kind=timeout ;;
    *'connection was reset'*|*'connection reset'*|*'connection was closed'*|*'connection closed by'*|\
    *'broken pipe'*|*'remote end hung up unexpectedly'*|*'unexpected disconnect'*|\
    *'empty reply from server'*) error_kind=disconnect ;;
    *'failed to connect'*|*'could not connect to server'*|*'connection refused'*|\
    *'network is unreachable'*|*'no route to host'*) error_kind=connect ;;
    *'returned error: 429'*|*'returned error: 500'*|*'returned error: 502'*|\
    *'returned error: 503'*|*'returned error: 504'*) error_kind=service ;;
    *'non-fast-forward'*|*'[rejected]'*'(fetch first)'*|*'not possible to fast-forward'*) error_kind=diverged ;;
    *'unmerged files'*|*'unmerged paths'*|*'you need to resolve your current index first'*) error_kind=conflict ;;
    *'would be overwritten'*|*'you have unstaged changes'*|*'index contains uncommitted changes'*) error_kind=local_changes ;;
    *'index.lock'*|*'cannot lock ref'*|*'unable to create '*'.lock'*) error_kind=lock ;;
    *'permission denied'*) error_kind=permission ;;
    *'nothing to commit'*|*'no changes added to commit'*) error_kind=empty ;;
    *'couldn'\''t find remote ref'*|*'remote ref does not exist'*) error_kind=missing_ref ;;
    *'failed to write commit object'*'gpg'*|*'gpg failed to sign the data'*|\
    *'ssh-keygen failed'*) error_kind=signing ;;
    *) error_kind=unknown ;;
  esac
}

is_transient() {
  case $1 in timeout|disconnect|connect|service) return 0 ;; *) return 1 ;; esac
}

describe_git_error() {
  case $1 in
    timeout) reason='连接远端超时。'; advice='检查网络或代理是否能访问远端。网络恢复后再试。' ;;
    disconnect) reason='与远端的连接中途断开。'; advice='检查网络或代理是否稳定，恢复后再试。' ;;
    connect) reason='连不上远端服务器。'; advice='检查网络与代理设置，并确认能打开远端仓库网页。' ;;
    service) reason='远端服务暂时繁忙或不可用。'; advice='稍等再试。如果持续失败，请查看托管平台的服务状态。' ;;
    dns) reason='无法把远端域名解析成网络地址。'; advice='确认远端域名写对了，再检查网络的域名解析设置。' ;;
    proxy) reason='Git 无法通过代理连接远端。'; advice='检查代理地址、端口和登录是否有效。' ;;
    identity) reason='远端没有通过 Git 的身份验证。'; advice='使用有仓库权限的账号重新登录。若用 SSH，请检查公钥是否已添加到托管平台。' ;;
    author) reason='还没有设置提交者的姓名或邮箱。'; advice='用 git config user.name 和 git config user.email 设置当前仓库的提交身份，再提交。' ;;
    permission) reason='操作被服务器、代理或本地文件权限拒绝。'; advice='根据错误详情核对账号的仓库权限、分支保护规则或本地文件权限。' ;;
    repository) reason='Git 找不到仓库，或当前账号无权访问。'; advice='核对 origin 地址，并确认登录后能打开对应仓库。' ;;
    trust) reason='无法验证服务器的证书或 SSH 主机身份。'; advice='检查系统时间、可信证书和 SSH 主机记录。向管理员确认后再重试。' ;;
    diverged) reason='本地和远端的提交无法直接接上。'; advice='先查看两边新增了哪些提交，再按团队约定处理分叉。' ;;
    conflict) reason='仓库还有未解决的冲突。'; advice='打开「查看 → 工作区状态」找出冲突文件，处理并暂存后再试。' ;;
    local_changes) reason='当前操作可能覆盖本地改动，Git 已停止。'; advice='先查看并保存本地改动，再重试。' ;;
    lock) reason='Git 暂时无法锁定暂存区或分支。'; advice='等其他 Git 操作结束。若仍失败，请在详情中核对锁文件和目录权限。' ;;
    empty) reason='这次没有可提交的改动。'; advice='先在「整理文件」中暂存要提交的文件。' ;;
    missing_ref) reason='远端没有找到目标分支。'; advice='确认远端分支名是否正确，以及分支是否已创建。' ;;
    hook) reason='提交检查或远端仓库规则拦住了这次操作。'; advice='在「查看错误详情」中找出失败的检查或规则，处理后再试。' ;;
    signing) reason='Git 未能给提交签名。'; advice='确认签名密钥可用，并检查签名程序是否正常。' ;;
    cancelled) reason='Git 操作被中断。'; advice='查看本地和远端状态，确认操作做到哪一步后再继续。' ;;
    query_target) reason='查询时的地址与实际推送地址不一致。'; advice='检查 Git 的远端地址改写规则，再核对远端分支。' ;;
    query_response) reason='远端没有返回可用的目标提交号。'; advice='到远端仓库查看分支的最新提交，或稍后重新核对。' ;;
    *) reason='目前无法确定原因。'; advice='打开「查看错误详情」核对原始报错，处理后再试。' ;;
  esac
}

retry_notice() {
  local reason advice
  describe_git_error "$1"
  info "${reason}等 $2 秒后重试（第 $(( $2 + 1 ))/$max_attempts 次尝试）。"
  sleep "$2"
}

show_error_output() {
  local title=$1 code=$2 remaining=$3 prefix raw entry
  local url_pattern="([[:alpha:]][[:alnum:]+.-]*://[^[:space:]<>\"']+)"
  printf '\n%s（退出码 %s）\n' "$title" "$code"
  if [[ ! $remaining ]]; then printf '  Git 没有提供原始报错。\n'; return; fi
  while IFS= read -r entry; do
    remaining=$entry entry=''
    while [[ $remaining =~ $url_pattern ]]; do
      raw=${BASH_REMATCH[1]}
      prefix=${remaining%%"$raw"*}
      entry+="$prefix$(safe_url "$raw")"
      remaining=${remaining#*"$raw"}
    done
    # 按行保留原文，同时阻止原始控制字符操作终端。
    printf '  %s\n' "$(label "$entry$remaining")"
  done <<< "$3"
}

report_git_error() {
  local operation=$1 code=$2 output=$3 error_kind=$4 effect=${5:-}
  local reason advice choice conflicts check lock_path
  if [[ $code == 130 ]]; then error_kind=cancelled; fi
  describe_git_error "$error_kind"
  line "$red" '失败' "$operation。$reason"
  if [[ $effect ]]; then info "$effect"; fi
  case $error_kind in
    conflict|diverged|local_changes)
      if conflicts=$(git ls-files --unmerged 2>/dev/null) && [[ $conflicts ]]; then
        info '已检查暂存区，发现尚未解决的冲突文件。'
      fi ;;
    lock)
      if lock_path=$(git rev-parse --git-path index.lock 2>/dev/null) && [[ -f $lock_path ]]; then
        info '已检查到暂存区锁文件。先确认有没有其他 Git 操作还在运行。'
      fi ;;
    hook)
      # 当前项目的提交门禁会以 FAIL 标记没有通过的检查。
      while IFS= read -r check; do
        case $check in
          '  FAIL  cargo fmt'*) info '未通过项目检查：Rust 代码格式。' ;;
          '  FAIL  docs'*) info '未通过项目检查：项目文档。' ;;
          '  FAIL  流程文档'*) info '未通过项目检查：开发流程文档。' ;;
        esac
      done <<< "$output" ;;
  esac
  info "建议：$advice"
  while pick_item '处理错误' '查看错误详情'; do
    show_error_output "$operation" "$code" "$output"
    if [[ ${6:-} ]]; then
      show_error_output '核对远端的报错' "$6" "$7"
    fi
  done
  return 1
}

run_git() {
  local operation=$1 output code error_kind
  shift
  show_command "$@"
  if output=$(invoke_git "$@" 2>&1); then
    if [[ $output ]]; then printf '%s\n' "$output"; fi
    return 0
  else
    code=$?
    classify_git_error "$output"
    if (( code == 130 )); then error_kind=cancelled; fi
    report_git_error "$operation" "$code" "$output" "$error_kind"
    return "$code"
  fi
}

choose_number() {
  local -i max=$1
  local answer
  while true; do
    printf '请选择 [0–%d] > ' "$max"
    if ! IFS= read -r answer; then printf '\n'; exit 0; fi
    answer=${answer%$'\r'}
    if [[ $answer =~ ^(0|[1-9][0-9]{0,8})$ ]] && (( answer <= max )); then
      choice=$answer
      return
    fi
    info '请输入菜单中的数字。'
  done
}

read_menu_key() {
  local char prefix tail
  key=''
  if ! IFS= read -rsn1 char; then printf '\n'; exit 0; fi
  case $char in
    ''|$'\r'|$'\n') key=enter ;;
    ' ') key=space ;;
    [0-9]) key=$char ;;
    $'\177'|$'\b') key=erase ;;
    $'\e')
      if ! IFS= read -rsn1 -t 0.15 prefix; then
        key=back
      elif [[ $prefix == '[' || $prefix == O ]]; then
        # 方向键可能使用 CSI 或 SS3。忽略其他完整转义序列。
        while IFS= read -rsn1 -t 0.15 tail; do
          case $tail in
            A) key=up; break ;;
            B) key=down; break ;;
            [@-~]|'') break ;;
          esac
        done
      fi ;;
  esac
}

menu_row() {
  local -i row=$1 active=$2 number=$((row+1))
  local marker='  ' text=${items[row]} check=' '
  if (( row == active )); then printf '%s' "$cyan"; marker='› '; fi
  if (( row == last )); then number=0; fi
  printf '%s%2d  ' "$marker" "$number"
  if [[ $kind == files ]]; then
    case $number in
      1) text+="  ${#selected[@]} 项" ;;
      0|2|3) ;;
      *) [[ -v selected[number-4] ]] && check=x; printf '[%s] ' "$check" ;;
    esac
  fi
  label "$text"
  printf '%s\n' "$reset"
}

select_menu() {
  local title=$1 back=$2 kind=$3
  shift 3
  local -a items=("$@" "$back")
  local -i last=$# cursor=0 first=0 visible row height=0 number=-1
  local size key digits='' hint interactive=0
  if [[ -t 0 && -t 1 && ${TERM:-} != dumb ]]; then
    size=$(stty size 2>/dev/null) || size=''
    if [[ $size =~ ^([1-9][0-9]{0,4})[[:space:]] ]]; then height=${BASH_REMATCH[1]}; fi
    if (( height == 0 || height >= 6 )); then interactive=1; fi
  fi
  printf '\n%s\n' "$title"
  if (( ! interactive )); then
    for ((row=0; row<=last; row++)); do menu_row "$row" -1; done
    choose_number "$last"
    return
  fi

  # 限制重绘的行数，长文件清单可随光标滚动。确认页默认停在取消。
  visible=$((last+1))
  if (( visible > 12 )); then visible=12; fi
  if (( height > 0 && visible > height-3 )); then visible=$((height-3)); fi
  if [[ $kind == confirm ]]; then cursor=$last; fi
  hint='↑/↓ 移动 · Enter 选中 · Esc 返回'
  if [[ $kind == files ]]; then hint+=' · 空格勾选'; fi

  while true; do
    if (( cursor < first )); then first=$cursor; fi
    if (( cursor >= first + visible )); then first=$((cursor-visible+1)); fi
    # 渲染时关闭自动折行，避免长文件名让下一次光标定位错行。
    printf '\e[?7l'
    for ((row=first; row<first+visible; row++)); do menu_row "$row" "$cursor"; done
    printf '%s' "$hint"
    if (( visible <= last )); then printf '  [%d/%d]' "$((cursor+1))" "$((last+1))"; fi
    if [[ $digits ]]; then printf '  编号 %s' "$digits"; fi
    printf '\e[?7h'

    read_menu_key
    number=-1
    case $key in
      up) cursor=$(((cursor+last)%(last+1))); digits='' ;;
      down) cursor=$(((cursor+1)%(last+1))); digits='' ;;
      back) number=0 ;;
      erase) digits=${digits%?} ;;
      [0-9])
        if (( ${#digits} < 9 )); then digits+=$key; fi
        ;;
      enter)
        if [[ $digits ]]; then
          if [[ $digits =~ ^(0|[1-9][0-9]{0,8})$ ]] && (( digits <= last )); then number=$digits
          else printf '\a'; fi
          digits=''
        elif (( cursor == last )); then number=0
        else number=$((cursor+1)); fi ;;
      space)
        if [[ $kind == files ]] && (( cursor >= 3 && cursor < last )); then number=$((cursor+1)); fi ;;
    esac

    if [[ $kind == files ]] && (( number >= 4 )); then
      cursor=$((number-1))
      row=$((number-4))
      if [[ -v selected[row] ]]; then unset 'selected[row]'; else selected[row]=1; fi
      number=-1
    fi
    if (( number >= 0 )); then
      choice=$number
      printf '\r\e[2K\n'
      return 0
    fi
    printf '\r\e[%dA\e[J' "$visible"
  done
}

confirm() {
  select_menu "$1" '取消' confirm '确认执行'
  (( choice == 1 )) && return 0
  cancel
  return 1
}

label() {
  if [[ $1 =~ [[:cntrl:]] ]]; then printf '%q' "$1"; else printf '%s' "$1"; fi
}

# -z 保留文件名原样，包括空格、括号和换行。用结尾空项确认 Git 成功。
read_paths() {
  mapfile -d '' -t paths < <(invoke_git "$@" 2>/dev/null && printf '\0')
  local size=${#paths[@]}
  if (( size == 0 )) || [[ -n ${paths[size-1]} ]]; then
    fail '读取文件清单失败。'
    return
  fi
  unset 'paths[size-1]'
}

shareable() {
  case /${1,,}/ in
    */.env*|*/tmp_*|*/test_*|*/debug_*|*/.tmp/*|*/.git/*|*/target/*|*/exports/*|\
    */credentials.json/*|*/settings.local.json/*|*.exe/|*.pdb/|*.log/|*.pem/|*.key/) return 1 ;;
  esac
}

list_files() {
  local mode=$1
  case $mode in
    staged) read_paths diff --cached --no-renames --name-only -z ;;
    modified) read_paths diff --no-renames --name-only -z ;;
    new) read_paths ls-files --others --exclude-standard -z ;;
  esac
}

pick_item() {
  local title=$1
  shift
  select_menu "$title" '返回' pick "$@"
  (( choice > 0 ))
}

diff_menu() {
  local -a opts=()
  local mode file
  while true; do
    pick_item '查看改动' '全部未暂存改动' '全部已暂存改动' \
      '单个未暂存文件' '单个已暂存文件' '未跟踪文件清单' || return 0
    opts=()
    case $choice in
      1) run_git '查看改动失败' diff --no-ext-diff --no-textconv ;;
      2) run_git '查看已暂存改动失败' diff --cached --no-ext-diff --no-textconv ;;
      3|4)
        mode=modified
        if (( choice == 4 )); then mode=staged; opts=(--cached); fi
        list_files "$mode" || continue
        if (( ${#paths[@]} == 0 )); then info '这一组没有改动。'; continue; fi
        pick_item '选择文件' "${paths[@]}" || continue
        file=${paths[choice-1]}
        run_git '查看文件改动失败' --literal-pathspecs diff "${opts[@]}" --no-ext-diff --no-textconv -- "$file"
        ;;
      5) run_git '查看未跟踪文件失败' ls-files --others --exclude-standard ;;
    esac
  done
}

index_menu() {
  local mode=$1 operation file i n
  local -a files=() selected=() chosen=() action=()
  if [[ $mode == stage ]]; then
    n=$2
    if (( n != 3 )); then list_files modified || return; files=("${paths[@]}"); fi
    if (( n != 2 )); then list_files new || return; files+=("${paths[@]}"); fi
    paths=()
    for file in "${files[@]}"; do
      if shareable "$file"; then paths+=("$file"); else info "已排除私有或临时路径 $(label "$file")"; fi
    done
    files=("${paths[@]}")
    action=(add)
    operation='暂存'
  else
    list_files staged || return
    files=("${paths[@]}")
    action=(reset --quiet)
    operation='取消暂存'
  fi
  n=${#files[@]}
  if (( n == 0 )); then info "没有可$operation 的文件。"; return; fi

  while true; do
    select_menu "$operation 文件（空格或文件编号勾选）" '返回' files \
      '执行所选' '全选' '清空选择' "${files[@]}"
    case $choice in
      0)
        cancel
        # 暂存的上一级是文件范围。取消暂存没有范围菜单。
        if [[ $mode == stage ]]; then return 2; fi
        return 0 ;;
      1)
        if (( ${#selected[@]} == 0 )); then info '请先勾选文件。'; continue; fi
        chosen=()
        for ((i=0; i<n; i++)); do [[ -v selected[i] ]] && chosen+=("${files[i]}"); done
        printf '将%s %d 个文件\n' "$operation" "${#chosen[@]}"
        for file in "${chosen[@]}"; do printf '  - %s\n' "$(label "$file")"; done
        confirm "确认$operation？" || continue
        if run_git "$operation 文件失败" --literal-pathspecs "${action[@]}" -- "${chosen[@]}"; then
          ok "已$operation ${#chosen[@]} 个文件。"
        fi
        return ;;
      2) for ((i=0; i<n; i++)); do selected[i]=1; done ;;
      3) selected=() ;;
      *)
        i=$((choice-4))
        if [[ -v selected[i] ]]; then unset 'selected[i]'; else selected[i]=1; fi ;;
    esac
  done
}

stage_menu() {
  while pick_item '选择要暂存的文件范围' '全部可暂存文件' '已跟踪的改动' '未跟踪的新文件'; do
    index_menu stage "$choice"
    # 从文件勾选页返回时重新选择范围。执行后回到整理文件。
    if (( $? != 2 )); then return 0; fi
  done
}

show_worktree_summary() {
  local entry state path kind item
  local -i staged=0 unstaged=0 untracked=0 conflicts=0
  local -a paths=() remaining=()
  local -A seen=()
  if ! read_paths status --porcelain=v1 -z --untracked-files=all --no-renames --ignore-submodules=none; then
    info '暂时无法统计工作区。'
    return
  fi
  for entry in "${paths[@]}"; do
    state=${entry:0:2}
    path=${entry:3}
    seen["$path"]=1
    kind=''
    case $state in
      '??') ((++untracked)); kind='未跟踪' ;;
      DD|AU|UD|UA|DU|AA|UU) ((++conflicts)) ;;
      *)
        if [[ ${state:0:1} != ' ' ]]; then ((++staged)); fi
        if [[ ${state:1:1} != ' ' ]]; then ((++unstaged)); kind='未暂存'; fi ;;
    esac
    if [[ $kind && ${1:-} == preview ]]; then remaining+=("$kind  $(label "$path")"); fi
  done
  printf '未提交文件  %d 个（已暂存 %d · 未暂存 %d · 未跟踪 %d' "${#seen[@]}" "$staged" "$unstaged" "$untracked"
  if (( conflicts )); then printf ' · 有冲突 %d' "$conflicts"; fi
  printf '）\n'
  if (( ${#remaining[@]} )); then
    printf '提交后会保留的改动\n'
    for item in "${remaining[@]:0:5}"; do printf '  %s\n' "$item"; done
    if (( ${#remaining[@]} > 5 )); then info '其余文件可在「查看改动」查看。'; fi
  fi
}

show_commit_line() {
  local caption=$1 oid=$2 detail
  if [[ ! $oid ]]; then
    printf '%s  暂无提交\n' "$caption"
  elif detail=$(git --no-pager show -s --no-notes --no-show-signature --format='%h  %cs  %s' "$oid" -- 2>/dev/null); then
    printf '%s  %s\n' "$caption" "$(label "$detail")"
  else
    printf '%s  %s（提交说明暂不在本地）\n' "$caption" "${oid:0:12}"
  fi
}

tracking_tip() {
  local tracking
  # 推送地址与拉取地址不同时，本地 origin 记录不能代表推送目标。
  [[ $(git remote get-url --all origin) == "$2" ]] || return 1
  tracking=$(git rev-parse --verify -q "refs/remotes/origin/$1") || return 1
  printf '%s\n' "$tracking"
}

preview_pending() {
  local head=$1 branch_name=$2 target=$3 track count
  [[ $head ]] || return 0
  if track=$(tracking_tip "$branch_name" "$target") &&
    count=$(git rev-list --count "$track..$head"); then
    printf '待推送提交  %s 个（基于本地远端记录）\n' "$count"
    if (( count > 0 )); then show_commit_list "$track..$head" 5; fi
  else
    info '没有可用的本地远端记录，无法估算待推送提交数。'
  fi
}

show_commit_list() {
  local revision=$1 limit=$2 entry
  local -a args=(log --no-notes --no-show-signature --format='%h  %cs  %s')
  if [[ $limit ]]; then args+=("-$limit"); fi
  local output
  output=$(git --no-pager "${args[@]}" "$revision" --) || return 1
  while IFS= read -r entry; do
    if [[ $entry ]]; then printf '  %s\n' "$(label "$entry")"; fi
  done <<< "$output"
}

show_commit_receipt() {
  local head=$1 parent
  local -a paths=()
  show_commit_line '本次提交' "$head"
  if parent=$(git rev-parse --verify -q "$head^1"); then
    read_paths diff --name-only --no-renames -z "$parent" "$head" -- &&
      printf '实际提交文件  %d 个\n' "${#paths[@]}"
  else
    read_paths diff-tree --root --no-commit-id --name-only --no-renames -r -z "$head" -- &&
      printf '实际提交文件  %d 个\n' "${#paths[@]}"
  fi
  show_worktree_summary
}

current_feature() {
  local full
  full=$(git symbolic-ref --quiet HEAD) || { fail '请先切换到本地功能分支。'; return; }
  branch=${full#refs/heads/}
  case ${branch,,} in main|master) fail '当前在主分支，请先切换到功能分支。'; return ;; esac
  return 0
}

origin_url() {
  local -a flags=()
  [[ $1 == push ]] && flags=(--push)
  url=$(git remote get-url --all "${flags[@]}" origin 2>/dev/null) || {
    fail '无法读取 origin 远端地址。请确认仓库已配置 origin。'
    return
  }
  if [[ ! $url || $url == *$'\n'* ]]; then fail 'origin 需要有且仅有一个适用的地址。'; return; fi
}

safe_url() {
  local value=$1
  if [[ $value == *://* ]]; then
    value=${value%%[\?#]*}
    if [[ $value =~ ^([[:alpha:]][[:alnum:]+.-]*://)[^/@]+@(.*)$ ]]; then
      value="${BASH_REMATCH[1]}***@${BASH_REMATCH[2]}"
    fi
  fi
  printf '%s' "$value"
}

show_target() {
  local route="$branch → origin/$branch"
  if [[ ${2:-} == pull ]]; then route="origin/$branch → $branch"; fi
  line "$yellow" '目标' "$1 $route  ($(label "$(safe_url "$url")"))"
}

check_target() {
  local expected_branch=$1 expected_url=$2 expected_head=$3 direction=$4
  current_feature && origin_url "$direction" || return 1
  if [[ $branch != "$expected_branch" || $url != "$expected_url" ||
        $(git rev-parse --verify -q HEAD) != "$expected_head" ]]; then
    fail '分支、提交号或远端地址变了，请重新确认。'
  fi
}

probe_remote_tip() {
  local target=$1 ref=$2 shown fallback
  remote_tip=''
  query_output='' query_code=1 query_kind=query_target
  shown=$(safe_url "$target")
  # 已解析的推送地址若再次被 insteadOf 改写，就无法保证查询的是同一目标。
  [[ $(git ls-remote --get-url -- "$target" 2>/dev/null) == "$target" ]] || return 1
  show_command ls-remote --exit-code --refs -- "$shown" "$ref"
  if query_output=$(invoke_git ls-remote --exit-code --refs -- "$target" "$ref" 2>&1); then
    query_code=0
    verify_remote_response "$ref"
  else
    query_code=$?
    if (( query_code == 2 )) && [[ ! $query_output ]]; then
      query_kind=missing_ref
      return 2
    fi
    local error_kind
    classify_git_error "$query_output"
    query_kind=$error_kind
    if (( query_code == 130 )); then
      query_kind=cancelled
    elif [[ $target =~ ^https://github\.com/ ]] &&
         fallback=$(python -I scripts/auto-version.py github-remote-tip -- "$target" "$ref" 2>/dev/null) &&
         [[ $fallback =~ ^([a-f0-9]{40}|[a-f0-9]{64})$ ]]; then
      info 'Git 查询未成功，已通过 GitHub API 核对远端分支。'
      remote_tip=$fallback
      query_code=0
      return 0
    fi
    return 1
  fi
}

read_remote_tip() {
  local target=$1 ref=$2 mode=${3:-report} attempt status
  for ((attempt=1; attempt<=max_attempts; attempt++)); do
    if probe_remote_tip "$target" "$ref"; then return 0; else status=$?; fi
    if (( status == 2 )); then
      if [[ $mode == report ]]; then info '远端没有找到这个分支。'; fi
      return 2
    fi
    if (( attempt == max_attempts )) || ! is_transient "$query_kind"; then break; fi
    retry_notice "$query_kind" "$attempt" || break
  done
  if [[ $mode == report ]]; then
    report_git_error '核对远端分支失败' "$query_code" "$query_output" "$query_kind"
  fi
  return 1
}

verify_remote_response() {
  # ls-remote 的模式也匹配末尾路径。这里只接受完整分支名。
  local ref=$1 oid name
  while IFS=$'\t' read -r oid name; do
    if [[ $name == "$ref" && $oid =~ ^([a-f0-9]{40}|[a-f0-9]{64})$ ]]; then
      remote_tip=$oid
      return 0
    fi
  done <<< "$query_output"
  query_kind=query_response
  return 1
}

show_push_range() {
  local base=$1 head=$2 previous count
  if [[ $base ]] && previous=$(git rev-parse --verify -q "$base^{commit}") &&
     count=$(git rev-list --count "$previous..$head"); then
    printf '本次同步      %s 个提交\n' "$count"
    if (( count )); then
      receipt_range="$previous..$head"
      show_commit_list "$receipt_range" 5
      if (( count > 5 )); then info '其余提交可在「本次提交明细」查看。'; fi
    fi
  else
    info '本地缺少远端推送前的提交，无法核算本次同步数量。'
  fi
}

push_with_retry() {
  local expected_branch=$1 expected_url=$2 head=$3 ref=$4
  local attempt code status error_kind query_code query_output query_kind advice reason query_reason
  local -a args=(push --porcelain --no-follow-tags --recurse-submodules=no --set-upstream origin "$ref:$ref")
  push_recovered=0
  for ((attempt=1; attempt<=max_attempts; attempt++)); do
    check_target "$expected_branch" "$expected_url" "$head" push || return 1
    show_command "${args[@]}"
    if output=$(invoke_git "${args[@]}" 2>&1); then return 0; else code=$?; fi
    classify_git_error "$output"
    if (( code == 130 )); then error_kind=cancelled; fi
    if ! is_transient "$error_kind"; then
      report_git_error "推送到 origin/$expected_branch 失败" "$code" "$output" "$error_kind" \
        '本地提交仍保留。'
      return 1
    fi

    describe_git_error "$error_kind"
    info "${reason}先核对远端是否已收到提交。"
    if read_remote_tip "$expected_url" "$ref" quiet; then status=0; else status=$?; fi
    if (( status == 0 )) && [[ $remote_tip == "$head" ]]; then
      push_recovered=1
      return 0
    fi
    if (( status == 1 )); then
      describe_git_error "$query_kind"
      query_reason=$reason
      report_git_error "推送到 origin/$expected_branch 的结果未确认" "$code" "$output" "$error_kind" \
        "核对远端时也没成功。${query_reason}本地提交仍保留。为避免重复推送，已停止。恢复后先核对远端分支。" \
        "$query_code" "$query_output"
      return 1
    fi
    if (( attempt == max_attempts )); then
      report_git_error "推送到 origin/$expected_branch 失败" "$code" "$output" "$error_kind" \
        '已重试 2 次，核对时远端未指向本次提交。本地提交仍保留。'
      return 1
    fi
    retry_notice "$error_kind" "$attempt" || return 1
  done
}

push_head() {
  local expected_branch=$1 expected_url=$2 head=$3 hook_status=$4
  local ref="refs/heads/$expected_branch" remote_tip output flag refs summary base
  local receipt_range='' hook_confirmed=0 push_recovered query_code query_output query_kind
  check_target "$expected_branch" "$expected_url" "$head" push || return 1
  if [[ $hook_status == verified ]]; then
    hook_confirmed=1
  fi
  if (( hook_confirmed )) || [[ $hook_status &&
      $(git rev-parse --verify -q "refs/remotes/origin/$expected_branch") == "$head" ]]; then
    # 钩子可能已经推送。查到相同的目标提交时省去重复推送。
    if read_remote_tip "$expected_url" "$ref" && [[ $remote_tip == "$head" ]]; then
      ok "已核实 origin/$expected_branch 已由提交钩子同步。"
      show_commit_line '远端最新提交' "$remote_tip"
      info '钩子未提供推送前的远端提交号，无法核算本次同步数量。'
      result_menu "$head" '' "$expected_branch" "$expected_url"
      return 0
    elif (( hook_confirmed )); then
      line "$yellow" '部分成功' "提交钩子报告已推送 origin/$expected_branch，助手未能确认目标仍指向本次提交。"
      if [[ $remote_tip ]]; then show_commit_line '远端最新提交' "$remote_tip"; fi
      result_menu "$head" '' "$expected_branch" "$expected_url"
      return 0
    fi
    check_target "$expected_branch" "$expected_url" "$head" push || return 1
  fi

  push_with_retry "$expected_branch" "$expected_url" "$head" "$ref" || return 1
  if (( push_recovered )); then
    ok "断线后已核实 origin/$expected_branch 收到了本次提交。"
    show_commit_line '远端最新提交' "$remote_tip"
    info '连接中断时未收到完整推送回执，无法核算本次同步数量。'
    result_menu "$head" '' "$expected_branch" "$expected_url"
    return 0
  fi
  local did_verify=0 short=${head:0:8}
  if read_remote_tip "$expected_url" "$ref"; then did_verify=1; fi
  if (( did_verify )) && [[ $remote_tip == "$head" ]]; then
    ok "已同步到 origin/$expected_branch（$short）。"
  elif (( did_verify )); then
    line "$yellow" '部分成功' "推送命令成功，核对时 origin/$expected_branch 指向了其他提交。"
  else
    line "$yellow" '部分成功' "推送命令成功，暂时无法核实 origin/$expected_branch 的最新提交。"
  fi
  if (( did_verify )); then show_commit_line '远端最新提交' "$remote_tip"; fi
  while IFS=$'\t' read -r flag refs summary; do
    [[ $refs == "$ref:$ref" ]] || continue
    case $flag in
      ' ')
        base=${summary%%..*}
        if [[ $base =~ ^[a-f0-9]{4,64}$ ]]; then show_push_range "$base" "$head"
        else info 'Git 未提供可识别的推送范围。'; fi ;;
      '=') printf '本次同步      0 个提交（推送时远端已指向同一提交）\n' ;;
      '*')
        info '远端新建了该分支。下面显示分支最近的提交。'
        show_commit_list "$head" 5 ;;
    esac
  done <<< "$output"
  result_menu "$head" "$receipt_range" "$expected_branch" "$expected_url"
  return 0
}

pull_snapshot() {
  local marker path index status
  for marker in MERGE_HEAD CHERRY_PICK_HEAD REVERT_HEAD rebase-merge rebase-apply sequencer; do
    path=$(git rev-parse --git-path "$marker" 2>/dev/null) || return 1
    [[ ! -e $path ]] || return 1
  done
  index=$(git ls-files --stage -z 2>/dev/null | git hash-object --stdin 2>/dev/null) || return 1
  status=$(GIT_OPTIONAL_LOCKS=0 git status --porcelain=v1 -z --untracked-files=all 2>/dev/null |
    git hash-object --stdin 2>/dev/null) || return 1
  printf '%s %s\n' "$index" "$status"
}

pull_head() {
  local expected_branch=$1 expected_url=$2 head=$3 snapshot attempt code output error_kind
  local -a args=(pull --no-rebase --ff-only --no-tags --no-recurse-submodules origin "refs/heads/$expected_branch")
  snapshot=$(pull_snapshot) || snapshot=''
  for ((attempt=1; attempt<=max_attempts; attempt++)); do
    check_target "$expected_branch" "$expected_url" "$head" pull || return 1
    if (( attempt > 1 )) && [[ ! $snapshot || $(pull_snapshot) != "$snapshot" ]]; then
      fail '本地状态有变化，已停止重试。请查看工作区和提交记录后再继续。'
      return 1
    fi
    show_command "${args[@]}"
    if output=$(invoke_git "${args[@]}" 2>&1); then
      ok "拉取完成，当前提交 $(git rev-parse --short HEAD)。"
      return 0
    else
      code=$?
    fi
    classify_git_error "$output"
    if (( code == 130 )); then error_kind=cancelled; fi
    if ! is_transient "$error_kind"; then
      report_git_error '拉取失败' "$code" "$output" "$error_kind" '请先核对工作区和当前提交。'
      return 1
    elif (( attempt == max_attempts )); then
      report_git_error '拉取失败' "$code" "$output" "$error_kind" '已重试 2 次，请在网络恢复后重试。'
      return 1
    elif [[ ! $snapshot || $(pull_snapshot) != "$snapshot" ]]; then
      report_git_error '拉取失败' "$code" "$output" "$error_kind" '无法确认本地状态未变，已停止重试。'
      return 1
    fi
    retry_notice "$error_kind" "$attempt" || return 1
  done
}

manual_sync() {
  local direction=$1 branch url head expected_url expected_branch
  current_feature && origin_url "$direction" || return 0
  head=$(git rev-parse --verify -q HEAD) || { fail '请先创建提交。'; return; }
  expected_url=$url expected_branch=$branch
  if [[ $direction == push ]]; then
    show_target '推送到'
    show_commit_line '最近本地提交' "$head"
    preview_pending "$head" "$branch" "$url"
    confirm "确认推送 ${head:0:8}？" || return 0
    push_head "$expected_branch" "$expected_url" "$head" ''
  else
    show_target '拉取' pull
    confirm '确认拉取？仅允许快进，本地和远端分叉时会停止。' || return 0
    pull_head "$expected_branch" "$expected_url" "$head"
  fi
}

commit_menu() {
  local mode=$1 branch url='' expected_branch expected_url='' before snapshot file summary message head result first
  local code error_kind effect entry
  local -a files messages
  current_feature || return 0
  expected_branch=$branch
  before=$(git rev-parse --verify -q HEAD)
  printf '\n当前分支  %s\n' "$(label "$branch")"
  show_commit_line '最近本地提交' "$before"
  show_worktree_summary preview
  snapshot=$(git ls-files --stage | git hash-object --stdin) || { fail '无法读取暂存区。'; return; }
  list_files staged || return
  files=("${paths[@]}")
  if (( ${#files[@]} == 0 )); then info '没有已暂存的改动，请到「整理文件」选择「暂存文件」。'; return; fi
  printf '\n将提交 %d 个暂存文件\n' "${#files[@]}"
  for file in "${files[@]}"; do
    if ! shareable "$file"; then fail "请先取消暂存私有或临时文件 $(label "$file")"; return; fi
    printf '  - %s\n' "$(label "$file")"
  done
  if [[ $mode == push ]] || git remote get-url origin >/dev/null 2>&1; then
    origin_url push || return
    expected_url=$url
    if [[ $mode == push ]]; then show_target '推送到'
    else show_target '项目钩子达到条件时会自动推送到'; fi
    preview_pending "$before" "$branch" "$url"
    if [[ $mode == push ]]; then info '本次新提交也会加入推送。'; fi
  fi
  first=${files[0]##*/}
  summary=$(label "$first")
  if (( ${#files[@]} > 1 )); then summary+=" 等 ${#files[@]} 个文件"; fi
  messages=("chore: 更新 $summary" "feat: 更新 $summary" "fix: 修复 $summary" \
    "docs: 更新 $summary" "refactor: 整理 $summary" "test: 更新 $summary")
  pick_item '选择提交说明（根据暂存文件生成，请选合适的一条）' "${messages[@]}" || return 0
  message=${messages[choice-1]}
  printf '\n提交说明  %s\n' "$message"
  if [[ $mode == push ]]; then confirm '确认提交并推送？' || return 0
  else confirm '确认提交？' || return 0; fi
  if [[ -n $expected_url ]]; then
    check_target "$expected_branch" "$expected_url" "$before" push || return
  elif ! current_feature || [[ $branch != "$expected_branch" || $(git rev-parse --verify -q HEAD) != "$before" ]] ||
    git remote get-url origin >/dev/null 2>&1; then
    fail '分支、提交号或远端配置有变化，请重新确认。'
    return
  fi
  if [[ $(git ls-files --stage | git hash-object --stdin) != "$snapshot" ]]; then
    fail '暂存内容有变化，请重新确认。'
    return
  fi
  show_command commit -m "$message"
  if result=$(invoke_git commit -m "$message" 2>&1); then
    head=$(git rev-parse --verify -q HEAD) || { fail 'Git 报告提交成功，但无法读取提交号。'; return; }
  else
    code=$?
    classify_git_error "$result"
    head=$(git rev-parse --verify -q HEAD)
    effect='没有发现新的本地提交。请查看暂存内容，处理后再提交。'
    if [[ $head != "$before" ]]; then
      effect='当前提交号发生了变化。请先核对提交记录，避免重复提交。'
    fi
    report_git_error '提交命令未正常完成' "$code" "$result" "$error_kind" "$effect"
    return 1
  fi
  local hook_status
  hook_status=$(python -I scripts/auto-version.py sync-receipt --head "$head" --status-only 2>/dev/null) || hook_status=''
  if [[ $hook_status == deferred ]]; then
    info '自动同步等待下次提交。'
  fi
  ok "已在 $expected_branch 创建本地提交。"
  show_commit_receipt "$head"
  if [[ $mode == push ]]; then
    if push_head "$expected_branch" "$expected_url" "$head" "$hook_status"; then return 0; fi
    line "$yellow" '部分成功' "本地提交 ${head:0:8} 已保存，远端推送未确认。"
  elif [[ $hook_status == verified && $expected_url ]]; then
    if push_head "$expected_branch" "$expected_url" "$head" "$hook_status"; then return 0; fi
    info '提交钩子报告已同步，但当前目标已变化，请单独核对。'
  elif [[ $hook_status == unverified ]]; then
    line "$yellow" '部分成功' '本地提交已保存，项目自动同步未确认。'
    classify_git_error "$result"
    report_git_error '项目自动同步未确认' '未提供' "$result" "$error_kind" \
      '可在「提交与同步 → 推送」中单独重试，无需重新提交。'
  fi
  result_menu "$head" '' "$expected_branch" "$expected_url"
}

branch_overview() {
  local scope=$1 current rows ref symbolic detail marker
  local -i shown=0
  local -a roots
  case $scope in
    local) roots=(refs/heads/); printf '\n最近本地分支（最多 5 个）\n' ;;
    remote) roots=(refs/remotes/); printf '\n最近远端分支（本地记录，最多 5 个）\n' ;;
  esac
  current=$(git symbolic-ref -q HEAD)
  rows=$(git for-each-ref --sort=refname --sort=-committerdate \
    --format='%(refname)%1f%(symref)%1f%(objectname:short)  %(committerdate:short)  %(subject)' "${roots[@]}") ||
    { fail '读取分支列表失败。'; return; }
  while IFS=$'\x1f' read -r ref symbolic detail; do
    [[ $ref && ! $symbolic ]] || continue
    marker=' '
    [[ $ref == "$current" ]] && marker='*'
    printf '  %s %s\n      %s\n' "$marker" "$(label "${ref#"${roots[0]}"}")" "$(label "$detail")"
    if (( ++shown == 5 )); then break; fi
  done <<< "$rows"
  if (( ! shown )); then info '暂无分支记录。'; fi
}

branch_details() {
  local rows ref symbolic short track upstream detail
  local -a refs=() names=()
  rows=$(git for-each-ref --format='%(refname)%1f%(symref)%1f%(refname:short)' refs/heads/ refs/remotes/) ||
    { fail '读取分支列表失败。'; return; }
  while IFS=$'\x1f' read -r ref symbolic short; do
    [[ $ref && ! $symbolic ]] || continue
    refs+=("$ref")
    if [[ $ref == refs/remotes/* ]]; then short+='（远端本地记录）'; fi
    names+=("$short")
  done <<< "$rows"
  if (( ${#refs[@]} == 0 )); then info '暂无分支记录。'; return; fi
  pick_item '选择要查看的分支' "${names[@]}" || return 0
  ref=${refs[choice-1]}
  printf '\n分支  %s\n' "$(label "${names[choice-1]}")"
  detail=$(git for-each-ref --format='%(upstream:short)%1f%(upstream:trackshort)' "$ref")
  IFS=$'\x1f' read -r upstream track <<< "$detail"
  if [[ $upstream ]]; then
    printf '跟踪分支  %s %s（本地记录）\n' "$(label "$upstream")" "$track"
  elif [[ $ref == refs/heads/* ]]; then
    printf '跟踪分支  未设置\n'
  fi
  printf '最近 5 条提交\n'
  show_commit_list "$ref" 5
}

verify_result_target() {
  local branch_name=$1 target=$2 remote_tip current_url query_code query_output query_kind
  current_url=$(git remote get-url --push --all origin 2>/dev/null)
  if [[ $current_url != "$target" ]]; then
    info 'origin 推送地址已变化，请重新选择要核对的目标。'
    return
  fi
  printf '\n核对目标  origin/%s\n' "$(label "$branch_name")"
  if read_remote_tip "$target" "refs/heads/$branch_name"; then
    show_commit_line '远端最新提交' "$remote_tip"
  else
    info '未能确认目标分支的最新提交。'
  fi
}

result_menu() {
  local head=$1 range=$2 branch_name=$3 target=$4 choice
  local -a options=('本次提交明细' '最近本地分支' '最近远端分支（本地记录）')
  if [[ $target ]]; then options+=('核对远端目标分支'); fi
  while pick_item '结果详情' "${options[@]}"; do
    case $choice in
      1)
        if [[ $range ]]; then printf '\n本次同步的提交\n'; show_commit_list "$range" ''
        else run_git '查看提交详情失败' show --no-notes --no-show-signature --stat --format='%h  %cs  %s' "$head" --; fi ;;
      2) branch_overview local ;;
      3) branch_overview remote ;;
      4) verify_result_target "$branch_name" "$target" ;;
    esac
  done
}

branch_menu() {
  local action=$1 day kind base candidate name suffix refs
  local -a names=()
  if [[ $action == new ]]; then
    printf -v day '%(%Y%m%d)T' -1
    for kind in feature fix docs refactor chore; do
      base="codex/$kind-$day"
      candidate=$base suffix=1
      while git show-ref --verify --quiet "refs/heads/$candidate"; do
        candidate="$base-$((++suffix))"
      done
      names+=("$candidate")
    done
    pick_item '选择新分支名（从当前提交创建）' "${names[@]}" || return 0
    name=${names[choice-1]}
    confirm "确认新建并切换到 $name？" || return 0
    run_git '新建分支失败' switch -c "$name" && ok "已新建并切换到 $name。"
  else
    refs=$(git for-each-ref --format='%(refname:lstrip=2)' refs/heads/) || { fail '读取分支失败。'; return; }
    if [[ ! $refs ]]; then info '暂无可切换的本地分支。'; return; fi
    mapfile -t names <<< "$refs"
    pick_item '选择要切换的本地分支' "${names[@]}" || return 0
    name=${names[choice-1]}
    confirm "确认切换到 $name？" || return 0
    run_git '切换分支失败' switch -- "$name" && ok "当前分支为 $name。"
  fi
}

view_menu() {
  local choice
  while pick_item '查看' '工作区状态' '查看改动' '查看历史'; do
    case $choice in
      1)
        if pick_item '查看工作区状态' '简明状态' '详细状态' '忽略文件也列出'; then
          case $choice in
            1) run_git '读取工作区状态失败' status --short --branch ;;
            2) run_git '读取工作区状态失败' status ;;
            3) run_git '读取工作区状态失败' status --short --branch --ignored ;;
          esac
        fi ;;
      2) diff_menu ;;
      3)
        if ! git rev-parse --verify -q HEAD >/dev/null; then info '暂无提交。'
        elif pick_item '查看提交历史' '最近 5 条' '最近 15 条' '最近 30 条（含分支图）'; then
          case $choice in
            1) run_git '读取提交历史失败' log -5 --oneline --decorate ;;
            2) run_git '读取提交历史失败' log -15 --oneline --decorate ;;
            3) run_git '读取提交历史失败' log -30 --oneline --decorate --graph --all ;;
          esac
        fi ;;
    esac
  done
}

files_menu() {
  local choice
  while pick_item '整理文件' '暂存文件' '取消暂存'; do
    case $choice in
      1) stage_menu ;;
      2) index_menu unstage ;;
    esac
  done
}

sync_menu() {
  local choice
  while pick_item '提交与同步' '提交' '推送' '提交并推送' '拉取'; do
    case $choice in
      1) commit_menu local ;;
      2) manual_sync push ;;
      3) commit_menu push ;;
      4) manual_sync pull ;;
    esac
  done
}

branches_menu() {
  local choice
  while pick_item '分支' '查看分支' '新建并切换分支' '切换分支'; do
    case $choice in
      1)
        if pick_item '查看分支' '最近本地分支' '最近远端分支（本地记录）' \
          '全部分支和跟踪关系' '按分支查看提交详情'; then
          case $choice in
            1) branch_overview local ;;
            2) branch_overview remote ;;
            3) run_git '读取分支列表失败' branch --all -vv ;;
            4) branch_details ;;
          esac
        fi ;;
      2) branch_menu new ;;
      3) branch_menu switch ;;
    esac
  done
}

main() {
  local script_dir root choice=0
  local -a paths=()
  script_dir=$(cd -- "$(dirname -- "$0")" && pwd) || return 1
  root=$(git -C "$script_dir" rev-parse --show-toplevel 2>/dev/null) || {
    fail '找不到脚本所在的 Git 仓库。请确认 Git 已安装，并从仓库内运行脚本。'
    return 1
  }
  cd -- "$root" || return 1
  printf '%sLineToIO Git 助手%s\n工作区  %s\n' "$cyan" "$reset" "$root"
  while true; do
    select_menu "当前分支  $(git symbolic-ref --quiet --short HEAD || printf '未选择分支')" \
      '退出' pick '查看' '整理文件' '提交与同步' '分支'
    case $choice in
      0) printf '已退出 Git 助手。\n'; return 0 ;;
      1) view_menu ;;
      2) files_menu ;;
      3) sync_menu ;;
      4) branches_menu ;;
    esac
  done
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then main "$@"; fi
