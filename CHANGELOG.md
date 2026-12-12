# Changelog

## v0.3.0

**Code output**
- [+] Cleaner generated code: `ExileR`, readable names (`curve`, `cdf`, `total`, `defaultMin`, `start`, `goal`, `pos`)
- [+] `nextCD()`, `take(min, max)` and `sample(u, min, max)` in all six languages
- [+] Fixed 8-decimal tables, 6 numbers per row, no horizontal scrolling walls
- [+] Java output includes its own `ThreadLocalRandom` import, Rust output includes its own RNG
- [~] Sampler solve is now a safeguarded Newton step (about 24 iterations max, usually 3 to 5) instead of 40 bisection steps
- [-] Removed header comments from generated code

**Mixing**
- [+] Mix styles: Balanced, Smooth, Spiky, Human rhythm, Heavy tail, Two peaks, Chaos
- [+] Roll mix picks 2 to 8 shapes, random weights, random mirroring, noise and sharpen or soften passes
- [+] 7 new shapes: Laplace, Bimodal, Arcsine, Comb, Ramp Up, Half-normal, Twin Spikes (22 total)
- [+] Per-shape mirror toggle in the mixer
- [+] Soften and Sharpen buttons
- [-] Fixed the random generator using the same seed on every launch, so rolls repeat

**Stability and speed**
- [-] Fixed crash when changing the number of points
- [-] Fixed a second crash path when changing points after Clear
- [~] Code is generated only after you release the mouse, not on every dragged frame
- [~] Syntax highlighting is cached instead of rebuilt each frame
- [~] Curve drawn as one polyline instead of hundreds of segments
- [~] Switched to the OpenGL (glow) renderer for lower memory and GPU use
- [~] Recording timers repaint at 30 fps; the screen is idle otherwise
- [~] Release profile: fat LTO, single codegen unit, abort on panic, stripped binary
- [+] 10 unit tests, including a point-count crash regression test

## v0.2.0

**Fixes**
- [-] Clicking a point on the graph no longer leaves it stuck or skips code updates
- [-] Histogram no longer jitters (random samples replaced by exact stratified ones)
- [-] Removed the duplicated sampler; the app and exported code share one algorithm
- [-] `#include` lines no longer shown as comments
- [-] Recorded curves with identical gaps no longer produce a zero-width range
- [-] Presets no longer blur when the point count changes

**Features**
- [+] Live blending with per-shape share percentages
- [+] Blend by area so tall narrow shapes don't dominate flat ones
- [+] Presets built from formulas, exact at 3 to 32 points
- [+] Copy all button, selectable code box, Save file button
- [+] Real value labels on the graph axis and expected average, median and 80% range
- [+] Roll 12 values button
- [+] Shift-drag to paint across points
- [+] Delete custom profiles
- [+] Smoothed click-recording curves
- [~] Click timing taken on press instead of release
