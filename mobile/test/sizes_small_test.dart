// 每一页在两种窄屏上，三种语言、正常和很大的字体：放不下（溢出）、报错就算失败（第 110 项）
import 'package:flutter/widgets.dart';

import 'fake.dart';

void main() {
  prepare();
  testSizes(const [('small', Size(320, 568)), ('phone', Size(360, 740))]);
}
