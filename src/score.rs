// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! The score: one row per mapped biological event.

use crate::{GenesisError, Result, kind, object};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The first line of the score CSV: the columns of the earlier piece's score.
pub const SCORE_HEADER: &str = "movement,biological event,real value / time,audio time (s),mapping";

/// One row of the score: a biological event and where and how it is heard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScoreRow {
    /// The movement, such as `II Activation`.
    pub movement: String,
    /// The biological event, such as `Ca2+ spike 3`.
    pub event: String,
    /// The real value or the real time of the event, with its unit.
    pub real: String,
    /// When it is heard, in seconds from the start of the piece.
    pub audio_s: f64,
    /// How it is mapped to sound.
    pub mapping: String,
    /// The claim ids of the data and assumptions behind the row (not a column
    /// of the CSV).
    pub claims: Vec<String>,
}

/// Reads score rows from JSON text: an array of row objects, as a piece's
/// `score` is written. Anything else is an error, a row given as an array of
/// its fields included (serde alone would read that as a row).
pub fn score_from_json(text: &str) -> Result<Vec<ScoreRow>> {
    match serde_json::from_str(text)? {
        Value::Array(rows) => rows.into_iter().map(object).collect(),
        other => Err(GenesisError::text(
            "json",
            "a JSON array of score rows",
            kind(&other),
        )),
    }
}

/// A CSV field as Python's `csv.writer` writes it by default: quoted, with
/// every `"` doubled, only if it holds a comma, a quote or a line break.
fn field(text: &str) -> String {
    if text.contains([',', '"', '\r', '\n']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

/// The score as CSV text: [`SCORE_HEADER`], then one line per row with the
/// audio time to two decimals. Lines end in a line feed; fields are quoted as
/// Python's `csv.writer` quotes them.
pub fn score_csv(rows: &[ScoreRow]) -> String {
    let mut csv = format!("{SCORE_HEADER}\n");
    for row in rows {
        let time = format!("{:.2}", row.audio_s);
        let fields = [&row.movement, &row.event, &row.real, &time, &row.mapping];
        csv.push_str(&fields.map(|f| field(f)).join(","));
        csv.push('\n');
    }
    csv
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_with_commas_and_quotes_are_quoted() {
        let row = ScoreRow {
            movement: "II Activation".into(),
            event: "oviduct cilia / micro-vibration bed".into(),
            real: "5.3 Hz flutter".into(),
            audio_s: 35.5,
            mapping: "E1 drone, said \"softly\"".into(),
            claims: vec!["bio:HUMAN-OVIDUCT-CILIA-BEAT".into()],
        };
        assert_eq!(
            score_csv(&[row]),
            "movement,biological event,real value / time,audio time (s),mapping\n\
             II Activation,oviduct cilia / micro-vibration bed,5.3 Hz flutter,35.50,\
             \"E1 drone, said \"\"softly\"\"\"\n"
        );
        assert_eq!(score_csv(&[]), format!("{SCORE_HEADER}\n"));
    }

    #[test]
    fn rows_are_read_from_an_array_of_objects_only() {
        let row =
            r#"{"movement":"I","event":"e","real":"1 Hz","audio_s":1.0,"mapping":"m","claims":[]}"#;
        let rows = score_from_json(&format!("[{row}]")).unwrap();
        assert_eq!((rows.len(), rows[0].audio_s), (1, 1.0));
        assert_eq!(score_from_json("[]").unwrap(), []);
        let message = |json: &str| score_from_json(json).unwrap_err().to_string();
        assert_eq!(
            message(r#"[["I","e","1 Hz",1.0,"m",[]]]"#),
            "json must be a JSON object, got \"an array\""
        );
        assert_eq!(
            message(row),
            "json must be a JSON array of score rows, got \"an object\""
        );
        assert_eq!(message(r#"[{"movement":"I"}]"#), "missing field `event`");
        assert!(message("[").starts_with("invalid JSON: "));
    }
}
