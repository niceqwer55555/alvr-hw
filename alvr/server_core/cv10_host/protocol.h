// SPDX-License-Identifier: MIT
// Wire format v1 shared by the CV10 Android streamer and the PC offload host.
// Keep the numeric constants in sync with Cv10KitRawStreamer.java.
#pragma once

#include <cstdint>
#include <cstring>

namespace cv10off {

constexpr uint32_t kMagic = 0x4F364356u; // bytes "VC6O"
constexpr uint8_t kVersion = 1;

// UDP (phone -> PC): handshake and controller IMU.
constexpr uint8_t kUdpHello = 1;
constexpr uint8_t kUdpHelloAck = 2;
constexpr uint8_t kUdpHandImu = 3;
constexpr uint8_t kUdpBye = 4;

// TCP (phone -> PC): configuration and stereo frames.
constexpr uint8_t kTcpConfig = 1;
constexpr uint8_t kTcpFrame = 2;
constexpr uint8_t kTcpBye = 3;

// PC -> ALVR server_core, localhost only.
constexpr uint32_t kPublishMagic = 0x4C56434Fu; // bytes "OCVL"
constexpr uint16_t kDefaultUdpPort = 41940;      // TCP uses port + 1
constexpr uint16_t kDefaultPublishPort = 41942;

constexpr size_t kImageWidth = 640;
constexpr size_t kImageHeight = 480;
constexpr size_t kImageBytes = kImageWidth * kImageHeight;
constexpr size_t kHeadPoseBytes = 0x38;
constexpr size_t kHandConfigBytes = 0x1c38;

#pragma pack(push, 1)
struct UdpHeader {
    uint32_t magic;
    uint8_t version;
    uint8_t type;
    uint16_t length;
    uint32_t session;
    uint32_t sequence;
};
static_assert(sizeof(UdpHeader) == 16);

struct WireHandImu {
    uint8_t right;
    uint8_t reserved[3];
    uint64_t device_ns;
    float ax, ay, az;
    float gx, gy, gz;
    uint32_t reserved2;
};
static_assert(sizeof(WireHandImu) == 40);

struct WireFrameHeader {
    uint64_t device_ns;
    uint32_t frame_number;
    uint32_t exposure_us;
    uint8_t a_frame;
    uint8_t reserved[3];
    uint8_t head_pose[kHeadPoseBytes];
};
static_assert(sizeof(WireFrameHeader) == 76);
constexpr size_t kFramePayloadBytes = sizeof(WireFrameHeader) + 2 * kImageBytes;

struct TcpHeader {
    uint32_t magic;
    uint8_t version;
    uint8_t type;
    uint16_t reserved;
    uint32_t length;
};
static_assert(sizeof(TcpHeader) == 12);

// Published to ALVR. The pose is already the SteamVR/OpenXR grip pose (see pose_math.h).
struct WirePublishedHand {
    uint8_t right;
    uint8_t valid;
    uint16_t reserved;
    uint64_t pose_ns;
    float px, py, pz;
    float qx, qy, qz, qw;
};
static_assert(sizeof(WirePublishedHand) == 40);

struct WirePublishedPoses {
    uint32_t magic;
    uint8_t version;
    uint8_t count;
    uint8_t reserved[2];
    WirePublishedHand hands[2];
};
static_assert(sizeof(WirePublishedPoses) == 88);
#pragma pack(pop)

inline bool header_ok(const UdpHeader &header, size_t datagram_size)
{
    return header.magic == kMagic && header.version == kVersion &&
           header.length <= datagram_size && sizeof(UdpHeader) + header.length <= datagram_size;
}

inline bool tcp_header_ok(const TcpHeader &header)
{
    return header.magic == kMagic && header.version == kVersion && header.length <= 0x100000;
}

} // namespace cv10off
