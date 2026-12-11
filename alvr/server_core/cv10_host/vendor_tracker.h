// SPDX-License-Identifier: MIT
// Thin wrapper around the OEM 6DoF hand module (HandlerDLL.dll -> GetVR6DofInterface).
// Windows only: the DLL is x86-64 PE and the interface is the same one the Android
// libVR6Dof.so exposes, so cv10_kit_slam.cpp is reused in its host-test configuration.
#pragma once

#ifdef _WIN32

#include <cstdint>
#include <memory>
#include <string>
#include <vector>

namespace cv10off {

// POD mirror of the OEM HandPose so this header stays free of the vendor ABI.
struct VendorPose {
    char side = 0;
    uint32_t state = 255;
    float position[3] = {};
    float quaternion[4] = {0, 0, 0, 1};
};

class VendorTracker {
public:
    VendorTracker();
    ~VendorTracker();
    VendorTracker(const VendorTracker &) = delete;
    VendorTracker &operator=(const VendorTracker &) = delete;

    bool load(const std::wstring &directory, std::string &error);
    bool open(const std::vector<uint8_t> &config, std::string &error);
    void close();
    bool ready() const;

    void push_imu(bool right, uint64_t ns, const float axes[6]);
    void push_frame(uint64_t ns, uint32_t frame_number, uint32_t exposure_us, bool a_frame,
                    const uint8_t head_pose[0x38], const uint8_t *camera0, const uint8_t *camera1);
    // Returns true when the module produced a pose set for this timestamp.
    bool poll(uint64_t ns, VendorPose &left, VendorPose &right);

private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

} // namespace cv10off

#endif // _WIN32
