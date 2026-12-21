//! 回声消除：不戴耳机时，扬声器里队友的声音会被麦克风收进去再发回去（队友听到自己的回声）。
//! 用 sonora（WebRTC AEC3 的纯 Rust 实现）：
//! - 播放端（声卡输出回调）把即将播放的 48 kHz 混音切成 10 ms 一帧，放进一个队列（`push_render`）；
//! - 编码线程处理每一帧麦克风之前，先把这些「远端参考」喂给回声消除器，再从麦克风信号里减掉回声。
//! 在 RNNoise 降噪之前处理。

use sonora::config::EchoCanceller as EcConfig;
use sonora::{AudioProcessing, Config, StreamConfig};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::Mutex;

/// 回声消除处理的帧长：10 ms @ 48 kHz
pub const AEC_FRAME: usize = 480;
const AEC_RATE: usize = 48_000;
/// 播放到采集的大致延迟（两边声卡缓冲），AEC3 会在此基础上自己估计
const DELAY_HINT_MS: i32 = 30;

/// 播放端写入远端参考的通道，每个回声消除器一个，都会收到同样的参考。
/// 以前只有一个：再建一个就把前一个的抢走，前一个从此消不掉回声（第 108-10 项）
static RENDER_TX: Mutex<Vec<SyncSender<Vec<f32>>>> = Mutex::new(Vec::new());

/// 播放端调用：即将播放的一帧（10 ms，48 kHz 单声道）。在声卡回调里调用，不阻塞。
pub fn push_render(frame: Vec<f32>) {
    if let Ok(mut g) = RENDER_TX.try_lock() {
        // 回声消除器已经没了（接收端断开）的顺手去掉
        g.retain(|tx| !matches!(tx.try_send(frame.clone()), Err(TrySendError::Disconnected(_))));
    }
}

pub struct EchoCanceller {
    apm: AudioProcessing,
    /// 立体声麦克风用的（两个采集声道，第 104 项）：要用时才建，参考信号两边都喂
    apm2: Option<AudioProcessing>,
    render_rx: Receiver<Vec<f32>>,
    out: Vec<f32>,
    out2: Vec<f32>,
}

impl EchoCanceller {
    /// 创建并接上播放端的参考
    pub fn new() -> Self {
        let (tx, rx) = sync_channel(64);
        RENDER_TX.lock().unwrap().push(tx);
        Self::with_receiver(rx)
    }

    fn with_receiver(render_rx: Receiver<Vec<f32>>) -> Self {
        Self { apm: Self::build(1), apm2: None, render_rx, out: vec![0.0; AEC_FRAME], out2: vec![0.0; AEC_FRAME] }
    }

    fn build(capture_channels: u16) -> AudioProcessing {
        let config = Config { echo_canceller: Some(EcConfig::default()), ..Default::default() };
        let mut apm = AudioProcessing::builder()
            .config(config)
            .capture_config(StreamConfig::new(AEC_RATE as u32, capture_channels))
            .render_config(StreamConfig::new(AEC_RATE as u32, 1))
            .build();
        let _ = apm.set_stream_delay_ms(DELAY_HINT_MS);
        apm
    }

    /// 把积压的远端参考都喂进去
    fn feed_render(&mut self) {
        while let Ok(r) = self.render_rx.try_recv() {
            self.render(&r);
        }
    }

    fn render(&mut self, frame: &[f32]) {
        if frame.len() != AEC_FRAME {
            return;
        }
        let mut sink = [0.0f32; AEC_FRAME];
        let _ = self.apm.process_render_f32(&[frame], &mut [&mut sink[..]]);
        if let Some(a) = self.apm2.as_mut() {
            let _ = a.process_render_f32(&[frame], &mut [&mut sink[..]]);
        }
    }

    /// 立体声麦克风的一帧（左右各 480 个样本），原地去掉回声（第 104 项）
    pub fn process_stereo(&mut self, l: &mut [f32], r: &mut [f32]) {
        if self.apm2.is_none() {
            self.apm2 = Some(Self::build(2));
        }
        self.feed_render();
        if l.len() != AEC_FRAME || r.len() != AEC_FRAME {
            return;
        }
        let Some(a) = self.apm2.as_mut() else { return };
        if a.process_capture_f32(&[&*l, &*r], &mut [&mut self.out[..], &mut self.out2[..]]).is_ok() {
            l.copy_from_slice(&self.out);
            r.copy_from_slice(&self.out2);
        }
    }

    /// 处理一帧麦克风（480 个样本），原地去掉回声
    pub fn process(&mut self, mic: &mut [f32]) {
        self.feed_render();
        if mic.len() != AEC_FRAME {
            return;
        }
        if self.apm.process_capture_f32(&[&*mic], &mut [&mut self.out[..]]).is_ok() {
            mic.copy_from_slice(&self.out);
        }
    }

    /// 关闭回声消除时也要把参考队列清掉，免得重新打开时用到旧数据
    pub fn discard_render(&mut self) {
        while self.render_rx.try_recv().is_ok() {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn energy_db(x: &[f32]) -> f32 {
        let e: f32 = x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32;
        10.0 * (e + 1e-12).log10()
    }

    /// 第 108-10 项：再建一个回声消除器，前一个照样消得掉；扔掉的不再占着
    #[test]
    fn second_canceller_does_not_starve_the_first() {
        let mut first = EchoCanceller::new();
        let mut second = EchoCanceller::new();
        drop(EchoCanceller::new());
        let mut seed = 42u32;
        let mut far = vec![0.0f32; AEC_FRAME * 700];
        for (i, v) in far.iter_mut().enumerate() {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let n = (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0;
            *v = n * 0.3 * (0.5 + 0.5 * (std::f32::consts::TAU * 3.0 * i as f32 / AEC_RATE as f32).sin());
        }
        let delay = 30 * AEC_RATE / 1000;
        let (mut before, mut a, mut b) = (Vec::new(), Vec::new(), Vec::new());
        for k in 4..700 {
            let at = k * AEC_FRAME;
            push_render(far[at..at + AEC_FRAME].to_vec());
            let echo: Vec<f32> = far[at - delay..at - delay + AEC_FRAME].iter().map(|v| v * 0.4).collect();
            let (mut x, mut y) = (echo.clone(), echo.clone());
            first.process(&mut x);
            second.process(&mut y);
            if k >= 500 {
                before.extend(echo);
                a.extend(x);
                b.extend(y);
            }
        }
        let cut = |v: &[f32]| energy_db(&before) - energy_db(v);
        println!("回声压低：第一个 {:.1} dB，第二个 {:.1} dB", cut(&a), cut(&b));
        assert!(cut(&a) > 20.0 && cut(&b) > 20.0, "{:.1} {:.1}", cut(&a), cut(&b));
        assert_eq!(RENDER_TX.lock().unwrap().len(), 2, "the dropped one is forgotten");
    }

    /// 第 104 项：立体声麦克风两个声道（回声大小不一样）一起消，都要压低 15 dB 以上
    #[test]
    fn cancels_echo_on_both_stereo_channels() {
        let (_tx, rx) = sync_channel(1);
        let mut ec = EchoCanceller::with_receiver(rx);
        let delay = 30 * AEC_RATE / 1000;
        let mut seed = 777u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
        };
        let secs = 8;
        let n = secs * AEC_RATE;
        let far: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / AEC_RATE as f32;
                noise() * 0.3 * (0.5 + 0.5 * (std::f32::consts::TAU * 3.0 * t).sin())
            })
            .collect();
        let echo = |i: usize, g: f32| if i >= delay { far[i - delay] * g } else { 0.0 };
        let (mut bl, mut br, mut al, mut ar) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for f in 0..n / AEC_FRAME {
            ec.render(&far[f * AEC_FRAME..(f + 1) * AEC_FRAME]);
            let mut l: Vec<f32> = (0..AEC_FRAME).map(|k| echo(f * AEC_FRAME + k, 0.5)).collect();
            let mut r: Vec<f32> = (0..AEC_FRAME).map(|k| echo(f * AEC_FRAME + k, 0.3)).collect();
            let late = f * AEC_FRAME > (secs - 2) * AEC_RATE;
            if late {
                bl.extend_from_slice(&l);
                br.extend_from_slice(&r);
            }
            ec.process_stereo(&mut l, &mut r);
            if late {
                al.extend_from_slice(&l);
                ar.extend_from_slice(&r);
            }
        }
        let (el, er) = (energy_db(&bl) - energy_db(&al), energy_db(&br) - energy_db(&ar));
        println!("左声道压低 {el:.1} dB，右声道 {er:.1} dB");
        assert!(el > 15.0 && er > 15.0, "stereo echo only reduced by {el:.1} / {er:.1} dB");
    }

    /// 模拟外放：麦克风收到的是扬声器声音延迟 30 ms、衰减一半、再加一点房间混响。
    /// 收敛后，回声应被压低 15 dB 以上；近端（自己说话）不应被消掉。
    #[test]
    fn cancels_simulated_speaker_echo() {
        let (_tx, rx) = sync_channel(1);
        let mut ec = EchoCanceller::with_receiver(rx);
        let delay = 30 * AEC_RATE / 1000;
        // 远端：类似语音的调幅噪声
        let mut seed = 12345u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
        };
        let secs = 8;
        let n = secs * AEC_RATE;
        let far: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / AEC_RATE as f32;
                let env = 0.5 + 0.5 * (std::f32::consts::TAU * 3.0 * t).sin();
                noise() * 0.3 * env
            })
            .collect();
        let echo = |i: usize| -> f32 {
            let a = if i >= delay { far[i - delay] * 0.5 } else { 0.0 };
            let b = if i >= delay + 240 { far[i - delay - 240] * 0.15 } else { 0.0 };
            a + b
        };
        let mut before = Vec::new();
        let mut after = Vec::new();
        for f in 0..n / AEC_FRAME {
            let r = &far[f * AEC_FRAME..(f + 1) * AEC_FRAME];
            ec.render(r);
            let mut mic: Vec<f32> = (0..AEC_FRAME).map(|k| echo(f * AEC_FRAME + k)).collect();
            if f * AEC_FRAME > (secs - 2) * AEC_RATE {
                before.extend_from_slice(&mic);
            }
            ec.process(&mut mic);
            if f * AEC_FRAME > (secs - 2) * AEC_RATE {
                after.extend_from_slice(&mic);
            }
        }
        let erle = energy_db(&before) - energy_db(&after);
        println!("回声被压低 {erle:.1} dB");
        assert!(erle > 15.0, "echo only reduced by {erle:.1} dB");

        // 没有远端声音时，自己说话照常通过
        let mut near: Vec<f32> = (0..AEC_FRAME * 100).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        let e_in = energy_db(&near[AEC_FRAME * 50..]);
        for c in near.chunks_mut(AEC_FRAME) {
            ec.render(&[0.0; AEC_FRAME]);
            ec.process(c);
        }
        let e_out = energy_db(&near[AEC_FRAME * 50..]);
        assert!(e_in - e_out < 6.0, "near-end speech attenuated by {:.1} dB", e_in - e_out);
    }
}
