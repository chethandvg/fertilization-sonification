/-
SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
-/
import RhythmUnits.Basic
import BiologicalRhythmsDataset.Interpolation

/-!
# Movement IV: the heartbeat

In the Rust function `heart`, a beat at `t` seconds into the movement has the
gestational age `weeks(t) = w₀ + (w₁ − w₀) · t / D` (`ageAt`), where `w₀` and `w₁`
are the first and the last week the dataset's heart-rate medians cover, and the
next beat comes `period_from_hz(hz_from_bpm(b))` seconds later (`beatGap`, built on
`RhythmUnits.periodFromHz` and `RhythmUnits.hzFromBpm`), where `b` is the dataset's
rate at that age in beats a minute.

* `heartbeat_spacing`: the gap is `60 / b` seconds, a faster heart gives a strictly
  shorter gap, and a rate between `lo` and `hi` gives a gap between `60 / hi` and
  `60 / lo` (`genesis:HEARTBEAT-SPACING`).
* `heart_age_in_range`: the age starts at `w₀`, ends at `w₁` and stays between
  them for the whole movement, so the rate is only ever asked for at weeks the
  dataset covers (`genesis:HEART-AGE-IN-RANGE`). The age is the dataset's `lerp`
  through `(0, w₀)` and `(D, w₁)`, so this reuses its theorems `lerp_at_ends`
  (`bio:INTERPOLATION-AT-MEASUREMENTS`) and `lerp_between`
  (`bio:INTERPOLATION-BOUNDED`).

That the rate at an age between two medians lies between those medians is
`bio:INTERPOLATION-BOUNDED` itself, referenced, not proved again here.

These are statements about exact real numbers; the Rust code's floating-point
rounding is checked by the golden vectors, not here.
-/

namespace FertilizationSonification

open RhythmUnits BiologicalRhythmsDataset

/-- Rust `heart`: the seconds from one beat to the next at `b` beats a minute,
`period_from_hz(hz_from_bpm(b))`. -/
noncomputable def beatGap (b : ℝ) : ℝ := periodFromHz (hzFromBpm b)

/-- Rust `weeks` in `heart`: the gestational age `t` seconds into a movement of `D` seconds,
as the age runs from `w₀` to `w₁` weeks. -/
noncomputable def ageAt (w₀ w₁ D t : ℝ) : ℝ := w₀ + (w₁ - w₀) * t / D

/-- The gap between two beats is `60 / b` seconds. -/
theorem beatGap_eq (b : ℝ) : beatGap b = 60 / b := by
  simp only [beatGap, periodFromHz, hzFromBpm, one_div_div]

/-- The age is the dataset's interpolation through `(0, w₀)` and `(D, w₁)`. -/
theorem ageAt_eq_lerp (w₀ w₁ D t : ℝ) : ageAt w₀ w₁ D t = lerp 0 w₀ D w₁ t := by
  simp only [ageAt, lerp, sub_zero]
  ring

/-- **genesis:HEARTBEAT-SPACING.** At `b > 0` beats a minute the next beat comes `60 / b`
seconds later; of two rates `0 < b₁ < b₂` the faster has the strictly shorter gap; and a rate
`b` with `0 < lo ≤ b ≤ hi` has a gap from `60 / hi` to `60 / lo` seconds. -/
theorem heartbeat_spacing :
    (∀ b : ℝ, 0 < b → beatGap b = 60 / b) ∧
      (∀ b₁ b₂ : ℝ, 0 < b₁ → b₁ < b₂ → beatGap b₂ < beatGap b₁) ∧
      ∀ lo hi b : ℝ, 0 < lo → lo ≤ b → b ≤ hi →
        60 / hi ≤ beatGap b ∧ beatGap b ≤ 60 / lo := by
  refine ⟨fun b _ => beatGap_eq b, fun b₁ b₂ h₁ h => ?_, fun lo hi b hlo hb hhi => ⟨?_, ?_⟩⟩
  · rw [beatGap_eq, beatGap_eq]
    exact div_lt_div_of_pos_left (by norm_num) h₁ h
  · rw [beatGap_eq]
    exact div_le_div_of_nonneg_left (by norm_num) (hlo.trans_le hb) hhi
  · rw [beatGap_eq]
    exact div_le_div_of_nonneg_left (by norm_num) hlo hb

/-- **genesis:HEART-AGE-IN-RANGE.** In a movement of `D > 0` seconds whose gestational age runs
from `w₀` to `w₁` weeks, the age is `w₀` at the start, `w₁` at the end, and at every time from
0 to `D` at least the smaller and at most the larger of `w₀` and `w₁`. -/
theorem heart_age_in_range (w₀ w₁ : ℝ) {D : ℝ} (hD : 0 < D) :
    ageAt w₀ w₁ D 0 = w₀ ∧ ageAt w₀ w₁ D D = w₁ ∧
      ∀ t, 0 ≤ t → t ≤ D → min w₀ w₁ ≤ ageAt w₀ w₁ D t ∧ ageAt w₀ w₁ D t ≤ max w₀ w₁ := by
  simp only [ageAt_eq_lerp]
  exact ⟨(lerp_at_ends w₀ w₁ hD.ne).1, (lerp_at_ends w₀ w₁ hD.ne).2,
    fun _ h0 h1 => lerp_between w₀ w₁ hD h0 h1⟩

end FertilizationSonification
