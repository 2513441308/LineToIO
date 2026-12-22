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

run_git() {
  local code
  show_command "$@"
  "${git_cmd[@]}" "$@"
  code=$?
  (( code == 0 )) || fail "Git 退出码 $code，请查看上方原因。"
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
  mapfile -d '' -t paths < <("${git_cmd[@]}" "$@" && printf '\0')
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
      1) run_git diff --no-ext-diff --no-textconv ;;
      2) run_git diff --cached --no-ext-diff --no-textconv ;;
      3|4)
        mode=modified
        if (( choice == 4 )); then mode=staged; opts=(--cached); fi
        list_files "$mode" || continue
        if (( ${#paths[@]} == 0 )); then info '这一组没有改动。'; continue; fi
        pick_item '选择文件' "${paths[@]}" || continue
        file=${paths[choice-1]}
        run_git --literal-pathspecs diff "${opts[@]}" --no-ext-diff --no-textconv -- "$file"
        ;;
      5) run_git ls-files --others --exclude-standard ;;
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
        if run_git --literal-pathspecs "${action[@]}" -- "${chosen[@]}"; then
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
  url=$(git remote get-url --all "${flags[@]}" origin) || { fail '找不到 origin 远端。'; return; }
  if [[ ! $url || $url == *$'\n'* ]]; then fail 'origin 需要有且仅有一个适用的地址。'; return; fi
}

safe_url() {
  if [[ $1 =~ ^([[:alpha:]][[:alnum:]+.-]*://)[^/@]+@(.*)$ ]]; then
    printf '%s***@%s' "${BASH_REMATCH[1]}" "${BASH_REMATCH[2]}"
  else
    printf '%s' "$1"
  fi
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

read_remote_tip() {
  local target=$1 ref=$2 shown output code
  remote_tip=''
  shown=$(safe_url "$target")
  # 已解析的推送地址若再次被 insteadOf 改写，就无法保证查询的是同一目标。
  if [[ $(git ls-remote --get-url -- "$target" 2>/dev/null) != "$target" ]]; then
    info '查询地址会被 Git 再次改写，无法确认是同一个远端。'
    return 1
  fi
  show_command ls-remote --exit-code --refs -- "$shown" "$ref"
  output=$("${git_cmd[@]}" ls-remote --exit-code --refs -- "$target" "$ref" 2>&1)
  code=$?
  if (( code == 2 )); then info '远端没有找到这个分支。'; return 1; fi
  if (( code )); then
    printf '%s\n' "${output//"$target"/"$shown"}"
    return 1
  fi
  # ls-remote 的模式也匹配末尾路径。这里只接受完整分支名。
  local oid name
  while IFS=$'\t' read -r oid name; do
    if [[ $name == "$ref" && $oid =~ ^([a-f0-9]{40}|[a-f0-9]{64})$ ]]; then
      remote_tip=$oid
      return 0
    fi
  done <<< "$output"
  info '远端没有返回目标分支的提交号。'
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

push_head() {
  local expected_branch=$1 expected_url=$2 head=$3 hook_report=$4
  local ref="refs/heads/$expected_branch" remote_tip output flag refs summary base
  local receipt_range='' hook_confirmed=0
  check_target "$expected_branch" "$expected_url" "$head" push || return 1
  if [[ $hook_report == *"自动同步：已核实 origin/$expected_branch = $head，计数清零"* ]]; then
    hook_confirmed=1
  fi
  if (( hook_confirmed )) || [[ $hook_report &&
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

  # --porcelain 提供服务器报告的分支更新状态和推送前的提交号。
  local -a args=(push --porcelain --no-follow-tags --recurse-submodules=no --set-upstream origin "$ref:$ref")
  show_command "${args[@]}"
  if ! output=$("${git_cmd[@]}" "${args[@]}" 2>&1); then
    printf '%s\n' "${output//"$expected_url"/"$(safe_url "$expected_url")"}"
    fail "推送到 origin/$expected_branch 失败，请查看上方原因。"
    return 1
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
    check_target "$expected_branch" "$expected_url" "$head" pull || return 0
    if run_git pull --no-rebase --ff-only --no-tags --no-recurse-submodules origin "refs/heads/$branch"; then
      ok "拉取完成，当前提交 $(git rev-parse --short HEAD)。"
    fi
  fi
}

commit_menu() {
  local mode=$1 branch url='' expected_branch expected_url='' before snapshot file summary message head result first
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
  if ! result=$("${git_cmd[@]}" commit -m "$message" 2>&1); then
    printf '%s\n' "$result"
    fail '提交失败，请查看上方原因。'
    return
  fi
  printf '%s\n' "$result"
  head=$(git rev-parse --verify HEAD) || { fail 'Git 已提交，但无法读取提交号。'; return; }
  ok "已在 $expected_branch 创建本地提交。"
  show_commit_receipt "$head"
  if [[ $mode == push ]]; then
    if push_head "$expected_branch" "$expected_url" "$head" "$result"; then return 0; fi
    line "$yellow" '部分成功' "本地提交 ${head:0:8} 已保存，远端推送未确认。"
  elif [[ $result == *"自动同步：已核实 origin/$expected_branch = $head，计数清零"* && $expected_url ]]; then
    if push_head "$expected_branch" "$expected_url" "$head" "$result"; then return 0; fi
    info '提交钩子报告已同步，但当前目标已变化，请单独核对。'
  elif [[ $result == *自动归档失败* ]]; then
    line "$yellow" '部分成功' '本地提交已保存，项目自动同步未确认。'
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
  local branch_name=$1 target=$2 remote_tip current_url
  current_url=$(git remote get-url --push --all origin)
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
        else run_git show --no-notes --no-show-signature --stat --format='%h  %cs  %s' "$head" --; fi ;;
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
    run_git switch -c "$name" && ok "已新建并切换到 $name。"
  else
    refs=$(git for-each-ref --format='%(refname:lstrip=2)' refs/heads/) || { fail '读取分支失败。'; return; }
    if [[ ! $refs ]]; then info '暂无可切换的本地分支。'; return; fi
    mapfile -t names <<< "$refs"
    pick_item '选择要切换的本地分支' "${names[@]}" || return 0
    name=${names[choice-1]}
    confirm "确认切换到 $name？" || return 0
    run_git switch -- "$name" && ok "当前分支为 $name。"
  fi
}

view_menu() {
  local choice
  while pick_item '查看' '工作区状态' '查看改动' '查看历史'; do
    case $choice in
      1)
        if pick_item '查看工作区状态' '简明状态' '详细状态' '忽略文件也列出'; then
          case $choice in
            1) run_git status --short --branch ;;
            2) run_git status ;;
            3) run_git status --short --branch --ignored ;;
          esac
        fi ;;
      2) diff_menu ;;
      3)
        if ! git rev-parse --verify -q HEAD >/dev/null; then info '暂无提交。'
        elif pick_item '查看提交历史' '最近 5 条' '最近 15 条' '最近 30 条（含分支图）'; then
          case $choice in
            1) run_git log -5 --oneline --decorate ;;
            2) run_git log -15 --oneline --decorate ;;
            3) run_git log -30 --oneline --decorate --graph --all ;;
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
            3) run_git branch --all -vv ;;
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
  root=$(git -C "$script_dir" rev-parse --show-toplevel) || { fail '找不到脚本所在的 Git 仓库。'; return 1; }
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

main
