#!/usr/bin/env bash
# 用数字操作当前仓库。需要 Bash 4.4+（Windows 使用 Git Bash）。
set -uo pipefail
export GIT_PAGER=cat

cyan='' green='' yellow='' red='' reset=''
if [[ -t 1 && ${TERM:-dumb} != dumb && ! -v NO_COLOR ]]; then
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

choose() {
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

confirm() {
  printf '\n%s\n  1  确认执行\n  0  取消\n' "$1"
  choose 1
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
  local title=$1 i=0 item
  shift
  printf '\n%s\n' "$title"
  for item; do printf '  %2d  %s\n' "$((++i))" "$(label "$item")"; done
  printf '   0  返回\n'
  choose "$#"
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
  local mode=$1 operation file mark i n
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
    printf '\n%s文件（输入文件编号可勾选或取消勾选）\n' "$operation"
    printf '   1  执行所选  %d 项\n   2  全选\n   3  清空选择\n' "${#selected[@]}"
    for ((i=0; i<n; i++)); do
      mark=' '
      [[ -v selected[i] ]] && mark=x
      printf '  %2d  [%s] %s\n' "$((i+4))" "$mark" "$(label "${files[i]}")"
    done
    printf '   0  返回\n'
    choose "$((n+3))"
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

show_target() {
  local shown=$url
  if [[ $shown =~ ^([[:alpha:]][[:alnum:]+.-]*://)[^/@]+@(.*)$ ]]; then
    shown="${BASH_REMATCH[1]}***@${BASH_REMATCH[2]}"
  fi
  line "$yellow" '目标' "$1 origin/$branch  ($(label "$shown"))"
}

check_target() {
  local expected_branch=$1 expected_url=$2 expected_head=$3 direction=$4
  current_feature && origin_url "$direction" || return 1
  if [[ $branch != "$expected_branch" || $url != "$expected_url" ||
        $(git rev-parse --verify -q HEAD) != "$expected_head" ]]; then
    fail '分支、提交号或远端地址变了，请重新确认。'
  fi
}

push_head() {
  local expected_branch=$1 expected_url=$2 head=$3 after_commit=$4
  local ref="refs/heads/$expected_branch" remote
  check_target "$expected_branch" "$expected_url" "$head" push || return 1
  # 钩子达到同步条件时可能已经推送。先确认对应远端，避免重复推送。
  if [[ $after_commit == yes && $(git rev-parse --verify -q "refs/remotes/origin/$expected_branch") == "$head" &&
        $(git remote get-url --all origin) == "$expected_url" ]]; then
    show_command ls-remote --exit-code --refs origin "$ref"
    if remote=$(git ls-remote --exit-code --refs origin "$ref") && [[ $remote == "$head"$'\t'"$ref" ]]; then
      ok "已核实 origin/$expected_branch 同步到 ${head:0:8}。"
      return 0
    fi
  fi
  run_git push --no-follow-tags --recurse-submodules=no --set-upstream origin "$ref:$ref" || return 1
  ok "origin/$expected_branch 已推送 ${head:0:8}。"
}

manual_sync() {
  local direction=$1 branch url head expected_url expected_branch
  current_feature && origin_url "$direction" || return 0
  head=$(git rev-parse --verify -q HEAD) || { fail '请先创建提交。'; return; }
  expected_url=$url expected_branch=$branch
  if [[ $direction == push ]]; then
    show_target '推送到'
    confirm "确认推送 ${head:0:8}？" || return 0
    push_head "$expected_branch" "$expected_url" "$head" no
  else
    show_target '从这里拉取'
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
  ok "本地已提交 ${head:0:8}，共 ${#files[@]} 个文件。"
  if [[ $mode == push ]]; then
    if ! push_head "$expected_branch" "$expected_url" "$head" yes; then
      line "$yellow" '部分成功' "本地提交 ${head:0:8} 已保存，远端推送未确认。"
    fi
  elif [[ $result == *自动归档失败* ]]; then
    line "$yellow" '部分成功' '本地提交已保存，项目自动同步未确认。'
  fi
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
        if pick_item '查看分支' '本地分支' '远端分支' '全部分支和跟踪关系'; then
          case $choice in
            1) run_git branch --list --verbose ;;
            2) run_git branch --remotes --verbose ;;
            3) run_git branch --all -vv ;;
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
    printf '\n当前分支  %s\n' "$(git symbolic-ref --quiet --short HEAD || printf '未选择分支')"
    cat <<'MENU'
  1  查看
  2  整理文件
  3  提交与同步
  4  分支
  0  退出
MENU
    choose 4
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
