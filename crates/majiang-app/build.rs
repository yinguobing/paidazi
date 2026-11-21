//! 只在 Windows 上做事：把 `assets/icons/icon.ico` 塞进 exe 的资源段。
//!
//! 为什么需要：窗口图标（`icon.rs`）只管运行时的标题栏/任务栏；资源管理器里那个
//! exe 文件图标是**编译期嵌进资源段**的，不嵌就永远是白纸图标。
//!
//! 交叉编译到 Windows 时（在 Linux 上）这段不会执行（`cfg(windows)` 看的是宿主），
//! 所以 Windows 包一律在 `windows-latest` 上打（见 `.github/workflows/release.yml`）。

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icons/icon.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icons/icon.ico");
        res.set("ProductName", "Paidazi");
        res.set("FileDescription", "Paidazi - 3D mahjong");
        res.set("LegalCopyright", "Yin Guobing");
        if let Err(e) = res.compile() {
            // 图标塞不进去不该让整个构建失败：窗口图标还有运行时那一条路兜着
            println!("cargo:warning=Windows 图标嵌入失败（{e}）");
        }
    }
}
