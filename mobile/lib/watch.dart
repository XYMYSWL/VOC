// 看别人的屏幕共享 / 摄像头：手机的硬件解码器直接画到纹理上（第 100 项）。
// 房间页里的画面和全屏页用同一个纹理（voc.watchTexture），切来切去不会断
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'icons.dart';
import 'look.dart';
import 'main.dart';
import 'person.dart';
import 'strings.dart';

const _shade = Color(0xB3101114);

/// 一直没画面时说清卡在哪一步（第 105 项诊断）
String? watchDiagText(int peer) {
  final d = voc.watchDiag(peer);
  if (d == null) return null;
  int n(String k) => (d[k] as num?)?.toInt() ?? 0;
  final rx = n('rx_frags'), pulled = n('pulled');
  if (rx == 0) return t('diag_no_data');
  if (pulled == 0) return t('diag_wait_key', {'n': rx, 'k': n('key_requests')});
  if (n('decoded') == 0 && n('errors') > 0) return t('diag_decode_err', {'n': pulled, 'c': d['codec'] ?? '?', 'e': d['err'] ?? 0});
  if (n('decoded') == 0) return t('diag_decoding', {'n': pulled, 'c': d['codec'] ?? '?'});
  return null;
}

/// 画面本身：没画面时转圈 + 说明
class _Picture extends StatelessWidget {
  const _Picture({required this.peer});
  final int peer;

  @override
  Widget build(BuildContext context) {
    final size = voc.videoSizes[peer], tex = voc.watchTexture;
    final diag = watchDiagText(peer);
    return Stack(alignment: Alignment.center, children: [
      if (tex != null) Center(child: AspectRatio(aspectRatio: shareRatio(peer), child: Texture(textureId: tex))),
      if (tex == null || size == null)
        Center(
          child: SingleChildScrollView(
            padding: const EdgeInsets.symmetric(horizontal: 24, vertical: 8),
            child: Column(mainAxisSize: MainAxisSize.min, children: [
              if (voc.watchFailed)
                const Ic(VocIcons.warn, size: 26, color: Colors.white)
              else
                const SizedBox.square(dimension: 26, child: CircularProgressIndicator(strokeWidth: 2.5, color: Colors.white)),
              const SizedBox(height: 10),
              Text(t(voc.watchFailed ? 'watch_failed' : 'waiting_video'), textAlign: TextAlign.center, style: const TextStyle(color: Colors.white, fontSize: F.small)),
              if (diag != null) Padding(padding: const EdgeInsets.only(top: 4), child: Text(diag, textAlign: TextAlign.center, style: const TextStyle(color: Color(0xFFC9CCD3), fontSize: F.tab, height: 1.4))),
            ]),
          ),
        ),
    ]);
  }
}

double shareRatio(int peer) {
  final s = voc.videoSizes[peer];
  return s == null || s.height == 0 ? 16 / 9 : s.width / s.height;
}

/// 谁的画面
class _Chip extends StatelessWidget {
  const _Chip({required this.peer});
  final int peer;

  @override
  Widget build(BuildContext context) {
    final u = voc.user(peer);
    if (u == null) return const SizedBox.shrink();
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
      decoration: BoxDecoration(color: _shade, borderRadius: context.look.rCtl),
      child: Row(mainAxisSize: MainAxisSize.min, children: [
        Ic(u.camera ? VocIcons.camera : VocIcons.screen, size: 18, color: Colors.white),
        const SizedBox(width: 7),
        Flexible(child: Text(t(u.camera ? 'camera_of' : 'screen_of', {'x': u.name}), maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(color: Colors.white, fontSize: F.small, fontWeight: FontWeight.w600))),
      ]),
    );
  }
}

/// 房间页最上面的画面：双击或点全屏按钮放大，关掉就不看了
class ShareView extends StatelessWidget {
  const ShareView({super.key, required this.maxHeight});
  final double maxHeight;

  @override
  Widget build(BuildContext context) {
    final peer = voc.watchPeer!;
    void full() => Navigator.of(context).push(MaterialPageRoute(builder: (_) => WatchPage(peer: peer)));
    Widget tool(VocIcons icon, String tip, VoidCallback onTap) => IcButton(icon, tip: tip, color: Colors.white, size: 21, onTap: onTap);
    return LayoutBuilder(builder: (context, box) {
      final h = (box.maxWidth / shareRatio(peer)).clamp(150.0, maxHeight < 150 ? 150.0 : maxHeight);
      return Container(
        color: Colors.black,
        height: h,
        child: Stack(fit: StackFit.expand, children: [
          GestureDetector(behavior: HitTestBehavior.opaque, onDoubleTap: full, child: _Picture(peer: peer)),
          Positioned(left: 10, top: 10, right: 60, child: Align(alignment: Alignment.topLeft, child: _Chip(peer: peer))),
          Positioned(
            right: 8,
            bottom: 8,
            child: DecoratedBox(
              decoration: BoxDecoration(color: _shade, borderRadius: context.look.rBtn),
              child: Row(mainAxisSize: MainAxisSize.min, children: [
                tool(VocIcons.speaker, t('volume'), () => showPerson(context, peer)),
                tool(VocIcons.fullscreen, t('full_screen'), full),
                tool(VocIcons.close, t('stop_watching'), voc.closeWatch),
              ]),
            ),
          ),
        ]),
      );
    });
  }
}

/// 全屏看：双指缩放、双击放大、横屏；显示谁在说话，也能闭麦（第 110-C-11 条）
class WatchPage extends StatefulWidget {
  const WatchPage({super.key, required this.peer});
  final int peer;

  @override
  State<WatchPage> createState() => _WatchPageState();
}

class _WatchPageState extends State<WatchPage> with SingleTickerProviderStateMixin {
  bool _chrome = true;

  /// 双指缩放 / 拖动 / 双击放大（第 105 项「看得清」）
  final _zoom = TransformationController();
  late final AnimationController _anim = AnimationController(vsync: this, duration: const Duration(milliseconds: 220));
  Animation<Matrix4>? _zoomAnim;
  Offset? _tapAt;

  /// 强制横屏
  bool _landscape = false;
  bool _closing = false;

  @override
  void initState() {
    super.initState();
    voc.addListener(_changed);
    _anim.addListener(() {
      if (_zoomAnim != null) _zoom.value = _zoomAnim!.value;
    });
  }

  @override
  void dispose() {
    voc.removeListener(_changed);
    SystemChrome.setPreferredOrientations([]); // 回到默认：跟随手机方向
    SystemChrome.setEnabledSystemUIMode(SystemUiMode.edgeToEdge);
    _anim.dispose();
    _zoom.dispose();
    super.dispose();
  }

  void _changed() {
    if (!mounted || _closing) return;
    // 对方停了共享 / 离开了频道 / 我断线了：回到房间页
    if (voc.watchPeer != widget.peer) {
      _closing = true;
      Navigator.of(context).maybePop();
      return;
    }
    setState(() {});
  }

  /// 双击：没放大就在点的地方放大 2.5 倍，放大了就还原
  void _doubleTap() {
    final at = _tapAt ?? Offset.zero;
    final zoomed = _zoom.value.getMaxScaleOnAxis() > 1.01;
    final target = zoomed
        ? Matrix4.identity()
        : (Matrix4.identity()
          ..translateByDouble(-at.dx * 1.5, -at.dy * 1.5, 0, 1)
          ..scaleByDouble(2.5, 2.5, 2.5, 1));
    _zoomAnim = Matrix4Tween(begin: _zoom.value, end: target).animate(CurvedAnimation(parent: _anim, curve: Curves.easeOut));
    _anim.forward(from: 0);
  }

  void _toggleLandscape() {
    setState(() {
      _landscape = !_landscape;
      if (_landscape) _chrome = false;
    });
    SystemChrome.setPreferredOrientations(_landscape ? [DeviceOrientation.landscapeLeft, DeviceOrientation.landscapeRight] : []);
    SystemChrome.setEnabledSystemUIMode(_landscape ? SystemUiMode.immersiveSticky : SystemUiMode.edgeToEdge);
  }

  @override
  Widget build(BuildContext context) {
    final size = voc.videoSizes[widget.peer];
    final talking = voc.inChannel(voc.myChannel).where((u) => u.id != voc.me && voc.isSpeaking(u)).map((u) => u.name).toList();
    return AnnotatedRegion<SystemUiOverlayStyle>(
      value: SystemUiOverlayStyle.light.copyWith(statusBarColor: Colors.transparent, systemNavigationBarColor: Colors.black, systemNavigationBarIconBrightness: Brightness.light),
      child: Scaffold(
        backgroundColor: Colors.black,
        body: Stack(children: [
          Positioned.fill(
            child: GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: () {
                setState(() => _chrome = !_chrome);
                SystemChrome.setEnabledSystemUIMode(_chrome ? SystemUiMode.edgeToEdge : SystemUiMode.immersiveSticky);
              },
              onDoubleTapDown: (d) => _tapAt = d.localPosition,
              onDoubleTap: size == null ? null : _doubleTap,
              child: InteractiveViewer(transformationController: _zoom, minScale: 1, maxScale: 6, child: SizedBox.expand(child: _Picture(peer: widget.peer))),
            ),
          ),
          if (_chrome)
            Positioned(
              left: 0,
              right: 0,
              top: 0,
              child: SafeArea(
                bottom: false,
                child: Padding(
                  padding: const EdgeInsets.all(8),
                  child: Row(children: [
                    IcButton(VocIcons.back, tip: t('back'), color: Colors.white, onTap: () => Navigator.of(context).maybePop()),
                    Expanded(child: Align(alignment: Alignment.centerLeft, child: _Chip(peer: widget.peer))),
                    if (size != null) Text('${size.width.toInt()}×${size.height.toInt()}', style: const TextStyle(color: Color(0xFFC9CCD3), fontSize: F.tab)),
                    IcButton(VocIcons.rotate, tip: t('landscape'), color: _landscape ? context.c.speak : Colors.white, onTap: _toggleLandscape),
                  ]),
                ),
              ),
            ),
          // 谁在说话一直显示；按钮跟着上面的一起收起来
          Positioned(
            left: 0,
            right: 0,
            bottom: 0,
            child: SafeArea(
              top: false,
              child: Padding(
                padding: const EdgeInsets.all(10),
                child: Row(crossAxisAlignment: CrossAxisAlignment.end, children: [
                  Expanded(
                    child: talking.isEmpty
                        ? const SizedBox.shrink()
                        : Align(
                            alignment: Alignment.bottomLeft,
                            child: Container(
                              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 7),
                              decoration: BoxDecoration(color: _shade, borderRadius: context.look.rCtl),
                              child: Text(t('is_talking', {'x': talking.join(t('name_sep'))}), maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(color: Colors.white, fontSize: F.small, fontWeight: FontWeight.w600)),
                            ),
                          ),
                  ),
                  if (_chrome)
                    Tooltip(
                      message: t(voc.muted ? 'unmute' : 'mute'),
                      child: Material(
                        color: voc.muted ? context.c.badFill : _shade,
                        shape: const CircleBorder(),
                        child: InkWell(
                          customBorder: const CircleBorder(),
                          onTap: () => voc.cmd('mute', {'on': !voc.muted}),
                          child: SizedBox.square(dimension: 48, child: Center(child: Ic(voc.muted ? VocIcons.micOff : VocIcons.mic, size: 23, color: Colors.white))),
                        ),
                      ),
                    ),
                ]),
              ),
            ),
          ),
        ]),
      ),
    );
  }
}
