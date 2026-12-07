// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! The curves that drive movement II: the calcium trace, its spike onsets and
//! the CaMKII activity read from it.

use crate::Result;
use crate::options::{SPIKE_THRESHOLD, Trace};
use egg_activation_models::{EggActivationParams, calcium_trace, camkii_decoder};

/// The time step of the model's calcium trace and of the CaMKII decoder, in seconds.
const STEP_S: f64 = 1.0;

/// Linear interpolation of the points `(xp[j], fp[j])` at `x`, as
/// `numpy.interp`: `fp[0]` at or before `xp[0]`, the last `fp` at or after the
/// last `xp`, and `slope · (x − xp[j]) + fp[j]` between `xp[j]` and
/// `xp[j + 1]`, so a point's own value at its own `x`; NaN for an `x` that is
/// NaN, or without points. `xp` must be increasing and as long as `fp`.
///
/// None of the libraries underneath has a public interpolation yet
/// (sonification-core's `audify` has its own inside); this one is kept
/// private until it can move to signal-core.
pub(crate) fn interp(x: f64, xp: &[f64], fp: &[f64]) -> f64 {
    let Some(last) = xp.len().checked_sub(1) else {
        return f64::NAN; // no points
    };
    if x.is_nan() {
        return x;
    }
    if x <= xp[0] {
        return fp[0];
    }
    if x >= xp[last] {
        return fp[last];
    }
    let j = xp.partition_point(|&p| p <= x) - 1; // xp[j] <= x < xp[j + 1]
    let slope = (fp[j + 1] - fp[j]) / (xp[j + 1] - xp[j]);
    slope * (x - xp[j]) + fp[j]
}

/// The calcium trace of movement II and what is read from it.
pub(crate) struct Curves {
    /// The times of the calcium samples, in seconds from the first.
    pub t: Vec<f64>,
    /// The normalised calcium at those times.
    pub ca: Vec<f64>,
    /// The onset time of every calcium spike.
    pub onsets: Vec<f64>,
    /// The times of the CaMKII decoder's samples: every second from 0.
    pub grid: Vec<f64>,
    /// The CaMKII activity at `grid`.
    pub activity: Vec<f64>,
    /// The integrated activity at `grid`, from 0 to 1.
    pub progress: Vec<f64>,
}

impl Curves {
    /// The real time the calcium trace spans, in seconds.
    pub fn span(&self) -> f64 {
        self.t.last().copied().unwrap_or(0.0)
    }
}

/// The curves for the egg-model parameters `params`.
///
/// Without a trace, the calcium is egg-activation-models' `calcium_trace` at
/// one sample a second, with its own spike onsets. With a measured trace, the
/// calcium is the trace itself (its times counted from its first sample), and
/// a spike starts at every sample that reaches 0.5 from below. Either way the
/// CaMKII activity is `camkii_decoder` at one sample a second: a measured
/// trace is first interpolated linearly onto that grid, the step the model's
/// time constants were chosen for, whatever its own sampling.
pub(crate) fn curves(params: &EggActivationParams, trace: Option<&Trace>) -> Result<Curves> {
    let Some(trace) = trace else {
        let (t, ca, onsets) = calcium_trace(params, STEP_S)?;
        let (activity, progress) = camkii_decoder(&t, &ca, params)?;
        return Ok(Curves {
            grid: t.clone(),
            t,
            ca,
            onsets,
            activity,
            progress,
        });
    };
    trace.check()?;
    let t: Vec<f64> = trace.t.iter().map(|x| x - trace.t[0]).collect();
    let ca = trace.values.clone();
    let onsets = (1..t.len())
        .filter(|&i| ca[i] >= SPIKE_THRESHOLD && ca[i - 1] < SPIKE_THRESHOLD)
        .map(|i| t[i])
        .collect();
    let steps = (trace.span() / STEP_S).floor() as usize;
    let grid: Vec<f64> = (0..=steps).map(|i| i as f64 * STEP_S).collect();
    let on_grid: Vec<f64> = grid.iter().map(|&x| interp(x, &t, &ca)).collect();
    let (activity, progress) = camkii_decoder(&grid, &on_grid, params)?;
    Ok(Curves {
        t,
        ca,
        onsets,
        grid,
        activity,
        progress,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interp_follows_numpy() {
        let (xp, fp) = ([0.0, 1.0, 3.0], [10.0, 20.0, 0.0]);
        // numpy.interp([-1, 0, 0.25, 1, 2, 3, 9], xp, fp) = [10, 10, 12.5, 20, 10, 0, 0]
        let got: Vec<f64> = [-1.0, 0.0, 0.25, 1.0, 2.0, 3.0, 9.0]
            .iter()
            .map(|&x| interp(x, &xp, &fp))
            .collect();
        assert_eq!(got, [10.0, 10.0, 12.5, 20.0, 10.0, 0.0, 0.0]);
        assert_eq!(interp(5.0, &[2.0], &[7.0]), 7.0);
        assert!(interp(f64::NAN, &xp, &fp).is_nan() && interp(1.0, &[], &[]).is_nan());
    }

    #[test]
    fn the_model_curves_are_the_human_preset() {
        let c = curves(&EggActivationParams::human(), None).unwrap();
        assert_eq!(
            (c.t.len(), c.onsets.len(), c.span()),
            (21_600, 21, 21_599.0)
        );
        assert_eq!(c.grid, c.t);
        assert!(c.activity.iter().all(|a| (0.0..=1.0).contains(a)));
        assert!(c.progress[21_599] > 0.999);
    }

    #[test]
    fn a_measured_trace_is_decoded_on_a_one_second_grid() {
        // Two square pulses sampled every 30 s, starting at 100 s.
        let t: Vec<f64> = (0..41).map(|i| 100.0 + 30.0 * f64::from(i)).collect();
        let values: Vec<f64> = (0..41)
            .map(|i| {
                if (5..9).contains(&i) || (20..24).contains(&i) {
                    1.0
                } else {
                    0.0
                }
            })
            .collect();
        let trace = Trace { t, values };
        let c = curves(&EggActivationParams::human(), Some(&trace)).unwrap();
        assert_eq!(c.onsets, [150.0, 600.0]);
        assert_eq!((c.span(), c.grid.len()), (1200.0, 1201));
        assert_eq!(c.t[0], 0.0);
        assert!(c.activity[160] > 0.5 && c.activity[565] < 0.03);
        // A spike starts at the sample that reaches 0.5 from below: 0.5 itself
        // counts, and a trace that starts at or above it has no onset there.
        let onsets = |values: &[f64]| {
            let t = (0..values.len()).map(|i| 10.0 * i as f64).collect();
            let values = values.to_vec();
            let trace = Trace { t, values };
            let c = curves(&EggActivationParams::human(), Some(&trace)).unwrap();
            c.onsets
        };
        assert_eq!(onsets(&[0.4, 0.5, 0.6]), [10.0]);
        assert_eq!(onsets(&[0.4, 0.4999, 0.6]), [20.0]);
        assert_eq!(onsets(&[0.5, 0.4, 0.5, 0.5, 0.2, 0.9]), [20.0, 50.0]);
        assert_eq!(onsets(&[1.0, 1.0, 0.5]), [] as [f64; 0]);
        // The decoder's grid is every whole second the trace covers: a span
        // of 100.7 s gives the 101 points from 0 to 100.
        let fraction = Trace {
            t: vec![0.0, 50.0, 100.7],
            values: vec![0.0, 1.0, 0.0],
        };
        let c = curves(&EggActivationParams::human(), Some(&fraction)).unwrap();
        assert_eq!((c.grid.len(), c.grid[100], c.span()), (101, 100.0, 100.7));
        let uneven = Trace {
            t: vec![0.0, 1.0, 5.0],
            values: vec![0.0, 1.0, 0.0],
        };
        assert_eq!(
            curves(&EggActivationParams::human(), Some(&uneven))
                .unwrap()
                .grid
                .len(),
            6
        );
        let bad = Trace {
            t: vec![0.0, 0.0],
            values: vec![0.0, 1.0],
        };
        assert_eq!(
            curves(&EggActivationParams::human(), Some(&bad))
                .err()
                .unwrap()
                .name(),
            "trace"
        );
    }
}
