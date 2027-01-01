fn main() {
    // Tauri needs version 6 of this DLL, which only executables with Kable's manifest
    // get. Test executables have none and would not start; loading the DLL on first
    // use avoids that, because tests never open a window.
    let is_windows_msvc = std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc");

    if is_windows_msvc && std::env::var("PROFILE").is_ok_and(|profile| profile == "debug") {
        println!("cargo:rustc-link-arg=/DELAYLOAD:comctl32.dll");
        println!("cargo:rustc-link-arg=delayimp.lib");
    }

    tauri_build::build()
}
