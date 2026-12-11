// SPDX-License-Identifier: MIT
// Small pose helpers shared by the Windows host and the portable self-test.
#pragma once

#include <cmath>
#include <cstdint>

namespace cv10off {

struct Vec3 {
    float x = 0, y = 0, z = 0;
};

struct Quat {
    float x = 0, y = 0, z = 0, w = 1;
};

inline Quat quat_mul(const Quat &a, const Quat &b)
{
    return Quat{
        a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
        a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
        a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
        a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
    };
}

inline Quat quat_normalize(const Quat &q)
{
    const float norm = std::sqrt(q.x * q.x + q.y * q.y + q.z * q.z + q.w * q.w);
    if (!(norm > 1e-6f)) return Quat{};
    return Quat{q.x / norm, q.y / norm, q.z / norm, q.w / norm};
}

inline Quat quat_axis_angle(float x, float y, float z, float angle)
{
    const float half = angle * 0.5f;
    const float s = std::sin(half);
    return Quat{x * s, y * s, z * s, std::cos(half)};
}

inline Vec3 quat_rotate(const Quat &q, const Vec3 &v)
{
    // v' = q * v * q^-1, expanded to avoid a temporary quaternion.
    const float tx = 2.0f * (q.y * v.z - q.z * v.y);
    const float ty = 2.0f * (q.z * v.x - q.x * v.z);
    const float tz = 2.0f * (q.x * v.y - q.y * v.x);
    return Vec3{
        v.x + q.w * tx + (q.y * tz - q.z * ty),
        v.y + q.w * ty + (q.z * tx - q.x * tz),
        v.z + q.w * tz + (q.x * ty - q.y * tx),
    };
}

struct HandPoseOutput {
    uint8_t right = 0;
    uint8_t valid = 0;
    uint16_t reserved = 0;
    uint64_t pose_ns = 0;
    Vec3 position;
    Quat orientation;
};

// OEM component offsets from cv10_controller.c kit_apply_component(): the vendor module
// reports the LED-ring origin, while SteamVR/OpenXR expect the grip inside the handle.
constexpr float kGripOffsetX = 0.007f;
constexpr float kGripOffsetY = -0.00182941f;
constexpr float kGripOffsetZ = 0.1019482f;
constexpr float kGripPitch = 0.3595380f; // 20.6 degrees about +X

inline HandPoseOutput make_grip_pose(bool right, uint64_t ns, const Vec3 &ring, const Quat &ring_q,
                                     uint32_t state)
{
    HandPoseOutput out;
    out.right = right ? 1 : 0;
    out.valid = state != 255 ? 1 : 0;
    out.pose_ns = ns;
    const Vec3 offset{right ? -kGripOffsetX : kGripOffsetX, kGripOffsetY, kGripOffsetZ};
    const Vec3 rotated = quat_rotate(ring_q, offset);
    out.position = Vec3{ring.x + rotated.x, ring.y + rotated.y, ring.z + rotated.z};
    out.orientation = quat_normalize(quat_mul(ring_q, quat_axis_angle(1, 0, 0, kGripPitch)));
    return out;
}

// Finite-difference velocities used to let ALVR predict between published samples.
class VelocityEstimator {
public:
    void reset() { have_ = false; }
    void update(const Vec3 &position, const Quat &orientation, uint64_t ns,
                Vec3 &linear, Vec3 &angular)
    {
        linear = Vec3{};
        angular = Vec3{};
        if (have_ && ns > last_ns_) {
            const float dt = float(ns - last_ns_) * 1e-9f;
            if (dt > 1e-4f && dt < 2.0f) {
                linear = Vec3{(position.x - last_position_.x) / dt, (position.y - last_position_.y) / dt,
                              (position.z - last_position_.z) / dt};
                // Relative rotation q_now * q_prev^-1, approximated as 2 * xyz / w for small steps.
                const Quat inv{-last_orientation_.x, -last_orientation_.y, -last_orientation_.z,
                               last_orientation_.w};
                const Quat delta = quat_mul(orientation, inv);
                angular = Vec3{2.0f * delta.x / dt, 2.0f * delta.y / dt, 2.0f * delta.z / dt};
                if (delta.w < 0) {
                    angular = Vec3{-angular.x, -angular.y, -angular.z};
                }
            }
        }
        last_position_ = position;
        last_orientation_ = orientation;
        last_ns_ = ns;
        have_ = true;
    }

private:
    bool have_ = false;
    uint64_t last_ns_ = 0;
    Vec3 last_position_;
    Quat last_orientation_;
};

} // namespace cv10off
