// 界面测试共用的：假状态、所有页面、画出来存图。
//   flutter test                     全部
//   设了环境变量 VOC_SHOTS=文件夹 时，把画面存成 PNG（看样子用）
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:voc/chat.dart';
import 'package:voc/home.dart';
import 'package:voc/main.dart';
import 'package:voc/person.dart';
import 'package:voc/room.dart';
import 'package:voc/strings.dart';
import 'package:voc/themes.dart';
import 'package:voc/watch.dart';

import 'pics.dart';

final _shots = Platform.environment['VOC_SHOTS'];

Map<String, dynamic> user(int id, String name, int? ch, {bool muted = false, bool deaf = false, bool sharing = false, bool camera = false, String? music, int hue = 0, int status = 0, String? text, bool changed = false, int? color, String? title, String? avatar}) => {
      'id': id, 'name': name, 'channel': ch, 'muted': muted, 'deafened': deaf, 'sharing': sharing, 'camera': camera, 'music': music, 'admin': false, 'changed': changed, 'safety': '12345 67890 12345 67890 12345 67890', //
      'route': ch == 2 && id != 1 ? {'now': id.isEven ? 'direct' : 'server', 'ms': 23, 'via': null, 'voice': 'auto', 'video': 'auto', 'hide_ip': false} : null,
      'status': status, 'status_text': text, 'color': color, 'title': title, 'avatar': avatar, 'hue': hue, 'vol': [1.0, 1.0, 0.5],
    };

int _ts(int min) => DateTime(2026, 12, 22, 21, min).millisecondsSinceEpoch;

Map<String, dynamic> _line(int id, String from, String text, int min, {String kind = 'user', Map? reply, List reactions = const [], bool edited = false, Map? poll, Map? image}) =>
    {'kind': kind, 'from': from, 'from_id': id, 'text': text, 'ts': _ts(min), 'mine': id == 1, 'edited': edited, 'key': kind == 'system' ? null : [id, min], 'reply': reply, 'reactions': reactions, 'poll': poll, 'image': image};

/// 一份完整的假状态；more 覆盖
Map<String, dynamic> state([Map<String, dynamic> more = const {}]) => {
      'v': 1, 'version': '0.7.3', 'screen': 'main', 'error': null, 'already_online': null, 'saved_server': 'voc.example.com:7878', 'saved_name': '小明', 'has_code': true, 'ptt': false, 'server_name': '开黑小队', 'me': 1, //
      'channels': [
        {'id': 1, 'name': '大厅', 'commander': null},
        {'id': 2, 'name': '开黑一号', 'commander': 3},
        {'id': 3, 'name': '开黑二号', 'commander': null},
        {'id': 4, 'name': '挂机', 'commander': null},
      ],
      'users': [
        user(1, '小明', 2),
        user(2, '阿豪', 2, sharing: true, hue: 1, color: 1),
        user(3, '阿杰', 2, muted: true, hue: 2),
        user(4, '小鱼', 2, hue: 3, music: '夜曲', title: '狙击手'),
        user(5, 'Mia', 2, deaf: true, muted: true, hue: 4),
        user(6, '小林', 2, hue: 5, status: 1),
        user(7, '大熊', 2, hue: 6, changed: true),
        user(8, '老王', 1, hue: 7, status: 2, text: '吃饭，八点回来'),
        user(9, '七七', 1, hue: 1),
        user(10, '豆豆', 3, hue: 2),
        user(11, '名字特别特别长的一个人 with a long name', null, hue: 3, title: '称号也很长很长很长'),
      ],
      'chat': [_line(8, '老王', '八点打排位，来几个？', 1), _line(9, '七七', '我来', 2)],
      'room': [
        _line(0, '', '阿豪、小鱼 进来了', 3, kind: 'system'),
        _line(2, '阿豪', '今晚打哪个图？', 4, reactions: [['👍', [1, 3]], ['😂', [4]]]),
        _line(2, '阿豪', '我开了共享，点「观看」就能看到我的画面，看不清的话双击放大。', 5),
        _line(4, '小鱼', '海港，我熟。', 6, reply: {'name': '阿豪', 'text': '今晚打哪个图？'}, edited: true),
        _line(1, '小明', '好，我准备一下', 7),
        _line(4, '小鱼', '', 8, poll: {'question': '先打哪个图？', 'options': ['海港', '沙漠', '一个名字很长很长很长很长很长的地图'], 'multi': false, 'closed': false, 'votes': {'1': [0], '4': [0], '3': [2]}}),
        _line(6, '小林', '', 9, kind: 'image', image: {'state': 'receiving', 'got': 40, 'total': 100, 'width': 1600, 'height': 900, 'error': null}),
      ],
      'unread_all': 2, 'unread_room': 3, 'dms': [{'peer': 4, 'name': '小鱼', 'unread': 1, 'lines': [_line(1, '小明', '在吗', 1), _line(4, '小鱼', '在，等我五分钟', 2)]}, {'peer': 99, 'name': '已经走了的人', 'unread': 0, 'lines': [_line(99, '已经走了的人', '下次再玩', 1)]}], //
      'muted': false, 'deafened': false, 'audio_error': null, 'save_error': null, 'reconnect_reason': '', 'watching': [], 'watch_diag': {}, 'my_share': null, 'my_safety': '24680 13579 24680 13579 24680 13579', //
      'p2p': true, 'relay': false, 'share_p2p_only': false, 'denoise': true, 'vad_auto': false, 'vad_db': -42.0, 'lang': 'zh', 'speaker': true, 'theme': 2, 'mode': 1,
      ...more,
    };

/// 一个页面：先摆好状态，再打开它
class Pg {
  const Pg(this.name, this.more, this.open, {this.speaking = const {2}, this.mutedTalk = false, this.watch = false, this.size = true});
  final String name;
  final Map<String, dynamic> more;
  final Future<void> Function(WidgetTester t)? open;
  final Set<int> speaking;
  final bool mutedTalk, watch, size;
}

BuildContext get ctx => navKey.currentContext!;
Future<void> settle(WidgetTester t) async {
  for (var i = 0; i < 6; i++) {
    await t.pump(const Duration(milliseconds: 100));
  }
}

Future<void> _tab(WidgetTester t, int i) async => t.tap(find.descendant(of: find.byType(HomePage), matching: find.text([textOf('channels'), textOf('messages'), textOf('me_tab')][i])).last);
/// 小屏上可能在屏幕外：先滚到看得见再点
Future<void> _tapText(WidgetTester t, String key) async {
  await t.ensureVisible(find.text(textOf(key)));
  await t.pump();
  await t.tap(find.text(textOf(key)));
}

String textOf(String key, [Map<String, Object> args = const {}]) => t_(key, args);
const t_ = t;

final pages = <Pg>[
  Pg('login_new', const {'screen': 'login', 'has_code': false, 'saved_server': '', 'saved_name': ''}, null),
  Pg('login_saved', const {'screen': 'login', 'error': '连不上服务器，请检查地址和网络。'}, null),
  Pg('login_manual', const {'screen': 'login', 'has_code': false}, (w) => _tapText(w, 'manual')),
  Pg('connecting', const {'screen': 'connecting'}, null),
  Pg('channels', const {}, null),
  Pg('channels_out', {'users': [...(state()['users'] as List).where((u) => (u as Map)['id'] != 1), user(1, '小明', null)], 'reconnect_reason': '服务器没有回应', 'screen': 'reconnecting'}, null),
  Pg('messages', const {}, (w) => _tab(w, 1)),
  Pg('me', const {}, (w) => _tab(w, 2)),
  Pg('me_end', const {'vad_auto': true}, (w) async {
    await _tab(w, 2);
    await settle(w);
    await w.drag(find.byType(Scrollable).last, const Offset(0, -6000));
  }),
  Pg('room', const {}, (w) async => openRoom(ctx, 2)),
  Pg('room_watch', const {}, (w) async => openRoom(ctx, 2), watch: true),
  Pg('room_wait', const {'watch_diag': {'2': {'rx_frags': 0}}}, (w) async => openRoom(ctx, 2), watch: true, size: false),
  Pg('room_ptt', const {'ptt': true, 'muted': true, 'deafened': true, 'audio_error': '打不开麦克风：channel count must be at least 1', 'my_share': 'screen'}, (w) async => openRoom(ctx, 2), mutedTalk: true),
  Pg('room_few', {'users': [user(2, '阿豪', 2, hue: 1), user(3, '阿杰', 2, hue: 2), user(1, '小明', 2)]}, (w) async => openRoom(ctx, 2)),
  Pg('room_dropped', const {}, (w) async {
    voc.shareDropped = 'screen';
    openRoom(ctx, 2);
  }),
  Pg('chat_room', const {}, (w) async => openChat(ctx, const Place.room())),
  Pg('chat_photo', {
    'users': [for (final u in state()['users'] as List) {...u as Map, if (u['id'] == 2 || u['id'] == 6) 'avatar': 'fp${u['id']}'}],
    'room': [
      _line(6, '小林', '', 9, kind: 'image', image: {'state': 'ready', 'got': 100, 'total': 100, 'width': 1600, 'height': 900, 'error': null}),
      _line(1, '小明', '', 10, kind: 'image', image: {'state': 'sending', 'got': 40, 'total': 100, 'width': 900, 'height': 1600, 'error': null}),
      _line(2, '阿豪', '', 11, kind: 'image', image: {'state': 'failed', 'got': 40, 'total': 100, 'width': 1600, 'height': 900, 'error': '对方离线了'}),
      _line(2, '阿豪', '这张看得清吗？', 12),
    ],
  }, (w) async => openChat(ctx, const Place.room())),
  Pg('chat_poll', {
    'room': [
      _line(4, '小鱼', '', 8, poll: {'question': '先打哪个图？', 'options': ['海港', '沙漠'], 'multi': false, 'closed': true, 'votes': {'4': [0], '3': [1], '2': [1]}}),
      _line(1, '小明', '', 9, poll: {'question': '几点开始？', 'options': ['八点', '九点', '十点'], 'multi': true, 'closed': false, 'votes': {'1': [1], '4': [0, 1], '3': [1]}}),
      _line(1, '小明', '', 10, poll: {'question': '明天还来吗？', 'options': ['来', '不来'], 'multi': false, 'closed': false, 'votes': <String, List<int>>{}}),
    ],
  }, (w) async => openChat(ctx, const Place.room())),
  Pg('photo_view', {'room': [_line(6, '小林', '', 9, kind: 'image', image: {'state': 'ready', 'got': 100, 'total': 100, 'width': 1600, 'height': 900, 'error': null})]}, (w) async {
    openChat(ctx, const Place.room());
    await settle(w);
    await w.tap(find.byType(Image).last);
  }),
  Pg('chat_all', const {}, (w) async => openChat(ctx, const Place.all())),
  Pg('chat_dm', const {}, (w) async => openChat(ctx, const Place.dm(4, '小鱼'))),
  Pg('chat_gone', const {}, (w) async => openChat(ctx, const Place.dm(99, '已经走了的人'))),
  Pg('chat_menu', {'room': [_line(2, '阿豪', '今晚打哪个图？', 4), _line(1, '小明', '好，我准备一下', 7)]}, (w) async {
    openChat(ctx, const Place.room());
    await settle(w);
    await w.longPress(find.textContaining('我准备一下').last);
  }),
  Pg('person', const {}, (w) async {
    showPerson(ctx, 2);
    await settle(w);
    await _tapText(w, 'route_title');
  }),
  Pg('person_changed', const {}, (w) async => showPerson(ctx, 7)),
  Pg('verify', const {}, (w) async {
    verifyPerson(ctx, voc.user(7)!);
  }),
  Pg('people', const {}, (w) async => showPeople(ctx, 1)),
  Pg('watch', const {}, (w) async {
    Navigator.of(ctx).push(MaterialPageRoute(builder: (_) => const WatchPage(peer: 2)));
  }, watch: true),
];

final List<MethodCall> native = [];

/// 摆好状态、打开一页
Future<void> show(WidgetTester w, Pg p, {int theme = 2, int mode = 1, Lang l = Lang.zh, Size size = const Size(390, 844), double scale = 1}) async {
  w.view.devicePixelRatio = 2;
  w.view.physicalSize = size * 2;
  w.view.padding = size.width < size.height ? const FakeViewPadding(top: 60, bottom: 40) : const FakeViewPadding(left: 80, right: 80, top: 20, bottom: 30);
  w.platformDispatcher.textScaleFactorTestValue = scale;
  lang = l;
  await w.pumpWidget(const SizedBox());
  await w.pump();
  voc.watchPeer = p.watch ? 2 : null;
  voc.watchTexture = p.watch ? 1 : null;
  voc.videoSizes.clear();
  voc.shareDropped = null;
  voc.clearMedia();
  if (p.watch && p.size) voc.videoSizes[2] = const Size(1920, 1080);
  voc.fake(state({'theme': theme, 'mode': mode, ...p.more}), speaking: p.speaking, mutedTalk: p.mutedTalk);
  await w.pumpWidget(RepaintBoundary(key: _root, child: const VocApp()));
  await w.pump();
  if (p.open != null) {
    await p.open!(w);
    await settle(w);
  }
  await loadImages(w);
  await settle(w);
}

/// 图片要真的解出来才画得出（测试里的时间是假的，得放到真实时间里等）
Future<void> loadImages(WidgetTester w) async {
  final list = find.byType(Image).evaluate().toList();
  if (list.isEmpty) return;
  await w.runAsync(() => Future.wait([for (final e in list) precacheImage((e.widget as Image).image, e)]));
}

final _root = GlobalKey();

Future<void> save(WidgetTester w, String name) async {
  if (_shots == null) return;
  final b = _root.currentContext!.findRenderObject()! as RenderRepaintBoundary;
  await w.runAsync(() async {
    final img = await b.toImage(pixelRatio: 2);
    final png = await img.toByteData(format: ui.ImageByteFormat.png);
    File('$_shots/$name.png').writeAsBytesSync(png!.buffer.asUint8List());
    img.dispose();
  });
}

final problems = <String>[];
String now = '';

/// 每个测试文件的 main 里先调用
void prepare() {
  setUpAll(() async {
    // 用真正的中文字体量宽度（没有就用测试字体，宽度只会更大）
    for (final family in ['Roboto', 'FlutterTest', 'Ahem']) {
      final f = FontLoader(family);
      var any = false;
      for (final n in ['msyh.ttc', 'msyhbd.ttc', 'seguiemj.ttf']) {
        final file = File('C:/Windows/Fonts/$n');
        if (n == 'seguiemj.ttf' || !file.existsSync()) continue;
        any = true;
        f.addFont(Future.value(ByteData.sublistView(file.readAsBytesSync())));
      }
      if (any) await f.load();
    }
  });

  setUp(() {
    problems.clear();
    native.clear();
    voc.fakeReply = (op) => switch (op['op']) {
          'image' => {'ok': true, 'b64': pics[(op['key'] as List<int>)[1] % 3]},
          'avatar' => {'ok': true, 'b64': pics[(op['user'] as int) % 3]},
          _ => null,
        };
    voc.sent.clear();
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(const MethodChannel('voc/native'), (c) async {
      native.add(c);
      return switch (c.method) {
        'requestMic' => true,
        'watchStart' => 7,
        'pickImage' => '/tmp/a.jpg',
        'shareScreen' => {'camera': false, 'width': 576, 'height': 1280, 'fps': 30, 'bps': 4000000, 'audio': true, 'preview': -1},
        'shareCamera' => {'camera': true, 'width': 720, 'height': 1280, 'fps': 30, 'bps': 3000000, 'preview': 5, 'cam_width': 1280, 'cam_height': 720, 'sensor': 90, 'front': c.arguments['front']},
        _ => null
      };
    });
  });
}

/// 收集报错，不在第一个就停下
Future<void> collect(WidgetTester w, Future<void> Function() body) async {
  final old = FlutterError.onError;
  FlutterError.onError = (d) => problems.add('$now: ${d.exceptionAsString().split('\n').first}  ${d.context ?? ''}');
  debugDisableShadows = false;
  try {
    await body();
  } finally {
    FlutterError.onError = old;
    debugDisableShadows = true;
  }
  await w.pumpWidget(const SizedBox());
  await w.pump(const Duration(seconds: 1));
  addTearDown(w.view.reset);
  addTearDown(w.platformDispatcher.clearAllTestValues);
  expect(problems.toSet().toList(), isEmpty);
}

/// 每一页在给定的几种屏幕上，三种语言、正常和很大的字体都画一遍
void testSizes(List<(String, Size)> sizes) {
  for (final (tag, size) in sizes) {
    testWidgets('屏幕 $tag：三种语言、大字体', (w) async {
      await collect(w, () async {
        for (final l in Lang.values) {
          for (final scale in [1.0, 1.8]) {
            for (final p in pages) {
              now = '${p.name} $tag ${l.name} ×$scale';
              await show(w, p, size: size, l: l, scale: scale, theme: scale > 1 ? 5 : 7);
              if (l != Lang.zh || scale > 1) await save(w, 's_${tag}_${l.name}_${scale > 1 ? 'big' : 'x1'}_${p.name}');
            }
          }
        }
      });
    });
  }
}

/// 每一页在 8 套主题下都画一遍；mode：1 浅色，2 深色
void testThemes(int mode) {
  testWidgets('8 套主题，每一页（${mode == 1 ? '浅色' : '深色'}）', (w) async {
    await collect(w, () async {
      for (var th = 0; th < vocThemes.length; th++) {
        for (final p in pages) {
          now = '${p.name} theme $th mode $mode';
          await show(w, p, theme: th, mode: mode);
          await save(w, 't$th${mode == 1 ? 'l' : 'd'}_${p.name}');
        }
      }
    });
  });
}
