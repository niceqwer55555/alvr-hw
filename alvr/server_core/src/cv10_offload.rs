// SPDX-License-Identifier: MIT
// Runs the OEM 6DoF hand module inside alvr_server_core instead of a separate PC process.
// The phone only captures raw kit data (controller IMU, stereo frames, hand configuration)
// and sends it over Wi-Fi; the server feeds that data to HandlerDLL.dll and publishes the
// resulting grip poses directly to the tracking loop.
//
// Enabled with environment variables on alvr_server_core:
//   ALVR_CV10_OFFLOAD=1            (any value except "0")
//   ALVR_CV10_OFFLOAD_PORT=41940   (UDP; TCP uses port + 1)
//   ALVR_CV10_OFFLOAD_DIR=<dir>    (HandlerDLL.dll, default <driver>/vendor/win64)
//   ALVR_CV10_OFFLOAD_CONFIG=<file> (optional cached 7224-byte hand configuration)
//
// The head pose is intentionally left untouched: the phone keeps running the 6DoF kit SLAM.

use alvr_common::{DeviceMotion, glam::Vec3};
use std::time::Duration;

/// The hand poses are computed from the most recent camera frame, but ALVR stamps the whole
/// tracking packet with the client's target time (`now + prediction offset`). Extrapolate the
/// pose across that gap so the controllers share the head pose's timeline.
///
/// Frame/IMU timestamps come from the kit's own clock, not from the phone's monotonic clock, so
/// the phone also streams the measured device-to-`nanoTime` offset. Without it the poses cannot
/// be mapped onto ALVR's tracking timeline and are left untouched.
const MAX_ALIGNMENT: Duration = Duration::from_millis(250);
const MAX_LINEAR_SPEED: f32 = 5.0;
const MAX_ANGULAR_SPEED: f32 = 15.0;
// Exponential smoothing of the finite-difference velocity, to avoid amplifying per-frame noise
// when the pose is extrapolated over up to a quarter of a second.
#[cfg_attr(not(windows), allow(dead_code))]
const VELOCITY_SMOOTHING: f32 = 0.35;

/// Returns how far the pose has to be extrapolated to reach the tracking packet's timestamp.
/// The kit clock is mapped to the phone's monotonic clock with the offset reported by the phone;
/// anything outside the plausible range is a stalled frame channel or a stale offset.
fn alignment_offset(
    timestamp: Duration,
    pose_ns: u64,
    clock_offset: Option<i64>,
) -> Option<Duration> {
    if pose_ns == 0 {
        return None;
    }
    let pose_ns = i128::from(pose_ns) + i128::from(clock_offset?);
    if pose_ns <= 0 {
        return None;
    }
    let offset = timestamp.as_nanos().checked_sub(pose_ns as u128)?;
    if offset == 0 || offset > MAX_ALIGNMENT.as_nanos() {
        return None;
    }
    Some(Duration::from_nanos(offset as u64))
}

#[cfg_attr(not(windows), allow(dead_code))]
fn clamp_velocity(linear: Vec3, angular: Vec3) -> (Vec3, Vec3) {
    let linear_length = linear.length();
    let angular_length = angular.length();
    (
        if linear_length > MAX_LINEAR_SPEED {
            linear * (MAX_LINEAR_SPEED / linear_length)
        } else {
            linear
        },
        if angular_length > MAX_ANGULAR_SPEED {
            angular * (MAX_ANGULAR_SPEED / angular_length)
        } else {
            angular
        },
    )
}

#[cfg_attr(not(windows), allow(dead_code))]
fn align_hand_motion(
    motion: DeviceMotion,
    timestamp: Duration,
    pose_ns: u64,
    clock_offset: Option<i64>,
) -> DeviceMotion {
    match alignment_offset(timestamp, pose_ns, clock_offset) {
        Some(offset) => motion.predict(timestamp - offset, timestamp),
        None => motion,
    }
}

#[cfg(test)]
mod alignment_tests {
    use super::*;
    use alvr_common::Pose;

    #[test]
    fn extrapolates_pose_to_packet_time() {
        let motion = DeviceMotion {
            pose: Pose::IDENTITY,
            linear_velocity: Vec3::new(1.0, 0.0, 0.0),
            angular_velocity: Vec3::new(0.0, std::f32::consts::FRAC_PI_2, 0.0),
        };

        // 60 ms at 1 m/s and 90 deg/s. The kit clock is 0.5 s, mapped to the phone clock by the
        // 9.5 s offset the phone reports.
        let aligned = align_hand_motion(
            motion,
            Duration::from_nanos(10_060_000_000),
            500_000_000,
            Some(9_500_000_000),
        );
        assert!((aligned.pose.position.x - 0.06).abs() < 1e-4);
        let forward = aligned.pose.orientation * Vec3::X;
        assert!((forward.z + 0.0941).abs() < 1e-3);
        assert_eq!(aligned.linear_velocity, motion.linear_velocity);
    }

    #[test]
    fn ignores_stalls_and_clock_mismatch() {
        let timestamp = Duration::from_secs(10);
        let offset = Some(9_500_000_000);

        assert_eq!(
            alignment_offset(timestamp, 460_000_000, offset),
            Some(Duration::from_millis(40))
        );
        // The mapped pose is ahead of the packet.
        assert!(alignment_offset(timestamp, 1_000_000_000, offset).is_none());
        // The mapped pose is older than the alignment window.
        assert!(alignment_offset(timestamp, 0, offset).is_none());
        // The phone has not reported its device-clock offset yet.
        assert!(alignment_offset(timestamp, 460_000_000, None).is_none());
        // The offset maps the kit clock to a non-positive client timestamp.
        assert!(alignment_offset(timestamp, 100, Some(-100)).is_none());
    }

    #[test]
    fn clamps_implausible_velocity() {
        let (linear, angular) =
            clamp_velocity(Vec3::new(100.0, 0.0, 0.0), Vec3::new(0.0, 1000.0, 0.0));
        assert!((linear.length() - MAX_LINEAR_SPEED).abs() < 1e-4);
        assert!((angular.length() - MAX_ANGULAR_SPEED).abs() < 1e-4);

        let (linear, angular) = clamp_velocity(Vec3::ZERO, Vec3::ZERO);
        assert_eq!(linear, Vec3::ZERO);
        assert_eq!(angular, Vec3::ZERO);
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
mod wire {
    //! Wire format v1 shared with Cv10KitRawStreamer.java / cv10-offload-host.

    pub const MAGIC: u32 = 0x4F36_4356; // "VC6O"
    pub const VERSION: u8 = 1;

    pub const UDP_HELLO: u8 = 1;
    pub const UDP_HAND_IMU: u8 = 3;
    pub const UDP_BYE: u8 = 4;
    pub const UDP_CLOCK: u8 = 5;

    pub const TCP_CONFIG: u8 = 1;
    pub const TCP_FRAME: u8 = 2;
    pub const TCP_BYE: u8 = 3;

    pub const UDP_HEADER_BYTES: usize = 16;
    pub const TCP_HEADER_BYTES: usize = 12;
    pub const IMU_PAYLOAD_BYTES: usize = 40;
    pub const IMAGE_BYTES: usize = 640 * 480;
    pub const FRAME_HEADER_BYTES: usize = 76;
    pub const FRAME_PAYLOAD_BYTES: usize = FRAME_HEADER_BYTES + 2 * IMAGE_BYTES;
    pub const HAND_CONFIG_BYTES: usize = 0x1c38;
    pub const MAX_TCP_PAYLOAD: usize = 0x100000;

    pub struct Imu {
        pub right: bool,
        pub ns: u64,
        pub axes: [f32; 6],
    }

    pub struct Frame<'a> {
        pub ns: u64,
        pub number: u32,
        pub exposure_us: u32,
        pub a_frame: bool,
        pub head_pose: &'a [u8],
        pub camera0: &'a [u8],
        pub camera1: &'a [u8],
    }

    fn read_u32(buffer: &[u8], offset: usize) -> Option<u32> {
        Some(u32::from_le_bytes(
            buffer.get(offset..offset + 4)?.try_into().ok()?,
        ))
    }

    fn read_u64(buffer: &[u8], offset: usize) -> Option<u64> {
        Some(u64::from_le_bytes(
            buffer.get(offset..offset + 8)?.try_into().ok()?,
        ))
    }

    fn read_f32(buffer: &[u8], offset: usize) -> Option<f32> {
        Some(f32::from_le_bytes(
            buffer.get(offset..offset + 4)?.try_into().ok()?,
        ))
    }

    /// Validates a UDP datagram and returns its type plus payload.
    pub fn udp_message(buffer: &[u8]) -> Option<(u8, &[u8])> {
        if buffer.len() < UDP_HEADER_BYTES {
            return None;
        }
        if read_u32(buffer, 0)? != MAGIC || buffer[4] != VERSION {
            return None;
        }
        let length = u16::from_le_bytes(buffer.get(6..8)?.try_into().ok()?) as usize;
        let payload = buffer.get(UDP_HEADER_BYTES..UDP_HEADER_BYTES + length)?;
        Some((buffer[5], payload))
    }

    /// Validates a TCP message header and returns its type plus payload length.
    pub fn tcp_header(buffer: &[u8]) -> Option<(u8, usize)> {
        if buffer.len() < TCP_HEADER_BYTES {
            return None;
        }
        if read_u32(buffer, 0)? != MAGIC || buffer[4] != VERSION {
            return None;
        }
        let length = read_u32(buffer, 8)? as usize;
        if length > MAX_TCP_PAYLOAD {
            return None;
        }
        Some((buffer[5], length))
    }

    pub fn imu(payload: &[u8]) -> Option<Imu> {
        if payload.len() != IMU_PAYLOAD_BYTES {
            return None;
        }
        let mut axes = [0.0; 6];
        for (index, axis) in axes.iter_mut().enumerate() {
            *axis = read_f32(payload, 12 + index * 4)?;
        }
        Some(Imu {
            right: payload[0] != 0,
            ns: read_u64(payload, 4)?,
            axes,
        })
    }

    /// Device-clock to `System.nanoTime()` offset, as measured by the phone.
    pub fn clock_offset(payload: &[u8]) -> Option<i64> {
        Some(i64::from_le_bytes(payload.try_into().ok()?))
    }

    pub fn frame(payload: &[u8]) -> Option<Frame<'_>> {
        if payload.len() != FRAME_PAYLOAD_BYTES {
            return None;
        }
        let camera0 = &payload[FRAME_HEADER_BYTES..FRAME_HEADER_BYTES + IMAGE_BYTES];
        let camera1 = &payload[FRAME_HEADER_BYTES + IMAGE_BYTES..];
        Some(Frame {
            ns: read_u64(payload, 0)?,
            number: read_u32(payload, 8)?,
            exposure_us: read_u32(payload, 12)?,
            a_frame: payload[16] != 0,
            head_pose: &payload[20..20 + 0x38],
            camera0,
            camera1,
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn udp(kind: u8, payload: &[u8]) -> Vec<u8> {
            let mut packet = vec![0u8; UDP_HEADER_BYTES];
            packet[0..4].copy_from_slice(&MAGIC.to_le_bytes());
            packet[4] = VERSION;
            packet[5] = kind;
            packet[6..8].copy_from_slice(&(payload.len() as u16).to_le_bytes());
            packet.extend_from_slice(payload);
            packet
        }

        #[test]
        fn parses_imu_datagram() {
            let mut payload = [0u8; IMU_PAYLOAD_BYTES];
            payload[0] = 1;
            payload[4..12].copy_from_slice(&1234u64.to_le_bytes());
            for (index, value) in [1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0].iter().enumerate() {
                payload[12 + index * 4..16 + index * 4].copy_from_slice(&value.to_le_bytes());
            }
            let packet = udp(UDP_HAND_IMU, &payload);
            let (kind, body) = udp_message(&packet).expect("valid datagram");
            assert_eq!(kind, UDP_HAND_IMU);
            let imu = imu(body).expect("valid imu");
            assert!(imu.right);
            assert_eq!(imu.ns, 1234);
            assert_eq!(imu.axes, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        }

        #[test]
        fn parses_clock_offset() {
            let payload = 123_456_789_i64.to_le_bytes();
            assert_eq!(clock_offset(&payload), Some(123_456_789));
            assert!(clock_offset(&[0u8; 7]).is_none());
        }

        #[test]
        fn rejects_bad_udp() {
            assert!(udp_message(&[0u8; 4]).is_none());
            let mut packet = udp(UDP_HELLO, &[]);
            packet[0] ^= 0xFF;
            assert!(udp_message(&packet).is_none());
            let mut packet = udp(UDP_HAND_IMU, &[0u8; IMU_PAYLOAD_BYTES]);
            packet.truncate(UDP_HEADER_BYTES + 4);
            assert!(udp_message(&packet).is_none());
        }

        #[test]
        fn parses_tcp_header_and_frame() {
            let mut message = vec![0u8; TCP_HEADER_BYTES + FRAME_PAYLOAD_BYTES];
            message[0..4].copy_from_slice(&MAGIC.to_le_bytes());
            message[4] = VERSION;
            message[5] = TCP_FRAME;
            message[8..12].copy_from_slice(&(FRAME_PAYLOAD_BYTES as u32).to_le_bytes());
            let (kind, length) = tcp_header(&message).expect("valid header");
            assert_eq!(kind, TCP_FRAME);
            assert_eq!(length, FRAME_PAYLOAD_BYTES);

            let payload = &mut message[TCP_HEADER_BYTES..];
            payload[0..8].copy_from_slice(&777u64.to_le_bytes());
            payload[8..12].copy_from_slice(&9u32.to_le_bytes());
            payload[12..16].copy_from_slice(&2000u32.to_le_bytes());
            payload[16] = 1;
            let frame = frame(payload).expect("valid frame");
            assert_eq!(frame.ns, 777);
            assert_eq!(frame.number, 9);
            assert_eq!(frame.exposure_us, 2000);
            assert!(frame.a_frame);
            assert_eq!(frame.head_pose.len(), 0x38);
            assert_eq!(frame.camera0.len(), IMAGE_BYTES);
            assert_eq!(frame.camera1.len(), IMAGE_BYTES);

            let mut bad = message.clone();
            bad[8..12].copy_from_slice(&(MAX_TCP_PAYLOAD as u32 + 1).to_le_bytes());
            assert!(tcp_header(&bad).is_none());
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::wire::{self, FRAME_PAYLOAD_BYTES, HAND_CONFIG_BYTES, TCP_HEADER_BYTES};
    use super::*;
    use alvr_common::{Pose, glam::Quat, info, inputs as inp, warn};
    use std::{
        ffi::{CStr, CString, c_void},
        fs,
        io::{self, Read},
        net::{TcpListener, TcpStream, UdpSocket},
        path::PathBuf,
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, AtomicU64, Ordering},
        },
        thread,
        time::Instant,
    };

    // The OEM hand module is CPU-bound on hosts without the Huawei NPU: measured ~1.7 fps
    // with the full 640x480 stereo pair. Keep PC poses authoritative between frames and let
    // align_hand_motion() extrapolate from the last pose/velocity instead of falling back to
    // the phone every ~600 ms.
    const STALE_AFTER: Duration = Duration::from_millis(1200);
    const POLL_INTERVAL: Duration = Duration::from_millis(5);

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Cv10Pose {
        right: u8,
        valid: u8,
        reserved: u16,
        pose_ns: u64,
        px: f32,
        py: f32,
        pz: f32,
        qx: f32,
        qy: f32,
        qz: f32,
        qw: f32,
    }

    unsafe extern "C" {
        fn cv10_bridge_create() -> *mut c_void;
        fn cv10_bridge_destroy(handle: *mut c_void);
        fn cv10_bridge_load(
            handle: *mut c_void,
            directory: *const std::ffi::c_char,
            error: *mut std::ffi::c_char,
            error_length: std::ffi::c_int,
        ) -> std::ffi::c_int;
        fn cv10_bridge_open(
            handle: *mut c_void,
            config: *const u8,
            length: std::ffi::c_int,
            error: *mut std::ffi::c_char,
            error_length: std::ffi::c_int,
        ) -> std::ffi::c_int;
        fn cv10_bridge_close(handle: *mut c_void);
        fn cv10_bridge_push_imu(
            handle: *mut c_void,
            right: std::ffi::c_int,
            ns: u64,
            axes: *const f32,
        ) -> std::ffi::c_int;
        fn cv10_bridge_push_frame(
            handle: *mut c_void,
            ns: u64,
            frame_number: u32,
            exposure_us: u32,
            a_frame: std::ffi::c_int,
            head_pose: *const u8,
            camera0: *const u8,
            camera1: *const u8,
        ) -> std::ffi::c_int;
        fn cv10_bridge_poll(
            handle: *mut c_void,
            ns: u64,
            left: *mut Cv10Pose,
            right: *mut Cv10Pose,
        ) -> std::ffi::c_int;
    }

    #[derive(Clone, Copy)]
    struct Sample {
        valid: bool,
        pose_ns: u64,
        position: Vec3,
        orientation: Quat,
    }

    struct Shared {
        hands: [Option<Sample>; 2],
        last_packet: Option<Instant>,
        /// `System.nanoTime() - kit device clock`, as reported by the phone.
        clock_offset: Option<i64>,
    }

    struct Bridge {
        handle: *mut c_void,
    }

    // The handle is only touched while holding the enclosing Mutex.
    unsafe impl Send for Bridge {}

    impl Bridge {
        fn new() -> Self {
            Self {
                handle: unsafe { cv10_bridge_create() },
            }
        }
    }

    impl Drop for Bridge {
        fn drop(&mut self) {
            unsafe {
                cv10_bridge_close(self.handle);
                cv10_bridge_destroy(self.handle);
            }
        }
    }

    struct State {
        bridge: Mutex<Bridge>,
        latest_ns: AtomicU64,
    }

    impl State {
        fn open(&self, config: &[u8]) {
            if config.len() != HAND_CONFIG_BYTES {
                warn!(
                    "CV10 offload: ignoring hand config of {} bytes (expected {HAND_CONFIG_BYTES})",
                    config.len()
                );
                return;
            }
            let bridge = self.bridge.lock().unwrap();
            let mut error = [0i8; 512];
            let status = unsafe {
                cv10_bridge_open(
                    bridge.handle,
                    config.as_ptr(),
                    config.len() as i32,
                    error.as_mut_ptr(),
                    error.len() as i32,
                )
            };
            if status == 0 {
                info!("CV10 offload: OEM hand module ready");
            } else {
                warn!("CV10 offload: hand module open failed: {}", c_error(&error));
            }
        }

        fn push_imu(&self, right: bool, ns: u64, axes: &[f32; 6]) {
            let bridge = self.bridge.lock().unwrap();
            unsafe {
                cv10_bridge_push_imu(bridge.handle, i32::from(right), ns, axes.as_ptr());
            }
        }

        fn push_frame(&self, frame: &wire::Frame<'_>) {
            let bridge = self.bridge.lock().unwrap();
            let mut head_pose = [0u8; 0x38];
            head_pose.copy_from_slice(frame.head_pose);
            unsafe {
                cv10_bridge_push_frame(
                    bridge.handle,
                    frame.ns,
                    frame.number,
                    frame.exposure_us,
                    i32::from(frame.a_frame),
                    head_pose.as_ptr(),
                    frame.camera0.as_ptr(),
                    frame.camera1.as_ptr(),
                );
            }
        }

        fn poll(&self, ns: u64) -> Option<(Cv10Pose, Cv10Pose)> {
            let mut left = Cv10Pose::default();
            let mut right = Cv10Pose::default();
            let got = {
                let bridge = self.bridge.lock().unwrap();
                unsafe { cv10_bridge_poll(bridge.handle, ns, &mut left, &mut right) }
            };
            (got != 0).then_some((left, right))
        }
    }

    pub struct Cv10Offload {
        shared: Arc<Mutex<Shared>>,
        stop: Arc<AtomicBool>,
        workers: Vec<thread::JoinHandle<()>>,
        previous: [Option<(Vec3, Quat, u64)>; 2],
        velocity: [Option<(Vec3, Vec3)>; 2],
        last_pose_ns: [u64; 2],
        clock_warning: bool,
    }

    impl Cv10Offload {
        pub fn from_env() -> Option<Self> {
            let enabled = std::env::var("ALVR_CV10_OFFLOAD").ok()?;
            if enabled == "0" || enabled.is_empty() {
                return None;
            }
            let port = std::env::var("ALVR_CV10_OFFLOAD_PORT")
                .ok()
                .and_then(|value| value.parse::<u16>().ok())
                .unwrap_or(41940);

            let bridge = Bridge::new();
            if bridge.handle.is_null() {
                warn!("CV10 offload: could not allocate the hand module bridge");
                return None;
            }
            let candidates = candidate_directories();
            let mut error = [0i8; 512];
            let mut directory = None;
            for candidate in &candidates {
                let Ok(directory_text) = CString::new(candidate.to_string_lossy().as_bytes())
                else {
                    continue;
                };
                let status = unsafe {
                    cv10_bridge_load(
                        bridge.handle,
                        directory_text.as_ptr(),
                        error.as_mut_ptr(),
                        error.len() as i32,
                    )
                };
                if status == 0 {
                    directory = Some(candidate.clone());
                    break;
                }
            }
            let Some(directory) = directory else {
                warn!(
                    "CV10 offload: cannot load HandlerDLL.dll from any of {:?}: {}",
                    candidates,
                    c_error(&error)
                );
                return None;
            };
            info!(
                "CV10 offload: OEM hand module loaded from {}",
                directory.display()
            );

            let Some(udp) = bind_udp(port) else {
                return None;
            };
            if let Err(error) = udp.set_read_timeout(Some(Duration::from_millis(200))) {
                warn!("CV10 offload: UDP timeout setup failed: {error}");
            }
            let Some(tcp) = bind_tcp(port + 1) else {
                return None;
            };

            let state = Arc::new(State {
                bridge: Mutex::new(bridge),
                latest_ns: AtomicU64::new(0),
            });
            let shared = Arc::new(Mutex::new(Shared {
                hands: [None, None],
                last_packet: None,
                clock_offset: None,
            }));
            let stop = Arc::new(AtomicBool::new(false));

            let config_path = std::env::var_os("ALVR_CV10_OFFLOAD_CONFIG")
                .map(PathBuf::from)
                .unwrap_or_else(|| directory.join("hand-config.bin"));
            match fs::read(&config_path) {
                Ok(config) if config.len() == HAND_CONFIG_BYTES => {
                    state.open(&config);
                    info!(
                        "CV10 offload: hand module configured from {}",
                        config_path.display()
                    );
                }
                Ok(_) => warn!(
                    "CV10 offload: {} is not a {HAND_CONFIG_BYTES}-byte hand config",
                    config_path.display()
                ),
                Err(_) => {}
            }

            let workers = vec![
                {
                    let state = state.clone();
                    let shared = shared.clone();
                    let stop = stop.clone();
                    thread::spawn(move || udp_loop(udp, state, shared, stop))
                },
                {
                    let state = state.clone();
                    let stop = stop.clone();
                    thread::spawn(move || tcp_loop(tcp, state, stop))
                },
                {
                    let state = state.clone();
                    let shared = shared.clone();
                    let stop = stop.clone();
                    thread::spawn(move || poll_loop(state, shared, stop))
                },
            ];

            info!("CV10 offload: listening UDP {port} / TCP {}", port + 1);

            Some(Self {
                shared,
                stop,
                workers,
                previous: [None, None],
                velocity: [None, None],
                last_pose_ns: [0, 0],
                clock_warning: false,
            })
        }

        pub fn apply(&mut self, timestamp: Duration, motions: &mut Vec<(u64, DeviceMotion)>) {
            let (packet_age, samples, clock_offset) = {
                let guard = self.shared.lock().unwrap();
                (
                    guard.last_packet.map(|instant| instant.elapsed()),
                    guard.hands,
                    guard.clock_offset,
                )
            };
            match packet_age {
                None => return,
                Some(age) if age > STALE_AFTER => return,
                _ => {}
            }

            if !self.clock_warning
                && let Some(offset) = clock_offset
                && let Some(pose_ns) = samples
                    .iter()
                    .flatten()
                    .map(|sample| sample.pose_ns)
                    .find(|&pose_ns| pose_ns != 0)
            {
                let mapped = i128::from(pose_ns) + i128::from(offset);
                if mapped > 0
                    && timestamp.as_nanos() as i128
                        > mapped + Duration::from_secs(1).as_nanos() as i128
                {
                    warn!("CV10 offload: hand pose clock offset looks stale, alignment disabled");
                    self.clock_warning = true;
                }
            }

            let ids = [*inp::HAND_LEFT_ID, *inp::HAND_RIGHT_ID];
            for (index, sample) in samples.iter().enumerate() {
                let Some(sample) = sample else { continue };
                if !sample.valid {
                    continue;
                }
                let (linear_velocity, angular_velocity) = self.velocities(index, sample);
                let (linear_velocity, angular_velocity) =
                    clamp_velocity(linear_velocity, angular_velocity);
                let motion = align_hand_motion(
                    DeviceMotion {
                        pose: Pose {
                            orientation: sample.orientation,
                            position: sample.position,
                        },
                        linear_velocity,
                        angular_velocity,
                    },
                    timestamp,
                    sample.pose_ns,
                    clock_offset,
                );
                match motions.iter_mut().find(|(id, _)| *id == ids[index]) {
                    Some((_, existing)) => *existing = motion,
                    None => motions.push((ids[index], motion)),
                }
            }
        }

        fn velocities(&mut self, index: usize, sample: &Sample) -> (Vec3, Vec3) {
            if self.last_pose_ns[index] == sample.pose_ns {
                return self.velocity[index].unwrap_or((Vec3::ZERO, Vec3::ZERO));
            }

            let mut linear = Vec3::ZERO;
            let mut angular = Vec3::ZERO;
            let mut continuous = false;
            if let Some((position, orientation, ns)) = self.previous[index]
                && sample.pose_ns > ns
            {
                let interval = (sample.pose_ns - ns) as f32 * 1e-9;
                if interval > 1e-4 && interval < 0.5 {
                    linear = (sample.position - position) / interval;
                    let delta = sample.orientation * orientation.conjugate();
                    let signed = if delta.w < 0.0 { -delta } else { delta };
                    angular = Vec3::new(signed.x, signed.y, signed.z) * (2.0 / interval);
                    continuous = true;
                }
            }

            // Reacquisitions and tracking glitches must not be blended into the running estimate.
            let teleport = linear.length() > MAX_LINEAR_SPEED * 2.0
                || angular.length() > MAX_ANGULAR_SPEED * 2.0;
            let smoothed = match self.velocity[index] {
                Some((last_linear, last_angular)) if continuous && !teleport => (
                    last_linear.lerp(linear, VELOCITY_SMOOTHING),
                    last_angular.lerp(angular, VELOCITY_SMOOTHING),
                ),
                _ => (linear, angular),
            };

            self.velocity[index] = Some(smoothed);
            self.previous[index] = Some((sample.position, sample.orientation, sample.pose_ns));
            self.last_pose_ns[index] = sample.pose_ns;
            smoothed
        }
    }

    impl Drop for Cv10Offload {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            for worker in self.workers.drain(..) {
                let _ = worker.join();
            }
        }
    }

    fn candidate_directories() -> Vec<PathBuf> {
        if let Some(directory) = std::env::var_os("ALVR_CV10_OFFLOAD_DIR") {
            let directory = PathBuf::from(directory);
            return vec![std::path::absolute(&directory).unwrap_or(directory)];
        }
        let mut directories = Vec::new();
        if let Some(layout) = crate::FILESYSTEM_LAYOUT.get() {
            let root = &layout.openvr_driver_root_dir;
            if !root.as_os_str().is_empty() {
                // Current packaging: <driver>/vendor/win64.
                directories.push(root.join("vendor").join("win64"));
                // Older packaging kept vendor/ next to the streamer folder.
                if let Some(parent) = root.parent() {
                    directories.push(parent.join("vendor").join("win64"));
                }
            }
        }
        if let Ok(executable) = std::env::current_exe() {
            if let Some(parent) = executable.parent() {
                directories.push(parent.join("vendor").join("win64"));
            }
        }
        directories.push(PathBuf::from("vendor").join("win64"));
        // LOAD_WITH_ALTERED_SEARCH_PATH needs an absolute path.
        directories
            .into_iter()
            .filter_map(|directory| std::path::absolute(directory).ok())
            .collect()
    }

    fn c_error(buffer: &[i8; 512]) -> String {
        unsafe { CStr::from_ptr(buffer.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    }

    /// A previous session may still be releasing the sockets; retry briefly before giving up.
    fn bind_udp(port: u16) -> Option<UdpSocket> {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match UdpSocket::bind(("0.0.0.0", port)) {
                Ok(socket) => return Some(socket),
                Err(_) if Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(50));
                }
                Err(error) => {
                    warn!("CV10 offload: cannot bind UDP {port}: {error}");
                    return None;
                }
            }
        }
    }

    fn bind_tcp(port: u16) -> Option<TcpListener> {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match TcpListener::bind(("0.0.0.0", port)) {
                Ok(listener) => return Some(listener),
                Err(_) if Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(50));
                }
                Err(error) => {
                    warn!("CV10 offload: cannot bind TCP {port}: {error}");
                    return None;
                }
            }
        }
    }

    fn udp_loop(
        socket: UdpSocket,
        state: Arc<State>,
        shared: Arc<Mutex<Shared>>,
        stop: Arc<AtomicBool>,
    ) {
        let mut buffer = [0u8; 2048];
        let mut announced = false;
        while !stop.load(Ordering::Relaxed) {
            let Ok((length, _)) = socket.recv_from(&mut buffer) else {
                continue;
            };
            let Some((kind, payload)) = wire::udp_message(&buffer[..length]) else {
                continue;
            };
            match kind {
                wire::UDP_HELLO => {
                    if !announced {
                        announced = true;
                        info!("CV10 offload: phone connected");
                    }
                }
                wire::UDP_HAND_IMU => {
                    let Some(imu) = wire::imu(payload) else {
                        continue;
                    };
                    state.push_imu(imu.right, imu.ns, &imu.axes);
                }
                wire::UDP_CLOCK => {
                    let Some(offset) = wire::clock_offset(payload) else {
                        continue;
                    };
                    let mut guard = shared.lock().unwrap();
                    if guard.clock_offset.is_none() {
                        info!(
                            "CV10 offload: device clock offset {:.3} ms",
                            offset as f64 / 1e6
                        );
                    }
                    guard.clock_offset = Some(offset);
                }
                wire::UDP_BYE => announced = false,
                _ => {}
            }
        }
    }

    fn tcp_loop(listener: TcpListener, state: Arc<State>, stop: Arc<AtomicBool>) {
        if let Err(error) = listener.set_nonblocking(true) {
            warn!("CV10 offload: TCP listener setup failed: {error}");
            return;
        }
        let mut stream: Option<TcpStream> = None;
        let mut raw_frames = false;
        while !stop.load(Ordering::Relaxed) {
            if stream.is_none() {
                match listener.accept() {
                    Ok((socket, peer)) => {
                        socket.set_nonblocking(false).ok();
                        socket
                            .set_read_timeout(Some(Duration::from_millis(200)))
                            .ok();
                        socket.set_nodelay(true).ok();
                        info!("CV10 offload: frame channel connected from {peer}");
                        raw_frames = false;
                        stream = Some(socket);
                    }
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(50));
                        continue;
                    }
                    Err(error) => {
                        warn!("CV10 offload: TCP accept failed: {error}");
                        thread::sleep(Duration::from_millis(200));
                        continue;
                    }
                }
            }
            let Some(socket) = stream.as_mut() else {
                continue;
            };
            let (kind, payload) = if raw_frames {
                let mut payload = vec![0u8; FRAME_PAYLOAD_BYTES];
                if !read_exact(socket, &mut payload, &stop) {
                    stream = None;
                    continue;
                }
                (wire::TCP_FRAME, payload)
            } else {
                let mut header = [0u8; TCP_HEADER_BYTES];
                if !read_exact(socket, &mut header, &stop) {
                    info!("CV10 offload: frame channel closed");
                    stream = None;
                    continue;
                }
                if let Some((kind, length)) = wire::tcp_header(&header) {
                    let mut payload = vec![0u8; length];
                    if !read_exact(socket, &mut payload, &stop) {
                        stream = None;
                        continue;
                    }
                    (kind, payload)
                } else {
                    // Older streamers send the frame payload without the 12-byte message
                    // header. The first 12 bytes already belong to that frame.
                    let mut payload = vec![0u8; FRAME_PAYLOAD_BYTES];
                    payload[..TCP_HEADER_BYTES].copy_from_slice(&header);
                    if !read_exact(socket, &mut payload[TCP_HEADER_BYTES..], &stop) {
                        stream = None;
                        continue;
                    }
                    warn!(
                        "CV10 offload: unframed frame detected, using legacy compatibility mode"
                    );
                    raw_frames = true;
                    (wire::TCP_FRAME, payload)
                }
            };
            if kind == wire::TCP_BYE {
                stream = None;
                continue;
            }
            match kind {
                wire::TCP_CONFIG => state.open(&payload),
                wire::TCP_FRAME => {
                    if payload.len() != FRAME_PAYLOAD_BYTES {
                        warn!(
                            "CV10 offload: ignoring frame of {} bytes (expected {FRAME_PAYLOAD_BYTES})",
                            payload.len()
                        );
                        continue;
                    }
                    let Some(frame) = wire::frame(&payload) else {
                        continue;
                    };
                    state.push_frame(&frame);
                    state.latest_ns.store(frame.ns, Ordering::Relaxed);
                }
                _ => {}
            }
        }
    }

    /// Reads exactly `buffer.len()` bytes. Returns false on disconnect or shutdown.
    fn read_exact(stream: &mut TcpStream, buffer: &mut [u8], stop: &AtomicBool) -> bool {
        let mut filled = 0;
        while filled < buffer.len() {
            if stop.load(Ordering::Relaxed) {
                return false;
            }
            match stream.read(&mut buffer[filled..]) {
                Ok(0) => return false,
                Ok(read) => filled += read,
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    ) =>
                {
                    continue;
                }
                Err(_) => return false,
            }
        }
        true
    }

    fn poll_loop(state: Arc<State>, shared: Arc<Mutex<Shared>>, stop: Arc<AtomicBool>) {
        while !stop.load(Ordering::Relaxed) {
            thread::sleep(POLL_INTERVAL);
            let ns = state.latest_ns.load(Ordering::Relaxed);
            if ns == 0 {
                continue;
            }
            let Some((left, right)) = state.poll(ns) else {
                continue;
            };
            let mut guard = shared.lock().unwrap();
            // Poses are refreshed with every camera frame. Only a new frame counts as fresh
            // data, so a stalled frame channel falls back to the phone's poses instead of
            // freezing (or extrapolating) the last PC result.
            let advanced = guard.hands[0].is_none_or(|previous| previous.pose_ns != left.pose_ns);
            guard.hands[0] = Some(sample(left));
            guard.hands[1] = Some(sample(right));
            if advanced {
                guard.last_packet = Some(Instant::now());
            }
        }
    }

    fn sample(pose: Cv10Pose) -> Sample {
        Sample {
            valid: pose.valid != 0,
            pose_ns: pose.pose_ns,
            position: Vec3::new(pose.px, pose.py, pose.pz),
            orientation: Quat::from_xyzw(pose.qx, pose.qy, pose.qz, pose.qw).normalize(),
        }
    }
}

#[cfg(windows)]
pub use imp::Cv10Offload;

#[cfg(not(windows))]
pub struct Cv10Offload;

#[cfg(not(windows))]
impl Cv10Offload {
    pub fn from_env() -> Option<Self> {
        None
    }

    pub fn apply(&mut self, _timestamp: Duration, _motions: &mut Vec<(u64, DeviceMotion)>) {}
}
