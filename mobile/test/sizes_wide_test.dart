// 每一页在横屏和平板上，三种语言、正常和很大的字体：放不下（溢出）、报错就算失败（第 110 项）
import 'package:flutter/widgets.dart';

import 'fake.dart';

void main() {
  prepare();
  testSizes(const [('land', Size(800, 360)), ('tablet', Size(820, 1180))]);
}
