use std::{env, path::PathBuf, process::Command};
fn main() {
    let src = PathBuf::from("../../vendor/RandomX-2.0.1")
        .canonicalize()
        .unwrap();
    let dest = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("rx");
    println!("cargo:rerun-if-changed={}", src.display());
    println!("cargo:rerun-if-env-changed=ANDROID_NDK_HOME");
    let android = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android");
    let mut configure = Command::new("cmake");
    configure
        .arg("-S")
        .arg(src)
        .arg("-B")
        .arg(&dest)
        .arg("-DCMAKE_BUILD_TYPE=Release");
    if android {
        // Cross-compile with the NDK's own CMake toolchain (QoinWeaver / Qoin.me APKs).
        let ndk = env::var("ANDROID_NDK_HOME")
            .or_else(|_| env::var("ANDROID_NDK_ROOT"))
            .expect("set ANDROID_NDK_HOME to build for Android");
        let (abi, triple) = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
            "aarch64" => ("arm64-v8a", "aarch64-linux-android"),
            "x86_64" => ("x86_64", "x86_64-linux-android"),
            "arm" => ("armeabi-v7a", "arm-linux-androideabi"),
            "x86" => ("x86", "i686-linux-android"),
            a => panic!("unsupported Android arch {a}"),
        };
        let host = if cfg!(target_os = "macos") { "darwin-x86_64" } else { "linux-x86_64" };
        // libc++_static.a and libc++abi.a are not on the default search path. Copy just
        // those two: that directory also holds libc.a, which must not be linked.
        let lib = PathBuf::from(format!(
            "{ndk}/toolchains/llvm/prebuilt/{host}/sysroot/usr/lib/{triple}"
        ));
        std::fs::create_dir_all(&dest).unwrap();
        for a in ["libc++_static.a", "libc++abi.a"] {
            std::fs::copy(lib.join(a), dest.join(a)).unwrap();
        }
        configure
            .arg(format!(
                "-DCMAKE_TOOLCHAIN_FILE={ndk}/build/cmake/android.toolchain.cmake"
            ))
            .arg(format!("-DANDROID_ABI={abi}"))
            .arg("-DANDROID_PLATFORM=android-26")
            .arg("-DANDROID_STL=c++_static");
    }
    assert!(configure.status().unwrap().success());
    assert!(Command::new("cmake")
        .arg("--build")
        .arg(&dest)
        .args(["--target", "randomx", "-j", "2"])
        .status()
        .unwrap()
        .success());
    println!("cargo:rustc-link-search=native={}", dest.display());
    println!("cargo:rustc-link-lib=static=randomx");
    if android {
        println!("cargo:rustc-link-lib=static=c++_static");
        println!("cargo:rustc-link-lib=static=c++abi");
    } else {
        println!("cargo:rustc-link-lib=stdc++");
    }
}
