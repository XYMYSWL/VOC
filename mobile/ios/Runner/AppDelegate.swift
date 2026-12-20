import AVFoundation
import Flutter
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

  init(textures: FlutterTextureRegistry, channel: FlutterMethodChannel) {
    self.textures = textures
    self.channel = channel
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
      if on {
        try? s.setCategory(.playAndRecord, mode: .voiceChat, options: [.defaultToSpeaker, .allowBluetooth, .allowBluetoothA2DP])
        try? s.setActive(true)
      } else {
        camera?.stop()
        camera = nil
        try? s.setActive(false, options: .notifyOthersOnDeactivation)
      }
      result(nil)
    case "speaker":
      let on = args["on"] as? Bool ?? true
      try? AVAudioSession.sharedInstance().overrideOutputAudioPort(on ? .speaker : .none)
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
          do {
            try c.start(front: front)
            self.camera = c
            result(["width": 720, "height": 1280, "fps": CameraSharer.fps, "bps": CameraSharer.bps, "camera": true])
          } catch {
            result(FlutterError(code: "camera", message: "\(error)", details: nil))
          }
        }
      }
    case "shareStop":
      camera?.stop()
      camera = nil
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
    guard cid == 0 || cid == 1 else { return } // AV1 不支持（共享者不会按 AV1 发给我们）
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
      guard VTDecompressionSessionCreate(allocator: kCFAllocatorDefault, formatDescription: fmt, decoderSpecification: nil,
                                         imageBufferAttributes: attrs as CFDictionary, outputCallback: nil, decompressionSessionOut: &s) == noErr,
            let s else {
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
        voc_video_failed(self.peer)
        return
      }
      self.publish(image)
    }
    if st != noErr {
      // 会话坏了（例如切到后台后回来）：下一帧重建，要关键帧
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
final class CameraSharer: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate {
  static let fps = 30
  static let bps = 2_500_000
  private let session = AVCaptureSession()
  private let queue = DispatchQueue(label: "voc.camera")
  private var enc: VTCompressionSession?
  private var w: Int32 = 0
  private var h: Int32 = 0
  private var lastRate = Date.distantPast
  private var rate: UInt32 = 0

  func start(front: Bool) throws {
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
    out.videoSettings = [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange]
    out.alwaysDiscardsLateVideoFrames = true
    out.setSampleBufferDelegate(self, queue: queue)
    guard session.canAddOutput(out) else { throw NSError(domain: "voc", code: 3, userInfo: [NSLocalizedDescriptionKey: "camera output"]) }
    session.addOutput(out)
    // 竖着出画面（观看的人看到的方向和手机上一样）
    if let c = out.connection(with: .video) {
      if #available(iOS 17.0, *) {
        if c.isVideoRotationAngleSupported(90) { c.videoRotationAngle = 90 }
      } else if c.isVideoOrientationSupported {
        c.videoOrientation = .portrait
      }
    }
    session.commitConfiguration()
    queue.async { self.session.startRunning() }
  }

  func stop() {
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
