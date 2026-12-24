#!/usr/bin/env bash
# 生成 Windows 便携目录（使用 Git Bash）。
source "$(dirname -- "${BASH_SOURCE[0]}")/build.sh"

package_main() {
  local profile executable cli output
  if (( $# == 1 )) && [[ $1 == --help || $1 == -h ]]; then
    printf '用法：bash scripts/package.sh [debug|release]\n无参数时打开菜单，默认选中 Release。\n'
    return
  fi
  choose_profile '打包 LineToIO' release "$@"
  if [[ -z $profile ]]; then status 33 取消 '已退出打包菜单。'; return; fi
  case ${OSTYPE:-} in
    msys*|cygwin*) ;;
    *) status 31 失败 '请在 Windows 的 Git Bash 中打包。'; return 1 ;;
  esac
  prepare_build
  executable=$(build_executable "$profile")
  cli=$(build_executable "$profile" lineto-cli)
  status 33 提示 '正在收集程序、字体和 Visual C++ 运行库。'
  if output=$(python -I -X utf8 - "$executable" "$profile" "$cli" <<'PY'
from datetime import datetime
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
from tempfile import TemporaryDirectory


def executable_arch(exe):
    # 读取 Windows EXE 的 PE 文件头，运行库必须和成品架构一致。
    with exe.open("rb") as stream:
        if stream.read(2) != b"MZ":
            raise ValueError("编译产物不是 Windows EXE。")
        stream.seek(0x3C)
        stream.seek(struct.unpack("<I", stream.read(4))[0])
        if stream.read(4) != b"PE\0\0":
            raise ValueError("编译产物缺少 PE 文件头。")
        machine = struct.unpack("<H", stream.read(2))[0]
    arch = {0x14C: "x86", 0x8664: "x64", 0xAA64: "arm64"}.get(machine)
    if arch is None:
        raise ValueError(f"无法为 EXE 架构 {machine:#06x} 选择 Visual C++ 运行库。")
    return arch


def runtime_files(arch):
    program_files = os.environ.get("ProgramFiles(x86)") or os.environ["ProgramFiles"]
    vswhere = Path(program_files) / "Microsoft Visual Studio/Installer/vswhere.exe"
    if vswhere.is_file():
        locations = subprocess.check_output([
            vswhere, "-products", "*", "-requires", "Microsoft.VisualCpp.Redist.14.Latest",
            "-sort", "-utf8", "-property", "installationPath",
        ], encoding="utf-8").splitlines()
        for location in locations:
            redist = Path(location) / "VC/Redist/MSVC"
            folders = redist.glob(f"*/{arch}/Microsoft.VC*.CRT")
            for folder in sorted(folders, key=lambda p: tuple(map(int, p.parents[1].name.split("."))), reverse=True):
                if (folder / "vcruntime140.dll").is_file():
                    return sorted(folder.glob("vcruntime*.dll"))
    raise ValueError(f"找不到 {arch} Visual C++ 可再发行文件。请通过 Visual Studio Installer 安装对应的 MSVC C++ 生成工具。")


try:
    exe = Path(sys.argv[1])
    runtime = runtime_files(executable_arch(exe))
    fonts = Path("assets/font-directory.txt").read_text(encoding="utf-8").strip()
    exports = Path("exports")
    exports.mkdir(exist_ok=True)
    timestamp = datetime.now().strftime("%Y%m%d-%H%M%S")
    with TemporaryDirectory(dir=".tmp", prefix=f"LineToIO-{sys.argv[2]}-{timestamp}-") as folder:
        stage = Path(folder)
        shutil.copy2(exe, stage / "LineToIO.exe")
        shutil.copy2(Path(sys.argv[3]), stage / "lineto-cli.exe")
        shutil.copytree(Path("assets") / fonts, stage / fonts)
        for dll in runtime:
            shutil.copy2(dll, stage / dll.name)
        output = stage.rename(exports / stage.name)
    sys.stdout.write(str(output.resolve()))
except (OSError, ValueError, struct.error, subprocess.CalledProcessError) as error:
    sys.exit(str(error))
PY
  ); then
    status 32 成功 "打包目录：$output"
    status 33 提示 '打开目录里的 LineToIO.exe 即可启动。'
    status 33 提示 '在终端运行 lineto-cli.exe --help 可查看自动化用法。'
  else
    status 31 失败 '打包未完成，请查看上方报错。'
    return 1
  fi
}

package_main "$@"
