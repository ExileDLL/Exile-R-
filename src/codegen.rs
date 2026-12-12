use crate::sampler::CurveSampler;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OutLang {
    Java,
    Js,
    Python,
    Rust,
    Cpp,
    CSharp,
}

impl OutLang {
    pub const ALL: [OutLang; 6] = [
        OutLang::Java,
        OutLang::Js,
        OutLang::Python,
        OutLang::Rust,
        OutLang::Cpp,
        OutLang::CSharp,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            OutLang::Java => "Java",
            OutLang::Js => "JS",
            OutLang::Python => "Python",
            OutLang::Rust => "Rust",
            OutLang::Cpp => "C++",
            OutLang::CSharp => "C#",
        }
    }

    pub fn file_name(&self) -> &'static str {
        match self {
            OutLang::Java => "ExileR.java",
            OutLang::Js => "exile_r.js",
            OutLang::Python => "exile_r.py",
            OutLang::Rust => "exile_r.rs",
            OutLang::Cpp => "exile_r.cpp",
            OutLang::CSharp => "ExileR.cs",
        }
    }

    pub fn usage(&self) -> &'static str {
        match self {
            OutLang::Java => "ExileR.nextCD()",
            OutLang::Js => "nextCD()",
            OutLang::Python => "next_cd()",
            OutLang::Rust => "next_cd()",
            OutLang::Cpp => "ExileR::nextCD()",
            OutLang::CSharp => "ExileR.NextCD()",
        }
    }
}

pub struct CodeOpts<'a> {
    pub lang: OutLang,
    pub curve: &'a [f32],
    pub min_v: f32,
    pub max_v: f32,
    pub smooth: bool,
    pub include_test: bool,
}

fn fixed(v: f64) -> String {
    format!("{v:.8}")
}

fn bound(v: f64) -> String {
    let text = format!("{v:.6}");
    let trimmed = text.trim_end_matches('0');
    let decimals = trimmed.find('.').map_or(0, |dot| trimmed.len() - dot - 1);
    if decimals >= 2 {
        trimmed.to_string()
    } else {
        format!("{trimmed}{}", "0".repeat(2 - decimals))
    }
}

fn table(values: &[f64], indent: &str) -> String {
    values
        .chunks(6)
        .map(|row| {
            let line = row.iter().map(|v| fixed(*v)).collect::<Vec<_>>().join(", ");
            format!("{indent}{line}")
        })
        .collect::<Vec<_>>()
        .join(",\n")
}

const JAVA: &str = r#"import java.util.concurrent.ThreadLocalRandom;

public final class ExileR {

    private static final double[] curve = {
@CURVE@
    };

    private static final double[] cdf = {
@CDF@
    };

    private static final double total = @TOTAL@;
    private static final double defaultMin = @MIN@;
    private static final double defaultMax = @MAX@;
    private static final boolean smooth = @SMOOTH@;

    private ExileR() {}

    public static float nextCD() {
        return (float) take(defaultMin, defaultMax);
    }

    public static double take(double min, double max) {
        return sample(ThreadLocalRandom.current().nextDouble(), min, max);
    }

    public static double sample(double u, double min, double max) {
        double r = Math.min(Math.max(u, 0.0), 1.0 - 1e-12);

        int idx = 0;
        while (idx < cdf.length - 2 && r >= cdf[idx + 1]) {
            idx++;
        }

        double start = curve[idx];
        double end = curve[idx + 1];
        double goal = (r - cdf[idx]) * total;

        double low = 0.0;
        double high = 1.0;
        double pos = 0.5;
        for (int step = 0; step < 24; step++) {
            double miss = area(start, end, pos) - goal;
            if (Math.abs(miss) < 1e-13) {
                break;
            }
            if (miss < 0.0) {
                low = pos;
            } else {
                high = pos;
            }
            double slope = density(start, end, pos);
            double next = slope > 1e-12 ? pos - miss / slope : 0.0;
            pos = next > low && next < high ? next : (low + high) * 0.5;
        }

        double ratio = (idx + pos) / (curve.length - 1.0);
        return min + ratio * (max - min);
    }

    private static double density(double start, double end, double pos) {
        if (smooth) {
            return start + (end - start) * pos * pos * (3.0 - 2.0 * pos);
        }
        return start + (end - start) * pos;
    }

    private static double area(double start, double end, double pos) {
        if (smooth) {
            double p3 = pos * pos * pos;
            return start * pos + (end - start) * (p3 - 0.5 * p3 * pos);
        }
        return start * pos + 0.5 * (end - start) * pos * pos;
    }
@TEST@}
"#;

const JAVA_TEST: &str = r#"
    public static void main(String[] args) {
        for (int i = 0; i < 5; i++) {
            System.out.println(nextCD());
        }
    }
"#;

const JS: &str = r#"const curve = [
@CURVE@
];

const cdf = [
@CDF@
];

const total = @TOTAL@;
const defaultMin = @MIN@;
const defaultMax = @MAX@;
const smooth = @SMOOTH@;

function density(start, end, pos) {
    if (smooth) {
        return start + (end - start) * pos * pos * (3 - 2 * pos);
    }
    return start + (end - start) * pos;
}

function area(start, end, pos) {
    if (smooth) {
        const p3 = pos * pos * pos;
        return start * pos + (end - start) * (p3 - 0.5 * p3 * pos);
    }
    return start * pos + 0.5 * (end - start) * pos * pos;
}

function sample(u, min, max) {
    const r = Math.min(Math.max(u, 0), 1 - 1e-12);

    let idx = 0;
    while (idx < cdf.length - 2 && r >= cdf[idx + 1]) {
        idx++;
    }

    const start = curve[idx];
    const end = curve[idx + 1];
    const goal = (r - cdf[idx]) * total;

    let low = 0;
    let high = 1;
    let pos = 0.5;
    for (let step = 0; step < 24; step++) {
        const miss = area(start, end, pos) - goal;
        if (Math.abs(miss) < 1e-13) {
            break;
        }
        if (miss < 0) {
            low = pos;
        } else {
            high = pos;
        }
        const slope = density(start, end, pos);
        const next = slope > 1e-12 ? pos - miss / slope : 0;
        pos = next > low && next < high ? next : (low + high) * 0.5;
    }

    const ratio = (idx + pos) / (curve.length - 1);
    return min + ratio * (max - min);
}

function take(min, max) {
    return sample(Math.random(), min, max);
}

function nextCD() {
    return take(defaultMin, defaultMax);
}

if (typeof module !== "undefined") module.exports = { sample, take, nextCD };
@TEST@"#;

const JS_TEST: &str = r#"
for (let i = 0; i < 5; i++) {
    console.log(nextCD());
}
"#;

const PYTHON: &str = r#"import random

curve = [
@CURVE@
]

cdf = [
@CDF@
]

total = @TOTAL@
default_min = @MIN@
default_max = @MAX@
smooth = @SMOOTH@


def _density(start, end, pos):
    if smooth:
        return start + (end - start) * pos * pos * (3.0 - 2.0 * pos)
    return start + (end - start) * pos


def _area(start, end, pos):
    if smooth:
        p3 = pos * pos * pos
        return start * pos + (end - start) * (p3 - 0.5 * p3 * pos)
    return start * pos + 0.5 * (end - start) * pos * pos


def sample(u, minimum, maximum):
    r = min(max(u, 0.0), 1.0 - 1e-12)

    idx = 0
    while idx < len(cdf) - 2 and r >= cdf[idx + 1]:
        idx += 1

    start = curve[idx]
    end = curve[idx + 1]
    goal = (r - cdf[idx]) * total

    low = 0.0
    high = 1.0
    pos = 0.5
    for _ in range(24):
        miss = _area(start, end, pos) - goal
        if abs(miss) < 1e-13:
            break
        if miss < 0.0:
            low = pos
        else:
            high = pos
        slope = _density(start, end, pos)
        nxt = pos - miss / slope if slope > 1e-12 else 0.0
        pos = nxt if low < nxt < high else (low + high) * 0.5

    ratio = (idx + pos) / (len(curve) - 1.0)
    return minimum + ratio * (maximum - minimum)


def take(minimum, maximum):
    return sample(random.random(), minimum, maximum)


def next_cd():
    return take(default_min, default_max)
@TEST@"#;

const PYTHON_TEST: &str = r#"

if __name__ == "__main__":
    print([round(next_cd(), 3) for _ in range(5)])
"#;

const RUST: &str = r#"use std::cell::Cell;
use std::time::{SystemTime, UNIX_EPOCH};

const CURVE: [f64; @N@] = [
@CURVE@
];

const CDF: [f64; @N@] = [
@CDF@
];

const TOTAL: f64 = @TOTAL@;
const DEFAULT_MIN: f64 = @MIN@;
const DEFAULT_MAX: f64 = @MAX@;
const SMOOTH: bool = @SMOOTH@;

fn density(start: f64, end: f64, pos: f64) -> f64 {
    if SMOOTH {
        start + (end - start) * pos * pos * (3.0 - 2.0 * pos)
    } else {
        start + (end - start) * pos
    }
}

fn area(start: f64, end: f64, pos: f64) -> f64 {
    if SMOOTH {
        let p3 = pos * pos * pos;
        start * pos + (end - start) * (p3 - 0.5 * p3 * pos)
    } else {
        start * pos + 0.5 * (end - start) * pos * pos
    }
}

pub fn sample(u: f64, min: f64, max: f64) -> f64 {
    let r = u.clamp(0.0, 1.0 - 1e-12);

    let mut idx = 0;
    while idx < CDF.len() - 2 && r >= CDF[idx + 1] {
        idx += 1;
    }

    let start = CURVE[idx];
    let end = CURVE[idx + 1];
    let goal = (r - CDF[idx]) * TOTAL;

    let (mut low, mut high, mut pos) = (0.0, 1.0, 0.5);
    for _ in 0..24 {
        let miss = area(start, end, pos) - goal;
        if miss.abs() < 1e-13 {
            break;
        }
        if miss < 0.0 {
            low = pos;
        } else {
            high = pos;
        }
        let slope = density(start, end, pos);
        let next = if slope > 1e-12 { pos - miss / slope } else { 0.0 };
        pos = if next > low && next < high { next } else { (low + high) * 0.5 };
    }

    let ratio = (idx as f64 + pos) / (CURVE.len() - 1) as f64;
    min + ratio * (max - min)
}

thread_local! {
    static STATE: Cell<u64> = Cell::new(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1)
            | 1,
    );
}

fn uniform() -> f64 {
    STATE.with(|state| {
        let mut x = state.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        state.set(x);
        (x >> 11) as f64 / 9007199254740992.0
    })
}

pub fn take(min: f64, max: f64) -> f64 {
    sample(uniform(), min, max)
}

pub fn next_cd() -> f32 {
    take(DEFAULT_MIN, DEFAULT_MAX) as f32
}
@TEST@"#;

const RUST_TEST: &str = r#"
fn main() {
    for _ in 0..5 {
        println!("{:.3}", next_cd());
    }
}
"#;

const CPP: &str = r#"#include <algorithm>
#include <array>
#include <cmath>
#include <cstddef>
@IMPORTS@#include <random>

namespace ExileR {

    constexpr std::array<double, @N@> curve = {{
@CURVE@
    }};

    constexpr std::array<double, @N@> cdf = {{
@CDF@
    }};

    constexpr double total = @TOTAL@;
    constexpr double defaultMin = @MIN@;
    constexpr double defaultMax = @MAX@;
    constexpr bool smooth = @SMOOTH@;

    inline double density(double start, double end, double pos) {
        if (smooth) {
            return start + (end - start) * pos * pos * (3.0 - 2.0 * pos);
        }
        return start + (end - start) * pos;
    }

    inline double area(double start, double end, double pos) {
        if (smooth) {
            const double p3 = pos * pos * pos;
            return start * pos + (end - start) * (p3 - 0.5 * p3 * pos);
        }
        return start * pos + 0.5 * (end - start) * pos * pos;
    }

    inline double sample(double u, double from, double to) {
        const double r = std::min(std::max(u, 0.0), 1.0 - 1e-12);

        std::size_t idx = 0;
        while (idx < cdf.size() - 2 && r >= cdf[idx + 1]) {
            ++idx;
        }

        const double start = curve[idx];
        const double end = curve[idx + 1];
        const double goal = (r - cdf[idx]) * total;

        double low = 0.0;
        double high = 1.0;
        double pos = 0.5;
        for (int step = 0; step < 24; ++step) {
            const double miss = area(start, end, pos) - goal;
            if (std::fabs(miss) < 1e-13) {
                break;
            }
            if (miss < 0.0) {
                low = pos;
            } else {
                high = pos;
            }
            const double slope = density(start, end, pos);
            const double next = slope > 1e-12 ? pos - miss / slope : 0.0;
            pos = (next > low && next < high) ? next : (low + high) * 0.5;
        }

        const double ratio = (static_cast<double>(idx) + pos) / (curve.size() - 1.0);
        return from + ratio * (to - from);
    }

    inline double take(double from, double to) {
        static thread_local std::mt19937_64 rng{std::random_device{}()};
        static thread_local std::uniform_real_distribution<double> dist(0.0, 1.0);
        return sample(dist(rng), from, to);
    }

    inline float nextCD() {
        return static_cast<float>(take(defaultMin, defaultMax));
    }
}
@TEST@"#;

const CPP_TEST: &str = r#"
int main() {
    for (int i = 0; i < 5; ++i) {
        std::cout << ExileR::nextCD() << '\n';
    }
    return 0;
}
"#;

const CSHARP: &str = r#"using System;

public static class ExileR {

    private static readonly double[] curve = {
@CURVE@
    };

    private static readonly double[] cdf = {
@CDF@
    };

    private const double total = @TOTAL@;
    private const double defaultMin = @MIN@;
    private const double defaultMax = @MAX@;
    private static readonly bool smooth = @SMOOTH@;

    public static float NextCD() {
        return (float)Take(defaultMin, defaultMax);
    }

    public static double Take(double min, double max) {
        return Sample(Random.Shared.NextDouble(), min, max);
    }

    public static double Sample(double u, double min, double max) {
        double r = Math.Min(Math.Max(u, 0.0), 1.0 - 1e-12);

        int idx = 0;
        while (idx < cdf.Length - 2 && r >= cdf[idx + 1]) {
            idx++;
        }

        double start = curve[idx];
        double end = curve[idx + 1];
        double goal = (r - cdf[idx]) * total;

        double low = 0.0;
        double high = 1.0;
        double pos = 0.5;
        for (int step = 0; step < 24; step++) {
            double miss = Area(start, end, pos) - goal;
            if (Math.Abs(miss) < 1e-13) {
                break;
            }
            if (miss < 0.0) {
                low = pos;
            } else {
                high = pos;
            }
            double slope = Density(start, end, pos);
            double next = slope > 1e-12 ? pos - miss / slope : 0.0;
            pos = next > low && next < high ? next : (low + high) * 0.5;
        }

        double ratio = (idx + pos) / (curve.Length - 1.0);
        return min + ratio * (max - min);
    }

    private static double Density(double start, double end, double pos) {
        if (smooth) {
            return start + (end - start) * pos * pos * (3.0 - 2.0 * pos);
        }
        return start + (end - start) * pos;
    }

    private static double Area(double start, double end, double pos) {
        if (smooth) {
            double p3 = pos * pos * pos;
            return start * pos + (end - start) * (p3 - 0.5 * p3 * pos);
        }
        return start * pos + 0.5 * (end - start) * pos * pos;
    }
@TEST@}
"#;

const CSHARP_TEST: &str = r#"
    public static void Main() {
        for (int i = 0; i < 5; i++) {
            Console.WriteLine(NextCD());
        }
    }
"#;

pub fn build_code(o: &CodeOpts<'_>) -> String {
    let sampler = CurveSampler::new(o.curve, o.smooth);
    let n = sampler.curve().len();
    let raw_min = if o.min_v.is_finite() { o.min_v as f64 } else { 0.0 };
    let raw_max = if o.max_v.is_finite() { o.max_v as f64 } else { 1.0 };
    let (min_v, max_v) = (raw_min.min(raw_max), raw_min.max(raw_max));

    let (template, test, imports) = match o.lang {
        OutLang::Java => (JAVA, JAVA_TEST, ""),
        OutLang::Js => (JS, JS_TEST, ""),
        OutLang::Python => (PYTHON, PYTHON_TEST, ""),
        OutLang::Rust => (RUST, RUST_TEST, ""),
        OutLang::Cpp => (CPP, CPP_TEST, "#include <iostream>\n"),
        OutLang::CSharp => (CSHARP, CSHARP_TEST, ""),
    };

    let smooth = match (o.lang, o.smooth) {
        (OutLang::Python, true) => "True",
        (OutLang::Python, false) => "False",
        (_, true) => "true",
        (_, false) => "false",
    };

    let indent = match o.lang {
        OutLang::Js | OutLang::Python | OutLang::Rust => "    ",
        _ => "        ",
    };

    let imports = if o.lang == OutLang::Python { "" } else { imports };
    let imports = if o.lang == OutLang::Cpp && !o.include_test { "" } else { imports };

    template
        .replace("@CURVE@", &table(sampler.curve(), indent))
        .replace("@CDF@", &table(sampler.cdf(), indent))
        .replace("@TOTAL@", &fixed(sampler.total()))
        .replace("@MIN@", &bound(min_v))
        .replace("@MAX@", &bound(max_v))
        .replace("@SMOOTH@", smooth)
        .replace("@N@", &n.to_string())
        .replace("@IMPORTS@", imports)
        .replace("@TEST@", if o.include_test { test } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_has_no_comments_or_placeholders() {
        for lang in OutLang::ALL {
            for include_test in [false, true] {
                let code = build_code(&CodeOpts {
                    lang,
                    curve: &[0.1, 0.5, 1.0, 0.4, 0.2],
                    min_v: 45.0,
                    max_v: 180.0,
                    smooth: true,
                    include_test,
                });
                assert!(!code.contains('@'), "{lang:?}");
                assert!(code.contains("1.00000000") || code.contains("0.00000000"), "{lang:?}");
                assert!(!code.contains("//"), "{lang:?}");
            }
        }
    }

    #[test]
    fn swapped_bounds_are_ordered() {
        let code = build_code(&CodeOpts {
            lang: OutLang::Js,
            curve: &[0.5, 0.5],
            min_v: 9.0,
            max_v: 3.0,
            smooth: false,
            include_test: false,
        });
        assert!(code.contains("defaultMin = 3.00;") && code.contains("defaultMax = 9.00;"));
    }
}
