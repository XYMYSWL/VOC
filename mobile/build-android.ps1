# 编 Android 安装包（第 100 项）：Rust 层（voc-mobile）→ 去掉调试信息放进 jniLibs → flutter build apk
#   -Debug：调试版 APK（快）；默认 release（arm64 + x86_64 模拟器装在一个包里）
#   -Publish：发布用，按 ABI 分包，只把 arm64 的包复制成 dist\VOC-Android.apk（签名见 docs\开发.md「手机版」）
#   要先装好 %USERPROFILE%\dev 下的 Flutter / JDK / Android SDK（见 docs\开发.md「手机版」）
param([switch]$Debug, [switch]$Publish)
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot
. (Join-Path $env:USERPROFILE "dev\android-cargo.ps1")
$env:CARGO_TARGET_DIR = Join-Path $root "target\android"
$tc = Join-Path $env:ANDROID_NDK_HOME "toolchains\llvm\prebuilt\windows-x86_64"
$abis = @(@{ triple = "aarch64-linux-android"; abi = "arm64-v8a" }, @{ triple = "x86_64-linux-android"; abi = "x86_64" })

Push-Location $root
try {
    foreach ($a in $abis) {
        cargo +stable-x86_64-pc-windows-msvc build -p voc-mobile --release --target $a.triple
        if ($LASTEXITCODE) { throw "Rust 编译失败（$($a.triple)）" }
        $dst = Join-Path $PSScriptRoot "android\app\src\main\jniLibs\$($a.abi)"
        New-Item -ItemType Directory -Force $dst | Out-Null
        & (Join-Path $tc "bin\llvm-strip.exe") --strip-unneeded -o (Join-Path $dst "libvoc_mobile.so") (Join-Path $env:CARGO_TARGET_DIR "$($a.triple)\release\libvoc_mobile.so")
        Copy-Item (Join-Path $tc "sysroot\usr\lib\$($a.triple)\libc++_shared.so") $dst -Force
    }
} finally { Pop-Location }

Push-Location $PSScriptRoot
try {
    if ($Publish) {
        flutter build apk --release --split-per-abi --target-platform android-arm64,android-x64
        if ($LASTEXITCODE) { throw "flutter build apk 失败" }
        $dist = Join-Path $root "dist"
        New-Item -ItemType Directory -Force $dist | Out-Null
        Copy-Item (Join-Path $PSScriptRoot "build\app\outputs\flutter-apk\app-arm64-v8a-release.apk") (Join-Path $dist "VOC-Android.apk") -Force
        Write-Host "已生成 dist\VOC-Android.apk"
    } else {
        $mode = if ($Debug) { "--debug" } else { "--release" }
        flutter build apk $mode --target-platform android-arm64,android-x64
        if ($LASTEXITCODE) { throw "flutter build apk 失败" }
    }
} finally { Pop-Location }
