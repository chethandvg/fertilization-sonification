/-
SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
-/
import PitchMath.Basic
import PitchMath.Octaves
import SonificationCore.Maps

/-!
# Movement III: the harmonic ladder

In the Rust function `cleavage`, the harmonic numbered `k` sounds at pitch-math's
`harmonic(f0, k)`, `k · f0` (`PitchMath.harmonic`), and with `N` cells the harmonics
1 to `N` have entered, so the top one is `N · f0`. The stage of `N` cells is marked
by a chime whose pitch is sonification-core's linear map through `(0, 0)` and
`(1, 2 · f0)` at `N` (`stageChime`, built on `SonificationCore.linMap` and
`PitchMath.octaveTranspose`).

* `harmonic_ladder`: two harmonics stand in the ratio of their numbers, whatever
  `f0` is, and twice the cells put the top harmonic exactly one octave higher
  (`genesis:HARMONIC-LADDER`). The octave is pitch-math's `cents_octave`
  (`pitch:CENTS-OCTAVE`), reused.
* `stage_chime`: the chime of the stage of `N` cells sounds the frequency of
  harmonic `2N`, one octave above that stage's top harmonic (`genesis:STAGE-CHIME`).

Which harmonics are whole octaves of `f0` is pitch-math's
`pitch:HARMONIC-OCTAVE-IFF-POW2`, referenced, not proved again here.

These are statements about exact real numbers; the Rust code's floating-point
rounding is checked by the golden vectors, not here.
-/

namespace FertilizationSonification

open PitchMath RhythmUnits SonificationCore

/-- Rust `cleavage`: the pitch of the chime that marks the stage of `n` cells, the linear map
through `(0, 0)` and `(1, 2 · f0)` at `n`. -/
noncomputable def stageChime (f0 : ℝ) (n : ℕ) : ℝ := linMap 0 1 0 (octaveTranspose f0 1) n

/-- **genesis:HARMONIC-LADDER.** For `f0 > 0`, harmonics `m` and `n ≥ 1` of `f0` stand in the
ratio `m / n`, whatever `f0` is, and for `n ≥ 1` harmonic `2n` lies exactly 1200 cents, one
octave, above harmonic `n`. -/
theorem harmonic_ladder {f0 : ℝ} (hf0 : 0 < f0) :
    (∀ m n : ℕ, 0 < n → ratio (harmonic f0 m) (harmonic f0 n) = (m : ℝ) / n) ∧
      ∀ n : ℕ, 0 < n → cents (harmonic f0 n) (harmonic f0 (2 * n)) = 1200 := by
  refine ⟨fun m n _ => ?_, fun n hn => ?_⟩
  · simp only [harmonic, scaleFrequency, ratio]
    exact mul_div_mul_left _ _ hf0.ne'
  · have h : harmonic f0 (2 * n) = 2 * harmonic f0 n := by
      simp only [harmonic, scaleFrequency]
      push_cast
      ring
    rw [h]
    exact cents_octave (mul_pos hf0 (Nat.cast_pos.mpr hn))

/-- **genesis:STAGE-CHIME.** For `f0 > 0` and `n ≥ 1` cells, the chime of the stage sounds the
frequency of harmonic `2n` of `f0`, exactly 1200 cents above harmonic `n`, the stage's top
harmonic. -/
theorem stage_chime {f0 : ℝ} (hf0 : 0 < f0) {n : ℕ} (hn : 0 < n) :
    stageChime f0 n = harmonic f0 (2 * n) ∧ cents (harmonic f0 n) (stageChime f0 n) = 1200 := by
  have h : stageChime f0 n = harmonic f0 (2 * n) := by
    simp only [stageChime, linMap, unitPos, octaveTranspose, harmonic, scaleFrequency, zpow_one]
    push_cast
    ring
  exact ⟨h, h ▸ (harmonic_ladder hf0).2 n hn⟩

end FertilizationSonification
