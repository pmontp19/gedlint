//! One rule per test with minimal fixtures (acceptance criterion 5).
//! Each test builds the smallest GEDCOM that triggers a single rule.

use gedlint::{
    compute_edits, compute_edits_with, fix_bytes, fix_bytes_with, lint_bytes, lint_str,
    parse_config, Config, Diag, FixSelection, Severity, Version,
};

fn codes_with(input: &str, preset: &str) -> Vec<String> {
    let cfg = gedlint::parse_config(&format!("[lints]\npresets = [\"{}\"]\n", preset)).unwrap();
    gedlint::lint_str_with(input, &cfg)
        .diags
        .iter()
        .map(|d| d.code.to_string())
        .collect()
}

/// Recommended plus the named opt-in rulesets: the config a test needs to
/// drive a repair that belongs to one of them. `--fix` repairs are gated by
/// the configuration (#44), so a test about a W6xx/W7xx repair must enable
/// its ruleset or the gate (correctly) refuses the edit.
fn fix_cfg(presets: &[&str]) -> Config {
    let mut all = vec!["recommended"];
    all.extend_from_slice(presets);
    let list = all
        .iter()
        .map(|p| format!("\"{p}\""))
        .collect::<Vec<_>>()
        .join(", ");
    parse_config(&format!("[lints]\npresets = [{list}]\n")).unwrap()
}

fn has_with(input: &str, code: &str, preset: &str) -> bool {
    codes_with(input, preset).iter().any(|c| c == code)
}

fn codes(input: &str) -> Vec<String> {
    lint_str(input)
        .diags
        .iter()
        .map(|d| d.code.to_string())
        .collect()
}

fn has(input: &str, code: &str) -> bool {
    codes(input).iter().any(|c| c == code)
}

const HEAD551: &str = "0 HEAD\n1 GEDC\n2 VERS 5.5.1\n1 CHAR UTF-8\n";
const HEAD70: &str = "0 HEAD\n1 GEDC\n2 VERS 7.0\n";

fn wrap551(body: &str) -> String {
    format!("{}0 TRLR\n", format_args!("{HEAD551}{body}"))
}

#[test]
fn e002_missing_head_trlr() {
    let r = lint_str("0 @I1@ INDI\n1 NAME Joan /Osó/\n");
    assert!(r.diags.iter().any(|d| d.code == "E002"));
    assert_eq!(r.exit_code(), 2);
}

#[test]
fn e001_level_jump() {
    let g = wrap551("0 @I1@ INDI\n3 NAME Joan /Osó/\n");
    assert!(has(&g, "E001"));
}

#[test]
fn e003_dup_xref() {
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n0 @I1@ INDI\n1 NAME C /D/\n");
    assert!(has(&g, "E003"));
}

#[test]
fn e201_broken_fam_ref() {
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 FAMC @F9@\n");
    assert!(has(&g, "E201"));
}

#[test]
fn e201_broken_chil_ref() {
    let g = wrap551("0 @F1@ FAM\n1 CHIL @I9@\n");
    assert!(has(&g, "E201"));
}

#[test]
fn w202_famc_not_listed() {
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 FAMC @F1@\n0 @F1@ FAM\n1 HUSB @I2@\n0 @I2@ INDI\n1 NAME C /D/\n");
    assert!(has(&g, "W202"));
}

#[test]
fn w202_chil_not_declaring_famc() {
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n0 @F1@ FAM\n1 CHIL @I1@\n");
    assert!(has(&g, "W202"));
}

#[test]
fn w202_reports_the_famc_line() {
    // Issue 30: whole-file graph findings used to report at line 0.
    // HEAD551 is 4 lines, so the FAMC sits on line 7.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 FAMC @F1@\n0 @F1@ FAM\n1 HUSB @I2@\n0 @I2@ INDI\n1 NAME C /D/\n");
    let d = only(&g, "W202");
    assert_eq!(d.line, 7, "W202 points at the FAMC line: {:?}", d);
    assert!(d.msg.contains("declares FAMC"), "{}", d.msg);
}

#[test]
fn w202_reports_the_chil_line() {
    // HEAD551 is 4 lines, so the CHIL sits on line 8.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n0 @F1@ FAM\n1 CHIL @I1@\n");
    let d = only(&g, "W202");
    assert_eq!(d.line, 8, "W202 points at the CHIL line: {:?}", d);
    assert!(d.msg.contains("lists CHIL"), "{}", d.msg);
}

#[test]
fn w301_death_before_birth() {
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 12 SEP 1909\n1 DEAT\n2 DATE 3 JAN 1900\n",
    );
    assert!(has(&g, "W301"));
}

#[test]
fn w301_longevity_112() {
    // The 112-year entry from the real corpus: must trigger W301.
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1 JAN 1800\n1 DEAT\n2 DATE 1 JAN 1912\n",
    );
    assert!(has(&g, "W301"));
}

#[test]
fn w301_ignores_nested_citation_dates() {
    // Individual born in 1905, died in 1980. Citation has 2019 access date.
    // Must not trigger W301 (death 1980 before birth 2019).
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 13 NOV 1905\n2 SOUR @S1@\n3 DATA\n4 DATE 8 OCT 2019\n\
         1 DEAT\n2 DATE 10 DEC 1980\n\
         0 @S1@ SOUR\n1 TITL Probe\n",
    );
    assert!(!has(&g, "W301"), "{:?}", codes(&g));

    // Individual born 1905, died 1980 with citation access date 2019 on DEAT.
    // Must not treat death year as 2019 (which would trigger longevity 114 > 105).
    let g2 = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1905\n\
         1 DEAT\n2 DATE 1980\n2 SOUR @S1@\n3 DATA\n4 DATE 2019\n\
         0 @S1@ SOUR\n1 TITL Probe\n",
    );
    assert!(!has(&g2, "W301"), "{:?}", codes(&g2));
}

#[test]
fn w302_duplicates() {
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME Joan /Osó/\n1 BIRT\n2 DATE 1861\n0 @I2@ INDI\n1 NAME Joan /Oso/\n1 BIRT\n2 DATE 1862\n",
    );
    // "Osó" vs "Oso" does not normalize accents: use the exact same name.
    let g2 = wrap551(
        "0 @I1@ INDI\n1 NAME Joan /Oso/\n1 BIRT\n2 DATE 1861\n0 @I2@ INDI\n1 NAME Joan /Oso/\n1 BIRT\n2 DATE 1862\n",
    );
    assert!(!has(&g, "W302") || has(&g2, "W302"));
    assert!(has(&g2, "W302"));
}

#[test]
fn w303_parent_age() {
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME Pare /X/\n1 BIRT\n2 DATE 1900\n\
         0 @I2@ INDI\n1 NAME Mare /Y/\n1 BIRT\n2 DATE 1900\n\
         0 @I3@ INDI\n1 NAME Fill /Z/\n1 BIRT\n2 DATE 1905\n1 FAMC @F1@\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 CHIL @I3@\n",
    );
    assert!(has(&g, "W303"));
}

#[test]
fn w304_child_before_marriage() {
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n\
         0 @I2@ INDI\n1 NAME C /D/\n1 BIRT\n2 DATE 1902\n\
         0 @I3@ INDI\n1 NAME E /F/\n1 BIRT\n2 DATE 1910\n1 FAMC @F1@\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 CHIL @I3@\n1 MARR\n2 DATE 1920\n",
    );
    assert!(has(&g, "W304"));
}

#[test]
fn w304_ignores_nested_citation_dates() {
    // MARR event with nested citation access date: marriage year must stay 1920,
    // not become 2019 (which would trigger W304 for child born in 1925).
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n\
         0 @I2@ INDI\n1 NAME C /D/\n1 BIRT\n2 DATE 1902\n\
         0 @I3@ INDI\n1 NAME E /F/\n1 BIRT\n2 DATE 1925\n1 FAMC @F1@\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 CHIL @I3@\n\
         1 MARR\n2 DATE 1920\n2 SOUR @S1@\n3 DATA\n4 DATE 2019\n\
         0 @S1@ SOUR\n1 TITL Probe\n",
    );
    assert!(!has(&g, "W304"), "{:?}", codes(&g));
}

#[test]
fn w305_sex_invalid() {
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 SEX Q\n");
    assert!(has(&g, "W305"));
}

#[test]
fn w401_plac_url() {
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 PLAC Reus https://example.com/x\n");
    assert!(has(&g, "W401"));
}

#[test]
fn w401_plac_url_multibyte_no_panic() {
    // truncate() used to slice at byte 60, panicking on multibyte chars.
    let pad = "x".repeat(59) + "é";
    let g = wrap551(&format!(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 PLAC {pad} https://example.com/{}\n",
        "y".repeat(100)
    ));
    let r = lint_str(&g);
    assert!(r.diags.iter().any(|d| d.code == "W401"));
    assert_eq!(r.exit_code(), 1);
}

#[test]
fn w403_note_html() {
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 NOTE first line<br>second line\n");
    assert!(has(&g, "W403"));
}

#[test]
fn w402_name_slashes() {
    let g = wrap551("0 @I1@ INDI\n1 NAME Joan /Oso\n");
    assert!(has(&g, "W402"));
}

#[test]
fn e101_conc_split_fix() {
    // Build the MyHeritage bug at byte level: "é" (U+00E9 = C3 A9)
    // split across two CONC lines: first ends with C3, next starts with A9.
    let mut data = Vec::new();
    data.extend_from_slice("0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 @I1@ INDI\n1 NAME Jos".as_bytes());
    data.push(0xC3);
    data.extend_from_slice("\n2 CONC ".as_bytes());
    data.push(0xA9);
    data.extend_from_slice(" /Oso/\n0 TRLR\n".as_bytes());
    let r = lint_bytes(&data);
    assert!(
        r.diags.iter().any(|d| d.code == "E101"),
        "expected E101, got: {:?}",
        r.diags
    );
    let (fixed, applied) = fix_bytes(&data);
    assert!(!applied.is_empty());
    let r2 = lint_bytes(&fixed);
    assert!(
        !r2.diags.iter().any(|d| d.code == "E101"),
        "E101 must be gone after --fix: {:?}",
        r2.diags
    );
    assert!(String::from_utf8(fixed).is_ok());
}

#[test]
fn fix_trims_trailing_ws() {
    let data = b"0 HEAD   \n1 GEDC\n2 VERS 5.5.1\n0 TRLR\n".to_vec();
    let (fixed, applied) = fix_bytes(&data);
    assert!(!applied.is_empty());
    assert!(String::from_utf8_lossy(&fixed).starts_with("0 HEAD\n"));
}

#[test]
fn e001_orphan_cont_fix() {
    // MyHeritage continuation without CONT prefix (real cleaned-tree case).
    let data = b"0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 @S1@ SOUR\n1 DATA\n2 TEXT <p>origen\ncontinuacio sense prefix\n0 TRLR\n"
        .to_vec();
    let r = lint_bytes(&data);
    assert!(r.diags.iter().any(|d| d.code == "E001"));
    let (fixed, applied) = fix_bytes(&data);
    assert!(applied.iter().any(|a| a.contains("CONT")));
    let r2 = lint_bytes(&fixed);
    assert!(
        !r2.diags.iter().any(|d| d.code == "E001" && d.line == 7),
        "orphan line 7 repaired: {:?}",
        r2.diags
    );
    let text = String::from_utf8(fixed).unwrap();
    assert!(text.contains("3 CONT continuacio sense prefix"));
}

#[test]
fn no_global_cap_hides_errors() {
    // 516 real _UPD infos used to hide errors behind the 200 global cap: now everything is collected.
    let mut g = String::from(HEAD551);
    for i in 1..=300 {
        g.push_str(&format!("0 @I{}@ INDI\n1 NAME A{} /B/\n1 _UPD X\n", i, i));
    }
    g.push_str("0 @F9@ FAM\n1 CHIL @I999@\n0 TRLR\n");
    let r = lint_str(&g);
    assert!(
        r.diags.iter().any(|d| d.code == "E201"),
        "E201 must not stay hidden: {:?}",
        r.diags.len()
    );
    assert!(r.infos() >= 300);
}

#[test]
fn bom_does_not_hide_head_or_version() {
    // The real MyHeritage export starts with a BOM: HEAD and VERS must still be detected.
    let g = "\u{FEFF}0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 TRLR\n";
    let r = lint_str(g);
    assert_eq!(r.version, Version::V551);
    assert!(!r.diags.iter().any(|d| d.code == "E002"));
    let rb = lint_bytes(g.as_bytes());
    assert!(rb.diags.iter().any(|d| d.code == "W102"));
}

#[test]
fn deat_y_without_date_is_not_longevity() {
    // DEAT Y without DATE = death with unknown date, not 8097 years.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1902\n1 DEAT Y\n");
    assert!(!has(&g, "W301"));
}

#[test]
fn deat_y_with_a_date_is_still_checked() {
    // Issue 31: the old `indi_died_unknown` set (written, never read) looked
    // like it was meant to exclude every DEAT Y from W301. It never did, and
    // must not: a DEAT Y carrying a subordinate DATE is a real death year,
    // so an impossible one still warns.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1902\n1 DEAT Y\n2 DATE 1850\n");
    assert!(has(&g, "W301"), "{:?}", codes(&g));
}

#[test]
fn w302_no_false_positive_distant_births() {
    // Same name but 10 years apart: must NOT be a duplicate (kills ±200 mutant).
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME Joan /Oso/\n1 BIRT\n2 DATE 1861\n0 @I2@ INDI\n1 NAME Joan /Oso/\n1 BIRT\n2 DATE 1871\n",
    );
    assert!(!has(&g, "W302"));
}

#[test]
fn w302_case_insensitive_duplicates() {
    // Same name in different case: still a duplicate (kills no-lowercase mutant).
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME JOAN /OSO/\n1 BIRT\n2 DATE 1861\n0 @I2@ INDI\n1 NAME Joan /Oso/\n1 BIRT\n2 DATE 1862\n",
    );
    assert!(has(&g, "W302"));
}

#[test]
fn w303_old_mother_60() {
    // Mother aged 60 (>50) fires; father aged 60 (<=70) does not matter here.
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME Pare /X/\n1 BIRT\n2 DATE 1870\n\
         0 @I2@ INDI\n1 NAME Mare /Y/\n1 BIRT\n2 DATE 1870\n\
         0 @I3@ INDI\n1 NAME Fill /Z/\n1 BIRT\n2 DATE 1930\n1 FAMC @F1@\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 CHIL @I3@\n",
    );
    assert!(has(&g, "W303"));
}

#[test]
fn date_year_3000_ignored() {
    // Year 3000 is outside 100..=2100: no birth year, no W303 (kills 9999 mutant).
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME Pare /X/\n1 BIRT\n2 DATE 1900\n\
         0 @I2@ INDI\n1 NAME Mare /Y/\n1 BIRT\n2 DATE 1900\n\
         0 @I3@ INDI\n1 NAME Fill /Z/\n1 BIRT\n2 DATE 3000\n1 FAMC @F1@\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 CHIL @I3@\n",
    );
    assert!(!has(&g, "W303"));
}

#[test]
fn e004_malformed_xref() {
    // Unclosed xref is malformed.
    let g = wrap551("0 @I1 INDI\n1 NAME A /B/\n");
    assert!(has(&g, "E004"));
}

#[test]
fn e005_orphan_cont() {
    // CONT as the first line has no parent.
    assert!(has("2 CONT orphan\n", "E005"));
}

#[test]
fn e005_level_zero_cont_mid_file() {
    // Issue 8: a level-0 CONT mid-file has no parent (nothing is at
    // level -1), regardless of how many non-blank lines came before it.
    let g = wrap551("0 CONT orfe\n");
    assert!(has(&g, "E005"));
}

#[test]
fn e005_no_fire_on_empty_value_parent() {
    // A parent with an empty value is still a structural parent: E005 is
    // not value-based. `2 TEXT` carries no value but is a valid parent
    // for the `3 CONT` that continues it.
    let g = wrap551("0 @S1@ SOUR\n1 DATA\n2 TEXT\n3 CONT foo\n");
    assert!(!has(&g, "E005"));
}

#[test]
fn e005_cont_under_conc() {
    // CONT/CONC are pseudo-substructures of the value-bearing line and
    // never nest: a CONT hanging off a CONC is malformed.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n2 CONC foo\n3 CONT bar\n");
    assert!(has(&g, "E005"));
}

#[test]
fn e005_cont_under_cont() {
    // Same rule, the other CONT/CONC branch: a CONT hanging off a CONT
    // (not just a CONC) is also malformed. Kills a mutant that drops the
    // `parent_tag == "CONT"` half of the E005 OR (the CONC-only test
    // above still passes under that mutation).
    let g = wrap551("0 @I1@ INDI\n1 NOTE A\n2 CONT B\n3 CONT C\n");
    assert!(has(&g, "E005"));
}

#[test]
fn e005_no_fire_on_sibling_conts() {
    // Consecutive CONT siblings under the same parent are legal.
    let g = wrap551("0 @I1@ INDI\n1 NAME A\n2 CONT B\n2 CONT C\n");
    assert!(!has(&g, "E005"));
}

#[test]
fn e005_no_fire_across_blank_line() {
    // A blank line does not touch the parent stack, so a CONT after one
    // still sees the last real line as its parent.
    let g = wrap551("0 @I1@ INDI\n1 NAME A\n\n2 CONT B\n");
    assert!(!has(&g, "E005"));
}

#[test]
fn u502_vendor_tag() {
    // MyHeritage _UPD is a vendor tag: upgrade info, never an error.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 _UPD 20240101\n");
    let r = lint_str(&g);
    assert!(r
        .diags
        .iter()
        .any(|d| d.code == "U502" && d.severity == Severity::Info));
}

#[test]
fn u501_lowercase_pedi() {
    // 5.5.1 lowercase PEDI values must be uppercase in 7.0.
    let g =
        wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 FAMC @F1@\n2 PEDI birth\n0 @F1@ FAM\n1 CHIL @I1@\n");
    assert!(has(&g, "U501"));
}

#[test]
fn u501_rela_reads_identically_at_both_levels() {
    // Issue 29: the sublevel variant of U501 used to emit its message in
    // Catalan while the level-1 variant was English. Both must read alike.
    let l1 = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 RELA ret\n");
    let sub =
        wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 ASSO @I2@\n2 RELA ret\n0 @I2@ INDI\n1 NAME C /D/\n");
    let d1 = only(&l1, "U501");
    let dsub = only(&sub, "U501");
    assert!(d1.msg.contains("RELA removed in 7.0"), "{}", d1.msg);
    assert_eq!(
        d1.msg, dsub.msg,
        "both U501 RELA variants must emit the same wording"
    );
}

#[test]
fn e201_non_pointer_value_message() {
    // Issue 29: the E201 branch for a non-pointer FAMS/FAMC value used to
    // emit its message in Catalan.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 FAMS not-a-pointer\n");
    let d = only(&g, "E201");
    assert!(d.msg.contains("with a non-pointer value"), "{}", d.msg);
}

#[test]
fn w402_date_approximations_and_months() {
    // Lowercase "about" and non-English months violate DATE style.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE about 1900\n");
    assert!(has(&g, "W402"));
    let g2 = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 18 gener 1861\n");
    assert!(has(&g2, "W402"));
    let ok = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE ABT 1900\n");
    assert!(!has(&ok, "W402"));
}

#[test]
fn w102_control_char_and_mixed_endings() {
    let g = "0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 @I1@ INDI\n1 NAME A\x01 /B/\n0 TRLR\n";
    assert!(has(g, "W102"));
    let g2 = "0 HEAD\r\n1 GEDC\n2 VERS 5.5.1\n0 TRLR\n";
    assert!(has(g2, "W102"));
}

#[test]
fn e201_level2_pointer() {
    // Broken pointer below level 1 (e.g. event SOUR) is still E201.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 SOUR @S9@\n");
    assert!(has(&g, "E201"));
}

#[test]
fn e008_duplicate_singletons() {
    // INDI.SEX, FAM.HUSB, HEAD.GEDC, GEDC.VERS are all {0:1}/{1:1}.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 SEX M\n1 SEX F\n");
    assert!(has(&g, "E008"));
    let g2 = wrap551("0 @F1@ FAM\n1 HUSB @I1@\n1 HUSB @I2@\n0 @I1@ INDI\n1 NAME A /B/\n0 @I2@ INDI\n1 NAME C /D/\n");
    assert!(has(&g2, "E008"));
    let g3 = "0 HEAD\n1 GEDC\n2 VERS 5.5.1\n1 GEDC\n2 VERS 5.5.1\n0 TRLR\n";
    assert!(has(g3, "E008"));
    // Singletons present exactly once: clean.
    let ok = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 SEX M\n");
    assert!(!has(&ok, "E008"));
}

#[test]
fn e008_vers_scoped_by_parent() {
    // Issue #5: HEAD.GEDC.VERS (GEDCOM version) and HEAD.SOUR.VERS (product
    // version) are different singletons; every MyHeritage 5.5.1 export has both.
    let g = "0 HEAD\n1 GEDC\n2 VERS 5.5.1\n2 FORM LINEAGE-LINKED\n1 SOUR MYHERITAGE\n2 NAME MyHeritage Family Tree Builder\n2 VERS 5.5.1\n0 TRLR\n";
    assert!(!has(g, "E008"), "{:?}", codes(g));
    // HEAD.CHAR.VERS is a third slot (5.5.1 only).
    let chr = "0 HEAD\n1 GEDC\n2 VERS 5.5.1\n1 CHAR UTF-8\n2 VERS 1.0\n0 TRLR\n";
    assert!(!has(chr, "E008"), "{:?}", codes(chr));
    // Two VERS inside the SAME block are still duplicates.
    let dup_gedc = "0 HEAD\n1 GEDC\n2 VERS 5.5.1\n2 VERS 5.5.1\n0 TRLR\n";
    assert!(has(dup_gedc, "E008"));
    let dup_sour = "0 HEAD\n1 GEDC\n2 VERS 5.5.1\n1 SOUR X\n2 VERS 1\n2 VERS 2\n0 TRLR\n";
    assert!(has(dup_sour, "E008"));
}

#[test]
fn e009_gedc_vers_not_satisfied_by_sour_vers() {
    // A SOUR.VERS must not stand in for the required GEDC.VERS.
    let g = "0 HEAD\n1 GEDC\n1 SOUR X\n2 VERS 9\n0 TRLR\n";
    assert!(has(g, "E009"), "{:?}", codes(g));
}

#[test]
fn e001_blank_lines_are_not_malformed() {
    // Issue #5: trailing blank lines after TRLR are not malformed lines.
    let g = "0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 TRLR\n\n\n";
    assert!(!has(g, "E001"), "{:?}", codes(g));
    assert!(!has(g, "E002"), "{:?}", codes(g));
    assert_eq!(lint_str(g).exit_code(), 0);
    // A blank line must not mask the level jump that follows it.
    let jump = "0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 @I1@ INDI\n\n3 NAME A /B/\n0 TRLR\n";
    assert!(has(jump, "E001"), "{:?}", codes(jump));
}

#[test]
fn e001_year_leading_orphan_is_repaired() {
    // Issue #5: a biography continuation starting with a year read as level
    // 1936 ("level jump"), so --fix left it behind. Levels stop at 99.
    let data = b"0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 @S1@ SOUR\n1 DATA\n2 TEXT Primera part\n1936 va ser un any dur\n0 TRLR\n".to_vec();
    let r = lint_bytes(&data);
    assert!(
        r.diags.iter().any(|d| d.code == "E001" && d.line == 7),
        "{:?}",
        r.diags
    );
    let (fixed, applied) = fix_bytes(&data);
    assert!(applied.iter().any(|a| a.contains("CONT")));
    let text = String::from_utf8(fixed).unwrap();
    assert!(text.contains("3 CONT 1936 va ser un any dur"), "{}", text);
    assert!(
        lint_str(&text).diags.is_empty(),
        "{:?}",
        lint_str(&text).diags
    );
}

#[test]
fn e001_orphan_run_stays_flat() {
    // A run of orphan lines is a run of siblings under the anchor, not a
    // staircase: nested CONTs would hang the 2nd/3rd paragraph off the 1st
    // CONT instead of off TEXT, silently losing them for a strict reader.
    let data = b"0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 @S1@ SOUR\n1 DATA\n2 TEXT Primera part\n1936 un any dur\n1937 un altre\n1938 un altre mes\n0 TRLR\n".to_vec();
    let (fixed, applied) = fix_bytes(&data);
    assert!(
        applied.iter().any(|a| a.contains("3 orphan lines")),
        "{:?}",
        applied
    );
    let text = String::from_utf8(fixed).unwrap();
    assert!(text.contains("3 CONT 1936 un any dur"), "{}", text);
    assert!(text.contains("3 CONT 1937 un altre"), "{}", text);
    assert!(text.contains("3 CONT 1938 un altre mes"), "{}", text);
    assert!(
        lint_str(&text).diags.is_empty(),
        "{:?}",
        lint_str(&text).diags
    );
    // The anchor resets on the next line that really has a level.
    let mixed = b"0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 @S1@ SOUR\n1 DATA\n2 TEXT a\norfe u\norfe dos\n1 NOTE x\ndespres\n0 TRLR\n".to_vec();
    let t2 = String::from_utf8(fix_bytes(&mixed).0).unwrap();
    assert!(
        t2.contains("3 CONT orfe u") && t2.contains("3 CONT orfe dos"),
        "{}",
        t2
    );
    assert!(t2.contains("2 CONT despres"), "{}", t2);
}

#[test]
fn fix_leaves_whitespace_only_lines_alone() {
    // lint ignores a whitespace-only line, so --fix must not turn it into an
    // empty CONT; the trailing-whitespace pass trims it instead.
    let data =
        b"0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 @S1@ SOUR\n1 DATA\n2 TEXT part\n   \n0 TRLR\n".to_vec();
    let (fixed, applied) = fix_bytes(&data);
    let text = String::from_utf8(fixed).unwrap();
    assert!(
        !applied.iter().any(|a| a.contains("orphan")),
        "{:?}",
        applied
    );
    assert!(!text.contains("CONT"), "{}", text);
    assert!(text.contains("2 TEXT part\n\n0 TRLR"), "{}", text);
}

#[test]
fn e009_missing_required() {
    // HEAD.GEDC and GEDC.VERS are {1:1}.
    assert!(has("0 HEAD\n1 CHAR UTF-8\n0 TRLR\n", "E009"));
    assert!(has("0 HEAD\n1 GEDC\n1 CHAR UTF-8\n0 TRLR\n", "E009"));
    assert!(!has("0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 TRLR\n", "E009"));
}

#[test]
fn w306_enum_values() {
    // Invalid ROLE / QUAY / RESN values fire W306.
    let g = format!("{}0 @I1@ INDI\n1 NAME A /B/\n1 ASSO @I2@\n2 ROLE ALIEN\n0 @I2@ INDI\n1 NAME C /D/\n0 TRLR\n", HEAD70);
    assert!(has(&g, "W306"));
    let ok = format!("{}0 @I1@ INDI\n1 NAME A /B/\n1 ASSO @I2@\n2 ROLE FRIEND\n0 @I2@ INDI\n1 NAME C /D/\n0 TRLR\n", HEAD70);
    assert!(!has(&ok, "W306"));
    let q = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 SOUR @S1@\n3 QUAY 9\n0 @S1@ SOUR\n1 TITL T\n",
    );
    assert!(has(&q, "W306"));
    let r = format!(
        "{}0 @I1@ INDI\n1 NAME A /B/\n1 RESN locked\n0 TRLR\n",
        HEAD70
    );
    assert!(has(&r, "W306"));
    let r2 = format!(
        "{}0 @I1@ INDI\n1 NAME A /B/\n1 RESN LOCKED\n0 TRLR\n",
        HEAD70
    );
    assert!(!has(&r2, "W306"));
}

#[test]
fn w306_other_wants_phrase() {
    // ROLE OTHER without a sibling PHRASE: info; with PHRASE: silent.
    let g = format!("{}0 @I1@ INDI\n1 NAME A /B/\n1 ASSO @I2@\n2 ROLE OTHER\n0 @I2@ INDI\n1 NAME C /D/\n0 TRLR\n", HEAD70);
    let r = lint_str(&g);
    assert!(r
        .diags
        .iter()
        .any(|d| d.code == "W306" && d.severity == Severity::Info));
    let ok = format!("{}0 @I1@ INDI\n1 NAME A /B/\n1 ASSO @I2@\n2 ROLE OTHER\n2 PHRASE Teacher\n0 @I2@ INDI\n1 NAME C /D/\n0 TRLR\n", HEAD70);
    assert!(!lint_str(&ok).diags.iter().any(|d| d.code == "W306"));
}

#[test]
fn w302_3digit_years() {
    // 3-digit years are valid: same name + 1 year apart still duplicates.
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME Joan /Puig/\n1 BIRT\n2 DATE 1 JAN 950\n0 @I2@ INDI\n1 NAME Joan /Puig/\n1 BIRT\n2 DATE 1 JAN 951\n",
    );
    assert!(has(&g, "W302"));
}

#[test]
fn e101_ansel_exempt_conc_split() {
    // Declared ANSEL: a high byte starting a CONC payload is legal, no E101.
    let mut data =
        b"0 HEAD\n1 GEDC\n2 VERS 5.5.1\n1 CHAR ANSEL\n0 @I1@ INDI\n1 NOTE ab\n2 CONC ".to_vec();
    data.push(0x83);
    data.extend_from_slice(b"\n0 TRLR\n");
    let r = lint_bytes(&data);
    assert!(
        !r.diags.iter().any(|d| d.code == "E101"),
        "ANSEL: {:?}",
        r.diags
    );
}

#[test]
fn w306_pedi_per_version() {
    // PEDI case follows the version: uppercase in 7.0, lowercase in 5.5.1.
    let fam70 = "0 @F1@ FAM\n1 CHIL @I1@\n";
    let g = format!(
        "{}0 @I1@ INDI\n1 NAME A /B/\n1 FAMC @F1@\n2 PEDI ADOPTED\n{}0 TRLR\n",
        HEAD70, fam70
    );
    assert!(!has(&g, "W306"));
    let g2 = format!(
        "{}0 @I1@ INDI\n1 NAME A /B/\n1 FAMC @F1@\n2 PEDI adopted\n{}0 TRLR\n",
        HEAD70, fam70
    );
    assert!(has(&g2, "W306"));
    let g3 = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 FAMC @F1@\n2 PEDI adopted\n0 @F1@ FAM\n1 CHIL @I1@\n",
    );
    assert!(!has(&g3, "W306"));
    // Issue 9 (finding 4): 5.5.1 enum checks are case-insensitive; commercial
    // exporters capitalize ("ADOPTED"). 7.0 stays strict (registry case).
    let g4 = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 FAMC @F1@\n2 PEDI ADOPTED\n0 @F1@ FAM\n1 CHIL @I1@\n",
    );
    assert!(!has(&g4, "W306"), "{:?}", codes(&g4));
}

#[test]
fn w306_551_enum_case_insensitive() {
    // Issue 9 (The Kennedy Family.ged): `2 TYPE Birth` must not warn in 5.5.1.
    let t = wrap551("0 @I1@ INDI\n1 NAME A /B/\n2 TYPE Birth\n");
    assert!(!has(&t, "W306"), "{:?}", codes(&t));
    let t2 = wrap551("0 @I1@ INDI\n1 NAME A /B/\n2 TYPE MARRIED\n");
    assert!(!has(&t2, "W306"));
    // 7.0 registry spellings are uppercase: "Birth" is still flagged there.
    let t3 = format!(
        "{}0 @I1@ INDI\n1 NAME A /B/\n2 TYPE Birth\n0 TRLR\n",
        HEAD70
    );
    assert!(has(&t3, "W306"));
    // MEDI under 5.5.1 accepts capitalized spellings.
    let m = wrap551("0 @O1@ OBJE\n1 FILE\n2 FORM jpeg\n3 MEDI Photo\n");
    assert!(!has(&m, "W306"));
    // 5.5.1 has no ASSO.ROLE; source-citation ROLE has its own small set.
    let r5 =
        wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 ASSO @I2@\n2 ROLE HUSB\n0 @I2@ INDI\n1 NAME C /D/\n");
    assert!(!has(&r5, "W306"));
    let r5b = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 ASSO @I2@\n2 ROLE CLERGY\n0 @I2@ INDI\n1 NAME C /D/\n",
    );
    assert!(has(&r5b, "W306"));
}

#[test]
fn w306_resn_list_70() {
    // Issue 9 (maximal70.ged): 7.0 RESN is type-List#Enum (comma-separated).
    let ok = format!(
        "{}0 @I1@ INDI\n1 NAME A /B/\n1 RESN CONFIDENTIAL, LOCKED\n0 TRLR\n",
        HEAD70
    );
    assert!(!has(&ok, "W306"), "{:?}", codes(&ok));
    let ok2 = format!(
        "{}0 @I1@ INDI\n1 NAME A /B/\n1 RESN CONFIDENTIAL, LOCKED, PRIVACY\n0 TRLR\n",
        HEAD70
    );
    assert!(!has(&ok2, "W306"));
    let bad = format!(
        "{}0 @I1@ INDI\n1 NAME A /B/\n1 RESN CONFIDENTIAL, BOGUS\n0 TRLR\n",
        HEAD70
    );
    assert!(has(&bad, "W306"));
    // Trailing/empty tokens are tolerated (exporter quirk).
    let tail = format!(
        "{}0 @I1@ INDI\n1 NAME A /B/\n1 RESN CONFIDENTIAL,\n0 TRLR\n",
        HEAD70
    );
    assert!(!has(&tail, "W306"));
    // 5.5.1 RESN is a single enum (no lists); case-insensitive.
    let ok3 = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 RESN Locked\n");
    assert!(!has(&ok3, "W306"));
    let bad3 = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 RESN confidential, locked\n");
    assert!(has(&bad3, "W306"));
}

#[test]
fn w306_data_even_list_70() {
    // Issue 9 (maximal70.ged line 676): DATA.EVEN is a List#Enum of
    // event/attribute tags: "BIRT, DEAT" and "MARR" are valid.
    let ok = format!(
        "{}0 @S1@ SOUR\n1 TITL T\n1 DATA\n2 EVEN BIRT, DEAT\n0 TRLR\n",
        HEAD70
    );
    assert!(!has(&ok, "W306"), "{:?}", codes(&ok));
    let ok2 = format!(
        "{}0 @S1@ SOUR\n1 TITL T\n1 DATA\n2 EVEN MARR\n0 TRLR\n",
        HEAD70
    );
    assert!(!has(&ok2, "W306"));
    let bad = format!(
        "{}0 @S1@ SOUR\n1 TITL T\n1 DATA\n2 EVEN BIRT, BOGUS\n0 TRLR\n",
        HEAD70
    );
    assert!(has(&bad, "W306"));
}

#[test]
fn e201_message_grammar() {
    // Issue 9 (Queen.ged): "points to nonexistent a FAM" double article.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 FAMC @F9@\n");
    let r = lint_str(&g);
    let d = r.diags.iter().find(|d| d.code == "E201").unwrap();
    assert!(d.msg.contains("points to a nonexistent FAM"), "{}", d.msg);
    assert!(!d.msg.contains("nonexistent a"), "{}", d.msg);
}
#[test]
fn e201_asso_alia_anci_desi_pointers() {
    // Found against extensions.ged + ged-inline.org: pointers under ASSO,
    // ALIA, ANCI and DESI resolve like any other reference.
    let g =
        wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 ASSO @X1@\n1 ALIA @X2@\n1 ANCI @X3@\n1 DESI @X4@\n");
    let ds = codes(&g);
    assert_eq!(ds.iter().filter(|c| *c == "E201").count(), 4, "{:?}", ds);
}
#[test]
fn e201_user_defined_tag_pointer() {
    // js-gedcom caught @B1@ under _IN in the official extensions.ged; we
    // only resolved pointers under standard tags.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 _IN @B1@\n");
    assert!(has(&g, "E201"));
}
#[test]
fn e201_user_defined_tag_pointer_resolves() {
    // The same pointer to an existing record stays silent (extensions.ged
    // _LOC case).
    let g = wrap551("0 @I1@ INDI\n1 _IN @B1@\n0 @B1@ _RECORD\n");
    assert!(!has(&g, "E201"));
}
#[test]
fn e201_level2_user_defined_tag_pointer() {
    let g = wrap551("0 @I1@ INDI\n1 GRAD\n2 _LOC @L9@\n");
    assert!(has(&g, "E201"));
}
#[test]
fn e201_head_subm_pointer() {
    // HEAD opens no record, but its SUBM pointer must resolve too.
    let g = "0 HEAD\n1 GEDC\n2 VERS 5.5.1\n1 SUBM @SUB9@\n0 @I1@ INDI\n1 NAME A /B/\n0 TRLR\n";
    assert!(has(g, "E201"));
    let ok = "0 HEAD\n1 GEDC\n2 VERS 5.5.1\n1 SUBM @S1@\n0 @S1@ SUBM\n1 NAME A\n0 TRLR\n";
    assert!(!has(ok, "E201"));
}
#[test]
fn e010_record_without_xref() {
    // 5.5.1 defines these records with an @xref@ and no pointerless
    // alternate; ged-inline.org flags the same class of defect.
    let g = wrap551("0 INDI\n1 NAME A /B/\n0 @I1@ INDI\n1 NAME C /D/\n");
    let r = lint_str(&g);
    let ds: Vec<_> = r.diags.iter().filter(|d| d.code == "E010").collect();
    assert_eq!(ds.len(), 1, "{:?}", r.diags);
    assert!(ds[0].msg.contains("INDI record without an @xref@"));
}
#[test]
fn e010_covers_all_six_record_types() {
    let g = "0 HEAD\n1 GEDC\n2 VERS 5.5.1\n1 CHAR UTF-8\n0 INDI\n0 FAM\n0 SOUR\n0 REPO\n0 SUBM\n0 OBJE\n0 TRLR\n";
    let r = lint_str(g);
    assert_eq!(
        r.diags.iter().filter(|d| d.code == "E010").count(),
        6,
        "{:?}",
        r.diags
    );
}
#[test]
fn e010_is_551_only() {
    // 7.0 relaxed the record syntax: "a record to which no structures
    // point may have a cross-reference identifier, but does not need to
    // have one" (spec 1.2). The official xref.ged leans on exactly that,
    // and ged-inline.org's flag there is stricter than the spec.
    let g70 = "0 HEAD\n1 GEDC\n2 VERS 7.0\n0 INDI\n1 NOTE anonymous record\n0 TRLR\n";
    assert!(!has(g70, "E010"), "{:?}", codes(g70));
}
#[test]
fn e010_needs_a_proven_version() {
    // CodeRabbit: a file whose VERS is missing already reports E009 for
    // that; E010 must not guess it is 5.5.1.
    let g = "0 HEAD\n0 INDI\n1 NAME A /B/\n0 TRLR\n";
    assert!(!has(g, "E010"), "{:?}", codes(g));
}
#[test]
fn e010_spares_note_head_trlr_and_custom() {
    // NOTE is the one record type with a pointerless alternate; custom
    // record tags are the user's own grammar.
    let g = wrap551("0 NOTE free-standing note\n0 @P1@ _EXT\n0 @I1@ INDI\n1 NAME A /B/\n");
    assert!(!has(&g, "E010"));
}
#[test]
fn e009_repo_subm_need_name_obje_needs_file() {
    // js-gedcom (g7validation.json) flags REPO without NAME, SUBM without
    // NAME and OBJE without FILE in 7.0; ged-inline.org the REPO case.
    let g = "0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @R1@ REPO\n0 @O1@ OBJE\n0 @S1@ SUBM\n0 TRLR\n";
    let r = lint_str(g);
    let e9: Vec<_> = r.diags.iter().filter(|d| d.code == "E009").collect();
    assert_eq!(e9.len(), 3, "{:?}", r.diags);
    assert!(e9.iter().all(|d| d.msg.contains("(7.0)")));
}
#[test]
fn e009_repo_obje_subm_satisfied() {
    let g = "0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @R1@ REPO\n1 NAME Archive\n0 @O1@ OBJE\n1 FILE x.jpg\n2 FORM image/jpeg\n0 @S1@ SUBM\n1 NAME Jo\n0 TRLR\n";
    assert!(!has(g, "E009"));
}
#[test]
fn e009_record_level_is_70_only() {
    // 5.5.1 leaves these optional; a NAME at any depth below does not
    // satisfy the record-level requirement.
    let g551 = "0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 @R1@ REPO\n0 TRLR\n";
    assert!(!has(g551, "E009"));
    let g7 = "0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @S1@ SUBM\n1 ADDR x\n2 CITY y\n0 TRLR\n";
    assert!(has(g7, "E009"));
}
#[test]
fn e009_tracking_binds_to_the_open_record() {
    // CodeRabbit: a NAME under a later INDI must not satisfy an earlier
    // REPO, and the next record must not lose the earlier one's report.
    let g = "0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @R1@ REPO\n0 @I1@ INDI\n1 NAME A /B/\n0 TRLR\n";
    let r = lint_str(g);
    let e9: Vec<_> = r.diags.iter().filter(|d| d.code == "E009").collect();
    assert_eq!(e9.len(), 1, "{:?}", r.diags);
    assert!(e9[0].msg.contains("REPO record without required NAME"));
}
#[test]
fn e009_obje_file_needs_its_own_form() {
    // Registry: FILE.FORM is {1:1} in 7.0, one FORM per FILE.
    let bad = "0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @O1@ OBJE\n1 FILE a.bin\n0 TRLR\n";
    let r = lint_str(bad);
    assert!(
        r.diags
            .iter()
            .any(|d| d.code == "E009" && d.msg.contains("FILE without required FORM")),
        "{:?}",
        r.diags
    );
    let ok = "0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @O1@ OBJE\n1 FILE a.jpg\n2 FORM image/jpeg\n1 FILE b.png\n2 FORM image/png\n0 TRLR\n";
    assert!(!has(ok, "E009"), "{:?}", codes(ok));
}
#[test]
fn e009_obje_form_must_hang_off_the_file() {
    // A FORM under CHAN (or anywhere else) does not satisfy the FILE.
    let g = "0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @O1@ OBJE\n1 FILE a.bin\n1 CHAN\n2 DATE 1 JAN 2024\n2 FORM image/jpeg\n0 TRLR\n";
    let r = lint_str(g);
    assert!(
        r.diags
            .iter()
            .any(|d| d.code == "E009" && d.msg.contains("FILE without required FORM")),
        "{:?}",
        r.diags
    );
}
#[test]
fn e009_obje_form_binds_to_its_own_file() {
    // CodeRabbit: one FORM under the second FILE does not cover the first.
    let g = "0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @O1@ OBJE\n1 FILE a.bin\n1 FILE b.jpg\n2 FORM image/jpeg\n0 TRLR\n";
    let r = lint_str(g);
    let e9: Vec<_> = r
        .diags
        .iter()
        .filter(|d| d.code == "E009" && d.msg.contains("FILE without required FORM"))
        .collect();
    assert_eq!(e9.len(), 1, "{:?}", r.diags);
    assert_eq!(e9[0].line, 5, "the FORM-less FILE is line 5");
}
#[test]
fn e009_embedded_obje_unaffected() {
    // An OBJE structure inside INDI is not a record; no record-level E009.
    let g = "0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @I1@ INDI\n1 NAME A /B/\n1 OBJE\n2 FILE x\n3 FORM image/jpeg\n0 TRLR\n";
    assert!(!has(g, "E009"), "{:?}", codes(g));
}
#[test]
fn w306_ext_enums_are_legal_in_70() {
    // The official extensions.ged: spec type-Enum says extTag values are
    // always permitted, so _ENUMVAL, _CHILD and the list form pass silent.
    let g = "0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @I1@ INDI\n1 NAME A /B/\n1 FAMC @VOID@\n2 PEDI _ENUMVAL\n1 ASSO @I1@\n2 ROLE _CHILD\n1 RESN _PRIVATE, LOCKED\n0 @S1@ SOUR\n1 DATA\n2 EVEN DEAT, _CHILD\n0 TRLR\n";
    assert!(!has(g, "W306"), "{:?}", codes(g));
}
#[test]
fn w306_malformed_ext_values_still_flag() {
    // CodeRabbit: extTag is "_" + [A-Z0-9_]+; anything else is not an
    // extension value and must reach the enum check.
    for bad in ["_BAD-VALUE", "_BAD VALUE", "_lower"] {
        let g = format!(
            "0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @I1@ INDI\n1 NAME A /B/\n1 FAMC @VOID@\n2 PEDI {bad}\n"
        );
        assert!(has(&g, "W306"), "{bad}: {:?}", codes(&g));
    }
}
#[test]
fn w306_still_flags_wrong_spelling_in_70() {
    let g = "0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @I1@ INDI\n1 NAME A /B/\n1 FAMC @VOID@\n2 PEDI ADOPTED CHILD\n";
    assert!(has(g, "W306"));
}
#[test]
fn w306_551_keeps_flagging_custom_values() {
    // 5.5.1 has no extTag provision: a custom value stays suspicious.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 FAMC @VOID@\n2 PEDI _custom\n");
    assert!(has(&g, "W306"));
}
#[test]
fn w306_medi_checked_in_70_too() {
    // enumset-MEDI exists in 7.0; the same list applies.
    let ok = "0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @O1@ OBJE\n1 FILE f\n2 FORM image/jpeg\n3 MEDI PHOTO\n0 TRLR\n";
    assert!(!has(ok, "W306"));
    let bad = "0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @O1@ OBJE\n1 FILE f\n2 FORM image/jpeg\n3 MEDI PICTURE\n0 TRLR\n";
    assert!(has(bad, "W306"));
}
#[test]
fn w306_form_is_551_enum() {
    // TGC551 carries FORM URL / FORM PICT / FORM RTF; ged-inline.org flags
    // them against MULTIMEDIA_FORMAT, we were silent.
    let bad = wrap551("0 @I1@ INDI\n1 OBJE\n2 FORM URL\n2 FILE x\n");
    assert!(has(&bad, "W306"));
    let bad2 = wrap551("0 @O1@ OBJE\n1 FORM PICT\n");
    assert!(has(&bad2, "W306"));
    let ok = wrap551("0 @I1@ INDI\n1 OBJE\n2 FORM gif\n2 FILE x\n");
    assert!(!has(&ok, "W306"), "{:?}", codes(&ok));
}
#[test]
fn w306_form_needs_a_proven_version() {
    // Gated on proven 5.5.1 like E010 and W405: an unknown-version file
    // with a 7.0-style media type must not face the 5.5.1 registry.
    let g = "0 HEAD\n0 @I1@ INDI\n1 NAME A /B/\n1 OBJE\n2 FORM image/jpeg\n0 TRLR\n";
    assert!(!has(g, "W306"), "{:?}", codes(g));
}
#[test]
fn w306_stat_is_551_enum_per_ordinance() {
    // ged-inline.org flags SLGS STAT Child in TGC551; Cleared is fine. The
    // spec gives each ordinance its own status set (p.51-52).
    let bad = wrap551("0 @F1@ FAM\n1 SLGS\n2 STAT Child\n");
    assert!(has(&bad, "W306"));
    let ok = wrap551("0 @F1@ FAM\n1 SLGS\n2 STAT Excluded\n1 BAPL\n2 STAT Cleared\n");
    assert!(!has(&ok, "W306"), "{:?}", codes(&ok));
    // SUBMITTED belongs to every 5.5.1 set; INFANT does not belong to
    // the spouse-sealing set.
    let ok2 = wrap551("0 @F1@ FAM\n1 SLGS\n2 STAT Submitted\n");
    assert!(!has(&ok2, "W306"), "{:?}", codes(&ok2));
    let bad2 = wrap551("0 @F1@ FAM\n1 SLGS\n2 STAT Infant\n");
    assert!(has(&bad2, "W306"));
}
#[test]
fn w306_stat_551_sets_per_ordinance() {
    // Four distinct 5.5.1 sets: endowment takes CHILD but not INFANT
    // (spec errata), child sealing takes BIC but not EXCLUDED, spouse
    // sealing takes CANCELED and DNS/CAN, baptism takes INFANT/QUALIFIED.
    let ok_endl = wrap551("0 @I1@ INDI\n1 ENDL\n2 STAT Cleared\n");
    assert!(!has(&ok_endl, "W306"), "{:?}", codes(&ok_endl));
    let bad_endl = wrap551("0 @I1@ INDI\n1 ENDL\n2 STAT Infant\n");
    assert!(has(&bad_endl, "W306"), "{:?}", codes(&bad_endl));
    let ok_slgc = wrap551("0 @I1@ INDI\n1 SLGC\n2 STAT BIC\n1 FAMC @F1@\n");
    assert!(!has(&ok_slgc, "W306"), "{:?}", codes(&ok_slgc));
    let bad_slgc = wrap551("0 @I1@ INDI\n1 SLGC\n2 STAT Excluded\n");
    assert!(has(&bad_slgc, "W306"), "{:?}", codes(&bad_slgc));
    let ok_slgs = wrap551("0 @F1@ FAM\n1 SLGS\n2 STAT DNS/CAN\n");
    assert!(!has(&ok_slgs, "W306"), "{:?}", codes(&ok_slgs));
    let ok_bapl = wrap551("0 @I1@ INDI\n1 BAPL\n2 STAT Qualified\n");
    assert!(!has(&ok_bapl, "W306"), "{:?}", codes(&ok_bapl));
    let bad_bapl = wrap551("0 @I1@ INDI\n1 BAPL\n2 STAT Excluded\n");
    assert!(has(&bad_bapl, "W306"), "{:?}", codes(&bad_bapl));
}
#[test]
fn w404_bare_number_age() {
    // ged-inline.org flags AGE 76 / AGE 35 / AGE 3 months in TGC551; we
    // had no AGE grammar check at all.
    let bad = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 DEAT\n2 DATE 3 MAR 1974\n2 AGE 76\n");
    assert!(has(&bad, "W404"));
    let bad2 = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 AGE 3 months\n");
    assert!(has(&bad2, "W404"));
}
#[test]
fn w404_accepts_duration_forms() {
    let ok = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 DEAT\n2 AGE 76y\n1 BIRT\n2 AGE <42y 6m 9d\n");
    assert!(!has(&ok, "W404"), "{:?}", codes(&ok));
    let ok2 = wrap551("0 @F1@ FAM\n1 MARC\n2 HUSB\n3 AGE >42y\n2 WIFE\n3 AGE 42y 6m\n");
    assert!(!has(&ok2, "W404"), "{:?}", codes(&ok2));
}
#[test]
fn w404_551_words_and_70_difference() {
    let infant = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 DEAT\n2 AGE STILLBORN\n");
    assert!(!has(&infant, "W404"));
    // INFANT/CHILD/STILLBORN are 5.5.1 only; 7.0 dropped them.
    let g70 =
        "0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @I1@ INDI\n1 NAME A /B/\n1 DEAT\n2 AGE INFANT\n0 TRLR\n";
    assert!(has(g70, "W404"));
}
#[test]
fn w404_version_grammars() {
    // CodeRabbit: weeks are a 7.0 addition, 7.0 wants the space after a
    // bound, and no version caps the digits.
    let w551 = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 DEAT\n2 AGE 8w\n");
    assert!(has(&w551, "W404"));
    let w70 = "0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @I1@ INDI\n1 NAME A /B/\n1 DEAT\n2 AGE 8w\n0 TRLR\n";
    assert!(!has(w70, "W404"), "{:?}", codes(w70));
    let bound70 =
        "0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @I1@ INDI\n1 NAME A /B/\n1 DEAT\n2 AGE > 70y\n0 TRLR\n";
    assert!(!has(bound70, "W404"));
    let bound70_tight =
        "0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @I1@ INDI\n1 NAME A /B/\n1 DEAT\n2 AGE >70y\n0 TRLR\n";
    assert!(has(bound70_tight, "W404"));
    let bound551 = wrap551("0 @F1@ FAM\n1 MARC\n2 WIFE\n3 AGE >42y 6m\n");
    assert!(!has(&bound551, "W404"), "{:?}", codes(&bound551));
    let big70 =
        "0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @I1@ INDI\n1 NAME A /B/\n1 DEAT\n2 AGE 1000d\n0 TRLR\n";
    assert!(!has(big70, "W404"), "{:?}", codes(big70));
    let big551 = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 DEAT\n2 AGE 1000d\n");
    assert!(!has(&big551, "W404"), "{:?}", codes(&big551));
}
#[test]
fn w405_hebrew_date_needs_escape() {
    // ged-inline.org flags every bare Hebrew/French date in TGC551.
    let bad = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BURI\n2 DATE 2 TVT 5758\n");
    let d = codes(&bad);
    assert!(d.contains(&"W405".to_string()), "{:?}", d);
    let ok = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BURI\n2 DATE @#DHEBREW@ 2 TVT 5758\n");
    assert!(!has(&ok, "W405"));
}
#[test]
fn w405_french_republican_date_needs_escape() {
    let bad =
        wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BAPM\n2 DATE FROM 25 SVN 5757 TO 26 IYR 5757\n");
    assert!(has(&bad, "W405"));
    let bad2 = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BAPM\n2 DATE 11 NIVO 0006\n");
    assert!(has(&bad2, "W405"));
}
#[test]
fn w405_spares_gregorian_and_70() {
    let ok = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE BET 5 APR 1712 AND 28 SEP 1715\n");
    assert!(!has(&ok, "W405"), "{:?}", codes(&ok));
    // 7.0 names calendars inline; no escape exists.
    let g70 = "0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE BET FRENCH_R 2 _JOUR 8 AND _CALENDRIER 4 COMP 8\n0 TRLR\n";
    assert!(!has(g70, "W405"), "{:?}", codes(g70));
}
#[test]
fn w405_needs_a_proven_version() {
    // Gated on proven 5.5.1 like E010: a file whose VERS is missing
    // already reports E009 for that.
    let g = "0 HEAD\n0 @I1@ INDI\n1 NAME A /B/\n1 BURI\n2 DATE 2 TVT 5758\n0 TRLR\n";
    assert!(!has(g, "W405"), "{:?}", codes(g));
}
#[test]
fn w405_escape_per_component() {
    // CodeRabbit: an escape on the first half of a range does not cover
    // the second; each date component needs its own calendar escape.
    let mixed = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BURI\n2 DATE FROM @#DHEBREW@ 2 TVT 5758 TO 11 NIVO 0006\n",
    );
    let ds = codes(&mixed);
    assert!(
        ds.iter().any(|c| c == "W405"),
        "the bare French Republican half must flag: {:?}",
        ds
    );
    let both = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BURI\n2 DATE FROM @#DHEBREW@ 2 TVT 5758 TO @#DFRENCH R@ 11 NIVO 0006\n",
    );
    assert!(!has(&both, "W405"), "{:?}", codes(&both));
}
#[test]
fn w405_escape_must_match_the_calendar() {
    // CodeRabbit: the escape must open the component and name the month's
    // own calendar; a Hebrew escape does not exempt a French date.
    let wrong = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BURI\n2 DATE @#DHEBREW@ 11 NIVO 0006\n");
    assert!(has(&wrong, "W405"), "{:?}", codes(&wrong));
    let buried = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BURI\n2 DATE 11 NIVO @#DFRENCH R@ 0006\n");
    assert!(has(&buried, "W405"), "{:?}", codes(&buried));
}
#[test]
fn w405_int_phrase_is_free_text() {
    // CodeRabbit: the parenthesized DATE_PHRASE of an INT date is free
    // text; a month code inside it is not a calendar month.
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BURI\n2 DATE INT 1 JAN 1900 (copied from NIVO register)\n",
    );
    assert!(!has(&g, "W405"), "{:?}", codes(&g));
    let g2 = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BURI\n2 DATE 1 JAN 1900 (copied from NIVO register)\n",
    );
    assert!(!has(&g2, "W405"), "{:?}", codes(&g2));
}
#[test]
fn w404_70_units_are_lowercase_only() {
    // CodeRabbit: the 7.0 ABNF pins the units lowercase; 5.5.1 files keep
    // the lenient read.
    let g70 = "0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @I1@ INDI\n1 NAME A /B/\n1 DEAT\n2 AGE 42Y\n0 TRLR\n";
    assert!(has(g70, "W404"), "{:?}", codes(g70));
    let g551 = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 DEAT\n2 AGE 42Y\n");
    assert!(!has(&g551, "W404"), "{:?}", codes(&g551));
}
#[test]
fn w405_lowercase_tokens_still_flag() {
    // CodeRabbit: keywords and month codes compare case-insensitively; a
    // lowercase "tvt ... to ... nivo" needs the same escapes as uppercase.
    let bad = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BURI\n2 DATE from @#DHEBREW@ 2 tvt 5758 to 11 nivo 0006\n",
    );
    let ds = codes(&bad);
    assert_eq!(
        ds.iter().filter(|c| *c == "W405").count(),
        1,
        "only the bare French half: {:?}",
        ds
    );
}

#[test]
fn w307_remarriage_after_div_is_not_a_conflict() {
    // Issue 9 (remarriage1.ged): MARR 1911, DIV 1912, MARR 1914 in one FAM.
    let g = wrap551(
        "0 @F1@ FAM\n1 HUSB @I1@\n1 MARR\n2 DATE 1911\n1 DIV\n2 DATE 1912\n1 MARR\n2 DATE 1914\n0 @I1@ INDI\n1 NAME A /B/\n",
    );
    assert!(!has(&g, "W307"), "{:?}", codes(&g));
    // The DIV need not carry a date: the event alone separates the marriages.
    let g3 = wrap551("0 @F1@ FAM\n1 MARR\n2 DATE 1911\n1 DIV\n1 MARR\n2 DATE 1914\n");
    assert!(!has(&g3, "W307"));
    // Without an intervening DIV it is still a conflict.
    let g2 = wrap551("0 @F1@ FAM\n1 MARR\n2 DATE 1911\n1 MARR\n2 DATE 1914\n");
    assert!(has(&g2, "W307"));
}

#[test]
fn w307_serial_marriage_divorce_ok() {
    // MARR/DIV/MARR/DIV in one FAM is spec-legal (7.0 allows multiple
    // MARR/DIV): the DIVs must not conflict with each other either.
    let g = wrap551(
        "0 @F1@ FAM\n1 MARR\n2 DATE 1910\n1 DIV\n2 DATE 1912\n1 MARR\n2 DATE 1914\n1 DIV\n2 DATE 1920\n",
    );
    assert!(!has(&g, "W307"), "{:?}", codes(&g));
    // Two DIVs in the same marriage epoch (no MARR between) still conflict.
    let g2 = wrap551("0 @F1@ FAM\n1 MARR\n2 DATE 1910\n1 DIV\n2 DATE 1912\n1 DIV\n2 DATE 1915\n");
    assert!(has(&g2, "W307"));
}

#[test]
fn w307_repeatable_events_exempt() {
    // Issue 9 (TGC551LF): two OCCU/RESI/CENS with different dates is normal.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 OCCU Baker\n2 DATE 31 DEC 1997\n1 OCCU Miller\n2 DATE 31 DEC 1998\n");
    assert!(!has(&g, "W307"), "{:?}", codes(&g));
    let g2 = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 RESI\n2 DATE 1900\n1 RESI\n2 DATE 1910\n1 CENS\n2 DATE 1901\n1 CENS\n2 DATE 1911\n",
    );
    assert!(!has(&g2, "W307"));
    // Semantically single events remain checked.
    let g3 = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1867\n1 BIRT\n2 DATE 1870\n");
    assert!(has(&g3, "W307"));
}

#[test]
fn cr_line_endings_parse() {
    // Issue 9 (TGC551.ged): bare CR is a legal line terminator (5.5.1 s.1).
    let g = "0 HEAD\r1 GEDC\r2 VERS 5.5.1\r1 CHAR ANSEL\r0 @I1@ INDI\r1 NAME A /B/\r0 TRLR\r";
    let r = lint_bytes(g.as_bytes());
    assert_eq!(r.version, Version::V551);
    assert_eq!(r.lines, 7);
    for code in ["E002", "E101", "E009", "W102", "E001"] {
        assert!(
            !r.diags.iter().any(|d| d.code == code),
            "{}: {:?}",
            code,
            r.diags
        );
    }
    // CRLF still counts as one terminator.
    let crlf = "0 HEAD\r\n1 GEDC\r\n2 VERS 7.0\r\n0 TRLR\r\n";
    let r2 = lint_bytes(crlf.as_bytes());
    assert_eq!(r2.lines, 4);
    assert_eq!(r2.version, Version::V70);
}

#[test]
fn w306_other_phrase_child_ok() {
    // Issue 9 (maximal70.ged): PHRASE may hang under the OTHER-valued
    // structure itself (3 ROLE OTHER / 4 PHRASE), not only beside it.
    let g = format!(
        "{}0 @I1@ INDI\n1 NAME A /B/\n1 ASSO @I2@\n2 ROLE OTHER\n3 PHRASE Teacher\n0 @I2@ INDI\n1 NAME C /D/\n0 TRLR\n",
        HEAD70
    );
    assert!(
        !lint_str(&g).diags.iter().any(|d| d.code == "W306"),
        "{:?}",
        codes(&g)
    );
    // Sibling PHRASE keeps working.
    let ok = format!(
        "{}0 @I1@ INDI\n1 NAME A /B/\n1 ASSO @I2@\n2 ROLE OTHER\n2 PHRASE Teacher\n0 @I2@ INDI\n1 NAME C /D/\n0 TRLR\n",
        HEAD70
    );
    assert!(!lint_str(&ok).diags.iter().any(|d| d.code == "W306"));
    // And OTHER without any PHRASE still reports.
    let g2 = format!("{}0 @I1@ INDI\n1 NAME A /B/\n1 ASSO @I2@\n2 ROLE OTHER\n0 @I2@ INDI\n1 NAME C /D/\n0 TRLR\n", HEAD70);
    assert!(lint_str(&g2).diags.iter().any(|d| d.code == "W306"));
}

#[test]
fn w306_medi_ignored_in_70() {
    // MEDI is a 5.5.1 tag: never validated under 7.0.
    let g = format!(
        "{}0 @O1@ OBJE\n1 FILE\n2 FORM image/jpeg\n3 MEDI PHOTO\n0 TRLR\n",
        HEAD70
    );
    assert!(!has(&g, "W306"));
}

#[test]
fn w402_date_period_phrase_calendar() {
    // Unbalanced parens, bad calendar escape: all W402.
    let g2 = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE (seen on stone\n");
    assert!(has(&g2, "W402"));
    let g3 = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE @#MARS@ 1900\n");
    assert!(has(&g3, "W402"));
    let ok3 = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE @#DJULIAN@ 1900\n");
    // DJULIAN is not a registry calendar: flagged. GREGORIAN passes.
    assert!(has(&ok3, "W402"));
    let ok4 = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE @#GREGORIAN@ 1900\n");
    assert!(!has(&ok4, "W402"));
}

#[test]
fn w402_one_sided_date_period_is_valid() {
    // Issue 9 (TGC551LF BASM/ADOP): DATE_PERIOD allows each half alone
    // (5.5.1 p.43 and 7.0 DATE_PERIOD both accept one-sided FROM/TO).
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BASM\n2 DATE FROM 31 DEC 1997\n");
    assert!(!has(&g, "W402"), "{:?}", codes(&g));
    let g2 = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 ADOP Y\n2 DATE TO 31 DEC 1997\n");
    assert!(!has(&g2, "W402"), "{:?}", codes(&g2));
    let ok = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE FROM 1900 TO 1910\n");
    assert!(!has(&ok, "W402"));
}

#[test]
fn w402_name_slashes_across_conc() {
    // Issue 9 (Long26CC.ged): a surname split across CONC makes each line
    // unbalanced but the whole NAME balanced. Only the whole value counts.
    let g = wrap551("0 @I1@ INDI\n1 NAME /VeryLongSurnameThatKeeps\n2 CONC Going/\n");
    assert!(!has(&g, "W402"), "{:?}", codes(&g));
    let g2 = wrap551("0 @I1@ INDI\n1 NAME Very /Long/\n2 CONC Name\n");
    assert!(!has(&g2, "W402"));
    // CONT also continues the value.
    let g3 = wrap551("0 @I1@ INDI\n1 NAME /Surname\n2 CONT more/\n");
    assert!(!has(&g3, "W402"));
    // Genuinely odd totals across CONC still fire.
    let g4 = wrap551("0 @I1@ INDI\n1 NAME Joan /Oso\n2 CONC broken\n");
    assert!(has(&g4, "W402"));
    // Without continuation, unbalanced still fires (existing behavior).
    assert!(has(&wrap551("0 @I1@ INDI\n1 NAME Joan /Oso\n"), "W402"));
}

#[test]
fn w402_conc_under_substructure_not_absorbed() {
    // A CONC under NAME's SOUR citation continues the source line, not the
    // NAME: the run must close at the intervening substructure.
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME Joan /Garcia/\n2 SOUR @S1@\n3 PAGE married /the/ year\n4 CONC 1850 /with/ notes\n0 @S1@ SOUR\n1 TITL T\n",
    );
    assert!(!has(&g, "W402"), "{:?}", codes(&g));
    // A non-continuation line at level 2 also closes the run.
    let g2 = wrap551("0 @I1@ INDI\n1 NAME Joan /Oso\n2 SEX M\n2 CONC broken\n");
    assert!(has(&g2, "W402"));
}

#[test]
fn e002_head_first_trlr_last() {
    // TRLR must end the file; HEAD must open it.
    assert!(has(
        "0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 TRLR\n0 @I1@ INDI\n1 NAME A /B/\n",
        "E002"
    ));
    assert!(has(
        "0 @I1@ INDI\n1 NAME A /B/\n0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 TRLR\n",
        "E002"
    ));
    assert!(!has("0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 TRLR\n", "E002"));
}

#[test]
fn char_rules() {
    // 5.5.1 CHAR has 4 legal values; 7.0 drops CHAR entirely.
    let g = "0 HEAD\n1 GEDC\n2 VERS 5.5.1\n1 CHAR ANSI\n0 TRLR\n";
    assert!(has(g, "W306"));
    let ok = "0 HEAD\n1 GEDC\n2 VERS 5.5.1\n1 CHAR UTF-8\n0 TRLR\n";
    assert!(!has(ok, "W306"));
    let g70 = format!("{}1 CHAR UTF-8\n0 TRLR\n", HEAD70);
    assert!(has(&g70, "U501"));
}

#[test]
fn e008_two_birt_blocks_ok() {
    // BIRT is {0:M} (real @I131@ case): one DATE per block is legal.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1867\n1 BIRT\n2 DATE ABT 1870\n");
    assert!(!has(&g, "E008"));
}

#[test]
fn e008_event_detail_singleton() {
    // Two DATEs under one BIRT: E008.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n2 DATE 1901\n");
    assert!(has(&g, "E008"));
    let ok = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n2 PLAC Reus\n");
    assert!(!has(&ok, "E008"));
}

#[test]
fn w306_lds_stat() {
    // LDS ordinance STAT is enumerated (accepts PRE and PRE_1970).
    let g = format!(
        "{}0 @I1@ INDI\n1 NAME A /B/\n1 BAPL\n2 STAT BOGUS\n0 TRLR\n",
        HEAD70
    );
    assert!(has(&g, "W306"));
    let ok = format!(
        "{}0 @I1@ INDI\n1 NAME A /B/\n1 BAPL\n2 STAT COMPLETED\n0 TRLR\n",
        HEAD70
    );
    assert!(!has(&ok, "W306"));
    let ok2 = format!(
        "{}0 @I1@ INDI\n1 NAME A /B/\n1 BAPL\n2 STAT PRE_1970\n0 TRLR\n",
        HEAD70
    );
    assert!(!has(&ok2, "W306"));
}

#[test]
fn w307_conflicting_duplicate_events() {
    // Real @I131@ pattern: two BIRT blocks, different DATEs.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1867\n1 BIRT\n2 DATE ABT 1870\n");
    assert!(has(&g, "W307"));
    let same = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1867\n1 BIRT\n2 DATE 1867\n");
    assert!(!has(&same, "W307"));
    let single = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1867\n");
    assert!(!has(&single, "W307"));
}

#[test]
fn e009_even_fact_type_70_only() {
    // EVEN/FACT need TYPE in 7.0; 5.5.1 leaves it optional.
    let g = format!(
        "{}0 @I1@ INDI\n1 NAME A /B/\n1 EVEN\n2 DATE 1900\n0 TRLR\n",
        HEAD70
    );
    assert!(has(&g, "E009"));
    let ok = format!(
        "{}0 @I1@ INDI\n1 NAME A /B/\n1 EVEN\n2 TYPE Military service\n2 DATE 1900\n0 TRLR\n",
        HEAD70
    );
    assert!(!has(&ok, "E009"));
    let g551 = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 EVEN\n2 DATE 1900\n");
    assert!(!has(&g551, "E009"));
}

#[test]
fn e009_lds_stat_date_70_only() {
    // LDS STAT needs a DATE under 7.0.
    let g = format!(
        "{}0 @I1@ INDI\n1 NAME A /B/\n1 BAPL\n2 STAT COMPLETED\n0 TRLR\n",
        HEAD70
    );
    assert!(has(&g, "E009"));
    let ok = format!(
        "{}0 @I1@ INDI\n1 NAME A /B/\n1 BAPL\n2 STAT COMPLETED\n3 DATE 1900\n0 TRLR\n",
        HEAD70
    );
    assert!(!has(&ok, "E009"));
}

#[test]
fn w306_data_even_and_form() {
    // DATA.EVEN payload and FILE.FORM media type under 7.0.
    let g = format!(
        "{}0 @S1@ SOUR\n1 TITL T\n1 DATA\n2 EVEN BIRTHS\n0 TRLR\n",
        HEAD70
    );
    assert!(has(&g, "W306"));
    let f = format!("{}0 @O1@ OBJE\n1 FILE\n2 FORM textplain\n0 TRLR\n", HEAD70);
    assert!(has(&f, "W306"));
    let ok = format!("{}0 @O1@ OBJE\n1 FILE\n2 FORM image/jpeg\n0 TRLR\n", HEAD70);
    assert!(!has(&ok, "W306"));
}

#[test]
fn void_pointer_is_valid() {
    // @VOID@ is the 7.0 null pointer (voidptr.ged): never E201.
    let g = format!(
        "{}0 @I1@ INDI\n1 NAME A /B/\n1 SOUR @VOID@\n0 TRLR\n",
        HEAD70
    );
    assert!(!has(&g, "E201"));
}

#[test]
fn conc_illegal_in_70() {
    // CONC is a reserved tag in 7.0 (spec 1.3): E007.
    let g = format!("{}0 @I1@ INDI\n1 NAME A /B/\n2 CONC more\n0 TRLR\n", HEAD70);
    assert!(has(&g, "E007"));
    let g551 = wrap551("0 @I1@ INDI\n1 NAME A /B/\n2 CONC more\n");
    assert!(!has(&g551, "E007"));
}

#[test]
fn bet_without_and_flagged_in_551() {
    // 5.5.1 DATE_RANGE mandates BET x AND y: W402.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE BET 1900\n");
    assert!(has(&g, "W402"));
}

#[test]
fn bet_range_order() {
    // Out-of-order range: U501 info suggesting a swap.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE BET 1920 AND 1900\n");
    assert!(has(&g, "U501"));
    let ok = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE BET 1900 AND 1920\n");
    assert!(!has(&ok, "U501"));
}

#[test]
fn ansel_skips_utf8_checks() {
    // Declared ANSEL: high bytes are legal, E101 must stay silent.
    let mut data = b"0 HEAD\n1 CHAR ANSEL\n0 @I1@ INDI\n1 NAME Jos\xe9 /Oso/\n0 TRLR\n".to_vec();
    let r = lint_bytes(&data);
    assert!(
        !r.diags.iter().any(|d| d.code == "E101"),
        "ANSEL: {:?}",
        r.diags
    );
    let _ = &mut data;
}

#[test]
fn bom_silent_in_70() {
    // GEDCOM 7 recommends the BOM (spec 1.1): no W102 for it.
    let g = "\u{FEFF}0 HEAD\n1 GEDC\n2 VERS 7.0\n0 TRLR\n";
    let r = lint_bytes(g.as_bytes());
    assert!(!r.diags.iter().any(|d| d.code == "W102" && d.line == 1));
}

#[test]
fn version_detect_70_and_upgrade_rules() {
    // RELA under 5.5.1 triggers U501; SEX X is valid in 7.0 but not in 5.5.1.
    let g551 = format!("{}0 @I1@ INDI\n1 NAME A /B/\n1 ASSO @I2@\n2 RELA germà\n0 @I2@ INDI\n1 NAME C /D/\n0 TRLR\n", HEAD551);
    assert!(has(&g551, "U501"));
    let g70 = format!("{}0 @I1@ INDI\n1 NAME A /B/\n1 SEX X\n0 TRLR\n", HEAD70);
    let r70 = lint_str(&g70);
    assert_eq!(r70.version, Version::V70);
    assert!(!r70.diags.iter().any(|d| d.code == "W305"));
    let g551x = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 SEX X\n");
    assert!(has(&g551x, "W305"));
}

#[test]
fn gedcom70_minimal_clean() {
    // Own 7.0 fixture (criterion 5): gedcom.io minimal70 reduced to HEAD+SOUR+TRLR.
    let g = "0 HEAD\n1 GEDC\n2 VERS 7.0\n1 SOUR gedlint\n0 TRLR\n";
    let r = lint_str(g);
    assert_eq!(r.version, Version::V70);
    assert!(
        !r.diags.iter().any(|d| d.severity == Severity::Error),
        "errors: {:?}",
        r.diags
    );
}

#[test]
fn exit_codes_and_json() {
    let clean = wrap551("0 @I1@ INDI\n1 NAME A /B/\n");
    let r = lint_str(&clean);
    assert_eq!(r.exit_code(), 0);
    let j = r.to_json();
    assert!(j.contains("\"version\":\"5.5.1\""));
    let warn = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 SEX Q\n");
    assert_eq!(lint_str(&warn).exit_code(), 1);
    let err = "0 @I1@ INDI\n".to_string();
    assert_eq!(lint_str(&err).exit_code(), 2);
}

#[test]
fn severity_filter() {
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 SEX Q\n");
    let r = lint_str(&g);
    assert!(r.filtered(Severity::Error).is_empty());
    assert!(!r.filtered(Severity::Warning).is_empty());
}

// ---------------------------------------------------------------------------
// Byte spans and the ruleset axis (issue 18, RFC 014 section 1).
// ---------------------------------------------------------------------------

/// Exactly what a viewer highlights: the raw line's bytes sliced at
/// `col..col + len`, then decoded. Panics if the span is not on char
/// boundaries, which is the point of the assertion.
fn span_of<'a>(src: &'a str, d: &Diag) -> &'a str {
    let raw = src.lines().nth(d.line - 1).expect("diagnostic line exists");
    let (col, len) = (d.col as usize, d.len as usize);
    // Byte slice then decode, exactly what the JS side does with TextDecoder.
    let bytes: &[u8] = raw.as_bytes();
    std::str::from_utf8(&bytes[col..col + len]).expect("span is valid UTF-8")
}

fn only(src: &str, code: &str) -> Diag {
    let r = lint_str(src);
    let mut hits = r.diags.into_iter().filter(|d| d.code == code);
    let d = hits
        .next()
        .unwrap_or_else(|| panic!("no {} in {:?}", code, lint_str(src).diags));
    assert!(hits.next().is_none(), "expected a single {}", code);
    d
}

#[test]
fn spanless_diags_default_to_core_and_no_span() {
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 FAMC @F9@\n");
    let d = only(&g, "E201");
    assert_eq!(d.ruleset, "core");
    assert_eq!(
        (d.col, d.len),
        (0, 0),
        "len 0 means: highlight the whole line"
    );
}

#[test]
fn e004_span_covers_the_xref_token() {
    let g = wrap551("0 @I1 INDI\n1 NAME A /B/\n");
    let d = only(&g, "E004");
    // "0 @I1 INDI": the token starts at byte 2 and is 3 bytes long.
    assert_eq!((d.col, d.len), (2, 3));
    assert_eq!(span_of(&g, &d), "@I1");
}

#[test]
fn w401_span_is_byte_based_not_char_based() {
    // Multi-byte UTF-8 before the span: "Lòria" is 6 bytes but 5 chars, so a
    // char offset would point one byte short of the URL.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 PLAC Lòria https://example.com/x\n");
    let d = only(&g, "W401");
    let raw = g.lines().nth(d.line - 1).unwrap();
    assert_eq!((d.col, d.len), (14, 21));
    assert_eq!(
        raw.chars().take_while(|c| *c != 'h').count(),
        13,
        "the char offset differs"
    );
    assert_eq!(span_of(&g, &d), "https://example.com/x");
}

#[test]
fn w401_record_level_span_covers_the_url() {
    // The level-1 entry point (PLAC directly under the record), whose message
    // differs from the nested one.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 PLAC Lòria http://example.com\n");
    let d = only(&g, "W401");
    assert!(d.msg.contains("move it to NOTE"), "{}", d.msg);
    assert_eq!(span_of(&g, &d), "http://example.com");
}

#[test]
fn w401_span_runs_to_the_end_of_the_line() {
    // No whitespace after the URL: the span ends at the end of the line.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 PLAC https://example.com/x\n");
    let d = only(&g, "W401");
    assert_eq!((d.col, d.len), (7, 21));
    assert_eq!(span_of(&g, &d), "https://example.com/x");
}

#[test]
fn e101_span_covers_the_orphan_continuation_bytes() {
    // Same MyHeritage bug as e101_conc_split_fix: "é" (C3 A9) cut in half, so
    // the A9 tail opens the CONC line. "2 CONC " is 7 bytes.
    let mut data = Vec::new();
    data.extend_from_slice("0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 @I1@ INDI\n1 NAME Jos".as_bytes());
    data.push(0xC3);
    data.extend_from_slice("\n2 CONC ".as_bytes());
    data.push(0xA9);
    data.extend_from_slice(" /Oso/\n0 TRLR\n".as_bytes());
    let r = lint_bytes(&data);
    let d = r.diags.iter().find(|d| d.code == "E101").expect("E101");
    assert_eq!(d.line, 6);
    assert_eq!((d.col, d.len), (7, 1));
    let raw: &[u8] = data.split(|&b| b == b'\n').nth(d.line - 1).unwrap();
    assert_eq!(&raw[d.col as usize..(d.col + d.len) as usize], &[0xA9]);
}

#[test]
fn e101_whole_file_diag_has_no_span() {
    // Invalid UTF-8 that is not a CONC split: reported against the file
    // (line 0), where a per-line span would be meaningless.
    let mut data = Vec::new();
    data.extend_from_slice(
        "0 HEAD\n1 GEDC\n2 VERS 5.5.1\n1 CHAR UTF-8\n0 @I1@ INDI\n1 NAME A".as_bytes(),
    );
    data.push(0xFF);
    data.extend_from_slice("\n0 TRLR\n".as_bytes());
    let r = lint_bytes(&data);
    let d = r.diags.iter().find(|d| d.code == "E101").expect("E101");
    assert_eq!(d.line, 0);
    assert_eq!((d.col, d.len), (0, 0));
}

#[test]
fn json_carries_the_additive_span_keys() {
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 PLAC Lòria https://example.com/x\n");
    let j = lint_str(&g).to_json();
    assert!(j.contains("\"ruleset\":\"core\""), "{}", j);
    assert!(j.contains("\"col\":14,\"len\":21"), "{}", j);
    // The keys gh-report.js reads keep their name, type and meaning.
    assert!(j.contains("\"code\":\"W401\""), "{}", j);
    assert!(j.contains("\"category\":\"style\""), "{}", j);
    assert!(j.contains("\"severity\":\"WARN\""), "{}", j);
}

/// The bytes a consumer really has: the on-disk line, sliced at the span.
/// Nothing is stripped first, so a BOM counts as 3 bytes of line 1.
fn on_disk_span<'a>(data: &'a [u8], d: &Diag) -> &'a [u8] {
    let line = data
        .split(|&b| b == b'\n')
        .nth(d.line - 1)
        .expect("diagnostic line exists");
    &line[d.col as usize..(d.col + d.len) as usize]
}

#[test]
fn e004_span_is_relative_to_the_on_disk_line_with_a_bom() {
    // GEDCOM 7 recommends a BOM. The parser strips it, the file still has it,
    // and col must address the file: the xref starts at byte 5, not byte 2.
    let mut data = vec![0xEF, 0xBB, 0xBF];
    data.extend_from_slice(b"0 @I1 INDI\n1 NAME A /B/\n0 TRLR\n");
    let r = lint_bytes(&data);
    let d = r.diags.iter().find(|d| d.code == "E004").expect("E004");
    assert_eq!((d.line, d.col, d.len), (1, 5, 3));
    assert_eq!(std::str::from_utf8(on_disk_span(&data, d)).unwrap(), "@I1");
}

#[test]
fn w401_span_is_relative_to_the_on_disk_line_with_a_bom() {
    let mut data = vec![0xEF, 0xBB, 0xBF];
    data.extend_from_slice(b"2 PLAC http://example.com\n");
    let r = lint_bytes(&data);
    let d = r.diags.iter().find(|d| d.code == "W401").expect("W401");
    assert_eq!((d.line, d.col), (1, 10));
    assert_eq!(
        std::str::from_utf8(on_disk_span(&data, d)).unwrap(),
        "http://example.com"
    );
}

#[test]
fn spans_share_one_byte_base_across_rule_families() {
    // E004 comes from the line pass (BOM stripped internally), E101 from the
    // byte pass (BOM never stripped). Both must address the same bytes.
    let mut data = vec![0xEF, 0xBB, 0xBF];
    data.extend_from_slice("0 @I1 INDI\n1 NAME Jos".as_bytes());
    data.push(0xC3);
    data.extend_from_slice("\n2 CONC ".as_bytes());
    data.push(0xA9);
    data.extend_from_slice(" /Oso/\n0 TRLR\n".as_bytes());
    let r = lint_bytes(&data);
    let e004 = r.diags.iter().find(|d| d.code == "E004").expect("E004");
    let e101 = r.diags.iter().find(|d| d.code == "E101").expect("E101");
    assert_eq!(
        std::str::from_utf8(on_disk_span(&data, e004)).unwrap(),
        "@I1"
    );
    assert_eq!(
        (e101.line, e101.col, e101.len),
        (3, 7, 1),
        "line 3 has no BOM, so no base"
    );
    assert_eq!(on_disk_span(&data, e101), &[0xA9]);
}

#[test]
fn w401_span_skips_a_decoy_http_substring() {
    // "chttpx" contains "http" but does not start a token: the span belongs to
    // the real URL 12 bytes further along.
    let g =
        wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 PLAC Lòria chttpx http://example.com/x\n");
    let d = only(&g, "W401");
    assert_eq!(span_of(&g, &d), "http://example.com/x");
}

#[test]
fn w401_without_a_url_token_has_no_span() {
    // The rule fires on a bare "http" substring, so a value can trip it with
    // no URL in it at all. Then there is nothing to point at: len 0.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 PLAC Reus chttpx\n");
    let d = only(&g, "W401");
    assert_eq!((d.col, d.len), (0, 0));
}

#[test]
fn diag_line_and_edit_lines_use_the_same_numbering() {
    // Cross-check with the structured fixes of #19: a span addresses bytes
    // inside a line, an Edit addresses a range of lines, and both count lines
    // the same way (1-based, after line-ending normalization). If these two
    // ever disagreed, a viewer could not put a finding and its repair on the
    // same row. Same E101 CONC split as the span test above.
    let mut data = Vec::new();
    data.extend_from_slice("0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 @I1@ INDI\n1 NAME Jos".as_bytes());
    data.push(0xC3);
    data.extend_from_slice("\n2 CONC ".as_bytes());
    data.push(0xA9);
    data.extend_from_slice(" /Oso/\n0 TRLR\n".as_bytes());
    let d = lint_bytes(&data)
        .diags
        .into_iter()
        .find(|d| d.code == "E101")
        .expect("E101");
    let e = compute_edits(&data)
        .into_iter()
        .find(|e| e.code == "E101")
        .expect("E101 edit");
    // The diagnostic points at the CONC line; the repair replaces the pair.
    assert_eq!(d.line, 6);
    assert_eq!(e.lines, (5, 6));
    assert!(
        e.lines.0 <= d.line && d.line <= e.lines.1,
        "diag line inside the edit range: {:?}",
        e.lines
    );
}

#[test]
fn in_ruleset_moves_a_diag_out_of_core() {
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 FAMC @F9@\n");
    let d = only(&g, "E201").in_ruleset("hygiene");
    assert_eq!(d.ruleset, "hygiene");
    assert_eq!(d.code, "E201", "only the ruleset changes");
}

// ---------------------------------------------------------------------------
// Determinism and real lines for the graph rules (issue 30).
// ---------------------------------------------------------------------------

/// Fixture that triggers W202 (both directions, twice each), W302 (two
/// pairs), W303 (young father, old mother) and W304. Several occurrences
/// per rule are what makes HashMap iteration order observable.
fn graph_rules_fixture() -> String {
    wrap551(
        // Two W302 pairs.
        "0 @I1@ INDI\n1 NAME Joan /Oso/\n1 BIRT\n2 DATE 1861\n\
         0 @I2@ INDI\n1 NAME Joan /Oso/\n1 BIRT\n2 DATE 1862\n\
         0 @I3@ INDI\n1 NAME Anna /Puig/\n1 BIRT\n2 DATE 1900\n\
         0 @I4@ INDI\n1 NAME Anna /Puig/\n1 BIRT\n2 DATE 1901\n\
         \
         0 @I5@ INDI\n1 NAME Father /Vell/\n1 BIRT\n2 DATE 1990\n\
         0 @I6@ INDI\n1 NAME Mother /Vell/\n1 BIRT\n2 DATE 1930\n\
         0 @I7@ INDI\n1 NAME Child /Vell/\n1 BIRT\n2 DATE 1995\n1 FAMC @F3@\n\
         0 @F3@ FAM\n1 HUSB @I5@\n1 WIFE @I6@\n1 CHIL @I7@\n1 MARR\n2 DATE 1999\n\
         \
         0 @I8@ INDI\n1 NAME One /A/\n1 FAMC @F1@\n\
         0 @I9@ INDI\n1 NAME Two /A/\n1 FAMC @F2@\n\
         0 @F1@ FAM\n1 HUSB @I1@\n\
         0 @F2@ FAM\n1 HUSB @I2@\n\
         \
         0 @F4@ FAM\n1 CHIL @I10@\n\
         0 @F5@ FAM\n1 CHIL @I11@\n\
         0 @I10@ INDI\n1 NAME Ten /B/\n\
         0 @I11@ INDI\n1 NAME Eleven /B/\n",
    )
}

#[test]
fn graph_rules_fire_all_four() {
    let r = lint_str(&graph_rules_fixture());
    for code in ["W202", "W302", "W303", "W304"] {
        assert!(
            r.diags.iter().any(|d| d.code == code),
            "{} missing: {:?}",
            code,
            r.diags
        );
    }
}

#[test]
fn graph_rules_report_real_lines_not_zero() {
    // Issue 30: every graph-rule diagnostic must point at a meaningful line.
    let r = lint_str(&graph_rules_fixture());
    for code in ["W202", "W302", "W303", "W304"] {
        assert!(
            r.diags
                .iter()
                .filter(|d| d.code == code)
                .all(|d| d.line > 0),
            "{} still reports at line 0: {:?}",
            code,
            r.diags
                .iter()
                .filter(|d| d.code == code)
                .collect::<Vec<_>>()
        );
    }
    // Spot checks on the fixture's known lines (HEAD551 is 4 lines):
    // @I2@'s record opens on line 9 (W302 reports the second record)...
    let w302 = only(
        &wrap551("0 @I1@ INDI\n1 NAME Joan /Oso/\n1 BIRT\n2 DATE 1861\n0 @I2@ INDI\n1 NAME Joan /Oso/\n1 BIRT\n2 DATE 1862\n"),
        "W302",
    );
    assert_eq!(
        w302.line, 9,
        "W302 points at the second duplicate's record line"
    );
    assert_eq!(
        w302.msg, "possible duplicate: @I1@ (b. 1861) vs @I2@ (b. 1862)",
        "pair order is deterministic"
    );
}

#[test]
fn w303_w304_point_at_the_child_record() {
    // Same shape as the w303/w304 fixtures above: @I3@ (the child) opens on
    // line 13 after the 4-line header.
    let base = |marr: &str| {
        wrap551(&format!(
            "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n\
             0 @I2@ INDI\n1 NAME C /D/\n1 BIRT\n2 DATE 1902\n\
             0 @I3@ INDI\n1 NAME E /F/\n1 BIRT\n2 DATE 1910\n1 FAMC @F1@\n\
             0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 CHIL @I3@\n{}",
            marr
        ))
    };
    let g303 = base("");
    let r303 = lint_str(&g303);
    for d in r303.diags.iter().filter(|d| d.code == "W303") {
        assert_eq!(
            d.line, 13,
            "W303 points at the child's record line: {:?}",
            d
        );
    }
    let g304 = base("1 MARR\n2 DATE 1920\n");
    let d304 = only(&g304, "W304");
    assert_eq!(
        d304.line, 13,
        "W304 points at the child's record line: {:?}",
        d304
    );
}

#[test]
fn graph_rules_order_is_identical_across_threads() {
    // The real assertion behind "run it twice": RandomState is re-seeded per
    // thread just like per process, so identical output across 8 independent
    // threads means the order no longer depends on HashMap iteration.
    let g = std::sync::Arc::new(graph_rules_fixture());
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let g = g.clone();
            std::thread::spawn(move || {
                let r = lint_str(&g);
                r.diags
                    .iter()
                    .map(|d| {
                        format!(
                            "{} {} {} {}",
                            d.severity.tag().trim(),
                            d.code,
                            d.line,
                            d.msg
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
        })
        .collect();
    let outs: Vec<String> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    for o in &outs {
        assert!(*o == outs[0], "graph-rule output differs between threads");
    }
}

// ---------------------------------------------------------------------------
// Grouped output (issue 20 / RFC 014 section 7).
// ---------------------------------------------------------------------------

use gedlint::Report;

#[test]
fn grouped_collapses_by_code_severity_then_count() {
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 SEX Q\n1 _UPD X\n1 _UPD Y\n");
    let r = lint_str(&g);
    let groups = r.grouped();
    let u502 = groups
        .iter()
        .find(|g| g.code == "U502")
        .expect("U502 group");
    assert_eq!(
        (u502.count, u502.severity, u502.line),
        (2, Severity::Info, 8),
        "first line of the run"
    );
    assert_eq!(
        u502.example,
        "vendor tag _UPD: kept as an undocumented extension in 7.0 (add a SCHMA TAG definition)"
    );
    // Severity descending: the W305 group sorts before the U502 group.
    let w305 = groups
        .iter()
        .find(|g| g.code == "W305")
        .expect("W305 group");
    assert_eq!((w305.count, w305.severity), (1, Severity::Warning));
    assert!(
        groups.iter().position(|g| g.code == "W305").unwrap()
            < groups.iter().position(|g| g.code == "U502").unwrap()
    );
}

#[test]
fn grouped_takes_the_worst_severity_of_a_code() {
    // W306 both warns (bad RESN value) and informs (OTHER without PHRASE).
    let g = format!(
        "{}0 @I1@ INDI\n1 NAME A /B/\n1 RESN BOGUS\n1 ASSO @I2@\n2 ROLE OTHER\n0 @I2@ INDI\n1 NAME C /D/\n0 TRLR\n",
        HEAD70
    );
    let r = lint_str(&g);
    let w306 = r
        .grouped()
        .into_iter()
        .find(|g| g.code == "W306")
        .expect("W306 group");
    assert_eq!(
        (w306.count, w306.severity),
        (2, Severity::Warning),
        "worst severity wins"
    );
}

#[test]
fn group_diags_over_a_filtered_slice() {
    // The CLI groups the severity-filtered subset, not the whole report.
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 SEX Q\n1 _UPD X\n");
    let r = lint_str(&g);
    let warnings: Vec<&Diag> = r.filtered(Severity::Warning);
    let groups = Report::group_diags(&warnings);
    assert_eq!(
        groups.len(),
        1,
        "only W305 survives the filter: {:?}",
        groups
    );
    assert_eq!(groups[0].code, "W305");
    assert_eq!(r.grouped().len(), 2, "unfiltered keeps both");
}

#[test]
fn json_carries_the_engine_groups() {
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 SEX Q\n1 _UPD X\n1 _UPD Y\n");
    let j = lint_str(&g).to_json();
    assert!(
        j.contains("\"groups\":[{\"code\":\"W305\",\"category\":\"suspicious\",\"severity\":\"WARN\",\"count\":1,"),
        "{}",
        j
    );
    assert!(
        j.contains("\"code\":\"U502\",\"category\":\"upgrade\",\"severity\":\"INFO\",\"count\":2,\"line\":8,\"example\":\"vendor tag _UPD"),
        "{}",
        j
    );
}

#[test]
fn w601_no_comma_in_surname() {
    // Assert exactly two tokens inside the surname slashes!
    let g2 = wrap551("0 @I1@ INDI\n1 NAME A /Cognom1, Cognom2/\n");
    assert!(has_with(&g2, "W601", "hispanic-naming"));
    let ok = wrap551("0 @I1@ INDI\n1 NAME A /Cognom1 Cognom2/\n");
    assert!(!has_with(&ok, "W601", "hispanic-naming"));
}

#[test]
fn w601_fires_on_surn_subtag_alone() {
    // The defect lives ONLY in the structured subtag; the NAME value is clean.
    let g = wrap551("0 @I1@ INDI\n1 NAME Maria /Montpeo Osso/\n2 SURN Montpeo, Osso\n");
    assert!(has_with(&g, "W601", "hispanic-naming"));
    let ok = wrap551("0 @I1@ INDI\n1 NAME Maria /Montpeo Osso/\n2 SURN Montpeo Osso\n");
    assert!(!has_with(&ok, "W601", "hispanic-naming"));
}

#[test]
fn w601_name_and_surn_defect_is_one_diagnostic() {
    // Same defect in both places: one defect, one diagnostic (why says so).
    let g = wrap551("0 @I1@ INDI\n1 NAME Maria /Montpeo, Osso/\n2 SURN Montpeo, Osso\n");
    let n = codes_with(&g, "hispanic-naming")
        .iter()
        .filter(|c| c.as_str() == "W601")
        .count();
    assert_eq!(
        n,
        1,
        "exactly one W601 per record: {:?}",
        codes_with(&g, "hispanic-naming")
    );
}

#[test]
fn w601_repair_ignores_three_tokens() {
    let cfg = fix_cfg(&["hispanic-naming"]);
    let data = b"0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 @I1@ INDI\n1 NAME A /Cognom1, Cognom2, Cognom3/\n0 TRLR\n".to_vec();
    let (_fixed, applied) = fix_bytes_with(&data, &FixSelection::default(), &cfg);
    assert!(!applied.iter().any(|a| a.contains("W601")), "{:?}", applied);

    // Repair works for exactly two tokens
    let data2 = b"0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 @I1@ INDI\n1 NAME A /Cognom1, Cognom2/\n0 TRLR\n"
        .to_vec();
    let (fixed2, applied2) = fix_bytes_with(&data2, &FixSelection::default(), &cfg);
    assert!(applied2.iter().any(|a| a.contains("W601")));
    assert!(String::from_utf8_lossy(&fixed2).contains("/Cognom1 Cognom2/"));
}

#[test]
fn w601_repair_covers_surn_same_conservative_shape() {
    let cfg = fix_cfg(&["hispanic-naming"]);
    // Two tokens in 2 SURN: safe repair.
    let data = b"0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 @I1@ INDI\n1 NAME Maria /Montpeo Osso/\n2 SURN Montpeo, Osso\n0 TRLR\n".to_vec();
    let (fixed, applied) = fix_bytes_with(&data, &FixSelection::default(), &cfg);
    assert!(applied.iter().any(|a| a.contains("W601")));
    assert!(String::from_utf8_lossy(&fixed).contains("2 SURN Montpeo Osso"));

    // Three tokens in 2 SURN: reported by the rule, never repaired.
    let data3 =
        b"0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 @I1@ INDI\n1 NAME A /B/\n2 SURN Un, Dos, Tres\n0 TRLR\n"
            .to_vec();
    let (_f3, applied3) = fix_bytes_with(&data3, &FixSelection::default(), &cfg);
    assert!(!applied3.iter().any(|a| a.contains("W601")));

    // A NOTE value that contains the tag text is not mistaken for the line.
    let note = b"0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 @I1@ INDI\n1 NAME A /B/\n1 NOTE his SURN was Un, Dos\n0 TRLR\n".to_vec();
    let (f2, applied2) = fix_bytes_with(&note, &FixSelection::default(), &cfg);
    assert!(!applied2.iter().any(|a| a.contains("W601")));
    assert!(String::from_utf8_lossy(&f2).contains("NOTE his SURN was Un, Dos"));

    // A SURN under some other level-1 tag (here _MARNM) is out of scope:
    // the diagnostic does not fire there, so neither may the repair. Both
    // rulesets on and --unsafe, so the only thing that can stop the repair
    // is the scope guard itself.
    let stray = b"0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 @I1@ INDI\n1 NAME A /Prat/\n1 _MARNM Un, Dos\n2 SURN Un, Dos\n0 TRLR\n".to_vec();
    let sel = FixSelection {
        allow_unsafe: true,
        ..Default::default()
    };
    let (f3, applied3) = fix_bytes_with(&stray, &sel, &fix_cfg(&["hispanic-naming", "hygiene"]));
    assert!(!applied3
        .iter()
        .any(|a| a.contains("W601") || a.contains("W702")));
    assert!(String::from_utf8_lossy(&f3).contains("2 SURN Un, Dos"));
}

#[test]
fn w602_no_married_name() {
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n2 _MARNM C\n");
    assert!(has_with(&g, "W602", "hispanic-naming"));

    // W602 produces no edit, even with the ruleset enabled: deleting the
    // tag would destroy data, so there is nothing to select.
    let data =
        b"0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 @I1@ INDI\n1 NAME A /B/\n2 _MARNM C\n0 TRLR\n".to_vec();
    let edits = compute_edits_with(&data, &fix_cfg(&["hispanic-naming"]));
    assert!(!edits.iter().any(|e| e.code == "W602"));
}

#[test]
fn w603_no_abbreviated_given_name() {
    let g = wrap551("0 @I1@ INDI\n1 NAME Fco. /Perez/\n");
    assert!(has_with(&g, "W603", "hispanic-naming"));
}

#[test]
fn w603_fires_on_givn_subtag_alone() {
    // The abbreviation lives ONLY in 2 GIVN; the NAME value is clean.
    let g = wrap551("0 @I1@ INDI\n1 NAME Fco /Perez/\n2 GIVN Fco.\n");
    assert!(has_with(&g, "W603", "hispanic-naming"));
    let ok = wrap551("0 @I1@ INDI\n1 NAME Fco /Perez/\n2 GIVN Francesc\n");
    assert!(!has_with(&ok, "W603", "hispanic-naming"));

    // Same abbreviation in NAME and GIVN: one diagnostic.
    let both = wrap551("0 @I1@ INDI\n1 NAME Fco. /Perez/\n2 GIVN Fco.\n");
    let n = codes_with(&both, "hispanic-naming")
        .iter()
        .filter(|c| c.as_str() == "W603")
        .count();
    assert_eq!(n, 1);
}

#[test]
fn w701_polluted_name() {
    let g = wrap551("0 @I1@ INDI\n1 NAME Joan (b. 1850) /Perez/\n");
    assert!(has_with(&g, "W701", "hygiene"));
    let g2 = wrap551("0 @I1@ INDI\n1 NAME Joan /Perez (twin)/\n");
    assert!(has_with(&g2, "W701", "hygiene"));

    // legitimate names it must not flag, including Catalan house name
    let ok = wrap551("0 @I1@ INDI\n1 NAME Joan /Perez (cal Ferrer)/\n");
    assert!(!has_with(&ok, "W701", "hygiene"));
    let ok2 = wrap551("0 @I1@ INDI\n1 NAME Joan /Perez (can X)/\n");
    assert!(!has_with(&ok2, "W701", "hygiene"));
    let ok3 = wrap551("0 @I1@ INDI\n1 NAME Joan /Perez (Mas Y)/\n");
    assert!(!has_with(&ok3, "W701", "hygiene"));
}

#[test]
fn w701_fires_on_surn_subtag_alone() {
    // The pollution lives ONLY in 2 SURN; the NAME value is clean.
    let g = wrap551("0 @I1@ INDI\n1 NAME Pere /Valles/\n2 SURN Valles (moliner)\n");
    assert!(has_with(&g, "W701", "hygiene"));
    let ok = wrap551("0 @I1@ INDI\n1 NAME Pere /Valles/\n2 SURN Valles\n");
    assert!(!has_with(&ok, "W701", "hygiene"));

    // Same pollution in NAME and SURN: one diagnostic.
    let both = wrap551("0 @I1@ INDI\n1 NAME Pere /Valles (moliner)/\n2 SURN Valles (moliner)\n");
    let n = codes_with(&both, "hygiene")
        .iter()
        .filter(|c| c.as_str() == "W701")
        .count();
    assert_eq!(n, 1);
}

#[test]
fn w702_all_caps_name() {
    let g = wrap551("0 @I1@ INDI\n1 NAME Joan /PEREZ/\n");
    assert!(has_with(&g, "W702", "hygiene"));
    let ok = wrap551("0 @I1@ INDI\n1 NAME Joan /Perez/\n");
    assert!(!has_with(&ok, "W702", "hygiene"));
}

#[test]
fn w702_fires_on_surn_subtag_alone() {
    // The all-caps surname lives ONLY in 2 SURN; the NAME value is clean.
    let g = wrap551("0 @I1@ INDI\n1 NAME Anna /Puig/\n2 SURN PUIG SOLE\n");
    assert!(has_with(&g, "W702", "hygiene"));
    let ok = wrap551("0 @I1@ INDI\n1 NAME Anna /Puig/\n2 SURN Puig Sole\n");
    assert!(!has_with(&ok, "W702", "hygiene"));

    // All-caps in both NAME slot and SURN: one diagnostic.
    let both = wrap551("0 @I1@ INDI\n1 NAME Anna /PUIG SOLE/\n2 SURN PUIG SOLE\n");
    let n = codes_with(&both, "hygiene")
        .iter()
        .filter(|c| c.as_str() == "W702")
        .count();
    assert_eq!(n, 1);
}

#[test]
fn w702_surn_repair_is_maybe_incorrect_only() {
    let cfg = fix_cfg(&["hygiene"]);
    // With the ruleset enabled, a bare --fix (Safe only) must still not
    // touch the SURN value: this is the applicability gate, not the config
    // one, doing the refusing.
    let data = b"0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 @I1@ INDI\n1 NAME Anna /Puig/\n2 SURN PUIG SOLE\n0 TRLR\n".to_vec();
    let (f1, applied) = fix_bytes_with(&data, &FixSelection::default(), &cfg);
    assert!(!applied.iter().any(|a| a.contains("W702")));
    assert!(String::from_utf8_lossy(&f1).contains("2 SURN PUIG SOLE"));

    // --unsafe reaches it under the same config.
    let sel = FixSelection {
        allow_unsafe: true,
        ..Default::default()
    };
    let (fixed, applied2) = fix_bytes_with(&data, &sel, &cfg);
    assert!(applied2.iter().any(|a| a.contains("W702")));
    assert!(String::from_utf8_lossy(&fixed).contains("2 SURN Puig Sole"));
}

#[test]
fn w703_malformed_place() {
    let g = wrap551("0 @I1@ INDI\n1 BIRT\n2 PLAC Alcover, , Tarragona\n");
    assert!(has_with(&g, "W703", "hygiene"));
    let g2 = wrap551("0 @I1@ INDI\n1 BIRT\n2 PLAC Alcover,,Tarragona\n");
    assert!(has_with(&g2, "W703", "hygiene"));

    // No W703 double-reporting on URL (W401 already reports it)
    let url = wrap551("0 @I1@ INDI\n1 BIRT\n2 PLAC Reus https://example.com/x\n");
    assert!(has(&url, "W401"));
    assert!(!has_with(&url, "W703", "hygiene"));

    // Doubled commas repair is Safe, and applies once hygiene is enabled
    let data =
        b"0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 @I1@ INDI\n1 BIRT\n2 PLAC Alcover, , Tarragona\n0 TRLR\n"
            .to_vec();
    let (fixed, applied) = fix_bytes_with(&data, &FixSelection::default(), &fix_cfg(&["hygiene"]));
    assert!(applied.iter().any(|a| a.contains("W703")));
    assert!(String::from_utf8_lossy(&fixed).contains("PLAC Alcover, Tarragona"));
}

#[test]
fn hispanic_naming_rules_are_off_by_default() {
    let g = wrap551("0 @I1@ INDI\n1 NAME Fco. /A, B/\n2 GIVN Fco.\n2 SURN A, B\n2 _MARNM C\n");
    assert!(!has(&g, "W601"));
    assert!(!has(&g, "W602"));
    assert!(!has(&g, "W603"));
}

#[test]
fn hygiene_rules_are_off_by_default() {
    let g = wrap551("0 @I1@ INDI\n1 NAME A (1) /B/\n2 SURN B (2)\n0 @I2@ INDI\n1 NAME A /CAPS/\n2 SURN CAPS\n1 BIRT\n2 PLAC X, , Y\n");
    assert!(!has(&g, "W701"));
    assert!(!has(&g, "W702"));
    assert!(!has(&g, "W703"));
    assert!(!has(&g, "W713"));
}

#[test]
fn w308_child_after_mother_death() {
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME Pare /X/\n1 BIRT\n2 DATE 1900\n1 DEAT\n2 DATE 1950\n\
         0 @I2@ INDI\n1 NAME Mare /Y/\n1 BIRT\n2 DATE 1900\n1 DEAT\n2 DATE 1940\n\
         0 @I3@ INDI\n1 NAME Fill /Z/\n1 BIRT\n2 DATE 1945\n1 FAMC @F1@\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 CHIL @I3@\n",
    );
    assert!(has(&g, "W308"));
}

#[test]
fn w308_father_gets_one_gestation_year() {
    // Father died 1944, child born 1945: allowed posthumous birth.
    let ok = wrap551(
        "0 @I1@ INDI\n1 NAME Pare /X/\n1 BIRT\n2 DATE 1900\n1 DEAT\n2 DATE 1944\n\
         0 @I2@ INDI\n1 NAME Mare /Y/\n1 BIRT\n2 DATE 1900\n\
         0 @I3@ INDI\n1 NAME Fill /Z/\n1 BIRT\n2 DATE 1945\n1 FAMC @F1@\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 CHIL @I3@\n",
    );
    assert!(!has(&ok, "W308"));
    // Two years after: no longer gestation.
    let bad = wrap551(
        "0 @I1@ INDI\n1 NAME Pare /X/\n1 BIRT\n2 DATE 1900\n1 DEAT\n2 DATE 1943\n\
         0 @I2@ INDI\n1 NAME Mare /Y/\n1 BIRT\n2 DATE 1900\n\
         0 @I3@ INDI\n1 NAME Fill /Z/\n1 BIRT\n2 DATE 1945\n1 FAMC @F1@\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 CHIL @I3@\n",
    );
    assert!(has(&bad, "W308"));
}

#[test]
fn w308_suppressed_by_bef_and_aft() {
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME Pare /X/\n1 BIRT\n2 DATE 1900\n\
         0 @I2@ INDI\n1 NAME Mare /Y/\n1 BIRT\n2 DATE 1900\n1 DEAT\n2 DATE AFT 1940\n\
         0 @I3@ INDI\n1 NAME Fill /Z/\n1 BIRT\n2 DATE 1945\n1 FAMC @F1@\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 CHIL @I3@\n",
    );
    assert!(!has(&g, "W308"), "{:?}", codes(&g));
    let g2 = wrap551(
        "0 @I1@ INDI\n1 NAME Pare /X/\n1 BIRT\n2 DATE 1900\n\
         0 @I2@ INDI\n1 NAME Mare /Y/\n1 BIRT\n2 DATE 1900\n1 DEAT\n2 DATE 1940\n\
         0 @I3@ INDI\n1 NAME Fill /Z/\n1 BIRT\n2 DATE BEF 1945\n1 FAMC @F1@\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 CHIL @I3@\n",
    );
    assert!(!has(&g2, "W308"), "{:?}", codes(&g2));
}

#[test]
fn w308_reports_at_child_record_line() {
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME Pare /X/\n1 BIRT\n2 DATE 1900\n\
         0 @I2@ INDI\n1 NAME Mare /Y/\n1 BIRT\n2 DATE 1900\n1 DEAT\n2 DATE 1940\n\
         0 @I3@ INDI\n1 NAME Fill /Z/\n1 BIRT\n2 DATE 1945\n1 FAMC @F1@\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 CHIL @I3@\n",
    );
    let d = only(&g, "W308");
    let child_line = g.lines().position(|l| l == "0 @I3@ INDI").unwrap() + 1;
    assert_eq!(d.line, child_line, "{:?}", d);
}

#[test]
fn w308_ignores_nested_citation_dates() {
    // Reproduction from issue #72: nested SOUR.DATA.DATE is citation recording/access
    // metadata, not the event date. Must not poison the child's birth date to trigger W308.
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME Pare /Test/\n1 SEX M\n1 DEAT\n2 DATE 16 SEP 1944\n1 FAMS @F1@\n\
         0 @I3@ INDI\n1 NAME Mare /Test/\n1 SEX F\n1 DEAT\n2 DATE 10 FEB 1958\n1 FAMS @F1@\n\
         0 @I2@ INDI\n1 NAME Fill /Test/\n1 SEX F\n1 BIRT\n2 DATE 13 NOV 1905\n2 SOUR @S1@\n3 QUAY 0\n3 DATA\n4 DATE 8 OCT 2019\n1 FAMC @F1@\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I3@\n1 CHIL @I2@\n1 MARR\n2 DATE 24 JAN 1889\n\
         0 @S1@ SOUR\n1 TITL Probe source\n",
    );
    assert!(!has(&g, "W308"), "{:?}", codes(&g));
    assert!(!has(&g, "W301"), "{:?}", codes(&g));
}

#[test]
fn w309_child_before_parent_birth_is_error() {
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME Pare /X/\n1 BIRT\n2 DATE 1900\n\
         0 @I2@ INDI\n1 NAME Mare /Y/\n1 BIRT\n2 DATE 1900\n\
         0 @I3@ INDI\n1 NAME Fill /Z/\n1 BIRT\n2 DATE 1899\n1 FAMC @F1@\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 CHIL @I3@\n",
    );
    // One per parent link, both errors at the child record line.
    let r = lint_str(&g);
    let hits: Vec<&Diag> = r.diags.iter().filter(|d| d.code == "W309").collect();
    assert_eq!(hits.len(), 2, "{:?}", r.diags);
    for d in &hits {
        assert_eq!(d.severity, Severity::Error);
    }
    let child_line = g.lines().position(|l| l == "0 @I3@ INDI").unwrap() + 1;
    assert!(hits.iter().all(|d| d.line == child_line));
}

#[test]
fn w309_suppressed_by_qualifiers() {
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME Pare /X/\n1 BIRT\n2 DATE 1900\n\
         0 @I2@ INDI\n1 NAME Mare /Y/\n1 BIRT\n2 DATE 1900\n\
         0 @I3@ INDI\n1 NAME Fill /Z/\n1 BIRT\n2 DATE AFT 1899\n1 FAMC @F1@\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 CHIL @I3@\n",
    );
    assert!(!has(&g, "W309"), "{:?}", codes(&g));
    let g2 = wrap551(
        "0 @I1@ INDI\n1 NAME Pare /X/\n1 BIRT\n2 DATE BEF 1900\n\
         0 @I3@ INDI\n1 NAME Fill /Z/\n1 BIRT\n2 DATE 1899\n1 FAMC @F1@\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 CHIL @I3@\n",
    );
    assert!(!has(&g2, "W309"), "{:?}", codes(&g2));
}

#[test]
fn w310_bapm_before_birth_and_buri_before_death() {
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n1 BAPM\n2 DATE 1899\n");
    assert!(has(&g, "W310"));
    let g2 = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n1 DEAT\n2 DATE 1950\n1 BURI\n2 DATE 1949\n",
    );
    assert!(has(&g2, "W310"));
    let g3 = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n1 DEAT\n2 DATE 1950\n1 BAPM\n2 DATE 1960\n",
    );
    assert!(has(&g3, "W310"));
    // In order: silent.
    let ok = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n1 BAPM\n2 DATE 1901\n1 DEAT\n2 DATE 1950\n1 BURI\n2 DATE 1951\n",
    );
    assert!(!has(&ok, "W310"), "{:?}", codes(&ok));
}

#[test]
fn w310_suppressed_by_qualifiers() {
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n1 BAPM\n2 DATE BEF 1900\n");
    assert!(!has(&g, "W310"), "{:?}", codes(&g));
    // Approximate and ranged dates prove nothing near a boundary.
    let abt = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE ABT 1900\n1 BAPM\n2 DATE 1899\n");
    assert!(!has(&abt, "W310"), "{:?}", codes(&abt));
    let bet = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n1 BAPM\n2 DATE BET 1890 AND 1910\n",
    );
    assert!(!has(&bet, "W310"), "{:?}", codes(&bet));
}

#[test]
fn w310_chr_after_death() {
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n1 DEAT\n2 DATE 1950\n1 CHR\n2 DATE 1960\n",
    );
    assert!(has(&g, "W310"));
}

#[test]
fn w311_marriage_after_death_and_before_birth() {
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n1 DEAT\n2 DATE 1940\n\
         0 @I2@ INDI\n1 NAME C /D/\n1 BIRT\n2 DATE 1902\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 MARR\n2 DATE 1950\n",
    );
    let d = only(&g, "W311");
    assert_eq!(d.severity, Severity::Error);
    let marr_line = g.lines().position(|l| l == "1 MARR").unwrap() + 1;
    assert_eq!(d.line, marr_line, "{:?}", d);
    let g2 = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n\
         0 @I2@ INDI\n1 NAME C /D/\n1 BIRT\n2 DATE 1902\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 MARR\n2 DATE 1890\n",
    );
    assert!(has(&g2, "W311"));
}

#[test]
fn w311_checks_every_union_and_honors_qualifiers() {
    // Two unions: the first predates both births, the second is fine.
    // W311 must see the first, not just the last MARR.
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n\
         0 @I2@ INDI\n1 NAME C /D/\n1 BIRT\n2 DATE 1900\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 MARR\n2 DATE 1890\n1 DIV\n2 DATE 1895\n1 MARR\n2 DATE 1905\n",
    );
    assert!(has(&g, "W311"), "{:?}", codes(&g));
    // BEF marriage against a death, AFT marriage against a birth: silent.
    let bef = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n1 DEAT\n2 DATE 1940\n\
         0 @I2@ INDI\n1 NAME C /D/\n1 BIRT\n2 DATE 1902\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 MARR\n2 DATE BEF 1950\n",
    );
    assert!(!has(&bef, "W311"), "{:?}", codes(&bef));
    let aft = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n\
         0 @I2@ INDI\n1 NAME C /D/\n1 BIRT\n2 DATE 1902\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 MARR\n2 DATE AFT 1890\n",
    );
    assert!(!has(&aft, "W311"), "{:?}", codes(&aft));
    // Spouse-side uncertainty also suppresses: BEF birth, AFT death.
    let sbef = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE BEF 1900\n\
         0 @I2@ INDI\n1 NAME C /D/\n1 BIRT\n2 DATE 1880\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 MARR\n2 DATE 1890\n",
    );
    assert!(!has(&sbef, "W311"), "{:?}", codes(&sbef));
    let sdaft = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n1 DEAT\n2 DATE AFT 1940\n\
         0 @I2@ INDI\n1 NAME C /D/\n1 BIRT\n2 DATE 1902\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 MARR\n2 DATE 1950\n",
    );
    assert!(!has(&sdaft, "W311"), "{:?}", codes(&sdaft));
}

#[test]
fn w312_spouse_sex_discordance() {
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 SEX F\n\
         0 @I2@ INDI\n1 NAME C /D/\n1 SEX M\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n",
    );
    assert_eq!(
        codes(&g).iter().filter(|c| c.as_str() == "W312").count(),
        2,
        "{:?}",
        codes(&g)
    );
    let ok = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 SEX M\n\
         0 @I2@ INDI\n1 NAME C /D/\n1 SEX F\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n",
    );
    assert!(!has(&ok, "W312"), "{:?}", codes(&ok));
    // A single mismatched side is a same-sex marriage, never flagged.
    let same = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 SEX M\n\
         0 @I2@ INDI\n1 NAME C /D/\n1 SEX M\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n",
    );
    assert!(!has(&same, "W312"), "{:?}", codes(&same));
    // Unknown sex never fires.
    let u = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n\
         0 @F1@ FAM\n1 HUSB @I1@\n",
    );
    assert!(!has(&u, "W312"));
}

#[test]
fn e202_ancestral_cycle() {
    // I1 child of F1, I2 parent in F1 and child of F2, I1 parent in F2: loop.
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 FAMC @F1@\n\
         0 @I2@ INDI\n1 NAME C /D/\n1 FAMC @F2@\n\
         0 @F1@ FAM\n1 HUSB @I2@\n1 CHIL @I1@\n\
         0 @F2@ FAM\n1 HUSB @I1@\n1 CHIL @I2@\n",
    );
    let d = only(&g, "E202");
    assert_eq!(d.severity, Severity::Error);
    assert!(d.line > 0, "{:?}", d);
    // Acyclic chain: silent.
    let ok = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 FAMC @F1@\n\
         0 @I2@ INDI\n1 NAME C /D/\n\
         0 @F1@ FAM\n1 HUSB @I2@\n1 CHIL @I1@\n",
    );
    assert!(!has(&ok, "E202"), "{:?}", codes(&ok));
}

#[test]
fn w704_sibling_spacing() {
    let g = wrap551(
        "0 @I0@ INDI\n1 NAME Mare /Y/\n\
         0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1 JAN 1900\n1 FAMC @F1@\n\
         0 @I2@ INDI\n1 NAME C /D/\n1 BIRT\n2 DATE 1 JUN 1900\n1 FAMC @F1@\n\
         0 @F1@ FAM\n1 WIFE @I0@\n1 CHIL @I1@\n1 CHIL @I2@\n",
    );
    assert!(has_with(&g, "W704", "hygiene"));
    // Twins on the same day: silent.
    let twins = wrap551(
        "0 @I0@ INDI\n1 NAME Mare /Y/\n\
         0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1 JAN 1900\n1 FAMC @F1@\n\
         0 @I2@ INDI\n1 NAME C /D/\n1 BIRT\n2 DATE 1 JAN 1900\n1 FAMC @F1@\n\
         0 @F1@ FAM\n1 WIFE @I0@\n1 CHIL @I1@\n1 CHIL @I2@\n",
    );
    assert!(!has_with(&twins, "W704", "hygiene"));
    // Two years apart: silent. Year-only dates: unmeasurable, silent.
    let far = wrap551(
        "0 @I0@ INDI\n1 NAME Mare /Y/\n\
         0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1 JAN 1900\n1 FAMC @F1@\n\
         0 @I2@ INDI\n1 NAME C /D/\n1 BIRT\n2 DATE 1 JAN 1902\n1 FAMC @F1@\n\
         0 @F1@ FAM\n1 WIFE @I0@\n1 CHIL @I1@\n1 CHIL @I2@\n",
    );
    assert!(!has_with(&far, "W704", "hygiene"));
    let yearly = wrap551(
        "0 @I0@ INDI\n1 NAME Mare /Y/\n\
         0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n1 FAMC @F1@\n\
         0 @I2@ INDI\n1 NAME C /D/\n1 BIRT\n2 DATE 1900\n1 FAMC @F1@\n\
         0 @F1@ FAM\n1 WIFE @I0@\n1 CHIL @I1@\n1 CHIL @I2@\n",
    );
    assert!(!has_with(&yearly, "W704", "hygiene"));
    // Surplus tokens are not exact dates: unmeasurable, silent.
    let noisy = wrap551(
        "0 @I0@ INDI\n1 NAME Mare /Y/\n\
         0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1 JAN 1900\n1 FAMC @F1@\n\
         0 @I2@ INDI\n1 NAME C /D/\n1 BIRT\n2 DATE NOTE 1 JUN 1900\n1 FAMC @F1@\n\
         0 @F1@ FAM\n1 WIFE @I0@\n1 CHIL @I1@\n1 CHIL @I2@\n",
    );
    assert!(!has_with(&noisy, "W704", "hygiene"));
    // Off by default.
    assert!(!has(&g, "W704"));
}

// ---------------------------------------------------------------------------
// MyHeritage-style consistency checks (items 1-9).
// ---------------------------------------------------------------------------

/// Hygiene preset plus `[lints.thresholds]` overrides: the config the new
/// consistency rules read their numeric limits from.
fn thr_cfg(pairs: &str) -> Config {
    parse_config(&format!(
        "[lints]\npresets = [\"recommended\", \"hygiene\"]\n\n[lints.thresholds]\n{pairs}"
    ))
    .unwrap()
}

fn has_thr(input: &str, code: &str, pairs: &str) -> bool {
    gedlint::lint_str_with(input, &thr_cfg(pairs))
        .diags
        .iter()
        .any(|d| d.code == code)
}

#[test]
fn w705_alive_but_too_old() {
    // @I1@ born 1800, no death; the file's latest year is 1950.
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME Old /A/\n1 BIRT\n2 DATE 1800\n\
          0 @I2@ INDI\n1 NAME Young /B/\n1 BIRT\n2 DATE 1900\n1 DEAT\n2 DATE 1950\n",
    );
    assert!(has_with(&g, "W705", "hygiene"));
    // Off by default.
    assert!(!has(&g, "W705"));
    // A higher threshold silences it.
    assert!(!has_thr(&g, "W705", "max-alive-years = 200\n"));
    // DEAT Y (dead, date unknown) is known dead, never alive-too-old.
    let y = wrap551(
        "0 @I1@ INDI\n1 NAME Old /A/\n1 BIRT\n2 DATE 1800\n1 DEAT Y\n\
          0 @I2@ INDI\n1 NAME Young /B/\n1 BIRT\n2 DATE 1900\n1 DEAT\n2 DATE 1950\n",
    );
    assert!(!has_with(&y, "W705", "hygiene"));
    // Born 1900 with the same latest year: only 50, silent.
    let young = wrap551(
        "0 @I1@ INDI\n1 NAME Young /B/\n1 BIRT\n2 DATE 1900\n\
          0 @I2@ INDI\n1 NAME Dead /C/\n1 BIRT\n2 DATE 1900\n1 DEAT\n2 DATE 1950\n",
    );
    assert!(!has_with(&young, "W705", "hygiene"));
}

#[test]
fn w705_threshold_is_strict_and_facts_set_the_reference_year() {
    // Exactly max-alive-years old: silent ("more than" in the docs, and
    // the same boundary style as W301's >105).
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n\
          0 @I2@ INDI\n1 NAME C /D/\n1 BIRT\n2 DATE 1900\n1 DEAT\n2 DATE 1950\n",
    );
    assert!(!has_thr(&g, "W705", "max-alive-years = 50\n"));
    // One year later in the file: 51, fires at the same threshold.
    let g2 = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n\
          0 @I2@ INDI\n1 NAME C /D/\n1 BIRT\n2 DATE 1900\n1 DEAT\n2 DATE 1951\n",
    );
    assert!(has_thr(&g2, "W705", "max-alive-years = 50\n"));
    // A dated fact pushes the file's present to 2020: the 1900-born person
    // is then 120, flagged.
    let modern = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n1 RESI\n2 DATE 2020\n\
          0 @I2@ INDI\n1 NAME C /D/\n1 BIRT\n2 DATE 1900\n1 DEAT\n2 DATE 1950\n",
    );
    assert!(has_with(&modern, "W705", "hygiene"));
}

#[test]
fn w310_ignores_citation_publication_dates() {
    // A citation's publication year (RESI -> SOUR -> DATA -> DATE) is not a
    // residence date and must not trip the generic fact check.
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n1 DEAT\n2 DATE 1950\n\
          1 RESI\n2 DATE 1940\n2 SOUR @S1@\n3 DATA\n4 DATE 1999\n\
          0 @S1@ SOUR\n1 TITL T\n",
    );
    assert!(!has(&g, "W310"), "{:?}", codes(&g));
    // The residence date itself is still checked: before the birth, fires.
    let g2 = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n\
          1 RESI\n2 DATE 1890\n2 SOUR @S1@\n3 DATA\n4 DATE 1999\n\
          0 @S1@ SOUR\n1 TITL T\n",
    );
    assert!(has(&g2, "W310"), "{:?}", codes(&g2));
}

#[test]
fn w706_large_spouse_age_difference() {
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n\
          0 @I2@ INDI\n1 NAME C /D/\n1 BIRT\n2 DATE 1950\n\
          0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n",
    );
    assert!(has_with(&g, "W706", "hygiene"));
    assert!(!has(&g, "W706"));
    assert!(!has_thr(&g, "W706", "max-spouse-gap = 60\n"));
    // Ten years apart: silent under the default 25.
    let ok = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n\
          0 @I2@ INDI\n1 NAME C /D/\n1 BIRT\n2 DATE 1910\n\
          0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n",
    );
    assert!(!has_with(&ok, "W706", "hygiene"));
}

#[test]
fn w707_married_too_young() {
    // Ages 10 and 8 at the wedding.
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n\
          0 @I2@ INDI\n1 NAME C /D/\n1 BIRT\n2 DATE 1902\n\
          0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 MARR\n2 DATE 1910\n",
    );
    assert!(has_with(&g, "W707", "hygiene"));
    assert!(!has(&g, "W707"));
    assert!(!has_thr(&g, "W707", "min-marriage-age = 5\n"));
    // Adults: silent.
    let ok = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n\
          0 @I2@ INDI\n1 NAME C /D/\n1 BIRT\n2 DATE 1902\n\
          0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 MARR\n2 DATE 1930\n",
    );
    assert!(!has_with(&ok, "W707", "hygiene"));
}

#[test]
fn w310_generic_fact_before_birth_and_after_death() {
    // Core rule, on by default: an occupation after the death ...
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n1 DEAT\n2 DATE 1950\n1 OCCU Baker\n2 DATE 1960\n",
    );
    assert!(has(&g, "W310"));
    // ... and a residence before the birth.
    let g2 = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n1 RESI\n2 DATE 1890\n");
    assert!(has(&g2, "W310"));
    // Inexact dates prove nothing: silent.
    let ok = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n1 DEAT\n2 DATE 1950\n1 OCCU Baker\n2 DATE ABT 1960\n",
    );
    assert!(!has(&ok, "W310"), "{:?}", codes(&ok));
    // Inside the lifespan: silent.
    let ok2 = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n1 DEAT\n2 DATE 1950\n1 CENS\n2 DATE 1940\n",
    );
    assert!(!has(&ok2, "W310"), "{:?}", codes(&ok2));
}

#[test]
fn w310_same_year_day_and_month_inversions() {
    // Baptism before birth in the same year.
    let g1 = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 18 MAR 1811\n1 BAPM\n2 DATE 10 MAR 1811\n",
    );
    let d1 = only(&g1, "W310");
    assert!(
        d1.msg
            .contains("BAPM (10 MAR 1811) before BIRT (18 MAR 1811)"),
        "{}",
        d1.msg
    );
    // Month-only christening before birth in the same year.
    let g2 =
        wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE MAR 1811\n1 CHR\n2 DATE FEB 1811\n");
    assert!(has(&g2, "W310"));
    // Burial before death in the same year.
    let g3 = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 DEAT\n2 DATE 21 APR 1812\n1 BURI\n2 DATE 15 APR 1812\n",
    );
    let d3 = only(&g3, "W310");
    assert!(
        d3.msg
            .contains("BURI (15 APR 1812) before DEAT (21 APR 1812)"),
        "{}",
        d3.msg
    );
    // Baptism and christening after death in the same year.
    let g4 = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 DEAT\n2 DATE 21 APR 1812\n1 BAPM\n2 DATE 25 APR 1812\n1 CHR\n2 DATE MAY 1812\n",
    );
    let w310: Vec<_> = lint_str(&g4)
        .diags
        .into_iter()
        .filter(|d| d.code == "W310")
        .collect();
    assert_eq!(w310.len(), 2, "{:?}", w310);
    // Generic dated facts before birth and after death in the same year.
    let g5 = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 15 JUN 1900\n1 RESI\n2 DATE 10 JAN 1900\n\
         1 DEAT\n2 DATE 5 MAY 1950\n1 OCCU Baker\n2 DATE 20 NOV 1950\n",
    );
    let w310_facts: Vec<_> = lint_str(&g5)
        .diags
        .into_iter()
        .filter(|d| d.code == "W310")
        .collect();
    assert_eq!(w310_facts.len(), 2, "{:?}", w310_facts);
}

#[test]
fn w301_same_year_death_before_birth() {
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 18 MAR 1811\n1 DEAT\n2 DATE 10 MAR 1811\n",
    );
    let d = only(&g, "W301");
    assert!(
        d.msg
            .contains("died (10 MAR 1811) before being born (18 MAR 1811)"),
        "{}",
        d.msg
    );
    let g_month =
        wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE APR 1811\n1 DEAT\n2 DATE FEB 1811\n");
    assert!(has(&g_month, "W301"));
}

#[test]
fn w301_and_w310_same_year_partial_inexact_and_same_day_stay_silent() {
    // Same day across birth, baptism, death and burial is valid.
    let same_day = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 18 MAR 1811\n1 BAPM\n2 DATE 18 MAR 1811\n\
         1 DEAT\n2 DATE 18 MAR 1811\n1 BURI\n2 DATE 18 MAR 1811\n1 RESI\n2 DATE 18 MAR 1811\n",
    );
    assert!(!has(&same_day, "W301"), "{:?}", codes(&same_day));
    assert!(!has(&same_day, "W310"), "{:?}", codes(&same_day));
    // Year-only overlaps any day in that year; month-only overlaps any day in that month.
    let partial = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1811\n1 BAPM\n2 DATE 10 MAR 1811\n\
         1 DEAT\n2 DATE MAR 1811\n1 BURI\n2 DATE 10 MAR 1811\n",
    );
    assert!(!has(&partial, "W301"), "{:?}", codes(&partial));
    assert!(!has(&partial, "W310"), "{:?}", codes(&partial));
    // Inexact qualifiers or impossible calendar days stay silent.
    let inexact = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 18 MAR 1811\n1 BAPM\n2 DATE ABT 10 MAR 1811\n\
         1 DEAT\n2 DATE 31 FEB 1811\n",
    );
    assert!(!has(&inexact, "W301"), "{:?}", codes(&inexact));
    assert!(!has(&inexact, "W310"), "{:?}", codes(&inexact));
}

#[test]
fn w708_siblings_same_first_name() {
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME Joan /Puig/\n1 FAMC @F1@\n\
          0 @I2@ INDI\n1 NAME Joan /Roso/\n1 FAMC @F1@\n\
          0 @F1@ FAM\n1 CHIL @I1@\n1 CHIL @I2@\n",
    );
    assert!(has_with(&g, "W708", "hygiene"));
    assert!(!has(&g, "W708"));
    let ok = wrap551(
        "0 @I1@ INDI\n1 NAME Joan /Puig/\n1 FAMC @F1@\n\
          0 @I2@ INDI\n1 NAME Pere /Roso/\n1 FAMC @F1@\n\
          0 @F1@ FAM\n1 CHIL @I1@\n1 CHIL @I2@\n",
    );
    assert!(!has_with(&ok, "W708", "hygiene"));
}

#[test]
fn w709_disconnected_individual() {
    let g = wrap551("0 @I1@ INDI\n1 NAME A /B/\n");
    assert!(has_with(&g, "W709", "hygiene"));
    assert!(!has(&g, "W709"));
    let ok = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 FAMC @F1@\n0 @F1@ FAM\n1 CHIL @I1@\n");
    assert!(!has_with(&ok, "W709", "hygiene"));
}

#[test]
fn w710_name_spacing_affixes_short_years_and_missing_sex() {
    let dbl = wrap551("0 @I1@ INDI\n1 NAME Joan  /Puig/\n1 SEX M\n");
    assert!(has_with(&dbl, "W710", "hygiene"));
    let pre = wrap551("0 @I1@ INDI\n1 NAME Dr. Joan /Puig/\n1 SEX M\n");
    assert!(has_with(&pre, "W710", "hygiene"));
    let suf = wrap551("0 @I1@ INDI\n1 NAME Joan /Puig Jr/\n1 SEX M\n");
    assert!(has_with(&suf, "W710", "hygiene"));
    let yr = wrap551("0 @I1@ INDI\n1 NAME Joan /Puig/\n1 SEX M\n1 BIRT\n2 DATE 12 JAN 22\n");
    assert!(has_with(&yr, "W710", "hygiene"));
    let nosex = wrap551("0 @I1@ INDI\n1 NAME Joan /Puig/\n");
    assert!(has_with(&nosex, "W710", "hygiene"));
    // Clean record: silent.
    let ok = wrap551("0 @I1@ INDI\n1 NAME Joan /Puig/\n1 SEX M\n1 BIRT\n2 DATE 12 JAN 1922\n");
    assert!(
        !has_with(&ok, "W710", "hygiene"),
        "{:?}",
        codes_with(&ok, "hygiene")
    );
}

#[test]
fn w711_children_different_surnames() {
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME A /Puig/\n1 FAMC @F1@\n\
          0 @I2@ INDI\n1 NAME B /Roso/\n1 FAMC @F1@\n\
          0 @F1@ FAM\n1 CHIL @I1@\n1 CHIL @I2@\n",
    );
    assert!(has_with(&g, "W711", "hygiene"));
    assert!(!has(&g, "W711"));
    let ok = wrap551(
        "0 @I1@ INDI\n1 NAME A /Puig/\n1 FAMC @F1@\n\
          0 @I2@ INDI\n1 NAME B /Puig/\n1 FAMC @F1@\n\
          0 @F1@ FAM\n1 CHIL @I1@\n1 CHIL @I2@\n",
    );
    assert!(!has_with(&ok, "W711", "hygiene"));
}

#[test]
fn w712_place_resembles_cause_or_date() {
    let cause = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 DEAT\n2 DATE 1940\n2 PLAC Holocaust\n");
    assert!(has_with(&cause, "W712", "hygiene"));
    let date = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n2 PLAC 12 JAN 1900\n");
    assert!(has_with(&date, "W712", "hygiene"));
    assert!(!has(&date, "W712"));
    let ok = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n2 PLAC Reus, Tarragona\n");
    assert!(!has_with(&ok, "W712", "hygiene"));
}

#[test]
fn w712_street_address_leading_house_number_stays_silent() {
    let street = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 CENS\n2 DATE 1 APR 1950\n\
         2 PLAC 410 North Robinson Street, Filadèlfia, Pennsilvània, Estats Units\n",
    );
    assert!(
        !has_with(&street, "W712", "hygiene"),
        "{:?}",
        codes_with(&street, "hygiene")
    );
    // Real cases must keep firing: a bare year, a year with one place
    // word, a GEDCOM keyword and a numeric D/M/Y token.
    let bare = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n2 PLAC 1900\n");
    assert!(has_with(&bare, "W712", "hygiene"));
    let year_place = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n2 PLAC 1950 Reus\n");
    assert!(has_with(&year_place, "W712", "hygiene"));
    let abt = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n2 PLAC ABT 1900\n");
    assert!(has_with(&abt, "W712", "hygiene"));
    let tilde = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n2 PLAC ~1950\n");
    assert!(has_with(&tilde, "W712", "hygiene"));
    let dmy = wrap551("0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n2 PLAC 3/4/1950\n");
    assert!(has_with(&dmy, "W712", "hygiene"));
    // Malformed numeric tokens are not dates either.
    for bad in ["3//1950", "1950--"] {
        let g = wrap551(&format!(
            "0 @I1@ INDI\n1 NAME A /B/\n1 BIRT\n2 DATE 1900\n2 PLAC {bad}\n"
        ));
        assert!(
            !has_with(&g, "W712", "hygiene"),
            "{bad} fired: {:?}",
            codes_with(&g, "hygiene")
        );
    }
}

#[test]
fn w713_line_too_long_ascii() {
    // With LF (+1 char terminator):
    // 255 chars total line length: "1 NOTE " is 7 chars, plus 247 chars of payload + 1 LF = 255 chars. Exactly at the limit.
    let pad247 = "a".repeat(247);
    let ok = wrap551(&format!("0 @I1@ INDI\n1 NOTE {pad247}\n"));
    assert!(!has_with(&ok, "W713", "hygiene"));

    // 256 chars total line length: "1 NOTE " (7) + 248 chars + 1 LF = 256 chars. Exceeds limit by 1 char.
    let pad248 = "a".repeat(248);
    let bad = wrap551(&format!("0 @I1@ INDI\n1 NOTE {pad248}\n"));
    assert!(has_with(&bad, "W713", "hygiene"));
    // Default config has hygiene off:
    assert!(!has(&bad, "W713"));

    // Check diagnostic message
    let cfg = parse_config("[lints]\npresets = [\"hygiene\"]\n").unwrap();
    let report = gedlint::lint_str_with(&bad, &cfg);
    let d = report.diags.iter().find(|d| d.code == "W713").unwrap();
    assert_eq!(
        d.msg,
        "NOTE line exceeds 255 characters (256 chars): split with CONC"
    );
}

#[test]
fn w713_line_too_long_crlf() {
    // With CRLF (+2 chars terminator):
    // "1 NOTE " (7) + 246 chars + 2 CRLF = 255 chars. Exactly at the limit.
    let pad246 = "a".repeat(246);
    let ok = format!("{HEAD551}0 @I1@ INDI\r\n1 NOTE {pad246}\r\n0 TRLR\r\n");
    assert!(!has_with(&ok, "W713", "hygiene"));

    // "1 NOTE " (7) + 247 chars + 2 CRLF = 256 chars. Exceeds limit.
    let pad247 = "a".repeat(247);
    let bad = format!("{HEAD551}0 @I1@ INDI\r\n1 NOTE {pad247}\r\n0 TRLR\r\n");
    assert!(has_with(&bad, "W713", "hygiene"));

    let cfg = parse_config("[lints]\npresets = [\"hygiene\"]\n").unwrap();
    let report = gedlint::lint_str_with(&bad, &cfg);
    let d = report.diags.iter().find(|d| d.code == "W713").unwrap();
    assert_eq!(
        d.msg,
        "NOTE line exceeds 255 characters (256 chars): split with CONC"
    );
}

#[test]
fn w713_line_too_long_lone_cr_and_no_newline() {
    // Lone CR (classic Mac / 5.5.1, normalized to 1 char terminator):
    let pad247 = "a".repeat(247);
    let ok_cr = format!("{HEAD551}0 @I1@ INDI\r1 NOTE {pad247}\r0 TRLR\r");
    assert!(!has_with(&ok_cr, "W713", "hygiene"));

    let pad248 = "a".repeat(248);
    let bad_cr = format!("{HEAD551}0 @I1@ INDI\r1 NOTE {pad248}\r0 TRLR\r");
    assert!(has_with(&bad_cr, "W713", "hygiene"));

    // No terminator at EOF (+0 terminator):
    let ok_eof = format!("{HEAD551}0 @I1@ INDI\n1 NOTE {pad248}");
    assert!(!has_with(&ok_eof, "W713", "hygiene"));

    let pad249 = "a".repeat(249);
    let bad_eof = format!("{HEAD551}0 @I1@ INDI\n1 NOTE {pad249}");
    assert!(has_with(&bad_eof, "W713", "hygiene"));
}

#[test]
fn w713_line_too_long_multibyte_bytes_only() {
    // Line with 238 chars, but multibyte Catalan accents push UTF-8 byte length to 268 bytes.
    // "1 NOTE " is 7 chars / 7 bytes.
    // 30 characters of "à" = 30 chars, 60 bytes.
    // 200 characters of "a" = 200 chars, 200 bytes.
    // 1 char / 1 byte LF terminator.
    let val = format!("{}{}", "à".repeat(30), "a".repeat(200));
    let bad = wrap551(&format!("0 @I1@ INDI\n1 NOTE {val}\n"));
    assert!(has_with(&bad, "W713", "hygiene"));

    let cfg = parse_config("[lints]\npresets = [\"hygiene\"]\n").unwrap();
    let report = gedlint::lint_str_with(&bad, &cfg);
    let d = report.diags.iter().find(|d| d.code == "W713").unwrap();
    assert_eq!(
        d.msg,
        "NOTE line exceeds 255 bytes (238 chars, 268 bytes): split with CONC"
    );
}

#[test]
fn w713_line_too_long_multibyte_both_chars_and_bytes() {
    // "1 NOTE " is 7 chars / 7 bytes.
    // 10 chars of "à" = 10 chars, 20 bytes.
    // 250 chars of "a" = 250 chars, 250 bytes.
    // 1 char / 1 byte LF terminator.
    // Total chars = 268 (> 255). Total bytes = 278 (> 255).
    let val = format!("{}{}", "à".repeat(10), "a".repeat(250));
    let bad = wrap551(&format!("0 @I1@ INDI\n1 NOTE {val}\n"));
    assert!(has_with(&bad, "W713", "hygiene"));

    let cfg = parse_config("[lints]\npresets = [\"hygiene\"]\n").unwrap();
    let report = gedlint::lint_str_with(&bad, &cfg);
    let d = report.diags.iter().find(|d| d.code == "W713").unwrap();
    assert_eq!(
        d.msg,
        "NOTE line exceeds 255 characters (268 chars, 278 bytes): split with CONC"
    );
}

#[test]
fn w713_cont_and_conc_lines() {
    let pad300 = "x".repeat(300);
    let cont = wrap551(&format!("0 @I1@ INDI\n1 NOTE short\n2 CONT {pad300}\n"));
    let cfg = parse_config("[lints]\npresets = [\"hygiene\"]\n").unwrap();
    let report = gedlint::lint_str_with(&cont, &cfg);
    let d = report.diags.iter().find(|d| d.code == "W713").unwrap();
    assert_eq!(
        d.msg,
        "CONT line exceeds 255 characters (308 chars): split with CONC"
    );

    let conc = wrap551(&format!("0 @I1@ INDI\n1 NOTE short\n2 CONC {pad300}\n"));
    let report2 = gedlint::lint_str_with(&conc, &cfg);
    let d2 = report2.diags.iter().find(|d| d.code == "W713").unwrap();
    assert_eq!(
        d2.msg,
        "CONC line exceeds 255 characters (308 chars): split with CONC"
    );
}

#[test]
fn w713_spares_gedcom_70() {
    // GEDCOM 7.0 eliminated the 255 limit and eliminated CONC.
    let pad300 = "y".repeat(300);
    let g70 = format!("{HEAD70}0 @I1@ INDI\n1 NOTE {pad300}\n0 TRLR\n");
    assert!(!has_with(&g70, "W713", "hygiene"));
}

#[test]
fn w713_fires_on_unknown_version() {
    let pad300 = "z".repeat(300);
    let unk = format!("0 HEAD\n0 @I1@ INDI\n1 NOTE {pad300}\n0 TRLR\n");
    assert!(has_with(&unk, "W713", "hygiene"));
}

#[test]
fn w713_empty_tag_line_reports_line() {
    let spaces = " ".repeat(260);
    let bad = wrap551(&format!("0 @I1@ INDI\n1{spaces}\n"));
    let cfg = parse_config("[lints]\npresets = [\"hygiene\"]\n").unwrap();
    let report = gedlint::lint_str_with(&bad, &cfg);
    let d = report.diags.iter().find(|d| d.code == "W713").unwrap();
    assert_eq!(d.msg, "line exceeds 255 characters (262 chars)");
}

#[test]
fn w713_malformed_level_line_still_checked() {
    let bad_line = "a".repeat(260);
    let g = wrap551(&format!("{bad_line}\n"));
    assert!(has_with(&g, "W713", "hygiene"));
    assert!(has(&g, "E001"));
}

#[test]
fn w203_repeated_chil_and_fams_report_once_and_keep_one_edge() {
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 FAMC @F1@\n1 FAMS @F2@\n1 FAMS @F2@\n\
         0 @F1@ FAM\n1 CHIL @I1@\n1 CHIL @I1@\n\
         0 @F2@ FAM\n1 HUSB @I1@\n",
    );
    let r = lint_str(&g);
    let w203: Vec<_> = r.diags.iter().filter(|d| d.code == "W203").collect();
    assert_eq!(w203.len(), 2, "{:?}", r.diags);
    assert!(w203.iter().any(|d| d
        .msg
        .starts_with("duplicate CHIL @I1@ in @F1@ (first at line")));
    assert!(w203.iter().any(|d| d
        .msg
        .starts_with("duplicate FAMS @F2@ in @I1@ (first at line")));
    // The repeat is dropped, so no other rule sees a second edge.
    assert!(!has(&g, "W202"), "{:?}", codes(&g));
    // Distinct targets and a repeated FAMC (one per PEDI in 7.0) stay silent.
    let ok = wrap551(
        "0 @I1@ INDI\n1 NAME A /B/\n1 FAMC @F1@\n2 PEDI BIRTH\n1 FAMC @F1@\n2 PEDI ADOPTED\n1 FAMS @F2@\n1 FAMS @F3@\n\
         0 @F1@ FAM\n1 CHIL @I1@\n0 @F2@ FAM\n1 HUSB @I1@\n0 @F3@ FAM\n1 HUSB @I1@\n",
    );
    assert!(!has(&ok, "W203"), "{:?}", codes(&ok));
    // @VOID@ is a placeholder, never a repeated link.
    let void = wrap551(
        "0 @I1@ INDI\n1 FAMS @VOID@\n1 FAMS @VOID@\n0 @F1@ FAM\n1 CHIL @VOID@\n1 CHIL @VOID@\n",
    );
    assert!(!has(&void, "W203"), "{:?}", codes(&void));
}

fn siblings(a: &str, b: &str) -> String {
    wrap551(&format!(
        "0 @I1@ INDI\n{a}1 FAMC @F1@\n0 @I2@ INDI\n{b}1 FAMC @F1@\n\
         0 @F1@ FAM\n1 CHIL @I1@\n1 CHIL @I2@\n"
    ))
}

#[test]
fn w313_sibling_with_same_first_name_and_different_surname() {
    // The motivating case: surname spelled differently, one birth missing.
    let g = siblings(
        "1 NAME Joan /Reig/\n1 BIRT\n2 DATE 1 JAN 1900\n",
        "1 NAME Joan /Reig Faubí/\n",
    );
    let r = lint_str(&g);
    let d = r.diags.iter().find(|d| d.code == "W313").expect("W313");
    assert_eq!(
        d.msg,
        "@F1@: @I1@ and @I2@ share first name 'joan' and may be one person"
    );
    assert_eq!(d.line, 10, "reports at the second record");
    // Same full name, no birth on one side: W302 cannot see it, W313 does.
    let g = siblings("1 NAME Joan /Reig/\n", "1 NAME Joan /Reig/\n");
    assert!(has(&g, "W313") && !has(&g, "W302"), "{:?}", codes(&g));
    // Variant surname inside the window.
    let g = siblings(
        "1 NAME Joan /Reig/\n1 BIRT\n2 DATE 1900\n",
        "1 NAME Joan /Reich/\n1 BIRT\n2 DATE 1901\n",
    );
    assert!(has(&g, "W313"));
}

#[test]
fn w313_stays_silent_when_the_pair_is_not_a_candidate() {
    // Births further apart than the window: a namesake after an infant death.
    let far = siblings(
        "1 NAME Joan /Reig/\n1 BIRT\n2 DATE 1900\n",
        "1 NAME Joan /Reich/\n1 BIRT\n2 DATE 1910\n",
    );
    assert!(!has(&far, "W313"));
    // Same full name and both births in the window: W302 already reports it.
    let dup = siblings(
        "1 NAME Joan /Reig/\n1 BIRT\n2 DATE 1900\n",
        "1 NAME Joan /Reig/\n1 BIRT\n2 DATE 1901\n",
    );
    assert!(has(&dup, "W302") && !has(&dup, "W313"), "{:?}", codes(&dup));
    // Known, different sex.
    let sex = siblings(
        "1 NAME Maria /Reig/\n1 SEX F\n",
        "1 NAME Maria /Reich/\n1 SEX M\n",
    );
    assert!(!has(&sex, "W313"));
    // Unknown sex on one side does not exclude the pair.
    let unk = siblings(
        "1 NAME Maria /Reig/\n1 SEX F\n",
        "1 NAME Maria /Reich/\n1 SEX U\n",
    );
    assert!(has(&unk, "W313"));
    // Different first names.
    let names = siblings("1 NAME Joan /Reig/\n", "1 NAME Pere /Reig/\n");
    assert!(!has(&names, "W313"));
}

/// Diagnostics of `code` for two siblings under [`siblings`].
fn sibling_msgs(a: &str, b: &str, code: &str) -> Vec<String> {
    let r = lint_str(&siblings(a, b));
    r.diags
        .into_iter()
        .filter(|d| d.code == code)
        .map(|d| d.msg)
        .collect()
}

#[test]
fn w313_same_day_with_a_variant_of_the_first_name() {
    let born = "1 BIRT\n2 DATE 14 MAY 1700\n";
    // A longer given name on one side.
    assert_eq!(
        sibling_msgs(
            &format!("1 NAME Pau /Vidal/\n{born}"),
            &format!("1 NAME Pau Oleguer /Vidal Roca/\n{born}"),
            "W313"
        ),
        ["@F1@: @I1@ 'pau' and @I2@ 'pau oleguer' may be one person"]
    );
    // Misread gender: the SEX values differ because the name was misread.
    let misread = |a: &str, b: &str, date: &str| {
        sibling_msgs(
            &format!("1 NAME {a} /Vidal/\n1 SEX F\n{born}"),
            &format!("1 NAME {b} /Vidal/\n1 SEX M\n1 BIRT\n2 DATE {date}\n"),
            "W313",
        )
        .len()
    };
    assert_eq!(misread("Vicenta", "Vicente Lluc", "14 MAY 1700"), 1);
    // One day apart, or another first name (twins): two people.
    assert_eq!(misread("Vicenta", "Vicente Lluc", "15 MAY 1700"), 0);
    assert_eq!(misread("Rosa", "Pau", "14 MAY 1700"), 0);
    // Three shared letters, or a long tail after the stem, is another name.
    assert_eq!(misread("Mara", "Marc", "14 MAY 1700"), 0);
    assert_eq!(misread("Mari", "Mariano", "14 MAY 1700"), 0);
    assert_eq!(misread("Mariano", "Mari", "14 MAY 1700"), 0);
}

#[test]
fn w313_nested_given_names() {
    let n = |a: &str, b: &str| sibling_msgs(a, b, "W313").len();
    // The dates do not tell them apart: both missing, or year only.
    assert_eq!(n("1 NAME Pau /A/\n", "1 NAME Pau Oleguer /A/\n"), 1);
    assert_eq!(n("1 NAME Pau Oleguer /A/\n", "1 NAME Pau /A/\n"), 1);
    let year = "1 NAME Pau /A/\n1 BIRT\n2 DATE 1700\n";
    assert_eq!(
        n(year, "1 NAME Pau Oleguer /A/\n1 BIRT\n2 DATE 3 MAY 1701\n"),
        1
    );
    // Outside the window, or known different sex.
    assert_eq!(n(year, "1 NAME Pau Oleguer /A/\n1 BIRT\n2 DATE 1710\n"), 0);
    assert_eq!(
        n(
            "1 NAME Maria /A/\n1 SEX F\n",
            "1 NAME Maria Josep /A/\n1 SEX M\n"
        ),
        0
    );
    // The first died before the second was born: by year, and by day.
    let second = "1 NAME Pau Oleguer /A/\n1 BIRT\n2 DATE 3 MAY 1701\n";
    let dead = |d: &str| format!("{year}1 DEAT\n2 DATE {d}\n");
    assert_eq!(n(&dead("1700"), second), 0);
    assert_eq!(n(&dead("2 MAY 1701"), second), 0);
    assert_eq!(n(second, &dead("2 MAY 1701")), 0);
    // Same year without the day, or an open-ended death, proves nothing.
    assert_eq!(n(&dead("1701"), second), 1);
    assert_eq!(n(&dead("AFT 1700"), second), 1);
}

#[test]
fn w313_different_second_names_need_exactly_one_date() {
    let n = |a: &str, b: &str| sibling_msgs(a, b, "W313").len();
    let dated = "1 NAME Blai Marc /A/\n1 BIRT\n2 DATE 11 JUN 1700\n";
    assert_eq!(n(dated, "1 NAME Blai Hug /A/\n"), 1);
    // Neither dated: ordinary compound names, not evidence.
    assert_eq!(n("1 NAME Maria Rosa /A/\n", "1 NAME Maria Teresa /A/\n"), 0);
    // Both dated by year: nothing is missing.
    assert_eq!(
        n(
            "1 NAME Maria Rosa /A/\n1 BIRT\n2 DATE 1700\n",
            "1 NAME Maria Teresa /A/\n1 BIRT\n2 DATE 1701\n"
        ),
        0
    );
}

#[test]
fn w313_reads_the_baptism_when_the_birth_is_missing() {
    let n = |a: &str, b: &str| sibling_msgs(a, b, "W313").len();
    let bapt = "1 NAME Pau /A/\n1 BAPM\n2 DATE 14 MAY 1700\n";
    assert_eq!(
        n(bapt, "1 NAME Pau Oleguer /A/\n1 CHR\n2 DATE 14 MAY 1700\n"),
        1
    );
    // A baptism ten years later is a date: this is a second child.
    assert_eq!(n(bapt, "1 NAME Pau /A/\n1 BIRT\n2 DATE 1710\n"), 0);
    // W302 reads births only, so W313 keeps this same-name pair.
    assert_eq!(n(bapt, "1 NAME Pau /A/\n1 BIRT\n2 DATE 1700\n"), 1);
}

#[test]
fn w313_ignores_diacritics() {
    let m = sibling_msgs("1 NAME Ramón /A/\n", "1 NAME Ramon /A/\n", "W313");
    assert_eq!(m.len(), 1, "{m:?}");
    // One pair per vowel, plus the two consonants.
    for (a, b) in [
        ("Tomàs", "Tomas"),
        ("Andréu", "Andreu"),
        ("Martí", "Marti"),
        ("Jesús", "Jesus"),
        ("Vicenç", "Vicenc"),
        ("Begoña", "Begona"),
    ] {
        let m = sibling_msgs(
            &format!("1 NAME {a} /A/\n"),
            &format!("1 NAME {b} /A/\n"),
            "W313",
        );
        assert_eq!(m.len(), 1, "{a} / {b}");
    }
    // The same letter as base plus combining accent.
    let m = sibling_msgs("1 NAME Ramo\u{301}n /A/\n", "1 NAME Ramon /A/\n", "W313");
    assert_eq!(m.len(), 1, "{m:?}");
}

/// Two namesakes born 1700 and 1705; `extra` goes on the elder, who is the
/// husband of @F2@, and `fam2` holds that family's other lines.
fn namesakes(extra: &str, fam2: &str) -> Vec<String> {
    let g = wrap551(&format!(
        "0 @I1@ INDI\n1 NAME Pau /A/\n1 BIRT\n2 DATE 1700\n{extra}1 FAMC @F1@\n1 FAMS @F2@\n\
         0 @I2@ INDI\n1 NAME Pau /A/\n1 BIRT\n2 DATE 1705\n1 FAMC @F1@\n\
         0 @I3@ INDI\n1 NAME Rosa /A/\n1 BIRT\n2 DATE 1730\n1 FAMC @F2@\n\
         0 @F1@ FAM\n1 CHIL @I1@\n1 CHIL @I2@\n0 @F2@ FAM\n1 HUSB @I1@\n{fam2}"
    ));
    let r = lint_str(&g);
    r.diags
        .into_iter()
        .filter(|d| d.code == "W314")
        .map(|d| d.msg)
        .collect()
}

#[test]
fn w314_elder_namesake_still_alive() {
    let msg = |proof: &str| {
        vec![format!(
            "@F1@: @I1@ (b. 1700, {proof}) was alive when namesake @I2@ was born (1705)"
        )]
    };
    assert_eq!(namesakes("1 DEAT\n2 DATE 1760\n", ""), msg("died 1760"));
    assert_eq!(namesakes("", "1 MARR\n2 DATE 1725\n"), msg("married 1725"));
    assert_eq!(
        namesakes("", "1 MARR\n2 DATE BEF 1725\n1 CHIL @I3@\n"),
        msg("had a child in 1730")
    );
    // An undated union: a five-year-old cannot have married and died.
    assert_eq!(namesakes("", ""), msg("has a spouse or children"));
}

#[test]
fn w314_stays_silent_without_proof_of_life() {
    let n = |a: &str, b: &str| sibling_msgs(a, b, "W314").len();
    let elder = |born: &str, died: &str| {
        format!("1 NAME Pau /A/\n1 SEX M\n1 BIRT\n2 DATE {born}\n1 DEAT\n2 DATE {died}\n")
    };
    let younger = |born: &str| format!("1 NAME Pau /A/\n1 BIRT\n2 DATE {born}\n");
    assert_eq!(n(&elder("1700", "1760"), &younger("1705")), 1);
    // Order in the file does not matter.
    assert_eq!(n(&younger("1705"), &elder("1700", "1760")), 1);
    // The ordinary case: the elder died first, or in the same year.
    assert_eq!(n(&elder("1700", "1702"), &younger("1705")), 0);
    assert_eq!(n(&elder("1700", "1705"), &younger("1705")), 0);
    assert_eq!(n(&elder("1700", "BEF 1760"), &younger("1705")), 0);
    // Nothing known about the elder's later life.
    assert_eq!(n(&younger("1700"), &younger("1705")), 0);
    // Inside the window W302 already reports the pair.
    assert_eq!(n(&elder("1700", "1760"), &younger("1702")), 0);
    // Open-ended births may be in the other order.
    assert_eq!(n(&elder("AFT 1700", "1760"), &younger("1705")), 0);
    assert_eq!(n(&elder("1700", "1760"), &younger("BEF 1705")), 0);
    // Undated, another name, another sex.
    assert_eq!(n(&elder("1700", "1760"), "1 NAME Pau /A/\n"), 0);
    assert_eq!(
        n(
            &elder("1700", "1760"),
            "1 NAME Pere /A/\n1 BIRT\n2 DATE 1705\n"
        ),
        0
    );
    assert_eq!(
        n(
            &elder("1700", "1760"),
            "1 NAME Pau /A/\n1 SEX F\n1 BIRT\n2 DATE 1705\n"
        ),
        0
    );
}

#[test]
fn w314_reads_years_written_on_the_event_line() {
    // Some exporters write "1 BIRT 1700" with no DATE below it.
    let died = sibling_msgs(
        "1 NAME Pau /A/\n1 BIRT 1700\n1 DEAT 1760\n",
        "1 NAME Pau /A/\n1 BIRT 1705\n",
        "W314",
    );
    assert_eq!(
        died,
        ["@F1@: @I1@ (b. 1700, died 1760) was alive when namesake @I2@ was born (1705)"]
    );
    assert_eq!(namesakes("", "1 MARR 1725\n").len(), 1);
    // An infant's marriage year before the namesake is no proof of life.
    assert_eq!(namesakes("", "1 MARR 1704\n").len(), 0);
}

#[test]
fn w313_same_day_works_in_every_month_and_rejects_impossible_days() {
    let hits = |date: &str| {
        sibling_msgs(
            &format!("1 NAME Vicenta /A/\n1 SEX F\n1 BIRT\n2 DATE {date}\n"),
            &format!("1 NAME Vicente /A/\n1 SEX M\n1 BIRT\n2 DATE {date}\n"),
            "W313",
        )
        .len()
    };
    for month in [
        "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
    ] {
        assert_eq!(hits(&format!("28 {month} 1701")), 1, "{month}");
    }
    // A leap day exists only in leap years; the rest are not exact days.
    assert_eq!(hits("29 FEB 1704"), 1);
    for date in [
        "29 FEB 1701",
        "32 JAN 1701",
        "10 XYZ 1701",
        "JAN 1701",
        "ABT 1701",
        "@#DFRENCH R@ 1 VEND 1701",
    ] {
        assert_eq!(hits(date), 0, "{date}");
    }
}

#[test]
fn w707_spouse_who_died_in_childhood() {
    // The other face of W314: one record holding an infant's burial and an
    // adult's marriage.
    let g = wrap551(
        "0 @I1@ INDI\n1 NAME Pau /A/\n1 BIRT\n2 DATE 1700\n1 DEAT\n2 DATE 1702\n1 FAMS @F1@\n\
         0 @F1@ FAM\n1 HUSB @I1@\n1 MARR\n2 DATE AFT 1702\n",
    );
    assert!(has_with(&g, "W707", "hygiene"));
}

/// A death at `age` for someone with the given birth and death dates.
fn death_at(birth: &str, death: &str, age: &str) -> String {
    wrap551(&format!(
        "0 @I1@ INDI\n1 NAME Blai /A/\n1 BIRT\n2 DATE {birth}\n1 DEAT\n2 AGE {age}\n2 DATE {death}\n"
    ))
}

#[test]
fn w315_age_that_does_not_fit_the_dates() {
    let r = lint_str(&death_at("5 MAR 1801", "9 JUN 1850", "42y"));
    let d = r.diags.iter().find(|d| d.code == "W315").expect("W315");
    assert_eq!(
        d.msg,
        "@I1@: age 42y at DEAT (9 JUN 1850) does not fit the birth (5 MAR 1801), which gives about 49y"
    );
    assert_eq!(d.line, 10, "reports at the AGE line, written before DATE");
    // Too old is as wrong as too young.
    assert!(has(&death_at("5 MAR 1801", "9 JUN 1850", "60y"), "W315"));
    let hit = |b: &str, d: &str, a: &str| has(&death_at(b, d, a), "W315");
    // Exact, and inside the default tolerance of three years.
    assert!(!hit("5 MAR 1801", "9 JUN 1850", "49y"));
    assert!(!hit("5 MAR 1801", "9 JUN 1850", "46y"));
    // Two bare years leave one more year of doubt on each side.
    assert!(!hit("1801", "1850", "44y"));
    assert!(hit("1801", "1850", "43y"));
    // Bounds.
    assert!(!hit("1801", "1850", "> 40y"));
    assert!(hit("1801", "1850", "> 60y"));
    assert!(!hit("1801", "1850", "< 60y"));
    assert!(hit("1801", "1850", "< 40y"));
}

#[test]
fn w315_children_get_one_year() {
    let hit = |b: &str, d: &str, a: &str| has(&death_at(b, d, a), "W315");
    assert!(!hit("1 JAN 1801", "1 DEC 1801", "11m"));
    assert!(hit("1 JAN 1801", "1 JAN 1804", "11m"));
    assert!(!hit("1 JAN 1801", "20 JAN 1801", "19d"));
    assert!(hit("1 JAN 1801", "1 JAN 1804", "2m 3d"));
    assert!(hit("1 JAN 1801", "1 JAN 1804", "20d"));
    // The three words 5.5.1 allows.
    assert!(!hit("1 JAN 1801", "1 DEC 1801", "INFANT"));
    assert!(hit("1 JAN 1801", "1 JAN 1809", "INFANT"));
    assert!(!hit("1 JAN 1801", "1 JAN 1807", "CHILD"));
    assert!(hit("1 JAN 1801", "1 JAN 1840", "CHILD"));
    assert!(!hit("1 JAN 1801", "1 JAN 1801", "STILLBORN"));
}

#[test]
fn w315_skips_what_it_cannot_compare() {
    let hit = |b: &str, d: &str, a: &str| has(&death_at(b, d, a), "W315");
    assert!(!hit("ABT 1801", "1850", "20y"));
    assert!(!hit("1801", "BEF 1850", "20y"));
    // A malformed age is W404's, a death before the birth W301's.
    assert!(!hit("1801", "1850", "20"));
    assert!(!hit("1850", "1801", "20y"));
    // No event date, no birth.
    assert!(!has(
        &wrap551("0 @I1@ INDI\n1 NAME Blai /A/\n1 BIRT\n2 DATE 1801\n1 DEAT\n2 AGE 20y\n1 BURI\n2 DATE 1850\n"),
        "W315"
    ));
    assert!(!has(
        &wrap551("0 @I1@ INDI\n1 NAME Blai /A/\n1 DEAT\n2 DATE 1850\n2 AGE 20y\n"),
        "W315"
    ));
    // The citation's date is not the event's.
    assert!(!has(
        &wrap551("0 @I1@ INDI\n1 NAME Blai /A/\n1 BIRT\n2 DATE 1801\n1 DEAT\n2 AGE 20y\n2 SOUR x\n3 DATA\n4 DATE 1850\n"),
        "W315"
    ));
}

#[test]
fn w315_reads_the_spouses_ages_and_the_tolerance() {
    let fam = |husb: &str, wife: &str| {
        wrap551(&format!(
            "0 @I1@ INDI\n1 NAME Blai /A/\n1 BAPM\n2 DATE 1801\n1 FAMS @F1@\n\
             0 @I2@ INDI\n1 NAME Vicenta /B/\n1 BIRT\n2 DATE 1805\n1 FAMS @F1@\n\
             0 @F1@ FAM\n1 HUSB @I1@\n1 WIFE @I2@\n1 MARR\n2 DATE 1830\n\
             2 HUSB\n3 AGE {husb}\n2 WIFE\n3 AGE {wife}\n"
        ))
    };
    assert!(!has(&fam("29y", "25y"), "W315"));
    let people = |g: &str| -> Vec<String> {
        lint_str(g)
            .diags
            .into_iter()
            .filter(|d| d.code == "W315")
            .map(|d| d.msg[..4].to_string())
            .collect()
    };
    // The husband has only a baptism date.
    assert_eq!(people(&fam("20y", "25y")), ["@I1@"]);
    assert_eq!(people(&fam("29y", "40y")), ["@I2@"]);
    // A family with no husband link has nobody to compare.
    let orphan = wrap551("0 @F1@ FAM\n1 MARR\n2 DATE 1830\n2 HUSB\n3 AGE 20y\n");
    assert!(!has(&orphan, "W315"));
    // Tolerance.
    let g = death_at("5 MAR 1801", "9 JUN 1850", "42y");
    assert!(!has_thr(&g, "W315", "age-tolerance = 7\n"));
    assert!(has_thr(
        &death_at("5 MAR 1801", "9 JUN 1850", "47y"),
        "W315",
        "age-tolerance = 0\n"
    ));
}

#[test]
fn w714_exact_date_without_any_source() {
    let g = |extra: &str| {
        wrap551(&format!(
            "0 @I1@ INDI\n1 NAME Blai /A/\n1 BIRT\n2 DATE 5 MAR 1801\n1 DEAT\n2 DATE 9 JUN 1850\n{extra}"
        ))
    };
    let hits: Vec<_> = lint_str_with_hygiene(&g(""));
    assert_eq!(
        hits,
        ["@I1@: exact date for BIRT, DEAT but no source, image or note in the record"]
    );
    assert!(!has(&g(""), "W714"), "opt-in");
    // Anything that can say where the date comes from is enough.
    for extra in [
        "2 SOUR @S1@\n",
        "1 OBJE\n2 FILE a.jpg\n",
        "1 NOTE From the parish book\n",
    ] {
        assert!(!has_with(&g(extra), "W714", "hygiene"), "{extra}");
    }
    // Year only, approximate, or an event outside the list.
    for body in [
        "1 BIRT\n2 DATE 1801\n",
        "1 BIRT\n2 DATE ABT 5 MAR 1801\n",
        "1 OCCU Weaver\n2 DATE 5 MAR 1801\n",
    ] {
        let g = wrap551(&format!("0 @I1@ INDI\n1 NAME Blai /A/\n{body}"));
        assert!(!has_with(&g, "W714", "hygiene"), "{body}");
    }
    let fam = wrap551("0 @F1@ FAM\n1 MARR\n2 DATE 5 MAR 1801\n");
    assert!(has_with(&fam, "W714", "hygiene"));
    // One record's source does not cover the next one.
    let two = wrap551(
        "0 @I1@ INDI\n1 NAME Blai /A/\n1 NOTE x\n0 @I2@ INDI\n1 NAME Lluc /A/\n1 BIRT\n2 DATE 5 MAR 1801\n",
    );
    assert!(has_with(&two, "W714", "hygiene"));
}

fn lint_str_with_hygiene(g: &str) -> Vec<String> {
    let cfg = gedlint::parse_config("[lints]\npresets = [\"recommended\", \"hygiene\"]\n").unwrap();
    gedlint::lint_str_with(g, &cfg)
        .diags
        .into_iter()
        .filter(|d| d.code == "W714" || d.code == "W715")
        .map(|d| d.msg)
        .collect()
}

#[test]
fn w715_burial_date_in_the_death_field() {
    let g = |date: &str, rest: &str| {
        wrap551(&format!(
            "0 @I1@ INDI\n1 NAME Blai /A/\n1 DEAT\n2 DATE {date}\n{rest}"
        ))
    };
    let hit = |date: &str, rest: &str| has_with(&g(date, rest), "W715", "hygiene");
    let day = "9 JUN 1850";
    assert_eq!(
        lint_str_with_hygiene(&g(day, "1 NOTE Buried in the old churchyard\n")),
        ["@I1@: death on 9 JUN 1850 but the text speaks only of a burial"]
    );
    assert!(!has(&g(day, "1 NOTE Buried here\n"), "W715"), "opt-in");
    // Other languages, accents, a word split by CONC, a source's text.
    assert!(hit(day, "1 NOTE fou enterrat al vas de la família\n"));
    assert!(hit(day, "1 NOTE se le dio SEPULTURA\n"));
    assert!(hit(day, "1 NOTE ha donat sepul\n2 CONC tura al cadaver\n"));
    assert!(hit(day, "1 NOTE Llibre 3\n2 CONT inhumació\n"));
    assert!(hit(day, "1 SOUR @S1@\n2 DATA\n3 TEXT sepultus est\n"));
    // The text also speaks of the death.
    assert!(!hit(day, "1 NOTE Morí ahir i fou enterrat avui\n"));
    assert!(!hit(day, "1 NOTE died on the 8th, buried on the 9th\n"));
    // No text on the matter, a burial event, or no exact day.
    assert!(!hit(day, "1 NOTE Weaver\n"));
    assert!(!hit(day, "1 NOTE Buried here\n1 BURI\n2 DATE 9 JUN 1850\n"));
    assert!(!hit("1850", "1 NOTE Buried here\n"));
    assert!(!hit("ABT 9 JUN 1850", "1 NOTE Buried here\n"));
}
