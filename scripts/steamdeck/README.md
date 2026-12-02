# Steam Deck Windows — CPU 软编码（x264）推流

Steam Deck 在 Windows 下，Valve 的显卡驱动**不提供硬件 H.264 编码器**，所以 ALVR
默认的 AMF/NVENC 硬件编码无法工作，必须改用 FFmpeg/x264 的 **CPU 软编码**推流。

本目录提供一键配置脚本，把 ALVR 服务端切到 CPU 软编码。

## 前提

1. 使用**带 GPL 软编码的 ALVR 服务端**（`--gpl` 构建）。本项目 CI 产出的
   `server-windows.zip` 已编入 x264 后端并随包附带 `avcodec-*.dll`，直接用即可。
2. 已安装并启动 ALVR Dashboard（它会同时启动 ALVR 服务端，HTTP API 监听 `127.0.0.1:8082`）。

## 自动配置（Steam Deck 上免脚本）

新版本 Dashboard 在 Steam Deck 上**首次启动会自动启用 CPU 软编码**（6 线程 / 0.6x /
20Mbps / H264），无需运行任何脚本。自动配置只做一次（标记文件
`config/steamdeck_cpu_encoding_applied`），之后你在设置页的修改不会被覆盖。
检测依据：Windows 系统型号 `SystemProductName` 含 `Steam Deck` / `Galileo` / `Jupiter`。

## 手动开启 / 调整 CPU 推流

如需改参数或在非自动识别的机器上启用，在 PowerShell 中运行：

```powershell
cd <ALVR 安装目录>
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\steamdeck\apply-cpu-encoding.ps1
```

脚本会通过 Dashboard 的本地 HTTP API 写入以下设置：

| 设置项 | 值 | 说明 |
|---|---|---|
| `force_software_encoding` | `true` | 强制走 FFmpeg/x264 CPU 编码 |
| `thread_count` | `6` | 编码线程数（Steam Deck 8 核，留余量给游戏） |
| 串流分辨率 | `Scale 0.6` | 降低编码负载（可按性能调整） |
| 码率 | `20 Mbps` 固定 | 软编码下不宜过高 |
| 编码格式 | `H.264` | x264 软编码最稳 |

可自定义参数：

```powershell
# 更高分辨率 / 码率 / 线程
powershell -NoProfile -File .\scripts\steamdeck\apply-cpu-encoding.ps1 -Scale 0.8 -BitrateMbps 25 -Threads 8

# 指定非默认端口
powershell -NoProfile -File .\scripts\steamdeck\apply-cpu-encoding.ps1 -WebServerPort 8083
```

执行后**在 Dashboard 里点一次「Restart SteamVR」**让驱动重新加载编码器设置。

## 恢复硬件编码 / 关闭 CPU 推流

```powershell
powershell -NoProfile -File .\scripts\steamdeck\apply-cpu-encoding.ps1 -Disable
```

## 手动验证

确认软编码已生效：查看 `ALVR\logs` 里的日志，出现
`Try to use VideoEncoderSW` / `Initializing VideoEncoderSW` 即为 CPU 编码。
若报 `Could not find codec id` 或找不到 `avcodec-*.dll`，说明服务端不是 GPL 构建。

## 备注

- CPU 软编码较重，建议先把游戏和 ALVR 串流分辨率调低（脚本已设 0.6x）。
- 帧率若不稳，可进一步把 `-Scale` 降到 0.5、`-BitrateMbps` 降到 15。
- 若你想完全还原默认配置，在 Dashboard 里「Settings → 恢复默认」即可。
