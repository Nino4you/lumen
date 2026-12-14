//! An SVG chart driven by signals. Three inputs feed one computed path;
//! each change writes a single `d` attribute.

use crate::platform;
use lumivy::{computed, signal, view, Computed, Signal, View};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

const W: f64 = 600.0;
const H: f64 = 220.0;
const STEPS: usize = 120;

/// Sine to about 1e-6, without pulling libm into the WebAssembly build.
fn sin(x: f64) -> f64 {
    let mut x = x - TAU * (x / TAU + 0.5).floor();
    if x > FRAC_PI_2 {
        x = PI - x;
    } else if x < -FRAC_PI_2 {
        x = -PI - x;
    }
    let x2 = x * x;
    x * (1.0 - x2 / 6.0 * (1.0 - x2 / 20.0 * (1.0 - x2 / 42.0 * (1.0 - x2 / 72.0))))
}

fn wave_y(x: f64, freq: f64, amp: f64, phase: f64) -> f64 {
    H / 2.0 - amp * sin(TAU * freq * x / W + phase)
}

/// `v` with one decimal, using integer formatting only (keeps the float
/// formatting code out of the bundle).
fn push_tenths(out: &mut String, v: f64) {
    use std::fmt::Write as _;
    let t = (v * 10.0 + 0.5).floor() as i64;
    let sign = if t < 0 { "-" } else { "" };
    let t = t.unsigned_abs();
    let _ = write!(out, "{sign}{}.{}", t / 10, t % 10);
}

fn path(freq: f64, amp: f64, phase: f64) -> String {
    let mut d = String::with_capacity(STEPS * 14);
    for i in 0..=STEPS {
        let x = W * i as f64 / STEPS as f64;
        d.push(if i == 0 { 'M' } else { 'L' });
        push_tenths(&mut d, x);
        d.push(' ');
        push_tenths(&mut d, wave_y(x, freq, amp, phase));
    }
    d
}

fn number(s: Signal<String>) -> Computed<f64> {
    computed(move || s.with(|v| f64::from(v.parse::<u32>().unwrap_or(0))))
}

/// Advances the phase once per frame while playing.
fn tick(phase: Signal<f64>, playing: Signal<bool>) {
    if !playing.get_untracked() {
        return;
    }
    phase.update(|p| *p = (*p + 0.06) % TAU);
    platform::next_frame(move || tick(phase, playing));
}

pub fn demo() -> View {
    let freq_in = signal(String::from("2"));
    let amp_in = signal(String::from("60"));
    let phase = signal(0.0f64);
    let playing = signal(false);
    let freq = number(freq_in);
    let amp = number(amp_in);

    let d = computed(move || path(freq.get(), amp.get(), phase.get()));
    let dot_y = move || {
        let mut s = String::new();
        push_tenths(&mut s, wave_y(W / 2.0, freq.get(), amp.get(), phase.get()));
        s
    };

    let toggle = move || {
        let play = !playing.get_untracked();
        playing.set(play);
        if play {
            tick(phase, playing);
        }
    };

    view! {
        <div class="wave">
            <svg class="wave-chart" viewBox="0 0 600 220" role="img" aria-label="Sine wave that follows the controls">
                <line class="wave-axis" x1="0" y1="110" x2="600" y2="110"></line>
                <line class="wave-axis" x1="300" y1="0" x2="300" y2="220"></line>
                <path class="wave-line" d={d}></path>
                <circle class="wave-dot" cx="300" cy={dot_y} r="6"></circle>
            </svg>
            <div class="wave-controls">
                <label>
                    <span>"Frequency " <output>{freq_in}</output></span>
                    <input type="range" min="1" max="8" step="1" bind:value={freq_in} />
                </label>
                <label>
                    <span>"Amplitude " <output>{amp_in}</output></span>
                    <input type="range" min="0" max="100" step="5" bind:value={amp_in} />
                </label>
                <button type="button" class="btn quiet"
                    aria-pressed={move || if playing.get() { "true" } else { "false" }}
                    on:click={toggle}>
                    {move || if playing.get() { "Pause" } else { "Play" }}
                </button>
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sin_matches_std() {
        let mut x = -20.0;
        while x < 20.0 {
            assert!((sin(x) - x.sin()).abs() < 1e-5, "{x}");
            x += 0.01;
        }
    }

    #[test]
    fn tenths() {
        let mut s = String::new();
        for v in [0.0, 1.25, -0.04, -3.96, 110.0] {
            push_tenths(&mut s, v);
            s.push(',');
        }
        assert_eq!(s, "0.0,1.3,0.0,-4.0,110.0,");
    }
}
