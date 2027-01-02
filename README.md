# Winc Archive Preview

用 Rust 开发的 Winc 本地文件预览插件。插件 ID 为 `sorosunrain.archive-preview`。

[中文说明](plugins/archive-preview/README.zh-CN.md) · [English](plugins/archive-preview/README.md) · [Winc 插件协议](https://winc.si/schema/plugin.schema.json)

## 安装

在 [Releases](https://github.com/sorosunrain/winc-archive-preview/releases) 下载 `sorosunrain.archive-preview-<版本>.zip`，在 Winc 的「设置 → 插件 → 添加插件」中选择它，确认权限后启用。四个按系统和架构命名的程序包由 Winc 按需下载。市场收录后，也可以在高于 0.4.0 的 Winc 中搜索插件 ID。

## 本地构建

需要 Rust stable（rustup）、Python 3 和 Winc 0.4.0 或以上版本。以下命令适用于安装了 Xcode Command Line Tools 的 macOS。运行插件无需 Python 或 Android SDK。

```sh
rustup target add --toolchain stable aarch64-apple-darwin x86_64-apple-darwin
cargo test --locked
python3 scripts/package.py
python3 tests/smoke.py
```

Windows 需要 MSVC 的 x64 和 ARM64 生成工具、CMake 以及 7-Zip。使用 `rustup target add --toolchain stable x86_64-pc-windows-msvc aarch64-pc-windows-msvc` 后，依次执行 `cargo test --locked`、`python scripts/build.py` 和 `python tests/smoke.py`。

在 macOS 上，在 Winc「设置 → 插件 → 添加插件」选择 `dist` 内的 macOS 通用 ZIP。确认权限后自行启用。测试使用模拟 Winc 宿主，传入可选的 `--apk FILE` 可以额外检查实际 APK 的渲染。`7zz` 仅用于生成 AES 测试样例。

## 实现

- [archive.rs](src/archive.rs) 使用 `zip` 读取目录并按需解密，使用 `flate2` 和 zlib 估算下载大小。选中的条目只在内存中展开，保留未压缩大小和目录数量上限。
- [android.rs](src/android.rs) 读取 Android 二进制 XML 与 DEX 表。格式参考 [Android 资源结构](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/libs/androidfw/include/androidfw/ResourceTypes.h) 和 [DEX 格式](https://source.android.com/docs/core/runtime/dex-format)。
- [detail.rs](src/detail.rs) 为文本、JSON、图片和二进制摘要提供预览。[page.rs](src/page.rs) 处理各个标签的浏览状态和本地文件选择，密码用 `winc/showInput` 的遮蔽模式收集。
- [ui.rs](src/ui.rs) 与 [paint.rs](src/paint.rs) 通过 `tiny-skia` 和 `ab_glyph` 绘制 Winc 画布。支持 macOS 和 Windows 的 ARM64 与 x64。
- [main.rs](src/main.rs) 处理 Winc JSON-RPC 和帧文件。程序由 Cargo 构建，Python 只用于构建流程和模拟宿主测试。安装包采用本机临时签名，无需额外运行时。

## 测试

```sh
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
python3 tests/smoke.py --program build/1.0.1/macos-arm64/archive-preview
python3 tests/smoke.py --program build/1.0.1/macos-x64/archive-preview
```

在 Apple 芯片上运行 Intel 测试需要 Rosetta。模拟宿主可选参数 `--shots` 会将实际画布保存在本机 build 目录。打包时仅收录插件目录中的文档、语言文件、清单和可执行程序。

## 发布

[GitHub Actions](.github/workflows/build.yml) 使用锁定依赖在 macOS 和 Windows 上运行原生测试并构建四个程序包。下载通过测试的构建产物后，用 `python3 scripts/pin_release.py sorosunrain/winc-archive-preview DIRECTORY` 检查文件权限、签名和架构，并将原始 ZIP 的链接、SHA-256 和字节数写入清单。提交清单后，以版本号为标签发布同一组 ZIP。市场安装由 Winc 校验下载的程序并将其放入 `.winc-bin`，本地运行 `scripts/package.py` 还可生成自带通用程序的离线包。
