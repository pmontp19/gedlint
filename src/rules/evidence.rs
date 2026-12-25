//! What a record says about its own dates: exact days nothing backs (W714)
//! and a day of death that looks like the day of the burial (W715).

use crate::diag::{Category, Diag, Severity};
use crate::parse::{fold_accents, Line};
use crate::rules::dates::date_ordinal;

/// Events whose exact day W714 expects something to back.
const DATED: &[&str] = &["BIRT", "CHR", "BAPM", "DEAT", "BURI", "MARR"];

/// Word beginnings that name a burial in English, Catalan, Spanish, French
/// and Latin, without accents. A cemetery is left out: it is a place that
/// notes mention for many reasons.
const BURIAL: &[&str] = &[
    "sepult",
    "enterr",
    "inhum",
    "soterr",
    "buried",
    "burial",
    "interred",
    "interment",
];

/// Word beginnings that name a death in the same languages. A text with one
/// of them speaks of both days, so W715 leaves it alone.
const DEATH: &[&str] = &[
    "mori", "mort", "muri", "muert", "mour", "obiit", "obit", "fallec", "deced", "deces", "died",
    "death", "dead", "difunt", "defunc",
];

/// The record being read.
#[derive(Default)]
struct Record {
    xref: String,
    /// (event tag, DATE value, DATE line) for each exact day.
    exact: Vec<(String, String, usize)>,
    /// Any SOUR, OBJE or NOTE, at any level.
    backed: bool,
    has_burial: bool,
    /// Free text, one entry per level-1 structure.
    texts: Vec<String>,
}

#[derive(Default)]
pub(crate) struct Evidence {
    cur: Option<Record>,
}

impl Evidence {
    /// Level 0: report the record that ends and start the next one.
    pub(crate) fn open_record(&mut self, diags: &mut Vec<Diag>, l: &Line) {
        self.finish(diags);
        if matches!(l.tag.as_str(), "INDI" | "FAM") {
            self.cur = Some(Record {
                xref: l.xref.clone(),
                ..Record::default()
            });
        }
    }

    /// Any line below level 0. `event` is the level-1 tag it belongs to.
    pub(crate) fn line(&mut self, l: &Line, event: &str, parent: &str) {
        let Some(rec) = self.cur.as_mut() else { return };
        if l.level == Some(1) {
            rec.texts.push(String::new());
            rec.has_burial |= matches!(l.tag.as_str(), "BURI" | "CREM");
        }
        rec.backed |= matches!(l.tag.as_str(), "SOUR" | "OBJE" | "NOTE" | "SNOTE");
        if l.tag == "DATE"
            && l.level == Some(2)
            && parent == event
            && DATED.contains(&event)
            && date_ordinal(&l.value).is_some()
        {
            rec.exact.push((event.to_string(), l.value.clone(), l.no));
        }
        if let Some(text) = rec.texts.last_mut() {
            match l.tag.as_str() {
                "NOTE" | "TEXT" | "TITL" | "CONT" => {
                    text.push(' ');
                    text.push_str(&l.value);
                }
                // CONC continues in the middle of a word.
                "CONC" => text.push_str(&l.value),
                _ => {}
            }
        }
    }

    pub(crate) fn finish(&mut self, diags: &mut Vec<Diag>) {
        let Some(rec) = self.cur.take() else { return };
        if !rec.backed {
            if let Some((_, _, line)) = rec.exact.first() {
                let events: Vec<&str> = rec.exact.iter().map(|e| e.0.as_str()).collect();
                diags.push(
                    Diag::new(
                        "W714",
                        Category::Suspicious,
                        Severity::Info,
                        *line,
                        format!(
                            "{}: exact date for {} but no source, image or note in the record",
                            rec.xref,
                            events.join(", ")
                        ),
                    )
                    .in_ruleset("hygiene"),
                );
            }
        }
        if rec.has_burial {
            return;
        }
        let Some((_, date, line)) = rec.exact.iter().find(|e| e.0 == "DEAT") else {
            return;
        };
        if rec.texts.iter().any(|t| speaks_only_of_burial(t)) {
            diags.push(
                Diag::new(
                    "W715",
                    Category::Suspicious,
                    Severity::Info,
                    *line,
                    format!(
                        "{}: death on {} but the text speaks only of a burial",
                        rec.xref, date
                    ),
                )
                .in_ruleset("hygiene"),
            );
        }
    }
}

fn speaks_only_of_burial(text: &str) -> bool {
    let text = fold_accents(&text.to_lowercase());
    let names = |stems: &[&str]| {
        text.split(|c: char| !c.is_alphanumeric())
            .any(|w| stems.iter().any(|s| w.starts_with(s)))
    };
    names(BURIAL) && !names(DEATH)
}
