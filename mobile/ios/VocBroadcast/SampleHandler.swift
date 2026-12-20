import Darwin
import ReplayKit
import VideoToolbox

/// VOC 的 iOS 屏幕共享（第 100 项）：系统只允许用 ReplayKit「广播上传扩展」录屏，它是单独的小进程（内存上限约 50 MB）。
/// 这里把屏幕画面用 VideoToolbox 硬件编码成 H.264，经本机回环连接（127.0.0.1:47878）交给 VOC 主程序，
/// 由主程序的 Rust 层加密、发给观看者。主程序发回来的：1 = 要关键帧；2 + 4 字节 = 码率（bps）。
/// 发过去的每一帧：长度（4 字节）| 关键帧（1）| 宽（2）| 高（2）| Annex B 码流（大端）。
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
    guard type == .video, fd >= 0, let px = CMSampleBufferGetImageBuffer(sb) else { return }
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
