# APK & ZIP Preview

Open a local APK or ZIP directly in Winc on Apple silicon or Intel Macs. Use **Open With** to switch viewers. Expand folders, sort columns and select a file to preview its contents. Scroll each pane separately and drag the divider. Press / to find paths, the arrow keys to navigate and R to reload.

For APKs, inspect the package and version, decoded Android XML, DEX packages, classes and methods. A local ProGuard mapping can restore class names. Compare against a previous archive to see packed size changes. Text, JSON, common images and a bounded hex viewer are supported. Traditional and AES-encrypted ZIP files use a masked Winc password dialog.

## Installation

The Rust program is available for Apple silicon and Intel Macs. Once listed, search for `wp.plugin.winc.archive-preview` in Winc versions newer than 0.4.0, review the process permission and enable it. Winc checks the size and SHA-256 of the matching program. No Android SDK, Rust toolchain or external extractor is required.

## Access and privacy

The only requested process is `${'${plugin:dir}'}/.winc-bin/archive-preview` with no arguments. It runs as the current user, reads the archive and optionally a user-selected comparison file or class mapping, and draws to Winc's frame buffer. It never launches archive entries, extracts files to disk, modifies archives or contacts a network service. Passwords are held in the tab's memory only and are never put on the command line or saved in logs or settings. ZIP file names can be public even when contents are encrypted.

## Limits

Download sizes are gzip estimates. Entry sizes exclude ZIP headers and signatures. Large APKs use a bounded per-entry approximation. DEX byte counts estimate class data and bytecode, excluding some shared and debug data. Single-volume ZIP and ZIP64 only, up to 120,000 entries and 48 MB of central directory data. Individual previews are capped at 32 MB, or 72 MB for DEX. Text and hex views show at most 512 KB and 64 KB respectively. The Rust zip library handles stored, Deflate, Deflate64, BZip2 and Zstandard entries.
