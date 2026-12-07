/-
SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
-/
import SonificationCore.TimeMap

/-!
# Movements II and III: time compression

Both movements fit a span of real time into their length with sonification-core's
time map, `start + t / k` (`SonificationCore.timeMap`, Rust `TimeMap::to_audio`).

* Movement II (Rust `activation`): the speed-up is `real_span_s / d`, `T / D` here,
  and the pad and the shimmer read their curves at the real time
  `(a − start) · (T / D)` of audio time `a`. `time_compression` says where every
  real time lands, and that this reading undoes the map (`genesis:TIME-COMPRESSION`).
* Movement III (Rust `cleavage`): the data is in hours. With
  `hours_per_s = span_h / d`, `S / D` here, the notes go through the time map with
  the speed-up `3600 · hours_per_s` at the real time `3600 · h` seconds, while the
  harmonics enter at `h / hours_per_s` seconds into the movement. `cleavage_clock`
  says that both are the same moment, and where it lies (`genesis:CLEAVAGE-CLOCK`).

That the time map keeps the order of events and every ratio of durations is
sonification-core's `sonify:TIME-MAP`, referenced, not proved again here; its Lean
theorem `SonificationCore.time_map` gives the order and the inverse used below.

These are statements about exact real numbers; the Rust code's floating-point
rounding is checked by the golden vectors, not here.
-/

namespace FertilizationSonification

open SonificationCore RhythmUnits

/-- With the speed-up `T / D`, real time `t` is heard `t / T` of the way through the `D`
seconds that start at `start`. -/
theorem timeMap_fit (start : ℝ) {T : ℝ} (hT : T ≠ 0) (D t : ℝ) :
    timeMap start (T / D) t = start + t / T * D := by
  simp only [timeMap, scalePeriod]
  field_simp

/-- **genesis:TIME-COMPRESSION.** A real span of `T > 0` seconds is fitted into a movement of
`D > 0` seconds that starts at `start` with the speed-up `T / D`. Then real time `t` is heard
at `start + (t / T) · D`; time 0 is heard at the movement's start and time `T` at its end;
every time from 0 to `T` is heard inside the movement; and `(a − start) · (T / D)`
(sonification-core's `timeInv`) at the audio time `a` of real time `t` is `t` again. -/
theorem time_compression (start : ℝ) {T D : ℝ} (hT : 0 < T) (hD : 0 < D) :
    (∀ t, timeMap start (T / D) t = start + t / T * D) ∧
      timeMap start (T / D) 0 = start ∧ timeMap start (T / D) T = start + D ∧
      (∀ t, 0 ≤ t → t ≤ T →
        start ≤ timeMap start (T / D) t ∧ timeMap start (T / D) t ≤ start + D) ∧
      ∀ t, (timeMap start (T / D) t - start) * (T / D) = t := by
  have fit := timeMap_fit start hT.ne' D
  have h0 : timeMap start (T / D) 0 = start := by rw [fit, zero_div, zero_mul, add_zero]
  have h1 : timeMap start (T / D) T = start + D := by rw [fit, div_self hT.ne', one_mul]
  obtain ⟨mono, -, inv, -⟩ := time_map start (div_pos hT hD)
  refine ⟨fit, h0, h1, fun t ht0 htT => ⟨?_, ?_⟩, inv⟩
  · have h := mono.monotone ht0
    rwa [h0] at h
  · have h := mono.monotone htT
    rwa [h1] at h

/-- **genesis:CLEAVAGE-CLOCK.** A span of `S > 0` hours is fitted into a movement of `D > 0`
seconds that starts at `start`, so that one audio second holds `S / D` hours. Then the time map
with the speed-up `3600 · (S / D)` hears the real time of `3600 · h` seconds at
`start + h / (S / D)`, which is `start + (h / S) · D`, and every hour from 0 to `S` is heard
inside the movement. -/
theorem cleavage_clock (start : ℝ) {S D : ℝ} (hS : 0 < S) (hD : 0 < D) :
    (∀ h, timeMap start (3600 * (S / D)) (3600 * h) = start + h / (S / D)) ∧
      (∀ h, timeMap start (3600 * (S / D)) (3600 * h) = start + h / S * D) ∧
      ∀ h, 0 ≤ h → h ≤ S →
        start ≤ timeMap start (3600 * (S / D)) (3600 * h) ∧
          timeMap start (3600 * (S / D)) (3600 * h) ≤ start + D := by
  have h3600 : (3600 : ℝ) ≠ 0 := by norm_num
  obtain ⟨fit, -, -, inside, -⟩ :=
    time_compression start (T := 3600 * S) (mul_pos (by norm_num) hS) hD
  rw [mul_div_assoc] at fit inside
  refine ⟨fun h => ?_, fun h => ?_, fun h h0 h1 => inside (3600 * h) (by positivity) (by linarith)⟩
  · simp only [timeMap, scalePeriod]
    rw [mul_div_mul_left _ _ h3600]
  · rw [fit, mul_div_mul_left _ _ h3600]

end FertilizationSonification
