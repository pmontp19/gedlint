//! Ages written in the record against the ages its dates give (W315).

use crate::config::Thresholds;
use crate::diag::{Category, Diag, Severity};
use crate::parse::{is_inexact, year_of, Line};
use crate::rules::dates::date_ordinal;
use crate::rules::graph::Graph;
use crate::rules::individuals::{birth_text, People};
use crate::rules::payloads::age_duration_ok;

const YEAR: f64 = 365.25;

/// From this stated age on, `age-tolerance` applies in full. Registers round
/// the ages of adults, while a child's age is seldom off by more than a year.
const ADULT: f64 = 15.0;

/// One AGE line: whose it is, and the DATE of the event it belongs to.
struct Stated {
    record: String,
    /// `HUSB` or `WIFE` for an age under a family event, else empty.
    role: String,
    event: String,
    date: Option<String>,
    age: String,
    line: usize,
}

#[derive(Default)]
pub(crate) struct Ages {
    stated: Vec<Stated>,
    /// First entry of `stated` that belongs to the open level-1 event.
    open: usize,
    date: Option<String>,
}

impl Ages {
    /// A level 0 or 1 line closes the event. AGE may come before DATE, so the
    /// date is only handed out here.
    pub(crate) fn close_event(&mut self) {
        let date = self.date.take();
        for s in &mut self.stated[self.open..] {
            s.date = date.clone();
        }
        self.open = self.stated.len();
    }

    /// A line at level 2 or deeper of record `xref`, inside event `event`.
    pub(crate) fn sub_line(&mut self, l: &Line, xref: &str, event: &str, parent: &str) {
        let direct = l.level == Some(2);
        if l.tag == "DATE" && direct {
            self.date.get_or_insert_with(|| l.value.clone());
        }
        let spouse = l.level == Some(3) && matches!(parent, "HUSB" | "WIFE");
        if l.tag == "AGE" && (direct || spouse) {
            self.stated.push(Stated {
                record: xref.to_string(),
                role: if spouse {
                    parent.to_string()
                } else {
                    String::new()
                },
                event: event.to_string(),
                date: None,
                age: l.value.trim().to_string(),
                line: l.no,
            });
        }
    }
}

/// The span of days an AGE value allows: "20y" is anything from the 20th
/// birthday to the day before the 21st. A malformed value is W404's.
fn stated_span(age: &str) -> Option<(f64, f64)> {
    match age.to_ascii_uppercase().as_str() {
        "STILLBORN" => return Some((0.0, 0.0)),
        "INFANT" => return Some((0.0, YEAR)),
        "CHILD" => return Some((0.0, 8.0 * YEAR)),
        _ => {}
    }
    if !age_duration_ok(age, crate::parse::Version::Unknown) {
        return None;
    }
    let (mut days, mut unit) = (0.0, 0.0);
    for tok in age.trim_start_matches(['<', '>']).split_whitespace() {
        let (n, letter) = tok.split_at(tok.len() - 1);
        unit = match letter {
            "y" | "Y" => YEAR,
            "m" | "M" => YEAR / 12.0,
            "w" | "W" => 7.0,
            _ => 1.0,
        };
        days += n.parse::<f64>().ok()? * unit;
    }
    Some(match age.as_bytes()[0] {
        b'<' => (0.0, days),
        b'>' => (days, f64::INFINITY),
        _ => (days, days + unit),
    })
}

/// The span of days between two dates: exact when both name a day, else
/// everything the two years allow.
fn elapsed_span(birth: &str, event: &str) -> Option<(f64, f64)> {
    if is_inexact(birth) || is_inexact(event) {
        return None;
    }
    if let (Some(b), Some(e)) = (date_ordinal(birth), date_ordinal(event)) {
        return Some(((e - b) as f64, (e - b) as f64));
    }
    let years = (year_of(event)? - year_of(birth)?) as f64;
    Some(((years - 1.0) * YEAR, (years + 1.0) * YEAR))
}

/// End of run: W315 a stated age that the person's birth and the event's date
/// cannot give, beyond the tolerance. Approximate dates are skipped: "ABT" is
/// very often computed from the age itself.
pub(crate) fn finish(
    diags: &mut Vec<Diag>,
    st: &Ages,
    people: &People,
    graph: &Graph,
    thr: &Thresholds,
) {
    for s in &st.stated {
        let person = match s.role.as_str() {
            "HUSB" => graph.fam_husb.get(&s.record).map(|(x, _)| x),
            "WIFE" => graph.fam_wife.get(&s.record).map(|(x, _)| x),
            _ => Some(&s.record),
        };
        let Some(person) = person else { continue };
        let (Some(birth), Some(event)) = (birth_text(people, person), s.date.as_deref()) else {
            continue;
        };
        let (Some(stated), Some(elapsed)) = (stated_span(&s.age), elapsed_span(birth, event))
        else {
            continue;
        };
        // An event before the birth is W301's or W310's to report.
        if elapsed.1 < 0.0 {
            continue;
        }
        let tolerance = if stated.0.max(elapsed.0) >= ADULT * YEAR {
            thr.age_tolerance
        } else {
            thr.age_tolerance.min(1)
        };
        let gap = (elapsed.0 - stated.1).max(stated.0 - elapsed.1);
        if gap <= tolerance as f64 * YEAR {
            continue;
        }
        let middle = (elapsed.0 + elapsed.1) / 2.0;
        diags.push(Diag::new(
            "W315",
            Category::Suspicious,
            Severity::Warning,
            s.line,
            format!(
                "{}: age {} at {} ({}) does not fit the birth ({}), which gives about {}y",
                person,
                s.age,
                s.event,
                event,
                birth,
                (middle / YEAR).floor()
            ),
        ));
    }
}
