//! 游戏库：管理要添加到 SteamVR 的游戏列表，并把它们同步为 Steam 非 Steam 游戏。
//!
//! Steam 的非 Steam 游戏保存在 `<Steam>/userdata/<用户ID>/config/shortcuts.vdf`，
//! 这是二进制 VDF 格式。当某个快捷方式的 `OpenVR` 字段为 1 时，SteamVR 启动后
//! 会在其库中显示该游戏。本模块负责：
//! - 在本机配置文件中持久化用户添加的游戏及自定义 Steam 路径；
//! - 检测 Steam 安装位置（也支持用户手动指定），定位所有用户配置目录；
//! - 读取现有 shortcuts.vdf（保留用户已有的非 Steam 游戏），移除由本功能管理的
//!   旧条目，写入当前游戏列表；
//! - 为每个游戏计算与 Steam 一致的 appid（CRC32），并可选地把自定义封面/图标
//!   复制到 Steam 的 grid 目录，使游戏在 SteamVR/Steam 库中显示自定义 artwork.

// 该模块同时被 Dashboard GUI 与离线 CLI 二进制复用，各自只用到部分方法。
#![allow(dead_code)]

/// SteamVR 原生 VRMANIFEST 同步（不依赖 Steam 客户端的「非 Steam 游戏」）。
pub mod steamvr_manifest;

use alvr_filesystem as afs;
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// 写入 tags 的标记，用于识别哪些快捷方式由本功能管理。同步时会先移除带此标记的条目，
/// 因此不会碰到用户手动添加的其他非 Steam 游戏。
const MANAGED_TAG: &str = "ALVR游戏库";

/// 一个要添加到 SteamVR 库的游戏。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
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
    /// 自定义图标图片路径（可为空）。
    #[serde(default)]
    pub icon: String,
    /// 自定义封面图片路径（可为空）。
    #[serde(default)]
    pub cover: String,
}

/// 持久化到 game_library.json 的数据结构。
#[derive(Serialize, Deserialize, Default)]
struct LibraryData {
    #[serde(default)]
    games: Vec<Game>,
    /// 用户自定义的 Steam 安装路径（为空表示自动检测）。
    #[serde(default)]
    steam_path: String,
    /// 用户自定义的 SteamVR 可执行文件路径（为空表示自动检测/通过 Steam 启动）。
    #[serde(default)]
    steamvr_exe_path: String,
    /// SteamVR 启动方式：auto / steam / custom（为空按 auto 处理，兼容旧配置）。
    #[serde(default)]
    steamvr_launch_mode: String,
}

/// 游戏库同步模式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncMode {
    /// 仅写入 SteamVR 原生 VRMANIFEST（默认）：游戏直接出现在 SteamVR 库，
    /// 不依赖 Steam 客户端、不依赖 userdata/shortcuts.vdf。
    SteamVRNative,
    /// 仅写入 Steam 的非 Steam 游戏快捷方式（shortcuts.vdf，OpenVR=1）。
    SteamShortcuts,
    /// 两种都写。
    Both,
}

impl Default for SyncMode {
    fn default() -> Self {
        Self::SteamVRNative
    }
}

impl SyncMode {
    /// 从字符串解析（用于 CLI）：native / steam / both。
    pub fn from_str(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "native" | "steamvr" | "vr" => Some(Self::SteamVRNative),
            "steam" | "shortcuts" => Some(Self::SteamShortcuts),
            "both" | "all" => Some(Self::Both),
            _ => None,
        }
    }
}

/// SteamVR 启动方式：兼容「通过 Steam 客户端启动」与「自定义 SteamVR 客户端直接启动」。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SteamvrLaunchMode {
    /// 自动：优先用自定义客户端；否则通过 Steam 客户端；再否则自动检测常见 SteamVR 可执行文件。
    Auto,
    /// 通过 Steam 客户端启动 SteamVR（steam://rungameid/250820）。
    ViaSteam,
    /// 直接启动自定义/自动检测到的 SteamVR 可执行客户端（不经过 Steam）。
    CustomClient,
}

impl Default for SteamvrLaunchMode {
    fn default() -> Self {
        Self::Auto
    }
}

impl SteamvrLaunchMode {
    /// 从字符串解析：auto / steam / custom（及其别名）。
    pub fn from_str(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" | "automatic" | "" => Some(Self::Auto),
            "steam" | "via-steam" | "via_steam" | "client" => Some(Self::ViaSteam),
            "custom" | "direct" | "exe" => Some(Self::CustomClient),
            _ => None,
        }
    }

    /// 持久化用的稳定字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::ViaSteam => "steam",
            Self::CustomClient => "custom",
        }
    }
}

/// 游戏库：持有当前游戏列表、自定义 Steam 路径，并负责持久化与同步。
pub struct GameLibrary {
    games: Vec<Game>,
    steam_path: String,
    steamvr_exe_path: String,
    steamvr_launch_mode: SteamvrLaunchMode,
    config_path: PathBuf,
}

impl GameLibrary {
    /// 从配置文件加载游戏库；文件不存在或损坏时返回一个空库。
    /// 同时兼容旧版本（仅保存游戏数组）的格式。
    pub fn load(config_dir: &Path) -> Self {
        let config_path = config_dir.join("game_library.json");
        let data = fs::read_to_string(&config_path)
            .ok()
            .and_then(|text| {
                serde_json::from_str::<LibraryData>(&text).ok().or_else(|| {
                    serde_json::from_str::<Vec<Game>>(&text)
                        .ok()
                        .map(|games| LibraryData {
                            games,
                            ..Default::default()
                        })
                })
            })
            .unwrap_or_default();
        let steamvr_launch_mode = SteamvrLaunchMode::from_str(&data.steamvr_launch_mode)
            .unwrap_or_default();
        Self {
            games: data.games,
            steam_path: data.steam_path,
            steamvr_exe_path: data.steamvr_exe_path,
            steamvr_launch_mode,
            config_path,
        }
    }

    /// 保存游戏列表与自定义 Steam 路径到配置文件。
    fn persist(&self) -> Result<(), String> {
        if let Some(parent) = self.config_path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let data = LibraryData {
            games: self.games.clone(),
            steam_path: self.steam_path.clone(),
            steamvr_exe_path: self.steamvr_exe_path.clone(),
            steamvr_launch_mode: self.steamvr_launch_mode.as_str().to_owned(),
        };
        let text = serde_json::to_string_pretty(&data).map_err(|e| e.to_string())?;
        fs::write(&self.config_path, text).map_err(|e| e.to_string())
    }

    pub fn games(&self) -> &[Game] {
        &self.games
    }

    /// 当前自定义 Steam 路径（可能为空）。
    pub fn steam_path(&self) -> &str {
        &self.steam_path
    }

    /// 设置自定义 Steam 路径（留空则恢复自动检测）。
    /// 离线场景允许指定尚不存在的路径：同步时会自动创建 userdata/<id>/config 目录结构。
    pub fn set_steam_path(&mut self, path: &str) -> Result<(), String> {
        self.steam_path = path.trim().to_owned();
        self.persist()
    }

    /// 当前自定义 SteamVR 可执行文件路径（可能为空）。
    pub fn steamvr_exe_path(&self) -> &str {
        &self.steamvr_exe_path
    }

    /// 设置自定义 SteamVR 可执行文件路径（留空则恢复自动检测 / 通过 Steam 启动）。
    pub fn set_steamvr_exe_path(&mut self, path: &str) -> Result<(), String> {
        self.steamvr_exe_path = path.trim().to_owned();
        self.persist()
    }

    /// 当前 SteamVR 启动方式。
    pub fn steamvr_launch_mode(&self) -> SteamvrLaunchMode {
        self.steamvr_launch_mode
    }

    /// 设置 SteamVR 启动方式并持久化。
    pub fn set_steamvr_launch_mode(&mut self, mode: SteamvrLaunchMode) -> Result<(), String> {
        self.steamvr_launch_mode = mode;
        self.persist()
    }

    /// 临时覆盖本次启动方式（不持久化），用于 CLI 的 --launch-mode 参数。
    pub fn set_launch_mode_override(&mut self, mode: SteamvrLaunchMode) {
        self.steamvr_launch_mode = mode;
    }

    /// 启动 SteamVR 前，把当前安装的 ALVR 驱动注册为 OpenVR 外部驱动，并注销其它 ALVR 安装
    /// 残留的注册项。SteamVR 的设置 -> 加载项列表只列出已注册且能成功加载的驱动；游戏库里的
    /// 「启动 SteamVR」不经过 Dashboard 的启动器，因此需要在这里做同样的注册。
    fn register_current_alvr_driver() -> Result<(), String> {
        let exe = std::env::current_exe()
            .map_err(|e| format!("无法定位当前程序路径，注册 ALVR 驱动失败：{e}"))?;
        let layout = afs::filesystem_layout_from_dashboard_exe(&exe)
            .ok_or_else(|| "无法从当前程序路径推导 ALVR 安装目录".to_string())?;
        let manifest = layout.openvr_driver_manifest();
        if !manifest.is_file() {
            return Err(format!(
                "未找到 ALVR OpenVR 驱动清单 {}，SteamVR 加载项中将无法显示 ALVR",
                manifest.display()
            ));
        }

        alvr_server_io::register_alvr_driver(&layout.openvr_driver_root_dir)
            .map_err(|e| format!("注册 ALVR OpenVR 驱动失败：{e}"))
    }

    /// 启动 SteamVR，返回实际用于启动的可执行文件（Steam 客户端或自定义 SteamVR 客户端）。
    /// 行为由 steamvr_launch_mode 决定：
    /// - steam  ：通过 Steam 客户端（steam://rungameid/250820）启动
    /// - custom ：直接启动自定义/自动检测到的 SteamVR 可执行客户端
    /// - auto   ：自定义客户端 → Steam 客户端 → 自动检测客户端（依次回退）
    pub fn launch_steamvr(&self) -> Result<PathBuf, String> {
        Self::register_current_alvr_driver()?;

        match self.steamvr_launch_mode {
            SteamvrLaunchMode::ViaSteam => self.launch_via_steam(),
            SteamvrLaunchMode::CustomClient => self.launch_custom_client(),
            SteamvrLaunchMode::Auto => {
                if self.custom_steamvr_exe().is_some() {
                    return self.launch_custom_client();
                }
                if let Ok(exe) = self.launch_via_steam() {
                    return Ok(exe);
                }
                self.launch_custom_client()
            }
        }
    }

    /// 通过 Steam 客户端启动 SteamVR（Steam AppID 250820）。
    fn launch_via_steam(&self) -> Result<PathBuf, String> {
        let steam = self.resolve_steam_exe().ok_or_else(|| {
            "未找到 Steam 客户端，无法经由 Steam 启动 SteamVR（可设置 Steam 路径或改用自定义客户端）"
                .to_string()
        })?;
        let mut command = Command::new(&steam);
        #[cfg(windows)]
        command.args(["-applaunch", "250820"]);
        #[cfg(not(windows))]
        command.arg("steam://rungameid/250820");
        command
            .spawn()
            .map_err(|e| format!("通过 Steam 启动 SteamVR 失败（{}）：{e}", steam.display()))?;
        Ok(steam)
    }

    /// 直接启动 SteamVR 客户端（不经过 Steam）：优先自定义路径，否则自动检测。
    fn launch_custom_client(&self) -> Result<PathBuf, String> {
        let exe = self
            .custom_steamvr_exe()
            .or_else(|| self.auto_detect_steamvr_exe())
            .ok_or_else(|| {
                "未找到 SteamVR 可执行文件，请设置自定义 SteamVR 路径或改用通过 Steam 启动"
                    .to_string()
            })?;
        let mut command = Command::new(&exe);
        if let Some(dir) = exe.parent() {
            command.current_dir(dir);
        }
        command
            .spawn()
            .map_err(|e| format!("启动 SteamVR 失败（{}）：{e}", exe.display()))?;
        Ok(exe)
    }

    /// 用户自定义的 SteamVR 客户端路径（存在才返回）。
    fn custom_steamvr_exe(&self) -> Option<PathBuf> {
        let custom = self.steamvr_exe_path.trim();
        if custom.is_empty() {
            return None;
        }
        let path = PathBuf::from(custom);
        path.is_file().then_some(path)
    }

    /// 解析自定义或自动检测到的 SteamVR 客户端可执行文件。
    fn resolve_steamvr_exe(&self) -> Option<PathBuf> {
        self.custom_steamvr_exe()
            .or_else(|| self.auto_detect_steamvr_exe())
    }

    /// 自动检测 Steam 目录下的常见 SteamVR 可执行文件。
    fn auto_detect_steamvr_exe(&self) -> Option<PathBuf> {
        for root in self.steam_roots() {
            // 先尝试用户 Steam 路径本身作为 Steam 根目录
            for rel in [
                "steamapps/common/SteamVR/bin/win64/vrstartup.exe",
                "steamapps/common/SteamVR/bin/vrmonitor.sh",
                "steamapps/common/SteamVR/bin/win64/vrmonitor.exe",
            ] {
                let exe = root.join(rel);
                if exe.is_file() {
                    return Some(exe);
                }
            }
        }
        None
    }

    /// 汇总 Steam 根目录候选（自定义路径、环境变量、注册表、常见安装位置）。
    fn steam_roots(&self) -> Vec<PathBuf> {
        let mut roots: Vec<PathBuf> = Vec::new();
        if let Some(path) = non_empty_path(self.steam_path.trim()) {
            roots.push(path);
        }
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
        }
        roots
    }

    /// 查找 Steam 客户端可执行文件（用于通过 Steam 启动 SteamVR）。
    fn resolve_steam_exe(&self) -> Option<PathBuf> {
        #[cfg(windows)]
        const NAMES: &[&str] = &["steam.exe"];
        #[cfg(not(windows))]
        const NAMES: &[&str] = &["steam.sh", "steam"];

        for root in self.steam_roots() {
            for name in NAMES {
                let exe = root.join(name);
                if exe.is_file() {
                    return Some(exe);
                }
            }
        }
        // 再从 PATH 中查找
        if let Some(path) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path) {
                for name in NAMES {
                    let exe = dir.join(name);
                    if exe.is_file() {
                        return Some(exe);
                    }
                }
            }
        }
        None
    }

    fn validate_game(name: &str, exe: &str) -> Result<PathBuf, String> {
        let name = name.trim();
        let exe = exe.trim();
        if name.is_empty() {
            return Err("游戏名称不能为空".into());
        }
        if exe.is_empty() {
            return Err("可执行文件路径不能为空".into());
        }
        let path = PathBuf::from(exe);
        if !path.is_file() {
            return Err(format!("找不到可执行文件：{exe}"));
        }
        Ok(path)
    }

    /// 添加一个游戏。exe 必须为存在的可执行文件。
    pub fn add_game(
        &mut self,
        name: &str,
        exe: &str,
        args: &str,
        icon: &str,
        cover: &str,
    ) -> Result<(), String> {
        let path = Self::validate_game(name, exe)?;
        let start_dir = path
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();

        self.games.push(Game {
            id: format!("game_{}", now_millis()),
            name: name.trim().to_owned(),
            exe: path.to_string_lossy().into_owned(),
            args: args.trim().to_owned(),
            start_dir,
            icon: icon.trim().to_owned(),
            cover: cover.trim().to_owned(),
        });
        self.persist()
    }

    /// 离线添加游戏：不要求可执行文件已存在（适用于预配置或游戏安装在另一台机器）。
    /// 返回新游戏的 id；添加后需调用 sync_to_steam() 才会写入 SteamVR。
    pub fn add_game_offline(
        &mut self,
        name: &str,
        exe: &str,
        args: &str,
        icon: &str,
        cover: &str,
    ) -> Result<String, String> {
        let name = name.trim();
        let exe = exe.trim();
        if name.is_empty() {
            return Err("游戏名称不能为空".into());
        }
        if exe.is_empty() {
            return Err("可执行文件路径不能为空".into());
        }
        let path = PathBuf::from(exe);
        let start_dir = path
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let id = format!("game_{}", now_millis());
        self.games.push(Game {
            id: id.clone(),
            name: name.to_owned(),
            exe: path.to_string_lossy().into_owned(),
            args: args.trim().to_owned(),
            start_dir,
            icon: icon.trim().to_owned(),
            cover: cover.trim().to_owned(),
        });
        self.persist()?;
        Ok(id)
    }

    /// 编辑一个已存在的游戏（保留其 id）。
    pub fn update_game(
        &mut self,
        id: &str,
        name: &str,
        exe: &str,
        args: &str,
        icon: &str,
        cover: &str,
    ) -> Result<(), String> {
        let path = Self::validate_game(name, exe)?;
        let game = self
            .games
            .iter_mut()
            .find(|game| game.id == id)
            .ok_or_else(|| "找不到要编辑的游戏".to_string())?;
        game.name = name.trim().to_owned();
        game.exe = path.to_string_lossy().into_owned();
        game.start_dir = path
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        game.args = args.trim().to_owned();
        game.icon = icon.trim().to_owned();
        game.cover = cover.trim().to_owned();
        self.persist()
    }

    /// 按 id 删除游戏。
    pub fn remove_game(&mut self, id: &str) -> Result<(), String> {
        self.games.retain(|game| game.id != id);
        self.persist()
    }

    /// 把当前游戏列表同步到所有目标 Steam 用户目录。返回同步的用户数量。
    /// 若未找到任何目标目录则返回错误。
    pub fn sync_to_steam(&self) -> Result<usize, String> {
        let config_dirs = self.resolve_config_dirs();
        if config_dirs.is_empty() {
            return Err("未找到 Steam 安装目录，请在游戏库中设置 Steam 路径或安装 Steam".into());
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
            for game in &self.games {
                shortcuts.push(Shortcut::from_game(game));
                // 复制自定义封面/图标到 Steam grid 目录。
                self.install_artwork(game, &config_dir);
            }

            let bytes = build_shortcuts_vdf(&shortcuts);
            fs::create_dir_all(&config_dir).map_err(|e| e.to_string())?;
            fs::write(&shortcuts_path, bytes).map_err(|e| e.to_string())?;
            synced += 1;
        }
        Ok(synced)
    }

    /// 按指定模式同步游戏库。返回同步目标数量（native 为 1，steam 为用户目录数）。
    pub fn sync(&self, mode: SyncMode) -> Result<usize, String> {
        match mode {
            SyncMode::SteamVRNative => self.sync_to_steamvr_native(),
            SyncMode::SteamShortcuts => self.sync_to_steam(),
            SyncMode::Both => {
                let native = self.sync_to_steamvr_native()?;
                let steam = self.sync_to_steam().unwrap_or(0);
                Ok(native + steam)
            }
        }
    }

    /// 以 SteamVR 原生 VRMANIFEST 方式同步：游戏直接出现在 SteamVR 库中，
    /// 不依赖 Steam 客户端、不依赖 userdata/shortcuts.vdf。
    /// 返回生成的 manifest 数量。
    pub fn sync_to_steamvr_native(&self) -> Result<usize, String> {
        let config_dir = steamvr_manifest::resolve_steam_config_dir(self.steam_path()).ok_or_else(|| {
            "未找到 Steam 安装目录，请在游戏库中设置 Steam 路径（SteamVR 原生模式需要 Steam 的 config 目录）".to_string()
        })?;
        steamvr_manifest::sync_native(&self.games, &config_dir)
    }

    /// 把游戏的自定义图标/封面复制到 `<config>/grid` 目录，使用 Steam 的 long appid 命名。
    fn install_artwork(&self, game: &Game, config_dir: &Path) {
        if game.icon.is_empty() && game.cover.is_empty() {
            return;
        }
        let appid = game_appid64(game);
        let grid_dir = config_dir.join("grid");
        if fs::create_dir_all(&grid_dir).is_err() {
            return;
        }

        // Steam 使用的图片文件名（long appid，64 位）。
        let names = [
            format!("{appid}.png"),
            format!("{appid}_hero.png"),
            format!("{appid}_library_600x900.png"),
        ];
        if let Some(cover) = non_empty_path(&game.cover) {
            if cover.is_file() {
                for name in &names {
                    let _ = fs::copy(&cover, grid_dir.join(name));
                }
            }
        }
        if let Some(icon) = non_empty_path(&game.icon) {
            if icon.is_file() {
                let _ = fs::copy(icon, grid_dir.join(format!("{appid}_icon.png")));
            }
        }
    }

    /// 解析要写入的目标 config 目录列表。
    /// 若用户设置了自定义路径，则根据其指向的内容（Steam 根目录 / userdata / 用户 config /
    /// shortcuts.vdf 文件）灵活定位；否则自动检测。
    fn resolve_config_dirs(&self) -> Vec<PathBuf> {
        let custom = self.steam_path.trim();
        if custom.is_empty() {
            return steam_config_dirs();
        }

        let path = PathBuf::from(custom);
        // 直接指向 shortcuts.vdf 文件 -> 取其父目录（config 目录）。
        if path.is_file() && path.file_name() == Some(OsStr::new("shortcuts.vdf")) {
            return vec![path.parent().map(Path::to_path_buf).unwrap_or(path)];
        }
        // 指向某个用户的 config 目录。
        if path.file_name() == Some(OsStr::new("config")) {
            return vec![path];
        }
        // 指向 userdata 目录 -> 遍历其下所有用户。
        if path.file_name() == Some(OsStr::new("userdata")) {
            let dirs = userdata_config_dirs(&path);
            if dirs.is_empty() {
                // 离线兜底：Steam 尚无用户登录数据，创建默认用户目录。
                return vec![path.join("0").join("config")];
            }
            return dirs;
        }
        // 指向 Steam 根目录（含 userdata 子目录）。
        let userdata = path.join("userdata");
        if userdata.is_dir() {
            let dirs = userdata_config_dirs(&userdata);
            if !dirs.is_empty() {
                return dirs;
            }
        }
        // 离线兜底：Steam 已指定但尚无用户数据（Steam 未登录过 / 目录为空）。
        // 创建默认的 userdata/0/config 结构，使 SteamVR 首次启动即可读取快捷方式。
        if path.file_name() != Some(OsStr::new("config")) {
            return vec![userdata.join("0").join("config")];
        }
        // 兜底：把用户指定的路径当作 config 目录使用。
        vec![path]
    }
}

fn non_empty_path(value: &str) -> Option<PathBuf> {
    let value = value.trim();
    if value.is_empty() {
        None
    } else {
        Some(PathBuf::from(value))
    }
}

fn now_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// 计算游戏在 Steam 中的 long appid（64 位），用于 grid 图片命名。
fn game_appid64(game: &Game) -> u64 {
    let quoted_exe = format!("\"{}\"", game.exe);
    let top = crc32_iso_hdlc(format!("{}{}", quoted_exe, game.name).as_bytes()) | 0x8000_0000;
    ((top as u64) << 32) | 0x0200_0000
}

// ── Steam 路径检测 ──────────────────────────────────────────────────────────

/// 遍历 userdata 目录下所有用户的 config 目录。
fn userdata_config_dirs(userdata: &Path) -> Vec<PathBuf> {
    let mut configs = Vec::new();
    if let Ok(entries) = fs::read_dir(userdata) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                let config = entry.path().join("config");
                if !configs.contains(&config) {
                    configs.push(config);
                }
            }
        }
    }
    configs
}

/// 自动检测：返回所有 `<Steam>/userdata/<id>/config` 目录。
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
        if seen.contains(&root) {
            continue;
        }
        seen.push(root.clone());
        for config in userdata_config_dirs(&root.join("userdata")) {
            if !configs.contains(&config) {
                configs.push(config);
            }
        }
    }
    configs
}

#[cfg(windows)]
pub(super) fn steam_path_from_registry() -> Option<PathBuf> {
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
                let Some(key) = read_cstring(data, pos) else { break };
                let children = parse_vdf_map(data, pos);
                entries.push((key, VdfValue::Map(children)));
            }
            0x01 => {
                let Some(key) = read_cstring(data, pos) else { break };
                let Some(value) = read_cstring(data, pos) else { break };
                entries.push((key, VdfValue::String(value)));
            }
            0x02 => {
                let Some(key) = read_cstring(data, pos) else { break };
                if *pos + 4 > data.len() { break; }
                let value = i32::from_le_bytes(data[*pos..*pos + 4].try_into().unwrap());
                *pos += 4;
                entries.push((key, VdfValue::Int32(value)));
            }
            0x04 => {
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
    icon: String,
    tags: Vec<String>,
}

impl Shortcut {
    fn is_managed(&self) -> bool {
        self.tags.iter().any(|tag| tag == MANAGED_TAG)
    }

    fn from_game(game: &Game) -> Self {
        // Steam 在 VDF 中保存带引号的可执行文件路径。
        let quoted_exe = format!("\"{}\"", game.exe);
        let appid = (crc32_iso_hdlc(
            format!("{}{}", quoted_exe, game.name).as_bytes(),
        ) | 0x8000_0000) as i32;

        Self {
            appid,
            app_name: game.name.clone(),
            exe: quoted_exe,
            start_dir: game.start_dir.clone(),
            args: game.args.clone(),
            icon: game.icon.clone(),
            // OpenVR 分类 + 标记让游戏在 SteamVR 库中显示并便于识别。
            tags: vec!["SteamVR".into(), MANAGED_TAG.into()],
        }
    }

    fn to_vdf(&self, index: usize) -> (String, VdfValue) {
        let fields = vec![
            ("appid".into(), VdfValue::Int32(self.appid)),
            ("AppName".into(), VdfValue::String(self.app_name.clone())),
            ("Exe".into(), VdfValue::String(self.exe.clone())),
            ("StartDir".into(), VdfValue::String(self.start_dir.clone())),
            ("icon".into(), VdfValue::String(self.icon.clone())),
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
            icon: get_str("icon"),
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

    fn sample_game() -> Game {
        Game {
            id: "1".into(),
            name: "测试游戏".into(),
            exe: "C:/games/test.exe".into(),
            args: "--fullscreen".into(),
            start_dir: "C:/games".into(),
            icon: String::new(),
            cover: String::new(),
        }
    }

    #[test]
    fn crc32_matches_known_value() {
        assert_eq!(crc32_iso_hdlc(b"hello"), 0x3610_A686);
    }

    #[test]
    fn vdf_roundtrip_preserves_fields() {
        let shortcut = Shortcut::from_game(&sample_game());
        assert!(shortcut.is_managed());
        assert_eq!(shortcut.exe, "\"C:/games/test.exe\"");

        let bytes = build_shortcuts_vdf(&[shortcut]);
        let parsed = parse_shortcuts(&bytes).expect("should parse");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].app_name, "测试游戏");
        assert!(parsed[0].is_managed());
    }

    #[test]
    fn appid64_matches_shortcut() {
        let game = sample_game();
        let shortcut = Shortcut::from_game(&game);
        let long = game_appid64(&game);
        assert_eq!(long >> 32, (shortcut.appid as u32 as u64));
        assert_eq!(long & 0xFFFF_FFFF, 0x0200_0000);
    }

    #[test]
    fn config_json_roundtrip() {
        let mut data = LibraryData::default();
        data.games.push(sample_game());
        data.steam_path = "/home/user/.steam/steam".into();
        let text = serde_json::to_string(&data).unwrap();
        let parsed: LibraryData = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed.steam_path, "/home/user/.steam/steam");
        assert_eq!(parsed.games.len(), 1);
    }

    #[test]
    fn offline_sync_creates_steam_dirs_and_shortcuts() {
        // 离线场景：Steam 根目录尚不存在，add_game_offline 不校验 exe 是否存在。
        let temp = std::env::temp_dir().join(format!(
            "alvr_offline_test_{}_{}",
            std::process::id(),
            now_millis()
        ));
        let app_config = temp.join("app_config");
        let steam_root = temp.join("nonexistent_steam");

        let mut lib = GameLibrary::load(&app_config);
        lib.set_steam_path(steam_root.to_str().unwrap()).unwrap();
        lib.add_game_offline(
            "离线游戏",
            "D:/some/path/game.exe", // 该路径不需要真实存在
            "",
            "",
            "",
        )
        .unwrap();

        assert_eq!(lib.games().len(), 1);
        let synced = lib.sync_to_steam().unwrap();
        assert_eq!(synced, 1);

        // 自动创建的默认用户 config 目录与 shortcuts.vdf 应存在。
        let shortcuts_path = steam_root.join("userdata/0/config/shortcuts.vdf");
        assert!(shortcuts_path.is_file(), "shortcuts.vdf 应被自动创建");
        let bytes = fs::read(&shortcuts_path).unwrap();
        let parsed = parse_shortcuts(&bytes).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].app_name, "离线游戏");
        assert!(parsed[0].is_managed());

        let _ = fs::remove_dir_all(&temp);
    }

    #[test]
    fn config_roundtrip_includes_steamvr_exe_path() {
        let temp = std::env::temp_dir().join(format!(
            "alvr_cfg_test_{}_{}",
            std::process::id(),
            now_millis()
        ));
        let mut lib = GameLibrary::load(&temp);
        lib.set_steamvr_exe_path("D:/SteamVR/bin/win64/vrmonitor.exe")
            .unwrap();

        // 重新加载应保留自定义 SteamVR 路径。
        let loaded = GameLibrary::load(&temp);
        assert_eq!(
            loaded.steamvr_exe_path(),
            "D:/SteamVR/bin/win64/vrmonitor.exe"
        );
        let _ = fs::remove_dir_all(&temp);
    }

    #[test]
    fn sync_mode_parsing() {
        assert_eq!(SyncMode::from_str("native"), Some(SyncMode::SteamVRNative));
        assert_eq!(SyncMode::from_str("steamvr"), Some(SyncMode::SteamVRNative));
        assert_eq!(SyncMode::from_str("steam"), Some(SyncMode::SteamShortcuts));
        assert_eq!(SyncMode::from_str("BOTH"), Some(SyncMode::Both));
        assert_eq!(SyncMode::from_str("unknown"), None);
        assert_eq!(SyncMode::default(), SyncMode::SteamVRNative);
    }

    #[test]
    fn steamvr_launch_mode_parsing() {
        assert_eq!(
            SteamvrLaunchMode::from_str("auto"),
            Some(SteamvrLaunchMode::Auto)
        );
        assert_eq!(
            SteamvrLaunchMode::from_str("STEAM"),
            Some(SteamvrLaunchMode::ViaSteam)
        );
        assert_eq!(
            SteamvrLaunchMode::from_str("via-steam"),
            Some(SteamvrLaunchMode::ViaSteam)
        );
        assert_eq!(
            SteamvrLaunchMode::from_str("custom"),
            Some(SteamvrLaunchMode::CustomClient)
        );
        assert_eq!(SteamvrLaunchMode::from_str("unknown"), None);
        assert_eq!(SteamvrLaunchMode::default(), SteamvrLaunchMode::Auto);
        assert_eq!(SteamvrLaunchMode::Auto.as_str(), "auto");
    }

    #[test]
    fn launch_mode_roundtrip_and_legacy_compat() {
        let temp = std::env::temp_dir().join(format!(
            "alvr_launch_mode_test_{}_{}",
            std::process::id(),
            now_millis()
        ));
        let mut lib = GameLibrary::load(&temp);
        assert_eq!(lib.steamvr_launch_mode(), SteamvrLaunchMode::Auto);

        lib.set_steamvr_launch_mode(SteamvrLaunchMode::ViaSteam)
            .unwrap();
        let loaded = GameLibrary::load(&temp);
        assert_eq!(loaded.steamvr_launch_mode(), SteamvrLaunchMode::ViaSteam);

        lib.set_steamvr_launch_mode(SteamvrLaunchMode::CustomClient)
            .unwrap();
        let loaded = GameLibrary::load(&temp);
        assert_eq!(
            loaded.steamvr_launch_mode(),
            SteamvrLaunchMode::CustomClient
        );

        // 旧格式（缺少 steamvr_launch_mode 字段）应回退为 auto
        let legacy = serde_json::json!({
            "games": [],
            "steam_path": "",
            "steamvr_exe_path": ""
        });
        fs::write(temp.join("game_library.json"), legacy.to_string()).unwrap();
        let loaded = GameLibrary::load(&temp);
        assert_eq!(loaded.steamvr_launch_mode(), SteamvrLaunchMode::Auto);

        let _ = fs::remove_dir_all(&temp);
    }
}
