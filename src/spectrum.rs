//! 只保留最近一个分析窗口。频带用于显示，线性电平可独立用于电平表。

use rustfft::{num_complex::Complex, Fft, FftPlanner};
use std::{collections::VecDeque, f32::consts::TAU, io, sync::Arc};

pub const BANDS: usize = 32;

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Frame {
    /// 40 Hz 到 min(16 kHz, 采样率的一半)，按对数分布。−72 到 0 dBFS 映射为 0 到 1。
    pub bands: Vec<f32>,
    /// 双声道所有样本的线性均方根，范围为 0 到 1。
    pub rms: f32,
}

impl Default for Frame {
    fn default() -> Self {
        Self {
            bands: vec![0.0; BANDS],
            rms: 0.0,
        }
    }
}

pub struct Analyzer {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    normalization: f32,
    edges: [f32; BANDS + 1],
    samples: VecDeque<[f32; 2]>,
    pending: usize,
    buffer: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    power: Vec<f32>,
}

impl Analyzer {
    /// 接受 8 kHz 到 384 kHz。48 kHz 时使用 4096 点 Hann 窗，每半窗可输出一次。
    pub fn new(sample_rate: u32) -> io::Result<Self> {
        if !(8_000..=384_000).contains(&sample_rate) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let size = (sample_rate / 16).next_power_of_two() as usize;
        let fft = FftPlanner::new().plan_fft_forward(size);
        let window: Vec<_> = (0..size)
            .map(|i| 0.5 - 0.5 * (TAU * i as f32 / size as f32).cos())
            .collect();
        let normalization = 1.0 / (size as f32 * window.iter().map(|x| x * x).sum::<f32>());
        let rate = sample_rate as f32;
        let high = 16_000.0_f32.min(rate * 0.5);
        let edges = std::array::from_fn(|i| {
            let hz = 40.0 * (high / 40.0).powf(i as f32 / BANDS as f32);
            hz * size as f32 / rate
        });
        Ok(Self {
            scratch: vec![Complex::default(); fft.get_inplace_scratch_len()],
            fft,
            window,
            normalization,
            edges,
            samples: VecDeque::with_capacity(size),
            pending: 0,
            buffer: vec![Complex::default(); size],
            power: vec![0.0; size / 2 + 1],
        })
    }

    /// 换源或数据中断后丢弃之前的样本，保留 FFT 计划。
    pub fn reset(&mut self) {
        self.samples.clear();
        self.pending = 0;
    }

    /// 输入交替排列的左右声道样本对，单声道可传入 [x, x]。一次调用最多返回最新一帧。
    pub fn push(&mut self, samples: impl IntoIterator<Item = [f32; 2]>) -> Option<Frame> {
        let size = self.fft.len();
        for pair in samples {
            if self.samples.len() == size {
                self.samples.pop_front();
            }
            self.samples.push_back(pair.map(|sample| {
                if sample.is_finite() {
                    sample.clamp(-1.0, 1.0)
                } else {
                    0.0
                }
            }));
            self.pending += 1;
        }
        if self.samples.len() < size || self.pending < size / 2 {
            return None;
        }
        self.pending %= size / 2;
        Some(self.analyze())
    }

    fn analyze(&mut self) -> Frame {
        let mut energy = 0.0;
        self.power.fill(0.0);
        // 先分声道计算，再合并功率，避免反相的左右声道相互抵消。
        for channel in 0..2 {
            for ((bin, pair), weight) in self.buffer.iter_mut().zip(&self.samples).zip(&self.window)
            {
                let value = pair[channel];
                energy += value * value;
                *bin = Complex::new(value * weight, 0.0);
            }
            self.fft
                .process_with_scratch(&mut self.buffer, &mut self.scratch);
            for (power, bin) in self.power.iter_mut().zip(&self.buffer) {
                *power += bin.norm_sqr();
            }
        }
        let bands = self
            .edges
            .windows(2)
            .map(|range| {
                // 按区间重叠长度给边界频点分配能量，窄低频段也能得到连续的输出。
                let (low, high) = (range[0], range[1]);
                let first = low.round() as usize;
                let last = (high.round() as usize).min(self.power.len() - 1);
                let power: f32 = (first..=last)
                    .map(|index| {
                        let bin = index as f32;
                        let overlap = high.min(bin + 0.5) - low.max(bin - 0.5);
                        self.power[index] * overlap
                    })
                    .sum();
                // 单边谱的两倍功率与双声道取平均的系数相抵。
                let db = 10.0 * (power * self.normalization).max(1e-12).log10();
                ((db + 72.0) / 72.0).clamp(0.0, 1.0)
            })
            .collect();
        Frame {
            bands,
            rms: (energy / (self.samples.len() * 2) as f32).sqrt(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, frequency: f32, amplitude: f32) -> Frame {
        let mut analyzer = Analyzer::new(rate).unwrap();
        let signal = (0..analyzer.fft.len()).map(|i| {
            let value = amplitude * (TAU * frequency * i as f32 / rate as f32).sin();
            [value, -value]
        });
        analyzer.push(signal).unwrap()
    }

    #[test]
    fn anti_phase_stereo_preserves_rms_and_halving_amplitude_costs_six_db() {
        let full = tone(48_000, 1500.0, 1.0);
        let half = tone(48_000, 1500.0, 0.5);
        assert!((full.rms - 0.5_f32.sqrt()).abs() < 0.001);
        assert!((half.rms - full.rms * 0.5).abs() < 0.001);
        let peak = |frame: &Frame| frame.bands.iter().copied().fold(0.0, f32::max);
        assert!(((peak(&full) - peak(&half)) * 72.0 - 6.02).abs() < 0.01);
    }

    #[test]
    fn peak_follows_frequency_at_different_sample_rates() {
        for rate in [44_100, 48_000, 96_000] {
            for hz in [125.0, 1000.0, 8000.0] {
                let frame = tone(rate, hz, 0.7);
                let (index, amplitude) = frame
                    .bands
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.total_cmp(b.1))
                    .unwrap();
                assert!(*amplitude > 0.8);
                let band = BANDS as f32 * (hz / 40.0).ln() / (16000.0_f32 / 40.0).ln();
                assert_eq!(index, band.floor() as usize);
            }
        }
    }

    #[test]
    fn packet_boundaries_and_reset_do_not_expose_stale_samples() {
        let mut analyzer = Analyzer::new(48_000).unwrap();
        assert!(analyzer.push([[1.0, 0.0]; 4095]).is_none());
        let first = analyzer.push([[1.0, 0.0]]).unwrap();
        assert!((first.rms - 0.5_f32.sqrt()).abs() < 0.001);
        assert!(analyzer.push([[0.0; 2]; 2047]).is_none());
        assert_eq!(analyzer.push([[0.0; 2]]).unwrap().rms, 0.5);
        analyzer.reset();
        assert!(analyzer.push([[0.0; 2]; 2048]).is_none());
        assert_eq!(analyzer.push([[0.0; 2]; 2048]), Some(Frame::default()));
    }

    #[test]
    fn invalid_samples_and_rates_have_defined_results() {
        assert!(Analyzer::new(0).is_err());
        let mut analyzer = Analyzer::new(8000).unwrap();
        let frame = analyzer.push([[f32::NAN, f32::INFINITY]; 512]).unwrap();
        assert_eq!(frame, Frame::default());
        let frame = analyzer.push([[5.0, -2.0]; 512]).unwrap();
        assert_eq!(frame.rms, 1.0);
        assert!(frame.bands.iter().all(|x| (0.0..=1.0).contains(x)));
    }
}
