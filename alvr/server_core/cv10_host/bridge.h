// SPDX-License-Identifier: MIT
// C ABI between alvr_server_core and the in-process OEM 6DoF hand module.
#ifndef CV10_HOST_BRIDGE_H
#define CV10_HOST_BRIDGE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct Cv10Pose {
    uint8_t right;
    uint8_t valid;
    uint16_t reserved;
    uint64_t pose_ns;
    float px, py, pz;
    float qx, qy, qz, qw;
} Cv10Pose;

void *cv10_bridge_create(void);
void cv10_bridge_destroy(void *handle);

// directory is a UTF-8 path that contains HandlerDLL.dll.
int cv10_bridge_load(void *handle, const char *directory, char *error, int error_length);
// config is the 7224-byte hand parameter block forwarded by the phone.
int cv10_bridge_open(void *handle, const uint8_t *config, int length, char *error, int error_length);
void cv10_bridge_close(void *handle);
int cv10_bridge_ready(void *handle);

int cv10_bridge_push_imu(void *handle, int right, uint64_t ns, const float *axes);
int cv10_bridge_push_frame(void *handle, uint64_t ns, uint32_t frame_number, uint32_t exposure_us,
                           int a_frame, const uint8_t *head_pose, const uint8_t *camera0,
                           const uint8_t *camera1);
// Fills grip poses for both hands and returns whether the module produced a pose set.
int cv10_bridge_poll(void *handle, uint64_t ns, Cv10Pose *left, Cv10Pose *right);

#ifdef __cplusplus
}
#endif

#endif // CV10_HOST_BRIDGE_H
