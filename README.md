# Exile (R)

**Draw a probability curve. Get code that follows it.**

Exile (R) is a fast desktop editor, written in Rust, for shaping how random values are distributed and exporting a ready-to-paste sampler in **Java, JavaScript, Python, Rust, C++ and C#**. Instead of flat random numbers, you get values that cluster where you want them: human-looking click delays, natural spawn timing, skewed ranges, spiky patterns.

## Features

- **Visual curve editor.** Drag points, hold Shift to paint across several, or use Soften, Sharpen, Invert, Mirror and Snap.
- **Live mixer.** Blend 22 built-in shapes (Gaussian, Log-normal, Pareto, Cauchy, Bimodal, Comb and more) with sliders. Each shape is scaled by area, so a tall narrow shape never drowns out a flat one.
- **Mix styles.** Roll a random blend in the style you pick: Balanced, Smooth, Spiky, Human rhythm, Heavy tail, Two peaks or Chaos.
- **True preview.** The bars show what the exported code will really produce, plus the expected average, median and 80% range.
- **Click recorder.** Tap your own rhythm (timed or manual) and turn it into a curve.
- **One-click export.** Syntax-highlighted, selectable code with Copy all and Save file. No dependencies in the output.
- **Light on resources.** The app redraws only when something changes, uses the OpenGL renderer, and generates code only when you stop dragging.

## Output API

Every language gets the same three functions:

| Function | Returns |
|---|---|
| `nextCD()` | A value between your default Min and Max |
| `take(min, max)` | A value in a range you choose at call time |
| `sample(u, min, max)` | A value from your own random number `u` between 0 and 1 |

## Build and run

```
cargo run --release
```

Headless benchmark: `cargo run --release -- --bench 1000000`

Saved profiles are stored in `exile_profiles.txt` next to where you launch the app.

## How it works

The curve is treated as a density: taller means more likely. Exile measures the area under each segment, builds a cumulative distribution, then maps a random number through it to a position in your range (inverse transform sampling). The generated code uses the same steps with a safeguarded Newton solve, so it behaves like the preview.

Presets are editable shape templates, not exact statistical samplers.
