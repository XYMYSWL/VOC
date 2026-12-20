// 看别人的屏幕共享 / 摄像头：手机的硬件解码器直接画到这个纹理上（第 100 项）
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'main.dart';
import 'strings.dart';

class WatchPage extends StatefulWidget {
  const WatchPage({super.key, required this.peer, required this.name});
  final int peer;
  final String name;

  @override
  State<WatchPage> createState() => _WatchPageState();
}

class _WatchPageState extends State<WatchPage> {
  int? _texture;
  String? _error;
  bool _chrome = true;

  @override
  void initState() {
    super.initState();
    voc.addListener(_changed);
    SystemChrome.setPreferredOrientations([]); // 看画面时可以横过来
    voc.watchStart(widget.peer).then((tex) {
      if (!mounted) return;
      setState(() => tex == null ? _error = t('watch_failed') : _texture = tex);
    });
  }

  @override
  void dispose() {
    voc.removeListener(_changed);
    voc.watchStop(widget.peer);
    SystemChrome.setEnabledSystemUIMode(SystemUiMode.edgeToEdge);
    super.dispose();
  }

  void _changed() {
    if (!mounted) return;
    // 对方停了共享 / 离开了频道 / 我断线了：关掉
    final still = voc.screen == 'main' && voc.users.any((u) => u.id == widget.peer && u.sharing && u.channel == voc.myChannel);
    if (!still) {
      Navigator.of(context).maybePop();
      return;
    }
    setState(() {});
  }

  /// 一直没画面时说清卡在哪一步（第 105 项诊断）
  String? _diag() {
    final d = voc.watchDiag(widget.peer);
    if (d == null) return null;
    final rx = (d['rx_frags'] as num?)?.toInt() ?? 0;
    final pulled = (d['pulled'] as num?)?.toInt() ?? 0;
    final decoded = (d['decoded'] as num?)?.toInt() ?? 0;
    final errors = (d['errors'] as num?)?.toInt() ?? 0;
    if (rx == 0) return t('diag_no_data');
    if (pulled == 0) return t('diag_wait_key', {'n': rx, 'k': d['key_requests'] ?? 0});
    if (decoded == 0 && errors > 0) return t('diag_decode_err', {'n': pulled, 'c': d['codec'] ?? '?', 'e': d['err'] ?? 0});
    if (decoded == 0) return t('diag_decoding', {'n': pulled, 'c': d['codec'] ?? '?'});
    return null;
  }

  @override
  Widget build(BuildContext context) {
    final size = voc.videoSizes[widget.peer];
    final ratio = size == null || size.height == 0 ? 16 / 9 : size.width / size.height;
    return Scaffold(
      backgroundColor: Colors.black,
      body: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: () {
          setState(() => _chrome = !_chrome);
          SystemChrome.setEnabledSystemUIMode(_chrome ? SystemUiMode.edgeToEdge : SystemUiMode.immersiveSticky);
        },
        child: Stack(children: [
          Center(
            child: _texture == null
                ? (_error != null ? Text(_error!, style: const TextStyle(color: VocColors.danger)) : const CircularProgressIndicator())
                : AspectRatio(aspectRatio: ratio, child: Texture(textureId: _texture!)),
          ),
          if (_texture != null && size == null)
            Positioned(
              left: 24,
              right: 24,
              bottom: 40,
              child: Column(mainAxisSize: MainAxisSize.min, children: [
                Text(t('waiting_video'), style: const TextStyle(color: VocColors.dim)),
                if (_diag() != null) ...[
                  const SizedBox(height: 6),
                  Text(_diag()!, textAlign: TextAlign.center, style: const TextStyle(color: VocColors.dim, fontSize: 12)),
                ],
              ]),
            ),
          if (_chrome)
            Positioned(
              left: 0,
              right: 0,
              top: 0,
              child: SafeArea(
                child: Row(children: [
                  IconButton(icon: const Icon(Icons.arrow_back_rounded, color: Colors.white), onPressed: () => Navigator.of(context).maybePop()),
                  Expanded(child: Text(t('watching_x', {'x': widget.name}), overflow: TextOverflow.ellipsis, style: const TextStyle(color: Colors.white, fontSize: 16))),
                  if (size != null) Padding(padding: const EdgeInsets.only(right: 16), child: Text('${size.width.toInt()}×${size.height.toInt()}', style: const TextStyle(color: VocColors.dim, fontSize: 12))),
                ]),
              ),
            ),
        ]),
      ),
    );
  }
}
