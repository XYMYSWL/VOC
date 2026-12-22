import AVFoundation
import CoreMedia
import Darwin
import ImageIO
import ReplayKit
import VideoToolbox

/// VOC 的 iOS 屏幕共享（第 100 项）：系统只允许用 ReplayKit「广播上传扩展」录屏，它是单独的小进程（内存上限约 50 MB）。
/// 这里把屏幕画面用 VideoToolbox 硬件编码成 H.264，经本机回环连接（127.0.0.1:47878）交给 VOC 主程序，
/// 由主程序的 Rust 层加密、发给观看者。主程序发回来的：1 = 要关键帧；2 + 4 字节 = 码率（bps）。
/// 发过去的每一帧：长度（4 字节）| 关键帧（1）| 宽（2）| 高（2）| Annex B 码流（大端）。
/// 第 106 项起也发 App 的声音：类型字节 = 2，宽 = 采样率，高 = 声道数，内容是 16 位小端交错样本；
/// 手机横着时录屏给的画面还是竖的（带方向标记），这里转正再编码，观看的人看到的是横的。
class SampleHandler: RPBroadcastSampleHandler {
  private static let port: UInt16 = 47878
  private var fd: Int32 = -1
  private var enc: VTCompressionSession?
  private var w: Int32 = 0
  private var h: Int32 = 0
  private let lock = NSLock()
  private var forceKey = true
  private var pendingRate: UInt32 = 0
  private let sendQ = DispatchQueue(label: "voc.broadcast.send")
  /// 转正用的 VTPixelRotationSession（iOS 16 起；更早的系统不转）
  private var rotator: AnyObject?

  override func broadcastStarted(withSetupInfo setupInfo: [String: NSObject]?) {
    fd = SampleHandler.connectLocal()
    if fd < 0 {
      finish("请先打开 VOC、进入语音频道再共享屏幕。Open VOC and join a voice channel first.")
      return
    }
    let rfd = fd
    Thread { [weak self] in
      var b = [UInt8](repeating: 0, count: 5)
      while true {
        let n = read(rfd, &b, 1)
        if n <= 0 { break }
        if b[0] == 1 {
          self?.setKey()
        } else if b[0] == 2, SampleHandler.readFull(rfd, &b, 4) {
          let bps = UInt32(b[0]) << 24 | UInt32(b[1]) << 16 | UInt32(b[2]) << 8 | UInt32(b[3])
          self?.setRate(bps)
        }
      }
    }.start()
  }

  override func broadcastFinished() {
    if fd >= 0 { close(fd) }
    fd = -1
    if let e = enc { VTCompressionSessionInvalidate(e) }
    enc = nil
  }

  private func finish(_ text: String) {
    finishBroadcastWithError(NSError(domain: "VOC", code: 1, userInfo: [NSLocalizedDescriptionKey: text]))
  }

  private func setKey() {
    lock.lock()
    forceKey = true
    lock.unlock()
  }

  private func setRate(_ bps: UInt32) {
    lock.lock()
    pendingRate = bps
    lock.unlock()
  }

  override func processSampleBuffer(_ sb: CMSampleBuffer, with type: RPSampleBufferType) {
    if type == .audioApp {
      sendAudio(sb)
      return
    }
    guard type == .video, fd >= 0, var px = CMSampleBufferGetImageBuffer(sb) else { return }
    // 方向标记（和 WebRTC / Jitsi / LiveKit 的处理一样）：left = 顺时针转 90°，right = 逆时针转 90°，down = 180°
    if #available(iOS 16.0, *),
       let n = CMGetAttachment(sb, key: RPVideoSampleOrientationKey as CFString, attachmentModeOut: nil) as? NSNumber,
       let o = CGImagePropertyOrientation(rawValue: n.uint32Value), o != .up {
      let angle: CFString? = o == .left ? kVTRotation_CW90 : o == .right ? kVTRotation_CCW90 : o == .down ? kVTRotation_180 : nil
      if let angle {
        var r = rotator as? Rotator
        if r == nil || !r!.fits(px, angle) {
          r = Rotator(px, angle)
          rotator = r
        }
        if let out = r?.rotate(px) { px = out }
      }
    }
    let pw = Int32(CVPixelBufferGetWidth(px)) & ~1, ph = Int32(CVPixelBufferGetHeight(px)) & ~1
    if enc == nil || pw != w || ph != h { makeEncoder(pw, ph) }
    guard let e = enc else { return }
    lock.lock()
    let key = forceKey
    forceKey = false
    let rate = pendingRate
    pendingRate = 0
    lock.unlock()
    if rate > 0 { VTSessionSetProperty(e, key: kVTCompressionPropertyKey_AverageBitRate, value: NSNumber(value: rate)) }
    let props: CFDictionary? = key ? [kVTEncodeFrameOptionKey_ForceKeyFrame: kCFBooleanTrue!] as CFDictionary : nil
    let (ew, eh) = (w, h)
    VTCompressionSessionEncodeFrame(e, imageBuffer: px, presentationTimeStamp: CMSampleBufferGetPresentationTimeStamp(sb), duration: .invalid,
                                    frameProperties: props, infoFlagsOut: nil) { [weak self] status, _, out in
      guard status == noErr, let out, let self else { return }
      self.emit(out, width: ew, height: eh)
    }
  }

  /// App 的声音（第 106 项）：不管系统给的是什么格式，转成 16 位小端交错（最多 2 个声道）发给主程序
  private func sendAudio(_ sb: CMSampleBuffer) {
    guard fd >= 0, let fmt = CMSampleBufferGetFormatDescription(sb),
          let asbd = CMAudioFormatDescriptionGetStreamBasicDescription(fmt)?.pointee else { return }
    let frames = CMSampleBufferGetNumSamples(sb)
    let ch = Int(asbd.mChannelsPerFrame)
    let rate = Int(asbd.mSampleRate)
    let flags = asbd.mFormatFlags
    let isFloat = flags & kAudioFormatFlagIsFloat != 0
    let bigEndian = flags & kAudioFormatFlagIsBigEndian != 0
    let planar = flags & kAudioFormatFlagIsNonInterleaved != 0
    let bits = Int(asbd.mBitsPerChannel)
    guard frames > 0, ch > 0, rate > 0, rate < 65_536, (isFloat && bits == 32) || (!isFloat && bits == 16) else { return }
    var need = 0
    CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(sb, bufferListSizeNeededOut: &need, bufferListOut: nil, bufferListSize: 0,
                                                            blockBufferAllocator: nil, blockBufferMemoryAllocator: nil, flags: 0, blockBufferOut: nil)
    guard need > 0 else { return }
    let raw = UnsafeMutableRawPointer.allocate(byteCount: need, alignment: 16)
    defer { raw.deallocate() }
    let ablp = raw.bindMemory(to: AudioBufferList.self, capacity: 1)
    var block: CMBlockBuffer?
    guard CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(sb, bufferListSizeNeededOut: nil, bufferListOut: ablp, bufferListSize: need,
                                                                  blockBufferAllocator: nil, blockBufferMemoryAllocator: nil,
                                                                  flags: kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment,
                                                                  blockBufferOut: &block) == noErr else { return }
    // list 里的指针指着 block 的内存：读完之前不能让它提前释放
    defer { withExtendedLifetime(block) {} }
    let list = UnsafeMutableAudioBufferListPointer(ablp)
    let outCh = min(ch, 2)
    let bytes = bits / 8
    // 每个声道的数据在哪个缓冲区、隔几个样本：交错 = 一个缓冲区，平面 = 每个声道一个
    guard list.count >= (planar ? outCh : 1) else { return }
    for c in 0..<outCh {
      let b = list[planar ? c : 0]
      let per = planar ? 1 : ch
      guard b.mData != nil, Int(b.mDataByteSize) >= frames * per * bytes else { return }
    }
    var out = [UInt8](repeating: 0, count: frames * outCh * 2)
    for c in 0..<outCh {
      let b = list[planar ? c : 0]
      let stride = planar ? 1 : ch
      let off = planar ? 0 : c
      let d = b.mData!
      for i in 0..<frames {
        let idx = i * stride + off
        let v: Int16
        if isFloat {
          var f = d.load(fromByteOffset: idx * 4, as: UInt32.self)
          if bigEndian { f = UInt32(bigEndian: f) }
          let x = max(-1, min(1, Float(bitPattern: f)))
          v = Int16(x * 32767)
        } else {
          var u = d.load(fromByteOffset: idx * 2, as: UInt16.self)
          if bigEndian { u = UInt16(bigEndian: u) }
          v = Int16(bitPattern: u)
        }
        let u = UInt16(bitPattern: v)
        let o = (i * outCh + c) * 2
        out[o] = UInt8(u & 0xFF)
        out[o + 1] = UInt8(u >> 8)
      }
    }
    let n = UInt32(out.count)
    var frame: [UInt8] = [UInt8(n >> 24), UInt8(n >> 16 & 0xFF), UInt8(n >> 8 & 0xFF), UInt8(n & 0xFF), 2,
                          UInt8(rate >> 8 & 0xFF), UInt8(rate & 0xFF), 0, UInt8(outCh)]
    frame += out
    let sfd = fd
    sendQ.async { _ = SampleHandler.writeFull(sfd, frame) }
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
    VTSessionSetProperty(s, key: kVTCompressionPropertyKey_ExpectedFrameRate, value: NSNumber(value: 30))
    VTSessionSetProperty(s, key: kVTCompressionPropertyKey_AverageBitRate, value: NSNumber(value: 4_000_000))
    VTCompressionSessionPrepareToEncodeFrames(s)
    enc = s
    w = width
    h = height
    setKey()
  }

  /// AVCC → Annex B（关键帧前补 SPS / PPS），加上帧头发给主程序
  private func emit(_ s: CMSampleBuffer, width: Int32, height: Int32) {
    let attach = CMSampleBufferGetSampleAttachmentsArray(s, createIfNecessary: false) as? [[CFString: Any]]
    let key = !((attach?.first?[kCMSampleAttachmentKey_NotSync] as? Bool) ?? false)
    let sc: [UInt8] = [0, 0, 0, 1]
    var body = [UInt8]()
    if key, let fmt = CMSampleBufferGetFormatDescription(s) {
      var count = 0
      CMVideoFormatDescriptionGetH264ParameterSetAtIndex(fmt, parameterSetIndex: 0, parameterSetPointerOut: nil, parameterSetSizeOut: nil,
                                                         parameterSetCountOut: &count, nalUnitHeaderLengthOut: nil)
      for i in 0..<count {
        var p: UnsafePointer<UInt8>?
        var n = 0
        if CMVideoFormatDescriptionGetH264ParameterSetAtIndex(fmt, parameterSetIndex: i, parameterSetPointerOut: &p, parameterSetSizeOut: &n,
                                                              parameterSetCountOut: nil, nalUnitHeaderLengthOut: nil) == noErr, let p {
          body += sc
          body += UnsafeBufferPointer(start: p, count: n)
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
      body += sc
      body += raw[i..<(i + len)]
      i += len
    }
    let n = UInt32(body.count)
    var frame: [UInt8] = [UInt8(n >> 24), UInt8(n >> 16 & 0xFF), UInt8(n >> 8 & 0xFF), UInt8(n & 0xFF), key ? 1 : 0,
                          UInt8(width >> 8 & 0xFF), UInt8(width & 0xFF), UInt8(height >> 8 & 0xFF), UInt8(height & 0xFF)]
    frame += body
    let sfd = fd
    sendQ.async { [weak self] in
      if !SampleHandler.writeFull(sfd, frame) {
        self?.finish("VOC 停止了共享。VOC stopped sharing.")
      }
    }
  }

  static func connectLocal() -> Int32 {
    let s = socket(AF_INET, SOCK_STREAM, 0)
    guard s >= 0 else { return -1 }
    var on: Int32 = 1
    setsockopt(s, SOL_SOCKET, SO_NOSIGPIPE, &on, socklen_t(MemoryLayout<Int32>.size))
    var addr = sockaddr_in()
    addr.sin_family = sa_family_t(AF_INET)
    addr.sin_port = port.bigEndian
    addr.sin_addr.s_addr = inet_addr("127.0.0.1")
    let r = withUnsafePointer(to: &addr) { $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { connect(s, $0, socklen_t(MemoryLayout<sockaddr_in>.size)) } }
    if r != 0 {
      close(s)
      return -1
    }
    return s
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

  static func readFull(_ fd: Int32, _ buf: inout [UInt8], _ count: Int) -> Bool {
    var off = 0
    while off < count {
      let n = buf.withUnsafeMutableBytes { read(fd, $0.baseAddress! + off, count - off) }
      if n <= 0 { return false }
      off += n
    }
    return true
  }
}

/// 把录屏的画面转正（第 106 项，iOS 16 起有 VTPixelRotationSession）；尺寸 / 格式 / 角度变了就重建
@available(iOS 16.0, *)
final class Rotator {
  private let session: VTPixelRotationSession
  private let pool: CVPixelBufferPool
  private let key: String

  private static func key(_ px: CVPixelBuffer, _ angle: CFString) -> String {
    "\(CVPixelBufferGetWidth(px))x\(CVPixelBufferGetHeight(px))-\(CVPixelBufferGetPixelFormatType(px))-\(angle)"
  }

  init?(_ px: CVPixelBuffer, _ angle: CFString) {
    var made: VTPixelRotationSession?
    guard VTPixelRotationSessionCreate(nil, &made) == noErr, let s = made else { return nil }
    VTSessionSetProperty(s, key: kVTPixelRotationPropertyKey_Rotation, value: angle)
    let w = CVPixelBufferGetWidth(px), h = CVPixelBufferGetHeight(px)
    let swap = (angle as String) != (kVTRotation_180 as String)
    let attrs: [CFString: Any] = [
      kCVPixelBufferPixelFormatTypeKey: CVPixelBufferGetPixelFormatType(px),
      kCVPixelBufferWidthKey: swap ? h : w,
      kCVPixelBufferHeightKey: swap ? w : h,
      kCVPixelBufferIOSurfacePropertiesKey: [String: Any](),
    ]
    var madePool: CVPixelBufferPool?
    guard CVPixelBufferPoolCreate(nil, [kCVPixelBufferPoolMinimumBufferCountKey: 2] as CFDictionary, attrs as CFDictionary, &madePool) == kCVReturnSuccess,
          let p = madePool else {
      VTPixelRotationSessionInvalidate(s)
      return nil
    }
    session = s
    pool = p
    key = Rotator.key(px, angle)
  }

  deinit { VTPixelRotationSessionInvalidate(session) }

  func fits(_ px: CVPixelBuffer, _ angle: CFString) -> Bool { Rotator.key(px, angle) == key }

  func rotate(_ px: CVPixelBuffer) -> CVPixelBuffer? {
    var made: CVPixelBuffer?
    guard CVPixelBufferPoolCreatePixelBuffer(nil, pool, &made) == kCVReturnSuccess, let out = made,
          VTPixelRotationSessionRotateImage(session, px, out) == noErr else { return nil }
    return out
  }
}
