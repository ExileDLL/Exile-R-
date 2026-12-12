#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod codegen;
mod profiles;
mod sampler;

use codegen::{build_code, CodeOpts, OutLang};
use eframe::egui;
use egui::{Color32, RichText};
use profiles::{
    blend_profiles, load_profiles_from_file, make_profiles, resample_curve, save_profiles_to_file,
    ProfileItem, Source, FALLBACK_LINK,
};
use sampler::CurveSampler;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const PRE_COUNT_SEC: f32 = 3.0;
const SAVE_FILE: &str = "exile_profiles.txt";
const MIN_PTS: usize = 3;
const MAX_PTS: usize = 32;
const HIST_BINS: usize = 40;
const HIST_SAMPLES: usize = 3000;
const HIST_SAMPLES_DRAG: usize = 500;

const ACCENT: Color32 = Color32::from_rgb(112, 214, 190);
const ACCENT_DIM: Color32 = Color32::from_rgb(28, 62, 58);
const MUTED: Color32 = Color32::from_rgb(140, 142, 150);

fn time_seed() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15)
        | 1
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MixStyle {
    Balanced,
    Smooth,
    Spiky,
    Human,
    HeavyTail,
    TwoPeaks,
    Chaos,
}

struct MixRecipe {
    pool: Option<&'static [&'static str]>,
    min_k: usize,
    max_k: usize,
    noise: f32,
    soften: u32,
    sharpen: f32,
    flip_chance: f64,
}

impl MixStyle {
    const ALL: [MixStyle; 7] = [
        MixStyle::Balanced,
        MixStyle::Smooth,
        MixStyle::Spiky,
        MixStyle::Human,
        MixStyle::HeavyTail,
        MixStyle::TwoPeaks,
        MixStyle::Chaos,
    ];

    fn label(self) -> &'static str {
        match self {
            MixStyle::Balanced => "Balanced",
            MixStyle::Smooth => "Smooth",
            MixStyle::Spiky => "Spiky",
            MixStyle::Human => "Human rhythm",
            MixStyle::HeavyTail => "Heavy tail",
            MixStyle::TwoPeaks => "Two peaks",
            MixStyle::Chaos => "Chaos",
        }
    }

    fn recipe(self) -> MixRecipe {
        let (pool, min_k, max_k, noise, soften, sharpen, flip_chance): (Option<&'static [&'static str]>, usize, usize, f32, u32, f32, f64) = match self {
            MixStyle::Balanced => (None, 2, 4, 0.0, 0, 1.0, 0.15),
            MixStyle::Smooth => (
                Some(&["Gaussian", "Triangular", "Beta shape", "Smooth Drift", "Gamma shape", "Half-normal", "Uniform", "Ramp Up"]),
                2, 4, 0.0, 2, 1.0, 0.2,
            ),
            MixStyle::Spiky => (
                Some(&["Cauchy shape", "Comb", "Twin Spikes", "Laplace shape", "Pareto-inspired", "Rayleigh shape", "Geometric shape"]),
                3, 5, 0.18, 0, 1.6, 0.35,
            ),
            MixStyle::Human => (
                Some(&["Log-normal shape", "Gamma shape", "Erlang shape", "Weibull shape", "Gaussian", "Rayleigh shape"]),
                2, 4, 0.04, 1, 1.0, 0.0,
            ),
            MixStyle::HeavyTail => (
                Some(&["Pareto-inspired", "Cauchy shape", "Exponential shape", "Laplace shape", "Geometric shape", "Log-normal shape", "Arcsine shape"]),
                2, 4, 0.05, 0, 1.0, 0.3,
            ),
            MixStyle::TwoPeaks => (
                Some(&["Bimodal", "Twin Spikes", "Gaussian", "Arcsine shape", "Triangular", "Cauchy shape"]),
                2, 4, 0.03, 0, 1.0, 0.5,
            ),
            MixStyle::Chaos => (None, 4, 8, 0.3, 0, 1.0, 0.5),
        };
        MixRecipe { pool, min_k, max_k, noise, soften, sharpen, flip_chance }
    }
}

fn normalize_peak(curve: &mut [f32]) {
    let peak = curve.iter().copied().fold(0.0f32, f32::max);
    if peak > f32::EPSILON {
        for v in curve.iter_mut() {
            *v = (*v / peak).clamp(0.0, 1.0);
        }
    }
}

fn soften_curve(curve: &mut [f32]) {
    if curve.len() < 3 {
        return;
    }
    let src = curve.to_vec();
    let last = src.len() - 1;
    for (i, v) in curve.iter_mut().enumerate() {
        *v = 0.25 * src[i.saturating_sub(1)] + 0.5 * src[i] + 0.25 * src[(i + 1).min(last)];
    }
}

fn sharpen_curve(curve: &mut [f32], power: f32) {
    for v in curve.iter_mut() {
        *v = v.powf(power);
    }
    normalize_peak(curve);
}

struct FastRng(u64);

impl FastRng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn next01(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / ((1u64 << 53) as f64)
    }

    fn below(&mut self, n: usize) -> usize {
        ((self.next01() * n as f64) as usize).min(n.saturating_sub(1))
    }
}

fn apply_snap(v: f32, snap: bool) -> f32 {
    let c = v.clamp(0.0, 1.0);
    if snap {
        (c * 20.0).round() / 20.0
    } else {
        c
    }
}

fn fmt_val(v: f32, sec: bool) -> String {
    if sec {
        format!("{v:.3} s")
    } else {
        format!("{v:.0} ms")
    }
}

fn run_bench(n: usize) {
    let curve = [0.05, 0.14, 0.36, 0.72, 0.98, 0.98, 0.72, 0.36, 0.14, 0.05];
    let sampler = CurveSampler::new(&curve, true);
    let mut rng = FastRng(0x9E3779B97F4A7C15);
    let t0 = Instant::now();
    let mut acc = 0.0f64;
    for _ in 0..n {
        acc += sampler.sample(rng.next01());
    }
    let dt = t0.elapsed();
    println!(
        "ExileR bench: {n} samples in {:.3} ms (checksum={acc:.2})",
        dt.as_secs_f64() * 1000.0
    );
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--bench") {
        let count = args
            .iter()
            .skip_while(|a| *a != "--bench")
            .nth(1)
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(1_000_000);
        run_bench(count);
        return Ok(());
    }

    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 880.0])
            .with_min_inner_size([1240.0, 720.0])
            .with_title("ExileR")
            .with_icon(egui::IconData {
                rgba: include_bytes!("../assets/icon.rgba").to_vec(),
                width: 256,
                height: 256,
            }),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    eframe::run_native(
        "ExileR",
        opts,
        Box::new(|cc| {
            setup_theme(&cc.egui_ctx);
            Ok(Box::new(AppState::default()))
        }),
    )
}

fn setup_theme(ctx: &egui::Context) {
    let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
    style.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(14.5));
    style.text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(14.0));
    style.text_styles.insert(egui::TextStyle::Small, egui::FontId::proportional(12.5));
    style.text_styles.insert(egui::TextStyle::Monospace, egui::FontId::monospace(13.0));
    style.text_styles.insert(egui::TextStyle::Heading, egui::FontId::proportional(18.0));

    let mut vis = egui::Visuals::dark();
    vis.window_fill = Color32::from_rgb(15, 16, 19);
    vis.panel_fill = Color32::from_rgb(15, 16, 19);
    vis.faint_bg_color = Color32::from_rgb(22, 23, 27);
    vis.extreme_bg_color = Color32::from_rgb(10, 11, 13);
    vis.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, Color32::from_rgb(40, 42, 48));
    vis.widgets.inactive.bg_fill = Color32::from_rgb(28, 30, 35);
    vis.widgets.hovered.bg_fill = Color32::from_rgb(40, 43, 50);
    vis.widgets.active.bg_fill = ACCENT;
    vis.widgets.active.fg_stroke = egui::Stroke::new(1.5, Color32::from_rgb(10, 11, 13));
    vis.selection.bg_fill = ACCENT_DIM;
    vis.selection.stroke = egui::Stroke::new(1.0, ACCENT);
    style.visuals = vis;

    ctx.set_style_of(egui::Theme::Dark, style);
    ctx.set_theme(egui::Theme::Dark);
}

fn lang_words(lang: OutLang) -> (&'static [&'static str], &'static [&'static str]) {
    match lang {
        OutLang::Rust => (
            &["use", "const", "fn", "pub", "let", "mut", "if", "else", "while", "for", "in", "static", "as", "thread_local"],
            &["f64", "u64", "usize", "bool", "Cell", "SystemTime", "UNIX_EPOCH", "true", "false"],
        ),
        OutLang::Java => (
            &["public", "private", "static", "final", "void", "return", "while", "for", "if", "else", "class", "int"],
            &["double", "boolean", "Math", "String", "System", "true", "false"],
        ),
        OutLang::Js => (
            &["const", "let", "function", "return", "while", "for", "if", "else", "typeof"],
            &["Math", "console", "module", "true", "false"],
        ),
        OutLang::Python => (
            &["import", "def", "return", "while", "for", "in", "if", "else", "and"],
            &["random", "range", "min", "max", "round", "print", "True", "False"],
        ),
        OutLang::Cpp => (
            &["namespace", "inline", "constexpr", "const", "return", "while", "for", "if", "else", "static", "thread_local", "int"],
            &["double", "bool", "std", "true", "false"],
        ),
        OutLang::CSharp => (
            &["using", "public", "private", "static", "readonly", "const", "return", "while", "for", "if", "else", "class", "int"],
            &["double", "bool", "Math", "Random", "Console", "true", "false"],
        ),
    }
}

fn push_text(job: &mut egui::text::LayoutJob, font: &egui::FontId, text: &str, color: Color32) {
    if text.is_empty() {
        return;
    }
    job.append(
        text,
        0.0,
        egui::TextFormat {
            font_id: font.clone(),
            color,
            ..Default::default()
        },
    );
}

fn highlight_lang_code(lang: OutLang, code: &str) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    let font = egui::FontId::monospace(13.0);

    let (kw_list, type_list) = lang_words(lang);
    let kw_color = Color32::from_rgb(198, 160, 246);
    let type_color = Color32::from_rgb(118, 200, 216);
    let num_color = Color32::from_rgb(240, 190, 110);
    let str_color = Color32::from_rgb(160, 210, 140);
    let plain_color = Color32::from_rgb(222, 224, 230);

    let classify = |tok: &str| -> Color32 {
        if tok.starts_with(|c: char| c.is_ascii_digit()) {
            num_color
        } else if kw_list.contains(&tok) {
            kw_color
        } else if type_list.contains(&tok) {
            type_color
        } else {
            plain_color
        }
    };

    for line in code.split('\n') {
        if line.trim_start().starts_with('#') {
            push_text(&mut job, &font, line, kw_color);
            push_text(&mut job, &font, "\n", plain_color);
            continue;
        }

        let mut token = String::new();
        let mut quote: Option<char> = None;
        let mut text_buf = String::new();

        for ch in line.chars() {
            if let Some(q) = quote {
                text_buf.push(ch);
                if ch == q {
                    push_text(&mut job, &font, &text_buf, str_color);
                    text_buf.clear();
                    quote = None;
                }
                continue;
            }

            let numeric = token.starts_with(|c: char| c.is_ascii_digit());
            if ch.is_alphanumeric() || ch == '_' || (ch == '.' && numeric) {
                token.push(ch);
                continue;
            }

            push_text(&mut job, &font, &token, classify(&token));
            token.clear();

            if ch == '"' || ch == '\'' {
                quote = Some(ch);
                text_buf.push(ch);
            } else {
                let mut buf = [0u8; 4];
                push_text(&mut job, &font, ch.encode_utf8(&mut buf), plain_color);
            }
        }

        push_text(&mut job, &font, &token, classify(&token));
        push_text(&mut job, &font, &text_buf, str_color);
        push_text(&mut job, &font, "\n", plain_color);
    }

    job
}

struct AppState {
    profiles: Vec<ProfileItem>,
    sel_idx: usize,
    rng: FastRng,

    pts_count: usize,
    curve_dis: Vec<f32>,
    curve_tgt: Vec<f32>,
    hist_bins: Vec<f32>,
    pending_pts: Option<usize>,
    code_job: Arc<egui::text::LayoutJob>,
    code_stale: bool,
    mix_style: MixStyle,
    exp_mean: f32,
    exp_p10: f32,
    exp_p50: f32,
    exp_p90: f32,
    drag_node: Option<usize>,
    smooth_curve: bool,
    snap_grid: bool,
    low_anim: bool,
    hand_edited: bool,
    mix_name: String,
    rolls: Vec<f32>,

    use_sec: bool,
    min_v: f32,
    max_v: f32,
    manual_mode: bool,
    manual_active: bool,
    rec_dur: f32,
    countdown_start: Option<Instant>,
    rec_start: Option<Instant>,
    clicks: Vec<Instant>,
    pre_clicks: usize,
    filter_outliers: bool,
    stat_mean: f32,
    stat_median: f32,
    stat_sd: f32,
    last_intervals: usize,

    show_new_form: bool,
    new_name: String,
    new_info: String,
    status_msg: String,
    show_help: bool,

    lang: OutLang,
    include_test: bool,
    code_out: String,
    copied_at: Option<Instant>,
}

impl Default for AppState {
    fn default() -> Self {
        let pts_count = 12;
        let mut profiles = make_profiles();
        let _ = load_profiles_from_file(SAVE_FILE, &mut profiles);
        profiles[1].weight = 1.0;
        let init_curve = profiles[1].curve_at(pts_count);

        let mut s = Self {
            profiles,
            sel_idx: 1,
            rng: FastRng(time_seed()),
            pts_count,
            curve_dis: init_curve.clone(),
            curve_tgt: init_curve,
            hist_bins: vec![0.0; HIST_BINS],
            pending_pts: None,
            code_job: Arc::new(egui::text::LayoutJob::default()),
            code_stale: true,
            mix_style: MixStyle::Balanced,
            exp_mean: 0.5,
            exp_p10: 0.1,
            exp_p50: 0.5,
            exp_p90: 0.9,
            drag_node: None,
            smooth_curve: true,
            snap_grid: false,
            low_anim: false,
            hand_edited: false,
            mix_name: "Gaussian".into(),
            rolls: Vec::new(),
            use_sec: false,
            min_v: 45.0,
            max_v: 180.0,
            manual_mode: false,
            manual_active: false,
            rec_dur: 5.0,
            countdown_start: None,
            rec_start: None,
            clicks: Vec::with_capacity(64),
            pre_clicks: 0,
            filter_outliers: false,
            stat_mean: 0.0,
            stat_median: 0.0,
            stat_sd: 0.0,
            last_intervals: 0,
            show_new_form: false,
            new_name: String::new(),
            new_info: String::new(),
            status_msg: String::new(),
            show_help: false,
            lang: OutLang::Rust,
            include_test: false,
            code_out: String::new(),
            copied_at: None,
        };
        s.curve_changed();
        s.regen_code();
        s
    }
}

impl AppState {
    fn out_range(&self) -> (f32, f32) {
        (self.min_v.min(self.max_v), self.min_v.max(self.max_v))
    }

    fn curve_changed(&mut self) {
        self.rebuild_hist();
        self.sync_code();
    }

    fn set_point_count(&mut self, new_count: usize) {
        let clamped = new_count.clamp(MIN_PTS, MAX_PTS);
        if clamped == self.pts_count {
            return;
        }
        self.pts_count = clamped;
        self.drag_node = None;
        self.curve_tgt = resample_curve(&self.curve_tgt, clamped);
        self.curve_dis = resample_curve(&self.curve_dis, clamped);
        if self.hand_edited || !self.apply_mix() {
            self.curve_changed();
        }
    }

    fn rebuild_hist(&mut self) {
        let samples = if self.drag_node.is_some() { HIST_SAMPLES_DRAG } else { HIST_SAMPLES };
        let sampler = CurveSampler::new(&self.curve_tgt, self.smooth_curve);
        let mut counts = [0u32; HIST_BINS];
        let mut sum = 0.0f64;
        let (i10, i50, i90) = (samples / 10, samples / 2, samples * 9 / 10);
        for k in 0..samples {
            let v = sampler.sample((k as f64 + 0.5) / samples as f64);
            sum += v;
            counts[((v * HIST_BINS as f64) as usize).min(HIST_BINS - 1)] += 1;
            if k == i10 {
                self.exp_p10 = v as f32;
            } else if k == i50 {
                self.exp_p50 = v as f32;
            } else if k == i90 {
                self.exp_p90 = v as f32;
            }
        }
        self.exp_mean = (sum / samples as f64) as f32;
        let max_c = counts.iter().copied().max().unwrap_or(1).max(1) as f32;
        self.hist_bins.clear();
        self.hist_bins.extend(counts.iter().map(|c| *c as f32 / max_c));
    }

    fn sync_code(&mut self) {
        self.code_stale = true;
    }

    fn regen_code(&mut self) {
        self.code_stale = false;
        self.code_out = build_code(&CodeOpts {
            lang: self.lang,
            curve: &self.curve_tgt,
            min_v: self.min_v,
            max_v: self.max_v,
            smooth: self.smooth_curve,
            include_test: self.include_test,
        });
        self.code_job = Arc::new(highlight_lang_code(self.lang, &self.code_out));
    }

    fn mix_label(&self) -> String {
        let mut parts: Vec<(&str, f32)> = self
            .profiles
            .iter()
            .filter(|p| p.weight > 0.0)
            .map(|p| (p.name.as_str(), p.weight))
            .collect();
        let total: f32 = parts.iter().map(|p| p.1).sum();
        if parts.is_empty() || total <= 0.0 {
            return "Empty mix".into();
        }
        if parts.len() == 1 {
            return parts[0].0.to_string();
        }
        parts.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        let shown = parts
            .iter()
            .take(3)
            .map(|(name, w)| format!("{name} {:.0}%", w / total * 100.0))
            .collect::<Vec<_>>()
            .join(" + ");
        if parts.len() > 3 {
            format!("{shown} + {} more", parts.len() - 3)
        } else {
            shown
        }
    }

    fn apply_mix(&mut self) -> bool {
        if let Some(mut mixed) = blend_profiles(&self.profiles, self.pts_count) {
            if self.snap_grid {
                for v in &mut mixed {
                    *v = apply_snap(*v, true);
                }
            }
            self.curve_tgt = mixed;
            self.hand_edited = false;
            self.mix_name = self.mix_label();
            self.curve_changed();
            true
        } else {
            false
        }
    }

    fn select_solo(&mut self, idx: usize) {
        for (i, p) in self.profiles.iter_mut().enumerate() {
            p.weight = if i == idx { 1.0 } else { 0.0 };
            p.flip = false;
        }
        self.sel_idx = idx;
        self.curve_dis = self.curve_tgt.clone();
        self.apply_mix();
    }

    fn mark_edited(&mut self, name: &str) {
        self.hand_edited = true;
        self.mix_name = name.into();
        self.curve_changed();
    }

    fn roll_mix(&mut self) {
        let style = self.mix_style;
        let recipe = style.recipe();
        for p in &mut self.profiles {
            p.weight = 0.0;
            p.flip = false;
        }
        let mut pool: Vec<usize> = (0..self.profiles.len())
            .filter(|&i| recipe.pool.is_none_or(|names| names.contains(&self.profiles[i].name.as_str())))
            .collect();
        if pool.is_empty() {
            return;
        }
        let k = (recipe.min_k + self.rng.below(recipe.max_k - recipe.min_k + 1)).min(pool.len());
        for _ in 0..k {
            let pick = pool.swap_remove(self.rng.below(pool.len()));
            self.profiles[pick].weight = 0.15 + self.rng.next01() as f32 * 0.85;
            self.profiles[pick].flip = self.rng.next01() < recipe.flip_chance;
        }
        if !self.apply_mix() {
            return;
        }

        let (soften, sharpen) = if style == MixStyle::Chaos {
            (self.rng.below(3) as u32, 1.0 + self.rng.next01() as f32)
        } else {
            (recipe.soften, recipe.sharpen)
        };
        let mut curve = std::mem::take(&mut self.curve_tgt);
        if recipe.noise > 0.0 {
            for v in &mut curve {
                let jitter = 1.0 + recipe.noise * (self.rng.next01() as f32 * 2.0 - 1.0);
                *v = (*v * jitter).clamp(0.0, 1.0);
            }
        }
        for _ in 0..soften {
            soften_curve(&mut curve);
        }
        if sharpen > 1.0 {
            for v in &mut curve {
                *v = v.powf(sharpen);
            }
        }
        normalize_peak(&mut curve);
        if self.snap_grid {
            for v in &mut curve {
                *v = apply_snap(*v, true);
            }
        }
        self.curve_tgt = curve;
        self.hand_edited = true;
        self.mix_name = format!("{} mix: {}", style.label(), self.mix_name);
        self.curve_changed();
    }

    fn clear_mix(&mut self) {
        for p in &mut self.profiles {
            p.weight = 0.0;
        }
        self.status_msg = "Mix cleared. The curve keeps its current shape.".into();
    }

    fn add_custom_profile_with(&mut self, name: &str, note: &str) {
        let title = name.trim();
        if title.is_empty() {
            return;
        }
        let desc = if note.trim().is_empty() {
            "Custom profile from ExileR.".to_string()
        } else {
            note.trim().to_string()
        };
        for p in &mut self.profiles {
            p.weight = 0.0;
        }
        self.profiles.push(ProfileItem {
            name: title.to_string(),
            group: "Custom".into(),
            info: desc,
            link: FALLBACK_LINK.into(),
            source: Source::Points(self.curve_tgt.clone()),
            weight: 1.0,
            flip: false,
        });
        self.sel_idx = self.profiles.len() - 1;
        self.hand_edited = false;
        self.mix_name = title.to_string();
        self.status_msg = match save_profiles_to_file(SAVE_FILE, &self.profiles) {
            Ok(()) => format!("Saved '{title}' to {SAVE_FILE}"),
            Err(err) => format!("Saved in session, file error: {err}"),
        };
    }

    fn delete_profile(&mut self, idx: usize) {
        if idx >= self.profiles.len() || !self.profiles[idx].is_custom() {
            return;
        }
        let removed = self.profiles.remove(idx);
        self.sel_idx = self.sel_idx.min(self.profiles.len() - 1);
        self.status_msg = match save_profiles_to_file(SAVE_FILE, &self.profiles) {
            Ok(()) => format!("Deleted '{}'", removed.name),
            Err(err) => format!("Deleted in session, file error: {err}"),
        };
    }

    fn roll_values(&mut self, count: usize) {
        let sampler = CurveSampler::new(&self.curve_tgt, self.smooth_curve);
        let (lo, hi) = self.out_range();
        self.rolls = (0..count)
            .map(|_| lo + sampler.sample(self.rng.next01()) as f32 * (hi - lo))
            .collect();
    }

    fn save_code_file(&mut self) {
        let name = self.lang.file_name();
        self.status_msg = match std::fs::write(name, &self.code_out) {
            Ok(()) => format!("Saved {name} next to the app."),
            Err(err) => format!("Could not save {name}: {err}"),
        };
    }

    fn clear_stats(&mut self) {
        self.last_intervals = 0;
        self.stat_mean = 0.0;
        self.stat_median = 0.0;
        self.stat_sd = 0.0;
    }

    fn finish_rec(&mut self) {
        self.countdown_start = None;
        self.rec_start = None;
        self.manual_active = false;

        if self.clicks.len() < 2 {
            self.clear_stats();
            self.status_msg = "Record at least two clicks to build a profile.".into();
            return;
        }

        let mut gaps_ms: Vec<f32> = self
            .clicks
            .windows(2)
            .map(|w| w[1].duration_since(w[0]).as_secs_f32() * 1000.0)
            .collect();

        if self.filter_outliers {
            gaps_ms.retain(|&g| (15.0..=5000.0).contains(&g));
        }
        if gaps_ms.is_empty() {
            self.clear_stats();
            self.status_msg = "No intervals remain after filtering.".into();
            return;
        }

        self.last_intervals = gaps_ms.len();

        let count = gaps_ms.len() as f32;
        let mean = gaps_ms.iter().sum::<f32>() / count;
        let var = gaps_ms.iter().map(|&g| (g - mean) * (g - mean)).sum::<f32>() / count;
        let sd = var.sqrt();

        let mut sorted = gaps_ms;
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let mid = sorted.len() / 2;
        let median = if sorted.len().is_multiple_of(2) {
            (sorted[mid - 1] + sorted[mid]) * 0.5
        } else {
            sorted[mid]
        };

        let unit_scale = if self.use_sec { 0.001 } else { 1.0 };
        self.stat_mean = mean * unit_scale;
        self.stat_median = median * unit_scale;
        self.stat_sd = sd * unit_scale;

        let mut lo = sorted[0];
        let mut hi = sorted[sorted.len() - 1];
        if hi - lo < 1.0 {
            let pad = (lo * 0.1).max(1.0);
            lo -= pad;
            hi += pad;
        }
        self.min_v = lo.max(0.0) * unit_scale;
        self.max_v = hi * unit_scale;

        let span = hi - lo;
        let sd_norm = (sd / span).max(0.01);
        let bandwidth = (1.06 * sd_norm * count.powf(-0.2)).max(0.035);
        let xs: Vec<f32> = sorted.iter().map(|g| (g - lo) / span).collect();

        let n = self.pts_count;
        let mut density = vec![0.0f32; n];
        for (i, d) in density.iter_mut().enumerate() {
            let x = i as f32 / (n - 1) as f32;
            *d = xs
                .iter()
                .map(|g| {
                    let z = (x - g) / bandwidth;
                    (-0.5 * z * z).exp()
                })
                .sum();
        }

        let peak = density.iter().copied().fold(0.0f32, f32::max);
        if peak > 0.0 {
            for (dst, d) in self.curve_tgt.iter_mut().zip(&density) {
                *dst = apply_snap(d / peak, self.snap_grid);
            }
        } else {
            self.curve_tgt.fill(1.0);
        }

        self.hand_edited = true;
        self.mix_name = "Recorded clicks".into();
        self.status_msg = format!("Recorded {} intervals. Min and Max were set from your fastest and slowest gap.", self.last_intervals);
        self.curve_changed();
    }
}

impl eframe::App for AppState {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(p) = self.pending_pts.take() {
            self.set_point_count(p);
        }
        let mut active_anim = false;
        let mut timer_active = false;
        let lerp_rate = if self.low_anim { 0.65 } else { 0.28 };
        let n = self.pts_count;
        let unit_sec = self.use_sec;

        for i in 0..n {
            let d = self.curve_tgt[i] - self.curve_dis[i];
            if d.abs() > 0.002 {
                self.curve_dis[i] += d * lerp_rate;
                active_anim = true;
            } else {
                self.curve_dis[i] = self.curve_tgt[i];
            }
        }

        let mut count_num: Option<u8> = None;
        if let Some(cd_start) = self.countdown_start {
            let elapsed = cd_start.elapsed().as_secs_f32();
            if elapsed >= PRE_COUNT_SEC {
                self.countdown_start = None;
                self.clicks.clear();
                self.pre_clicks = 0;
                self.rec_start = Some(Instant::now());
            } else {
                let rem = (PRE_COUNT_SEC - elapsed).ceil() as u8;
                count_num = Some(rem.clamp(1, 3));
            }
            timer_active = true;
        }

        let mut rec_prog = 0.0f32;
        if let Some(r_start) = self.rec_start {
            let elapsed = r_start.elapsed().as_secs_f32();
            if elapsed >= self.rec_dur {
                self.finish_rec();
            } else {
                rec_prog = elapsed / self.rec_dur;
            }
            timer_active = true;
        }

        if active_anim {
            ctx.request_repaint();
        } else if timer_active {
            ctx.request_repaint_after(Duration::from_millis(33));
        }

        egui::Panel::top("top_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading(RichText::new("ExileR").strong().color(Color32::WHITE));
                if ui.button("?").on_hover_text("How ExileR works").clicked() {
                    self.show_help = !self.show_help;
                }
                ui.checkbox(&mut self.low_anim, "Low Anim");
                if !self.status_msg.is_empty() {
                    ui.label(RichText::new(&self.status_msg).small().color(MUTED));
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let u_label = if self.use_sec { "Unit: sec" } else { "Unit: ms" };
                    if ui.selectable_label(self.use_sec, u_label).clicked() {
                        self.use_sec = !self.use_sec;
                        let s = if self.use_sec { 0.001 } else { 1000.0 };
                        self.min_v *= s;
                        self.max_v *= s;
                        self.stat_mean *= s;
                        self.stat_median *= s;
                        self.stat_sd *= s;
                        self.sync_code();
                    }
                    let speed = if self.use_sec { 0.01 } else { 1.0 };
                    let max_changed = ui
                        .add(
                            egui::DragValue::new(&mut self.max_v)
                                .range(-1_000_000.0..=1_000_000.0)
                                .speed(speed)
                                .prefix("Max: "),
                        )
                        .changed();
                    let min_changed = ui
                        .add(
                            egui::DragValue::new(&mut self.min_v)
                                .range(-1_000_000.0..=1_000_000.0)
                                .speed(speed)
                                .prefix("Min: "),
                        )
                        .changed();
                    if max_changed || min_changed {
                        self.sync_code();
                    }
                });
            });
        });

        if self.show_help {
            egui::Window::new("How ExileR Works")
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.label("1. Pick a shape on the left. Click a name to start from it alone.");
                    ui.label("2. Blend: raise a second slider. The curve updates live, using each shape's share.");
                    ui.label("3. Roll mix: choose a style (Smooth, Spiky, Chaos...) and roll a random blend.");
                    ui.label("4. Edit: drag points, or use Soften / Sharpen. Hold Shift and drag to paint.");
                    ui.label("5. Set Min and Max (top right) to the real range you want out.");
                    ui.label("6. Pick a language on the right and press Copy. The code is ready to paste.");
                    ui.label("7. Record: tap your own rhythm in the click recorder to build a curve from it.");
                    ui.add_space(6.0);
                    if ui.button("Close").clicked() {
                        self.show_help = false;
                    }
                });
        }

        egui::Panel::left("left_panel")
            .resizable(false)
            .exact_size(345.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.strong("MIXER");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("+ Save").on_hover_text("Save the current curve as your own profile").clicked() {
                            self.show_new_form = !self.show_new_form;
                        }
                        if ui.button("Clear").on_hover_text("Set every slider to zero").clicked() {
                            self.clear_mix();
                        }
                    });
                });
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("mix_style")
                        .selected_text(self.mix_style.label())
                        .show_ui(ui, |ui| {
                            for style in MixStyle::ALL {
                                ui.selectable_value(&mut self.mix_style, style, style.label());
                            }
                        });
                    if ui.button("Roll mix").on_hover_text("Random blend in the chosen style").clicked() {
                        self.roll_mix();
                    }
                });
                ui.label(
                    RichText::new("Click a name to use it alone. Raise more sliders to blend. Use the arrows to mirror a shape.")
                        .small()
                        .color(MUTED),
                );

                if self.show_new_form {
                    ui.separator();
                    ui.label("Save the curve currently shown in the graph.");
                    ui.label("Profile name:");
                    ui.text_edit_singleline(&mut self.new_name);
                    ui.label("Short note:");
                    ui.text_edit_singleline(&mut self.new_info);
                    ui.horizontal(|ui| {
                        if ui.button("Save").clicked() {
                            if self.new_name.trim().is_empty() {
                                self.status_msg = "Enter a profile name first.".into();
                            } else {
                                let n_name = self.new_name.clone();
                                let n_info = self.new_info.clone();
                                self.add_custom_profile_with(&n_name, &n_info);
                                self.new_name.clear();
                                self.new_info.clear();
                                self.show_new_form = false;
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            self.show_new_form = false;
                        }
                    });
                }

                ui.separator();

                let total_w: f32 = self.profiles.iter().map(|p| p.weight).sum();
                let mut solo: Option<usize> = None;
                let mut mix_dirty = false;
                let mut delete: Option<usize> = None;
                let list_h = (ui.available_height() - 110.0).max(140.0);

                egui::ScrollArea::vertical().max_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().slider_width = 78.0;
                    egui::Grid::new("mix_grid").num_columns(5).spacing([8.0, 5.0]).show(ui, |ui| {
                        for i in 0..self.profiles.len() {
                            if ui
                                .selectable_label(self.sel_idx == i, &self.profiles[i].name)
                                .on_hover_text(&self.profiles[i].info)
                                .clicked()
                            {
                                solo = Some(i);
                            }

                            let slider = ui.add(
                                egui::Slider::new(&mut self.profiles[i].weight, 0.0..=1.0).show_value(false),
                            );
                            if slider.changed() {
                                mix_dirty = true;
                                self.sel_idx = i;
                            }

                            let w = self.profiles[i].weight;
                            if w > 0.0 && total_w > 0.0 {
                                ui.label(RichText::new(format!("{:.0}%", w / total_w * 100.0)).color(ACCENT));
                            } else {
                                ui.label("");
                            }

                            let flip_on = self.profiles[i].flip;
                            if ui.selectable_label(flip_on, "↔").on_hover_text("Mirror this shape left to right").clicked() {
                                self.profiles[i].flip = !flip_on;
                                mix_dirty |= self.profiles[i].weight > 0.0;
                            }

                            if self.profiles[i].is_custom() {
                                if ui.small_button("×").on_hover_text("Delete this profile").clicked() {
                                    delete = Some(i);
                                }
                            } else {
                                ui.label("");
                            }
                            ui.end_row();
                        }
                    });
                });

                if let Some(i) = solo {
                    self.select_solo(i);
                } else if mix_dirty {
                    self.apply_mix();
                }
                if let Some(i) = delete {
                    self.delete_profile(i);
                }

                ui.separator();
                if let Some(p) = self.profiles.get(self.sel_idx) {
                    ui.label(RichText::new(&p.group).small().color(Color32::LIGHT_GRAY));
                    ui.label(RichText::new(&p.info).small().color(MUTED));
                    if ui.link("Math Reference ↗").clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab(&p.link));
                    }
                }
                ui.label(RichText::new("Presets are editable shapes, not exact statistical samplers.").small().color(MUTED));
            });

        egui::Panel::right("right_panel")
            .resizable(false)
            .exact_size(450.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.strong("CODE");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let copied = self.copied_at.is_some_and(|t| Instant::now() < t);
                        let label = if copied { "Copied ✓" } else { "Copy all" };
                        let copy_btn = egui::Button::new(RichText::new(label).strong().color(Color32::BLACK)).fill(ACCENT);
                        if ui.add(copy_btn).clicked() {
                            if self.code_stale {
                                self.regen_code();
                            }
                            ctx.copy_text(self.code_out.clone());
                            self.copied_at = Some(Instant::now() + Duration::from_secs(2));
                            ctx.request_repaint_after(Duration::from_millis(2100));
                        }
                        if ui.button("Save file").on_hover_text(self.lang.file_name()).clicked() {
                            if self.code_stale {
                                self.regen_code();
                            }
                            self.save_code_file();
                        }
                    });
                });

                ui.horizontal_wrapped(|ui| {
                    for l in OutLang::ALL {
                        if ui.selectable_label(self.lang == l, l.label()).clicked() {
                            self.lang = l;
                            self.sync_code();
                        }
                    }
                });

                if ui.checkbox(&mut self.include_test, "Add runnable example (prints 5 values)").changed() {
                    self.sync_code();
                }

                let (lo, hi) = self.out_range();
                ui.label(
                    RichText::new(format!(
                        "Call {} for a value from {} to {}. Or call sample(u) with your own random number from 0 to 1.",
                        self.lang.usage(),
                        fmt_val(lo, unit_sec),
                        fmt_val(hi, unit_sec)
                    ))
                    .small()
                    .color(MUTED),
                );
                ui.label(
                    RichText::new(format!("Saves as {}. Select text in the box to copy just part of it.", self.lang.file_name()))
                        .small()
                        .color(MUTED),
                );
                ui.separator();

                if self.code_stale && !ui.input(|i| i.pointer.any_down()) {
                    self.regen_code();
                }
                let job = Arc::clone(&self.code_job);
                let mut layouter = |ui: &egui::Ui, _text: &dyn egui::TextBuffer, _wrap: f32| {
                    ui.fonts_mut(|f| f.layout_job((*job).clone()))
                };

                egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                    let mut view: &str = self.code_out.as_str();
                    ui.add(
                        egui::TextEdit::multiline(&mut view)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(f32::INFINITY)
                            .desired_rows(30)
                            .frame(egui::Frame::NONE)
                            .layouter(&mut layouter),
                    );
                });
            });

        egui::CentralPanel::default().show(ui, |ui| {
            let snap = self.snap_grid;
            ui.horizontal(|ui| {
                ui.strong("DENSITY CURVE");
                ui.label(RichText::new(&self.mix_name).color(ACCENT));
            });
            ui.label(
                RichText::new("Drag a point to reshape. Hold Shift and drag to paint across points. Taller means more likely.")
                    .small()
                    .color(MUTED),
            );
            ui.horizontal_wrapped(|ui| {
                let mut pt_val = self.pts_count;
                if ui
                    .add(egui::DragValue::new(&mut pt_val).range(MIN_PTS..=MAX_PTS).speed(0.25).prefix("Pts: "))
                    .changed()
                {
                    self.pending_pts = Some(pt_val);
                    ctx.request_repaint();
                }
                if ui.selectable_label(self.smooth_curve, "Smooth").clicked() {
                    self.smooth_curve = !self.smooth_curve;
                    self.curve_changed();
                }
                if ui.selectable_label(self.snap_grid, "Snap 0.05").clicked() {
                    self.snap_grid = !self.snap_grid;
                }
                if ui.button("Invert").clicked() {
                    for v in &mut self.curve_tgt {
                        *v = apply_snap(1.0 - *v, snap);
                    }
                    self.hand_edited = true;
                    self.mix_name = "Hand-edited curve".into();
                    self.curve_changed();
                }
                if ui.button("Mirror").clicked() {
                    self.curve_tgt.reverse();
                    self.hand_edited = true;
                    self.mix_name = "Hand-edited curve".into();
                    self.curve_changed();
                }
                if ui.button("Soften").on_hover_text("Blur the curve for a smoother result").clicked() {
                    soften_curve(&mut self.curve_tgt);
                    normalize_peak(&mut self.curve_tgt);
                    self.mark_edited("Hand-edited curve");
                }
                if ui.button("Sharpen").on_hover_text("Make peaks taller and narrower").clicked() {
                    sharpen_curve(&mut self.curve_tgt, 1.5);
                    self.mark_edited("Hand-edited curve");
                }
                if ui.button("Flat").clicked() {
                    self.curve_tgt = vec![apply_snap(0.5, snap); self.pts_count];
                    self.curve_dis = self.curve_tgt.clone();
                    self.hand_edited = true;
                    self.mix_name = "Flat".into();
                    self.curve_changed();
                }
            });
            ui.add_space(6.0);

            let (rect, resp) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), 290.0),
                egui::Sense::click_and_drag(),
            );
            let painter = ui.painter_at(rect);

            painter.rect_filled(rect, 6.0, Color32::from_rgb(11, 12, 14));
            painter.rect_stroke(
                rect,
                6.0,
                egui::Stroke::new(1.0, Color32::from_rgb(42, 44, 50)),
                egui::StrokeKind::Inside,
            );

            let plot = egui::Rect::from_min_max(
                rect.left_top() + egui::vec2(22.0, 16.0),
                rect.right_bottom() - egui::vec2(22.0, 30.0),
            );

            for g in 0..=4 {
                let y = plot.top() + plot.height() * (g as f32 / 4.0);
                painter.line_segment(
                    [egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)],
                    egui::Stroke::new(1.0, Color32::from_rgb(27, 29, 34)),
                );
            }

            let curve_peak = self.curve_tgt.iter().copied().fold(0.0f32, f32::max);
            let bar_w = plot.width() / HIST_BINS as f32;
            for (i, h) in self.hist_bins.iter().enumerate() {
                let bh = h * curve_peak * plot.height();
                let bx = plot.left() + i as f32 * bar_w;
                let bar_rect = egui::Rect::from_min_max(
                    egui::pos2(bx + 1.0, plot.bottom() - bh),
                    egui::pos2(bx + bar_w - 1.0, plot.bottom()),
                );
                painter.rect_filled(bar_rect, 2.0, ACCENT_DIM);
            }

            let denom = (n - 1).max(1) as f32;
            let pts: Vec<egui::Pos2> = (0..n)
                .map(|i| {
                    egui::pos2(
                        plot.left() + (i as f32 / denom) * plot.width(),
                        plot.bottom() - self.curve_dis[i] * plot.height(),
                    )
                })
                .collect();

            if resp.is_pointer_button_down_on() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let paint = ui.input(|i| i.modifiers.shift);
                    if self.drag_node.is_none() || paint {
                        let mut near = 0;
                        let mut best = f32::MAX;
                        for (i, pt) in pts.iter().enumerate() {
                            let d = (pt.x - pos.x).abs();
                            if d < best {
                                best = d;
                                near = i;
                            }
                        }
                        self.drag_node = Some(near);
                    }
                    if let Some(idx) = self.drag_node {
                        let ny = apply_snap((plot.bottom() - pos.y) / plot.height(), snap);
                        if (self.curve_tgt[idx] - ny).abs() > f32::EPSILON {
                            self.curve_tgt[idx] = ny;
                            if !self.hand_edited {
                                self.hand_edited = true;
                                self.mix_name = "Hand-edited curve".into();
                            }
                            self.rebuild_hist();
                        }
                        self.curve_dis[idx] = ny;
                    }
                }
            } else if self.drag_node.is_some() {
                self.drag_node = None;
                self.sync_code();
            }

            let stroke = egui::Stroke::new(2.5, ACCENT);
            if self.smooth_curve {
                let mut line = Vec::with_capacity((n - 1) * 8 + 1);
                for i in 0..(n - 1) {
                    for s in 0..8 {
                        let t = s as f32 / 8.0;
                        line.push(pts[i].lerp(pts[i + 1], t * t * (3.0 - 2.0 * t)));
                    }
                }
                line.push(pts[n - 1]);
                painter.add(egui::Shape::line(line, stroke));
            } else {
                painter.add(egui::Shape::line(pts.clone(), stroke));
            }

            let dot_r = if n > 20 { 3.5 } else { 5.0 };
            for (i, pt) in pts.iter().enumerate() {
                let r = if self.drag_node == Some(i) { dot_r + 1.5 } else { dot_r };
                painter.circle_filled(*pt, r, Color32::WHITE);
                painter.circle_stroke(*pt, r + 1.5, egui::Stroke::new(1.0, Color32::BLACK));
            }

            let (lo, hi) = self.out_range();
            for q in 0..=4 {
                let f = q as f32 / 4.0;
                let anchor = match q {
                    0 => egui::Align2::LEFT_TOP,
                    4 => egui::Align2::RIGHT_TOP,
                    _ => egui::Align2::CENTER_TOP,
                };
                painter.text(
                    egui::pos2(plot.left() + f * plot.width(), plot.bottom() + 8.0),
                    anchor,
                    fmt_val(lo + f * (hi - lo), unit_sec),
                    egui::FontId::proportional(12.0),
                    MUTED,
                );
            }

            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "Line = the shape you drew. Teal bars = what the generated code will actually produce (computed exactly from the curve).",
                )
                .small()
                .color(MUTED),
            );

            let span = hi - lo;
            ui.label(
                RichText::new(format!(
                    "Expected output: average {}  |  typical middle value {}  |  80% of values land between {} and {}",
                    fmt_val(lo + self.exp_mean * span, unit_sec),
                    fmt_val(lo + self.exp_p50 * span, unit_sec),
                    fmt_val(lo + self.exp_p10 * span, unit_sec),
                    fmt_val(lo + self.exp_p90 * span, unit_sec),
                ))
                .color(Color32::LIGHT_GRAY),
            );

            ui.horizontal_wrapped(|ui| {
                if ui.button("Roll 12 values").on_hover_text("Draw sample values from this curve").clicked() {
                    self.roll_values(12);
                }
                if !self.rolls.is_empty() {
                    let text = self
                        .rolls
                        .iter()
                        .map(|v| if unit_sec { format!("{v:.3}") } else { format!("{v:.0}") })
                        .collect::<Vec<_>>()
                        .join("   ");
                    ui.label(RichText::new(text).monospace().color(ACCENT));
                }
            });

            ui.add_space(8.0);
            ui.separator();
            ui.horizontal(|ui| {
                ui.strong("CLICK RECORDER");
                if ui.selectable_label(!self.manual_mode, "Timed (3-2-1)").clicked() {
                    self.manual_mode = false;
                    self.manual_active = false;
                    self.countdown_start = None;
                    self.rec_start = None;
                }
                if ui.selectable_label(self.manual_mode, "Manual Clicks").clicked() {
                    self.manual_mode = true;
                    self.countdown_start = None;
                    self.rec_start = None;
                }
                ui.checkbox(&mut self.filter_outliers, "Filter outliers")
                    .on_hover_text("Drops gaps under 15ms or over 5000ms. Off by default so every click counts.");
            });
            ui.add_space(4.0);

            if self.manual_mode {
                ui.horizontal(|ui| {
                    if !self.manual_active {
                        if ui.button("Start Manual").clicked() {
                            self.clicks.clear();
                            self.pre_clicks = 0;
                            self.manual_active = true;
                        }
                    } else if ui.button("Finish Manual").clicked() {
                        self.finish_rec();
                    }
                    if self.last_intervals > 0 && ui.button("Save as Profile").clicked() {
                        let name = format!("Manual_{}gaps", self.last_intervals);
                        self.add_custom_profile_with(&name, "Manual recorded clicks.");
                    }
                });
            } else {
                let busy = self.countdown_start.is_some() || self.rec_start.is_some();
                ui.horizontal(|ui| {
                    ui.label("Record for");
                    ui.add(egui::DragValue::new(&mut self.rec_dur).range(1.0..=60.0).speed(0.5).suffix(" s"));

                    if !busy {
                        if ui.button("Start (3-2-1)").clicked() {
                            self.clicks.clear();
                            self.pre_clicks = 0;
                            self.countdown_start = Some(Instant::now());
                        }
                    } else if ui.button("Stop").clicked() {
                        self.finish_rec();
                    }

                    if self.last_intervals > 0 && ui.button("Save as Profile").clicked() {
                        let name = format!("Timed_{}gaps", self.last_intervals);
                        self.add_custom_profile_with(&name, "Timed recorded clicks.");
                    }
                });
            }

            ui.add_space(6.0);

            let is_recording_now = self.rec_start.is_some() || self.manual_active;
            let pad_label = if let Some(c) = count_num {
                format!("GET READY: {c}...  (pre-clicks ignored: {})", self.pre_clicks)
            } else if is_recording_now {
                format!("RECORDING: TAP HERE  ({} clicks)", self.clicks.len())
            } else if self.manual_mode {
                format!("Press Start Manual, then tap here at your own pace  (last gaps: {})", self.last_intervals)
            } else {
                format!("Press Start, wait for 3-2-1, then tap here  (last gaps: {})", self.last_intervals)
            };

            let pad_fill = if count_num.is_some() {
                Color32::from_rgb(45, 48, 56)
            } else if is_recording_now {
                ACCENT
            } else {
                Color32::from_rgb(28, 30, 35)
            };
            let pad_text_color = if is_recording_now { Color32::BLACK } else { Color32::WHITE };

            let pad_btn = egui::Button::new(RichText::new(pad_label).color(pad_text_color))
                .fill(pad_fill)
                .min_size(egui::vec2(ui.available_width(), 58.0));

            let pad = ui.add(pad_btn);
            if pad.hovered() && ui.input(|i| i.pointer.primary_pressed()) {
                if count_num.is_some() {
                    self.pre_clicks += 1;
                } else if is_recording_now && self.clicks.len() < 100_001 {
                    self.clicks.push(Instant::now());
                }
            }

            if self.rec_start.is_some() {
                ui.add_space(4.0);
                ui.add(egui::ProgressBar::new(rec_prog).show_percentage());
            } else if self.last_intervals > 0 {
                let u = if self.use_sec { "s" } else { "ms" };
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "Mean: {:.1}{u}  |  Median: {:.1}{u}  |  StdDev: {:.1}{u}",
                        self.stat_mean, self.stat_median, self.stat_sd
                    ))
                    .small()
                    .color(Color32::LIGHT_GRAY),
                );
            }
        });

        if self.code_stale && !ui.input(|i| i.pointer.any_down()) {
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lengths_match(s: &AppState) -> bool {
        s.curve_tgt.len() == s.pts_count && s.curve_dis.len() == s.pts_count && s.hist_bins.len() == HIST_BINS
    }

    #[test]
    fn point_count_changes_never_desync_arrays() {
        let mut s = AppState::default();
        for n in [3, 32, 7, 20, 3, 12] {
            s.set_point_count(n);
            assert!(lengths_match(&s));
        }
        s.clear_mix();
        for n in [32, 5, 18] {
            s.set_point_count(n);
            assert!(lengths_match(&s));
        }
        s.hand_edited = true;
        for n in [4, 30] {
            s.set_point_count(n);
            assert!(lengths_match(&s));
        }
        for style in MixStyle::ALL {
            s.mix_style = style;
            s.roll_mix();
            assert!(lengths_match(&s));
            s.set_point_count(11);
            assert!(lengths_match(&s));
            assert!(s.curve_tgt.iter().all(|v| (0.0..=1.0).contains(v)));
        }
        s.select_solo(3);
        s.set_point_count(9);
        assert!(lengths_match(&s));
        s.regen_code();
        assert!(!s.code_out.is_empty());
    }
}
