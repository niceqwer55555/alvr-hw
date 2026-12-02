//! H.264 解码器：把网络收到的 Annex B NAL 喂给 FFmpeg，解出 BGRA 帧
//!
//! 采用 FFmpeg 子进程 + 管道（stdin 写 NAL，stdout 读 BGRA），
//! 避免链接 FFmpeg C API 的复杂构建；解码线程独立，帧回调只入队。
//!
//! 关键约定：
//! - 视频帧布局由协商决定。ALVR H.264 编码为「两眼合成一张帧」：
//!   SBS（左右并排，宽=2×单眼宽）或 TB（上下）。由 layout 参数传给渲染器。
//! - 解码分辨率 = view_resolution × 2（SBS）或 × (1,2)（TB）。
//!
//! 解码后端策略（默认「硬解优先，失败自动回退软解」）：
//! - 启动时用 `ffmpeg -hide_banner -hwaccels` 探测本机可用后端。
//! - 按优先级逐个尝试（见 HwAccel::auto_order），每个后端等待首帧，
//!   超时或进程提前退出即切换下一个；最后必定以纯 CPU 软解兜底。
//! - 切换期间收到的 NAL 缓存起来，新后端启动后重放，保证画面连续。

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// 等待首帧的最长时间：超时即认为当前硬解后端不可用，切换下一个。
const FIRST_FRAME_TIMEOUT: Duration = Duration::from_secs(6);
/// 切换后端期间缓存的 NAL 上限（重放用），覆盖多个 GOP。
const NAL_CACHE_CAP: usize = 1024;

/// 硬件解码后端选择。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HwAccel {
    /// 自动：按优先级尝试支持的硬解，失败回退纯 CPU 软解（默认）。
    Auto,
    /// 强制纯 CPU 软解，不尝试任何硬解。
    Software,
    /// NVIDIA NVDEC（ffmpeg `-hwaccel cuda`）。
    Cuda,
    /// Linux AMD/Intel VA-API（`-hwaccel vaapi`）。
    Vaapi,
    /// Intel Quick Sync Video（`-hwaccel qsv`）。
    Qsv,
    /// Windows D3D11VA（`-hwaccel d3d11va`）。
    D3d11va,
    /// Windows DXVA2（`-hwaccel dxva2`）。
    Dxva2,
    /// Linux V4L2 M2M（`-hwaccel v4l2m2m`，如树莓派）。
    V4l2m2m,
    /// macOS VideoToolbox（`-hwaccel videotoolbox`）。
    VideoToolbox,
}

impl HwAccel {
    /// 从配置字符串解析；无法识别时回落到 Auto。
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "software" | "soft" | "cpu" | "sw" | "none" | "off" => HwAccel::Software,
            "cuda" | "nvdec" | "nvidia" => HwAccel::Cuda,
            "vaapi" => HwAccel::Vaapi,
            "qsv" | "quicksync" | "intel" => HwAccel::Qsv,
            "d3d11va" | "d3d11" => HwAccel::D3d11va,
            "dxva2" => HwAccel::Dxva2,
            "v4l2m2m" | "v4l2" => HwAccel::V4l2m2m,
            "videotoolbox" | "video_toolbox" => HwAccel::VideoToolbox,
            _ => HwAccel::Auto,
        }
    }

    /// 对应的 ffmpeg `-hwaccel` 参数值；Auto/Software 返回 None。
    fn ffmpeg_name(self) -> Option<&'static str> {
        match self {
            HwAccel::Auto | HwAccel::Software => None,
            HwAccel::Cuda => Some("cuda"),
            HwAccel::Vaapi => Some("vaapi"),
            HwAccel::Qsv => Some("qsv"),
            HwAccel::D3d11va => Some("d3d11va"),
            HwAccel::Dxva2 => Some("dxva2"),
            HwAccel::V4l2m2m => Some("v4l2m2m"),
            HwAccel::VideoToolbox => Some("videotoolbox"),
        }
    }

    /// Auto 模式下的硬解尝试优先级（软解始终作为最后兜底，不在此列）。
    fn auto_order() -> &'static [HwAccel] {
        &[
            HwAccel::Cuda,
            HwAccel::Qsv,
            HwAccel::D3d11va,
            HwAccel::Dxva2,
            HwAccel::Vaapi,
            HwAccel::VideoToolbox,
            HwAccel::V4l2m2m,
        ]
    }
}

#[derive(Clone)]
pub struct DecodeConfig {
    pub ffmpeg: String,
    pub width: u32,   // 单眼宽
    pub height: u32,  // 单眼高
    pub layout: u32,  // 0=SBS 左右, 1=TB 上下
    pub fps: f32,
    /// 解码后端策略，默认 Auto（硬解优先、失败回退软解）。
    pub hw_accel: HwAccel,
    /// 每个后端等待首帧的最长时间。
    pub first_frame_timeout: Duration,
    /// 是否在 NAL 流前注入默认 SPS/PPS（服务端未下发参数集时的兜底）。默认开启。
    pub inject_default_spspps: bool,
}

impl Default for DecodeConfig {
    fn default() -> Self {
        Self {
            ffmpeg: "ffmpeg.exe".into(),
            width: 1536,
            height: 1536,
            layout: 0,
            fps: 70.0,
            hw_accel: HwAccel::Auto,
            first_frame_timeout: FIRST_FRAME_TIMEOUT,
            inject_default_spspps: true,
        }
    }
}

impl DecodeConfig {
    fn frame_size(&self) -> (u32, u32) {
        match self.layout {
            0 => (self.width * 2, self.height), // SBS
            _ => (self.width, self.height * 2), // TB
        }
    }

    /// 生成 ffmpeg 参数。`hw_accel` 为 Some 时插入 `-hwaccel`，否则纯软解。
    /// `-hwaccel` 必须放在 `-i` 之前。
    fn ffmpeg_args(&self, hw_accel: Option<&str>) -> Vec<String> {
        let (w, h) = self.frame_size();
        // 注意：不要加 `-fflags nobuffer`。部分 ffmpeg 版本在 pipe 输入下
        // 配合该标志会延迟/阻止输出帧（实测输出 0 字节），且对解码延迟帮助有限。
        let mut args: Vec<String> = vec![
            "-hide_banner".into(), "-loglevel".into(), "error".into(),
        ];
        if let Some(accel) = hw_accel {
            args.push("-hwaccel".into());
            args.push(accel.into());
            // VA-API 从 pipe 读 raw H264 需要显式指定渲染节点
            if accel == "vaapi" {
                args.push("-vaapi_device".into());
                args.push("/dev/dri/renderD128".into());
            }
        }
        args.extend([
            "-f".into(), "h264".into(),
            "-framerate".into(), format!("{}", self.fps),
            "-i".into(), "pipe:0".into(),
            "-f".into(), "rawvideo".into(),
            "-pix_fmt".into(), "bgra".into(),
            "-vf".into(), format!("scale={}:{}:flags=fast_bilinear", w, h),
            "-vsync".into(), "0".into(),
            "pipe:1".into(),
        ]);
        args
    }
}

/// 探测本机 ffmpeg 支持的硬解后端名（小写）。失败时返回空列表。
fn probe_hwaccels(ffmpeg: &str) -> Vec<String> {
    let out = Command::new(ffmpeg)
        .args(["-hide_banner", "-hwaccels"])
        .output()
        .ok();
    match out {
        Some(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
            .lines()
            .skip(1) // 跳过表头 "Hardware acceleration methods:"
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

/// 根据策略和探测结果生成候选后端列表。
/// 每个元素为 Some(ffmpeg -hwaccel 名) 表示硬解，None 表示纯软解。
/// 列表最后**必定**是 None（软解兜底），除非用户强制 Software（此时只有 None）。
fn build_candidates(mode: HwAccel, supported: &[String]) -> Vec<Option<&'static str>> {
    match mode {
        HwAccel::Software => vec![None],
        HwAccel::Auto => {
            let mut v = Vec::new();
            for &h in HwAccel::auto_order() {
                if let Some(name) = h.ffmpeg_name() {
                    if supported.iter().any(|s| s == name) {
                        v.push(Some(name));
                    }
                }
            }
            v.push(None);
            v
        }
        other => {
            // 用户显式指定：优先尝试该后端（即使探测未列出，也试一次），失败回退软解。
            let mut v = Vec::new();
            if let Some(name) = other.ffmpeg_name() {
                v.push(Some(name));
            }
            v.push(None);
            v
        }
    }
}

// 服务端未下发 SPS/PPS（DecoderConfig 通道不通）时注入的默认参数集。
// 取自 libx264 对 3072x1536 的输出，profile/level 与服务端 SW 编码兼容。
const DEFAULT_SPSPPS: &[u8] = &[
    0x00,0x00,0x00,0x01,0x67,0x42,0xc0,0x32,0xda,0x00,0xc0,0x03,0x06,0xc0,0x44,0x00,
    0x00,0x03,0x00,0x04,0x00,0x00,0x03,0x00,0xc8,0x3c,0x60,0xca,0x80,
    0x00,0x00,0x00,0x01,0x68,0xce,0x0f,0xc8,
];

/// 一次后端尝试的运行时句柄。
struct Attempt {
    nal_tx: Sender<Vec<u8>>,
    first_frame_rx: Receiver<()>,
    done_rx: Receiver<()>,
    stop: Arc<AtomicBool>,
    child: Child,
    writer: Option<JoinHandle<()>>,
    reader: Option<JoinHandle<()>>,
}

impl Attempt {
    fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(w) = self.writer.take() {
            let _ = w.join();
        }
        if let Some(r) = self.reader.take() {
            let _ = r.join();
        }
    }
}

/// 启动一次后端尝试：spawn ffmpeg + 写线程(NAL→stdin) + 读线程(stdout→BGRA)。
fn spawn_attempt<F>(
    cfg: &DecodeConfig,
    accel: Option<&str>,
    cb: &Arc<Mutex<F>>,
) -> Result<Attempt, String>
where
    F: FnMut(&[u8], u32, u32) + Send + 'static,
{
    // stderr 重定向到文件而非管道：ffmpeg 报错写满 64KB 管道会阻塞，导致读不到帧。
    // append 模式保留各后端尝试的日志，便于排查回退原因。
    let mut cmd = Command::new(&cfg.ffmpeg);
    cmd.args(cfg.ffmpeg_args(accel))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::from(
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open("ffmpeg_stderr.log")
                .unwrap_or_else(|_| std::fs::File::create("ffmpeg_stderr.log").unwrap()),
        ));
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("启动 FFmpeg 失败（请把 ffmpeg 放到同目录或 PATH）: {e}"))?;

    let stdin = child.stdin.take().ok_or("FFmpeg stdin 不可用")?;
    let stdout = child.stdout.take().ok_or("FFmpeg stdout 不可用")?;
    let (w, h) = cfg.frame_size();
    let frame_bytes = (w as usize) * (h as usize) * 4;

    let stop = Arc::new(AtomicBool::new(false));
    let (nal_tx, nal_rx): (Sender<Vec<u8>>, Receiver<Vec<u8>>) = mpsc::channel();
    let (first_tx, first_frame_rx) = mpsc::channel::<()>();
    let (done_tx, done_rx) = mpsc::channel::<()>();

    // 写线程：按需注入默认 SPS/PPS，再把 NAL 写入 stdin。
    let stop_w = Arc::clone(&stop);
    let inject = cfg.inject_default_spspps;
    let writer = thread::spawn(move || {
        let mut stdin: ChildStdin = stdin;
        if inject && stdin.write_all(DEFAULT_SPSPPS).is_err() {
            return;
        }
        if inject {
            let _ = stdin.flush();
        }
        let mut written = 0u64;
        while !stop_w.load(Ordering::Relaxed) {
            match nal_rx.recv_timeout(Duration::from_millis(50)) {
                Ok(nal) => {
                    if stdin.write_all(&nal).is_err() {
                        eprintln!("[decoder] 写线程 stdin 写入失败，累计写 {written} 个 NAL");
                        break;
                    }
                    let _ = stdin.flush();
                    written += 1;
                }
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => {
                    eprintln!("[decoder] 写线程 NAL 通道断开，累计写 {written} 个 NAL");
                    break;
                }
            }
        }
        eprintln!("[decoder] 写线程退出，累计写 {written} 个 NAL");
    });

    // 读线程：阻塞读满一帧 → 回调；首帧通知 coordinator。
    let stop_r = Arc::clone(&stop);
    let cb_r = Arc::clone(cb);
    let reader = thread::spawn(move || {
        let mut stdout: ChildStdout = stdout;
        let mut frame = vec![0u8; frame_bytes];
        let mut first = false;
        let mut frames = 0u64;
        while !stop_r.load(Ordering::Relaxed) {
            match read_exact_blocking(&mut stdout, &mut frame) {
                Ok(()) => {
                    frames += 1;
                    if !first {
                        first = true;
                        let _ = first_tx.send(());
                        eprintln!("[decoder] 首帧到达 ({}x{}x4={}B)", w, h, frame_bytes);
                    }
                    let mut guard = cb_r.lock().unwrap();
                    guard(&frame, w, h);
                }
                Err(ReadErr::Eof) => {
                    eprintln!("[decoder] 读线程 EOF，累计解出 {frames} 帧");
                    break;
                }
            }
        }
        let _ = done_tx.send(());
    });

    Ok(Attempt {
        nal_tx,
        first_frame_rx,
        done_rx,
        stop,
        child,
        writer: Some(writer),
        reader: Some(reader),
    })
}

/// 协调线程：按候选列表逐个尝试后端，首帧成功即稳定工作；失败则切换，
/// 直到用尽所有后端（软解兜底）。
fn coordinator<F>(
    cfg: DecodeConfig,
    candidates: Vec<Option<&'static str>>,
    supported: Vec<String>,
    nal_rx: Receiver<Vec<u8>>,
    stop: Arc<AtomicBool>,
    cb: Arc<Mutex<F>>,
) where
    F: FnMut(&[u8], u32, u32) + Send + 'static,
{
    eprintln!(
        "[decoder] ffmpeg 可用硬解后端: {:?}",
        supported
    );
    eprintln!(
        "[decoder] 解码后端尝试顺序: {:?}",
        candidates
            .iter()
            .map(|c| c.unwrap_or("software"))
            .collect::<Vec<_>>()
    );

    let mut cache: VecDeque<Vec<u8>> = VecDeque::with_capacity(NAL_CACHE_CAP);

    for (i, accel) in candidates.iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let label = accel.unwrap_or("software(CPU)");
        eprintln!(
            "[decoder] 尝试后端 {}/{}: {}",
            i + 1,
            candidates.len(),
            label
        );

        let mut attempt = match spawn_attempt(&cfg, *accel, &cb) {
            Ok(a) => a,
            Err(e) => {
                eprintln!("[decoder] 后端 {label} 启动失败: {e}");
                continue;
            }
        };

        // 重放缓存的 NAL，让新后端尽快拿到 SPS/PPS/关键帧。
        for nal in &cache {
            let _ = attempt.nal_tx.send(nal.clone());
        }

        let deadline = Instant::now() + cfg.first_frame_timeout;
        let mut ready = false;

        loop {
            if stop.load(Ordering::Relaxed) {
                attempt.stop();
                return;
            }

            // 收外部 NAL：缓存 + 转发给当前后端。
            match nal_rx.recv_timeout(Duration::from_millis(20)) {
                Ok(nal) => {
                    cache.push_back(nal.clone());
                    if cache.len() > NAL_CACHE_CAP {
                        cache.pop_front();
                    }
                    let _ = attempt.nal_tx.send(nal);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    attempt.stop();
                    return;
                }
            }

            // 首帧到达 → 标记为工作后端。
            if !ready && attempt.first_frame_rx.try_recv().is_ok() {
                ready = true;
                eprintln!("[decoder] 后端 {label} 出帧成功，投入使用");
            }

            // 读线程结束（ffmpeg 退出）→ 当前后端不可用。
            if attempt.done_rx.try_recv().is_ok() {
                if !ready {
                    eprintln!("[decoder] 后端 {label} 未出帧即退出，准备回退");
                } else {
                    eprintln!("[decoder] 后端 {label} 运行中退出，准备切换");
                }
                break;
            }

            // 首帧超时只在还没出帧时生效。
            if !ready && Instant::now() >= deadline {
                eprintln!("[decoder] 后端 {label} 首帧超时({:?})，准备回退", cfg.first_frame_timeout);
                break;
            }
        }

        attempt.stop();

        // 注意：只要协调线程走到这里（无论是 ready 后 ffmpeg 退出，还是失败），
        // 都继续尝试候选列表里的下一个后端；软解是最后的兜底。
    }

    eprintln!("[decoder] 所有解码后端均已失败，解码器停止（检查 ffmpeg 与视频流）");
}

/// 解码器句柄：push_nal 入队；内部协调线程自动管理后端切换。
pub struct Decoder {
    nal_tx: Sender<Vec<u8>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Decoder {
    pub fn start<F>(cfg: DecodeConfig, on_bgra: F) -> Result<Self, String>
    where
        F: FnMut(&[u8], u32, u32) + Send + 'static,
    {
        let supported = probe_hwaccels(&cfg.ffmpeg);
        let candidates = build_candidates(cfg.hw_accel, &supported);
        let (nal_tx, nal_rx) = mpsc::channel::<Vec<u8>>();
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = Arc::clone(&stop);
        let cb = Arc::new(Mutex::new(on_bgra));
        let handle = thread::spawn(move || {
            coordinator(cfg, candidates, supported, nal_rx, stop2, cb);
        });
        Ok(Self {
            nal_tx,
            stop,
            thread: Some(handle),
        })
    }

    /// 提交一个 Annex B NAL；返回 false 表示队列已关闭。
    pub fn push_nal(&self, nal: &[u8]) -> bool {
        self.nal_tx.send(nal.to_vec()).is_ok()
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

enum ReadErr {
    Eof,
}

/// 阻塞读满一帧；ffmpeg 输出流在进程存活时不会半途返回 0，故无需超时。
fn read_exact_blocking(r: &mut impl Read, buf: &mut [u8]) -> Result<(), ReadErr> {
    let mut off = 0;
    while off < buf.len() {
        match r.read(&mut buf[off..]) {
            Ok(0) => return Err(ReadErr::Eof),
            Ok(n) => off += n,
            Err(_) => return Err(ReadErr::Eof),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_size_sbs_and_tb() {
        let mut c = DecodeConfig::default();
        c.width = 1536;
        c.height = 1536;
        assert_eq!(c.frame_size(), (3072, 1536)); // SBS
        c.layout = 1;
        assert_eq!(c.frame_size(), (1536, 3072)); // TB
    }

    #[test]
    fn ffmpeg_args_contain_rawvideo_bgra() {
        let c = DecodeConfig::default();
        let a = c.ffmpeg_args(None);
        assert!(a.iter().any(|x| x == "rawvideo"));
        assert!(a.iter().any(|x| x == "bgra"));
        assert!(a.iter().any(|x| x == "h264"));
        assert!(a.iter().any(|x| x.contains("scale=3072:1536")));
        // 软解参数不含 -hwaccel
        assert!(!a.iter().any(|x| x == "-hwaccel"));
    }

    #[test]
    fn ffmpeg_args_with_hwaccel() {
        let c = DecodeConfig::default();
        let a = c.ffmpeg_args(Some("cuda"));
        let pos_hw = a.iter().position(|x| x == "-hwaccel").unwrap();
        let pos_i = a.iter().position(|x| x == "-i").unwrap();
        assert_eq!(a[pos_hw + 1], "cuda");
        assert!(pos_hw < pos_i, "-hwaccel 必须位于 -i 之前");

        // vaapi 额外带渲染节点
        let av = c.ffmpeg_args(Some("vaapi"));
        assert!(av.iter().any(|x| x == "/dev/dri/renderD128"));
    }

    #[test]
    fn hw_accel_parse() {
        assert_eq!(HwAccel::parse("auto"), HwAccel::Auto);
        assert_eq!(HwAccel::parse("CUDA"), HwAccel::Cuda);
        assert_eq!(HwAccel::parse("nvdec"), HwAccel::Cuda);
        assert_eq!(HwAccel::parse("software"), HwAccel::Software);
        assert_eq!(HwAccel::parse("d3d11"), HwAccel::D3d11va);
        assert_eq!(HwAccel::parse("garbage"), HwAccel::Auto);
    }

    #[test]
    fn build_candidates_auto_ends_with_software_and_uses_supported() {
        let supported = vec!["cuda".to_string(), "vaapi".to_string()];
        let v = build_candidates(HwAccel::Auto, &supported);
        assert_eq!(v, vec![Some("cuda"), Some("vaapi"), None]);
        // 兜底必须是软解
        assert_eq!(v.last().copied(), Some(None));
    }

    #[test]
    fn build_candidates_specific_falls_back_to_software() {
        let v = build_candidates(HwAccel::Qsv, &[]);
        assert_eq!(v, vec![Some("qsv"), None]);
    }

    #[test]
    fn build_candidates_software_only() {
        let v = build_candidates(HwAccel::Software, &["cuda".to_string()]);
        assert_eq!(v, vec![None]);
    }

    #[test]
    fn probe_hwaccels_parses_ffmpeg_output() {
        // 依赖沙盒里真实 ffmpeg；若不可用则跳过断言（返回空列表也可接受）。
        let v = probe_hwaccels("ffmpeg");
        if !v.is_empty() {
            assert!(v.iter().any(|s| s == "cuda") || v.iter().any(|s| s == "vaapi"));
        }
    }

    /// 端到端：强制指定一个本机不可用的硬解后端（cuda），验证自动回退
    /// 到 CPU 软解后仍能解出帧。依赖系统 ffmpeg + libopenh264，故默认 ignore。
    #[test]
    #[ignore = "需要系统 ffmpeg 与 libopenh264 编码器"]
    fn e2e_hardware_fails_falls_back_to_software() {
        // 用足够多的帧：ffmpeg 从 pipe 读 raw H.264 时，stdin 保持打开的情况下
        // 需要输入缓冲填满才会 flush 输出；真实 ALVR 是高码率持续流，不会有此问题。
        let out = Command::new("ffmpeg")
            .args([
                "-hide_banner", "-loglevel", "error", "-f", "lavfi",
                "-i", "testsrc=size=64x64:rate=30", "-frames:v", "300",
                "-c:v", "libopenh264", "-bf", "0", "-f", "h264", "pipe:1",
            ])
            .output();
        let Ok(out) = out else {
            eprintln!("跳过：系统无 ffmpeg");
            return;
        };
        if !out.status.success() || out.stdout.len() < 100 {
            eprintln!("跳过：ffmpeg 无法生成测试流（{})", String::from_utf8_lossy(&out.stderr));
            return;
        }

        // 按 Annex B 起始码切分 NAL
        let data = &out.stdout;
        let mut starts: Vec<usize> = Vec::new();
        let mut i = 0;
        while i + 3 <= data.len() {
            if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
                starts.push(if i > 0 && data[i - 1] == 0 { i - 1 } else { i });
                i += 3;
            } else {
                i += 1;
            }
        }
        let nals: Vec<Vec<u8>> = starts
            .iter()
            .enumerate()
            .map(|(k, &s)| {
                let e = starts.get(k + 1).copied().unwrap_or(data.len());
                data[s..e].to_vec()
            })
            .collect();
        assert!(nals.len() >= 3, "测试流应含 SPS/PPS/IDR 多个 NAL");

        let (tx, rx) = mpsc::channel::<()>();
        let cfg = DecodeConfig {
            ffmpeg: "ffmpeg".into(),
            width: 32,
            height: 32,
            layout: 0,
            fps: 30.0,
            hw_accel: HwAccel::Cuda, // 本机无 NVIDIA，硬解必失败 → 应回退软解
            first_frame_timeout: Duration::from_secs(3),
            inject_default_spspps: false, // 测试流自带 SPS/PPS，避免与硬编码参数集冲突
        };
        let mut dec = Decoder::start(cfg, move |_bgra, _w, _h| {
            let _ = tx.send(());
        })
        .expect("解码器应启动成功");

        std::thread::sleep(Duration::from_millis(300)); // 等写线程注入 SPS/PPS
        for n in &nals {
            dec.push_nal(n);
        }
        let got = rx.recv_timeout(Duration::from_secs(25));
        dec.stop();
        assert!(got.is_ok(), "硬解失败后应自动回退软解并解出至少一帧");
    }
}
