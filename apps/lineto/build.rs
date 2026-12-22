//! 在应用旁布置随包字体，并嵌入 Windows 窗口图标。

use std::{fs, io, path::PathBuf};

const PRODUCT_NAME: &str = "LineToIO";
const FONT_DIRECTORY: &str = include_str!("../../assets/font-directory.txt");

fn main() -> io::Result<()> {
    println!("cargo:rustc-env=LINETO_PRODUCT_NAME={PRODUCT_NAME}");
    println!("cargo:rerun-if-changed=../../assets/font-directory.txt");
    copy_fonts()?;
    if std::env::var_os("CARGO_CFG_TARGET_OS").as_deref() != Some(std::ffi::OsStr::new("windows")) {
        return Ok(());
    }
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/icon.ico");
    res.set("ProductName", PRODUCT_NAME);
    res.set("FileDescription", env!("CARGO_PKG_DESCRIPTION"));
    if let Err(error) = res.compile() {
        // 交叉编译或缺少资源工具时只告警：不该因为图标让整个构建失败。
        println!("cargo:warning=嵌入 Windows 图标失败：{error}");
    }
    Ok(())
}

/// Cargo 的 OUT_DIR 位于当前 profile 的 build 子目录深处，中间层数随 Cargo 版本而变。
fn copy_fonts() -> io::Result<()> {
    let out = PathBuf::from(
        std::env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("missing Cargo OUT_DIR"))?,
    );
    let target = out
        .ancestors()
        .find(|path| path.file_name().is_some_and(|name| name == "build"))
        .and_then(|path| path.parent())
        .ok_or_else(|| io::Error::other("cannot find Cargo profile directory"))?;
    let directory = FONT_DIRECTORY.trim();
    let source = PathBuf::from("../../assets").join(directory);
    let destination = target.join(directory);
    println!("cargo:rerun-if-changed={}", source.display());
    fs::create_dir_all(&destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            let output = destination.join(entry.file_name());
            fs::copy(entry.path(), &output)?;
            // 删除已经部署的文件后，下一次 cargo build 应重新复制它。
            println!("cargo:rerun-if-changed={}", output.display());
        }
    }
    Ok(())
}
