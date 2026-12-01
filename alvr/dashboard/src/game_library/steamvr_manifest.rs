//! SteamVR 原生 VRMANIFEST 游戏库同步。
//!
//! SteamVR 通过 `<Steam>/config/appconfig.json` 中的 `manifest_paths` 列表加载应用清单。
//! 每个 `.vrmanifest` 是一个 JSON 文件，声明应用的启动方式、名称与图标。这种方式：
//! - 不依赖 Steam 客户端的「非 Steam 游戏」功能，也不依赖 userdata/shortcuts.vdf；
//! - 游戏直接出现在 SteamVR 库中，SteamVR 启动时读取。
//!
//! 本模块为每个游戏生成清单并注册到 appconfig.json，同时只管理自己写入的清单路径，
//! 不触碰用户已有的其他 manifest。

use super::Game;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// appconfig.json 的结构。只关心 manifest_paths，其余字段原样保留。
#[derive(Serialize, Deserialize, Default, Debug)]
struct AppConfig {
    #[serde(default, rename = "manifest_paths")]
    manifest_paths: Vec<String>,
    /// 保留其他未知字段，避免改写时丢失。
    #[serde(flatten)]
    extra: std::collections::BTreeMap<String, serde_json::Value>,
}

/// 我们生成的清单所在子目录名（位于 Steam config 目录下）。
const MANIFEST_DIR: &str = "alvr-hw-vrmanifests";

/// 稳定的 app_key 前缀，用于标识由本工具管理的应用。
const APP_KEY_PREFIX: &str = "alvrhw.game.";

/// 一个 vrmanifest 的结构（只声明 SteamVR 需要的字段）。
#[derive(Serialize, Deserialize, Debug)]
struct VrManifest {
    source: String,
    applications: Vec<VrApplication>,
}

#[derive(Serialize, Deserialize, Debug)]
struct VrApplication {
    app_key: String,
    launch_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    binary_path_windows: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    binary_path_linux: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    binary_path_osx: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    arguments: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    image_path: Option<String>,
    strings: std::collections::BTreeMap<String, VrStrings>,
}

#[derive(Serialize, Deserialize, Debug)]
struct VrStrings {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
}

/// 为单个游戏构造 vrmanifest。
fn build_manifest(game: &Game) -> VrManifest {
    let mut strings = std::collections::BTreeMap::new();
    strings.insert(
        "en_us".into(),
        VrStrings {
            name: game.name.clone(),
            description: Some("Added by alvr-hw game library".into()),
        },
    );

    // 根据可执行文件扩展名/平台路径填充分支平台字段。
    // 同时填写 windows 与 linux 字段以兼容不同平台（SteamVR 按当前平台选择）。
    let exe = game.exe.trim();
    let is_windows = exe.to_ascii_lowercase().ends_with(".exe");
    let app = VrApplication {
        app_key: format!("{APP_KEY_PREFIX}{}", game.id),
        launch_type: "binary".into(),
        binary_path_windows: if is_windows {
            Some(exe.to_owned())
        } else {
            None
        },
        binary_path_linux: if !is_windows {
            Some(exe.to_owned())
        } else {
            None
        },
        binary_path_osx: None,
        arguments: if game.args.trim().is_empty() {
            None
        } else {
            Some(game.args.trim().to_owned())
        },
        image_path: if game.cover.trim().is_empty() {
            None
        } else {
            Some(game.cover.trim().to_owned())
        },
        strings,
    };

    VrManifest {
        source: "builtin".into(),
        applications: vec![app],
    }
}

/// 解析 Steam 的 config 目录（appconfig.json 所在处）。
/// 支持：Steam 根目录、userdata 目录、某个用户 config 目录、appconfig.json 文件、config 目录本身。
/// 与游戏库的 userdata config 解析不同，这里定位的是 `<Steam>/config`。
pub fn resolve_steam_config_dir(steam_path: &str) -> Option<PathBuf> {
    let custom = steam_path.trim();
    if custom.is_empty() {
        // 自动检测：优先环境变量与常见安装路径。
        let mut roots: Vec<PathBuf> = Vec::new();
        if let Some(path) = std::env::var_os("STEAM_PATH") {
            roots.push(PathBuf::from(path));
        }
        #[cfg(windows)]
        {
            if let Some(path) = super::steam_path_from_registry() {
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
        for root in roots {
            let config = root.join("config");
            if config.is_dir() || root.join("appconfig.json").is_file() {
                return Some(config);
            }
            // root 本身可能就是 config 目录。
            if root.join("appconfig.json").is_file() {
                return Some(root);
            }
        }
        return None;
    }

    let path = PathBuf::from(custom);
    // 直接指向 appconfig.json。
    if path.file_name() == Some(std::ffi::OsStr::new("appconfig.json")) {
        return path.parent().map(Path::to_path_buf);
    }
    // 指向 config 目录。
    if path.file_name() == Some(std::ffi::OsStr::new("config")) {
        return Some(path);
    }
    // 指向 userdata 目录 -> 其父目录是 Steam 根目录。
    if path.file_name() == Some(std::ffi::OsStr::new("userdata")) {
        return path.parent().map(Path::to_path_buf).map(|p| p.join("config"));
    }
    // 指向某个用户的 config（userdata/<id>/config）-> 向上两级到 Steam 根目录。
    if path.join("userdata").parent().is_some()
        && path.parent().and_then(|p| p.file_name())
            == Some(std::ffi::OsStr::new("userdata"))
    {
        return path
            .parent()
            .and_then(|p| p.parent())
            .map(|p| p.join("config"));
    }
    // 其余情况当作 Steam 根目录。
    Some(path.join("config"))
}

/// 把游戏列表同步为 SteamVR 原生 manifest。返回生成的 manifest 数量。
pub fn sync_native(games: &[Game], steam_config_dir: &Path) -> Result<usize, String> {
    fs::create_dir_all(steam_config_dir).map_err(|e| e.to_string())?;

    let manifest_dir = steam_config_dir.join(MANIFEST_DIR);
    fs::create_dir_all(&manifest_dir).map_err(|e| e.to_string())?;

    // 清理旧的、由本工具生成的 manifest 文件。
    if let Ok(entries) = fs::read_dir(&manifest_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("alvrhw_") && name.ends_with(".vrmanifest") {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    // 为每个游戏写入 manifest，收集其绝对路径。
    let mut managed_paths: Vec<String> = Vec::new();
    for game in games {
        let file_name = format!("alvrhw_{}.vrmanifest", sanitize_id(&game.id));
        let path = manifest_dir.join(&file_name);
        let manifest = build_manifest(game);
        let text = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
        fs::write(&path, text).map_err(|e| e.to_string())?;
        managed_paths.push(path.to_string_lossy().into_owned());
    }

    // 读写 appconfig.json：移除旧的由本工具管理路径，保留其他条目，加入当前。
    let appconfig_path = steam_config_dir.join("appconfig.json");
    let mut config: AppConfig = match fs::read_to_string(&appconfig_path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => AppConfig::default(),
    };
    config
        .manifest_paths
        .retain(|p| !is_managed_manifest_path(p, &manifest_dir));
    config.manifest_paths.extend(managed_paths.iter().cloned());

    let text = serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?;
    fs::write(&appconfig_path, text).map_err(|e| e.to_string())?;

    Ok(managed_paths.len())
}

/// 判断路径是否属于本工具管理的 manifest 目录。
fn is_managed_manifest_path(path: &str, manifest_dir: &Path) -> bool {
    let p = Path::new(path);
    let name = p.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
    name.starts_with("alvrhw_") && name.ends_with(".vrmanifest")
        || p.parent() == Some(manifest_dir)
}

/// 把 id 清理成安全的文件名字符。
fn sanitize_id(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> Game {
        Game {
            id: "game_1".into(),
            name: "测试 VR 游戏".into(),
            exe: "D:/games/vr.exe".into(),
            args: "-vrmode openvr".into(),
            start_dir: "D:/games".into(),
            icon: String::new(),
            cover: "D:/art/cover.png".into(),
        }
    }

    #[test]
    fn build_manifest_has_required_fields() {
        let manifest = build_manifest(&game());
        assert_eq!(manifest.source, "builtin");
        let app = &manifest.applications[0];
        assert_eq!(app.app_key, "alvrhw.game.game_1");
        assert_eq!(app.launch_type, "binary");
        assert_eq!(app.binary_path_windows.as_deref(), Some("D:/games/vr.exe"));
        assert_eq!(app.arguments.as_deref(), Some("-vrmode openvr"));
        assert_eq!(app.image_path.as_deref(), Some("D:/art/cover.png"));
        assert_eq!(
            app.strings["en_us"].name,
            "测试 VR 游戏"
        );
    }

    #[test]
    fn sync_native_creates_manifest_and_registers() {
        let temp = std::env::temp_dir().join(format!(
            "alvr_vrmanifest_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis()
        ));
        let steam_config = temp.join("config");
        // 预置一个用户已有的 manifest 路径，应被保留。
        fs::create_dir_all(&steam_config).unwrap();
        fs::write(
            steam_config.join("appconfig.json"),
            r#"{"manifest_paths":["C:/existing/user.vrmanifest"]}"#,
        )
        .unwrap();

        let count = sync_native(&[game()], &steam_config).unwrap();
        assert_eq!(count, 1);

        // manifest 文件已生成。
        let manifest_path = steam_config
            .join(MANIFEST_DIR)
            .join("alvrhw_game_1.vrmanifest");
        assert!(manifest_path.is_file());
        let parsed: VrManifest =
            serde_json::from_str(&fs::read_to_string(&manifest_path).unwrap()).unwrap();
        assert_eq!(parsed.applications[0].app_key, "alvrhw.game.game_1");

        // appconfig.json 保留已有路径并新增管理路径。
        let config: AppConfig =
            serde_json::from_str(&fs::read_to_string(steam_config.join("appconfig.json")).unwrap())
                .unwrap();
        assert!(config
            .manifest_paths
            .iter()
            .any(|p| p.contains("user.vrmanifest")));
        assert!(config
            .manifest_paths
            .iter()
            .any(|p| p.contains("alvrhw_game_1.vrmanifest")));

        let _ = fs::remove_dir_all(&temp);
    }
}
