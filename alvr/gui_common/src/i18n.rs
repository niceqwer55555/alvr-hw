//! 国际化（i18n）支持。
//!
//! 提供界面文案的翻译与当前语言状态管理。Dashboard 启动时从配置文件读取
//! 语言设置并调用 [`set_language`]；界面代码通过 [`tr`] 获取翻译后的文案。
//! 未在词库中收录的文案会原样返回，因此新增文案无需等待翻译即可正常显示。

use std::sync::{Mutex, OnceLock};

/// 界面支持的语言。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Language {
    /// 英文（ALVR 上游默认语言）。
    #[default]
    English,
    /// 简体中文。
    Chinese,
}

impl Language {
    pub const ALL: [Language; 2] = [Language::English, Language::Chinese];

    /// 从配置字符串解析语言。
    pub fn from_str(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "zh" | "zh-cn" | "zh_cn" | "chinese" | "中文" | "简体中文" => Language::Chinese,
            _ => Language::English,
        }
    }

    /// 写入配置文件使用的标识。
    pub fn as_str(self) -> &'static str {
        match self {
            Language::English => "en",
            Language::Chinese => "zh-CN",
        }
    }

    /// 语言选择器里显示的名称。
    pub fn display_name(self) -> &'static str {
        match self {
            Language::English => "English",
            Language::Chinese => "简体中文",
        }
    }
}

static CURRENT_LANGUAGE: OnceLock<Mutex<Language>> = OnceLock::new();

fn language_slot() -> &'static Mutex<Language> {
    CURRENT_LANGUAGE.get_or_init(|| Mutex::new(Language::English))
}

/// 获取当前界面语言。
pub fn current_language() -> Language {
    *language_slot().lock().unwrap()
}

/// 设置当前界面语言。
pub fn set_language(language: Language) {
    *language_slot().lock().unwrap() = language;
}

/// 把界面文案翻译成当前语言，未收录的文案原样返回。
pub fn tr(text: &str) -> String {
    if current_language() == Language::Chinese {
        translate_to_chinese(text).to_owned()
    } else {
        text.to_owned()
    }
}

/// 简体中文词库。条目以 ALVR 界面中出现的英文原文作为键。
fn translate_to_chinese(text: &str) -> &str {
    match text {
        // ── 主界面 / 标签页 ──────────────────────────────────────────────
        "🔌  Devices" => "🔌  设备",
        "📈  Statistics" => "📈  统计",
        "🔧  Settings" => "🔧  设置",
        "💾  Installation" => "💾  安装",
        "📝  Logs" => "📝  日志",
        "🐞  Debug" => "🐞  调试",
        "ℹ  About" => "ℹ  关于",
        "🎮  Games" => "🎮  游戏库",
        "SteamVR is restarting" => "SteamVR 正在重启",
        "Restart SteamVR" => "重启 SteamVR",
        "Launch SteamVR" => "启动 SteamVR",
        "SteamVR:" => "SteamVR：",
        "Connected" => "已连接",
        "Disconnected" => "未连接",
        "Language" => "语言",
        "Presets" => "预设",
        "Video" => "视频",
        "Audio" => "音频",
        "Headset" => "头显",
        "Connection" => "连接",
        "Extra" => "其他",
        "Controllers" => "控制器",
        "Devices" => "设备",
        "Statistics" => "统计",
        "Settings" => "设置",
        "Installation" => "安装",
        "Logs" => "日志",
        "Debug" => "调试",
        "About" => "关于",
        "Games" => "游戏库",

        // ── 关于页 ────────────────────────────────────────────────────────
        "Visit us on GitHub" => "访问我们的 GitHub",
        "Join us on Discord" => "加入我们的 Discord",
        "Latest release" => "最新版本",
        "Donate to ALVR on Open Collective" => "通过 Open Collective 捐助 ALVR",
        "License:" => "许可证：",

        // ── 通用按钮 / 提示 ────────────────────────────────────────────────
        "Add" => "添加",
        "Remove" => "删除",
        "Delete" => "删除",
        "Edit" => "编辑",
        "Save" => "保存",
        "Cancel" => "取消",
        "Close" => "关闭",
        "Confirm" => "确认",
        "Continue" => "继续",
        "Back" => "返回",
        "Next" => "下一步",
        "Finish" => "完成",
        "Refresh" => "刷新",
        "Reset" => "重置",
        "Search" => "搜索",
        "Open" => "打开",
        "Launch" => "启动",
        "Install" => "安装",
        "Retry" => "重试",
        "Yes" => "是",
        "No" => "否",
        "None" => "无",
        "Default" => "默认",
        "Name" => "名称",
        "Type" => "类型",
        "Path" => "路径",
        "Description" => "描述",
        "Status" => "状态",
        "Error" => "错误",
        "Warning" => "警告",
        "Success" => "成功",
        "Info" => "信息",
        "Loading..." => "加载中...",
        "Unknown" => "未知",
        "Enabled" => "已启用",
        "Disabled" => "已禁用",

        // ── 游戏库 ────────────────────────────────────────────────────────
        "Game Library" => "游戏库",
        "Add Game" => "添加游戏",
        "Game name" => "游戏名称",
        "Executable path" => "可执行文件路径",
        "Launch options" => "启动参数",
        "Start directory" => "工作目录",
        "No games added yet." => "尚未添加游戏。",
        "Add a game to see it in SteamVR's library." => "添加游戏后即可在 SteamVR 库中看到它。",
        "Sync to SteamVR" => "同步到 SteamVR",
        "Remove Game" => "删除游戏",
        "Remove selected game?" => "确定删除选中的游戏吗？",
        "Browse..." => "浏览...",
        "Select executable" => "选择可执行文件",
        "SteamVR shortcuts updated." => "SteamVR 快捷方式已更新。",
        "Failed to update SteamVR shortcuts: " => "更新 SteamVR 快捷方式失败：",
        "Steam installation not found." => "未找到 Steam 安装目录。",
        "Game added and synced to SteamVR." => "游戏已添加并同步到 SteamVR。",
        "Game removed from SteamVR." => "游戏已从 SteamVR 中移除。",
        "Steam Settings" => "Steam 设置",
        "Steam path" => "Steam 路径",
        "Save Path" => "保存路径",
        "Auto Detect" => "自动检测",
        "Auto" => "自动",
        "Steam path saved." => "Steam 路径已保存。",
        "Auto detect enabled." => "已启用自动检测。",
        "SteamVR Settings" => "SteamVR 设置",
        "SteamVR exe path" => "SteamVR 可执行文件路径",
        "SteamVR path saved." => "SteamVR 路径已保存。",
        "SteamVR launched:" => "已启动 SteamVR：",
        "Launch mode" => "启动方式",
        "Via Steam" => "通过 Steam 启动",
        "Custom client" => "自定义客户端",
        "Launch mode saved." => "启动方式已保存。",
        "Sync mode" => "同步模式",
        "SteamVR library (no Steam client)" => "SteamVR 游戏库（无需 Steam 客户端）",
        "Steam non-Steam games" => "Steam 非 Steam 游戏",
        "Both" => "两者",
        "Native mode adds games directly to SteamVR without Steam." => "原生模式无需 Steam，直接将游戏添加到 SteamVR。",
        "Edit Game" => "编辑游戏",
        "Custom icon" => "自定义图标",
        "Custom cover" => "自定义封面",
        "Custom artwork set" => "已设置自定义图标/封面",
        "Select Steam folder" => "选择 Steam 文件夹",
        "Select image" => "选择图片",
        "Image" => "图片",

        // ── 设置项 display_name（来自 settings-schema）────────────────────
        "10-bit encoding" => "10 位编码",
        "1/4 resolution" => "1/4 分辨率",
        "Allow remote dashboard access" => "允许远程访问控制面板",
        "Allow untrusted HTTP" => "允许不受信任的 HTTP",
        "AMF" => "AMF",
        "AV1" => "AV1",
        "Average buffering" => "平均缓冲",
        "Baseline" => "基线",
        "Batch size" => "批处理大小",
        "Body Tracking" => "身体追踪",
        "By index" => "按索引",
        "By name (substring)" => "按名称（子串）",
        "CABAC" => "CABAC",
        "CAVLC" => "CAVLC",
        "CBR" => "CBR（恒定码率）",
        "Center region size" => "中心区域大小",
        "Center shift" => "中心偏移",
        "Clamp HDR extended range" => "限制 HDR 扩展范围",
        "Client-side foveation" => "客户端注视点渲染",
        "Client-side post-processing" => "客户端后处理",
        "Constant" => "恒定",
        "CPU" => "CPU",
        "DSCP (packet prio hints)" => "DSCP（数据包优先级提示）",
        "Duration" => "持续时间",
        "Enable HDR" => "启用 HDR",
        "Enable High-Motion Quality Boost" => "启用高动态画质增强",
        "Enable Pre-analysis" => "启用预分析",
        "Enable VBAQ/CAQ" => "启用 VBAQ/CAQ",
        "Encoder thread count" => "编码器线程数",
        "Encoding Gamma" => "编码伽马",
        "Extra OpenVR properties" => "额外 OpenVR 属性",
        "Eye-tracked foveated encoding" => "眼动注视点编码",
        "Fake Vive Trackers" => "模拟 Vive 追踪器",
        "Force HDR sRGB Correction" => "强制 HDR sRGB 校正",
        "Force software encoding" => "强制软件编码",
        "Foveation offset" => "注视点偏移",
        "FPS reset threshold multiplier" => "帧率重置阈值倍数",
        "GPU" => "GPU",
        "h264" => "h264",
        "h264: Profile" => "h264：配置文件",
        "HDR" => "HDR",
        "Headset microphone" => "头显麦克风",
        "Headset speaker" => "头显扬声器",
        "HEVC" => "HEVC",
        "High" => "高",
        "HSV Chroma Key" => "HSV 色度键",
        "Hue end max" => "色相结束最大值",
        "Hue end min" => "色相结束最小值",
        "Hue start max" => "色相起始最大值",
        "Hue start min" => "色相起始最小值",
        "latency overstep" => "延迟超步",
        "Local OSC port" => "本地 OSC 端口",
        "Main" => "主要",
        "Map non-held controllers to SteamVR trackers" => "将未持握的控制器映射为 SteamVR 追踪器",
        "Maximum bitrate" => "最大码率",
        "Maximum buffering" => "最大缓冲",
        "Maximum decoder latency" => "最大解码延迟",
        "Maximum network latency" => "最大网络延迟",
        "Minimum bitrate" => "最小码率",
        "Minimum duration" => "最短持续时间",
        "Minimum IDR interval" => "最小 IDR 间隔",
        "Mute desktop audio when streaming" => "串流时静音桌面音频",
        "NVENC" => "NVENC",
        "Object Tracking" => "物体追踪",
        "Open and close SteamVR automatically" => "自动打开和关闭 SteamVR",
        "Pico 4" => "Pico 4",
        "Power Saving" => "节能",
        "Prediction" => "预测",
        "Preferred FPS" => "首选帧率",
        "PSVR2 Sense Controller" => "PSVR2 Sense 控制器",
        "Quality preset" => "画质预设",
        "Quest 1" => "Quest 1",
        "Quest 1 Touch" => "Quest 1 Touch",
        "Quest 2" => "Quest 2",
        "Quest 2 Touch" => "Quest 2 Touch",
        "Quest 3 Touch Plus" => "Quest 3 Touch Plus",
        "Quest Pro" => "Quest Pro",
        "Receive size" => "接收大小",
        "RGB Chroma Key" => "RGB 色度键",
        "Rift S" => "Rift S",
        "Rift S Touch" => "Rift S Touch",
        "Send size" => "发送大小",
        "Software (CPU) encoding" => "软件（CPU）编码",
        "Start video recording at client connection" => "客户端连接时开始录像",
        "SteamVR input 2.0" => "SteamVR 输入 2.0",
        "SteamVR Launcher" => "SteamVR 启动器",
        "Sustained High" => "持续高",
        "Sustained Low" => "持续低",
        "TCP" => "TCP",
        "UDP" => "UDP",
        "Valve Index" => "Valve Index",
        "VB Cable" => "VB Cable",
        "VBR" => "VBR（可变码率）",
        "Virtual Audio Cable" => "虚拟音频线",
        "Vive Tracker" => "Vive 追踪器",
        "Vive Wand" => "Vive 手柄",
        "VMC" => "VMC",
        "VoiceMeeter" => "VoiceMeeter",
        "VoiceMeeter Aux" => "VoiceMeeter Aux",
        "VoiceMeeter VAIO3" => "VoiceMeeter VAIO3",
        "VRCFaceTracking" => "VRCFaceTracking",
        "VRChat Body OSC" => "VRChat 身体 OSC",
        "VRChat Eye OSC" => "VRChat 眼部 OSC",

        // ── 常见由字段名派生的显示名 ──────────────────────────────────────
        "Bitrate" => "码率",
        "Buffering" => "缓冲",
        "Framerate" => "帧率",
        "Resolution" => "分辨率",
        "Foveated encoding" => "注视点编码",
        "Game audio" => "游戏音频",
        "Microphone" => "麦克风",
        "Hand tracking interaction" => "手部追踪交互",
        "Eye face tracking" => "眼部与面部追踪",
        "Clientside foveation" => "客户端注视点渲染",
        "Clientside post processing" => "客户端后处理",
        "Color correction" => "色彩校正",
        "Direct launch" => "直接启动",
        "Auto trust clients" => "自动信任客户端",
        "Client discovery" => "客户端发现",
        "Force software decoder" => "强制软件解码",
        "Adapt to framerate" => "自适应帧率",
        "Avoid video glitching" => "避免视频卡顿",
        "Enforce server frame pacing" => "强制服务端帧节奏",
        "Image corruption fix" => "图像损坏修复",
        "Power saving" => "节能",

        _ => text,
    }
}
