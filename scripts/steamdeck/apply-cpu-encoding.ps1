[CmdletBinding()]
param(
    [string]$DashboardUrl = 'http://127.0.0.1:8082',
    [double]$Scale = 0.6,
    [int]$BitrateMbps = 20,
    [int]$Threads = 6,
    [switch]$Disable
)

# 把 ALVR 服务端切到 FFmpeg/x264 CPU 软编码推流。
# 用途：Steam Deck Windows 的 Valve 驱动没有硬件 H.264 编码器，必须用 CPU 编码。
# 前提：服务端为 --gpl 构建（driver_alvr_server.dll + avcodec-*.dll）。
# 使用当前 ALVR 版本的 HTTP API：POST /api/session/values，body 为 PathValuePair 数组。

$ErrorActionPreference = 'Stop'

function New-AlvrPath {
    param([Parameter(Mandatory)][string[]]$Names)
    @($Names | ForEach-Object { @{ Name = $_ } })
}

$force = -not $Disable.IsPresent

# 只设置存在且类型明确的叶子节点，避免整树替换导致类型不匹配。
$values = @(
    @{
        path  = New-AlvrPath @('session_settings', 'video', 'encoder_config', 'software', 'force_software_encoding')
        value = $force
    },
    @{
        path  = New-AlvrPath @('session_settings', 'video', 'encoder_config', 'software', 'thread_count')
        value = $Threads
    }
)

if ($force) {
    # 注意：当前 ALVR 的 session.json 对枚举使用带 variant 字段的表示，
    # 因此要分别设置 variant 与对应分支，而不是替换整个枚举对象。
    $values += @(
        @{
            path  = New-AlvrPath @('session_settings', 'video', 'preferred_codec', 'variant')
            value = 'H264'
        },
        @{
            path  = New-AlvrPath @('session_settings', 'video', 'transcoding_view_resolution', 'variant')
            value = 'Scale'
        },
        @{
            path  = New-AlvrPath @('session_settings', 'video', 'transcoding_view_resolution', 'Scale')
            value = $Scale
        },
        @{
            path  = New-AlvrPath @('session_settings', 'video', 'bitrate', 'mode', 'variant')
            value = 'ConstantMbps'
        },
        @{
            path  = New-AlvrPath @('session_settings', 'video', 'bitrate', 'mode', 'ConstantMbps')
            value = [int64]$BitrateMbps
        }
    )
}

$headers = @{ 'X-ALVR' = 'true' }
$body = $values | ConvertTo-Json -Depth 15 -Compress
$uri = "$($DashboardUrl.TrimEnd('/'))/api/session/values"

try {
    Invoke-WebRequest -Uri $uri -Method Post -Headers $headers -ContentType 'application/json' -TimeoutSec 8 -Body $body | Out-Null
}
catch {
    throw "无法连接 ALVR 服务端 $DashboardUrl。请先启动 ALVR Dashboard.exe（它会拉起服务端）。原始错误：$($_.Exception.Message)"
}

if ($force) {
    Write-Host "CPU 软编码(x264)已开启：$Threads 线程，分辨率 $Scale，码率 $BitrateMbps Mbps，H.264。"
} else {
    Write-Host "CPU 软编码已关闭（force_software_encoding=false）。"
}
Write-Host "请在 Dashboard 中点击「Restart SteamVR」使编码器设置生效。"
