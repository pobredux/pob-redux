//! WSOLA changes speech duration without changing pitch.

const WINDOW_MS: usize = 30;
const SEEK_MS: usize = 10;

pub struct Stretcher {
    speed: f64,
    win: usize,
    hop: usize,
    seek: usize,
    window: Vec<f32>,
    input: Vec<f32>,
    base: usize,
    next: f64,
    prev: Option<usize>,
    ola: Vec<f32>,
    received: usize,
    produced: usize,
}

impl Stretcher {
    pub fn new(rate: u32, speed: f32) -> Self {
        let win = (rate as usize * WINDOW_MS / 1000).max(32) & !1;
        let window = (0..win).map(|i| (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / win as f64).cos()) as f32).collect();
        Stretcher {
            speed: speed.clamp(0.5, 2.0) as f64,
            win,
            hop: win / 2,
            seek: (rate as usize * SEEK_MS / 1000).max(4),
            window,
            input: Vec::new(),
            base: 0,
            next: 0.0,
            prev: None,
            ola: vec![0.0; win],
            received: 0,
            produced: 0,
        }
    }

    fn bypass(&self) -> bool {
        (self.speed - 1.0).abs() < 0.01
    }

    pub fn push(&mut self, samples: &[f32]) -> Vec<f32> {
        if self.bypass() {
            return samples.to_vec();
        }
        self.received += samples.len();
        self.input.extend_from_slice(samples);
        self.run(self.received)
    }

    pub fn flush(&mut self) -> Vec<f32> {
        if self.bypass() {
            return Vec::new();
        }
        let end = self.received;
        let before = self.produced;
        self.input.extend(std::iter::repeat_n(0.0, self.win + 2 * self.seek));
        let mut out = self.run(end + self.win + 2 * self.seek);
        let tail = self.win - self.hop;
        out.extend_from_slice(&self.ola[..tail]);
        self.ola.iter_mut().for_each(|x| *x = 0.0);
        let total = before + out.len();
        let want = (end as f64 / self.speed).round() as usize;
        if total > want {
            out.truncate(out.len().saturating_sub(total - want));
        }
        self.produced = want.min(total);
        out
    }

    fn run(&mut self, limit: usize) -> Vec<f32> {
        let mut out = Vec::new();
        loop {
            let nominal = self.next.round() as usize;
            let lo = nominal.saturating_sub(self.seek);
            if nominal + self.seek + self.win > limit.min(self.base + self.input.len()) {
                break;
            }
            let start = match self.prev {
                None => nominal,
                Some(p) => {
                    let natural = p + self.hop;
                    let mut best = (f32::MIN, nominal);
                    for cand in lo.max(self.base)..=nominal + self.seek {
                        let a = &self.input[cand - self.base..cand - self.base + self.hop];
                        let b = &self.input[natural - self.base..natural - self.base + self.hop];
                        let score: f32 = a.iter().zip(b).step_by(2).map(|(x, y)| x * y).sum();
                        if score > best.0 {
                            best = (score, cand);
                        }
                    }
                    best.1
                }
            };
            let frame = &self.input[start - self.base..start - self.base + self.win];
            for ((o, x), w) in self.ola.iter_mut().zip(frame).zip(&self.window) {
                *o += x * w;
            }
            out.extend_from_slice(&self.ola[..self.hop]);
            self.ola.drain(..self.hop);
            self.ola.extend(std::iter::repeat_n(0.0, self.hop));
            self.prev = Some(start);
            self.next += self.hop as f64 * self.speed;
            // Keep what the next search and its natural continuation can still reach.
            let keep = (self.next.round() as usize).saturating_sub(self.seek).min(start + self.hop);
            if keep > self.base {
                self.input.drain(..keep - self.base);
                self.base = keep;
            }
        }
        self.produced += out.len();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(rate: u32, hz: f32, secs: f32) -> Vec<f32> {
        (0..(rate as f32 * secs) as usize).map(|i| (2.0 * std::f32::consts::PI * hz * i as f32 / rate as f32).sin() * 0.5).collect()
    }

    fn crossings(x: &[f32]) -> usize {
        x.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count()
    }

    fn stretch(x: &[f32], rate: u32, speed: f32, chunk: usize) -> Vec<f32> {
        let mut s = Stretcher::new(rate, speed);
        let mut out: Vec<f32> = x.chunks(chunk).flat_map(|c| s.push(c)).collect();
        out.extend(s.flush());
        out
    }

    #[test]
    fn faster_keeps_the_pitch() {
        let rate = 48_000;
        let input = sine(rate, 220.0, 2.0);
        for speed in [1.3f32, 1.5, 0.8] {
            let out = stretch(&input, rate, speed, 4_800);
            let want = (input.len() as f32 / speed) as usize;
            assert!(out.len().abs_diff(want) < rate as usize / 50, "{speed}: {} vs {want}", out.len());
            let hz = crossings(&out) as f32 / (out.len() as f32 / rate as f32);
            assert!((hz - 220.0).abs() < 6.0, "{speed}: {hz} Hz");
        }
    }

    #[test]
    fn chunking_does_not_change_the_result() {
        let rate = 24_000;
        let input = sine(rate, 180.0, 1.0);
        assert_eq!(stretch(&input, rate, 1.3, 1_000), stretch(&input, rate, 1.3, 7_777));
    }

    #[test]
    fn normal_speed_is_untouched() {
        let input = sine(24_000, 300.0, 0.5);
        assert_eq!(stretch(&input, 24_000, 1.0, 999), input);
    }
}
