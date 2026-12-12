use std::f32::consts::TAU;
use std::fs;

pub const FALLBACK_LINK: &str = "https://en.wikipedia.org/wiki/Inverse_transform_sampling";

#[derive(Clone)]
pub enum Source {
    Formula(fn(f32) -> f32),
    Points(Vec<f32>),
}

#[derive(Clone)]
pub struct ProfileItem {
    pub name: String,
    pub group: String,
    pub info: String,
    pub link: String,
    pub source: Source,
    pub weight: f32,
    pub flip: bool,
}

impl ProfileItem {
    pub fn is_custom(&self) -> bool {
        matches!(self.source, Source::Points(_))
    }

    pub fn curve_at(&self, n: usize) -> Vec<f32> {
        let mut curve = self.raw_curve(n);
        if self.flip {
            curve.reverse();
        }
        curve
    }

    fn raw_curve(&self, n: usize) -> Vec<f32> {
        match &self.source {
            Source::Points(points) => resample_curve(points, n),
            Source::Formula(shape) => {
                let count = n.clamp(2, 256);
                let peak = (0..=512)
                    .map(|i| shape(i as f32 / 512.0))
                    .filter(|v| v.is_finite())
                    .fold(0.0f32, f32::max);
                if peak <= f32::EPSILON {
                    return vec![0.5; count];
                }
                (0..count)
                    .map(|i| clean_value(shape(i as f32 / (count - 1) as f32) / peak))
                    .collect()
            }
        }
    }
}

fn clean_value(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.5
    }
}

pub fn resample_curve(src: &[f32], n: usize) -> Vec<f32> {
    let count = n.clamp(2, 256);

    if src.is_empty() {
        return vec![0.5; count];
    }

    if src.len() == 1 {
        return vec![clean_value(src[0]); count];
    }

    let max_src = (src.len() - 1) as f32;
    let max_dst = (count - 1) as f32;

    (0..count)
        .map(|i| {
            let pos = (i as f32 / max_dst) * max_src;
            let idx = (pos.floor() as usize).min(src.len() - 2);
            let t = pos - idx as f32;
            let a = clean_value(src[idx]);
            let b = clean_value(src[idx + 1]);
            clean_value(a * (1.0 - t) + b * t)
        })
        .collect()
}

fn curve_area(curve: &[f32]) -> f32 {
    if curve.len() < 2 {
        return 0.0;
    }
    let sum: f32 = curve.windows(2).map(|w| (w[0] + w[1]) * 0.5).sum();
    sum / (curve.len() - 1) as f32
}

pub fn blend_profiles(items: &[ProfileItem], n: usize) -> Option<Vec<f32>> {
    let mut mix = vec![0.0f32; n.clamp(2, 256)];
    let mut used = false;

    for item in items.iter().filter(|p| p.weight > 0.0) {
        let curve = item.curve_at(n);
        let area = curve_area(&curve);
        if area <= f32::EPSILON {
            continue;
        }
        used = true;
        for (m, c) in mix.iter_mut().zip(&curve) {
            *m += item.weight * c / area;
        }
    }

    if !used {
        return None;
    }

    let peak = mix.iter().copied().fold(0.0f32, f32::max);
    if peak <= f32::EPSILON {
        return None;
    }
    Some(mix.into_iter().map(|v| clean_value(v / peak)).collect())
}

fn f_uniform(_x: f32) -> f32 {
    1.0
}

fn f_gaussian(x: f32) -> f32 {
    let z = (x - 0.5) / 0.18;
    (-0.5 * z * z).exp()
}

fn f_poisson(x: f32) -> f32 {
    let lambda = 3.5f32;
    let mut pmf = [0.0f32; 11];
    pmf[0] = (-lambda).exp();
    for k in 1..pmf.len() {
        pmf[k] = pmf[k - 1] * lambda / k as f32;
    }
    let pos = (x * 10.0).clamp(0.0, 10.0);
    let idx = (pos.floor() as usize).min(9);
    let t = pos - idx as f32;
    pmf[idx] * (1.0 - t) + pmf[idx + 1] * t
}

fn f_exponential(x: f32) -> f32 {
    (-4.0 * x).exp()
}

fn f_erlang(x: f32) -> f32 {
    x * x * (-9.0 * x).exp()
}

fn f_weibull(x: f32) -> f32 {
    x.powf(1.2) * (-(x / 0.4).powf(2.2)).exp()
}

fn f_gamma(x: f32) -> f32 {
    x.powf(2.5) * (-x / 0.13).exp()
}

fn f_beta(x: f32) -> f32 {
    x.powf(2.0) * (1.0 - x).powf(2.8)
}

fn f_lognormal(x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    let t = x * 5.0;
    let z = (t.ln() - 0.3) / 0.55;
    (-0.5 * z * z).exp() / t
}

fn f_cauchy(x: f32) -> f32 {
    let z = (x - 0.5) / 0.1;
    1.0 / (1.0 + z * z)
}

fn f_triangular(x: f32) -> f32 {
    let mode = 0.55;
    if x < mode {
        x / mode
    } else {
        (1.0 - x) / (1.0 - mode)
    }
}

fn f_pareto(x: f32) -> f32 {
    (1.0 + 8.0 * x).powf(-1.8)
}

fn f_rayleigh(x: f32) -> f32 {
    x * (-x * x / (2.0 * 0.28 * 0.28)).exp()
}

fn f_geometric(x: f32) -> f32 {
    0.62f32.powf(10.0 * x)
}

fn f_laplace(x: f32) -> f32 {
    (-(x - 0.5).abs() / 0.12).exp()
}

fn f_bimodal(x: f32) -> f32 {
    let a = (x - 0.25) / 0.08;
    let b = (x - 0.75) / 0.1;
    (-0.5 * a * a).exp() + 0.8 * (-0.5 * b * b).exp()
}

fn f_arcsine(x: f32) -> f32 {
    1.0 / (x * (1.0 - x)).max(0.015).sqrt()
}

fn f_comb(x: f32) -> f32 {
    0.05 + (0.5 + 0.5 * (TAU * 3.0 * x).cos()).powi(4)
}

fn f_ramp(x: f32) -> f32 {
    0.05 + x
}

fn f_halfnormal(x: f32) -> f32 {
    let z = x / 0.35;
    (-0.5 * z * z).exp()
}

fn f_twin_spikes(x: f32) -> f32 {
    let a = (x - 0.3) / 0.04;
    let b = (x - 0.7) / 0.04;
    0.03 + (-0.5 * a * a).exp() + (-0.5 * b * b).exp()
}

fn f_drift(x: f32) -> f32 {
    (0.55 + 0.25 * (TAU * 1.3 * x + 0.5).sin() + 0.12 * (TAU * 2.7 * x + 1.2).sin()).max(0.02)
}

type PresetRow = (&'static str, &'static str, &'static str, &'static str, fn(f32) -> f32);

pub fn make_profiles() -> Vec<ProfileItem> {
    let base: &[PresetRow] = &[
        ("Uniform", "Flat", "Equal probability across the full range.", "https://en.wikipedia.org/wiki/Continuous_uniform_distribution", f_uniform),
        ("Gaussian", "Bell", "Values cluster near the center with thinner tails.", "https://en.wikipedia.org/wiki/Normal_distribution", f_gaussian),
        ("Poisson shape", "Event Count", "A preset shape inspired by event-count distributions.", "https://en.wikipedia.org/wiki/Poisson_distribution", f_poisson),
        ("Exponential shape", "Gap Time", "High probability near the low end, with a long right tail.", "https://en.wikipedia.org/wiki/Exponential_distribution", f_exponential),
        ("Erlang shape", "Gap Time", "A right-skewed shape with a more defined peak.", "https://en.wikipedia.org/wiki/Erlang_distribution", f_erlang),
        ("Weibull shape", "Rate Shift", "A flexible skewed shape for changing event rates.", "https://en.wikipedia.org/wiki/Weibull_distribution", f_weibull),
        ("Gamma shape", "Skewed", "A right-skewed curve with a gradual tail.", "https://en.wikipedia.org/wiki/Gamma_distribution", f_gamma),
        ("Beta shape", "Bounded Skew", "A bounded curve that peaks a little left of center.", "https://en.wikipedia.org/wiki/Beta_distribution", f_beta),
        ("Log-normal shape", "Human Rhythm", "A strong low-side peak with a longer high-side tail.", "https://en.wikipedia.org/wiki/Log-normal_distribution", f_lognormal),
        ("Cauchy shape", "Heavy Tail", "A sharp central peak with relatively heavy tails.", "https://en.wikipedia.org/wiki/Cauchy_distribution", f_cauchy),
        ("Triangular", "Linear", "A simple rise and fall around one peak.", "https://en.wikipedia.org/wiki/Triangular_distribution", f_triangular),
        ("Pareto-inspired", "Heavy Tail", "Many low values and fewer high values.", "https://en.wikipedia.org/wiki/Pareto_distribution", f_pareto),
        ("Rayleigh shape", "Skewed", "A right-skewed magnitude-style curve.", "https://en.wikipedia.org/wiki/Rayleigh_distribution", f_rayleigh),
        ("Geometric shape", "Event Count", "A steep fall-off after the first few steps.", "https://en.wikipedia.org/wiki/Geometric_distribution", f_geometric),
        ("Laplace shape", "Heavy Tail", "A sharp tent-like peak with long even tails.", "https://en.wikipedia.org/wiki/Laplace_distribution", f_laplace),
        ("Bimodal", "Two Peaks", "Two humps: one tight on the left, one wider on the right.", "https://en.wikipedia.org/wiki/Multimodal_distribution", f_bimodal),
        ("Arcsine shape", "Edge Heavy", "Values pile up near both ends of the range.", "https://en.wikipedia.org/wiki/Arcsine_distribution", f_arcsine),
        ("Comb", "Spiky", "Repeating narrow peaks with quiet gaps between them.", "https://en.wikipedia.org/wiki/Dirac_comb", f_comb),
        ("Ramp Up", "Linear", "Probability rises steadily toward the high end.", "https://en.wikipedia.org/wiki/Triangular_distribution", f_ramp),
        ("Half-normal", "Skewed", "A bell cut in half: strongest at the low end.", "https://en.wikipedia.org/wiki/Half-normal_distribution", f_halfnormal),
        ("Twin Spikes", "Spiky", "Two needle-thin peaks over a faint floor.", "https://en.wikipedia.org/wiki/Multimodal_distribution", f_twin_spikes),
        ("Smooth Drift", "Wave", "A smooth wave-like density pattern.", "https://en.wikipedia.org/wiki/Perlin_noise", f_drift),
    ];

    base.iter()
        .map(|(name, group, info, link, shape)| ProfileItem {
            name: (*name).into(),
            group: (*group).into(),
            info: (*info).into(),
            link: (*link).into(),
            source: Source::Formula(*shape),
            weight: 0.0,
            flip: false,
        })
        .collect()
}

fn clean_text(text: &str) -> String {
    text.replace(['|', '\n', '\r'], " ")
}

pub fn save_profiles_to_file(path: &str, items: &[ProfileItem]) -> Result<(), String> {
    let mut out = String::new();

    for profile in items {
        let Source::Points(points) = &profile.source else {
            continue;
        };
        if points.len() < 2 || points.len() > 256 {
            continue;
        }

        let values = points
            .iter()
            .map(|value| format!("{:.5}", clean_value(*value)))
            .collect::<Vec<_>>()
            .join(",");

        out.push_str(&format!("{}|{}|{}\n", clean_text(&profile.name), clean_text(&profile.info), values));
    }

    fs::write(path, out).map_err(|error| error.to_string())
}

pub fn load_profiles_from_file(path: &str, items: &mut Vec<ProfileItem>) -> Result<usize, String> {
    let raw = fs::read_to_string(path).map_err(|error| error.to_string())?;
    let mut added = 0usize;

    for line in raw.lines().take(10_000) {
        if line.len() > 16_384 {
            continue;
        }

        let mut parts = line.splitn(3, '|');
        let name = parts.next().unwrap_or("").trim();
        let info = parts.next().unwrap_or("").trim();
        let raw_values = parts.next().unwrap_or("");

        if name.is_empty() || raw_values.is_empty() {
            continue;
        }

        let values = raw_values
            .split(',')
            .take(256)
            .filter_map(|value| value.trim().parse::<f32>().ok())
            .filter(|value| value.is_finite())
            .map(clean_value)
            .collect::<Vec<_>>();

        if values.len() < 2 {
            continue;
        }

        items.push(ProfileItem {
            name: name.chars().take(80).collect(),
            group: "Custom".into(),
            info: info.chars().take(240).collect(),
            link: FALLBACK_LINK.into(),
            source: Source::Points(values),
            weight: 0.0,
            flip: false,
        });
        added += 1;
    }

    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_peak_normalized_at_any_resolution() {
        for item in make_profiles() {
            for n in [3, 10, 32] {
                let curve = item.curve_at(n);
                assert_eq!(curve.len(), n);
                assert!(curve.iter().all(|v| (0.0..=1.0).contains(v)));
                if n >= 10 {
                    assert!(curve.iter().copied().fold(0.0, f32::max) > 0.6, "{} at {n}", item.name);
                }
            }
        }
    }

    #[test]
    fn blend_weights_by_area_not_peak() {
        let mut items = make_profiles();
        items[0].weight = 1.0;
        items[11].weight = 1.0;
        let mix = blend_profiles(&items, 20).unwrap();
        let pareto = items[11].curve_at(20);
        assert!(mix[0] > mix[19]);
        assert!(mix[19] > pareto[19]);
    }

    #[test]
    fn no_weights_means_no_blend() {
        assert!(blend_profiles(&make_profiles(), 10).is_none());
    }
}
