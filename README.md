# alvr-hw

本仓库在 [ALVR](https://github.com/alvr-org/ALVR) 上游基础上构建，新增了以下特性：

- **中文支持**：Dashboard 界面与设置项支持简体中文，可在侧边栏切换语言（自动保存）。
- **游戏库功能**：在 Dashboard 的「🎮 游戏库」页添加/编辑游戏并同步到 SteamVR，打开 SteamVR 后即可在库中看到；支持自定义 Steam 路径、启动参数、自定义图标与封面。
- **SteamVR 原生游戏库（不依赖 Steam 客户端）**：默认通过 SteamVR 原生 VRMANIFEST 机制，把游戏直接注册进 SteamVR 游戏库，无需 Steam 客户端、无需 `shortcuts.vdf`。可选三种同步模式：`native`（默认）、`steam`、`both`。
- **兼容两种 SteamVR 启动方式**：支持「通过 Steam 客户端启动」与「自定义 SteamVR 客户端直接启动」；提供 `auto`（自定义客户端 → Steam → 自动检测，默认）、`steam`、`custom` 三种方式，可随时切换。
- **离线游戏库工具**：独立的 `alvr-steam-tool` 命令行工具，无需启动 Dashboard、无需联网即可把游戏添加到 SteamVR（见下）。

## 离线添加游戏到 SteamVR

编译出命令行工具后即可纯本地操作（不联网、不需要 Steam 正在运行）：

```bash
cargo build -p alvr_dashboard --bin alvr-steam-tool
BIN=target/debug/alvr-steam-tool

# 添加游戏（默认 native 模式：直接写入 SteamVR 游戏库，不依赖 Steam 客户端）
$BIN add "我的游戏" "D:/games/game.exe" --steam-path "C:/Program Files/Steam" --args "-vrmode openvr"

$BIN list                       # 列出已添加的游戏
$BIN remove <ID>                # 删除并同步
$BIN set-path "C:/Program Files/Steam"          # 设置 Steam 路径（可不存在，自动创建）
$BIN set-steamvr "D:/SteamVR/bin/win64/vrmonitor.exe"  # 设置自定义 SteamVR 可执行文件路径
$BIN set-launch-mode auto       # 设置启动方式：auto|steam|custom（持久化）
$BIN launch                     # 按当前启动方式启动 SteamVR
$BIN sync                       # 重新同步当前游戏列表
$BIN help                       # 帮助
```

同步模式（全局选项 `--mode`）：

| 模式 | 说明 |
|------|------|
| `native`（默认） | SteamVR 原生 VRMANIFEST：生成 `.vrmanifest` 并写入 `<Steam>/config/appconfig.json` 的 `manifest_paths`，游戏直接出现在 SteamVR 库，**不依赖 Steam 客户端 / shortcuts.vdf** |
| `steam` | 写入 Steam 非 Steam 游戏快捷方式 `shortcuts.vdf`（OpenVR=1） |
| `both` | 两种都写 |

```bash
$BIN --mode steam sync          # 仅写 Steam 非 Steam 游戏
$BIN --mode both add "游戏" "D:/game.exe"   # 双模式
```

- `native` 模式只管理自己生成的 `alvrhw_*.vrmanifest`，**保留 appconfig.json 中已有的其他 manifest**；删除游戏时自动移除对应条目。
- 全局选项 `--config-dir DIR` 可指定游戏库配置文件目录（默认 Windows `%APPDATA%/alvr-hw`，Linux/macOS `~/.config/alvr-hw`）。
- Dashboard 的「SteamVR 设置」区可设置自定义 SteamVR 路径并一键启动；「同步模式」区可切换上述三种模式。

### SteamVR 启动方式

兼容「通过 Steam 启动」与「自定义 SteamVR 客户端」，可用 `set-launch-mode` 持久化设置，或用全局选项 `--launch-mode` 临时覆盖本次启动：

| 方式 | 说明 |
|------|------|
| `auto`（默认） | 优先用自定义 SteamVR 客户端 → 否则通过 Steam 客户端（`steam://rungameid/250820`）→ 再否则自动检测常见 SteamVR 可执行文件 |
| `steam` | 强制通过 Steam 客户端启动 SteamVR（需已安装 Steam） |
| `custom` | 直接启动自定义/检测到的 SteamVR 可执行客户端，不依赖 Steam |

```bash
$BIN set-launch-mode steam      # 固定通过 Steam 启动
$BIN --launch-mode custom launch   # 本次直接用自定义客户端启动（不持久化）
$BIN launch                     # 按已保存的方式启动
```

两种启动方式都兼容本项目的游戏库（`native`/`steam`/`both` 同步模式）：无论由 Steam 还是直接由 SteamVR 启动，游戏都会出现在 SteamVR 库中。Dashboard 的「SteamVR 设置」区也提供启动方式单选。

> 无论用 Dashboard 的游戏库「Launch SteamVR」按钮还是 `alvr-steam-tool launch`，启动前都会把当前安装的 ALVR 驱动写入 `openvrpaths.vrpath` 的 `external_drivers`，并注销其它目录残留的旧 ALVR 驱动。SteamVR 的「设置 → 加载项」只显示已注册且能加载的驱动；如果之前从别处启动 SteamVR 看不到 ALVR，通常是旧驱动残留注册项导致加载失败，重启一次 Dashboard/CLI 启动即可自动清理。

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

## PC 软解接收端（FFmpeg 纯软件解码）

`pc-receiver/` 是一个**独立 crate**（自带 `Cargo.lock`，不依赖上游 ALVR workspace），参考 `ALVR-HuaweiVR` 的 `hvr-alvr-win-sink` 实现。适合在没有硬解能力的低配 PC 上接收 ALVR 串流：

- 接收 ALVR v20 H.264 Annex B 流 → **FFmpeg 子进程管道纯软解**为 BGRA 帧。
- 视频布局为 SBS（左右并排）/ TB（上下），解码分辨率 = 单眼 × 2。
- 自带 ALVR v20 线协议（发现/握手/控制/流/tracking）、SBS 帧输出桥接与 IMU 头姿回传。
- 26 个单元测试覆盖协议/解码/渲染桥接/设备状态。

```bash
cd pc-receiver
cargo test                    # 运行单元测试
cargo build --release         # Linux 版
cargo build --release --target x86_64-pc-windows-gnu   # Windows 版（需 mingw-w64）
hvr-alvr-win-sink --selftest  # 协议自检
```

**运行时依赖**：需 `ffmpeg` 可执行文件（Windows 为 `ffmpeg.exe`，放同目录或加入 PATH；也可用 `FFMPEG` 环境变量指定）。详细 topology、配置、渲染器补丁见 `pc-receiver/docs/`。

## Steam Deck Windows — CPU 软编码推流（x264）

Steam Deck 在 Windows 下，Valve 显卡驱动**没有硬件 H.264 编码器**，ALVR 默认的
AMF/NVENC 硬编无法工作，需改用 FFmpeg/x264 的 **CPU 软编码**推流。

- 本项目 CI 产出的 `server-windows.zip` 已用 `--gpl` 编译，**内置 x264 软编码后端**
  （`VideoEncoderSW`）并随包附带 `avcodec-*.dll`，下载即可用。
- **自动配置**：Dashboard 在 Steam Deck 上首次启动会自动启用 CPU 软编码（6 线程 /
  0.6x / 20Mbps / H264），只做一次，之后你在设置页的修改不会被覆盖。
- 手动调整参数：在 PowerShell 中运行（会写入 Dashboard 本地 API，随后在 Dashboard 点
  「Restart SteamVR」生效）：

  ```powershell
  powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\steamdeck\apply-cpu-encoding.ps1
  ```

  默认参数：`x264`，6 线程，串流分辨率 0.6x，20 Mbps，H.264。可用
  `-Scale 0.8 -BitrateMbps 25 -Threads 8` 覆盖；`-Disable` 关闭软编码。
- 验证：日志出现 `Try to use VideoEncoderSW` / `Initializing VideoEncoderSW` 即生效。
- 详细说明见 `scripts/steamdeck/README.md`。

## GitHub Actions 自动编译与上传

`.github/workflows/build-alvr-hw.yml` 在 push/PR 到 `main`、手动触发、或推送 `v*` 标签时运行：

- **校验**：编译 Dashboard + 离线工具，运行游戏库单元测试。
- **服务端**：Windows（`alvr_streamer_windows.zip`，**带 `--gpl`，内置 x264 CPU 软编码**）与 Linux（`alvr_streamer_linux.tar.xz`）两个平台编译打包。
- **客户端**：Android OpenXR APK（`alvr_client_android.apk`）。
- **PC 软解接收端**：Windows（`pc-receiver-windows.zip`，mingw 交叉编译）与 Linux（`pc-receiver-linux.zip`）两个平台，含 FFmpeg 软解与 26 项单测。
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
