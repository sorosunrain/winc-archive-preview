use crate::{android::Manifest, archive::*, detail::Detail, tr};
use anyhow::{ensure, Result};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Find,
    Compare,
    Reload,
    Password,
    Mapping,
    Hide,
    Sort(u8),
    Pick(usize),
    Dex(usize),
    DexSort(u8),
    Split,
    TopScroll,
    BottomScroll,
}
pub type Hit = (f32, f32, f32, f32, Action);

pub struct Page {
    pub archive: Archive,
    pub previous: Option<Archive>,
    pub tree: Tree,
    pub manifest: Manifest,
    pub selected: usize,
    pub class: Option<usize>,
    pub detail: Detail,
    pub filter: String,
    pub status: String,
    pub mapping: HashMap<String, String>,
    pub top: f32,
    pub lower: f32,
    pub horizontal: f32,
    pub fraction: f32,
    pub hits: Vec<Hit>,
    pub drag: Option<(Action, f32, f32)>,
    pub ask: Option<(Action, &'static str, Value)>,
    pub waiting: Option<(i64, Action)>,
    pub focus_lower: bool,
    pass: Option<Zeroizing<String>>,
}
impl Page {
    pub fn open(path: &Path) -> Result<Self> {
        let mut a = Archive::open(path, true)?;
        let (tree, selected) = Tree::build(&a, None)?;
        let mut manifest = Manifest::default();
        if a.apk {
            if let Some(i) = a.files.iter().position(|f| f.name == "AndroidManifest.xml") {
                if let Ok(data) = a.read(i, None, 6 * MB) {
                    manifest = Manifest::decode(&data).unwrap_or_default()
                }
            }
        }
        let detail = Detail::load(&mut a, &tree, selected, None, &HashMap::new());
        let mut p = Self {
            archive: a,
            previous: None,
            tree,
            manifest,
            selected,
            class: None,
            detail,
            filter: String::new(),
            status: String::new(),
            mapping: HashMap::new(),
            top: 0.,
            lower: 0.,
            horizontal: 0.,
            fraction: 0.555,
            hits: vec![],
            drag: None,
            ask: None,
            waiting: None,
            focus_lower: false,
            pass: None,
        };
        if p.archive.challenge.is_some() {
            p.prompt(false)
        }
        Ok(p)
    }
    pub fn locked(&self) -> bool {
        self.archive.challenge.is_some() && self.pass.is_none()
    }
    pub fn select(&mut self, i: usize) {
        if i >= self.tree.nodes.len() {
            return;
        }
        self.selected = i;
        self.class = None;
        self.lower = 0.;
        self.horizontal = 0.;
        self.focus_lower = false;
        self.detail = Detail::load(
            &mut self.archive,
            &self.tree,
            i,
            self.pass.as_ref().map(|p| p.as_str()),
            &self.mapping,
        )
    }
    fn prompt(&mut self, failed: bool) {
        if self.waiting.is_some() || self.archive.challenge.is_none() {
            return;
        }
        let title = if failed {
            tr("密码错误，请重试", "Incorrect password. Try again").to_string()
        } else {
            format!(
                "{} · {}",
                tr("输入密码", "Enter password"),
                self.archive.filename().chars().take(45).collect::<String>()
            )
        };
        self.ask = Some((
            Action::Password,
            "showInput",
            json!({"title":title,"value":"","placeholder":tr("密码","Password"),"password":true}),
        ))
    }
    fn compare(&mut self, old: Option<Archive>) -> Result<()> {
        let (mut t, first) = Tree::build(&self.archive, old.as_ref())?;
        let original = self.tree.nodes[self.selected].index;
        let selected = t
            .nodes
            .iter()
            .position(|n| n.index.is_some() && n.index == original)
            .unwrap_or(first);
        t.reveal(selected);
        t.rebuild("");
        self.tree = t;
        self.previous = old;
        self.filter.clear();
        self.top = 0.;
        self.status.clear();
        self.select(selected);
        Ok(())
    }
    fn read_map(&mut self, path: &Path) -> Result<()> {
        let m = path.metadata()?;
        ensure!(m.is_file() && m.len() <= 24 * MB);
        let text = std::fs::read_to_string(path)?;
        let mut map = HashMap::new();
        for line in text
            .lines()
            .filter(|l| !l.starts_with([' ', '\t', '#']) && l.len() < 1024)
        {
            if let Some((name, alias)) = line.strip_suffix(':').and_then(|s| s.split_once(" -> ")) {
                if !alias.is_empty() && !name.is_empty() {
                    map.insert(alias.to_owned(), name.to_owned());
                }
            }
        }
        ensure!(!map.is_empty());
        self.mapping = map;
        self.select(self.selected);
        Ok(())
    }
    pub fn reply(&mut self, action: Action, mut result: Value) {
        self.waiting = None;
        self.status.clear();
        match action {
            Action::Password => {
                let Value::String(value) = result["value"].take() else {
                    return;
                };
                let pass = Zeroizing::new(value);
                let Some(mut probe) = self.archive.challenge else {
                    return;
                };
                if let Some(id) = self.tree.nodes[self.selected].index {
                    if self.archive.files[id].locked
                        && (self.pass.is_some() || self.archive.files[id].raw < 8 * MB)
                    {
                        probe = id
                    }
                }
                match self.archive.read(probe, Some(pass.as_str()), 72 * MB) {
                    Ok(_) => {
                        self.pass = Some(pass);
                        self.select(self.selected)
                    }
                    Err(Problem::Large) => {
                        self.status = tr(
                            "加密文件超过 72 MB 预览上限",
                            "Encrypted file exceeds 72 MB preview limit",
                        )
                        .into()
                    }
                    Err(Problem::Changed) => {
                        self.status =
                            tr("文件已变化，请刷新", "File changed. Reload to continue.").into()
                    }
                    Err(_) => {
                        self.status = tr(
                            "密码不正确或文件已损坏",
                            "Incorrect password or damaged entry",
                        )
                        .into();
                        self.prompt(true)
                    }
                }
            }
            Action::Find => {
                if let Some(s) = result["value"].as_str() {
                    self.filter = s.trim().chars().take(240).collect();
                    self.top = 0.;
                    self.tree.rebuild(&self.filter);
                    if !self.filter.is_empty() {
                        if let Some(&id) = self.tree.visible.first() {
                            self.select(id)
                        }
                    }
                }
            }
            Action::Compare | Action::Mapping => {
                let Some(path) = result["paths"][0].as_str().map(PathBuf::from) else {
                    return;
                };
                if action == Action::Compare {
                    if Archive::open(&path, false)
                        .and_then(|a| self.compare(Some(a)))
                        .is_err()
                    {
                        self.status = tr("无法读取旧版本", "Cannot read previous archive").into()
                    }
                } else if self.read_map(&path).is_err() {
                    self.status = tr("无法读取类名映射", "Cannot read class mapping").into()
                }
            }
            _ => {}
        }
    }
    pub fn action(&mut self, a: Action) {
        use Action::*;
        match a {
            Password => self.prompt(false),
            Hide => self.status.clear(),
            Find if !self.filter.is_empty() => {
                self.filter.clear();
                self.tree.reveal(self.selected);
                self.tree.rebuild("");
                self.top = 0.;
            }
            Compare if self.previous.is_some() => {
                let _ = self.compare(None);
            }
            Mapping if !self.mapping.is_empty() => {
                self.mapping.clear();
                self.select(self.selected)
            }
            Find | Compare | Mapping if self.waiting.is_none() => {
                let (method, args) = match a {
                    Find => (
                        "showInput",
                        json!({"title":tr("查找文件","Find files"),"value":"","placeholder":tr("文件名或路径","Name or path")}),
                    ),
                    Compare => (
                        "chooseFile",
                        json!({"title":tr("选择旧版本","Previous archive"),"extensions":["apk","zip"],"multiple":false}),
                    ),
                    _ => (
                        "chooseFile",
                        json!({"title":tr("载入 ProGuard 类名映射","Load ProGuard class mapping"),"extensions":["txt","map"],"multiple":false}),
                    ),
                };
                self.ask = Some((a, method, args));
            }
            Reload if self.waiting.is_none() => match Self::open(&self.archive.path) {
                Ok(p) => *self = p,
                Err(_) => self.status = tr("无法重新读取文件", "Could not reload archive").into(),
            },
            Sort(col) => {
                self.tree.resort(col, &self.filter);
                self.top = 0.
            }
            Pick(i) if i < self.tree.nodes.len() => {
                let n = &mut self.tree.nodes[i];
                if n.kind == Kind::Folder {
                    n.open = !n.open;
                    self.tree.rebuild(&self.filter)
                }
                self.select(i)
            }
            Dex(i) => {
                if let Some(d) = self.detail.dex.as_mut() {
                    if let Some(n) = d.tree.nodes.get_mut(i) {
                        n.open = !n.open;
                        self.class = Some(i);
                        self.focus_lower = true;
                        d.tree.rebuild("")
                    }
                }
            }
            DexSort(col) => {
                if let Some(d) = self.detail.dex.as_mut() {
                    d.tree.resort(col, "");
                    self.lower = 0.
                }
            }
            _ => {}
        }
    }
}
