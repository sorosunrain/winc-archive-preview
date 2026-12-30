# Winc Archive Preview

用 Rust 开发的 Winc 本地文件预览插件。插件 ID 为 `wp.plugin.winc.archive-preview`。

[中文说明](plugins/archive-preview/README.zh-CN.md) · [English](plugins/archive-preview/README.md) · [Winc 插件协议](https://winc.si/schema/plugin.schema.json)

## 本地构建

需要 macOS、Xcode Command Line Tools、Rust stable（rustup）、Python 3 和 Winc 0.4.0 或以上版本。运行插件无需 Python 或 Android SDK。

```sh
rustup target add --toolchain stable aarch64-apple-darwin x86_64-apple-darwin
cargo test --locked
python3 scripts/package.py
python3 tests/smoke.py
```

在 Winc「设置 → 插件 → 添加插件」选择 `dist` 内的 macOS 通用 ZIP。确认权限后自行启用。测试使用模拟 Winc 宿主，传入可选的 `--apk FILE` 可以额外检查实际 APK 的渲染。`7zz` 仅用于生成 AES 测试样例。

## 实现

- [archive.rs](src/archive.rs) 使用 `zip` 读取目录并按需解密，使用 `flate2` 和系统 zlib 估算下载大小。选中的条目只在内存中展开，保留未压缩大小和目录数量上限。
- [android.rs](src/android.rs) 读取 Android 二进制 XML 与 DEX 表。格式参考 [Android 资源结构](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/libs/androidfw/include/androidfw/ResourceTypes.h) 和 [DEX 格式](https://source.android.com/docs/core/runtime/dex-format)。
- [detail.rs](src/detail.rs) 为文本、JSON、图片和二进制摘要提供预览。[page.rs](src/page.rs) 处理各个标签的浏览状态和本地文件选择，密码用 `winc/showInput` 的遮蔽模式收集。
- [ui.rs](src/ui.rs) 与 [paint.rs](src/paint.rs) 通过 `tiny-skia` 和 `ab_glyph` 绘制 Winc 画布。当前发布目标仅为 macOS，兼容 Apple 芯片与 Intel。
- [main.rs](src/main.rs) 处理 Winc JSON-RPC 和帧文件。程序由 Cargo 构建，Python 只用于构建流程和模拟宿主测试。安装包采用本机临时签名，无需额外运行时。

## 测试

```sh
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
python3 tests/smoke.py --arch arm64
python3 tests/smoke.py --arch x86_64
```

在 Apple 芯片上运行 Intel 测试需要 Rosetta。模拟宿主可选参数 `--shots` 会将实际画布保存在本机 build 目录。打包时仅收录插件目录中的文档、语言文件、清单和可执行程序。
