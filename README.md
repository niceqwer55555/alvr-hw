# alvr-hw

本仓库在 [ALVR](https://github.com/alvr-org/ALVR) 上游基础上构建，新增了以下特性：

- **中文支持**：Dashboard 界面与设置项支持简体中文，可在侧边栏切换语言（自动保存）。
- **游戏库功能**：在 Dashboard 的「🎮 游戏库」页添加/编辑游戏并同步到 SteamVR，打开 SteamVR 后即可在库中看到；支持自定义 Steam 路径、启动参数、自定义图标与封面，并保留已有的非 Steam 游戏。
- **离线游戏库工具**：独立的 `alvr-steam-tool` 命令行工具，无需启动 Dashboard、无需联网即可把游戏添加到 SteamVR（见下）。

## 离线添加游戏到 SteamVR

编译出命令行工具后即可纯本地操作（不联网、不需要 Steam 正在运行）：

```bash
cargo build -p alvr_dashboard --bin alvr-steam-tool
BIN=target/debug/alvr-steam-tool

# 添加游戏并立即同步到 SteamVR（可执行文件可暂不存在，便于预配置）
$BIN add "我的游戏" "D:/games/game.exe" --steam-path "C:/Program Files/Steam" --args "-windowed"

$BIN list                       # 列出已添加的游戏
$BIN remove <ID>                # 删除并同步
$BIN set-path "C:/Program Files/Steam"  # 设置 Steam 路径（可不存在，自动创建）
$BIN sync                       # 重新同步当前游戏列表
$BIN help                       # 帮助
```

- 若指定的 Steam 目录尚不存在或尚无用户数据，会自动创建 `userdata/0/config/shortcuts.vdf`，SteamVR 首次启动即可读到。
- 全局选项 `--config-dir DIR` 可指定游戏库配置文件目录；默认 Windows 为 `%APPDATA%/alvr-hw`，Linux/macOS 为 `~/.config/alvr-hw`。
- 同步时只覆盖本工具管理的条目，保留用户已有的其他非 Steam 游戏。

## 本地编译

一键脚本 `scripts/build.sh`（支持离线编译）：

```bash
./scripts/build.sh                # 首次联网编译（拉取依赖）
./scripts/build.sh --offline      # 离线编译（使用本地 cargo 缓存）
./scripts/build.sh --release      # 发布构建
./scripts/build.sh --test         # 运行游戏库单元测试
./scripts/build.sh --check-deps   # 仅检查系统依赖
```

**离线编译前提**：先在联网环境运行一次 `./scripts/build.sh` 缓存依赖，并确保 `openvr` 子模块已初始化（`git submodule update --init --depth 1 openvr`）。Linux 系统依赖安装命令可用 `./scripts/build.sh --check-deps` 查看。

## GitHub Actions 自动编译与上传

`.github/workflows/build-alvr-hw.yml` 在 push/PR 到 `main`、手动触发、或推送 `v*` 标签时运行：

- **校验**：编译 Dashboard + 离线工具，运行游戏库单元测试。
- **服务端**：Windows（`alvr_streamer_windows.zip`）与 Linux（`alvr_streamer_linux.tar.xz`）两个平台编译打包。
- **客户端**：Android OpenXR APK（`alvr_client_android.apk`）。
- **上传**：所有产物作为 Actions artifact 上传；推送 `v*` 标签时自动上传到对应 GitHub Release。

也可在 Actions 页面手动触发。

---

<p align="center"> <img width="500" src="resources/ALVR-Grey.svg"/> </p>

# ALVR - Air Light VR

[![badge-discord][]][link-discord] [![badge-matrix][]][link-matrix] [![badge-opencollective][]][link-opencollective]

Stream VR games from your PC to your headset over Wi-Fi.  
This is a fork of [ALVR](https://github.com/polygraphene/ALVR).

### Direct download (latest version):
### [Windows Launcher](https://github.com/alvr-org/ALVR/releases/latest/download/alvr_launcher_windows.zip) | [Linux Launcher](https://github.com/alvr-org/ALVR/releases/latest/download/alvr_launcher_linux.tar.gz)

## Compatibility

|          VR Headset          |                                        Support                                         |
| :--------------------------: | :------------------------------------------------------------------------------------: |
|       Apple Vision Pro       |    :heavy_check_mark: ([store link](https://apps.apple.com/app/alvr/id6479728026))     |
|      Quest 1/2/3/3S/Pro      | :heavy_check_mark: ([store link](https://www.meta.com/experiences/7674846229245715) *) |
|     Pico Neo 3/4/4 Ultra     |                                   :heavy_check_mark:                                   |
|    Play For Dream YVR 1/2/MR |                                   :heavy_check_mark:                                   |
| Vive Focus 3/Vision/XR Elite |                                   :heavy_check_mark:                                   |
|     PhoneVR (smartphone)     |     :heavy_check_mark: ** ([repo](https://github.com/PhoneVR-Developers/PhoneVR))      |
|        Android/Monado        |                                   :warning: **                                         |
|           Lynx R1            |                                   :warning: ***                                        |
|          Oculus Go           |                 :x: ([old repo](https://github.com/polygraphene/ALVR))                 |

\* ALVR for Quest 1 is not available through the Meta store.  
\** Works on some smartphones, but has not been extensively tested.
\*** Temporarily removed, last supported on version [20.14.1](https://github.com/alvr-org/ALVR/releases/tag/v20.14.1).

|     PC OS      |                                    Support                                    |
| :------------: | :---------------------------------------------------------------------------: |
| Windows 10/11  | :heavy_check_mark: ([store link](https://store.steampowered.com/app/3312710)) |
| Windows XP/7/8 |                                      :x:                                      |
|     Linux      |                             :heavy_check_mark:****                            |
|     macOS      |                                      :x:                                      |

\**** Please check the wiki for detailed compatibility information.

### Requirements

-   A supported standalone VR headset (see compatibility table above).
-   SteamVR.
-   A high-end gaming PC:
    -   See the OS compatibility table above.
    -   NVIDIA GPU with NVENC support (GTX 1000 series or newer), an AMD GPU with AMF VCE support, or an INTEL GPU with VPL support (Arc, Tiger Lake or newer), with the latest drivers.
    -   On laptops with both an integrated GPU (Intel HD, AMD iGPU) and a dedicated GPU (NVIDIA GTX/RTX, AMD HD/R5/R7), make sure to assign the dedicated GPU (or "high performance graphics adapter") to ALVR and SteamVR for the best performance and compatibility.  
        (NVIDIA: Nvidia Control Panel → 3D Settings → Application Settings; AMD: similar method)

-   Network:
    -   802.11ac 5 GHz Wi-Fi for the headset, and wired Ethernet for the PC is recommended.
    -   The PC and the headset must be connected to the same router (or use a routed connection as described [here](https://github.com/alvr-org/ALVR/wiki/ALVR-v14-and-Above)).

## Installation

Follow the [installation guide](https://github.com/alvr-org/ALVR/wiki/Installation-guide).

## Troubleshooting

-   See the [Troubleshooting](https://github.com/alvr-org/ALVR/wiki/Troubleshooting) page, and [Linux Troubleshooting](https://github.com/alvr-org/ALVR/wiki/Linux-Troubleshooting) if applicable.
-   Configuration recommendations and additional information can be found [here](https://github.com/alvr-org/ALVR/wiki/Information-and-Recommendations).

## Uninstallation

Open `ALVR Dashboard.exe`, go to the `Installation` tab, then press `Remove firewall rules`.  
Close the ALVR window and delete the ALVR folder.

## Build from Source

Follow the [build guide](https://github.com/alvr-org/ALVR/wiki/Building-From-Source).

## License

ALVR is licensed under the [MIT License](LICENSE).

## Privacy Policy

ALVR apps do not directly collect any personal data.

## Donate

If you would like to support this project, you can donate through our [Open Source Collective account](https://opencollective.com/alvr).

[badge-discord]: https://img.shields.io/discord/720612397580025886?style=for-the-badge&logo=discord&color=5865F2 "Join us on Discord"
[link-discord]: https://discord.gg/ALVR
[badge-matrix]: https://img.shields.io/static/v1?label=chat&message=%23alvr&style=for-the-badge&logo=matrix&color=blueviolet "Join us on Matrix"
[link-matrix]: https://matrix.to/#/#alvr:ckie.dev?via=ckie.dev
[badge-opencollective]: https://img.shields.io/opencollective/all/alvr?style=for-the-badge&logo=opencollective&color=79a3e6 "Donate"
[link-opencollective]: https://opencollective.com/alvr
