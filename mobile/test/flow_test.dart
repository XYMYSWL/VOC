// 要紧的操作：进出频道、聊天发到哪里、按住说话、断线、看共享、登录（第 110 项）
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:voc/chat.dart';
import 'package:voc/home.dart';
import 'package:voc/look.dart';
import 'package:voc/main.dart';
import 'package:voc/native.dart';
import 'package:voc/room.dart';
import 'package:voc/strings.dart';
import 'package:voc/themes.dart';
import 'package:voc/watch.dart';

import 'fake.dart';
import 'pics.dart';

void main() {
  prepare();

  Pg pg(String name) => pages.firstWhere((p) => p.name == name);
  Iterable<Map<String, dynamic>> ops(String op) => voc.sent.where((c) => c['op'] == op);
  Future<void> done(WidgetTester w) async {
    await w.pumpWidget(const SizedBox());
    await w.pump(const Duration(seconds: 1));
    w.view.reset();
    w.platformDispatcher.clearAllTestValues();
  }

  testWidgets('点频道就进去，离开后回到频道列表', (w) async {
    final out = [for (final u in state()['users'] as List) if ((u as Map)['id'] == 1) user(1, '小明', null) else u];
    await show(w, Pg('x', {'users': out}, null));
    expect(find.byType(VoiceCard), findsNothing);
    await w.tap(find.text('开黑一号'));
    await settle(w);
    expect(ops('join').single['channel'], 2);
    expect(find.byType(RoomPage), findsOneWidget);
    expect(find.text(textOf('joining')), findsOneWidget);
    voc.fake(state());
    await settle(w);
    expect(find.text(textOf('joining')), findsNothing);
    await w.tap(find.byTooltip(textOf('leave')));
    expect(ops('leave').length, 1);
    voc.fake(state({'users': out}));
    await settle(w);
    expect(find.byType(RoomPage), findsNothing);
    await done(w);
  });

  testWidgets('一直进不去就回到列表；收起房间后底部留着语音', (w) async {
    final out = [for (final u in state()['users'] as List) if ((u as Map)['id'] == 1) user(1, '小明', null) else u];
    await show(w, Pg('x', {'users': out}, null));
    await w.tap(find.text('开黑二号'));
    await settle(w);
    expect(find.byType(RoomPage), findsOneWidget);
    await w.pump(const Duration(seconds: 9));
    await settle(w);
    expect(find.byType(RoomPage), findsNothing);
    await show(w, pg('room'));
    await w.tap(find.byTooltip(textOf('minimize')));
    await settle(w);
    expect(find.byType(RoomPage), findsNothing);
    expect(find.byType(VoiceCard), findsOneWidget);
    expect(find.text(textOf('is_talking', {'x': '阿豪'})), findsOneWidget);
    await done(w);
  });

  testWidgets('本频道和大家分开发；看到了才算已读', (w) async {
    await show(w, pg('chat_room'));
    expect(ops('read_chat').map((c) => c['all']).toSet(), {false});
    await w.enterText(find.byType(TextField), '来了');
    await w.tap(find.byTooltip(textOf('send')));
    expect(ops('chat').single, {'op': 'chat', 'text': '来了', 'reply': null, 'all': false});
    expect(find.byTooltip(textOf('photo')), findsOneWidget);
    voc.sent.clear();
    await show(w, pg('chat_all'));
    expect(ops('read_chat').map((c) => c['all']).toSet(), {true});
    expect(find.text(textOf('msg_all', {'n': 11})), findsOneWidget);
    expect(find.byTooltip(textOf('photo')), findsNothing);
    await w.enterText(find.byType(TextField), '大家好');
    await w.tap(find.byTooltip(textOf('send')));
    expect(ops('chat').single['all'], true);
    // 上面盖着别的页面时不算看过
    voc.sent.clear();
    await show(w, pg('chat_room'));
    voc.fake(state({'unread_room': 0}));
    openChat(ctx, const Place.all());
    await settle(w);
    voc.sent.clear();
    voc.fake(state({'unread_room': 5, 'unread_all': 0}));
    await settle(w);
    expect(ops('read_chat'), isEmpty);
    await done(w);
  });

  testWidgets('按住说话：按下发、松开停、按着时页面关掉也停', (w) async {
    await show(w, Pg('x', const {'ptt': true}, (w) async => openRoom(ctx, 2)));
    final g = await w.startGesture(w.getCenter(find.byType(HoldToTalk).last));
    await w.pump();
    expect(ops('ptt').map((c) => c['down']), [true]);
    await g.up();
    await w.pump();
    expect(ops('ptt').map((c) => c['down']), [true, false]);
    voc.sent.clear();
    await w.startGesture(w.getCenter(find.byType(HoldToTalk).last));
    await w.pump();
    await done(w);
    expect(ops('ptt').map((c) => c['down']), [true, false]);
  });

  testWidgets('状态一变，每一处都跟着变', (w) async {
    await show(w, pg('room'));
    expect(find.byTooltip(textOf('mute')), findsWidgets);
    voc.fake(state({'muted': true, 'deafened': true, 'ptt': true, 'unread_room': 42, 'audio_error': '麦克风被占用'}), meTalking: true);
    await settle(w);
    expect(find.byTooltip(textOf('unmute')), findsWidgets);
    expect(find.byTooltip(textOf('undeafen')), findsOneWidget);
    expect(find.byType(HoldToTalk), findsWidgets);
    expect(find.text('42'), findsWidgets);
    expect(find.text('麦克风被占用'), findsWidgets);
    await w.tap(find.byTooltip(textOf('minimize')));
    await settle(w);
    voc.fake(state({'channels': [{'id': 2, 'name': '改了名字', 'commander': null}], 'unread_all': 0, 'unread_room': 0, 'dms': []}));
    await settle(w);
    expect(find.text('改了名字'), findsNWidgets(2)); // 列表里和语音条上
    expect(find.text('麦克风被占用'), findsNothing);
    voc.fake(state(), speaking: {4});
    await settle(w);
    expect(find.text(textOf('is_talking', {'x': '小鱼'})), findsOneWidget);
    expect(find.text('6'), findsOneWidget); // 未读：2 + 3 + 1
    await done(w);
  });

  testWidgets('断线时页面不消失，退出登录才回到登录页', (w) async {
    await show(w, pg('room'));
    voc.fake(state({'screen': 'reconnecting', 'reconnect_reason': '网络断了'}));
    await settle(w);
    expect(find.byType(RoomPage), findsOneWidget);
    expect(find.textContaining('网络断了'), findsWidgets);
    voc.fake(state({'screen': 'login'}));
    await settle(w);
    expect(find.byType(RoomPage), findsNothing);
    expect(find.text(textOf('last_server')), findsOneWidget);
    await done(w);
  });

  testWidgets('共享时断线、离开频道：系统的录屏和摄像头也停；重新连上可以一键再共享', (w) async {
    int stops() => native.where((c) => c.method == 'shareStop').length;
    void now(Map<String, dynamic> s) {
      voc.fake(state(s));
      voc.syncShare();
    }

    await show(w, pg('room'));
    await w.tap(find.byTooltip(textOf('share_screen')));
    await settle(w);
    expect(ops('share_start').last['camera'], false);
    now({}); // 刚开始，引擎的状态还没跟上：不能当成已经停了
    expect(stops(), 0);
    now({'my_share': 'screen'});
    expect(stops(), 0);
    now({'screen': 'reconnecting', 'reconnect_reason': '网络断了'});
    await settle(w);
    expect(stops(), 1);
    expect(find.text(textOf('share_dropped')), findsNothing); // 还没连上，这时点了也没用
    now({});
    await settle(w);
    expect(stops(), 1);
    await w.tap(find.text(textOf('share_again')).last);
    await settle(w);
    expect(native.last.method, 'shareScreen');
    expect(voc.shareDropped, null);
    now({'my_share': 'screen'});
    await settle(w);
    expect(find.text(textOf('share_dropped')), findsNothing);
    // 自己离开频道：停，但不用提示
    now({'users': <Map<String, dynamic>>[]});
    await settle(w);
    expect(stops(), 2);
    expect(voc.shareDropped, null);
    // 摄像头也一样，点 × 可以不理
    now({});
    await voc.share(cameraFront: false);
    expect(voc.preview, isNotNull);
    now({'my_share': 'camera'});
    now({'screen': 'reconnecting'});
    expect((stops(), voc.preview, voc.shareDropped, voc.cameraFront), (3, null, 'camera', false));
    now({});
    voc.dismissShareDropped();
    expect(voc.shareDropped, null);
    await done(w);
  });

  // 第 112 项：引擎给的 base64 不带「=」。0.7.2 没补，三张图里有两张一显示就报错，界面越来越卡
  testWidgets('图片和头像：不管多大都显示得出来，数据坏了也不报错', (w) async {
    for (var i = 0; i < 3; i++) {
      voc.clearMedia();
      voc.fakeReply = (op) => {'ok': true, 'b64': pics[i]};
      final u = [for (final x in state()['users'] as List) {...x as Map<String, dynamic>, 'avatar': 'a$i'}];
      // 图片的编号是随机的 64 位数，引擎按有符号的传过来，可能是负的
      final line = {...((state()['room'] as List).last as Map<String, dynamic>), 'key': [6, -9 - i], 'image': {'state': 'ready', 'got': 1, 'total': 1, 'width': 1600, 'height': 900, 'error': null}};
      await show(w, Pg('x', {'users': u, 'room': [line]}, (w) async => openChat(ctx, const Place.room())));
      expect(w.takeException(), null);
      expect(find.byType(Image), findsAtLeastNWidgets(2)); // 图片 + 头像
      expect(find.text(textOf('image_failed')), findsNothing);
      final png = voc.imageOf([6, -9 - i])!;
      expect(png.length % 3, i);
      expect(png.sublist(png.length - 8), [0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82]); // 文件末尾一个字节不差
    }
    // 点开看大图：占满整个屏幕，返回能回到聊天
    await show(w, pages.firstWhere((p) => p.name == 'photo_view'));
    expect(w.getSize(find.byType(InteractiveViewer)), const Size(390, 844));
    expect(w.getSize(find.descendant(of: find.byType(InteractiveViewer), matching: find.byType(RawImage))), const Size(390, 844));
    await w.tap(find.byTooltip(textOf('back')).last);
    await settle(w);
    expect(find.byType(InteractiveViewer), findsNothing);
    voc.clearMedia();
    voc.fakeReply = (op) => {'ok': true, 'b64': 'A'};
    expect(voc.imageOf([6, 9]), null);
    await done(w);
  });

  testWidgets('界面出错写进日志，同一个只记一次，不带内容', (w) async {
    await show(w, const Pg('x', {}, null));
    voc.sent.clear();
    final old = FlutterError.presentError;
    FlutterError.presentError = (_) {};
    for (var i = 0; i < 3; i++) {
      logUiError(FlutterErrorDetails(exception: const FormatException('Invalid length', '聊天的内容'), stack: StackTrace.current));
    }
    FlutterError.presentError = old;
    final logs = [for (final c in voc.sent) if (c['op'] == 'log') c['text'] as String];
    expect(logs, hasLength(1));
    expect(logs.single, contains('Invalid length'));
    expect(logs.single, isNot(contains('聊天的内容')));
    await done(w);
  });

  testWidgets('看共享：点观看、停止观看；房间页关掉就不看了', (w) async {
    await show(w, pg('room'));
    await w.tap(find.text(textOf('watch')).first);
    await settle(w);
    expect(ops('watch').last, {'op': 'watch', 'user': 2, 'on': true});
    expect(voc.watchTexture, 7);
    expect(find.byType(ShareView), findsOneWidget);
    await w.tap(find.byTooltip(textOf('stop_watching')));
    await settle(w);
    expect(ops('watch').last['on'], false);
    expect(find.byType(ShareView), findsNothing);
    await w.tap(find.text(textOf('watch')).first);
    await settle(w);
    await w.tap(find.byTooltip(textOf('minimize')));
    await settle(w);
    expect(voc.watchPeer, null);
    expect(ops('watch').last['on'], false);
    await done(w);
  });

  testWidgets('自己的摄像头小画面不挡「观看」、聊天和底下的按钮', (w) async {
    voc.preview = SelfPreview(5, 1280, 720, 90, true);
    for (final size in const [Size(320, 568), Size(844, 390), Size(390, 844)]) {
      for (final room in [true, false]) {
        await show(w, Pg('x', const {'my_share': 'camera'}, room ? (w) async => openRoom(ctx, 2) : null), size: size);
        final cam = w.getRect(find.byWidgetPredicate((x) => x is Texture && x.textureId == 5));
        final others = [if (room && size.height > 500) find.text(textOf('watch')), if (room) find.text(textOf('open_chat')), room ? find.byTooltip(textOf('leave')) : find.byType(VoiceCard)];
        for (final o in others) {
          expect(cam.overlaps(w.getRect(o.first)), false, reason: '$size room=$room $o');
        }
        await save(w, 'cam_${size.width.toInt()}_$room');
      }
    }
    // 点一下放大，还在屏幕里
    await w.tapAt(w.getCenter(find.byWidgetPredicate((x) => x is Texture && x.textureId == 5)) - const Offset(0, 30));
    await settle(w);
    final big = w.getRect(find.byWidgetPredicate((x) => x is Texture && x.textureId == 5));
    expect(big.width, greaterThan(150));
    expect(big.right, lessThan(390));
    voc.preview = null;
    await done(w);
  });

  testWidgets('闭着麦说话会提醒，一点就打开', (w) async {
    await show(w, Pg('x', const {'muted': true}, (w) async => openRoom(ctx, 2), mutedTalk: true));
    expect(find.text(textOf('muted_hint')), findsWidgets);
    await w.tap(find.widgetWithText(FilledButton, textOf('unmute')));
    expect(ops('mute').single['on'], false);
    await done(w);
  });

  testWidgets('换主题、明暗、语言', (w) async {
    await show(w, pg('me'));
    await w.tap(find.text('钴蓝'));
    expect(ops('theme').last, {'op': 'theme', 'id': 3, 'mode': 1});
    await w.tap(find.text(textOf('dark')));
    expect(ops('theme').last, {'op': 'theme', 'id': 2, 'mode': 2});
    voc.fake(state({'theme': 3, 'mode': 2}));
    await settle(w);
    expect(find.byType(HomePage).evaluate().single.look.c, vocThemes[3].dark);
    await w.tap(find.text('English'));
    await settle(w);
    expect(ops('lang').last['code'], 'en');
    expect(find.text('Appearance'), findsOneWidget);
    lang = Lang.zh;
    await done(w);
  });

  testWidgets('登录：邀请码、没填昵称、取消', (w) async {
    await show(w, pg('login_new'));
    final fields = find.byType(TextField);
    await w.enterText(fields.at(1), '随便写的');
    await w.pump();
    await w.tap(find.text(textOf('join')));
    await w.pump();
    expect(find.text(textOf('not_invite')), findsOneWidget);
    await w.enterText(fields.at(1), 'VOC1:abc');
    await w.pump();
    await w.tap(find.text(textOf('join')));
    await w.pump();
    expect(find.text(textOf('need_name')), findsOneWidget);
    expect(ops('login'), isEmpty);
    await w.enterText(fields.at(0), '小明');
    await w.tap(find.text(textOf('join')));
    await w.pump();
    expect(ops('login').single['name'], '小明');
    voc.fake(state({'screen': 'connecting'}));
    await settle(w);
    await w.tap(find.text(textOf('cancel')));
    expect(ops('logout').length, 1);
    await done(w);
  });

  testWidgets('名片：调音量、发私聊；自己没有名片', (w) async {
    await show(w, pg('room'));
    await w.tap(find.text('阿豪'));
    await settle(w);
    await w.drag(find.byType(Slider).first, const Offset(-60, 0));
    await w.pump();
    expect(ops('volume').last['save'], true);
    expect(ops('volume').last['kind'], 'voice');
    expect((ops('volume').last['vol'] as double) < 1, true);
    await w.tap(find.text(textOf('send_dm')));
    await settle(w);
    expect(find.byType(ChatPage), findsOneWidget);
    expect(find.text(textOf('who_dm')), findsOneWidget);
    await done(w);
  });

  test('头像上的字、底色和电脑版一样', () {
    for (final (name, want) in [('小明', '明'), ('小鱼', '鱼'), ('Mia', 'M'), ('mia', 'M'), ('阿豪 #3', '豪'), ('小明233', '明'), ('さくら', 'ら'), ('_leo', 'L'), ('  ', '?'), ('👾', '👾'), ('', '?')]) {
      expect(avatarLetter(name), want, reason: name);
    }
    expect(serverLetter(' '), 'V');
  });

  test('没有用不到的文字，也没有写错的键', () {
    final src = Directory('lib').listSync().whereType<File>().where((f) => f.path.endsWith('.dart') && !f.path.endsWith('strings.dart')).map((f) => f.readAsStringSync()).join('\n');
    final unused = textKeys.where((k) => !src.contains("'$k'")).toList();
    expect(unused, isEmpty);
    final used = RegExp(r"\bt\(\s*'(\w+)'").allMatches(src).map((m) => m.group(1)!).toSet();
    expect(used.difference(textKeys.toSet()), isEmpty);
  });
}
