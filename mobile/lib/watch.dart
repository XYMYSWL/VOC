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
            Positioned(left: 0, right: 0, bottom: 40, child: Center(child: Text(t('waiting_video'), style: const TextStyle(color: VocColors.dim)))),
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
