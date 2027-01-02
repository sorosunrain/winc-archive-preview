mod android;
mod archive;
mod detail;
mod page;
mod paint;
mod ui;

use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use page::Page;
use paint::{Fonts, PaintBox};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs::OpenOptions,
    io::{self, BufRead, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use zeroize::Zeroizing;

static CHINESE: AtomicBool = AtomicBool::new(true);
pub fn tr(zh: &'static str, en: &'static str) -> &'static str {
    if CHINESE.load(Ordering::Relaxed) {
        zh
    } else {
        en
    }
}

fn send(value: Value) -> Result<()> {
    let data = serde_json::to_vec(&value)?;
    let mut out = io::stdout().lock();
    write!(out, "Content-Length: {}\r\n\r\n", data.len())?;
    out.write_all(&data)?;
    out.flush()?;
    Ok(())
}
fn receive(input: &mut impl BufRead) -> Result<Option<Value>> {
    let mut n = None;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        if line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                n = Some(value.trim().parse::<usize>()?)
            }
        }
    }
    let len = n.context("Missing message length")?;
    ensure!((1..=16 * 1024 * 1024).contains(&len));
    let mut raw = Zeroizing::new(vec![0; len]);
    input.read_exact(&mut raw)?;
    Ok(Some(serde_json::from_slice(&raw)?))
}
fn notify(tab: u64, method: &str, mut args: Value) -> Result<()> {
    args["tab"] = tab.into();
    args["page"] = "archive".into();
    send(json!({"jsonrpc":"2.0","method":format!("winc/{method}"),"params":args}))
}

// Windows also supplies a pre-created frame. Keep the parent open without
// delete sharing, reject reparse points, and validate the actual file handle.
#[cfg(windows)]
pub(crate) fn write_frame(path: &Path, data: &[u8]) -> Result<()> {
    use std::os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        FILE_SHARE_WRITE,
    };
    ensure!(path.is_absolute());
    let dir = path.parent().context("No frame directory")?;
    ensure!(dir
        .file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with("winc-view-")));
    ensure!(path
        .file_name()
        .is_some_and(|n| !n.to_string_lossy().contains(':')));
    let folder = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir)?;
    let parent = folder.metadata()?;
    ensure!(parent.is_dir() && parent.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0);
    let mut file = OpenOptions::new()
        .write(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file()
            && meta.len() == 0
            && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
    );
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle remains open and info is writable for the entire call.
    ensure!(unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } != 0);
    ensure!(info.nNumberOfLinks == 1);
    file.write_all(data)?;
    Ok(())
}

// Preserve the host's pre-created inode. Do not follow links, create, or truncate files.
#[cfg(unix)]
fn write_frame(path: &Path, data: &[u8]) -> Result<()> {
    use std::ffi::CString;
    use std::os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawFd, FromRawFd},
    };
    ensure!(path.is_absolute());
    let dir = path.parent().context("No frame directory")?;
    ensure!(dir
        .file_name()
        .is_some_and(|n| n.as_bytes().starts_with(b"winc-view-")));
    let folder = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(dir)?;
    let metadata = folder.metadata()?;
    // SAFETY: geteuid has no pointer arguments or preconditions.
    let owner = unsafe { libc::geteuid() };
    ensure!(metadata.uid() == owner && metadata.mode() & 0o077 == 0);
    let name = CString::new(path.file_name().context("Missing name")?.as_bytes())?;
    // SAFETY: the parent descriptor and NUL-terminated basename are live for this call.
    let fd = unsafe {
        libc::openat(
            folder.as_raw_fd(),
            name.as_ptr(),
            libc::O_WRONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
        )
    };
    ensure!(fd >= 0);
    // SAFETY: openat returned a fresh descriptor. The File is its sole owner.
    let mut file = unsafe { std::fs::File::from_raw_fd(fd) };
    let meta = file.metadata()?;
    ensure!(meta.is_file() && meta.uid() == owner && meta.len() == 0 && meta.nlink() == 1);
    file.write_all(data)?;
    Ok(())
}

struct Tab {
    page: Option<Page>,
    path: std::path::PathBuf,
}
struct Host {
    tabs: HashMap<u64, Tab>,
    next: i64,
    fonts: Fonts,
    dark: bool,
}
impl Host {
    fn dialog(&mut self, tab: u64) -> Result<()> {
        if let Some(p) = self.tabs.get_mut(&tab).and_then(|s| s.page.as_mut()) {
            if let Some((action, method, params)) = p.ask.take() {
                self.next += 1;
                p.waiting = Some((self.next, action));
                send(
                    json!({"jsonrpc":"2.0","id":self.next,"method":format!("winc/{method}"),"params":params}),
                )?;
            }
        }
        Ok(())
    }
    fn close(&mut self, tab: u64) -> Result<()> {
        if let Some((id, _)) = self
            .tabs
            .remove(&tab)
            .and_then(|t| t.page)
            .and_then(|p| p.waiting)
        {
            send(json!({"jsonrpc":"2.0","method":"$/cancelRequest","params":{"id":id}}))?;
        }
        Ok(())
    }
    fn open(&mut self, tab: u64, params: &Value) -> Result<()> {
        self.close(tab)?;
        let path = Path::new(params["path"].as_str().unwrap_or(""));
        if !path.is_absolute() || !params["remote"].is_null() {
            return notify(
                tab,
                "render",
                json!({"nodes":[{"type":"text","tone":"warning","text":tr("请选择本机文件。","Choose a local APK or ZIP file.")}]}),
            );
        }
        notify(
            tab,
            "render",
            json!({"nodes":[{"type":"canvas","id":"browser","version":1,"formats":["rgbaFile","rgbaBase64"],
           "label":tr("压缩包预览。方向键选择或展开，按 / 查找文件。","Archive preview. Use arrow keys to navigate and / to find files.")}]}),
        )?;
        let page = Page::open(path).ok();
        self.tabs.insert(
            tab,
            Tab {
                page,
                path: path.to_owned(),
            },
        );
        self.dialog(tab)?;
        notify(tab, "redrawCanvas", json!({"id":"browser"}))
    }
    fn frame(&mut self, tab: u64, params: &Value) -> Result<Value> {
        ensure!(params["page"] == "archive" && params["id"] == "browser");
        let view = self.tabs.get_mut(&tab).context("Page closed")?;
        let w = params["width"].as_u64().unwrap_or(0);
        let h = params["height"].as_u64().unwrap_or(0);
        let scale = params["scale"].as_f64().unwrap_or(0.);
        ensure!((1..=8192).contains(&w) && (1..=8192).contains(&h) && (0.2..=16.).contains(&scale));
        let inline = params["format"] == "rgbaBase64";
        ensure!(inline || params["format"] == "rgbaFile");
        let pixels = if inline { 190 * 1024 } else { 16 * 1024 * 1024 };
        let factor = (pixels as f64 / (w * h) as f64).sqrt().min(1.);
        let width = ((w as f64 * factor) as u32).max(1);
        let height = ((h as f64 * factor) as u32).max(1);
        let mut c = PaintBox::new(
            width,
            height,
            (scale * factor) as f32,
            self.dark,
            &mut self.fonts,
        )
        .context("Could not allocate canvas")?;
        let events = params["events"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if view.page.is_none() && events.iter().any(|e| e["key"] == "r") {
            view.page = Page::open(&view.path).ok()
        }
        if let Some(page) = view.page.as_mut() {
            ui::render(page, &mut c, events)
        } else {
            c.text(
                tr(
                    "无法读取此压缩包，文件可能已损坏或过大。",
                    "Unreadable, damaged or oversized archive.",
                ),
                12.,
                c.h / 2. - 10.,
                c.w - 24.,
                paint::FG,
                14.,
                0,
                0.5,
            );
            c.text(
                tr("按 R 重新加载", "Press R to retry"),
                12.,
                c.h / 2. + 18.,
                c.w - 24.,
                paint::MUTED,
                12.,
                0,
                0.5,
            );
        }
        if inline {
            return Ok(json!({"width":width,"height":height,"data":STANDARD.encode(c.pix.data())}));
        }
        let target = &params["target"];
        ensure!(target["remote"].is_null());
        let token = target["token"].as_u64().context("Missing frame token")?;
        let file = Path::new(target["path"].as_str().context("Missing frame file")?);
        write_frame(file, c.pix.data())?;
        Ok(json!({"width":width,"height":height,"token":token,"bytes":c.pix.data().len()}))
    }
    fn handle(&mut self, mut message: Value) -> Result<()> {
        let Some(method) = message["method"].as_str() else {
            if let Some(id) = message["id"].as_i64() {
                let mut updated = None;
                for (&tab, slot) in self.tabs.iter_mut() {
                    let Some(p) = slot.page.as_mut() else {
                        continue;
                    };
                    if let Some((_, action)) = p.waiting.filter(|(i, _)| *i == id) {
                        p.reply(action, message["result"].take());
                        updated = Some(tab);
                        break;
                    }
                }
                if let Some(tab) = updated {
                    self.dialog(tab)?;
                    notify(tab, "redrawCanvas", json!({"id":"browser"}))?
                }
            }
            return Ok(());
        };
        let params = &message["params"];
        if method == "winc/initialize" {
            self.dark = params["appearance"]["dark"].as_bool().unwrap_or(true);
            CHINESE.store(
                params["locale"].as_str().unwrap_or("zh").starts_with("zh"),
                Ordering::Relaxed,
            );
            return Ok(());
        }
        if method == "winc/appearanceChanged" {
            if let Some(dark) = params["dark"].as_bool().filter(|d| *d != self.dark) {
                self.dark = dark;
                for &tab in self.tabs.keys() {
                    notify(tab, "redrawCanvas", json!({"id":"browser"}))?;
                }
            }
            return Ok(());
        }
        let tab = params["tab"].as_u64().unwrap_or(0);
        if let Some(id) = message.get("id") {
            if method == "winc/canvasFrame" {
                let result = self.frame(tab, params);
                self.dialog(tab)?;
                match result {
                    Ok(r) => send(json!({"jsonrpc":"2.0","id":id,"result":r})),
                    Err(_) => send(
                        json!({"jsonrpc":"2.0","id":id,"error":{"code":-32800,"message":"Frame unavailable"}}),
                    ),
                }
            } else {
                send(
                    json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Unknown request"}}),
                )
            }
        } else if params["page"] == "archive" {
            match method {
                "winc/pageOpened" | "winc/pageMoved" => self.open(tab, params),
                "winc/pageClosed" => self.close(tab),
                _ => Ok(()),
            }
        } else {
            Ok(())
        }
    }
}
fn main() -> Result<()> {
    let mut host = Host {
        tabs: HashMap::new(),
        next: 0,
        fonts: Fonts::load()?,
        dark: true,
    };
    let mut input = io::stdin().lock();
    while let Some(msg) = receive(&mut input)? {
        if msg["method"] == "winc/exit" {
            break;
        }
        host.handle(msg)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
