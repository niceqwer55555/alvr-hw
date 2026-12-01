//! 离线 SteamVR 游戏库工具。
//!
//! 无需启动 Dashboard、无需联网、无需 Steam 客户端正在运行，即可把游戏添加为
//! Steam 非 Steam 快捷方式（OpenVR=1），打开 SteamVR 后即可在库中看到。
//!
//! 用法：
//!   alvr-steam-tool add <名称> <可执行文件> [--steam-path PATH] [--args ARGS] [--icon PATH] [--cover PATH]
//!   alvr-steam-tool list
//!   alvr-steam-tool remove <ID>
//!   alvr-steam-tool set-path <PATH>
//!   alvr-steam-tool sync
//!   alvr-steam-tool help

#[cfg(not(target_arch = "wasm32"))]
#[path = "game_library/mod.rs"]
mod game_library;

#[cfg(not(target_arch = "wasm32"))]
use game_library::GameLibrary;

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
fn print_help() {
    println!("alvr-steam-tool - 离线添加游戏到 SteamVR 游戏库");
    println!();
    println!("用法:");
    println!("  alvr-steam-tool add <名称> <可执行文件> [选项]");
    println!("      选项: --steam-path PATH  --args ARGS  --icon PATH  --cover PATH");
    println!("      添加后立即同步到 SteamVR（纯本地操作，不联网）");
    println!("  alvr-steam-tool list                 列出已添加的游戏");
    println!("  alvr-steam-tool remove <ID>          删除游戏并同步");
    println!("  alvr-steam-tool set-path <PATH>      设置 Steam 路径（可不存在，自动创建）");
    println!("  alvr-steam-tool sync                 将当前游戏列表同步到 SteamVR");
    println!("  alvr-steam-tool help                 显示本帮助");
    println!();
    println!("全局选项: --config-dir DIR  指定配置文件目录");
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
    let cmd = args.remove(0);

    if cmd == "help" || cmd == "-h" || cmd == "--help" {
        print_help();
        return;
    }

    let mut lib = GameLibrary::load(&config_dir);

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
                Ok(id) => match lib.sync_to_steam() {
                    Ok(n) => println!(
                        "已添加「{name}」并同步到 {n} 个 Steam 用户目录 (id={id})"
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
                Ok(()) => match lib.sync_to_steam() {
                    Ok(n) => println!("已删除并同步到 {n} 个 Steam 用户目录"),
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
        "sync" => match lib.sync_to_steam() {
            Ok(n) => println!("已同步到 {n} 个 Steam 用户目录"),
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
