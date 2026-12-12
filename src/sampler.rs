pub fn segment_area(start: f64, end: f64, pos: f64, smooth: bool) -> f64 {
    if smooth {
        let p3 = pos * pos * pos;
        start * pos + (end - start) * (p3 - 0.5 * p3 * pos)
    } else {
        start * pos + 0.5 * (end - start) * pos * pos
    }
}

pub fn segment_density(start: f64, end: f64, pos: f64, smooth: bool) -> f64 {
    if smooth {
        start + (end - start) * pos * pos * (3.0 - 2.0 * pos)
    } else {
        start + (end - start) * pos
    }
}

pub struct CurveSampler {
    curve: Vec<f64>,
    cdf: Vec<f64>,
    total: f64,
    smooth: bool,
}

impl CurveSampler {
    pub fn new(curve: &[f32], smooth: bool) -> Self {
        let mut values = if curve.len() >= 2 {
            curve
                .iter()
                .map(|v| {
                    if v.is_finite() {
                        v.to_string().parse::<f64>().unwrap_or(0.0).clamp(0.0, 1.0)
                    } else {
                        0.0
                    }
                })
                .collect::<Vec<_>>()
        } else {
            vec![0.5, 0.5]
        };

        let mut cdf = vec![0.0; values.len()];
        let mut total = 0.0;
        for i in 0..values.len() - 1 {
            total += (values[i] + values[i + 1]) * 0.5;
            cdf[i + 1] = total;
        }

        if total <= f64::EPSILON {
            values.fill(1.0);
            total = (values.len() - 1) as f64;
            for (i, c) in cdf.iter_mut().enumerate() {
                *c = i as f64;
            }
        }

        for c in &mut cdf {
            *c /= total;
        }

        Self { curve: values, cdf, total, smooth }
    }

    pub fn curve(&self) -> &[f64] {
        &self.curve
    }

    pub fn cdf(&self) -> &[f64] {
        &self.cdf
    }

    pub fn total(&self) -> f64 {
        self.total
    }

    pub fn sample(&self, u: f64) -> f64 {
        let r = if u.is_finite() { u.clamp(0.0, 1.0 - 1e-12) } else { 0.5 };
        let last = self.cdf.len() - 2;
        let i = self.cdf.partition_point(|&c| c <= r).saturating_sub(1).min(last);
        let a = self.curve[i];
        let b = self.curve[i + 1];
        let target = (r - self.cdf[i]) * self.total;
        let (mut low, mut high, mut pos) = (0.0, 1.0, 0.5);
        for _ in 0..24 {
            let miss = segment_area(a, b, pos, self.smooth) - target;
            if miss.abs() < 1e-13 {
                break;
            }
            if miss < 0.0 {
                low = pos;
            } else {
                high = pos;
            }
            let slope = segment_density(a, b, pos, self.smooth);
            let next = if slope > 1e-12 { pos - miss / slope } else { 0.0 };
            pos = if next > low && next < high { next } else { (low + high) * 0.5 };
        }
        let t = pos;
        (i as f64 + t) / (self.curve.len() - 1) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stratified(s: &CurveSampler, n: usize) -> Vec<f64> {
        (0..n).map(|k| s.sample((k as f64 + 0.5) / n as f64)).collect()
    }

    fn bisect_reference(s: &CurveSampler, u: f64) -> f64 {
        let r = u.clamp(0.0, 1.0 - 1e-12);
        let last = s.cdf.len() - 2;
        let i = s.cdf.partition_point(|&c| c <= r).saturating_sub(1).min(last);
        let (a, b) = (s.curve[i], s.curve[i + 1]);
        let target = (r - s.cdf[i]) * s.total;
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..60 {
            let t = (lo + hi) * 0.5;
            if segment_area(a, b, t, s.smooth) < target {
                lo = t;
            } else {
                hi = t;
            }
        }
        (i as f64 + (lo + hi) * 0.5) / (s.curve.len() - 1) as f64
    }

    #[test]
    fn newton_matches_bisection() {
        let curves: [&[f32]; 3] = [
            &[0.0, 0.2, 1.0, 0.0, 0.0, 0.7, 0.1],
            &[1.0, 0.0, 1.0, 0.0, 1.0],
            &[0.02, 0.9, 0.9, 0.05, 0.4, 1.0, 0.0, 0.3],
        ];
        for curve in curves {
            for smooth in [false, true] {
                let s = CurveSampler::new(curve, smooth);
                for k in 0..4000 {
                    let u = (k as f64 + 0.5) / 4000.0;
                    assert!((s.sample(u) - bisect_reference(&s, u)).abs() < 1e-6);
                }
            }
        }
    }

    #[test]
    fn flat_curve_is_uniform() {
        for smooth in [false, true] {
            let s = CurveSampler::new(&[0.5; 8], smooth);
            let v = stratified(&s, 2000);
            let mean = v.iter().sum::<f64>() / v.len() as f64;
            assert!((mean - 0.5).abs() < 0.005);
        }
    }

    #[test]
    fn samples_are_monotonic_and_bounded() {
        for smooth in [false, true] {
            let s = CurveSampler::new(&[0.0, 0.2, 1.0, 0.0, 0.0, 0.7, 0.1], smooth);
            let v = stratified(&s, 3000);
            assert!(v.windows(2).all(|w| w[1] >= w[0]));
            assert!(v.iter().all(|x| (0.0..=1.0).contains(x)));
        }
    }

    #[test]
    fn zero_density_gap_is_never_sampled() {
        let s = CurveSampler::new(&[1.0, 1.0, 0.0, 0.0, 1.0, 1.0], false);
        let v = stratified(&s, 4000);
        assert!(v.iter().all(|x| *x <= 0.4 + 1e-9 || *x >= 0.6 - 1e-9));
    }
}
