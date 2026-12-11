// SPDX-License-Identifier: MIT
#ifdef _WIN32

#include "vendor_tracker.h"

#include <windows.h>
// Windows headers define `interface` as a macro, which collides with parameter names in
// cv10_kit_slam.cpp (the same reason the in-tree probe undefines it).
#ifdef interface
#undef interface
#endif

#include <cstring>

#define CV10_SLAM_HOST_TEST
#include "cv10_kit_slam.cpp"

namespace cv10off {

struct VendorTracker::Impl {
    HMODULE library = nullptr;
    const Module *module = nullptr;
    HandSession session;
    bool ready = false;
    std::string error;
};

VendorTracker::VendorTracker() : impl_(new Impl()) {}

VendorTracker::~VendorTracker() { close(); }

bool VendorTracker::ready() const { return impl_ && impl_->ready; }

bool VendorTracker::load(const std::wstring &directory, std::string &error)
{
    // Load by absolute path without touching the process-wide DLL search flags: this runs inside
    // vrserver.exe, where SetDefaultDllDirectories/SetDllDirectory could break other OpenVR
    // drivers. LOAD_WITH_ALTERED_SEARCH_PATH resolves HandlerDLL.dll's own imports
    // (opencv_world452.dll, the VC runtime) from its folder.
    std::wstring path = directory;
    if (!path.empty() && path.back() != L'\\' && path.back() != L'/') path.push_back(L'\\');
    path += L"HandlerDLL.dll";
    impl_->library = LoadLibraryExW(path.c_str(), nullptr, LOAD_WITH_ALTERED_SEARCH_PATH);
    if (!impl_->library) {
        error = "LoadLibraryEx(HandlerDLL.dll) failed: " + std::to_string(GetLastError());
        return false;
    }
    using GetInterface = const Module *(*)();
    auto get_interface = reinterpret_cast<GetInterface>(GetProcAddress(impl_->library, "GetVR6DofInterface"));
    if (!get_interface) {
        error = "HandlerDLL.dll has no GetVR6DofInterface export";
        return false;
    }
    impl_->module = get_interface();
    if (!impl_->module) {
        error = "GetVR6DofInterface returned null";
        return false;
    }
    return true;
}

bool VendorTracker::open(const std::vector<uint8_t> &config, std::string &error)
{
    if (!impl_->module) {
        error = "HandlerDLL.dll not loaded";
        return false;
    }
    if (config.size() != impl_->session.parameters.size()) {
        error = "hand config must be " + std::to_string(impl_->session.parameters.size()) + " bytes, got " +
                std::to_string(config.size());
        return false;
    }
    close();
    std::memcpy(impl_->session.parameters.data(), config.data(), config.size());
    int status = 0;
    const char *failure = impl_->session.open(impl_->module, status, nullptr);
    if (failure) {
        impl_->session.close();
        error = std::string(failure) + " (status " + std::to_string(status) + ")";
        impl_->error = error;
        return false;
    }
    impl_->ready = true;
    impl_->error.clear();
    return true;
}

void VendorTracker::close()
{
    if (impl_ && impl_->ready) impl_->session.close();
    if (impl_) impl_->ready = false;
}

void VendorTracker::push_imu(bool right, uint64_t ns, const float axes[6])
{
    if (!impl_->ready) return;
    const std::array<float, 6> values{axes[0], axes[1], axes[2], axes[3], axes[4], axes[5]};
    impl_->session.push_imu(right, ns, values);
}

void VendorTracker::push_frame(uint64_t ns, uint32_t frame_number, uint32_t exposure_us, bool a_frame,
                               const uint8_t head_pose[0x38], const uint8_t *camera0,
                               const uint8_t *camera1)
{
    if (!impl_->ready) return;
    uint8_t pose[0x38];
    std::memcpy(pose, head_pose, sizeof(pose));
    auto *stereo = new HandStereo(ns, frame_number, int(exposure_us), pose, nullptr, a_frame);
    std::memcpy(stereo->pixels[0], camera0, image_bytes);
    std::memcpy(stereo->pixels[1], camera1, image_bytes);
    // HandSession::push_stereo() always releases the PacketOwner, including on failure.
    // Deleting here as well would be a double free.
    impl_->session.push_stereo(stereo);
}

bool VendorTracker::poll(uint64_t ns, VendorPose &left, VendorPose &right)
{
    if (!impl_->ready) return false;
    std::vector<HandPose> poses;
    if (impl_->session.poses(poses, ns) != 0 || poses.size() < 2) return false;
    // Records are tagged '0' (left) and '1' (right); do not rely on vector order.
    for (const HandPose &pose : poses) {
        VendorPose *target = pose.side == '1' ? &right : pose.side == '0' ? &left : nullptr;
        if (!target) continue;
        target->side = pose.side;
        target->state = pose.state;
        std::memcpy(target->position, pose.position, sizeof(target->position));
        std::memcpy(target->quaternion, pose.quaternion, sizeof(target->quaternion));
    }
    return true;
}

} // namespace cv10off

#endif // _WIN32
