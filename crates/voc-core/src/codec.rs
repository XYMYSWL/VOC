//! 屏幕共享 / 摄像头用的视频格式（第 100 项从 mf/enc.rs 挪出来：手机版也要用，不依赖 Windows）。

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    H264,
    Hevc,
    Av1,
}

impl Codec {
    /// 协议里的编号（见 voc_proto::udp::CODEC_*）
    pub fn id(self) -> u8 {
        match self {
            Codec::H264 => voc_proto::udp::CODEC_H264,
            Codec::Hevc => voc_proto::udp::CODEC_HEVC,
            Codec::Av1 => voc_proto::udp::CODEC_AV1,
        }
    }

    pub fn from_id(id: u8) -> Codec {
        match id {
            voc_proto::udp::CODEC_HEVC => Codec::Hevc,
            voc_proto::udp::CODEC_AV1 => Codec::Av1,
            _ => Codec::H264,
        }
    }

    /// 能力上报用的名字
    pub fn key(self) -> &'static str {
        match self {
            Codec::H264 => "h264",
            Codec::Hevc => "hevc",
            Codec::Av1 => "av1",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Codec::H264 => "H.264",
            Codec::Hevc => "HEVC",
            Codec::Av1 => "AV1",
        }
    }

    /// 同等画质下相对 H.264 的码率系数（越省带宽越小）
    pub fn bitrate_factor(self) -> f32 {
        match self {
            Codec::H264 => 1.0,
            Codec::Hevc => 0.75,
            Codec::Av1 => 0.6,
        }
    }
}
