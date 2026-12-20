# VOC 手机版（Android / iOS）

Flutter 界面；语音、网络、端到端加密都在 Rust 的 `crates/voc-core`，通过 `crates/voc-mobile` 的几个 C 函数（dart:ffi）调用。

- Android：`.\build-android.ps1`（先 `. $env:USERPROFILE\dev\env.ps1`），输出 `build\app\outputs\flutter-apk\`。
- iOS：推到 `mobile` 分支时 GitHub Actions（`.github/workflows/ios.yml`）在 Mac 上编出不签名的 `.ipa`。

详见 `docs/开发.md`「手机版」。
