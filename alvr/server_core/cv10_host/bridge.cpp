// SPDX-License-Identifier: MIT
// Runs the OEM 6DoF hand module inside alvr_server_core. The Rust side owns the sockets and
// the tracking timeline; this file only exposes the module behind a small C ABI.
#ifdef _WIN32

#include "bridge.h"
#include "pose_math.h"
#include "vendor_tracker.h"

#include <windows.h>

#include <cstring>
#include <new>
#include <string>

namespace {

struct Bridge {
    cv10off::VendorTracker tracker;
    bool loaded = false;
};

void set_error(char *error, int length, const std::string &message)
{
    if (!error || length <= 0) return;
    const size_t copied = message.copy(error, size_t(length - 1));
    error[copied] = '\0';
}

std::wstring widen(const char *text)
{
    if (!text) return {};
    const int size = MultiByteToWideChar(CP_UTF8, 0, text, -1, nullptr, 0);
    if (size <= 1) return {};
    std::wstring wide(size_t(size - 1), L'\0');
    MultiByteToWideChar(CP_UTF8, 0, text, -1, wide.data(), size);
    return wide;
}

void convert(const cv10off::VendorPose &from, bool right, uint64_t ns, Cv10Pose &to)
{
    to = Cv10Pose{};
    to.right = right ? 1 : 0;
    to.pose_ns = ns;
    if (from.side != (right ? '1' : '0') || from.state == 255) return;
    const auto grip = cv10off::make_grip_pose(
        right, ns, cv10off::Vec3{from.position[0], from.position[1], from.position[2]},
        cv10off::Quat{from.quaternion[0], from.quaternion[1], from.quaternion[2], from.quaternion[3]},
        from.state);
    to.valid = grip.valid;
    to.px = grip.position.x;
    to.py = grip.position.y;
    to.pz = grip.position.z;
    to.qx = grip.orientation.x;
    to.qy = grip.orientation.y;
    to.qz = grip.orientation.z;
    to.qw = grip.orientation.w;
}

} // namespace

extern "C" {

void *cv10_bridge_create(void)
{
    return new (std::nothrow) Bridge();
}

void cv10_bridge_destroy(void *handle)
{
    delete static_cast<Bridge *>(handle);
}

int cv10_bridge_load(void *handle, const char *directory, char *error, int error_length)
{
    auto *bridge = static_cast<Bridge *>(handle);
    if (!bridge) return -1;
    std::string message;
    bridge->loaded = bridge->tracker.load(widen(directory), message);
    if (!bridge->loaded) set_error(error, error_length, message);
    return bridge->loaded ? 0 : -1;
}

int cv10_bridge_open(void *handle, const uint8_t *config, int length, char *error, int error_length)
{
    auto *bridge = static_cast<Bridge *>(handle);
    if (!bridge || !bridge->loaded || !config || length <= 0) return -1;
    std::string message;
    const std::vector<uint8_t> bytes(config, config + length);
    if (!bridge->tracker.open(bytes, message)) {
        set_error(error, error_length, message);
        return -1;
    }
    return 0;
}

void cv10_bridge_close(void *handle)
{
    if (auto *bridge = static_cast<Bridge *>(handle)) bridge->tracker.close();
}

int cv10_bridge_ready(void *handle)
{
    auto *bridge = static_cast<Bridge *>(handle);
    return bridge && bridge->loaded && bridge->tracker.ready() ? 1 : 0;
}

int cv10_bridge_push_imu(void *handle, int right, uint64_t ns, const float *axes)
{
    auto *bridge = static_cast<Bridge *>(handle);
    if (!bridge || !axes) return -1;
    bridge->tracker.push_imu(right != 0, ns, axes);
    return 0;
}

int cv10_bridge_push_frame(void *handle, uint64_t ns, uint32_t frame_number, uint32_t exposure_us,
                           int a_frame, const uint8_t *head_pose, const uint8_t *camera0,
                           const uint8_t *camera1)
{
    auto *bridge = static_cast<Bridge *>(handle);
    if (!bridge || !head_pose || !camera0 || !camera1) return -1;
    bridge->tracker.push_frame(ns, frame_number, exposure_us, a_frame != 0, head_pose, camera0,
                               camera1);
    return 0;
}

int cv10_bridge_poll(void *handle, uint64_t ns, Cv10Pose *left, Cv10Pose *right)
{
    auto *bridge = static_cast<Bridge *>(handle);
    if (!bridge) return 0;
    cv10off::VendorPose vendor_left{};
    cv10off::VendorPose vendor_right{};
    if (!bridge->tracker.poll(ns, vendor_left, vendor_right)) {
        if (left) *left = Cv10Pose{};
        if (right) *right = Cv10Pose{};
        return 0;
    }
    if (left) convert(vendor_left, false, ns, *left);
    if (right) convert(vendor_right, true, ns, *right);
    return 1;
}

} // extern "C"

#endif // _WIN32
