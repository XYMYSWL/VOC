// VOC 手机版和 Rust 层（libvoc_mobile）之间的桥（第 100 项）。
// Rust 在自己的线程里跑登录、语音、加密；这里每 100 ms 取一次状态快照，界面据此重画。
import 'dart:async';
import 'dart:convert';
import 'dart:ffi' hide Size;
import 'dart:io';
import 'dart:math' show max;

import 'package:ffi/ffi.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

typedef _InitC = Int32 Function(Pointer<Utf8>, Pointer<Utf8>);
typedef _InitD = int Function(Pointer<Utf8>, Pointer<Utf8>);
typedef _CmdC = Pointer<Utf8> Function(Pointer<Utf8>);
typedef _PollC = Pointer<Utf8> Function(Uint64);
typedef _PollD = Pointer<Utf8> Function(int);
typedef _LiveC = Pointer<Utf8> Function();
typedef _FreeC = Void Function(Pointer<Utf8>);
typedef _FreeD = void Function(Pointer<Utf8>);

class Member {
  Member(Map<String, dynamic> j)
      : _j = j,
        id = j['id'] as int,
        name = j['name'] as String,
        channel = j['channel'] as int?,
        muted = j['muted'] as bool,
        deafened = j['deafened'] as bool,
        sharing = j['sharing'] as bool,
        camera = (j['camera'] as bool?) ?? false,
        music = j['music'] as String?,
        changed = (j['changed'] as bool?) ?? false,
        safety = j['safety'] as String?,
        route = j['route'] == null ? null : Route(j['route'] as Map<String, dynamic>);
  final Map<String, dynamic> _j;
  final int id;
  final String name;
  final int? channel;
  final bool muted, deafened, sharing, camera;
  final String? music;

  /// 加密身份变了、暂停了加密通信，要核对安全码后信任（第 103 项）
  final bool changed;

  /// 对方的安全码
  final String? safety;

  /// 和他的线路（同频道才有，第 104 项）
  final Route? route;

  /// 资料（第 104 项）：0 在线 / 1 离开 / 2 勿扰，自定义状态文字，名字颜色编号，称号，头像指纹
  late final int status = (_j['status'] as int?) ?? 0;
  late final String? statusText = _j['status_text'] as String?;
  late final int? color = _j['color'] as int?;

  /// 字母头像用第几种底色（同一个频道里尽量不重复，引擎分好的）
  late final int? hue = _j['hue'] as int?;
  late final String? title = _j['title'] as String?;
  late final String? avatar = _j['avatar'] as String?;

  /// 我给他调的音量（0～2）：说话、共享的声音、他放的伴奏（第 109 项）
  late final List<double> volumes = ((_j['vol'] as List?) ?? const [1, 1, 1]).map((e) => (e as num).toDouble()).toList();
}

/// 线路：现在走的（direct / via / punching / server）和我手动选的（auto / direct / server）
class Route {
  Route(Map<String, dynamic> j)
      : now = j['now'] as String,
        ms = (j['ms'] as num?)?.toInt() ?? 0,
        via = j['via'] as String?,
        voice = j['voice'] as String,
        video = j['video'] as String,
        hideIp = (j['hide_ip'] as bool?) ?? false;
  final String now, voice, video;
  final int ms;
  final String? via;
  final bool hideIp;
}

class Channel {
  Channel(Map<String, dynamic> j)
      : id = j['id'] as int,
        name = j['name'] as String,
        commander = j['commander'] as int?;
  final int id;
  final String name;
  final int? commander;
}

class ChatLine {
  ChatLine(Map<String, dynamic> j)
      : system = j['kind'] == 'system',
        isImage = j['kind'] == 'image',
        from = j['from'] as String,
        fromId = j['from_id'] as int,
        text = j['text'] as String,
        ts = j['ts'] as int,
        mine = j['mine'] as bool,
        edited = j['edited'] as bool,
        key = (j['key'] as List?)?.map((e) => e as int).toList(),
        replyName = (j['reply'] as Map?)?['name'] as String?,
        replyText = (j['reply'] as Map?)?['text'] as String?,
        reactions = ((j['reactions'] as List?) ?? []).map((r) => (r[0] as String, (r[1] as List).map((e) => e as int).toList())).toList(),
        poll = j['poll'] == null ? null : Poll(j['poll'] as Map<String, dynamic>),
        image = j['image'] == null ? null : ImageInfo(j['image'] as Map<String, dynamic>);
  final bool system, isImage, mine, edited;
  final String from, text;
  final int fromId, ts;

  /// [发送者, 编号]：回复 / 编辑 / 撤回 / 回应 / 投票 / 取图片用（旧版本发来的没有）
  final List<int>? key;
  final String? replyName, replyText;
  final List<(String, List<int>)> reactions;
  final Poll? poll;
  final ImageInfo? image;
}

/// 投票：每个人（编号）投了哪几项
class Poll {
  Poll(Map<String, dynamic> j)
      : question = j['question'] as String,
        options = (j['options'] as List).map((e) => e as String).toList(),
        multi = j['multi'] as bool,
        closed = j['closed'] as bool,
        votes = (j['votes'] as Map).map((k, v) => MapEntry(int.parse(k as String), (v as List).map((e) => e as int).toList()));
  final String question;
  final List<String> options;
  final bool multi, closed;
  final Map<int, List<int>> votes;

  int count(int option) => votes.values.where((v) => v.contains(option)).length;
}

/// 图片：receiving / sending / ready / failed
class ImageInfo {
  ImageInfo(Map<String, dynamic> j)
      : state = j['state'] as String,
        got = j['got'] as int,
        total = j['total'] as int,
        width = j['width'] as int,
        height = j['height'] as int,
        error = j['error'] as String?;
  final String state;
  final int got, total, width, height;
  final String? error;
}

class DmThread {
  DmThread(Map<String, dynamic> j)
      : peer = j['peer'] as int,
        name = j['name'] as String,
        unread = j['unread'] as int,
        lines = (j['lines'] as List).map((e) => ChatLine(e as Map<String, dynamic>)).toList();
  final int peer, unread;
  final String name;
  final List<ChatLine> lines;
}

class Voc extends ChangeNotifier {
  static const _ch = MethodChannel('voc/native');

  late final _InitD _init;
  late final _CmdC _cmd;
  late final _PollD _poll;
  late final _LiveC _live;
  late final _FreeD _free;
  bool ready = false;

  int _v = 0;
  Map<String, dynamic> _s = {};
  Set<int> speaking = {};
  bool meTalking = false;

  /// 闭着麦在说话（第 110-C-6 条）
  bool mutedTalk = false;

  /// 麦克风实时电平和「算在说话」的那条线（dBFS，设置里的电平条用，第 109 项）
  final ValueNotifier<(double, double)> level = ValueNotifier((-90, -45));
  bool _voiceOn = false;

  /// login / connecting / main / reconnecting
  String get screen => (_s['screen'] as String?) ?? 'login';

  /// 在服务器里（断线重连时也算：界面照旧显示断线前的样子，只在上面提示，第 110-C-15 条）
  bool get inside => screen == 'main' || screen == 'reconnecting';
  bool get lost => screen == 'reconnecting';

  /// 第 110 项：第几套主题；0 跟系统 / 1 浅色 / 2 深色
  int get theme => (_s['theme'] as int?) ?? 2;
  int get mode => (_s['mode'] as int?) ?? 0;
  String get version => (_s['version'] as String?) ?? '';
  String? get error => _s['error'] as String?;
  List? get alreadyOnline => _s['already_online'] as List?;
  String get savedServer => (_s['saved_server'] as String?) ?? '';
  String get savedName => (_s['saved_name'] as String?) ?? '';
  bool get hasCode => (_s['has_code'] as bool?) ?? false;
  bool get ptt => (_s['ptt'] as bool?) ?? false;
  String get serverName => (_s['server_name'] as String?) ?? '';
  int get me => (_s['me'] as int?) ?? 0;
  bool get muted => (_s['muted'] as bool?) ?? false;
  bool get deafened => (_s['deafened'] as bool?) ?? false;
  String? get audioError => _s['audio_error'] as String?;

  /// 设置没保存成功的原因（第 108-3 项）
  String? get saveError => _s['save_error'] as String?;
  String get reconnectReason => (_s['reconnect_reason'] as String?) ?? '';

  // 每份状态只解一次，界面一帧里要取很多次
  final Map<String, List<Object>> _lists = {};
  List<T> _list<T extends Object>(String key, T Function(Map<String, dynamic>) make) =>
      (_lists[key] ??= ((_s[key] as List?) ?? []).map((e) => make(e as Map<String, dynamic>)).toList()) as List<T>;
  List<Channel> get channels => _list('channels', Channel.new);
  List<Member> get users => _list('users', Member.new);

  /// 大家（服务器上所有人都看得到）、本频道（第 110-C-16 条）、私聊
  List<ChatLine> get chat => _list('chat', ChatLine.new);
  List<ChatLine> get room => _list('room', ChatLine.new);
  List<DmThread> get dms => _list('dms', DmThread.new);
  int get unreadAll => (_s['unread_all'] as int?) ?? 0;
  int get unreadRoom => (_s['unread_room'] as int?) ?? 0;
  int get unread => unreadAll + unreadRoom + dms.fold(0, (a, d) => a + d.unread);

  Member? user(int id) => users.where((u) => u.id == id).firstOrNull;

  Member? get myself => user(me);
  int? get myChannel => myself?.channel;
  Channel? get myRoom => channels.where((c) => c.id == myChannel).firstOrNull;

  /// 在某个频道里的人
  List<Member> inChannel(int? id) => id == null ? const [] : users.where((u) => u.channel == id).toList();

  bool isSpeaking(Member u) => !u.muted && (u.id == me ? meTalking : speaking.contains(u.id));

  /// 我在看的人
  List<int> get watching => ((_s['watching'] as List?) ?? []).map((e) => e as int).toList();

  /// 看画面时屏幕不自动熄灭（第 105 项）
  Future<void> keepAwake(bool on) async {
    try {
      await _ch.invokeMethod('keepAwake', {'on': on});
    } catch (_) {}
  }

  /// 看某人共享的诊断（第 105 项）：收包、交给解码器、解出、错误
  Map<String, dynamic>? watchDiag(int peer) => (_s['watch_diag'] as Map?)?['$peer'] as Map<String, dynamic>?;

  /// 我在共享：screen / camera，没在共享为 null
  String? get myShare => _s['my_share'] as String?;

  /// 我的安全码（第 103 项）
  String get mySafety => (_s['my_safety'] as String?) ?? '';

  // ---- 第 104 项：聊天图片、头像（只在内存里，退出登录就没了） ----
  final Map<String, Uint8List> _images = {};
  final Map<int, (String, Uint8List)> _avatars = {};

  /// 收好的（或自己发的）图片
  Uint8List? imageOf(List<int> key) {
    final k = '${key[0]}:${key[1]}';
    final c = _images[k];
    if (c != null) return c;
    final b = _bytes({'op': 'image', 'key': key});
    return b == null ? null : _images[k] = b;
  }

  /// 取一份数据（图片、头像）。画界面的时候会调：不顺便刷新状态（不然是在画的过程中又要求重画），
  /// 数据坏了就当没有。引擎给的 base64 不带末尾的「=」，Dart 要有才肯解——0.7.2 没补，
  /// 三张图里有两张一显示就报错，界面越来越卡直到「未响应」（第 112 项）
  Uint8List? _bytes(Map<String, dynamic> op) {
    final b64 = cmdRaw(op, poll: false)['b64'] as String?;
    if (b64 == null) return null;
    try {
      return base64Decode(b64.padRight((b64.length + 3) ~/ 4 * 4, '='));
    } on FormatException {
      return null;
    }
  }

  /// 某人的头像（指纹变了才重新取）
  Uint8List? avatarOf(Member u) {
    final fp = u.avatar;
    if (fp == null) return null;
    final c = _avatars[u.id];
    if (c != null && c.$1 == fp) return c.$2;
    final b = _bytes({'op': 'avatar', 'user': u.id});
    if (b != null) _avatars[u.id] = (fp, b);
    return b;
  }

  /// 选一张图：原生那边转成 JPEG（去掉位置等信息）放进缓存目录，返回路径；取消返回 null
  Future<String?> pickImage() async {
    try {
      return await _ch.invokeMethod<String>('pickImage');
    } on PlatformException catch (e) {
      throw e.message ?? e.code;
    }
  }

  void clearMedia() {
    _images.clear();
    _avatars.clear();
  }

  /// P2P 直连、帮队友中转、共享只走 P2P（第 104 项）
  bool get p2p => (_s['p2p'] as bool?) ?? true;
  bool get relay => (_s['relay'] as bool?) ?? false;
  String get savedLang => (_s['lang'] as String?) ?? '';
  bool get speakerOn => (_s['speaker'] as bool?) ?? true;
  bool get denoise => (_s['denoise'] as bool?) ?? true;
  bool get vadAuto => (_s['vad_auto'] as bool?) ?? true;
  double get vadDb => (_s['vad_db'] as num?)?.toDouble() ?? -45;
  bool get shareP2pOnly => (_s['share_p2p_only'] as bool?) ?? false;

  /// 看的画面的尺寸（解码器报上来的）
  final Map<int, Size> videoSizes = {};

  /// 摄像头、看别人的画面：Android 和 iOS 都有
  bool get canVideo => defaultTargetPlatform == TargetPlatform.android || defaultTargetPlatform == TargetPlatform.iOS;

  /// 共享屏幕：Android 用系统录屏；iOS 用 ReplayKit 扩展（弹系统的「屏幕录制」框）
  bool get canShareScreen => canVideo;

  /// 启动 Rust 层。lang：zh / en / ja
  Future<void> start(String lang) async {
    final dir = await _ch.invokeMethod<String>('init') ?? '';
    _ch.setMethodCallHandler(_fromNative);
    final lib = Platform.isAndroid ? DynamicLibrary.open('libvoc_mobile.so') : DynamicLibrary.process();
    _init = lib.lookupFunction<_InitC, _InitD>('voc_init');
    _cmd = lib.lookupFunction<_CmdC, _CmdC>('voc_cmd');
    _poll = lib.lookupFunction<_PollC, _PollD>('voc_poll');
    _live = lib.lookupFunction<_LiveC, _LiveC>('voc_live');
    _free = lib.lookupFunction<_FreeC, _FreeD>('voc_free');
    final d = dir.toNativeUtf8(), l = lang.toNativeUtf8();
    _init(d, l);
    malloc.free(d);
    malloc.free(l);
    ready = true;
    if (canVideo) {
      final dec = await _ch.invokeListMethod<String>('decoders') ?? ['h264'];
      cmd('decoders', {'list': dec});
    }
    _pollState();
    Timer.periodic(const Duration(milliseconds: 100), (_) => _pollState());
    Timer.periodic(const Duration(milliseconds: 150), (_) => _pollLive());
  }

  String? _take(Pointer<Utf8> p) {
    if (p == nullptr) return null;
    final s = p.toDartString();
    _free(p);
    return s;
  }

  void _pollState() {
    if (!ready) return;
    final s = _take(_poll(_v));
    if (s == null) return;
    _s = jsonDecode(s) as Map<String, dynamic>;
    _lists.clear();
    _v = _s['v'] as int;
    _syncVoiceService();
    _syncWatch();
    syncShare();
    notifyListeners();
  }

  /// 界面测试用：直接放一份状态进来（不连 Rust 层），记下界面发了哪些操作
  @visibleForTesting
  void fake(Map<String, dynamic> state, {Set<int> speaking = const {}, bool meTalking = false, bool mutedTalk = false}) {
    _s = jsonDecode(jsonEncode(state)) as Map<String, dynamic>; // 和引擎给的一样，走一遍 JSON
    _lists.clear();
    this.speaking = speaking;
    this.meTalking = meTalking;
    this.mutedTalk = mutedTalk;
    notifyListeners();
  }

  @visibleForTesting
  final List<Map<String, dynamic>> sent = [];

  /// 界面测试用：某个操作引擎回什么（图片、头像的数据）
  @visibleForTesting
  Map<String, dynamic>? Function(Map<String, dynamic> op)? fakeReply;

  void _pollLive() {
    final s = _take(_live());
    if (s == null) return;
    final j = jsonDecode(s) as Map<String, dynamic>;
    final sp = (j['speaking'] as List).map((e) => e as int).toSet();
    final talking = j['me_talking'] as bool;
    double db(String k, double or) => (((j[k] as num?)?.toDouble() ?? or) * 2).round() / 2; // 取到 0.5 dB，没变化就不重画
    level.value = (max(db('level_db', -80), -80), db('line_db', -45));
    final hint = (j['muted_talk'] as bool?) ?? false;
    if (!setEquals(sp, speaking) || talking != meTalking || hint != mutedTalk) {
      speaking = sp;
      meTalking = talking;
      mutedTalk = hint;
      notifyListeners();
    }
  }

  /// 发操作；返回 null = 成功，否则是错误说明
  Map<String, dynamic> cmdRaw(Map<String, dynamic> c, {bool poll = true}) {
    if (!ready) {
      sent.add(c);
      return fakeReply?.call(c) ?? {'ok': true};
    }
    final p = jsonEncode(c).toNativeUtf8();
    final r = _take(_cmd(p));
    malloc.free(p);
    final j = jsonDecode(r ?? '{"error":"?"}') as Map<String, dynamic>;
    if (poll) _pollState();
    return j;
  }

  String? cmd(String op, [Map<String, dynamic> args = const {}]) => cmdRaw({'op': op, ...args})['error'] as String?;

  /// 进频道前要麦克风权限
  Future<bool> requestMic() async => await _ch.invokeMethod<bool>('requestMic') ?? false;

  /// 外放 / 听筒：记住，并马上切换（不在语音里时下次进频道生效）
  Future<void> setSpeaker(bool on) async {
    cmd('speaker', {'on': on});
    await _ch.invokeMethod('speaker', {'on': on});
  }

  String voiceTitle = 'VOC', voiceText = '';

  /// 原生那边发来的：画面尺寸、录屏被系统停了
  Future<dynamic> _fromNative(MethodCall call) async {
    switch (call.method) {
      case 'videoSize':
        final a = call.arguments as Map;
        videoSizes[a['peer'] as int] = Size((a['width'] as int).toDouble(), (a['height'] as int).toDouble());
        notifyListeners();
      case 'shareStopped':
        cmd('share_stop');
        _capturing = false;
        preview = null;
      case 'screenShareStarted':
        // iOS：系统的屏幕录制扩展连上来了，开始共享
        final a = call.arguments as Map;
        final w = a['width'] as int, h = a['height'] as int;
        final e = cmd('share_start', {'camera': false, 'height': w < h ? w : h, 'fps': 30, 'bps': 4000000, 'audio': (a['audio'] as bool?) ?? false});
        if (e != null) {
          await _ch.invokeMethod('shareStop'); // 没连着服务器：别让系统白录
        } else {
          _startedCapture();
        }
    }
  }

  // ---- 系统的录屏 / 摄像头和引擎那边的共享要一起停（第 110 项） ----
  bool _capturing = false, _shareSeen = false;
  DateTime _shareAt = DateTime(0);
  String? _lastShare;

  /// 断线时停掉的共享：screen / camera。重新连上后页面顶上可以一键再共享
  String? shareDropped;
  bool cameraFront = true;

  void _startedCapture() {
    _capturing = true;
    _shareSeen = false;
    _shareAt = DateTime.now();
    shareDropped = null;
  }

  void dismissShareDropped() {
    shareDropped = null;
    notifyListeners();
  }

  /// 断线、离开频道、退出登录时引擎已经停了共享：系统那边也停下来。
  /// 以前没停：手机一直显示正在录屏，VOC 里却没有停止的按钮
  void syncShare() {
    if (shareDropped != null && !lost && myChannel == null) shareDropped = null; // 没回到频道
    if (!_capturing) return;
    if (myShare != null) {
      _shareSeen = true;
      _lastShare = myShare;
      return;
    }
    if (!_shareSeen && DateTime.now().difference(_shareAt) < const Duration(seconds: 3)) return; // 刚开始，状态还没到
    _capturing = false;
    preview = null;
    if (lost) shareDropped = _lastShare;
    _ch.invokeMethod('shareStop');
    notifyListeners();
  }

  // ---- 看共享（第 110 项）：房间页里的画面和全屏页用同一个纹理，一次看一个人 ----
  int? watchPeer, watchTexture;
  bool watchFailed = false;
  int _watchSeq = 0;

  /// 断线前在看谁：重新连上、他还在共享就接着看
  int? _watchAgain;

  bool _canWatch(int peer) => screen == 'main' && myChannel != null && users.any((u) => u.id == peer && u.sharing && u.channel == myChannel);

  Future<void> openWatch(int peer) async {
    if (watchPeer == peer) return;
    if (watchPeer != null) await closeWatch();
    final seq = ++_watchSeq;
    watchPeer = peer;
    watchTexture = null;
    watchFailed = false;
    keepAwake(true); // 看的时候屏幕不自动熄灭
    notifyListeners();
    final tex = await _watchStart(peer);
    if (seq != _watchSeq) {
      if (watchPeer != peer) await _watchStop(peer); // 打开的时候已经关掉了
      return;
    }
    watchTexture = tex;
    watchFailed = tex == null;
    notifyListeners();
  }

  Future<void> closeWatch() async {
    _watchAgain = null;
    final p = watchPeer;
    if (p == null) return;
    _watchSeq++;
    watchPeer = watchTexture = null;
    watchFailed = false;
    keepAwake(false);
    notifyListeners();
    await _watchStop(p);
  }

  /// 他停了共享、有人离开了频道、断线了：关掉画面
  void _syncWatch() {
    final p = watchPeer, again = _watchAgain;
    if (p != null && !_canWatch(p)) {
      closeWatch();
      if (lost) _watchAgain = p;
    } else if (again != null && screen == 'main') {
      _watchAgain = null;
      if (_canWatch(again)) openWatch(again);
    }
  }

  /// 开始看某人：返回 Flutter 纹理编号
  Future<int?> _watchStart(int peer) async {
    final e = cmd('watch', {'user': peer, 'on': true});
    if (e != null) return null;
    return await _ch.invokeMethod<int>('watchStart', {'peer': peer});
  }

  Future<void> _watchStop(int peer) async {
    await _ch.invokeMethod('watchStop', {'peer': peer});
    cmd('watch', {'user': peer, 'on': false});
    videoSizes.remove(peer);
  }

  /// 共享屏幕（camera = null）或摄像头（front / back）。返回 null = 开始了，'' = 用户取消，否则是错误
  Future<String?> share({bool? cameraFront}) async {
    try {
      final r = cameraFront == null
          ? await _ch.invokeMapMethod<String, dynamic>('shareScreen')
          : await _ch.invokeMapMethod<String, dynamic>('shareCamera', {'front': cameraFront});
      if (r == null) return '';
      final w = r['width'] as int, h = r['height'] as int;
      // 摄像头：自己的小画面（第 104 项）
      preview = _previewOf(r);
      final e = cmd('share_start', {
        'camera': r['camera'] as bool,
        'height': w < h ? w : h,
        'fps': r['fps'] as int,
        'bps': r['bps'] as int,
        // 共享屏幕时同时录到了手机的声音（第 106 项）
        'audio': (r['audio'] as bool?) ?? false,
      });
      if (e != null) {
        preview = null;
        await _ch.invokeMethod('shareStop');
        return e;
      }
      if (cameraFront != null) this.cameraFront = cameraFront;
      _startedCapture();
      return null;
    } on PlatformException catch (e) {
      return e.message ?? e.code;
    }
  }

  /// 摄像头出的原始尺寸（安卓：小画面按它和传感器方向转；iPhone 出的已经是竖的）
  SelfPreview? _previewOf(Map<String, dynamic> r) {
    final pv = (r['preview'] as num?)?.toInt() ?? -1;
    if (pv < 0) return null;
    final cw = (r['cam_width'] as num?)?.toInt() ?? 0, ch = (r['cam_height'] as num?)?.toInt() ?? 0;
    final w = cw > 0 ? cw : r['width'] as int, h = ch > 0 ? ch : r['height'] as int;
    return SelfPreview(pv, w, h, (r['sensor'] as num?)?.toInt() ?? 0, (r['front'] as bool?) ?? false);
  }

  /// 共享不停，翻转前后摄像头（第 105 项）。返回 null = 换好了，否则是错误
  Future<String?> flipCamera() async {
    try {
      final r = await _ch.invokeMapMethod<String, dynamic>('flipCamera');
      if (r == null) return 'failed';
      preview = _previewOf(r) ?? preview;
      cameraFront = (r['front'] as bool?) ?? cameraFront;
      notifyListeners();
      return r['error'] as String?;
    } on PlatformException catch (e) {
      return e.message ?? e.code;
    }
  }

  Future<void> shareStop() async {
    cmd('share_stop');
    _capturing = false;
    preview = null;
    await _ch.invokeMethod('shareStop');
  }

  /// 开着摄像头时自己的小画面（第 104 项）
  SelfPreview? preview;

  /// 进频道前先打开通话音频（iOS 的音频会话 / Android 的前台服务和通话模式），Rust 开麦克风时已经就绪
  Future<void> prepareVoice() async {
    _voiceOn = true;
    final report = await _ch.invokeMethod<String>('voice', {'on': true, 'title': voiceTitle, 'text': voiceText, 'speaker': speakerOn});
    // iPhone：音频会话的状态（类别、输入声道数、线路、错误）写进日志，麦克风打不开时好查（第 101 项）
    if (report != null && report.isNotEmpty) cmd('log', {'text': 'iOS audio session: $report'});
  }

  /// 麦克风出错时点「重试」、App 回到前台：重新准备通话音频，再让 Rust 重新打开麦克风（第 101 项）
  Future<void> retryAudio() async {
    if (myChannel == null) return;
    await prepareVoice();
    cmd('retry_audio');
  }

  /// 最后 300 行日志（设置 → 复制诊断日志）
  String readLog() => (cmdRaw({'op': 'read_log'})['text'] as String?) ?? '';

  /// 在语音频道里：开前台服务（后台不断）
  void _syncVoiceService() {
    final on = inside && myChannel != null;
    if (on == _voiceOn) return;
    _voiceOn = on;
    _ch.invokeMethod('voice', {'on': on, 'title': voiceTitle, 'text': voiceText, 'speaker': speakerOn});
  }
}

/// 自己的摄像头小画面：纹理编号、摄像头出的尺寸、传感器方向（顺时针转多少度才正）、是不是前置（前置要镜像）
class SelfPreview {
  SelfPreview(this.texture, this.width, this.height, this.sensor, this.front);
  final int texture, width, height, sensor;
  final bool front;
}
