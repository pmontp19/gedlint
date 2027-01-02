//! Person and family semantics: SEX (E008/W305), lifespans (W301), parent
//! ages and children born before the marriage (W303/W304) and the duplicate
//! heuristic (W302).

use std::collections::HashMap;
use std::collections::HashSet;

use crate::config::Thresholds;
use crate::diag::{Category, Diag, Severity};
use crate::parse::{fold_accents, is_aft, is_bef, norm_name, year_of, Line, Version};
use crate::rules::consistency::norm_given;
use crate::rules::dates::{date_ordinal, is_strictly_before};
use crate::rules::graph::Graph;

/// Per-individual and per-family facts collected during the pass.
#[derive(Default)]
pub(crate) struct People {
    pub(crate) indi_birth: HashMap<String, Option<i64>>,
    pub(crate) indi_death: HashMap<String, Option<i64>>,
    pub(crate) indi_name: HashMap<String, String>,
    pub(crate) indi_sex: HashMap<String, (String, usize)>,
    pub(crate) fam_marr: HashMap<String, Option<i64>>,
    /// Raw DATE text per individual birth (for the W704 day ordinal).
    pub(crate) indi_birth_raw: HashMap<String, String>,
    /// Raw DATE text per individual death (day precision for W313/W314).
    pub(crate) indi_death_raw: HashMap<String, String>,
    /// Raw DATE text of the first dated BAPM/CHR. Parish registers often give
    /// only the baptism, so W313/W314 read it when the birth has no date.
    pub(crate) indi_bapt_raw: HashMap<String, String>,
    /// `1 MARR` line per family (for W304 and as fallback for W311).
    pub(crate) fam_marr_line: HashMap<String, usize>,
    /// Every MARR instance per family: (year, `1 MARR` line, raw DATE text).
    /// W311 checks each union; `fam_marr` keeps the last for W304.
    pub(crate) fam_marrs: HashMap<String, Vec<(i64, usize, String)>>,
    /// Birth DATE was `BEF`-qualified: the real birth can be earlier.
    pub(crate) birth_is_bef: HashMap<String, bool>,
    /// Birth DATE was `AFT`-qualified: the real birth can be later.
    pub(crate) birth_is_aft: HashMap<String, bool>,
    /// Death DATE was `AFT`-qualified: the real death can be later.
    pub(crate) death_is_aft: HashMap<String, bool>,
    /// Individuals with a `1 DEAT` event, whatever its DATE says. `DEAT Y`
    /// (dead, date unknown) records no year, but the person is still known
    /// dead, which is what `W705` needs to tell apart from the living.
    pub(crate) indi_died: HashSet<String>,
}

/// INDI.SEX: E008 on the {0:1} slot; the value itself is checked at the end.
pub(crate) fn record_sex(diags: &mut Vec<Diag>, st: &mut People, l: &Line, xref: &str) {
    // E008: INDI.SEX is {0:1}.
    if let Some((_, first)) = st.indi_sex.get(xref) {
        diags.push(Diag::new(
            "E008",
            Category::Correctness,
            Severity::Error,
            l.no,
            format!("duplicate SEX in {} (first at line {})", xref, first),
        ));
    } else {
        st.indi_sex
            .insert(xref.to_string(), (l.value.clone(), l.no));
    }
}

/// FAM.MARR / INDI.BIRT / INDI.DEAT at level 1: the year carried on the event
/// line itself, plus "DEAT Y" (dead, date unknown).
pub(crate) fn record_event_year(st: &mut People, l: &Line, xref: &str, kind: &str) {
    if kind == "INDI" && l.tag == "DEAT" {
        st.indi_died.insert(xref.to_string());
    }
    if let Some(y) = year_of(&l.value) {
        match l.tag.as_str() {
            "BIRT" => {
                st.indi_birth.insert(xref.to_string(), Some(y));
                st.indi_birth_raw.insert(xref.to_string(), l.value.clone());
                st.birth_is_bef.insert(xref.to_string(), is_bef(&l.value));
                st.birth_is_aft.insert(xref.to_string(), is_aft(&l.value));
            }
            "DEAT" => {
                st.indi_death.insert(xref.to_string(), Some(y));
                st.indi_death_raw.insert(xref.to_string(), l.value.clone());
                st.death_is_aft.insert(xref.to_string(), is_aft(&l.value));
            }
            _ => {
                if kind == "FAM" {
                    st.fam_marr.insert(xref.to_string(), Some(y));
                    st.fam_marr_line.insert(xref.to_string(), l.no);
                    st.fam_marrs.entry(xref.to_string()).or_default().push((
                        y,
                        l.no,
                        l.value.clone(),
                    ));
                }
            }
        }
    } else if l.tag == "MARR" && kind == "FAM" {
        // A MARR line with no parsable year still anchors W311 reporting
        // when a subordinate DATE later supplies the year. Each MARR block
        // re-anchors: remarriage files hold several unions per family.
        st.fam_marr_line.insert(xref.to_string(), l.no);
    }
    // "DEAT Y" (dead, date unknown) records no year here, which is what
    // keeps it out of the W301 checks in `finish_lifespans`: they need a
    // birth year and a death year. A DEAT Y with a subordinate DATE still
    // records the year via `record_sub_date`, and is checked like any other.
}

/// BIRT/DEAT/MARR DATE directly below the event: the authoritative year for
/// W301-W304. A DATE nested deeper (e.g. BIRT -> SOUR -> DATA -> DATE) is
/// citation metadata, not the event date.
pub(crate) fn record_sub_date(
    st: &mut People,
    l: &Line,
    parent_tag: &str,
    cur: &Option<(String, String)>,
) {
    if parent_tag == "BIRT" && l.tag == "DATE" {
        if let Some((xref, kind)) = cur.clone() {
            if kind == "INDI" {
                if let Some(y) = year_of(&l.value) {
                    st.indi_birth.insert(xref.clone(), Some(y));
                    st.indi_birth_raw.insert(xref.clone(), l.value.clone());
                    st.birth_is_bef.insert(xref.clone(), is_bef(&l.value));
                    st.birth_is_aft.insert(xref, is_aft(&l.value));
                }
            }
        }
    }
    if parent_tag == "DEAT" && l.tag == "DATE" {
        if let Some((xref, kind)) = cur.clone() {
            if kind == "INDI" {
                if let Some(y) = year_of(&l.value) {
                    st.indi_death.insert(xref.clone(), Some(y));
                    st.indi_death_raw.insert(xref.clone(), l.value.clone());
                    st.death_is_aft.insert(xref, is_aft(&l.value));
                }
            }
        }
    }
    if matches!(parent_tag, "BAPM" | "CHR") && l.tag == "DATE" && year_of(&l.value).is_some() {
        if let Some((xref, kind)) = cur {
            if kind == "INDI" {
                st.indi_bapt_raw
                    .entry(xref.clone())
                    .or_insert_with(|| l.value.clone());
            }
        }
    }
    if parent_tag == "MARR" && l.tag == "DATE" {
        if let Some((xref, kind)) = cur.clone() {
            if kind == "FAM" {
                if let Some(y) = year_of(&l.value) {
                    st.fam_marr.insert(xref.clone(), Some(y));
                    // The level-1 MARR precedes its DATE, so its line is
                    // already anchored; fall back to the DATE line itself.
                    let line = st.fam_marr_line.get(&xref).copied().unwrap_or(l.no);
                    let v = st.fam_marrs.entry(xref).or_default();
                    // A year on the MARR line itself plus a subordinate DATE
                    // is one union, not two: the DATE refines the event line.
                    if v.last().map(|e| e.1) == Some(line) {
                        v.pop();
                    }
                    v.push((y, line, l.value.clone()));
                } else {
                    st.fam_marr.insert(xref, None);
                }
            }
        }
    }
}

/// W301 for one individual: died before birth, or an implausible lifespan.
fn flush_person(
    diags: &mut Vec<Diag>,
    xref: &str,
    birth: (i64, Option<&str>),
    death: (i64, Option<&str>),
    line: usize,
    max_lifespan: i64,
) {
    let (bb, b_raw) = birth;
    let (dd, d_raw) = death;
    if dd < 10000 && bb < 10000 && dd < bb {
        diags.push(Diag::new(
            "W301",
            Category::Suspicious,
            Severity::Warning,
            line,
            format!("{}: died ({}) before being born ({})", xref, dd, bb),
        ));
    } else if dd < 10000 && dd == bb {
        if let (Some(br), Some(dr)) = (b_raw, d_raw) {
            if is_strictly_before(dr, br) {
                diags.push(Diag::new(
                    "W301",
                    Category::Suspicious,
                    Severity::Warning,
                    line,
                    format!(
                        "{}: died ({}) before being born ({})",
                        xref,
                        dr.trim(),
                        br.trim()
                    ),
                ));
            }
        }
    }
    if dd < 10000 && dd - bb > max_lifespan {
        diags.push(Diag::new(
            "W301",
            Category::Suspicious,
            Severity::Warning,
            line,
            format!(
                "{}: {} - {} = {} years, please verify",
                xref,
                bb,
                dd,
                dd - bb
            ),
        ));
    }
}

/// End of run: W301 death before birth + longevity, per individual.
pub(crate) fn finish_lifespans(
    diags: &mut Vec<Diag>,
    st: &People,
    graph: &Graph,
    thr: &Thresholds,
) {
    // W301: death before birth + longevity, per individual.
    for (xref, b) in &st.indi_birth {
        let d = st.indi_death.get(xref).copied().flatten();
        if let (Some(bb), Some(dd)) = (*b, d) {
            if dd < 10000 {
                flush_person(
                    diags,
                    xref,
                    (bb, st.indi_birth_raw.get(xref).map(String::as_str)),
                    (dd, st.indi_death_raw.get(xref).map(String::as_str)),
                    graph.records.get(xref).map(|r| r.1).unwrap_or(0),
                    thr.max_lifespan,
                );
            }
        }
    }
}

/// End of run: W303 parent age at the child's birth and W304 child born
/// before the marriage. Both report at the child's record line (issue 30):
/// the child's birth is what triggers them, and a real line makes the
/// whole-file graph findings deterministic.
pub(crate) fn finish_parent_ages(
    diags: &mut Vec<Diag>,
    st: &People,
    graph: &Graph,
    thr: &Thresholds,
) {
    // W303: parent age at the child's birth.
    for (fam, chils) in &graph.fam_chil {
        for (c, _) in chils {
            let cb = st.indi_birth.get(c).copied().flatten();
            let Some(cb) = cb else { continue };
            if cb >= 10000 {
                continue;
            }
            // The child's record line: where the reader lands to fix the link.
            let child_line = graph.records.get(c).map(|r| r.1).unwrap_or(0);
            for (parent, rol) in [
                (&graph.fam_husb.get(fam), "father"),
                (&graph.fam_wife.get(fam), "mother"),
            ] {
                if let Some((px, _)) = parent {
                    if let Some(Some(pb)) = st.indi_birth.get(px) {
                        let age = cb - pb;
                        let max = if rol == "mother" {
                            thr.max_mother_age
                        } else {
                            thr.max_father_age
                        };
                        if age < thr.min_parent_age || age > max {
                            diags.push(Diag::new(
                                "W303",
                                Category::Suspicious,
                                Severity::Warning,
                                child_line,
                                format!(
                                    "{}: {} {} (b. {}) was {} at {}'s birth (b. {})",
                                    fam, rol, px, pb, age, c, cb
                                ),
                            ));
                        }
                    }
                }
            }
            // Child born before the marriage (when a MARR date exists).
            if let Some(Some(m)) = st.fam_marr.get(fam) {
                if cb < *m {
                    diags.push(Diag::new(
                        "W304",
                        Category::Suspicious,
                        Severity::Warning,
                        child_line,
                        format!("{}: {} born ({}) before marriage ({})", fam, c, cb, m),
                    ));
                }
            }
        }
    }
}

/// End of run: W308 child born after a parent's death, W309 child born
/// before a parent's birth. Both report at the child's record line.
pub(crate) fn finish_parent_death_birth(diags: &mut Vec<Diag>, st: &People, graph: &Graph) {
    for (fam, chils) in &graph.fam_chil {
        for (c, _) in chils {
            let cb = st.indi_birth.get(c).copied().flatten();
            let Some(cb) = cb else { continue };
            if cb >= 10000 {
                continue;
            }
            let child_line = graph.records.get(c).map(|r| r.1).unwrap_or(0);
            // W308 is suppressed when the uncertainty runs the other way:
            // a BEF birth can be earlier, an AFT death can be later.
            let birth_bef = st.birth_is_bef.get(c).copied().unwrap_or(false);
            if !birth_bef {
                for (parent, rol, is_mother) in [
                    (&graph.fam_husb.get(fam), "father", false),
                    (&graph.fam_wife.get(fam), "mother", true),
                ] {
                    if let Some((px, _)) = parent {
                        if let Some(Some(pd)) = st.indi_death.get(px) {
                            if *pd >= 10000 {
                                continue;
                            }
                            if st.death_is_aft.get(px).copied().unwrap_or(false) {
                                continue;
                            }
                            // Fathers get one gestation year of slack for a
                            // posthumous birth; mothers do not.
                            let late = if is_mother { cb > *pd } else { cb > *pd + 1 };
                            if late {
                                diags.push(Diag::new(
                                    "W308",
                                    Category::Suspicious,
                                    Severity::Warning,
                                    child_line,
                                    format!(
                                        "{}: {} born ({}) after {} {} death ({})",
                                        fam, c, cb, rol, px, pd
                                    ),
                                ));
                            }
                        }
                    }
                }
            }
            // W309: a child older than their own parent. W303 already warns
            // on implausible gaps; a non-positive gap is impossible, an error.
            // Suppressed when the uncertainty runs the other way: an AFT
            // child birth can be later, a BEF parent birth can be earlier.
            let child_aft = st.birth_is_aft.get(c).copied().unwrap_or(false);
            if !child_aft {
                for (parent, rol) in [
                    (&graph.fam_husb.get(fam), "father"),
                    (&graph.fam_wife.get(fam), "mother"),
                ] {
                    if let Some((px, _)) = parent {
                        if st.birth_is_bef.get(px).copied().unwrap_or(false) {
                            continue;
                        }
                        if let Some(Some(pb)) = st.indi_birth.get(px) {
                            if *pb >= 10000 {
                                continue;
                            }
                            if cb <= *pb {
                                diags.push(Diag::new(
                                    "W309",
                                    Category::Suspicious,
                                    Severity::Error,
                                    child_line,
                                    format!(
                                        "{}: {} born ({}) before {} {} birth ({})",
                                        fam, c, cb, rol, px, pb
                                    ),
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
}

/// End of run: W311 marriage after a spouse's death or before a spouse's
/// birth. Checks every MARR instance in the family (a remarriage file holds
/// several) and reports at that union's `1 MARR` line. A BEF-qualified
/// marriage can predate the written year, an AFT one can follow it, so each
/// arm suppresses on the qualifier that runs its way.
pub(crate) fn finish_marriage_sequence(diags: &mut Vec<Diag>, st: &People, graph: &Graph) {
    use crate::parse::{is_aft, is_bef};
    // Deterministic iteration: families sorted, instances in pass order.
    let mut fams: Vec<&String> = st.fam_marrs.keys().collect();
    fams.sort();
    for fam in fams {
        let Some(instances) = st.fam_marrs.get(fam) else {
            continue;
        };
        for (mm, marr_line, raw) in instances {
            if *mm >= 10000 {
                continue;
            }
            let marr_bef = is_bef(raw);
            let marr_aft = is_aft(raw);
            for (parent, rol) in [
                (&graph.fam_husb.get(fam), "husband"),
                (&graph.fam_wife.get(fam), "wife"),
            ] {
                if let Some((px, _)) = parent {
                    if let Some(Some(pb)) = st.indi_birth.get(px) {
                        let birth_bef = st.birth_is_bef.get(px).copied().unwrap_or(false);
                        if *pb < 10000 && *mm < *pb && !marr_aft && !birth_bef {
                            diags.push(Diag::new(
                                "W311",
                                Category::Suspicious,
                                Severity::Error,
                                *marr_line,
                                format!(
                                    "{}: marriage ({}) before {} {} birth ({})",
                                    fam, mm, rol, px, pb
                                ),
                            ));
                        }
                    }
                    if let Some(Some(pd)) = st.indi_death.get(px) {
                        let death_aft = st.death_is_aft.get(px).copied().unwrap_or(false);
                        if *pd < 10000 && *mm > *pd && !marr_bef && !death_aft {
                            diags.push(Diag::new(
                                "W311",
                                Category::Suspicious,
                                Severity::Error,
                                *marr_line,
                                format!(
                                    "{}: marriage ({}) after {} {} death ({})",
                                    fam, mm, rol, px, pd
                                ),
                            ));
                        }
                    }
                }
            }
        }
    }
}

/// End of run: W312 HUSB/WIFE pointing at an individual recorded with the
/// other sex. Only fires on a jointly inverted pair (HUSB is F *and* WIFE
/// is M): a single mismatched side is indistinguishable from a same-sex
/// marriage, which the official 7.0 `same-sex-marriage.ged` records with
/// HUSB+WIFE. Reports at both link lines.
pub(crate) fn finish_spouse_sex(diags: &mut Vec<Diag>, st: &People, graph: &Graph) {
    for (fam, (husb, husb_line)) in &graph.fam_husb {
        let Some((wife, wife_line)) = graph.fam_wife.get(fam) else {
            continue;
        };
        let husb_f = st
            .indi_sex
            .get(husb)
            .map(|(s, _)| s.trim().eq_ignore_ascii_case("F"))
            .unwrap_or(false);
        let wife_m = st
            .indi_sex
            .get(wife)
            .map(|(s, _)| s.trim().eq_ignore_ascii_case("M"))
            .unwrap_or(false);
        if husb_f && wife_m {
            diags.push(Diag::new(
                "W312",
                Category::Suspicious,
                Severity::Warning,
                *husb_line,
                format!("{}: HUSB {} is recorded as female (SEX F)", fam, husb),
            ));
            diags.push(Diag::new(
                "W312",
                Category::Suspicious,
                Severity::Warning,
                *wife_line,
                format!("{}: WIFE {} is recorded as male (SEX M)", fam, wife),
            ));
        }
    }
}

/// End of run: W305 SEX payload.
pub(crate) fn finish_sex(diags: &mut Vec<Diag>, st: &People, version: Version) {
    // SEX.
    for (xref, (v, line)) in &st.indi_sex {
        let ok = match version {
            Version::V70 => matches!(v.trim(), "M" | "F" | "X" | "U"),
            _ => matches!(v.trim(), "M" | "F" | "U"),
        };
        if !ok {
            diags.push(Diag::new(
                "W305",
                Category::Suspicious,
                Severity::Warning,
                *line,
                format!(
                    "{}: invalid SEX ({}), expected M/F/U{}",
                    xref,
                    v,
                    if version == Version::V70 { "/X" } else { "" }
                ),
            ));
        }
    }
}

/// End of run: W302 duplicates (same normalized name + birth within the
/// configured window).
pub(crate) fn finish_duplicates(
    diags: &mut Vec<Diag>,
    st: &People,
    graph: &Graph,
    thr: &Thresholds,
) {
    // W302: duplicates (same normalized name + birth within ±2 years).
    let mut by_name: HashMap<String, Vec<(String, i64)>> = HashMap::new();
    for (xref, b) in &st.indi_birth {
        if let (Some(nm), Some(bb)) = (st.indi_name.get(xref), *b) {
            if bb < 10000 {
                by_name
                    .entry(norm_name(nm))
                    .or_default()
                    .push((xref.clone(), bb));
            }
        }
    }
    for v in by_name.values() {
        // The group arrives in HashMap iteration order, so the pairs (and the
        // "A vs B" wording) would differ between runs: sort by xref first, and
        // report at the second record's line (issue 30), which lands the
        // reader on the suspect duplicate.
        let mut v = v.clone();
        v.sort();
        for a in 0..v.len() {
            for b in a + 1..v.len() {
                if (v[a].1 - v[b].1).abs() <= thr.duplicate_window {
                    diags.push(Diag::new(
                        "W302",
                        Category::Suspicious,
                        Severity::Warning,
                        graph.records.get(&v[b].0).map(|r| r.1).unwrap_or(0),
                        format!(
                            "possible duplicate: {} (b. {}) vs {} (b. {})",
                            v[a].0, v[a].1, v[b].0, v[b].1
                        ),
                    ));
                }
            }
        }
    }
}

/// Line of an individual's or family's record (0 when unknown).
fn record_line(graph: &Graph, xref: &str) -> usize {
    graph.records.get(xref).map(|r| r.1).unwrap_or(0)
}

/// SEX is known when it says M or F; U, X, absent or garbage know nothing.
fn known_sex(st: &People, xref: &str) -> Option<char> {
    let v = st.indi_sex.get(xref)?.0.trim().to_ascii_uppercase();
    matches!(v.as_str(), "M" | "F").then(|| v.chars().next().unwrap())
}

/// The birth DATE text, or the baptism's when the birth has none.
pub(crate) fn birth_text<'a>(st: &'a People, xref: &str) -> Option<&'a str> {
    st.indi_birth_raw
        .get(xref)
        .or_else(|| st.indi_bapt_raw.get(xref))
        .map(String::as_str)
}

fn birth_year(st: &People, xref: &str) -> Option<i64> {
    birth_text(st, xref)
        .and_then(year_of)
        .filter(|y| *y < 10000)
}

/// Did `x` die before `other` was born? Day precision when both dates have
/// it, otherwise only a strictly earlier year counts.
fn died_before_birth_of(st: &People, x: &str, other: &str) -> bool {
    let (Some(d), Some(b)) = (st.indi_death_raw.get(x), birth_text(st, other)) else {
        return false;
    };
    if is_aft(d) || is_bef(b) {
        return false;
    }
    match (date_ordinal(d), date_ordinal(b)) {
        (Some(d), Some(b)) => d < b,
        _ => matches!((year_of(d), year_of(b)), (Some(d), Some(b)) if d < b),
    }
}

/// Lowercase given-name words without Latin diacritics, so that "Ramón" and
/// "Ramon" compare equal.
fn given_words(name: &str) -> Vec<String> {
    fold_accents(&norm_given(name))
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

/// Two spellings or genders of one name: a stem of at least four letters and
/// at most two letters of ending on either side (Vicent, Vicente,
/// Vicenta). Loose on purpose, so only used for births on the same day.
fn same_stem(a: &str, b: &str) -> bool {
    let stem = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
    a == b || (stem >= 4 && a.chars().count() <= stem + 2 && b.chars().count() <= stem + 2)
}

/// Children of one family with a usable given name, sorted by xref.
fn named_children<'a>(st: &People, graph: &'a Graph, fam: &str) -> Vec<(&'a String, Vec<String>)> {
    let mut kids: Vec<(&String, Vec<String>)> = graph.fam_chil[fam]
        .iter()
        .filter_map(|(c, _)| Some((c, given_words(st.indi_name.get(c)?))))
        .filter(|(_, g)| !g.is_empty())
        .collect();
    kids.sort();
    kids
}

fn different_known_sex(st: &People, a: &str, b: &str) -> bool {
    matches!((known_sex(st, a), known_sex(st, b)), (Some(x), Some(y)) if x != y)
}

/// Can two siblings whose given names are not equal still be one person?
///
/// - Born (or baptized) on the same exact day, first names of one stem. Sex
///   is ignored: a misread "Vicenta" for "Vicente" gets the wrong SEX too.
/// - One given name contains the other ("Blai", "Blai Marc") and the dates
///   cannot tell them apart.
/// - Same first name, different second names, and only one of them dated.
///   With neither dated, "Maria Rosa" and "Maria Teresa" are just sisters.
fn similar_names_may_match(st: &People, a: &str, ga: &[String], b: &str, gb: &[String]) -> bool {
    let day = |x: &str| birth_text(st, x).and_then(date_ordinal);
    let days = (day(a), day(b));
    if let (Some(x), Some(y)) = days {
        return x == y && same_stem(&ga[0], &gb[0]);
    }
    if ga[0] != gb[0]
        || different_known_sex(st, a, b)
        || died_before_birth_of(st, a, b)
        || died_before_birth_of(st, b, a)
    {
        return false;
    }
    let nested = ga.iter().all(|w| gb.contains(w)) || gb.iter().all(|w| ga.contains(w));
    nested || birth_year(st, a).is_some() != birth_year(st, b).is_some()
}

/// End of run: W313 siblings of one family who may be one person entered
/// twice. W302 misses them when the names are written differently or one
/// record has no birth, because it groups by full name. Skips pairs born
/// further apart than the duplicate window, and pairs W302 already reports
/// (same full name, both births in the window).
pub(crate) fn finish_sibling_duplicates(
    diags: &mut Vec<Diag>,
    st: &People,
    graph: &Graph,
    thr: &Thresholds,
) {
    let mut fams: Vec<&String> = graph.fam_chil.keys().collect();
    fams.sort();
    for fam in fams {
        let kids = named_children(st, graph, fam);
        for (i, (a, ga)) in kids.iter().enumerate() {
            for (b, gb) in &kids[i + 1..] {
                if a == b {
                    continue;
                }
                if let (Some(x), Some(y)) = (birth_year(st, a), birth_year(st, b)) {
                    if (x - y).abs() > thr.duplicate_window {
                        continue;
                    }
                }
                let msg = if ga == gb {
                    let w302 = st.indi_birth.get(*a).copied().flatten().is_some()
                        && st.indi_birth.get(*b).copied().flatten().is_some()
                        && norm_name(&st.indi_name[*a]) == norm_name(&st.indi_name[*b]);
                    if w302 || different_known_sex(st, a, b) {
                        continue;
                    }
                    format!(
                        "{}: {} and {} share first name '{}' and may be one person",
                        fam,
                        a,
                        b,
                        norm_given(&st.indi_name[*a])
                    )
                } else if similar_names_may_match(st, a, ga, b, gb) {
                    format!(
                        "{}: {} '{}' and {} '{}' may be one person",
                        fam,
                        a,
                        norm_given(&st.indi_name[*a]),
                        b,
                        norm_given(&st.indi_name[*b])
                    )
                } else {
                    continue;
                };
                diags.push(Diag::new(
                    "W313",
                    Category::Suspicious,
                    Severity::Warning,
                    record_line(graph, b),
                    msg,
                ));
            }
        }
    }
}

/// What shows that `elder` was still alive when `younger` was born, if
/// anything does: a later death, marriage or child, or an undated union of
/// someone who was still too young to marry at that point.
fn outlived_birth_of(
    st: &People,
    graph: &Graph,
    thr: &Thresholds,
    elder: &str,
    younger: &str,
) -> Option<String> {
    let born = birth_year(st, younger)?;
    let elder_born = birth_year(st, elder)?;
    if let Some(raw) = st.indi_death_raw.get(elder).filter(|raw| !is_bef(raw)) {
        if let Some(y) = year_of(raw).filter(|y| *y > born && *y < 10000) {
            return Some(format!("died {}", y));
        }
    }
    for (fam, _) in graph.indi_fams.get(elder).into_iter().flatten() {
        let marriages = st.fam_marrs.get(fam).map(Vec::as_slice).unwrap_or(&[]);
        for (y, _, raw) in marriages {
            if *y > born && *y < 10000 && !is_bef(raw) {
                return Some(format!("married {}", y));
            }
        }
        for (child, _) in graph.fam_chil.get(fam).into_iter().flatten() {
            // One year of slack: a father can die before the birth.
            let raw = birth_text(st, child).filter(|raw| !is_bef(raw));
            if let Some(y) = raw
                .and_then(year_of)
                .filter(|y| *y > born + 1 && *y < 10000)
            {
                return Some(format!("had a child in {}", y));
            }
        }
        if marriages.is_empty() && elder_born + thr.min_marriage_age > born {
            return Some("has a spouse or children".to_string());
        }
    }
    None
}

/// End of run: W314 a child given the name of an elder sibling who was still
/// alive. A name was normally reused only after the first holder died, so
/// either the elder record mixes two siblings (the one who died and the one
/// who grew up) or a date is wrong. Pairs inside the duplicate window belong
/// to W302/W313.
pub(crate) fn finish_living_namesakes(
    diags: &mut Vec<Diag>,
    st: &People,
    graph: &Graph,
    thr: &Thresholds,
) {
    let mut fams: Vec<&String> = graph.fam_chil.keys().collect();
    fams.sort();
    for fam in fams {
        let kids = named_children(st, graph, fam);
        for (i, (a, ga)) in kids.iter().enumerate() {
            for (b, gb) in &kids[i + 1..] {
                if ga != gb || a == b || different_known_sex(st, a, b) {
                    continue;
                }
                let (Some(x), Some(y)) = (birth_year(st, a), birth_year(st, b)) else {
                    continue;
                };
                if (x - y).abs() <= thr.duplicate_window {
                    continue;
                }
                let (elder, younger) = if x < y { (*a, *b) } else { (*b, *a) };
                // An open-ended birth can put the pair in the other order.
                if birth_text(st, elder).is_some_and(is_aft)
                    || birth_text(st, younger).is_some_and(is_bef)
                {
                    continue;
                }
                if let Some(proof) = outlived_birth_of(st, graph, thr, elder, younger) {
                    diags.push(Diag::new(
                        "W314",
                        Category::Suspicious,
                        Severity::Warning,
                        record_line(graph, elder),
                        format!(
                            "{}: {} (b. {}, {}) was alive when namesake {} was born ({})",
                            fam,
                            elder,
                            x.min(y),
                            proof,
                            younger,
                            x.max(y)
                        ),
                    ));
                }
            }
        }
    }
}
