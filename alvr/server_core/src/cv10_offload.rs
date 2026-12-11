// SPDX-License-Identifier: MIT
// Receives grip poses computed on the PC by cv10-offload-host (local UDP) and replaces the
// controller poses the phone sent, so the phone only captures sensors and decodes video.
//
// Enabled with environment variables on alvr_server_core:
//   ALVR_CV10_OFFLOAD=1            (any value except "0")
//   ALVR_CV10_OFFLOAD_PORT=41942   (default)
//
// The head pose is intentionally left untouched: the phone keeps running the 6DoF kit SLAM.

use alvr_common::{
    DeviceMotion, Pose,
    glam::{Quat, Vec3},
    info, inputs as inp, warn,
};
use std::{
    net::UdpSocket,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const MAGIC: u32 = 0x4C56434F; // "OCVL"
const VERSION: u8 = 1;
const PACKET_SIZE: usize = 88;
const SAMPLE_BYTES: usize = 40;
const STALE_AFTER: Duration = Duration::from_millis(300);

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
}

pub struct Cv10Offload {
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
    previous: [Option<(Vec3, Quat, u64)>; 2],
    last_pose_ns: [u64; 2],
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
            .unwrap_or(41942);
        let socket = match UdpSocket::bind(("127.0.0.1", port)) {
            Ok(socket) => socket,
            Err(error) => {
                warn!("CV10 offload: cannot bind 127.0.0.1:{port}: {error}");
                return None;
            }
        };
        socket
            .set_read_timeout(Some(Duration::from_millis(200)))
            .ok();

        let shared = Arc::new(Mutex::new(Shared {
            hands: [None, None],
            last_packet: None,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let worker = {
            let shared = shared.clone();
            let stop = stop.clone();
            thread::spawn(move || {
                let mut buffer = [0u8; PACKET_SIZE];
                let mut announced = false;
                while !stop.load(Ordering::Relaxed) {
                    let len = match socket.recv(&mut buffer) {
                        Ok(len) => len,
                        Err(_) => continue,
                    };
                    let Some(samples) = parse(&buffer[..len]) else {
                        continue;
                    };
                    if !announced {
                        announced = true;
                        info!("CV10 offload: receiving PC-computed controller poses");
                    }
                    let mut guard = shared.lock().unwrap();
                    for (index, sample) in samples.iter().enumerate() {
                        if let Some(sample) = sample {
                            guard.hands[index] = Some(*sample);
                        }
                    }
                    guard.last_packet = Some(Instant::now());
                }
            })
        };

        Some(Self {
            shared,
            stop,
            worker: Some(worker),
            previous: [None, None],
            last_pose_ns: [0, 0],
        })
    }

    pub fn apply(&mut self, timestamp: Duration, motions: &mut Vec<(u64, DeviceMotion)>) {
        let (packet_age, samples) = {
            let guard = self.shared.lock().unwrap();
            let age = guard.last_packet.map(|instant| instant.elapsed());
            (age, guard.hands)
        };
        match packet_age {
            None => return,
            Some(age) if age > STALE_AFTER => return,
            _ => {}
        }

        let ids = [*inp::HAND_LEFT_ID, *inp::HAND_RIGHT_ID];
        for (index, sample) in samples.iter().enumerate() {
            let Some(sample) = sample else { continue };
            if !sample.valid {
                continue;
            }
            let (linear_velocity, angular_velocity) = self.velocities(index, sample);
            let motion = DeviceMotion {
                pose: Pose {
                    orientation: sample.orientation,
                    position: sample.position,
                },
                linear_velocity,
                angular_velocity,
            };
            match motions.iter_mut().find(|(id, _)| *id == ids[index]) {
                Some((_, existing)) => *existing = motion,
                None => motions.push((ids[index], motion)),
            }
        }

        // Keep the timeline used by the tracking manager stable; the client timestamp wins.
        let _ = timestamp;
    }

    fn velocities(&mut self, index: usize, sample: &Sample) -> (Vec3, Vec3) {
        let mut linear = Vec3::ZERO;
        let mut angular = Vec3::ZERO;
        if self.last_pose_ns[index] != 0 && sample.pose_ns > self.last_pose_ns[index] {
            if let Some((position, orientation, ns)) = self.previous[index] {
                let dt = (sample.pose_ns - ns) as f32 * 1e-9;
                if dt > 1e-4 && dt < 0.5 {
                    linear = (sample.position - position) / dt;
                    let delta = sample.orientation * orientation.conjugate();
                    let signed = if delta.w < 0.0 { -delta } else { delta };
                    angular = Vec3::new(signed.x, signed.y, signed.z) * (2.0 / dt);
                }
            }
        }
        if self.last_pose_ns[index] != sample.pose_ns {
            self.last_pose_ns[index] = sample.pose_ns;
            self.previous[index] = Some((sample.position, sample.orientation, sample.pose_ns));
        }
        (linear, angular)
    }
}

impl Drop for Cv10Offload {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn parse(buffer: &[u8]) -> Option<[Option<Sample>; 2]> {
    if buffer.len() < 8 {
        return None;
    }
    if u32::from_le_bytes(buffer[0..4].try_into().ok()?) != MAGIC || buffer[4] != VERSION {
        return None;
    }
    let count = usize::from(buffer[5]).min(2);
    if buffer.len() < 8 + count * SAMPLE_BYTES {
        return None;
    }
    let mut samples = [None; 2];
    for index in 0..count {
        let entry = &buffer[8 + index * SAMPLE_BYTES..8 + (index + 1) * SAMPLE_BYTES];
        let right = entry[0] != 0;
        let valid = entry[1] != 0;
        let slot = if right { 1 } else { 0 };
        let read = |offset: usize| {
            f32::from_le_bytes(entry[offset..offset + 4].try_into().unwrap())
        };
        let pose_ns = u64::from_le_bytes(entry[4..12].try_into().ok()?);
        let position = Vec3::new(read(12), read(16), read(20));
        let orientation = Quat::from_xyzw(read(24), read(28), read(32), read(36)).normalize();
        samples[slot] = Some(Sample {
            valid,
            pose_ns,
            position,
            orientation,
        });
    }
    Some(samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hand(right: bool, valid: bool, ns: u64, position: [f32; 3], quaternion: [f32; 4]) -> [u8; 40] {
        let mut entry = [0u8; 40];
        entry[0] = u8::from(right);
        entry[1] = u8::from(valid);
        entry[4..12].copy_from_slice(&ns.to_le_bytes());
        for (index, value) in position.iter().enumerate() {
            entry[12 + index * 4..16 + index * 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in quaternion.iter().enumerate() {
            entry[24 + index * 4..28 + index * 4].copy_from_slice(&value.to_le_bytes());
        }
        entry
    }

    fn packet(hands: &[[u8; 40]]) -> Vec<u8> {
        let mut packet = vec![0u8; 8 + hands.len() * 40];
        packet[0..4].copy_from_slice(&MAGIC.to_le_bytes());
        packet[4] = VERSION;
        packet[5] = hands.len() as u8;
        for (index, hand) in hands.iter().enumerate() {
            packet[8 + index * 40..8 + (index + 1) * 40].copy_from_slice(hand);
        }
        packet
    }

    #[test]
    fn parses_both_hands() {
        let packet = packet(&[
            hand(false, true, 1000, [0.1, 0.2, 0.3], [0.0, 0.0, 0.0, 1.0]),
            hand(true, false, 2000, [-0.1, -0.2, -0.3], [0.0, 0.0, 0.0, 1.0]),
        ]);
        let samples = parse(&packet).expect("valid packet");
        let left = samples[0].expect("left");
        let right = samples[1].expect("right");
        assert!(left.valid);
        assert_eq!(left.pose_ns, 1000);
        assert_eq!(left.position, Vec3::new(0.1, 0.2, 0.3));
        assert_eq!((left.orientation.x, left.orientation.w), (0.0, 1.0));
        assert!(!right.valid);
        assert_eq!(right.pose_ns, 2000);
    }

    #[test]
    fn rejects_bad_or_short_packets() {
        assert!(parse(&[0u8; 4]).is_none());
        let mut bad = packet(&[hand(false, true, 1, [0.0; 3], [0.0, 0.0, 0.0, 1.0])]);
        bad[0] ^= 0xFF;
        assert!(parse(&bad).is_none());
        let good = packet(&[hand(false, true, 1, [0.0; 3], [0.0, 0.0, 0.0, 1.0])]);
        assert!(parse(&good[..30]).is_none());
    }

    #[test]
    fn normalizes_quaternion() {
        let packet = packet(&[hand(false, true, 1, [0.0; 3], [0.0, 0.0, 0.0, 2.0])]);
        let orientation = parse(&packet).unwrap()[0].unwrap().orientation;
        assert!((orientation.w - 1.0).abs() < 1e-5);
    }
}

