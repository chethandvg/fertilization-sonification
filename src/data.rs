// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! The claim ids of the data the piece reads, and the dataset's heart-rate range.

use crate::{GenesisError, Result};
use biological_rhythms_dataset as bio;

/// The claim ids the piece cites: `bio:` records of biological-rhythms-dataset,
/// `egg:` model claims of egg-activation-models, and this repository's own
/// `genesis:` assumptions.
pub(crate) mod claim {
    pub const SPERM_VISCOUS: &str = "bio:HUMAN-SPERM-BEAT-VISCOUS";
    pub const SPERM_DILUTED: &str = "bio:HUMAN-SPERM-BEAT-DILUTED-SEMEN";
    pub const SPERM_HYPERACTIVATED: &str = "bio:HUMAN-SPERM-BEAT-HYPERACTIVATED";
    pub const SPERM_MODEL: &str = "egg:SPERM-BEAT";
    pub const CILIA_HUMAN: &str = "bio:HUMAN-OVIDUCT-CILIA-BEAT";
    pub const CILIA_MOUSE: &str = "bio:MOUSE-OVIDUCT-CILIA-BEAT";
    pub const CALCIUM: &str = "egg:CALCIUM-TRACE-MODEL";
    pub const CAMKII: &str = "egg:CAMKII-MODEL";
    pub const THRESHOLDS: &str = "egg:EVENT-THRESHOLDS";
    pub const ZINC_SIZES: &str = "egg:ZINC-SPARK-SIZES";
    pub const ZINC_DELAY: &str = "egg:ZINC-SPARK-DELAY";
    pub const MORULA: &str = "bio:HUMAN-EMBRYO-TM";
    pub const BLASTULATION: &str = "bio:HUMAN-EMBRYO-TSB";
    pub const EXPANDED: &str = "bio:HUMAN-EMBRYO-TEB";
    pub const HEART_RATE: &str = "bio:HEART-RATE-AT";
    pub const SPERM_VOICES: &str = "genesis:SPERM-VOICES";
    pub const HOUR_MARKERS: &str = "genesis:HOUR-MARKERS";
    pub const MEASURED_TRACE: &str = "genesis:MEASURED-TRACE";
    pub const ZINC_BURST: &str = "genesis:ZINC-BURST";
    pub const CLEAVAGE_TIMELINE: &str = "genesis:CLEAVAGE-TIMELINE";
    pub const HEART_AGE_SWEEP: &str = "genesis:HEART-AGE-SWEEP";
    pub const MATERNAL_HEARTBEAT: &str = "genesis:MATERNAL-HEARTBEAT";
}

/// The gestational weeks the dataset's embryonic heart-rate medians cover, as
/// `heart_rate_at` reports them when asked for a week outside them.
///
/// The dataset has no function for the range itself, and the half-week by
/// which it places each weekly median is not in its records, so the range is
/// read from the error rather than retyped here.
pub(crate) fn heart_rate_weeks() -> Result<(f64, f64)> {
    match bio::heart_rate_at(f64::NAN) {
        Err(bio::Error::OutOfRange { min, max, .. }) => Ok((min, max)),
        Err(e) => Err(e.into()),
        Ok(bpm) => Err(GenesisError::new(
            "weeks",
            bpm,
            "rejected when it is not a number",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_heart_rate_range_is_the_datasets() {
        let (first, last) = heart_rate_weeks().unwrap();
        assert!(first < last);
        // The ends are covered, and the weeks just outside them are not.
        assert!(bio::heart_rate_at(first).is_ok() && bio::heart_rate_at(last).is_ok());
        assert!(bio::heart_rate_at(first - 1e-9).is_err());
        assert!(bio::heart_rate_at(last + 1e-9).is_err());
    }

    #[test]
    fn every_cited_dataset_record_exists() {
        for id in [
            claim::SPERM_VISCOUS,
            claim::SPERM_DILUTED,
            claim::SPERM_HYPERACTIVATED,
            claim::CILIA_HUMAN,
            claim::CILIA_MOUSE,
            claim::MORULA,
            claim::BLASTULATION,
            claim::EXPANDED,
        ] {
            assert!(bio::get(id).unwrap().value.is_some(), "{id}");
        }
    }
}
