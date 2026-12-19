//! The release check of the family's RELEASING §4: run `repair`, every fix
//! approved, over a library of books read in place (epub-test-books at its
//! latest release), and flag
//!
//! - a book whose verdict gets worse (valid < errors < fatal), and
//! - a book where a character of the original becomes U+FFFD or disappears:
//!   a verdict alone passes a book whose `é` became U+FFFD and whose one error
//!   went away (ePubLift/epublift#81), and
//! - a book where a character appears that the original holds nowhere: 0.52.0
//!   turned a bare `&lang=` in an `href` into `〈=` (U+2329; epubsana#11) with
//!   the text unchanged and no character lost.
//!
//! The whole entry is counted, markup included. Attribute values are also
//! counted by themselves, because a character can be new to them and still
//! occur elsewhere in the book: epub-test-books' EPUB 2 copy of #11 names
//! `〈` in its own prose, so only its `href` shows the new character. A
//! legitimate fix can add a character too (an
//! entity written out, a transcode, a closing brace): such a book is looked at
//! and then listed, with the characters and why, in `test_books_reviewed.tsv`.
//! The list passes only those new characters in that book; it never passes a
//! worse verdict, a U+FFFD or a lost character. An entry that no longer fires
//! is reported as stale.
//!
//! Characters are counted over every text entry of the book (markup, package,
//! NCX, CSS), after NFC and after numeric character references are read, so a
//! repair that composes `u` + U+0308 into `ü` or writes a character as a
//! reference is not a loss. The DOCTYPE is not text: reducing an obsolete one
//! to `<!DOCTYPE html>` loses no character of the book. A byte that is not UTF-8 is read as itself
//! (`Workspace::get_text`) and does not count, nor do control characters (the
//! NULs of a UTF-16 file read as bytes): what a transcode does to them shows as
//! U+FFFD or as a lost character of its own.
//!
//!   cargo run --release --example test_books -- <dir>
//!
//! One line per flagged book, then `N books, M flagged, K invalid -> valid`.
//! `--valid-again` also lists each book whose verdict went from errors or
//! fatal to valid. Exit status 1 if any book is flagged; a book that cannot be
//! loaded is listed and does not fail (the library ships some on purpose).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use epubsana::{Confirmer, Decision, Goal, Policy, ProposedFix, Workspace, repair};
use epubveri::report::{Report, Severity};
use unicode_normalization::UnicodeNormalization;

struct ApproveAll;
impl Confirmer for ApproveAll {
    fn decide(&mut self, _f: &ProposedFix) -> Decision {
        Decision::Approve
    }
}

/// 0 valid, 1 errors, 2 fatal.
fn verdict(r: &Report) -> u8 {
    let has = |s| r.messages.iter().any(|m| m.severity == s);
    if has(Severity::Fatal) {
        2
    } else if has(Severity::Error) {
        1
    } else {
        0
    }
}

const VERDICT: [&str; 3] = ["valid", "errors", "fatal"];

fn is_text_entry(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        ".xhtml", ".html", ".htm", ".opf", ".ncx", ".svg", ".css", ".xml", ".smil",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

/// `text` with every `&#…;` reference read as its character.
fn read_numeric_refs(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("&#") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        let decoded = after.find(';').and_then(|end| {
            let body = &after[..end];
            let n = match body.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => body.parse().ok(),
            }?;
            Some((char::from_u32(n)?, end))
        });
        match decoded {
            Some((c, end)) => {
                out.push(c);
                rest = &after[end + 1..];
            }
            None => {
                out.push_str("&#");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `text` without its `<!DOCTYPE …>`, internal subset included.
fn without_doctype(text: &str) -> String {
    let Some(start) = text.find("<!DOCTYPE") else {
        return text.to_string();
    };
    let rest = &text[start..];
    let close = rest.find('>').unwrap_or(rest.len());
    let end = match rest.find('[') {
        Some(open) if open < close => rest.find("]>").map_or(rest.len(), |e| e + 2),
        _ => (close + 1).min(rest.len()),
    };
    format!("{}{}", &text[..start], &rest[end..])
}

/// What follows the first `end` in `r`, or nothing.
fn skip_past<'a>(r: &'a str, end: &str) -> &'a str {
    r.find(end).map_or("", |e| &r[e + end.len()..])
}

/// The attribute values of every start tag in `markup`, as written (quotes
/// removed, references not read). Comments, CDATA sections, processing
/// instructions and declarations hold no attribute.
fn attribute_values(markup: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = markup;
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        if rest.starts_with("!--") {
            rest = skip_past(rest, "-->");
            continue;
        }
        if rest.starts_with("![CDATA[") {
            rest = skip_past(rest, "]]>");
            continue;
        }
        if rest.starts_with(['!', '?', '/']) {
            rest = skip_past(rest, ">");
            continue;
        }
        // Inside a start tag: a quote opens a value only after `=`.
        let mut after_eq = false;
        while let Some(c) = rest.chars().next() {
            match c {
                '>' => {
                    rest = &rest[1..];
                    break;
                }
                '=' => after_eq = true,
                '"' | '\'' if after_eq => {
                    let body = &rest[1..];
                    let end = body.find(c).unwrap_or(body.len());
                    out.push(&body[..end]);
                    rest = body.get(end + 1..).unwrap_or("");
                    after_eq = false;
                    continue;
                }
                c if !c.is_whitespace() => after_eq = false,
                _ => {}
            }
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

fn is_markup_entry(name: &str) -> bool {
    is_text_entry(name) && !name.to_ascii_lowercase().ends_with(".css")
}

fn count_into(counts: &mut BTreeMap<char, usize>, text: &str) {
    for c in read_numeric_refs(text).nfc() {
        let stray = ('\u{10F000}'..='\u{10F0FF}').contains(&c);
        if !stray && !(c.is_control() && !matches!(c, '\t' | '\n' | '\r')) {
            *counts.entry(c).or_insert(0) += 1;
        }
    }
}

/// How often each character occurs in the book's text entries, and in the
/// attribute values of its markup entries alone.
fn characters(ws: &Workspace) -> (BTreeMap<char, usize>, BTreeMap<char, usize>) {
    let (mut counts, mut in_attributes) = (BTreeMap::new(), BTreeMap::new());
    let names: Vec<String> = ws.names().filter(|n| is_text_entry(n)).cloned().collect();
    for name in names {
        let Some(text) = ws.get_text(&name) else {
            continue;
        };
        let text = without_doctype(&text);
        count_into(&mut counts, &text);
        if is_markup_entry(&name) {
            for value in attribute_values(&text) {
                count_into(&mut in_attributes, value);
            }
        }
    }
    (counts, in_attributes)
}

fn collect_epubs(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let Ok(kind) = e.file_type() else { continue };
            let p = e.path();
            if kind.is_dir() {
                stack.push(p);
            } else if kind.is_file() && p.extension().is_some_and(|x| x == "epub") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Book (path under the library root) -> the new characters looked at and
/// passed there.
fn reviewed() -> BTreeMap<String, BTreeSet<char>> {
    let mut out = BTreeMap::new();
    for line in include_str!("test_books_reviewed.tsv").lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let mut cols = line.split('\t');
        let (Some(book), Some(chars)) = (cols.next(), cols.next()) else {
            panic!("test_books_reviewed.tsv: no characters column: {line}");
        };
        let chars = chars.split_whitespace().map(|u| {
            u.strip_prefix("U+")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .and_then(char::from_u32)
                .unwrap_or_else(|| panic!("test_books_reviewed.tsv: bad character {u}"))
        });
        out.entry(book.to_string())
            .or_insert_with(BTreeSet::new)
            .extend(chars);
    }
    out
}

struct Checked {
    problems: Vec<String>,
    /// New characters the reviewed list passed for this book.
    passed: BTreeSet<char>,
    valid_again: bool,
}

/// What is wrong with the repair of `bytes`, if anything. `allowed` are the
/// new characters already looked at in this book.
fn check(bytes: &[u8], allowed: &BTreeSet<char>) -> Result<Checked, String> {
    let mut ws = Workspace::load(bytes).map_err(|e| format!("load: {e}"))?;
    let before = verdict(&ws.detect().map_err(|e| format!("detect: {e}"))?);
    let (chars_before, attrs_before) = characters(&ws);
    repair(&mut ws, Goal::Valid, Policy::AskEach, &mut ApproveAll)
        .map_err(|e| format!("repair: {e}"))?;
    let out = ws.serialize().map_err(|e| format!("serialize: {e}"))?;
    let ws = Workspace::load(&out).map_err(|e| format!("reload: {e}"))?;
    let after = verdict(&ws.detect().map_err(|e| format!("redetect: {e}"))?);
    let (chars_after, attrs_after) = characters(&ws);

    let mut problems = Vec::new();
    if after > before {
        problems.push(format!(
            "verdict {} -> {}",
            VERDICT[before as usize], VERDICT[after as usize]
        ));
    }
    let count = |m: &BTreeMap<char, usize>, c| m.get(&c).copied().unwrap_or(0);
    let fffd = (
        count(&chars_before, '\u{FFFD}'),
        count(&chars_after, '\u{FFFD}'),
    );
    if fffd.1 > fffd.0 {
        problems.push(format!("U+FFFD {} -> {}", fffd.0, fffd.1));
    }
    let lost: Vec<String> = chars_before
        .keys()
        .filter(|&&c| count(&chars_after, c) == 0)
        .map(|c| format!("U+{:04X}", *c as u32))
        .collect();
    if !lost.is_empty() {
        problems.push(format!("lost {}", lost.join(" ")));
    }
    let (passed, new): (BTreeSet<char>, BTreeSet<char>) = chars_after
        .keys()
        .copied()
        .filter(|&c| c != '\u{FFFD}' && count(&chars_before, c) == 0)
        .partition(|c| allowed.contains(c));
    if !new.is_empty() {
        let new: Vec<String> = new.iter().map(|c| format!("U+{:04X}", *c as u32)).collect();
        problems.push(format!("new {}", new.join(" ")));
    }
    let (passed_in_attributes, new_in_attributes): (BTreeSet<char>, BTreeSet<char>) = attrs_after
        .keys()
        .copied()
        .filter(|&c| c != '\u{FFFD}' && count(&attrs_before, c) == 0 && count(&chars_before, c) > 0)
        .partition(|c| allowed.contains(c));
    if !new_in_attributes.is_empty() {
        let new: Vec<String> = new_in_attributes
            .iter()
            .map(|c| format!("U+{:04X}", *c as u32))
            .collect();
        problems.push(format!("new in attribute values {}", new.join(" ")));
    }
    Ok(Checked {
        problems,
        passed: passed.union(&passed_in_attributes).copied().collect(),
        valid_again: before > 0 && after == 0,
    })
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let list_valid_again = args.iter().any(|a| a == "--valid-again");
    let Some(root) = args.iter().find(|a| !a.starts_with("--")) else {
        eprintln!("usage: test_books [--valid-again] <dir>");
        return ExitCode::FAILURE;
    };
    let root = PathBuf::from(root);
    let reviewed = reviewed();
    let none = BTreeSet::new();
    let mut stale = reviewed.clone();
    println!(
        "epubsana {} / epubveri {}",
        env!("CARGO_PKG_VERSION"),
        epubveri::VERSION
    );
    let (mut books, mut flagged, mut valid_again) = (0usize, 0usize, 0usize);
    for p in collect_epubs(&root) {
        books += 1;
        let book = p.strip_prefix(&root).unwrap_or(&p).display().to_string();
        let allowed = reviewed.get(&book).unwrap_or(&none);
        let result = std::fs::read(&p)
            .map_err(|e| format!("read: {e}"))
            .and_then(|b| check(&b, allowed));
        if let Ok(c) = &result {
            if let Some(left) = stale.get_mut(&book) {
                left.retain(|ch| !c.passed.contains(ch));
            }
            if c.valid_again {
                valid_again += 1;
                if list_valid_again {
                    println!("{book}\tvalid again");
                }
            }
        }
        match result {
            Ok(c) if c.problems.is_empty() => {}
            Ok(c) => {
                flagged += 1;
                println!("{book}\t{}", c.problems.join("; "));
            }
            // A book the library ships broken on purpose may not load; that
            // is no regression of ours, but it is listed.
            Err(e) => println!("{book}\tnot checked: {e}"),
        }
    }
    for (book, chars) in stale.iter().filter(|(_, c)| !c.is_empty()) {
        let chars: Vec<String> = chars
            .iter()
            .map(|c| format!("U+{:04X}", *c as u32))
            .collect();
        println!(
            "stale in test_books_reviewed.tsv: {book}\t{}",
            chars.join(" ")
        );
    }
    println!("{books} books, {flagged} flagged, {valid_again} invalid -> valid");
    if flagged > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
