import AVFoundation
import Darwin
import Flutter
import PhotosUI
import ReplayKit
import UIKit
import VideoToolbox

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

/// VOC 的 iOS 原生部分（第 100 项）：数据文件夹、麦克风权限、通话音频会话（锁屏 / 后台不断）、外放；
/// 看别人的共享（VideoToolbox 硬解到 Flutter 纹理）、共享摄像头（采集 → VideoToolbox 硬件编码 → Rust 层发送）。
/// Rust 层（libvoc_mobile.a）静态链接进来，Dart 用 DynamicLibrary.process() 找它的函数，这里通过桥接头文件直接调。
class VocNativePlugin: NSObject, FlutterPlugin {
  private let textures: FlutterTextureRegistry
  private let channel: FlutterMethodChannel
  private var players: [Int: VideoPlayer] = [:]
  private var camera: CameraSharer?
  /// 外放（true）/ 听筒：用户在设置里选的（第 109 项）
  private var speakerOn = true

  /// 带 defaultToSpeaker 时系统默认从扬声器放，overrideOutputAudioPort(.none) 也回不到听筒：用听筒就不带它
  private func voiceOptions(bluetooth: Bool) -> AVAudioSession.CategoryOptions {
    var o: AVAudioSession.CategoryOptions = speakerOn ? [.defaultToSpeaker] : []
    if bluetooth { o.formUnion([.allowBluetooth, .allowBluetoothA2DP]) }
    return o
  }
  private let broadcast = BroadcastServer()

  init(textures: FlutterTextureRegistry, channel: FlutterMethodChannel) {
    self.textures = textures
    self.channel = channel
    super.init()
    broadcast.onStart = { [weak self] w, h in
      // audio：录屏扩展会把 App 的声音一起转过来（第 106 项）
      self?.channel.invokeMethod("screenShareStarted", arguments: ["width": w, "height": h, "audio": true])
    }
    broadcast.onStop = { [weak self] in
      self?.channel.invokeMethod("shareStopped", arguments: nil)
    }
    broadcast.start()
  }

  static func register(with registrar: FlutterPluginRegistrar) {
    let channel = FlutterMethodChannel(name: "voc/native", binaryMessenger: registrar.messenger())
    registrar.addMethodCallDelegate(VocNativePlugin(textures: registrar.textures(), channel: channel), channel: channel)
  }

  func handle(_ call: FlutterMethodCall, result: @escaping FlutterResult) {
    let args = call.arguments as? [String: Any] ?? [:]
    switch call.method {
    case "init":
      let dir = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
      try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
      result(dir.path)
    case "keepAwake":
      // 看画面时屏幕不自动熄灭（第 105 项）
      UIApplication.shared.isIdleTimerDisabled = args["on"] as? Bool ?? false
      result(nil)
    case "decoders":
      var list = ["h264"]
      if VTIsHardwareDecodeSupported(kCMVideoCodecType_HEVC) { list.append("hevc") }
      result(list)
    case "requestMic":
      AVAudioSession.sharedInstance().requestRecordPermission { ok in
        DispatchQueue.main.async { result(ok) }
      }
    case "voice":
      let on = args["on"] as? Bool ?? false
      let s = AVAudioSession.sharedInstance()
      speakerOn = args["speaker"] as? Bool ?? true
      if on {
        // 第 101 项：不再吞掉错误；麦克风是 0 声道时选内置麦克风再激活一次；把状态报给 Dart（写进日志）
        var notes: [String] = []
        do {
          try s.setCategory(.playAndRecord, mode: .voiceChat, options: voiceOptions(bluetooth: true))
        } catch {
          notes.append("setCategory: \(error.localizedDescription)")
          do { try s.setCategory(.playAndRecord, mode: .voiceChat, options: voiceOptions(bluetooth: false)) } catch { notes.append("setCategory(plain): \(error.localizedDescription)") }
        }
        do { try s.setActive(true) } catch { notes.append("setActive: \(error.localizedDescription)") }
        if !s.isInputAvailable || s.inputNumberOfChannels == 0 {
          if let mic = s.availableInputs?.first(where: { $0.portType == .builtInMic }) {
            do { try s.setPreferredInput(mic) } catch { notes.append("setPreferredInput: \(error.localizedDescription)") }
          }
          do { try s.setActive(true) } catch { notes.append("setActive(again): \(error.localizedDescription)") }
        }
        let ins = s.currentRoute.inputs.map { $0.portType.rawValue }.joined(separator: ",")
        let outs = s.currentRoute.outputs.map { $0.portType.rawValue }.joined(separator: ",")
        notes.append("category=\(s.category.rawValue) mode=\(s.mode.rawValue) inputAvailable=\(s.isInputAvailable) inCh=\(s.inputNumberOfChannels) outCh=\(s.outputNumberOfChannels) rate=\(Int(s.sampleRate)) route=[\(ins)]->[\(outs)] permission=\(s.recordPermission.rawValue)")
        result(notes.joined(separator: "; "))
      } else {
        camera?.stop()
        camera = nil
        try? s.setActive(false, options: .notifyOthersOnDeactivation)
        result(nil)
      }
    case "speaker":
      speakerOn = args["on"] as? Bool ?? true
      let s = AVAudioSession.sharedInstance()
      if s.category == .playAndRecord { // 在语音里：马上切换；不在时下次进频道生效
        try? s.setCategory(.playAndRecord, mode: .voiceChat, options: voiceOptions(bluetooth: true))
        try? s.overrideOutputAudioPort(speakerOn ? .speaker : .none)
      }
      result(nil)
    case "watchStart":
      let peer = args["peer"] as? Int ?? 0
      players.removeValue(forKey: peer)?.stop()
      let p = VideoPlayer(peer: UInt32(peer), registry: textures) { [weak self] w, h in
        self?.channel.invokeMethod("videoSize", arguments: ["peer": peer, "width": w, "height": h])
      }
      players[peer] = p
      result(p.textureId)
    case "watchStop":
      players.removeValue(forKey: args["peer"] as? Int ?? 0)?.stop()
      result(nil)
    case "shareCamera":
      let front = args["front"] as? Bool ?? true
      AVCaptureDevice.requestAccess(for: .video) { ok in
        DispatchQueue.main.async {
          guard ok else {
            result(FlutterError(code: "camera", message: "permission", details: nil))
            return
          }
          self.camera?.stop()
          let c = CameraSharer()
          // 自己的小画面（第 104 项）：采集到的每一帧也交给一个 Flutter 纹理
          let preview = CameraPreview(registry: self.textures)
          c.preview = preview
          do {
            try c.start(front: front)
            self.camera = c
            result(["width": 720, "height": 1280, "fps": CameraSharer.fps, "bps": CameraSharer.bps, "camera": true,
                    "preview": preview.textureId, "sensor": 0, "front": front])
          } catch {
            preview.stop()
            result(FlutterError(code: "camera", message: "\(error)", details: nil))
          }
        }
      }
    // 选一张图片（第 104 项，聊天发图）：转成 JPEG 放进临时目录，返回路径；取消返回 nil
    case "pickImage":
      ImagePicker.shared.pick { r in DispatchQueue.main.async { result(r) } }
    case "flipCamera":
      // 翻转前后摄像头（第 105 项），共享不停
      guard let c = camera else {
        result(FlutterError(code: "camera", message: "not sharing camera", details: nil))
        return
      }
      var info: [String: Any] = ["width": 720, "height": 1280, "fps": CameraSharer.fps, "bps": CameraSharer.bps, "camera": true,
                                 "preview": c.preview?.textureId ?? -1, "sensor": 0]
      do {
        try c.flip()
      } catch {
        info["error"] = "\(error)"
      }
      info["front"] = c.front
      result(info)
    case "shareStop":
      camera?.stop()
      camera = nil
      broadcast.stopCurrent()
      result(nil)
    case "shareScreen":
      // 系统只允许用户自己点「开始直播」：弹出系统的广播选择框（选好 VOC），扩展连上来后再通知 Dart
      broadcast.allow()
      showBroadcastPicker()
      result(nil)
    default:
      result(FlutterMethodNotImplemented)
    }
  }
}

// ------------------------------------------------------------ H.264 / HEVC 码流

/// Annex B（带起始码）→ 每个 NAL 单元在缓冲里的范围（不含起始码）
func splitNALs(_ d: UnsafeBufferPointer<UInt8>) -> [Range<Int>] {
  var out: [Range<Int>] = []
  var i = 0
  var start = -1
  let n = d.count
  while i + 2 < n {
    if d[i] == 0 && d[i + 1] == 0 && (d[i + 2] == 1 || (i + 3 < n && d[i + 2] == 0 && d[i + 3] == 1)) {
      if start >= 0 { out.append(start..<i) }
      i += d[i + 2] == 1 ? 3 : 4
      start = i
    } else {
      i += 1
    }
  }
  if start >= 0 && start < n { out.append(start..<n) }
  return out
}

/// 看别人的共享：从 Rust 层取编好的帧（voc_video_pull），VideoToolbox 硬解成 BGRA，给 Flutter 纹理显示
final class VideoPlayer: NSObject, FlutterTexture {
  private let peer: UInt32
  private let registry: FlutterTextureRegistry
  private let onSize: (Int, Int) -> Void
  private(set) var textureId: Int64 = 0
  private var running = true
  private let lock = NSLock()
  private var latest: CVPixelBuffer?
  private var session: VTDecompressionSession?
  private var format: CMVideoFormatDescription?
  private var params: [Data] = []
  private var codec = -1
  private var size = (0, 0)
  /// 上次建格式描述的结果（失败时报给 Rust 层，第 105 项诊断）
  private var formatStatus: Int32 = -3

  init(peer: UInt32, registry: FlutterTextureRegistry, onSize: @escaping (Int, Int) -> Void) {
    self.peer = peer
    self.registry = registry
    self.onSize = onSize
    super.init()
    textureId = registry.register(self)
    let t = Thread { [weak self] in self?.loop() }
    t.name = "voc-video-\(peer)"
    t.start()
  }

  func copyPixelBuffer() -> Unmanaged<CVPixelBuffer>? {
    lock.lock()
    defer { lock.unlock() }
    guard let b = latest else { return nil }
    return Unmanaged.passRetained(b)
  }

  func stop() {
    running = false
    registry.unregisterTexture(textureId)
  }

  private func loop() {
    let cap = 8 << 20
    let buf = UnsafeMutablePointer<UInt8>.allocate(capacity: cap)
    defer { buf.deallocate() }
    while running {
      let n = voc_video_pull(peer, buf, cap, 50)
      if n == -1 { break }
      if n <= 0 { continue }
      let cid = Int(voc_video_meta(peer) >> 48)
      decode(UnsafeBufferPointer(start: buf, count: Int(n)), codec: cid)
    }
    if let s = session { VTDecompressionSessionInvalidate(s) }
    session = nil
  }

  private func decode(_ d: UnsafeBufferPointer<UInt8>, codec cid: Int) {
    guard cid == 0 || cid == 1 else { voc_video_status(peer, -2); return } // AV1 不支持（共享者不会按 AV1 发给我们）
    let hevc = cid == 1
    var ps: [(Int, Data)] = []
    var avcc = Data()
    for r in splitNALs(d) where !r.isEmpty {
      let h = d[r.lowerBound]
      let t = hevc ? Int((h >> 1) & 0x3F) : Int(h & 0x1F)
      let nal = Data(UnsafeBufferPointer(rebasing: d[r]))
      if hevc ? (t >= 32 && t <= 34) : (t == 7 || t == 8) {
        ps.append((t, nal))
      } else if hevc ? (t < 32) : (t >= 1 && t <= 5) {
        var len = UInt32(nal.count).bigEndian
        avcc.append(Data(bytes: &len, count: 4))
        avcc.append(nal)
      }
    }
    // 参数集变了（换了分辨率 / 格式）：重建格式描述和解码会话
    let sets = ps.sorted { $0.0 < $1.0 }.map { $0.1 }
    if !sets.isEmpty && (sets != params || cid != codec) {
      params = sets
      codec = cid
      format = makeFormat(sets, hevc: hevc)
      if format == nil { voc_video_status(peer, formatStatus) }
      if let s = session { VTDecompressionSessionInvalidate(s) }
      session = nil
    }
    guard let fmt = format, !avcc.isEmpty else {
      if format == nil { voc_video_failed(peer) }
      return
    }
    if session == nil {
      let attrs: [CFString: Any] = [
        kCVPixelBufferPixelFormatTypeKey: kCVPixelFormatType_32BGRA,
        kCVPixelBufferMetalCompatibilityKey: true,
        kCVPixelBufferIOSurfacePropertiesKey: [CFString: Any](),
      ]
      var s: VTDecompressionSession?
      let cst = VTDecompressionSessionCreate(allocator: kCFAllocatorDefault, formatDescription: fmt, decoderSpecification: nil,
                                             imageBufferAttributes: attrs as CFDictionary, outputCallback: nil, decompressionSessionOut: &s)
      guard cst == noErr, let s else {
        voc_video_status(peer, cst == noErr ? -4 : cst)
        voc_video_failed(peer)
        return
      }
      VTSessionSetProperty(s, key: kVTDecompressionPropertyKey_RealTime, value: kCFBooleanTrue)
      session = s
    }
    var block: CMBlockBuffer?
    guard CMBlockBufferCreateWithMemoryBlock(allocator: kCFAllocatorDefault, memoryBlock: nil, blockLength: avcc.count, blockAllocator: kCFAllocatorDefault,
                                             customBlockSource: nil, offsetToData: 0, dataLength: avcc.count, flags: 0, blockBufferOut: &block) == noErr,
          let block else { return }
    _ = avcc.withUnsafeBytes { CMBlockBufferReplaceDataBytes(with: $0.baseAddress!, blockBuffer: block, offsetIntoDestination: 0, dataLength: avcc.count) }
    var sample: CMSampleBuffer?
    var sz = avcc.count
    guard CMSampleBufferCreateReady(allocator: kCFAllocatorDefault, dataBuffer: block, formatDescription: fmt, sampleCount: 1, sampleTimingEntryCount: 0,
                                    sampleTimingArray: nil, sampleSizeEntryCount: 1, sampleSizeArray: &sz, sampleBufferOut: &sample) == noErr,
          let sample, let s = session else { return }
    let st = VTDecompressionSessionDecodeFrame(s, sampleBuffer: sample, flags: [], infoFlagsOut: nil) { [weak self] status, _, image, _, _ in
      guard let self else { return }
      guard status == noErr, let image else {
        voc_video_status(self.peer, status == noErr ? -5 : status)
        voc_video_failed(self.peer)
        return
      }
      voc_video_status(self.peer, 0)
      self.publish(image)
    }
    if st != noErr {
      // 会话坏了（例如切到后台后回来）：下一帧重建，要关键帧
      voc_video_status(peer, st)
      VTDecompressionSessionInvalidate(s)
      session = nil
      voc_video_failed(peer)
    }
  }

  private func makeFormat(_ sets: [Data], hevc: Bool) -> CMVideoFormatDescription? {
    let total = sets.reduce(0) { $0 + $1.count }
    let mem = UnsafeMutablePointer<UInt8>.allocate(capacity: max(total, 1))
    defer { mem.deallocate() }
    var ptrs: [UnsafePointer<UInt8>] = []
    var sizes: [Int] = []
    var off = 0
    for p in sets {
      p.copyBytes(to: mem + off, count: p.count)
      ptrs.append(UnsafePointer(mem + off))
      sizes.append(p.count)
      off += p.count
    }
    var fmt: CMVideoFormatDescription?
    let st: OSStatus
    if hevc {
      st = CMVideoFormatDescriptionCreateFromHEVCParameterSets(allocator: kCFAllocatorDefault, parameterSetCount: sets.count, parameterSetPointers: ptrs,
                                                               parameterSetSizes: sizes, nalUnitHeaderLength: 4, extensions: nil, formatDescriptionOut: &fmt)
    } else {
      st = CMVideoFormatDescriptionCreateFromH264ParameterSets(allocator: kCFAllocatorDefault, parameterSetCount: sets.count, parameterSetPointers: ptrs,
                                                               parameterSetSizes: sizes, nalUnitHeaderLength: 4, formatDescriptionOut: &fmt)
    }
    formatStatus = st == noErr ? -3 : st
    return st == noErr ? fmt : nil
  }

  private func publish(_ image: CVPixelBuffer) {
    lock.lock()
    latest = image
    lock.unlock()
    let wh = (CVPixelBufferGetWidth(image), CVPixelBufferGetHeight(image))
    let id = textureId
    DispatchQueue.main.async { [weak self] in
      guard let self, self.running else { return }
      if wh != self.size {
        self.size = wh
        self.onSize(wh.0, wh.1)
      }
      self.registry.textureFrameAvailable(id)
    }
  }
}

/// 共享摄像头：AVCaptureSession 采集（竖着、720×1280、30 帧）→ VideoToolbox 硬件编码 H.264 → Rust 层发送。
/// 关键帧前补 SPS / PPS（Annex B），Rust 层要关键帧时马上编一个，每秒按 Rust 层给的码率调
/// 开摄像头时自己的小画面（第 104 项）：最新一帧给 Flutter 画
final class CameraPreview: NSObject, FlutterTexture {
  private let registry: FlutterTextureRegistry
  private(set) var textureId: Int64 = 0
  private let lock = NSLock()
  private var latest: CVPixelBuffer?

  init(registry: FlutterTextureRegistry) {
    self.registry = registry
    super.init()
    textureId = registry.register(self)
  }

  func push(_ px: CVPixelBuffer) {
    lock.lock()
    latest = px
    lock.unlock()
    let id = textureId
    DispatchQueue.main.async { self.registry.textureFrameAvailable(id) }
  }

  func copyPixelBuffer() -> Unmanaged<CVPixelBuffer>? {
    lock.lock()
    defer { lock.unlock() }
    guard let b = latest else { return nil }
    return Unmanaged.passRetained(b)
  }

  func stop() {
    registry.unregisterTexture(textureId)
  }
}

final class CameraSharer: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate {
  static let fps = 30
  var preview: CameraPreview?
  static let bps = 2_500_000
  private let session = AVCaptureSession()
  private let queue = DispatchQueue(label: "voc.camera")
  private var enc: VTCompressionSession?
  private var w: Int32 = 0
  private var h: Int32 = 0
  private var lastRate = Date.distantPast
  private var rate: UInt32 = 0
  private var output: AVCaptureVideoDataOutput?
  private(set) var front = true

  /// 竖着出画面（观看的人看到的方向和手机上一样）；换了摄像头后连接是新的，要重新设
  private static func orient(_ out: AVCaptureVideoDataOutput) {
    guard let c = out.connection(with: .video) else { return }
    if #available(iOS 17.0, *) {
      if c.isVideoRotationAngleSupported(90) { c.videoRotationAngle = 90 }
    } else if c.isVideoOrientationSupported {
      c.videoOrientation = .portrait
    }
  }

  /// 共享不停，翻转前后摄像头（第 105 项）；换不过去就留在原来的
  func flip() throws {
    let want = !front
    guard let dev = AVCaptureDevice.default(.builtInWideAngleCamera, for: .video, position: want ? .front : .back) else {
      throw NSError(domain: "voc", code: 4, userInfo: [NSLocalizedDescriptionKey: "no camera"])
    }
    let input = try AVCaptureDeviceInput(device: dev)
    session.beginConfiguration()
    let old = session.inputs
    old.forEach { session.removeInput($0) }
    if session.canAddInput(input) {
      session.addInput(input)
      front = want
    } else {
      old.forEach { if session.canAddInput($0) { session.addInput($0) } }
    }
    if let o = output { CameraSharer.orient(o) }
    session.commitConfiguration()
    if front != want { throw NSError(domain: "voc", code: 2, userInfo: [NSLocalizedDescriptionKey: "camera busy"]) }
  }

  func start(front: Bool) throws {
    self.front = front
    session.beginConfiguration()
    session.automaticallyConfiguresApplicationAudioSession = false
    if session.canSetSessionPreset(.hd1280x720) { session.sessionPreset = .hd1280x720 }
    guard let dev = AVCaptureDevice.default(.builtInWideAngleCamera, for: .video, position: front ? .front : .back)
      ?? AVCaptureDevice.default(for: .video) else {
      throw NSError(domain: "voc", code: 1, userInfo: [NSLocalizedDescriptionKey: "no camera"])
    }
    let input = try AVCaptureDeviceInput(device: dev)
    guard session.canAddInput(input) else { throw NSError(domain: "voc", code: 2, userInfo: [NSLocalizedDescriptionKey: "camera busy"]) }
    session.addInput(input)
    let out = AVCaptureVideoDataOutput()
    // BGRA：Flutter 纹理（自己的小画面）直接能画，硬件编码器也收（第 104 项）
    out.videoSettings = [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA]
    out.alwaysDiscardsLateVideoFrames = true
    out.setSampleBufferDelegate(self, queue: queue)
    guard session.canAddOutput(out) else { throw NSError(domain: "voc", code: 3, userInfo: [NSLocalizedDescriptionKey: "camera output"]) }
    session.addOutput(out)
    output = out
    CameraSharer.orient(out)
    session.commitConfiguration()
    queue.async { self.session.startRunning() }
  }

  func stop() {
    preview?.stop()
    preview = nil
    queue.sync {
      session.stopRunning()
      if let e = enc {
        VTCompressionSessionCompleteFrames(e, untilPresentationTimeStamp: .invalid)
        VTCompressionSessionInvalidate(e)
      }
      enc = nil
    }
  }

  private func makeEncoder(_ width: Int32, _ height: Int32) {
    if let e = enc { VTCompressionSessionInvalidate(e) }
    enc = nil
    var s: VTCompressionSession?
    guard VTCompressionSessionCreate(allocator: kCFAllocatorDefault, width: width, height: height, codecType: kCMVideoCodecType_H264, encoderSpecification: nil,
                                     imageBufferAttributes: nil, compressedDataAllocator: nil, outputCallback: nil, refcon: nil, compressionSessionOut: &s) == noErr,
          let s else { return }
    VTSessionSetProperty(s, key: kVTCompressionPropertyKey_RealTime, value: kCFBooleanTrue)
    VTSessionSetProperty(s, key: kVTCompressionPropertyKey_ProfileLevel, value: kVTProfileLevel_H264_Main_AutoLevel)
    VTSessionSetProperty(s, key: kVTCompressionPropertyKey_AllowFrameReordering, value: kCFBooleanFalse)
    VTSessionSetProperty(s, key: kVTCompressionPropertyKey_MaxKeyFrameInterval, value: NSNumber(value: 300))
    VTSessionSetProperty(s, key: kVTCompressionPropertyKey_ExpectedFrameRate, value: NSNumber(value: CameraSharer.fps))
    VTSessionSetProperty(s, key: kVTCompressionPropertyKey_AverageBitRate, value: NSNumber(value: CameraSharer.bps))
    VTCompressionSessionPrepareToEncodeFrames(s)
    enc = s
    w = width
    h = height
  }

  func captureOutput(_ output: AVCaptureOutput, didOutput sb: CMSampleBuffer, from connection: AVCaptureConnection) {
    guard let px = CMSampleBufferGetImageBuffer(sb) else { return }
    preview?.push(px)
    let pw = Int32(CVPixelBufferGetWidth(px)), ph = Int32(CVPixelBufferGetHeight(px))
    if enc == nil || pw != w || ph != h { makeEncoder(pw, ph) }
    guard let e = enc else { return }
    if Date().timeIntervalSince(lastRate) >= 1 {
      lastRate = Date()
      let t = voc_share_target_bps()
      if t > 0 && t != rate {
        rate = t
        VTSessionSetProperty(e, key: kVTCompressionPropertyKey_AverageBitRate, value: NSNumber(value: t))
      }
    }
    let props: CFDictionary? = voc_share_key_requested() ? [kVTEncodeFrameOptionKey_ForceKeyFrame: kCFBooleanTrue!] as CFDictionary : nil
    let (ew, eh) = (w, h)
    VTCompressionSessionEncodeFrame(e, imageBuffer: px, presentationTimeStamp: CMSampleBufferGetPresentationTimeStamp(sb), duration: .invalid,
                                    frameProperties: props, infoFlagsOut: nil) { status, _, out in
      guard status == noErr, let out else { return }
      CameraSharer.emit(out, width: ew, height: eh)
    }
  }

  /// 编好的一帧（AVCC，长度前缀）→ Annex B（起始码），关键帧前补 SPS / PPS，交给 Rust 层
  static func emit(_ s: CMSampleBuffer, width: Int32, height: Int32) {
    let attach = CMSampleBufferGetSampleAttachmentsArray(s, createIfNecessary: false) as? [[CFString: Any]]
    let key = !((attach?.first?[kCMSampleAttachmentKey_NotSync] as? Bool) ?? false)
    let sc: [UInt8] = [0, 0, 0, 1]
    var out = Data()
    if key, let fmt = CMSampleBufferGetFormatDescription(s) {
      var count = 0
      CMVideoFormatDescriptionGetH264ParameterSetAtIndex(fmt, parameterSetIndex: 0, parameterSetPointerOut: nil, parameterSetSizeOut: nil,
                                                         parameterSetCountOut: &count, nalUnitHeaderLengthOut: nil)
      for i in 0..<count {
        var p: UnsafePointer<UInt8>?
        var n = 0
        if CMVideoFormatDescriptionGetH264ParameterSetAtIndex(fmt, parameterSetIndex: i, parameterSetPointerOut: &p, parameterSetSizeOut: &n,
                                                              parameterSetCountOut: nil, nalUnitHeaderLengthOut: nil) == noErr, let p {
          out.append(contentsOf: sc)
          out.append(p, count: n)
        }
      }
    }
    guard let block = CMSampleBufferGetDataBuffer(s) else { return }
    let total = CMBlockBufferGetDataLength(block)
    var raw = [UInt8](repeating: 0, count: total)
    guard CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: total, destination: &raw) == noErr else { return }
    var i = 0
    while i + 4 <= total {
      let len = Int(raw[i]) << 24 | Int(raw[i + 1]) << 16 | Int(raw[i + 2]) << 8 | Int(raw[i + 3])
      i += 4
      guard len > 0, i + len <= total else { break }
      out.append(contentsOf: sc)
      out.append(contentsOf: raw[i..<(i + len)])
      i += len
    }
    out.withUnsafeBytes { b in
      voc_share_push(b.bindMemory(to: UInt8.self).baseAddress, b.count, key, 0, UInt32(width), UInt32(height))
    }
  }
}

/// 弹出系统的「屏幕录制 / 直播」选择框，默认选中 VOC 的扩展
/// 聊天发图片（第 104 项）：系统相册选一张 → 按方向转正、最长边不超过 4096 → JPEG（不带拍摄位置等信息）
/// 写进临时目录的 voc-pick-*.jpg（Rust 层读完就删）
final class ImagePicker: NSObject, PHPickerViewControllerDelegate {
  static let shared = ImagePicker()
  private var done: ((Any?) -> Void)?

  func pick(_ done: @escaping (Any?) -> Void) {
    guard self.done == nil else { done(FlutterError(code: "busy", message: "busy", details: nil)); return }
    var cfg = PHPickerConfiguration()
    cfg.filter = .images
    cfg.selectionLimit = 1
    let p = PHPickerViewController(configuration: cfg)
    p.delegate = self
    let root = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first?.rootViewController
    guard let root else { done(FlutterError(code: "image", message: "no window", details: nil)); return }
    self.done = done
    var top = root
    while let next = top.presentedViewController { top = next }
    top.present(p, animated: true)
  }

  func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
    picker.dismiss(animated: true)
    let finish = done
    done = nil
    guard let item = results.first?.itemProvider, item.canLoadObject(ofClass: UIImage.self) else { finish?(nil); return }
    item.loadObject(ofClass: UIImage.self) { obj, err in
      guard let img = obj as? UIImage else {
        finish?(FlutterError(code: "image", message: err?.localizedDescription ?? "not an image", details: nil))
        return
      }
      let maxSide: CGFloat = 4096
      let s = min(1, maxSide / max(img.size.width, img.size.height))
      let size = CGSize(width: floor(img.size.width * s), height: floor(img.size.height * s))
      let fmt = UIGraphicsImageRendererFormat()
      fmt.scale = 1
      let out = UIGraphicsImageRenderer(size: size, format: fmt).image { _ in img.draw(in: CGRect(origin: .zero, size: size)) }
      guard let jpg = out.jpegData(compressionQuality: 0.85) else {
        finish?(FlutterError(code: "image", message: "encode failed", details: nil))
        return
      }
      let url = URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("voc-pick-\(Int(Date().timeIntervalSince1970 * 1000)).jpg")
      do {
        try jpg.write(to: url)
        finish?(url.path)
      } catch {
        finish?(FlutterError(code: "image", message: error.localizedDescription, details: nil))
      }
    }
  }
}

func showBroadcastPicker() {
  let picker = RPSystemBroadcastPickerView(frame: CGRect(x: 0, y: 0, width: 1, height: 1))
  picker.preferredExtension = "io.github.xymyswl.voc.broadcast"
  picker.showsMicrophoneButton = false
  picker.isHidden = true
  let window = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first
  window?.addSubview(picker)
  for v in picker.subviews {
    (v as? UIButton)?.sendActions(for: .allTouchEvents)
  }
  DispatchQueue.main.asyncAfter(deadline: .now() + 3) { picker.removeFromSuperview() }
}

/// 收 iOS 屏幕共享扩展（VocBroadcast）发来的画面：本机回环 127.0.0.1:47878，只在用户刚点过「共享屏幕」后的两分钟内接受连接。
/// 每帧：长度（4）| 关键帧（1）| 宽（2）| 高（2）| Annex B 码流；交给 Rust 层发送。回给扩展：1 = 要关键帧；2 + 4 字节 = 码率
final class BroadcastServer {
  static let port: UInt16 = 47878
  var onStart: ((Int, Int) -> Void)?
  var onStop: (() -> Void)?
  private let lock = NSLock()
  private var conn: Int32 = -1
  private var allowUntil = Date.distantPast

  func allow() {
    lock.lock()
    allowUntil = Date().addingTimeInterval(120)
    lock.unlock()
  }

  func stopCurrent() {
    lock.lock()
    let c = conn
    conn = -1
    allowUntil = .distantPast
    lock.unlock()
    if c >= 0 { shutdown(c, SHUT_RDWR) }
  }

  func start() {
    let t = Thread { [weak self] in self?.serve() }
    t.name = "voc-broadcast"
    t.start()
  }

  private func serve() {
    let s = socket(AF_INET, SOCK_STREAM, 0)
    guard s >= 0 else { return }
    var on: Int32 = 1
    setsockopt(s, SOL_SOCKET, SO_REUSEADDR, &on, socklen_t(MemoryLayout<Int32>.size))
    var addr = sockaddr_in()
    addr.sin_family = sa_family_t(AF_INET)
    addr.sin_port = BroadcastServer.port.bigEndian
    addr.sin_addr.s_addr = inet_addr("127.0.0.1")
    let ok = withUnsafePointer(to: &addr) { $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { bind(s, $0, socklen_t(MemoryLayout<sockaddr_in>.size)) } }
    guard ok == 0, listen(s, 1) == 0 else {
      close(s)
      return
    }
    while true {
      let c = accept(s, nil, nil)
      if c < 0 {
        usleep(100_000)
        continue
      }
      setsockopt(c, SOL_SOCKET, SO_NOSIGPIPE, &on, socklen_t(MemoryLayout<Int32>.size))
      lock.lock()
      let allowed = Date() < allowUntil
      if allowed { conn = c }
      lock.unlock()
      guard allowed else {
        close(c)
        continue
      }
      handle(c)
      lock.lock()
      conn = -1
      lock.unlock()
      close(c)
      DispatchQueue.main.async { self.onStop?() }
    }
  }

  private func handle(_ c: Int32) {
    var hdr = [UInt8](repeating: 0, count: 9)
    var buf = [UInt8]()
    var started = false
    var lastRate = Date.distantPast
    while true {
      guard BroadcastServer.readFull(c, &hdr, 9) else { return }
      let n = Int(hdr[0]) << 24 | Int(hdr[1]) << 16 | Int(hdr[2]) << 8 | Int(hdr[3])
      let key = hdr[4] != 0
      let w = Int(hdr[5]) << 8 | Int(hdr[6])
      let h = Int(hdr[7]) << 8 | Int(hdr[8])
      guard n > 0, n < 16 << 20 else { return }
      if buf.count < n { buf = [UInt8](repeating: 0, count: n) }
      guard BroadcastServer.readFull(c, &buf, n) else { return }
      if hdr[4] == 2 {
        // App 的声音（第 106 项）：宽 = 采样率，高 = 声道数，16 位小端交错样本
        buf.withUnsafeBytes { p in
          if let base = p.bindMemory(to: Int16.self).baseAddress { voc_share_audio_push(base, n / 2, UInt32(h), UInt32(w)) }
        }
        continue
      }
      if !started {
        started = true
        DispatchQueue.main.async { self.onStart?(w, h) }
      }
      buf.withUnsafeBufferPointer { voc_share_push($0.baseAddress, n, key, 0, UInt32(w), UInt32(h)) }
      if voc_share_key_requested() { _ = BroadcastServer.writeFull(c, [1]) }
      if Date().timeIntervalSince(lastRate) >= 1 {
        lastRate = Date()
        let t = voc_share_target_bps()
        if t > 0 { _ = BroadcastServer.writeFull(c, [2, UInt8(t >> 24), UInt8(t >> 16 & 0xFF), UInt8(t >> 8 & 0xFF), UInt8(t & 0xFF)]) }
      }
    }
  }

  static func readFull(_ fd: Int32, _ buf: inout [UInt8], _ count: Int) -> Bool {
    var off = 0
    while off < count {
      let n = buf.withUnsafeMutableBytes { read(fd, $0.baseAddress! + off, count - off) }
      if n <= 0 { return false }
      off += n
    }
    return true
  }

  static func writeFull(_ fd: Int32, _ data: [UInt8]) -> Bool {
    var off = 0
    while off < data.count {
      let n = data.withUnsafeBytes { write(fd, $0.baseAddress! + off, data.count - off) }
      if n <= 0 { return false }
      off += n
    }
    return true
  }
}
