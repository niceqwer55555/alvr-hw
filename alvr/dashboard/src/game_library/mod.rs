//! 游戏库：管理要添加到 SteamVR 的游戏列表，并把它们同步为 Steam 非 Steam 游戏。
//!
//! Steam 的非 Steam 游戏保存在 `<Steam>/userdata/<用户ID>/config/shortcuts.vdf`，
//! 这是二进制 VDF 格式。当某个快捷方式的 `OpenVR` 字段为 1 时，SteamVR 启动后
//! 会在其库中显示该游戏。本模块负责：
//! - 在本机配置文件中持久化用户添加的游戏；
//! - 检测 Steam 安装位置及所有用户目录；
//! - 读取现有 shortcuts.vdf（保留用户已有的非 Steam 游戏），移除由本功能管理的
//!   旧条目，写入当前游戏列表；
//! - 为每个游戏计算与 Steam 一致的 appid（CRC32）。

use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// 写入 tags 的标记，用于识别哪些快捷方式由本功能管理。同步时会先移除带此标记的条目，
/// 因此不会碰到用户手动添加的其他非 Steam 游戏。
const MANAGED_TAG: &str = "ALVR游戏库";

/// 一个要添加到 SteamVR 库的游戏。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Game {
    /// 稳定唯一标识（用于编辑/删除）。
    pub id: String,
    /// 显示名称。
    pub name: String,
    /// 可执行文件绝对路径。
    pub exe: String,
    /// 启动参数（可为空）。
    pub args: String,
    /// 工作目录（可为空）。
    pub start_dir: String,
}

/// 游戏库：持有当前游戏列表并负责持久化与同步。
pub struct GameLibrary {
    games: Vec<Game>,
    config_path: PathBuf,
}

impl GameLibrary {
    /// 从配置文件加载游戏库；文件不存在或损坏时返回一个空库。
    pub fn load(config_dir: &Path) -> Self {
        let config_path = config_dir.join("game_library.json");
        let games = fs::read_to_string(&config_path)
            .ok()
            .and_then(|text| serde_json::from_str::<Vec<Game>>(&text).ok())
            .unwrap_or_default();
        Self { games, config_path }
    }

    /// 保存游戏列表到配置文件。
    fn persist(&self) -> Result<(), String> {
        if let Some(parent) = self.config_path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(&self.games).map_err(|e| e.to_string())?;
        fs::write(&self.config_path, text).map_err(|e| e.to_string())
    }

    pub fn games(&self) -> &[Game] {
        &self.games
    }

    /// 添加一个游戏。exe 必须为存在的可执行文件。
    pub fn add_game(&mut self, name: &str, exe: &str, args: &str) -> Result<(), String> {
        let name = name.trim();
        let exe = exe.trim();
        if name.is_empty() {
            return Err("游戏名称不能为空".into());
        }
        if exe.is_empty() {
            return Err("可执行文件路径不能为空".into());
        }
        let exe_path = PathBuf::from(exe);
        if !exe_path.is_file() {
            return Err(format!("找不到可执行文件：{exe}"));
        }

        let start_dir = exe_path
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();

        self.games.push(Game {
            id: format!("game_{}", now_millis()),
            name: name.to_owned(),
            exe: exe_path.to_string_lossy().into_owned(),
            args: args.trim().to_owned(),
            start_dir,
        });
        self.persist()
    }

    /// 按 id 删除游戏。
    pub fn remove_game(&mut self, id: &str) -> Result<(), String> {
        self.games.retain(|game| game.id != id);
        self.persist()
    }

    /// 把当前游戏列表同步到所有检测到的 Steam 用户目录。返回同步的用户数量。
    /// 若未检测到 Steam 安装则返回错误。
    pub fn sync_to_steam(&self) -> Result<usize, String> {
        let config_dirs = steam_config_dirs();
        if config_dirs.is_empty() {
            return Err("未找到 Steam 安装目录，请先安装 Steam 并至少启动一次".into());
        }

        let mut synced = 0;
        for config_dir in config_dirs {
            let shortcuts_path = config_dir.join("shortcuts.vdf");

            // 读取已有快捷方式，剔除由本功能管理的旧条目，保留其他非 Steam 游戏。
            let mut shortcuts = match fs::read(&shortcuts_path) {
                Ok(bytes) => parse_shortcuts(&bytes).unwrap_or_default(),
                Err(_) => Vec::new(),
            };
            shortcuts.retain(|entry| !entry.is_managed());

            // 加入当前管理的游戏。
            for (index, game) in self.games.iter().enumerate() {
                shortcuts.push(Shortcut::from_game(game, index));
            }

            let bytes = build_shortcuts_vdf(&shortcuts);
            fs::create_dir_all(&config_dir).map_err(|e| e.to_string())?;
            fs::write(&shortcuts_path, bytes).map_err(|e| e.to_string())?;
            synced += 1;
        }
        Ok(synced)
    }
}

fn now_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

// ── Steam 路径检测 ──────────────────────────────────────────────────────────

/// 返回所有 `<Steam>/userdata/<id>/config` 目录。
fn steam_config_dirs() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();

    if let Some(path) = std::env::var_os("STEAM_PATH") {
        roots.push(PathBuf::from(path));
    }

    #[cfg(windows)]
    {
        if let Some(path) = steam_path_from_registry() {
            roots.push(path);
        }
        for var in ["ProgramFiles(x86)", "ProgramFiles"] {
            if let Some(dir) = std::env::var_os(var) {
                roots.push(PathBuf::from(dir).join("Steam"));
            }
        }
    }

    #[cfg(target_os = "linux")]
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        roots.push(home.join(".steam/steam"));
        roots.push(home.join(".local/share/Steam"));
        roots.push(home.join("snap/steam/common/.steam/steam"));
        roots.push(home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"));
    }

    let mut configs = Vec::new();
    let mut seen = Vec::new();
    for root in roots {
        if !seen.contains(&root) {
            seen.push(root.clone());
        } else {
            continue;
        }
        let userdata = root.join("userdata");
        if let Ok(entries) = fs::read_dir(&userdata) {
            for entry in entries.flatten() {
                if entry.path().is_dir() {
                    let config = entry.path().join("config");
                    if !configs.contains(&config) {
                        configs.push(config);
                    }
                }
            }
        }
    }
    configs
}

#[cfg(windows)]
fn steam_path_from_registry() -> Option<PathBuf> {
    use std::process::Command;
    let output = Command::new("reg")
        .args(["query", "HKCU\\Software\\Valve\\Steam", "/v", "SteamPath"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        if line.contains("SteamPath") {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if let Some(path) = parts.last() {
                return Some(PathBuf::from(path));
            }
        }
    }
    None
}

// ── 二进制 VDF ──────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
enum VdfValue {
    String(String),
    Int32(i32),
    Int64(i64),
    Map(Vec<(String, VdfValue)>),
}

fn read_cstring(data: &[u8], pos: &mut usize) -> Option<String> {
    let start = *pos;
    while *pos < data.len() && data[*pos] != 0 {
        *pos += 1;
    }
    if *pos >= data.len() {
        return None;
    }
    let value = String::from_utf8_lossy(&data[start..*pos]).into_owned();
    *pos += 1; // skip NUL
    Some(value)
}

/// 解析一个 VDF map；遇到 0x08 (map end) 或数据结束停止。
fn parse_vdf_map(data: &[u8], pos: &mut usize) -> Vec<(String, VdfValue)> {
    let mut entries = Vec::new();
    while *pos < data.len() {
        let kind = data[*pos];
        *pos += 1;
        match kind {
            0x08 => break, // map end
            0x00 => {
                // sub-map
                let Some(key) = read_cstring(data, pos) else { break };
                let children = parse_vdf_map(data, pos);
                entries.push((key, VdfValue::Map(children)));
            }
            0x01 => {
                // string
                let Some(key) = read_cstring(data, pos) else { break };
                let Some(value) = read_cstring(data, pos) else { break };
                entries.push((key, VdfValue::String(value)));
            }
            0x02 => {
                // int32
                let Some(key) = read_cstring(data, pos) else { break };
                if *pos + 4 > data.len() { break; }
                let value = i32::from_le_bytes(data[*pos..*pos + 4].try_into().unwrap());
                *pos += 4;
                entries.push((key, VdfValue::Int32(value)));
            }
            0x04 => {
                // int64
                let Some(key) = read_cstring(data, pos) else { break };
                if *pos + 8 > data.len() { break; }
                let value = i64::from_le_bytes(data[*pos..*pos + 8].try_into().unwrap());
                *pos += 8;
                entries.push((key, VdfValue::Int64(value)));
            }
            _ => break, // 未知类型，停止解析以免误读
        }
    }
    entries
}

fn write_cstring(out: &mut Vec<u8>, value: &str) {
    out.extend_from_slice(value.as_bytes());
    out.push(0);
}

fn write_vdf_map(out: &mut Vec<u8>, entries: &[(String, VdfValue)]) {
    for (key, value) in entries {
        match value {
            VdfValue::String(s) => {
                out.push(0x01);
                write_cstring(out, key);
                write_cstring(out, s);
            }
            VdfValue::Int32(i) => {
                out.push(0x02);
                write_cstring(out, key);
                out.extend_from_slice(&i.to_le_bytes());
            }
            VdfValue::Int64(i) => {
                out.push(0x04);
                write_cstring(out, key);
                out.extend_from_slice(&i.to_le_bytes());
            }
            VdfValue::Map(children) => {
                out.push(0x00);
                write_cstring(out, key);
                write_vdf_map(out, children);
                out.push(0x08);
            }
        }
    }
}

/// 一个非 Steam 游戏快捷方式。
#[derive(Clone, Debug)]
struct Shortcut {
    appid: i32,
    app_name: String,
    exe: String,
    start_dir: String,
    args: String,
    tags: Vec<String>,
}

impl Shortcut {
    fn is_managed(&self) -> bool {
        self.tags.iter().any(|tag| tag == MANAGED_TAG)
    }

    fn from_game(game: &Game, index: usize) -> Self {
        // Steam 在 VDF 中保存带引号的可执行文件路径。
        let quoted_exe = format!("\"{}\"", game.exe);
        let appid = (crc32_iso_hdlc(
            format!("{}{}", quoted_exe, game.name).as_bytes(),
        ) | 0x8000_0000) as i32;

        // 索引在序列化 to_vdf(index) 时使用。
        let _ = index;
        Self {
            appid,
            app_name: game.name.clone(),
            exe: quoted_exe,
            start_dir: game.start_dir.clone(),
            args: game.args.clone(),
            // OpenVR 分类让游戏在 SteamVR 库中显示；MANAGED_TAG 用于识别本功能管理的条目。
            tags: vec!["SteamVR".into(), MANAGED_TAG.into()],
        }
    }

    fn to_vdf(&self, index: usize) -> (String, VdfValue) {
        let fields = vec![
            ("appid".into(), VdfValue::Int32(self.appid)),
            ("AppName".into(), VdfValue::String(self.app_name.clone())),
            ("Exe".into(), VdfValue::String(self.exe.clone())),
            ("StartDir".into(), VdfValue::String(self.start_dir.clone())),
            ("icon".into(), VdfValue::String(String::new())),
            ("ShortcutPath".into(), VdfValue::String(String::new())),
            ("LaunchOptions".into(), VdfValue::String(self.args.clone())),
            ("IsHidden".into(), VdfValue::Int32(0)),
            ("AllowDesktopConfig".into(), VdfValue::Int32(1)),
            ("AllowOverlay".into(), VdfValue::Int32(1)),
            // 关键字段：为 1 时 SteamVR 会把它显示在库中。
            ("OpenVR".into(), VdfValue::Int32(1)),
            ("Devkit".into(), VdfValue::Int32(0)),
            ("DevkitGameID".into(), VdfValue::String(String::new())),
            ("DevkitOverrideAppID".into(), VdfValue::Int32(0)),
            ("LastPlayTime".into(), VdfValue::Int32(0)),
            (
                "tags".into(),
                VdfValue::Map(
                    self.tags
                        .iter()
                        .enumerate()
                        .map(|(i, tag)| (i.to_string(), VdfValue::String(tag.clone())))
                        .collect(),
                ),
            ),
        ];
        (index.to_string(), VdfValue::Map(fields))
    }
}

/// 从现有 shortcuts.vdf 中解析出快捷方式列表。解析失败返回 None。
fn parse_shortcuts(data: &[u8]) -> Option<Vec<Shortcut>> {
    let mut pos = 0;
    let root = parse_vdf_map(data, &mut pos);
    let shortcuts_map = root
        .into_iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("shortcuts"))?;
    let VdfValue::Map(entries) = shortcuts_map.1 else {
        return None;
    };

    let mut shortcuts = Vec::new();
    for (_, value) in entries {
        let VdfValue::Map(fields) = value else { continue };
        let get_str = |name: &str| -> String {
            fields
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .and_then(|(_, v)| match v {
                    VdfValue::String(s) => Some(s.clone()),
                    _ => None,
                })
                .unwrap_or_default()
        };
        let tags = fields
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case("tags"))
            .and_then(|(_, v)| match v {
                VdfValue::Map(items) => Some(
                    items
                        .iter()
                        .filter_map(|(_, v)| match v {
                            VdfValue::String(s) => Some(s.clone()),
                            _ => None,
                        })
                        .collect(),
                ),
                _ => None,
            })
            .unwrap_or_default();

        shortcuts.push(Shortcut {
            appid: 0,
            app_name: get_str("AppName"),
            exe: get_str("Exe"),
            start_dir: get_str("StartDir"),
            args: get_str("LaunchOptions"),
            tags,
        });
    }
    Some(shortcuts)
}

/// 序列化快捷方式列表为 shortcuts.vdf 二进制内容。
fn build_shortcuts_vdf(shortcuts: &[Shortcut]) -> Vec<u8> {
    let entries: Vec<(String, VdfValue)> = shortcuts
        .iter()
        .enumerate()
        .map(|(index, shortcut)| shortcut.to_vdf(index))
        .collect();
    let root = vec![("shortcuts".to_owned(), VdfValue::Map(entries))];

    let mut out = Vec::new();
    write_vdf_map(&mut out, &root);
    out.push(0x08); // 结束根 map
    out
}

/// 标准 CRC32（ISO HDLC，多项式 0xEDB88320），与 Steam 计算 appid 使用的算法一致。
fn crc32_iso_hdlc(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_known_value() {
        assert_eq!(crc32_iso_hdlc(b"hello"), 0x3610_A686);
    }

    #[test]
    fn vdf_roundtrip_preserves_fields() {
        let game = Game {
            id: "1".into(),
            name: "测试游戏".into(),
            exe: "C:/games/test.exe".into(),
            args: "--fullscreen".into(),
            start_dir: "C:/games".into(),
        };
        let shortcut = Shortcut::from_game(&game, 0);
        assert!(shortcut.is_managed());
        assert_eq!(shortcut.exe, "\"C:/games/test.exe\"");

        let bytes = build_shortcuts_vdf(&[shortcut]);
        let parsed = parse_shortcuts(&bytes).expect("should parse");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].app_name, "测试游戏");
        assert!(parsed[0].is_managed());
    }
}
