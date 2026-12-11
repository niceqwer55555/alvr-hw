#[cfg(windows)]
fn main() {
    let mut resource = winres::WindowsResource::new();
    // Allow overriding the Windows SDK toolkit path. winres discovers it via `reg.exe`,
    // which may be unavailable in restricted environments. Set this to the directory
    // containing rc.exe (e.g. ".../Windows Kits/10/bin/<version>/x64").
    if let Ok(toolkit_path) = std::env::var("ALVR_WINRES_TOOLKIT_PATH") {
        resource.set_toolkit_path(&toolkit_path);
    }
    resource.set_icon("resources/dashboard.ico");
    resource.compile().unwrap();
}

#[cfg(not(windows))]
fn main() {}
