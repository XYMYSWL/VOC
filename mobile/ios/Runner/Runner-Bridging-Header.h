#import "GeneratedPluginRegistrant.h"

// VOC 的 Rust 层（libvoc_mobile.a，第 100 项）：画面的推 / 取
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

int64_t voc_video_pull(uint32_t peer, uint8_t *buf, size_t cap, uint32_t timeout_ms);
uint64_t voc_video_meta(uint32_t peer);
void voc_video_failed(uint32_t peer);
void voc_video_status(uint32_t peer, int32_t code);
void voc_share_audio_push(const int16_t *data, size_t samples, uint32_t channels, uint32_t rate);
void voc_share_push(const uint8_t *data, size_t len, bool key, uint8_t codec, uint32_t width, uint32_t height);
bool voc_share_key_requested(void);
uint32_t voc_share_target_bps(void);
