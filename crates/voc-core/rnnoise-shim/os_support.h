/* VOC：RNNoise 0.2 发布包里缺的 os_support.h（第 100 项）。手机的 ARM 版要编 vec_neon.h，它包含这个文件。
 * 只给出 RNNoise 用到的 OPUS_CLEAR，写法和 libopus 的 os_support.h 一样。 */
#ifndef OS_SUPPORT_H
#define OS_SUPPORT_H
#include <string.h>
#define OPUS_CLEAR(dst, n) (memset((dst), 0, (n)*sizeof(*(dst))))
#endif
