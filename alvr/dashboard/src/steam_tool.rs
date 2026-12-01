//! 离线 SteamVR 游戏库工具。
//!
//! 无需启动 Dashboard、无需联网、无需 Steam 客户端正在运行，即可把游戏添加到 SteamVR 库。
//! 默认使用 SteamVR 原生 VRMANIFEST（--mode native）：游戏直接出现在 SteamVR 库中，
//! 不依赖 Steam 的「非 Steam 游戏」与 shortcuts.vdf。
//!
//! 用法：
//!   alvr-steam-tool add <名称> <可执行文件> [--steam-path PATH] [--args ARGS] [--icon PATH] [--cover PATH]
//!   alvr-steam-tool list
//!   alvr-steam-tool remove <ID>
//!   alvr-steam-tool set-path <PATH>
//!   alvr-steam-tool set-steamvr <PATH>
//!   alvr-steam-tool set-launch-mode <M>  启动方式：auto|steam|custom
//!   alvr-steam-tool launch               按当前启动方式启动 SteamVR
//!   alvr-steam-tool sync
//!   alvr-steam-tool help
//!
//! 全局选项：
//!   --mode native|steam|both  同步模式（默认 native，直接写入 SteamVR 游戏库）
//!   --launch-mode M           启动方式（默认 auto：自定义客户端 → Steam → 自动检测）
//!   --config-dir DIR          游戏库配置文件目录

#[cfg(not(target_arch = "wasm32"))]
#[path = "game_library/mod.rs"]
mod game_library;

#[cfg(not(target_arch = "wasm32"))]
use game_library::{GameLibrary, SteamvrLaunchMode, SyncMode};

#[cfg(not(target_arch = "wasm32"))]
fn default_config_dir() -> std::path::PathBuf {
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return std::path::PathBuf::from(appdata).join("alvr-hw");
        }
    }
    #[cfg(not(windows))]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return std::path::PathBuf::from(home).join(".config").join("alvr-hw");
        }
    }
    std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."))
}

/// 从参数列表中取出一个 `--key value` 选项，同时移除 key 与 value。
#[cfg(not(target_arch = "wasm32"))]
fn take_option(args: &mut Vec<String>, key: &str) -> Option<String> {
    if let Some(i) = args.iter().position(|a| a == key) {
        if i + 1 < args.len() {
            let value = args.remove(i + 1);
            args.remove(i);
            return Some(value);
        }
    }
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn mode_label(mode: SyncMode) -> &'static str {
    match mode {
        SyncMode::SteamVRNative => "SteamVR 原生游戏库",
        SyncMode::SteamShortcuts => "Steam 非 Steam 游戏",
        SyncMode::Both => "SteamVR + Steam 双模式",
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn print_help() {
    println!("alvr-steam-tool - 离线添加游戏到 SteamVR 游戏库");
    println!();
    println!("用法:");
    println!("  alvr-steam-tool add <名称> <可执行文件> [选项]");
    println!("      选项: --steam-path PATH  --args ARGS  --icon PATH  --cover PATH");
    println!("      添加后立即同步（纯本地操作，不联网）");
    println!("  alvr-steam-tool list                 列出已添加的游戏");
    println!("  alvr-steam-tool remove <ID>          删除游戏并同步");
    println!("  alvr-steam-tool set-path <PATH>      设置 Steam 路径（可不存在，自动创建）");
    println!("  alvr-steam-tool set-steamvr <PATH>   设置自定义 SteamVR 可执行文件路径");
    println!("  alvr-steam-tool set-launch-mode <M>  设置启动方式 auto|steam|custom（持久化）");
    println!("  alvr-steam-tool launch               按当前启动方式启动 SteamVR");
    println!("  alvr-steam-tool sync                 将当前游戏列表同步到 SteamVR");
    println!("  alvr-steam-tool help                 显示本帮助");
    println!();
    println!("启动方式（--launch-mode / set-launch-mode）:");
    println!("  auto   ：自定义 SteamVR 客户端 → 通过 Steam 客户端 → 自动检测（默认）");
    println!("  steam  ：通过 Steam 客户端启动（steam://rungameid/250820）");
    println!("  custom ：直接启动自定义/检测到的 SteamVR 客户端，不依赖 Steam");
    println!();
    println!("全局选项:");
    println!("  --mode native|steam|both  同步模式（默认 native：直接写入 SteamVR 游戏库，");
    println!("                            不依赖 Steam 客户端；steam=非 Steam 游戏快捷方式；both=两者）");
    println!("  --launch-mode M           临时覆盖本次启动方式（auto|steam|custom，不持久化）");
    println!("  --config-dir DIR          指定游戏库配置文件目录");
    println!("默认配置目录: {}", default_config_dir().display());
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        print_help();
        return;
    }

    let config_dir = take_option(&mut args, "--config-dir")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(default_config_dir);
    let mode = take_option(&mut args, "--mode")
        .and_then(|m| SyncMode::from_str(&m))
        .unwrap_or_default();
    let launch_mode = take_option(&mut args, "--launch-mode")
        .and_then(|m| SteamvrLaunchMode::from_str(&m));
    let cmd = args.remove(0);

    if cmd == "help" || cmd == "-h" || cmd == "--help" {
        print_help();
        return;
    }

    let mut lib = GameLibrary::load(&config_dir);
    // --launch-mode 可临时覆盖本次启动方式（不持久化）；set-launch-mode 才持久化。
    if let Some(lm) = launch_mode {
        lib.set_launch_mode_override(lm);
    }

    match cmd.as_str() {
        "add" => {
            if args.len() < 2 {
                eprintln!("用法: alvr-steam-tool add <名称> <可执行文件> [选项]");
                return;
            }
            let name = args.remove(0);
            let exe = args.remove(0);
            let steam_path = take_option(&mut args, "--steam-path");
            let game_args = take_option(&mut args, "--args").unwrap_or_default();
            let icon = take_option(&mut args, "--icon").unwrap_or_default();
            let cover = take_option(&mut args, "--cover").unwrap_or_default();

            if let Some(p) = steam_path {
                if let Err(e) = lib.set_steam_path(&p) {
                    eprintln!("设置 Steam 路径失败: {e}");
                }
            }

            match lib.add_game_offline(&name, &exe, &game_args, &icon, &cover) {
                Ok(id) => match lib.sync(mode) {
                    Ok(n) => println!(
                        "已添加「{name}」并同步到 {}（{n} 个目标，id={id}）",
                        mode_label(mode)
                    ),
                    Err(e) => println!(
                        "已添加「{name}」(id={id})，但同步失败: {e}。可稍后运行 sync 重试。"
                    ),
                },
                Err(e) => eprintln!("添加失败: {e}"),
            }
        }
        "list" => {
            println!(
                "Steam 路径: {}",
                if lib.steam_path().is_empty() {
                    "自动检测"
                } else {
                    lib.steam_path()
                }
            );
            let games = lib.games();
            if games.is_empty() {
                println!("(游戏库为空)");
            } else {
                for game in games {
                    println!(
                        "{}\t{}\t{}\t参数: {}",
                        game.id, game.name, game.exe, game.args
                    );
                }
            }
        }
        "remove" => {
            if args.is_empty() {
                eprintln!("用法: alvr-steam-tool remove <ID>");
                return;
            }
            let id = args.remove(0);
            match lib.remove_game(&id) {
                Ok(()) => match lib.sync(mode) {
                    Ok(n) => println!("已删除并同步到 {}（{n} 个目标）", mode_label(mode)),
                    Err(e) => println!("已删除，但同步失败: {e}"),
                },
                Err(e) => eprintln!("删除失败: {e}"),
            }
        }
        "set-path" => {
            if args.is_empty() {
                eprintln!("用法: alvr-steam-tool set-path <PATH>");
                return;
            }
            let path = args.remove(0);
            match lib.set_steam_path(&path) {
                Ok(()) => println!("Steam 路径已设置为: {path}"),
                Err(e) => eprintln!("设置失败: {e}"),
            }
        }
        "set-steamvr" => {
            if args.is_empty() {
                eprintln!("用法: alvr-steam-tool set-steamvr <PATH>（留空字符串恢复自动检测）");
                return;
            }
            let path = args.remove(0);
            match lib.set_steamvr_exe_path(&path) {
                Ok(()) => println!("SteamVR 可执行文件路径已设置为: {path}"),
                Err(e) => eprintln!("设置失败: {e}"),
            }
        }
        "set-launch-mode" => {
            if args.is_empty() {
                eprintln!("用法: alvr-steam-tool set-launch-mode <auto|steam|custom>");
                return;
            }
            let value = args.remove(0);
            match SteamvrLaunchMode::from_str(&value) {
                Some(lm) => match lib.set_steamvr_launch_mode(lm) {
                    Ok(()) => println!("SteamVR 启动方式已设置为: {}", lm.as_str()),
                    Err(e) => eprintln!("设置失败: {e}"),
                },
                None => eprintln!("无效的启动方式: {value}（可用 auto|steam|custom）"),
            }
        }
        "launch" => {
            println!("启动方式: {}", lib.steamvr_launch_mode().as_str());
            match lib.launch_steamvr() {
                Ok(path) => println!("已启动 SteamVR: {}", path.display()),
                Err(e) => eprintln!("启动失败: {e}"),
            }
        }
        "sync" => match lib.sync(mode) {
            Ok(n) => println!("已同步到 {}（{n} 个目标）", mode_label(mode)),
            Err(e) => eprintln!("同步失败: {e}"),
        },
        _ => {
            eprintln!("未知命令: {cmd}");
            print_help();
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {}
