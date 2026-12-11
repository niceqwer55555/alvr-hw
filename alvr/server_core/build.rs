// SPDX-License-Identifier: MIT
// The OEM 6DoF hand module is a Windows x64 DLL. Only build its in-process wrapper on
// Windows; other platforms use the stub in cv10_offload.rs.

fn main() {
    println!("cargo:rerun-if-changed=cv10_host/bridge.cpp");
    println!("cargo:rerun-if-changed=cv10_host/bridge.h");
    println!("cargo:rerun-if-changed=cv10_host/vendor_tracker.cpp");
    println!("cargo:rerun-if-changed=cv10_host/vendor_tracker.h");
    println!("cargo:rerun-if-changed=cv10_host/protocol.h");
    println!("cargo:rerun-if-changed=cv10_host/pose_math.h");
    println!("cargo:rerun-if-changed=cv10_host/cv10_kit_slam.cpp");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .file("cv10_host/bridge.cpp")
        .file("cv10_host/vendor_tracker.cpp")
        .define("NOMINMAX", None)
        .define("_WIN32_WINNT", "0x0A00")
        .warnings(false)
        .compile("cv10_host");
}
