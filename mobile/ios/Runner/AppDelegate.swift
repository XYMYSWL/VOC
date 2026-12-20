import AVFoundation
import Flutter
import UIKit

@main
@objc class AppDelegate: FlutterAppDelegate, FlutterImplicitEngineDelegate {
  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }

  func didInitializeImplicitFlutterEngine(_ engineBridge: FlutterImplicitEngineBridge) {
    GeneratedPluginRegistrant.register(with: engineBridge.pluginRegistry)
    if let r = engineBridge.pluginRegistry.registrar(forPlugin: "VocNativePlugin") {
      VocNativePlugin.register(with: r)
    }
  }
}

/// VOC 的 iOS 原生部分（第 100 项）：数据文件夹、麦克风权限、通话音频会话（锁屏 / 后台不断）、外放。
/// Rust 层（libvoc_mobile.a）静态链接进来，Dart 用 DynamicLibrary.process() 找它的函数。
class VocNativePlugin: NSObject, FlutterPlugin {
  static func register(with registrar: FlutterPluginRegistrar) {
    let channel = FlutterMethodChannel(name: "voc/native", binaryMessenger: registrar.messenger())
    registrar.addMethodCallDelegate(VocNativePlugin(), channel: channel)
  }

  func handle(_ call: FlutterMethodCall, result: @escaping FlutterResult) {
    let args = call.arguments as? [String: Any] ?? [:]
    switch call.method {
    case "init":
      let dir = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
      try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
      result(dir.path)
    case "requestMic":
      AVAudioSession.sharedInstance().requestRecordPermission { ok in
        DispatchQueue.main.async { result(ok) }
      }
    case "voice":
      let on = args["on"] as? Bool ?? false
      let s = AVAudioSession.sharedInstance()
      if on {
        try? s.setCategory(.playAndRecord, mode: .voiceChat, options: [.defaultToSpeaker, .allowBluetooth, .allowBluetoothA2DP])
        try? s.setActive(true)
      } else {
        try? s.setActive(false, options: .notifyOthersOnDeactivation)
      }
      result(nil)
    case "speaker":
      let on = args["on"] as? Bool ?? true
      try? AVAudioSession.sharedInstance().overrideOutputAudioPort(on ? .speaker : .none)
      result(nil)
    default:
      result(FlutterMethodNotImplemented)
    }
  }
}
