//! The fix registry: turn epubveri findings into [`ProposedFix`]es.
//!
//! Each fixer keys off an epubveri message `rule` (or an unambiguous `id`) and
//! builds a proposal, or declines (returns nothing) when it can't fix a finding
//! safely. The registry grows one carefully-argued entry at a time, in the order
//! real books ask for: what a fixer changes, why that is content-preserving, and
//! when it declines is specified in `docs/FIXERS.md` before it is coded.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ops::Range;

use epubveri::opf::resolve;
use epubveri::report::{Report, Severity, ViolationKind};
use epubveri::xmlext::is_xml_space;
use epubveri::xmlname::is_ncname;
use unicode_normalization::UnicodeNormalization;

use crate::{Change, Goal, ProposedFix, Tier, Workspace, entities};

/// Is this finding a schema violation of `kind`, under `rule`?
///
/// **The single place the schema-violation family is discriminated**, and the
/// reason it exists is that until epubveri 0.10.0 there was no way to do it
/// except by reading English. `opf.content_document.schema_violation` is not a
/// family but a whole grammar — 39,946 findings across 88 of the 385 shelf books
/// — so a fixer reaching into it has to say *which kind of violation* it repairs,
/// and six fixers used to do that with `text.starts_with(…)`.
///
/// That matching was not wrong and it failed safe: a reworded message makes a
/// fixer go quiet rather than edit the wrong node. But the wording moved twice in
/// two weeks, and each move was a silent loss of coverage nothing here could
/// detect. `violation_kind` is the same discriminant the RELAX NG engine computes
/// and used to discard (`veripublica/epubveri#85`), so this asks the detector
/// what it already knows instead of re-deriving it from a sentence.
///
/// **What it does not buy**, so nobody assumes otherwise: the kind is stable in
/// *name*, not in *assignment*. If a construct is ever reclassified — something
/// reported as `ElementNotAllowed` becoming `IncompleteContent` — the fixer goes
/// quiet exactly as a rewording used to make it. Rarer, and meaningful when it
/// happens, but the standing symptom check stands: **a fixer's proposal count
/// dropping to zero is the thing to chase.**
///
/// `None` is a decline. Upstream guarantees a kind-carrying rule always sets one,
/// so `None` here means the finding is outside this family.
fn is_schema_violation(m: &epubveri::report::Message, rule: &str, kind: ViolationKind) -> bool {
    m.rule == Some(rule) && m.violation_kind == Some(kind)
}

/// Build the ordered list of proposals for a detection [`Report`].
///
/// # The order is part of the contract, and it is currently an accident
///
/// `--dry-run` prints a 1-based index per proposal and `--apply 1,4` selects on
/// it, so a plugin's two-invocation workflow (show the plan, then apply part of
/// it) is only correct if the second run plans exactly as the first did.
///
/// **That holds today for a reason nothing enforces.** epubveri's `Report` was
/// non-deterministic until 0.9.27 — `items.values()` over a `HashMap`, whose
/// seed is per-process, decided the order findings arrived in, and 94 of 385
/// shelf books came out shuffled between runs. It never reached our output
/// because **every fixer here groups its findings through a `BTreeMap` or
/// `BTreeSet` before emitting**, which re-sorts arrival order away; the one
/// exception, `mimetype_packaging`, asks only whether an id is present at all.
/// Verified empirically as well: three separate processes over the 385-book
/// shelf produce byte-identical plans (`plan_order.rs` in dev-examples).
///
/// **So a new fixer that pushes a `ProposedFix` directly inside a
/// `for m in &report.messages` loop would silently reintroduce it** — same
/// proposals, different order, different `--apply` indices between two runs of
/// the same command. Group first, then emit. There is no test for this: the
/// failure needs two processes to show itself, which is exactly why the bug
/// upstream survived from the day its sort was written.
pub fn plan(report: &Report, ws: &Workspace, _goal: Goal) -> Vec<ProposedFix> {
    let mut fixes = Vec::new();
    // First, so that every later fix reads a transcoded file as the text it
    // is, not as UTF-8 with its non-ASCII bytes replaced.
    fixes.extend(charset_fixes(report, ws));
    fixes.extend(html_entities(report, ws));
    fixes.extend(entity_missing_semicolon(report, ws));
    fixes.extend(ncx_ncnames(report, ws));
    fixes.extend(ncx_duplicate_ids(report, ws));
    fixes.extend(ncx_play_order(report, ws));
    fixes.extend(ncx_navpoint_ids(report, ws));
    fixes.extend(fixed_version_attributes(report, ws));
    fixes.extend(spine_toc(report, ws));
    fixes.extend(reserved_manifest_items(report, ws));
    fixes.extend(modified_utc_designator(report, ws));
    fixes.extend(language_tag_separator(report, ws));
    fixes.extend(content_type_meta(report, ws));
    fixes.extend(ncx_dtb_uid(report, ws));
    fixes.extend(manifest_href_spaces(report, ws));
    fixes.extend(ncx_content_src_spaces(report, ws));
    fixes.extend(content_url_spaces(report, ws));
    fixes.extend(email_as_http_url(report, ws));
    fixes.extend(content_properties(report, ws));
    fixes.extend(missing_scripts(report, ws));
    fixes.extend(empty_titles(report, ws));
    fixes.extend(missing_titles(report, ws));
    fixes.extend(bare_text_in_body(report, ws));
    fixes.extend(anchor_name_attrs(report, ws));
    fixes.extend(br_clear_without_float(report, ws));
    fixes.extend(body_link_colors(report, ws));
    fixes.extend(viewport_name_case(report, ws));
    fixes.extend(adept_meta_value(report, ws));
    fixes.extend(svg_attribute_case(report, ws));
    fixes.extend(svg_element_case(report, ws));
    fixes.extend(dir_case(report, ws));
    fixes.extend(empty_lang_attrs(report, ws));
    fixes.extend(lang_xmllang_mismatch(report, ws));
    fixes.extend(doctype_html5(report, ws));
    fixes.extend(doctype_xhtml11(report, ws));
    fixes.extend(manifest_dangling_items(report, ws));
    fixes.extend(spine_dangling_itemrefs(report, ws));
    fixes.extend(spine_duplicate_itemrefs(report, ws));
    fixes.extend(guide_dangling_references(report, ws));
    fixes.extend(guide_duplicate_references(report, ws));
    fixes.extend(guide_dangling_fragments(report, ws));
    fixes.extend(content_document_invalid_ids(report, ws));
    fixes.extend(content_document_duplicate_ids(report, ws));
    fixes.extend(reference_wrong_path(report, ws));
    fixes.extend(ncx_src_wrong_path(report, ws));
    fixes.extend(fragment_wrong_path(report, ws));
    fixes.extend(package_identifier(report, ws));
    fixes.extend(package_version(report, ws));
    fixes.extend(nested_anchors(report, ws));
    fixes.extend(nested_lists_in_lists(report, ws));
    fixes.extend(wbr_in_epub2(report, ws));
    fixes.extend(epub3_attrs_in_epub2_package(report, ws));
    fixes.extend(empty_dc_date(report, ws));
    fixes.extend(empty_metadata_element(report, ws));
    fixes.extend(empty_extra_identifier(report, ws));
    fixes.extend(non_preferred_media_type(report, ws));
    fixes.extend(html_media_type(report, ws));
    fixes.extend(image_media_type(report, ws));
    fixes.extend(font_face_missing_target(report, ws));
    fixes.extend(css_unterminated(report, ws));
    fixes.extend(css_missing_image(report, ws));
    fixes.extend(css_direction_ltr(report, ws));
    fixes.extend(navdoc_empty_navs(report, ws));
    fixes.extend(mimetype_packaging(report, ws));
    fixes.extend(mimetype_content(report, ws));
    fixes.extend(empty_directories(report, ws));
    // Future fixers append here, in a sensible confirm order — and in
    // `handled_rules()` below.
    debug_assert!(
        fixes.iter().all(|f| {
            f.addresses_rule
                .is_some_and(|r| handled_rules().contains(&r))
                && report
                    .messages
                    .iter()
                    .any(|m| m.id == f.addresses_id && m.rule == f.addresses_rule)
        }),
        "a proposal names a finding the report does not hold, or an unlisted rule: {:?}",
        fixes
            .iter()
            .map(|f| (f.fix_id, &f.addresses_id, f.addresses_rule))
            .collect::<Vec<_>>()
    );
    fixes
}

/// Every epubveri `rule` some fixer in the registry knows how to address.
///
/// **"Knows how to" is not "will".** A rule listed here may still be declined on
/// a given book — that is the normal case, not the exception, and the two must
/// never be conflated: a rule missing from this list is a *coverage* gap, while a
/// listed rule that proposes nothing is a *decision*. Reading a plan's output
/// alone cannot tell them apart (a fixer that declines everywhere looks exactly
/// like a fixer that does not exist), which is precisely the confusion that made
/// this list necessary.
///
/// **Keep this in sync with [`plan`].** In a debug build `plan` asserts that every
/// proposal names a finding of the report it was planned from, under a rule
/// listed here. So a key epubveri renames or adds fails the tests instead of
/// leaving a proposal with the wrong rule and severity.
pub fn handled_rules() -> &'static [&'static str] {
    &[
        "css.charset.not_utf8_or_utf16",
        "css.encoding.utf32",
        "css.font_face.missing_target",
        "css.property.direction_or_bidi",
        "css.stylesheet.unterminated",
        "css.url.missing_resource",
        "htm.doctype.epub2_unrecognized_public_id",
        "htm.doctype.epub3_obsolete_public_id",
        "htm.entity.missing_semicolon",
        "htm.entity.undeclared",
        "htm.epub2_dom.nested_anchor",
        "htm.obsolete_attribute",
        "layout.viewport.missing_meta",
        "navdoc.ol.empty",
        "ncx.ids.duplicate_id",
        "ncx.ids.invalid_ncname",
        "ncx.play_order.duplicate",
        "ncx.play_order.gap",
        "ncx.play_order.no_origin",
        "ncx.play_order.target_mismatch",
        // One shape inside it: a `navPoint` with no `id`.
        "ncx.schema_violation",
        "ncx.uid.package_identifier_mismatch",
        "ocf.container.empty_directory",
        "ocf.container.schema_violation",
        "ocf.meta_inf.publication_resource",
        "ocf.mimetype.extra_field",
        "ocf.mimetype.not_first_entry",
        "ocf.mimetype.not_stored_uncompressed",
        "ocf.mimetype.wrong_content",
        "opf.content_document.dangling_fragment",
        "opf.content_document.duplicate_id",
        "opf.content_document.empty_title",
        "opf.content_document.head_missing_title",
        "opf.content_document.invalid_content_type_meta",
        "opf.content_document.lang_xmllang_mismatch",
        // One shape inside it: an interior space.
        "opf.content_document.malformed_absolute_url",
        "opf.content_document.malformed_relative_url",
        "opf.content_document.no_interactive_in_a__a",
        "opf.content_document.property_used_undeclared",
        "opf.content_document.reference_missing_resource",
        // Several shapes inside it, each matched on its kind and params.
        "opf.content_document.schema_violation",
        "opf.encoding.declared_non_utf8",
        "opf.guide.duplicate_reference",
        "opf.guide.reference_fragment_not_defined",
        "opf.guide.reference_missing_resource",
        "opf.language.invalid_tag",
        "opf.manifest.mimetype_listed",
        // One shape inside it: a core image declared as another core image.
        "opf.manifest_item.declared_media_type_mismatch",
        "opf.manifest_item.missing_resource",
        "opf.manifest_item.non_preferred_media_type",
        "opf.manifest_item.references_package",
        "opf.manifest_item.text_html_media_type",
        "opf.manifest_item.unencoded_space_in_href",
        "opf.metadata.date_invalid",
        "opf.metadata.empty_element",
        "opf.metadata.invalid_dcterms_modified",
        "opf.ncx.content_src_missing_resource",
        "opf.ncx.content_src_unencoded_space",
        "opf.package.dc_value_not_empty",
        "opf.package.opf_identifier_not_empty",
        "opf.package.schema_violation",
        "opf.package.unique_identifier_unresolved",
        "opf.package.unrecognized_version",
        "opf.spine.duplicate_itemref",
        "opf.spine.itemref_idref_not_in_manifest",
        "opf.spine.missing_toc_epub2",
        "opf.spine.non_content_no_fallback",
        "opf.spine.toc_idref_not_in_manifest",
        "opf.spine.toc_media_type_not_ncx",
        "svg.attributes.attribute_not_allowed",
        "svg.elements.element_not_allowed",
        "xml.encoding.declared_non_utf8",
    ]
}

/// The severity epubveri gave the finding a fixer addresses — a fix inherits it
/// verbatim (FORMATS.md §1.3). epubveri pushes a given `rule` at one severity,
/// so the first matching message speaks for the whole group; the fallback never
/// fires in practice (a fixer is only built from findings that are present) and
/// is deliberately the invalidating value, never a flattering one.
fn addressed_severity(report: &Report, id: &str, rule: Option<&str>) -> Severity {
    report
        .messages
        .iter()
        .find(|m| m.id == id && m.rule == rule)
        .map(|m| m.severity)
        .unwrap_or(Severity::Error)
}

/// `RSC-016` / `htm.entity.undeclared`: XHTML referencing HTML named entities
/// (`&nbsp;`, `&mdash;`, …) without a DTD. Grouped **per file** (one proposal
/// per document, not one per occurrence — a book can have thousands), replacing
/// each known entity with the character it denotes. Entities we don't map are
/// left untouched (they remain flagged — we never guess). Pure `AutoSafe`.
fn html_entities(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // file -> (entity name -> occurrence count), only for entities we can map.
    let mut by_file: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    for m in &report.messages {
        if m.rule != Some("htm.entity.undeclared") {
            continue;
        }
        let (Some(file), Some(name)) = (m.location.as_deref(), m.params.first()) else {
            continue;
        };
        if entities::lookup(name).is_none() {
            continue; // unknown entity — leave it alone, don't propose a guess
        }
        *by_file
            .entry(file.to_string())
            .or_default()
            .entry(name.clone())
            .or_insert(0) += 1;
    }

    let mut fixes = Vec::new();
    for (file, ents) in by_file {
        // Skip if the file isn't actually present as text (defensive).
        if ws.get_text(&file).is_none() {
            continue;
        }
        let distinct = ents.len();
        let total: usize = ents.values().sum();

        let preview: Vec<Change> = ents
            .iter()
            .map(|(name, count)| {
                let repl = entities::lookup(name).map(String::from).unwrap_or_default();
                Change {
                    path: file.clone(),
                    note: format!("replace &{name}; → '{repl}' ({count}×)"),
                }
            })
            .collect();

        // The replacement pairs, applied by re-reading the file at apply time
        // (robust to any earlier edit).
        let repls: Vec<(String, String)> = ents
            .keys()
            .map(|name| {
                let ch = entities::lookup(name).unwrap();
                (format!("&{name};"), ch.to_string())
            })
            .collect();
        let file_for_apply = file.clone();

        let summary = ents.keys().cloned().collect::<Vec<_>>().join(", ");

        fixes.push(ProposedFix {
            fix_id: "fix.html_entities",
            addresses_id: "RSC-016".to_string(),
            addresses_rule: Some("htm.entity.undeclared"),
            addresses_severity: addressed_severity(
                report,
                "RSC-016",
                Some("htm.entity.undeclared"),
            ),
            tier: Tier::AutoSafe,
            title: format!(
                "Map {distinct} undeclared HTML entit{} ({total}×) to characters in {file} ({summary})",
                if distinct == 1 { "y" } else { "ies" },
            ),
            rationale:
                "These are standard HTML named entities used in XHTML without a DTD that declares \
                 them. Replacing each with the exact character it denotes is content-preserving and \
                 removes the undeclared-entity error."
                    .to_string(),
            preview,
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(mut text) = ws.get_text(&file_for_apply) {
                    for (from, to) in &repls {
                        text = text.replace(from, to.as_str());
                    }
                    ws.set_text(&file_for_apply, text);
                }
            }),
        });
    }
    fixes
}

/// The XML-predefined entities: their denoted character is the bare delimiter
/// itself, so an unterminated one is closed with `;`, never substituted.
const PREDEFINED_ENTITIES: [&str; 5] = ["amp", "lt", "gt", "quot", "apos"];

/// The replacement for an unterminated `&name`, or `None` to decline: the denoted
/// character when we map the name, `&name;` (close it) for a predefined entity,
/// nothing for an unrecognized name (never guessed).
fn missing_semicolon_replacement(name: &str) -> Option<String> {
    if let Some(ch) = entities::lookup(name) {
        Some(ch.to_string())
    } else if PREDEFINED_ENTITIES.contains(&name) {
        Some(format!("&{name};"))
    } else {
        None
    }
}

/// Replace every unterminated `&name` in `text` with `replacement`. A match
/// counts only where the character right after the name is neither `;` (already
/// terminated) nor a name character (`&notin;` is not an unterminated `&not`), so
/// correct references and longer entities are never touched.
fn replace_unterminated_entity(text: &str, name: &str, replacement: &str) -> String {
    let needle = format!("&{name}");
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(&needle) {
        let after = &rest[i + needle.len()..];
        let next = after.chars().next();
        let terminated = next == Some(';');
        let name_continues = next.is_some_and(|c| c.is_ascii_alphanumeric());
        out.push_str(&rest[..i]);
        if terminated || name_continues {
            // Not our unterminated ref — keep it verbatim and move past the `&`
            // so we don't rescan and loop.
            out.push('&');
            rest = &rest[i + 1..];
        } else {
            out.push_str(replacement);
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// `RSC-016` / `htm.entity.missing_semicolon`: a named entity reference lacking
/// its closing `;` (`&nbsp` for `&nbsp;`). A `&` not closed by `;` is not
/// well-formed XML, so this is **fatal** — the document does not open — the same
/// stakes as [`html_entities`], and the sibling that completes the `htm.entity`
/// family. epubveri reports the recognized name in `params[0]`; grouped per file.
///
/// A mapped entity is replaced by the character it denotes (closes and resolves
/// it at once, DTD or not); a predefined entity (`amp`/`lt`/`gt`/`quot`/`apos`),
/// whose character *is* the bare delimiter, is closed with `;` instead;
/// an unrecognized name is declined. `AutoSafe`.
fn entity_missing_semicolon(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // file -> (name -> occurrence count), only for names we can repair.
    let mut by_file: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    for m in &report.messages {
        if m.rule != Some("htm.entity.missing_semicolon") {
            continue;
        }
        let (Some(file), Some(name)) = (m.location.as_deref(), m.params.first()) else {
            continue;
        };
        if missing_semicolon_replacement(name).is_none() {
            continue; // unrecognized — never guessed
        }
        *by_file
            .entry(file.to_string())
            .or_default()
            .entry(name.clone())
            .or_insert(0) += 1;
    }

    let mut fixes = Vec::new();
    for (file, names) in by_file {
        if ws.get_text(&file).is_none() {
            continue;
        }
        let distinct = names.len();
        let total: usize = names.values().sum();

        let preview: Vec<Change> = names
            .iter()
            .map(|(name, count)| {
                let repl = missing_semicolon_replacement(name).unwrap_or_default();
                Change {
                    path: file.clone(),
                    note: format!("close &{name} → \"{repl}\" ({count}×)"),
                }
            })
            .collect();

        let repls: Vec<(String, String)> = names
            .keys()
            .map(|name| (name.clone(), missing_semicolon_replacement(name).unwrap()))
            .collect();
        let file_for_apply = file.clone();
        let summary = names.keys().cloned().collect::<Vec<_>>().join(", ");

        fixes.push(ProposedFix {
            fix_id: "fix.entity_missing_semicolon",
            addresses_id: "RSC-016".to_string(),
            addresses_rule: Some("htm.entity.missing_semicolon"),
            addresses_severity: addressed_severity(
                report,
                "RSC-016",
                Some("htm.entity.missing_semicolon"),
            ),
            tier: Tier::AutoSafe,
            title: format!(
                "Close {distinct} unterminated entity reference{} ({total}×) in {file} ({summary})",
                if distinct == 1 { "" } else { "s" },
            ),
            rationale:
                "A named entity reference without its closing ';' is not well-formed XML, so the \
                 document does not open. Each recognized name is replaced by the character it \
                 denotes (which needs no DTD), or — for the XML-predefined entities, whose \
                 character is the bare delimiter itself — closed with the missing ';'. Only the \
                 unterminated occurrences are touched; a correct reference is left alone."
                    .to_string(),
            preview,
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(mut text) = ws.get_text(&file_for_apply) {
                    for (name, repl) in &repls {
                        text = replace_unterminated_entity(&text, name, repl);
                    }
                    ws.set_text(&file_for_apply, text);
                }
            }),
        });
    }
    fixes
}

/// The one correct EPUB 2 XHTML content-document DOCTYPE.
const CANONICAL_XHTML11_DOCTYPE: &str = "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\" \
     \"http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd\">";

/// The byte range of the document's `<!DOCTYPE …>` declaration, bounded by the
/// DOCTYPE's own closing `>` — after a `[ … ]` internal subset if one is present,
/// never a `>` or `[` that belongs to the body. (The bound-by-the-DOCTYPE
/// discipline is the lesson of epubveri's bracket bug: a footnote `[1]` in the
/// body must not be mistaken for an internal subset.) `None` if absent.
fn doctype_span(text: &str) -> Option<Range<usize>> {
    let start = text.find("<!DOCTYPE")?;
    let rest = &text[start..];
    let gt = rest.find('>')?;
    let end_rel = match rest.find('[') {
        // An internal subset opens before the first `>`: the declaration really
        // ends at the first `>` after the matching `]`.
        Some(b) if b < gt => {
            let close = b + rest[b..].find(']')?;
            close + rest[close..].find('>')?
        }
        _ => gt,
    };
    Some(start..start + end_rel + 1)
}

/// `HTM-004` / `htm.doctype.epub3_obsolete_public_id`: an EPUB 3 content document
/// whose DOCTYPE carries a `PUBLIC` identifier. HTML5 has exactly one legal
/// doctype, `<!DOCTYPE html>`, so any public/system identifier is obsolete —
/// reduce the whole declaration to that. A doctype declares no content, so this
/// changes nothing a reader sees. Declines when the DOCTYPE has an internal
/// subset (`[ … ]`) — those declarations (entities) may be in use and HTML5's
/// doctype cannot carry them. No `params`; the DOCTYPE is located by scan.
/// `AutoSafe`.
fn doctype_html5(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let files: BTreeSet<&str> = report
        .messages
        .iter()
        .filter(|m| m.rule == Some("htm.doctype.epub3_obsolete_public_id"))
        .filter_map(|m| m.location.as_deref())
        .collect();

    let mut fixes = Vec::new();
    for file in files {
        let Some(text) = ws.get_text(file) else {
            continue;
        };
        let Some(span) = doctype_span(&text) else {
            continue;
        };
        if text[span.clone()].contains('[') {
            continue; // internal subset — leave it for a human
        }

        let file_for_apply = file.to_string();
        fixes.push(ProposedFix {
            fix_id: "fix.doctype_html5",
            addresses_id: "HTM-004".to_string(),
            addresses_rule: Some("htm.doctype.epub3_obsolete_public_id"),
            addresses_severity: addressed_severity(
                report,
                "HTM-004",
                Some("htm.doctype.epub3_obsolete_public_id"),
            ),
            tier: Tier::AutoSafe,
            title: format!("Reduce the obsolete DOCTYPE in {file} to <!DOCTYPE html>"),
            rationale:
                "HTML5 has exactly one legal doctype, <!DOCTYPE html>; an EPUB 3 document's \
                 PUBLIC identifier is obsolete. A doctype declares no content, so reducing it \
                 changes nothing a reader sees and clears the finding. The document's markup is \
                 untouched."
                    .to_string(),
            preview: vec![Change {
                path: file.to_string(),
                note: "DOCTYPE → <!DOCTYPE html>".to_string(),
            }],
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&file_for_apply)
                    && let Some(span) = doctype_span(&text)
                    && !text[span.clone()].contains('[')
                {
                    let mut out = String::with_capacity(text.len());
                    out.push_str(&text[..span.start]);
                    out.push_str("<!DOCTYPE html>");
                    out.push_str(&text[span.end..]);
                    ws.set_text(&file_for_apply, out);
                }
            }),
        });
    }
    fixes
}

/// `HTM-004` / `htm.doctype.epub2_unrecognized_public_id`: an EPUB 2 content
/// document whose DOCTYPE is not one EPUB 2 recognizes (XHTML 1.1 or OEB 1.2).
///
/// **Deliberately narrow.** The recognized set is only XHTML 1.1, so this finding
/// also fires on a document declaring a *different, legitimate* DTD — XHTML 1.0, a
/// bare `<!DOCTYPE html>`, OEB. Relabeling those to 1.1 is not a safe rename (1.0
/// permits constructs 1.1 removed, e.g. `name=` anchors), and proving a document
/// is already valid 1.1 is the detector's job, not ours. So the fixer canonicalizes
/// **only** a malformed XHTML 1.1 identifier — one whose text names XHTML 1.1 (or
/// the `xhtml11.dtd` system id) but mistypes the exact recognized string — where
/// the author's intent is unambiguous. Anything else is declined and stays
/// reported. `ConfirmNeeded` (it edits the declared document type).
fn doctype_xhtml11(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let files: BTreeSet<&str> = report
        .messages
        .iter()
        .filter(|m| m.rule == Some("htm.doctype.epub2_unrecognized_public_id"))
        .filter_map(|m| m.location.as_deref())
        .collect();

    let mut fixes = Vec::new();
    for file in files {
        let Some(text) = ws.get_text(file) else {
            continue;
        };
        let Some(span) = doctype_span(&text) else {
            continue;
        };
        if !is_malformed_xhtml11(&text[span.clone()]) {
            continue; // a genuinely different DTD — never relabel it
        }

        let file_for_apply = file.to_string();
        fixes.push(ProposedFix {
            fix_id: "fix.doctype_xhtml11",
            addresses_id: "HTM-004".to_string(),
            addresses_rule: Some("htm.doctype.epub2_unrecognized_public_id"),
            addresses_severity: addressed_severity(
                report,
                "HTM-004",
                Some("htm.doctype.epub2_unrecognized_public_id"),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!("Canonicalize the malformed XHTML 1.1 DOCTYPE in {file}"),
            rationale:
                "The DOCTYPE names XHTML 1.1 but mistypes the exact identifier EPUB 2 requires, so \
                 the author's intent is unambiguous and the canonical form is the one correct \
                 spelling. A document declaring a genuinely different DTD is declined instead, \
                 since relabeling it would assert a content model epubsana cannot verify."
                    .to_string(),
            preview: vec![Change {
                path: file.to_string(),
                note: "DOCTYPE → canonical XHTML 1.1".to_string(),
            }],
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&file_for_apply)
                    && let Some(span) = doctype_span(&text)
                    && is_malformed_xhtml11(&text[span.clone()])
                {
                    let mut out = String::with_capacity(text.len());
                    out.push_str(&text[..span.start]);
                    out.push_str(CANONICAL_XHTML11_DOCTYPE);
                    out.push_str(&text[span.end..]);
                    ws.set_text(&file_for_apply, out);
                }
            }),
        });
    }
    fixes
}

/// A DOCTYPE that clearly *intends* XHTML 1.1 but isn't the exact recognized
/// identifier: it names the 1.1 version, or points at the `xhtml11.dtd`, yet
/// (having been flagged) doesn't carry the canonical string. An internal subset
/// declines it — canonicalizing would drop `[ … ]` declarations that may be used.
fn is_malformed_xhtml11(doctype: &str) -> bool {
    if doctype.contains('[') {
        return false;
    }
    let names_11 =
        doctype.to_ascii_uppercase().contains("XHTML 1.1") || doctype.contains("xhtml11.dtd");
    names_11 && !doctype.contains("-//W3C//DTD XHTML 1.1//EN")
}

/// `RSC-005` / `ncx.ids.invalid_ncname`: an `id` attribute in the NCX that is
/// not a valid XML NCName. Real corpus (25 books, 631×) shows two shapes, both
/// really UUIDs: raw UUIDs that start with a digit (`51100e1e-…`) and
/// brace-wrapped GUIDs (`{0F5794B8-…}`). NCX ids are never IDREF targets in an
/// EPUB — confirmed on the corpus, each bad id occurs exactly once
/// container-wide — so making them valid needs **no reference rewriting**.
/// Grouped per NCX file; `ConfirmNeeded` (a visible id change, so the user
/// approves it — unlike the invisible entity mapping).
fn ncx_ncnames(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // file -> ordered, de-duplicated bad ids (from params[0]).
    let mut by_file: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for m in &report.messages {
        if m.rule != Some("ncx.ids.invalid_ncname") {
            continue;
        }
        let (Some(file), Some(bad)) = (m.location.as_deref(), m.params.first()) else {
            continue;
        };
        let list = by_file.entry(file.to_string()).or_default();
        if !list.contains(bad) {
            list.push(bad.clone());
        }
    }

    let mut fixes = Vec::new();
    for (file, bad_ids) in by_file {
        let Some(text) = ws.get_text(&file) else {
            continue;
        };
        let mut used = existing_ids(&text);

        let mut renames: Vec<(String, String)> = Vec::new();
        for bad in &bad_ids {
            // Only touch an id whose attribute occurs exactly once, so the
            // surgical replace is unambiguous (declines duplicates / oddities).
            if attr_occurrences(&text, bad) != 1 {
                continue;
            }
            let Some(base) = sanitize_ncname(bad) else {
                continue; // nothing valid to preserve — never guess
            };
            let new = make_unique(base, &used);
            used.insert(new.clone());
            renames.push((bad.clone(), new));
        }
        if renames.is_empty() {
            continue;
        }

        let preview: Vec<Change> = renames
            .iter()
            .map(|(bad, new)| Change {
                path: file.clone(),
                note: format!("rename NCX id \"{bad}\" → \"{new}\""),
            })
            .collect();

        let n = renames.len();
        let renames_for_apply = renames.clone();
        let file_for_apply = file.clone();

        fixes.push(ProposedFix {
            fix_id: "fix.ncx_ncnames",
            addresses_id: "RSC-005".to_string(),
            addresses_rule: Some("ncx.ids.invalid_ncname"),
            addresses_severity: addressed_severity(
                report,
                "RSC-005",
                Some("ncx.ids.invalid_ncname"),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!(
                "Make {n} invalid NCX id{} a valid XML NCName in {file}",
                if n == 1 { "" } else { "s" },
            ),
            rationale:
                "An `id` in the NCX must be a valid XML NCName (it may not start with a digit, \
                 nor contain characters like '{', '}' or ':'). NCX ids are not referenced by \
                 IDREF anywhere in an EPUB, so sanitizing the value is content-preserving and \
                 clears the error without touching any reference."
                    .to_string(),
            preview,
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(mut text) = ws.get_text(&file_for_apply) {
                    for (bad, new) in &renames_for_apply {
                        if let Some(updated) = replace_id_attr(&text, bad, new) {
                            text = updated;
                        }
                    }
                    ws.set_text(&file_for_apply, text);
                }
            }),
        });
    }
    fixes
}

/// `RSC-005` / `ncx.ids.duplicate_id`: two or more NCX elements share an `id`.
/// Keep the first occurrence; rename every later one to a fresh unique id (the
/// value suffixed `-2`, `-3`, … until unique). NCX ids are not IDREF targets, so
/// no reference is rewritten. Disjoint from [`ncx_ncnames`] by construction — that
/// fixer only touches ids occurring exactly once, a duplicate occurs more than
/// once — so plan-once is sound. `ConfirmNeeded` (a visible id change).
fn ncx_duplicate_ids(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // file -> ordered, de-duplicated reported id values.
    let mut by_file: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for m in &report.messages {
        if m.rule != Some("ncx.ids.duplicate_id") {
            continue;
        }
        let (Some(file), Some(dup)) = (m.location.as_deref(), m.params.first()) else {
            continue;
        };
        let list = by_file.entry(file.to_string()).or_default();
        if !list.contains(dup) {
            list.push(dup.clone());
        }
    }

    let mut fixes = Vec::new();
    for (file, dups) in by_file {
        let Some(text) = ws.get_text(&file) else {
            continue;
        };
        let mut used = existing_ids(&text);
        // Plan the fixed new-id per later occurrence, so apply is deterministic
        // and robust to any earlier edit of this NCX.
        let mut plan: Vec<(String, Vec<String>)> = Vec::new();
        for dup in &dups {
            let occ = attr_occurrences(&text, dup);
            if occ < 2 {
                continue; // stale finding — nothing duplicated
            }
            let news: Vec<String> = (1..occ)
                .map(|_| {
                    let new = make_unique(dup.clone(), &used);
                    used.insert(new.clone());
                    new
                })
                .collect();
            plan.push((dup.clone(), news));
        }
        if plan.is_empty() {
            continue;
        }

        let preview: Vec<Change> = plan
            .iter()
            .map(|(dup, news)| Change {
                path: file.clone(),
                note: format!(
                    "rename {} duplicate NCX id(s) \"{dup}\" → {news:?}",
                    news.len()
                ),
            })
            .collect();
        let n: usize = plan.iter().map(|(_, news)| news.len()).sum();
        let plan_for_apply = plan.clone();
        let file_for_apply = file.clone();

        fixes.push(ProposedFix {
            fix_id: "fix.ncx_duplicate_id",
            addresses_id: "RSC-005".to_string(),
            addresses_rule: Some("ncx.ids.duplicate_id"),
            addresses_severity: addressed_severity(report, "RSC-005", Some("ncx.ids.duplicate_id")),
            tier: Tier::ConfirmNeeded,
            title: format!(
                "Make {n} duplicate NCX id{} unique in {file}",
                if n == 1 { "" } else { "s" },
            ),
            rationale:
                "Two or more NCX elements share an id. The first keeps it; each later duplicate is \
                 renamed to a unique value. NCX ids are not referenced by IDREF anywhere in an \
                 EPUB, so this rewrites no reference and cannot introduce a dangling one."
                    .to_string(),
            preview,
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(mut text) = ws.get_text(&file_for_apply) {
                    for (dup, news) in &plan_for_apply {
                        text = rename_later_id_occurrences(&text, dup, news);
                    }
                    ws.set_text(&file_for_apply, text);
                }
            }),
        });
    }
    fixes
}

/// Rename every boundary-checked `id="dup"` occurrence **after the first** to
/// `news[k]` in order; the first is left as-is. `news` has one entry per later
/// occurrence (see the planning in [`ncx_duplicate_ids`]).
fn rename_later_id_occurrences(text: &str, dup: &str, news: &[String]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pos = 0usize;
    let mut seen = 0usize;
    loop {
        // Earliest boundary-checked `id="dup"` / `id='dup'` at or after `pos`.
        let mut best: Option<(usize, char, usize)> = None;
        for quote in ['"', '\''] {
            let needle = format!("id={quote}{dup}{quote}");
            let mut from = pos;
            while let Some(rel) = text[from..].find(&needle) {
                let start = from + rel;
                if is_attr_boundary(text, start) {
                    if best.is_none_or(|(b, _, _)| start < b) {
                        best = Some((start, quote, needle.len()));
                    }
                    break;
                }
                from = start + needle.len();
            }
        }
        let Some((start, quote, len)) = best else {
            break;
        };
        out.push_str(&text[pos..start]);
        if seen == 0 {
            out.push_str(&text[start..start + len]); // keep the first
        } else if let Some(new) = news.get(seen - 1) {
            out.push_str(&format!("id={quote}{new}{quote}"));
        } else {
            out.push_str(&text[start..start + len]); // more occurrences than planned — leave it
        }
        seen += 1;
        pos = start + len;
    }
    out.push_str(&text[pos..]);
    out
}

/// One edit per element carrying both `lang` and `xml:lang` where the pair is one
/// epubveri reported and **exactly one side is empty**: the same element with the
/// empty side filled from the populated one.
///
/// A pair with both sides populated is skipped here rather than filtered by the
/// caller, so the decline lives next to the comparison that justifies it.
fn plan_lang_agreement_edits(text: &str, pairs: &BTreeSet<(String, String)>) -> Vec<MetaEdit> {
    const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
    let Some(doc) = parse_xml(text) else {
        return Vec::new();
    };
    let mut edits = Vec::new();
    for n in doc.descendants().filter(|n| n.is_element()) {
        let (Some(lang), Some(xml_lang)) = (n.attr_no_ns("lang"), n.attribute((XML_NS, "lang")))
        else {
            continue;
        };
        // Matched as written: epubveri compares and reports both values
        // untrimmed, as epubcheck does, since attribute-value normalization
        // strips nothing.
        if !pairs.contains(&(lang.to_string(), xml_lang.to_string())) {
            continue;
        }
        // A padded value has no clean copy: written as is it puts the padding
        // in a second attribute, and trimmed it leaves the two still unequal.
        // A whitespace-only side is padding too, not an empty attribute.
        if [lang, xml_lang].iter().any(|v| trim_xml(v) != *v) {
            continue;
        }
        // Which attribute to write, and what to write into it. Both populated is
        // two real claims about the text's language and is left to a human.
        let (attr, value) = match (lang.is_empty(), xml_lang.is_empty()) {
            (true, false) => ("lang", xml_lang),
            (false, true) => ("xml:lang", lang),
            _ => continue,
        };
        let range = n.range();
        if let Some(replacement) = set_attr_value(&text[range.clone()], attr, value) {
            edits.push(MetaEdit { range, replacement });
        }
    }
    edits
}

/// `RSC-005` / `opf.content_document.lang_xmllang_mismatch`: one element carries
/// both `lang` and `xml:lang` and they disagree. When **exactly one is empty**,
/// the other's value is written into it. `AutoSafe`.
///
/// **Why the empty case is not a choice.** An empty attribute states no language
/// — HTML reads `lang=""` as *unknown*, which is the absence of a claim rather
/// than a competing one — so filling it from its populated sibling destroys
/// nothing and makes the element say once what it already said. The book's
/// declared language does not change. Same reasoning that made [`empty_lang_attrs`]
/// fill an empty root language instead of deleting it.
///
/// **It declines when both values are populated, and that is the whole judgement
/// here.** `lang="en"` against `xml:lang="fr"` is two real claims, and picking one
/// is an editorial statement about what language the text is in. We cannot know
/// that and will not guess it.
///
/// **EPUB 3 only, upstream.** epubcheck asserts the agreement in
/// `epub-xhtml-30.sch` and XHTML 1.1 declares the two attributes independently,
/// so epubveri never reports this on an EPUB 2 book and no version read is needed
/// here. (Contrast `fix.content_properties`, which does need one — there the rule
/// fires at both versions and only the *repair* is version-specific.)
///
/// **Measured (375 books, 2026-08-20):** 4 findings in 1 book, all of them
/// `lang="tr"` against an empty `xml:lang`. The both-populated shape does not
/// occur on this shelf, so the decline is carried by argument and a unit test.
fn lang_xmllang_mismatch(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // content-document path -> the (lang, xml:lang) pairs epubveri flagged in it.
    let mut by_doc: BTreeMap<String, BTreeSet<(String, String)>> = BTreeMap::new();
    for m in &report.messages {
        if m.rule != Some("opf.content_document.lang_xmllang_mismatch") {
            continue;
        }
        let (Some(doc), Some(lang), Some(xml_lang)) =
            (m.location.as_deref(), m.params.first(), m.params.get(1))
        else {
            continue;
        };
        by_doc
            .entry(doc.to_string())
            .or_default()
            .insert((lang.clone(), xml_lang.clone()));
    }

    let mut fixes = Vec::new();
    for (doc, pairs) in by_doc {
        let Some(text) = ws.get_text(&doc) else {
            continue;
        };
        let edits = plan_lang_agreement_edits(&text, &pairs);
        if edits.is_empty() {
            continue; // both sides populated, or nothing we could locate
        }

        let preview: Vec<Change> = pairs
            .iter()
            .filter_map(|(lang, xml_lang)| {
                let note = match (lang.is_empty(), xml_lang.is_empty()) {
                    (true, false) => format!("fill empty lang from xml:lang=\"{xml_lang}\""),
                    (false, true) => format!("fill empty xml:lang from lang=\"{lang}\""),
                    _ => return None,
                };
                Some(Change {
                    path: doc.clone(),
                    note,
                })
            })
            .collect();
        let n = edits.len();
        let doc_for_apply = doc.clone();
        let pairs_for_apply = pairs.clone();

        fixes.push(ProposedFix {
            fix_id: "fix.lang_xmllang_mismatch",
            addresses_id: "RSC-005".to_string(),
            addresses_rule: Some("opf.content_document.lang_xmllang_mismatch"),
            addresses_severity: addressed_severity(
                report,
                "RSC-005",
                Some("opf.content_document.lang_xmllang_mismatch"),
            ),
            tier: Tier::AutoSafe,
            title: format!(
                "Make lang and xml:lang agree on {n} element{} in {doc}",
                if n == 1 { "" } else { "s" }
            ),
            rationale: "One of the two attributes is empty, which states no language at all \
                 rather than a competing one, so it is filled from its populated sibling. The \
                 language the book declares does not change — the element stops contradicting \
                 itself. An element where both values are populated is two real claims about \
                 the text, and is left untouched."
                .to_string(),
            preview,
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&doc_for_apply) {
                    let edits = plan_lang_agreement_edits(&text, &pairs_for_apply);
                    ws.set_text(&doc_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// `RSC-005` — the four `playOrder` faults, repaired by one correct assignment.
///
/// epubveri reports them separately and they interlock: `ncx.play_order.duplicate`
/// (different targets sharing a number), `ncx.play_order.target_mismatch` (one
/// target reached by elements carrying different numbers),
/// `ncx.play_order.gap` (a number with no predecessor) and
/// `ncx.play_order.no_origin` (nothing carries `playOrder="1"`, so the sequence
/// never starts). Satisfying any one of
/// them naively breaks another, so this renumbers the whole NCX the way the
/// format defines: **1-based, dense, in document order, and elements naming the
/// same target share the first number that target was given.**
///
/// **`no_origin` was absent from the dispatch list until 2026-08-20 and the
/// repair never changed.** A 1-based dense renumbering starts at 1 by
/// construction, so the fix had always covered the fault; it simply never ran on
/// a book whose *only* fault was the missing origin — two on the shelf, each a
/// single `<navPoint>` carrying `playOrder="0"`. Right logic, incomplete trigger,
/// and no test could see it because every test supplied one of the other three.
/// **When a family's repair is one function, audit the dispatch list against the
/// detector's rule list, not against the repair.**
///
/// **That last clause is why this fixer was rewritten.** It used to number every
/// `playOrder` by its position in the file, which is unique but target-blind — on
/// a book whose navigation reaches one position by two routes it would have
/// *created* `target_mismatch`. No shelf book had that shape, so nothing showed;
/// the defect was found by reading epubveri's rule, which skips a repeated number
/// when all its holders share a target ("one position, reached by several routes —
/// legitimate").
///
/// `playOrder` is only a hint; the real reading order is the spine, untouched.
/// `ConfirmNeeded` (rewrites values broadly).
fn ncx_play_order(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let files: BTreeSet<&str> = report
        .messages
        .iter()
        .filter(|m| {
            matches!(
                m.rule,
                Some("ncx.play_order.duplicate")
                    | Some("ncx.play_order.target_mismatch")
                    | Some("ncx.play_order.gap")
                    | Some("ncx.play_order.no_origin")
            )
        })
        .filter_map(|m| m.location.as_deref())
        .collect();

    let mut fixes = Vec::new();
    for file in files {
        let Some(text) = ws.get_text(file) else {
            continue;
        };
        let (renumbered, count) = renumber_play_order(&text);
        if count == 0 || renumbered == text {
            continue;
        }

        let file_for_apply = file.to_string();
        fixes.push(ProposedFix {
            fix_id: "fix.ncx_play_order",
            addresses_id: "RSC-005".to_string(),
            addresses_rule: Some("ncx.play_order.duplicate"),
            addresses_severity: addressed_severity(
                report,
                "RSC-005",
                Some("ncx.play_order.duplicate"),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!("Renumber {count} NCX playOrder values in {file}"),
            rationale:
                "The NCX's playOrder values are inconsistent — repeated across different targets, \
                 disagreeing about one target, or leaving a gap. playOrder is defined to mirror \
                 document order, so every value is reassigned densely from 1 in document order, \
                 with elements naming the same target sharing the number that target was first \
                 given. That is the assignment the format defines, and it satisfies all three \
                 conditions at once. playOrder is only a hint — the reading order a system \
                 follows is the spine, which is not touched."
                    .to_string(),
            preview: vec![Change {
                path: file.to_string(),
                note: format!(
                    "renumber {count} playOrder values densely by document order, \
                     same target → same number"
                ),
            }],
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&file_for_apply) {
                    let (out, _) = renumber_play_order(&text);
                    ws.set_text(&file_for_apply, out);
                }
            }),
        });
    }
    fixes
}

/// `RSC-005` / `ncx.schema_violation`, kind `missing_attribute`, `params` =
/// `[element, "id"]`: an NCX element the grammar requires an `id` on has none
/// (on the shelf, every `navPoint` of a hand-built NCX). Give each reported
/// element `id="<element>-<n>"`, unique in the NCX. Nothing can refer to an id
/// that does not exist, and NCX ids are labels, not link targets, so no
/// reference changes. `ConfirmNeeded`, as in [`ncx_duplicate_ids`]: the value
/// is ours.
///
/// **Declines:** a finding that names any attribute besides `id`, an element
/// that already has an `id`, a path no finding names, and an NCX that does not
/// parse.
fn ncx_navpoint_ids(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // NCX -> reported element paths
    let mut by_file: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for m in &report.messages {
        if !is_schema_violation(m, "ncx.schema_violation", ViolationKind::MissingAttribute) {
            continue;
        }
        if m.params.get(1..) != Some(&["id".to_string()][..]) {
            continue;
        }
        let (Some(file), Some(np)) = (m.location.as_deref(), m.element_path.as_ref()) else {
            continue;
        };
        by_file
            .entry(file.to_string())
            .or_default()
            .insert(np.path.clone());
    }

    let mut fixes = Vec::new();
    for (file, reported) in by_file {
        let Some(text) = ws.get_text(&file) else {
            continue;
        };
        let Some(edits) = plan_ncx_ids(&text, &reported) else {
            continue; // won't parse: decline
        };
        if edits.is_empty() {
            continue;
        }
        let n = edits.len();
        let ids: Vec<&str> = edits
            .iter()
            .map(|e| {
                e.replacement
                    .trim_start_matches(" id=\"")
                    .trim_end_matches('"')
            })
            .collect();
        let shown = if n <= 3 {
            ids.join(", ")
        } else {
            format!("{}, …, {}", ids[..2].join(", "), ids[n - 1])
        };
        let file_for_apply = file.clone();
        let reported_for_apply = reported.clone();
        fixes.push(ProposedFix {
            fix_id: "fix.ncx_navpoint_id",
            addresses_id: "RSC-005".to_string(),
            addresses_rule: Some("ncx.schema_violation"),
            addresses_severity: addressed_severity(report, "RSC-005", Some("ncx.schema_violation")),
            tier: Tier::ConfirmNeeded,
            title: format!(
                "Give {n} NCX navPoint{} the required id in {file}",
                if n == 1 { "" } else { "s" },
            ),
            rationale: "The NCX grammar requires an id on every navPoint, and these have none. \
                        Each gets a new id, unique in the NCX. Nothing can refer to an id that \
                        does not exist yet, and NCX ids are labels rather than link targets, so \
                        no reference changes. Nothing else in the file is touched."
                .to_string(),
            preview: vec![Change {
                path: file.clone(),
                note: format!("add id to {n} element(s): {shown}"),
            }],
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&file_for_apply)
                    && let Some(edits) = plan_ncx_ids(&text, &reported_for_apply)
                {
                    ws.set_text(&file_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// One insertion of ` id="<element>-<n>"` right after the element name, for
/// each element whose path is in `reported` and which has no `id`. `n` is the
/// element's 1-based position among same-named elements in document order,
/// made unique against every id already in the file. `None` (decline) if the
/// NCX doesn't parse.
fn plan_ncx_ids(text: &str, reported: &BTreeSet<String>) -> Option<Vec<MetaEdit>> {
    let doc = parse_xml(text)?;
    // Minted values never collide with each other (`<element>-<n>` is distinct
    // per element), so only the file's own ids need checking.
    let used = existing_ids(text);
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    let mut edits = Vec::new();
    for node in doc.descendants().filter(|n| n.is_element()) {
        let name = node.tag_name().name();
        let position = {
            let c = seen.entry(name).or_default();
            *c += 1;
            *c
        };
        if !ncx_element_path(node).is_some_and(|p| reported.contains(&p)) {
            continue;
        }
        if node
            .attributes()
            .any(|a| a.namespace().is_none() && a.name() == "id")
        {
            continue; // stale: it has one
        }
        // The start tag is `<` + qualified name; insert right after the name.
        let start = node.range().start;
        let tag = text.get(start..)?;
        let name_len = tag[1..].find(|c: char| c.is_whitespace() || c == '/' || c == '>')?;
        let at = start + 1 + name_len;
        let id = make_unique(format!("{name}-{position}"), &used);
        edits.push(MetaEdit {
            range: at..at,
            replacement: format!(" id=\"{id}\""),
        });
    }
    Some(edits)
}

/// The path epubveri writes into `element_path` for an element whose every
/// ancestor is in the NCX namespace: `/ncx:ncx[1]/ncx:navMap[1]/ncx:navPoint[3]`,
/// 1-based among same-named siblings. `None` for any other namespace, which
/// then matches no reported path and declines.
fn ncx_element_path(node: roxmltree::Node) -> Option<String> {
    const NCX: &str = "http://www.daisy.org/z3986/2005/ncx/";
    let mut steps = Vec::new();
    for n in node.ancestors().filter(|n| n.is_element()) {
        if n.tag_name().namespace() != Some(NCX) {
            return None;
        }
        let index = 1 + n
            .prev_siblings()
            .skip(1)
            .filter(|s| s.is_element() && s.tag_name() == n.tag_name())
            .count();
        steps.push(format!("/ncx:{}[{index}]", n.tag_name().name()));
    }
    steps.reverse();
    Some(steps.concat())
}

/// Replace each `playOrder="…"` value with its 1-based position in document
/// order (text order = document order, since `playOrder` lives only in opening
/// tags). Returns the new text and how many values were renumbered. Boundary-
/// checked so a longer attribute name never matches.
fn renumber_play_order(text: &str) -> (String, usize) {
    let Some(doc) = parse_xml(text) else {
        return (text.to_string(), 0);
    };
    // Document order, every element that carries a playOrder.
    let mut assigned: BTreeMap<String, u32> = BTreeMap::new();
    let mut counter = 0u32;
    let mut edits: Vec<MetaEdit> = Vec::new();
    let mut n = 0usize;

    for node in doc.descendants().filter(|d| d.is_element()) {
        let Some(attr) = node.attributes().find(|a| a.name() == "playOrder") else {
            continue;
        };
        // The target this element navigates to, if it names one. An element with
        // no `<content src>` cannot share a position with anything, so it is
        // keyed uniquely by its own byte offset.
        let target = node
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "content")
            .and_then(|c| c.attr_no_ns("src"))
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|| format!("\u{0}{}", node.range().start));

        let value = *assigned.entry(target).or_insert_with(|| {
            counter += 1;
            counter
        });

        if let Some(span) = attr_value_span(text, attr.range()) {
            n += 1;
            edits.push(MetaEdit {
                range: span,
                replacement: value.to_string(),
            });
        }
    }
    if edits.is_empty() {
        return (text.to_string(), 0);
    }
    (apply_edits(text, edits), n)
}

/// The span of an attribute's *value* given the whole `name="value"` range.
fn attr_value_span(text: &str, attr: Range<usize>) -> Option<Range<usize>> {
    let raw = text.get(attr.clone())?;
    let open = raw.find(['"', '\''])?;
    let quote = raw.as_bytes()[open] as char;
    let close = raw[open + 1..].find(quote)? + open + 1;
    Some((attr.start + open + 1)..(attr.start + close))
}

/// Derive a valid XML NCName from an invalid `id`, preserving as much of the
/// original as possible: drop every character epubcheck's grammars do not allow
/// in an NCName, then prefix `id_` if what is left cannot start one. `None` when
/// nothing usable remains — we never invent an id from thin air. A value that is
/// already an NCName comes back unchanged.
///
/// The test is epubveri's own (`is_ncname`, XML 1.0 Appendix B), so a name
/// written here is exactly one the validator accepts; `char::is_alphanumeric`
/// admits letters those tables do not.
fn sanitize_ncname(bad: &str) -> Option<String> {
    // A name character is whatever may follow a letter.
    let filtered: String = bad
        .chars()
        .filter(|c| is_ncname(&format!("a{c}")))
        .collect();
    let first = filtered.chars().next()?;
    Some(if is_ncname(first.encode_utf8(&mut [0; 4])) {
        filtered
    } else {
        format!("id_{filtered}")
    })
}

/// Make `base` unique against `used` by suffixing `-2`, `-3`, … as needed, so a
/// rename never introduces a duplicate-id error.
fn make_unique(base: String, used: &HashSet<String>) -> String {
    if !used.contains(&base) {
        return base;
    }
    let mut n = 2;
    loop {
        let candidate = format!("{base}-{n}");
        if !used.contains(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

/// Every `id` attribute value present in `text` (both quote styles), for
/// uniqueness checks. Over-inclusive (also sees `data-id` etc.) — harmless, it
/// only makes uniqueness stricter.
fn existing_ids(text: &str) -> HashSet<String> {
    let mut ids = HashSet::new();
    for quote in ['"', '\''] {
        let open = format!("id={quote}");
        let mut from = 0;
        while let Some(rel) = text[from..].find(open.as_str()) {
            let vstart = from + rel + open.len();
            match text[vstart..].find(quote) {
                Some(end_rel) => {
                    ids.insert(text[vstart..vstart + end_rel].to_string());
                    from = vstart + end_rel + 1;
                }
                None => break,
            }
        }
    }
    ids
}

/// Count `id="value"` / `id='value'` occurrences where `id` sits on an
/// attribute boundary (preceded by whitespace), so `data-id`/`xml:id` don't
/// count and the surgical replace stays unambiguous.
fn attr_occurrences(text: &str, value: &str) -> usize {
    let mut count = 0;
    for quote in ['"', '\''] {
        let needle = format!("id={quote}{value}{quote}");
        let mut from = 0;
        while let Some(rel) = text[from..].find(needle.as_str()) {
            let start = from + rel;
            if is_attr_boundary(text, start) {
                count += 1;
            }
            from = start + needle.len();
        }
    }
    count
}

/// Replace the single boundary `id="bad"` / `id='bad'` occurrence with `new`,
/// preserving the original quote style. `None` if not found on a boundary (the
/// caller guards, but this keeps apply defensive against unexpected text).
fn replace_id_attr(text: &str, bad: &str, new: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let needle = format!("id={quote}{bad}{quote}");
        let mut from = 0;
        while let Some(rel) = text[from..].find(needle.as_str()) {
            let start = from + rel;
            if is_attr_boundary(text, start) {
                let replacement = format!("id={quote}{new}{quote}");
                return Some(format!(
                    "{}{}{}",
                    &text[..start],
                    replacement,
                    &text[start + needle.len()..]
                ));
            }
            from = start + needle.len();
        }
    }
    None
}

/// True if byte `start` (the `i` of an `id=` match) begins a real attribute —
/// i.e. it's at the string start or preceded by whitespace. Excludes `data-id`,
/// `xml:id`, etc.
fn is_attr_boundary(text: &str, start: usize) -> bool {
    start == 0
        || text[..start]
            .chars()
            .next_back()
            .map(|c| c.is_whitespace())
            .unwrap_or(false)
}

/// `RSC-005` / `opf.content_document.invalid_content_type_meta`: a content
/// document whose legacy `<meta http-equiv="Content-Type" content="…">` does not
/// carry exactly `text/html; charset=utf-8` (real corpus: a bogus mime like
/// `http://www.w3.org/1999/xhtml; charset=utf-8`, or a missing space in
/// `text/html;charset=utf-8`; some files carry two such metas). Per the EPUB 3.3
/// reference, we normalize the encoding declaration to the current HTML5 form —
/// a single `<meta charset="utf-8"/>` — removing every legacy/duplicate
/// encoding meta so `conflicting_encoding_declarations` can't newly fire. This
/// is the first *structural* fixer: `params` is empty, so we parse the document
/// (roxmltree) to find each meta's exact byte range and edit surgically.
/// Declines (leaves flagged) any document that doesn't parse or that declares a
/// non-UTF-8 charset — we never blindly re-encode. `ConfirmNeeded`.
fn content_type_meta(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let mut files: BTreeSet<String> = BTreeSet::new();
    for m in &report.messages {
        if m.rule == Some("opf.content_document.invalid_content_type_meta")
            && let Some(loc) = m.location.as_deref()
        {
            files.insert(loc.to_string());
        }
    }

    let mut fixes = Vec::new();
    for file in files {
        let Some(text) = ws.get_text(&file) else {
            continue;
        };
        let Some(edits) = plan_encoding_normalization(&text) else {
            continue; // unparseable or non-UTF-8 — decline, never guess
        };
        if edits.is_empty() {
            continue;
        }

        let n = edits.len();
        let preview = vec![Change {
            path: file.clone(),
            note: format!(
                "normalize to a single <meta charset=\"utf-8\"/> ({n} encoding <meta> rewritten/removed)"
            ),
        }];
        let file_for_apply = file.clone();

        fixes.push(ProposedFix {
            fix_id: "fix.content_type_meta",
            addresses_id: "RSC-005".to_string(),
            addresses_rule: Some("opf.content_document.invalid_content_type_meta"),
            addresses_severity: addressed_severity(
                report,
                "RSC-005",
                Some("opf.content_document.invalid_content_type_meta"),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!(
                "Normalize the encoding declaration in {file} to HTML5 <meta charset=\"utf-8\">"
            ),
            rationale: "EPUB 3.3 content documents declare their encoding with the HTML5 \
                 `<meta charset=\"utf-8\">`. The legacy `<meta http-equiv=\"Content-Type\">` form \
                 (and any duplicate encoding declaration) is replaced so exactly one current-form \
                 declaration remains. Applied only when every declared charset is UTF-8 — the \
                 EPUB-required encoding — so this never re-encodes content."
                .to_string(),
            preview,
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&file_for_apply)
                    && let Some(edits) = plan_encoding_normalization(&text)
                {
                    ws.set_text(&file_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// One surgical byte-range edit (`replacement == ""` means delete).
#[derive(Clone)]
struct MetaEdit {
    range: Range<usize>,
    replacement: String,
}

/// Compute the edits that collapse every encoding-declaration `<meta>` in an
/// XHTML document into a single `<meta charset="utf-8"/>`. `None` (decline) if
/// the document doesn't parse as XML or any encoding meta declares a non-UTF-8
/// charset. The returned edits are non-overlapping byte ranges over `text`.
/// Parse XML the way epubveri does — permitting a DTD/DOCTYPE, which NCX files
/// and many XHTML documents declare and which roxmltree's default parser
/// rejects. Every structural fixer parses through this so it sees exactly the
/// documents epubveri did.
///
/// Every parse is first put to `epubveri::xmlguard::check`, and a refused text
/// is declined (`None`). Refusing a document in `validate_bytes` does not stop
/// us: `toc_labels` parses every content document in the container, and
/// `PreparedDoc` parses a string the detector never saw. Without the guard a
/// 1.8 KB entity expansion cost 5 GB, and 500,000 nested elements overflowed
/// roxmltree's stack and aborted the process. It is epubveri's scan, taken
/// rather than copied: 0.17.1's own version could be walked past nine ways.
fn parse_xml(text: &str) -> Option<roxmltree::Document<'_>> {
    epubveri::xmlguard::check(text).ok()?;
    let opts = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    roxmltree::Document::parse_with_options(text, opts).ok()
}

/// A content document made parseable by declaring the DTD-only named entities it
/// uses (`&nbsp;` under an XHTML 1.1 DOCTYPE, which roxmltree can't resolve on its
/// own) — the same reach epubveri gained in issue #23, so our structural fixers
/// see the documents it now reports. Because the injection sits in the DOCTYPE
/// (before every content element), a node's byte range in the parsed `working`
/// text maps back to the **original** text by subtracting the inserted width.
struct PreparedDoc {
    working: String,
    inject_at: usize,
    inject_len: usize,
}

impl PreparedDoc {
    fn parse(&self) -> Option<roxmltree::Document<'_>> {
        parse_xml(&self.working)
    }

    /// Map a byte range in `working` back to the original text. Every content
    /// element is after the injection point, so the mapping is a constant shift.
    fn unshift(&self, r: Range<usize>) -> Range<usize> {
        if self.inject_len == 0 || r.start < self.inject_at {
            r
        } else {
            r.start - self.inject_len..r.end - self.inject_len
        }
    }
}

/// Prepare a content document for parsing. If it already parses, this is a no-op
/// (no injection, ranges map straight through). Otherwise it declares the mappable
/// named entities the document uses inside the DOCTYPE's internal subset, so the
/// parser can resolve them — but only ever *reads* the original for the fix; the
/// declarations exist solely so nodes can be located, never in the output.
fn prepare_content_doc(text: &str) -> PreparedDoc {
    let noop = |working: String| PreparedDoc {
        working,
        inject_at: 0,
        inject_len: 0,
    };
    if parse_xml(text).is_some() {
        return noop(text.to_string());
    }
    // The mappable, non-predefined entities actually used (raw-text scan). A
    // `&` that does not open a name — a character reference (`&#160;`), a stray
    // ampersand — is stepped over, not the end of the scan: stopping there left
    // every later name undeclared, and the document unreadable to us.
    let mut names: BTreeSet<&str> = BTreeSet::new();
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        let after = &rest[i + 1..];
        match after.find(';') {
            Some(j) if j > 0 && j < 12 && after[..j].chars().all(|c| c.is_ascii_alphanumeric()) => {
                let name = &after[..j];
                if entities::lookup(name).is_some() {
                    names.insert(name);
                }
                rest = &after[j..];
            }
            _ => rest = after,
        }
    }
    // No mappable entity, or no DOCTYPE to declare it in — nothing we can do.
    if names.is_empty() {
        return noop(text.to_string());
    }
    let Some(span) = doctype_span(text) else {
        return noop(text.to_string());
    };
    let decls: String = names
        .iter()
        .map(|name| {
            let value = entities::lookup(name)
                .map(|c| format!("&#{};", c as u32))
                .unwrap_or_default();
            format!("<!ENTITY {name} \"{value}\">")
        })
        .collect();
    // Insert into an existing internal subset (before its `]`), or open one just
    // before the DOCTYPE's closing `>`.
    let doctype = &text[span.clone()];
    let (at, insert) = match doctype.rfind(']') {
        Some(close) => (span.start + close, decls),
        None => (span.end - 1, format!("[{decls}]")),
    };
    let mut working = String::with_capacity(text.len() + insert.len());
    working.push_str(&text[..at]);
    working.push_str(&insert);
    working.push_str(&text[at..]);
    // If the injection didn't actually make it parse (unexpected shape), fall back
    // to the original so a fixer simply declines rather than misbehaves.
    if parse_xml(&working).is_none() {
        return noop(text.to_string());
    }
    PreparedDoc {
        working,
        inject_at: at,
        inject_len: insert.len(),
    }
}

/// A namespace-exact attribute lookup.
///
/// roxmltree 0.21 changed `Node::attribute(name)` to match by **local name,
/// ignoring namespace**, so `attribute("id")` now also returns `xml:id` and
/// `attribute("href")` also returns `xlink:href`. Every attribute epubsana's
/// fixers read is unqualified (a manifest `href`, an NCX `id`, a `meta`'s
/// `content`, …) — never a namespaced twin — so this restores the pre-0.21
/// behaviour: match only an attribute whose name carries no namespace. (Mirrors
/// epubveri's own `xmlext::NodeExt::attr_no_ns`, kept local to avoid depending
/// on epubveri's non-public helper.)
trait NodeExt<'a> {
    fn attr_no_ns(&self, name: &str) -> Option<&'a str>;
}

impl<'a> NodeExt<'a> for roxmltree::Node<'a, '_> {
    fn attr_no_ns(&self, name: &str) -> Option<&'a str> {
        self.attributes()
            .find(|a| a.namespace().is_none() && a.name() == name)
            .map(|a| a.value())
    }
}

fn plan_encoding_normalization(text: &str) -> Option<Vec<MetaEdit>> {
    let prepared = prepare_content_doc(text);
    let doc = prepared.parse()?;

    // (byte range, is this a `charset=` meta?)
    let mut metas: Vec<(Range<usize>, bool)> = Vec::new();
    for n in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "meta")
    {
        let is_http_ct = n
            .attr_no_ns("http-equiv")
            .is_some_and(|v| v.eq_ignore_ascii_case("content-type"));
        let charset_attr = n.attr_no_ns("charset");
        if !is_http_ct && charset_attr.is_none() {
            continue; // not an encoding declaration
        }
        // Declared charset (from the `charset` attr, or `charset=` in `content`)
        // must be UTF-8; a non-UTF-8 declaration means we'd risk a re-encode.
        let declared = charset_attr
            .map(str::to_string)
            .or_else(|| n.attr_no_ns("content").and_then(declared_charset));
        if let Some(cs) = &declared
            && !cs.eq_ignore_ascii_case("utf-8")
        {
            return None;
        }
        metas.push((prepared.unshift(n.range()), charset_attr.is_some()));
    }

    if metas.is_empty() {
        return None;
    }
    metas.sort_by_key(|(r, _)| r.start);

    let mut edits = Vec::new();
    match metas.iter().position(|(_, is_charset)| *is_charset) {
        // An existing charset meta survives; drop every other encoding meta.
        Some(keep) => {
            for (i, (range, _)) in metas.iter().enumerate() {
                if i != keep {
                    edits.push(MetaEdit {
                        range: range.clone(),
                        replacement: String::new(),
                    });
                }
            }
        }
        // No charset meta: rewrite the first meta to the HTML5 form, drop rest.
        None => {
            for (i, (range, _)) in metas.iter().enumerate() {
                edits.push(MetaEdit {
                    range: range.clone(),
                    replacement: if i == 0 {
                        "<meta charset=\"utf-8\"/>".to_string()
                    } else {
                        String::new()
                    },
                });
            }
        }
    }
    Some(edits)
}

/// Apply non-overlapping byte-range edits to `text` (highest offset first, so
/// earlier offsets stay valid).
fn apply_edits(text: &str, mut edits: Vec<MetaEdit>) -> String {
    edits.sort_by_key(|e| std::cmp::Reverse(e.range.start));
    let mut out = text.to_string();
    for e in edits {
        out.replace_range(e.range, &e.replacement);
    }
    out
}

/// Extract the `charset=` token from an http-equiv `content` value, e.g.
/// `"text/html; charset=utf-8"` → `"utf-8"`. `None` if absent.
fn declared_charset(content: &str) -> Option<String> {
    let idx = content.to_ascii_lowercase().find("charset=")?;
    let value: String = content[idx + "charset=".len()..]
        .chars()
        .take_while(|c| !c.is_whitespace() && !matches!(c, ';' | '"' | '\'' | ',' | '>'))
        .collect();
    (!value.is_empty()).then_some(value)
}

/// [`ncx_dtb_uid`]'s rule (`NCX-001`).
const NCX_UID_MISMATCH: &str = "ncx.uid.package_identifier_mismatch";

/// `NCX-001`: the NCX `dtb:uid` doesn't match the package's unique identifier.
/// The fix sets the NCX `<meta name="dtb:uid">` content to the
/// exact value of the OPF's unique identifier (the `dc:identifier` referenced by
/// `package/@unique-identifier`) — deterministic, single-valued, no guessing.
/// Declines if the package identifier can't be resolved or the NCX won't parse.
/// `ConfirmNeeded`.
fn ncx_dtb_uid(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let mut ncx_files: BTreeSet<String> = BTreeSet::new();
    for m in &report.messages {
        if m.rule == Some(NCX_UID_MISMATCH)
            && let Some(loc) = m.location.as_deref()
        {
            ncx_files.insert(loc.to_string());
        }
    }

    let mut fixes = Vec::new();
    for file in ncx_files {
        let Some((_, old, new)) = compute_dtb_uid_edit(ws, &file) else {
            continue;
        };
        let preview = vec![Change {
            path: file.clone(),
            note: format!("set dtb:uid \"{old}\" → \"{new}\" (match the package identifier)"),
        }];
        let file_for_apply = file.clone();

        fixes.push(ProposedFix {
            fix_id: "fix.ncx_dtb_uid",
            addresses_id: "NCX-001".to_string(),
            addresses_rule: Some(NCX_UID_MISMATCH),
            addresses_severity: addressed_severity(report, "NCX-001", Some(NCX_UID_MISMATCH)),
            tier: Tier::ConfirmNeeded,
            title: format!("Sync the NCX dtb:uid to the package identifier in {file}"),
            rationale: "The NCX `dtb:uid` must equal the package's unique identifier — the \
                 `dc:identifier` the OPF `unique-identifier` points at. Its content is set to that \
                 exact value and nothing else in the document changes. Declined when the package \
                 identifier can't be resolved (a broken OPF), so this never guesses."
                .to_string(),
            preview,
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some((edit, _, _)) = compute_dtb_uid_edit(ws, &file_for_apply)
                    && let Some(text) = ws.get_text(&file_for_apply)
                {
                    ws.set_text(&file_for_apply, apply_edits(&text, vec![edit]));
                }
            }),
        });
    }
    fixes
}

/// Build the single edit that rewrites the NCX `dtb:uid` to the package
/// identifier, plus the old and new values (for the preview). `None` (decline)
/// if the package id can't be resolved, the NCX won't parse / has no dtb:uid,
/// or it already matches.
fn compute_dtb_uid_edit(ws: &Workspace, file: &str) -> Option<(MetaEdit, String, String)> {
    let uid = package_unique_id(ws)?;
    let text = ws.get_text(file)?;
    let (range, old) = find_dtb_uid_meta(&text)?;
    if trim_xml(&old) == uid {
        return None; // already correct
    }
    let new_element = set_content_attr(&text[range.clone()], &uid)?;
    Some((
        MetaEdit {
            range,
            replacement: new_element,
        },
        old,
        uid,
    ))
}

/// Resolve the package's unique identifier: `container.xml` → OPF path →
/// `package/@unique-identifier` → the matching `dc:identifier`'s value (trimmed).
fn package_unique_id(ws: &Workspace) -> Option<String> {
    let container = ws.get_text("META-INF/container.xml")?;
    let opf_path = opf_path_from_container(&container)?;
    let opf = ws.get_text(&opf_path)?;
    unique_id_from_opf(&opf)
}

/// The first rootfile's `full-path` from an OCF `container.xml`.
fn opf_path_from_container(container: &str) -> Option<String> {
    parse_xml(container)?
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "rootfile")
        .and_then(|n| n.attr_no_ns("full-path"))
        .map(str::to_string)
}

/// The value of the `dc:identifier` referenced by `package/@unique-identifier`.
fn unique_id_from_opf(opf: &str) -> Option<String> {
    let doc = parse_xml(opf)?;
    // Mirror epubveri's resolution exactly (`check_unique_identifier`, which is
    // epubcheck's `idAttr.trim().equals(uniqueIdent)`): the `id` is trimmed,
    // `unique-identifier` is compared as written, and ALL descendant text is
    // concatenated, so our value is byte-for-byte what epubveri compares
    // dtb:uid against. Trimmed of XML whitespace only, as Java's `trim` is: a
    // no-break space is part of the value.
    let uid_id = doc.root_element().attr_no_ns("unique-identifier")?;
    let value: String = doc
        .descendants()
        .find(|n| {
            n.is_element()
                && n.tag_name().name() == "identifier"
                && n.attr_no_ns("id").map(trim_xml) == Some(uid_id)
        })?
        .descendants()
        .filter(|t| t.is_text())
        .filter_map(|t| t.text())
        .collect();
    let value = trim_xml(&value).to_string();
    (!value.is_empty()).then_some(value)
}

/// `s` without leading or trailing XML whitespace — what Java's `trim` and the
/// XSD whitespace facet remove. `str::trim` also strips a no-break space, which
/// the validator reads as part of the value.
fn trim_xml(s: &str) -> &str {
    s.trim_matches(is_xml_space)
}

/// The `<meta name="dtb:uid">` element's byte range and current `content`.
fn find_dtb_uid_meta(ncx: &str) -> Option<(Range<usize>, String)> {
    let doc = parse_xml(ncx)?;
    let meta = doc.descendants().find(|n| {
        n.is_element() && n.tag_name().name() == "meta" && n.attr_no_ns("name") == Some("dtb:uid")
    })?;
    Some((
        meta.range(),
        meta.attr_no_ns("content").unwrap_or("").to_string(),
    ))
}

/// Rewrite the `content="…"` value inside a single element's source text,
/// preserving quote style and every other attribute. `None` if there's no
/// quoted `content` attribute.
fn set_content_attr(element: &str, value: &str) -> Option<String> {
    let after = element.to_ascii_lowercase().find("content=")? + "content=".len();
    let quote = element[after..].chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let vstart = after + quote.len_utf8();
    let vend = vstart + element[vstart..].find(quote)?;
    Some(format!(
        "{}{}{}",
        &element[..vstart],
        value,
        &element[vend..]
    ))
}

/// `RSC-020` / `opf.manifest_item.unencoded_space_in_href`: a manifest `item`
/// whose `href` contains a raw space. An `href` is a URL, and a space is not a
/// legal URL character — it must be percent-encoded. The **file keeps its name**
/// (spaces in ZIP entry names are fine); only the reference is spelled
/// correctly, and `%20` resolves back to exactly the same entry. Nothing else in
/// the href is touched — we encode the reported defect, not everything that
/// *could* be encoded. `AutoSafe`.
fn manifest_href_spaces(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // opf path -> the hrefs epubveri flagged in it (params[0]), deduplicated.
    let mut by_opf: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for m in &report.messages {
        if m.rule != Some("opf.manifest_item.unencoded_space_in_href") {
            continue;
        }
        let (Some(opf), Some(href)) = (m.location.as_deref(), m.params.first()) else {
            continue;
        };
        by_opf
            .entry(opf.to_string())
            .or_default()
            .insert(href.clone());
    }

    let mut fixes = Vec::new();
    for (opf, hrefs) in by_opf {
        let Some(text) = ws.get_text(&opf) else {
            continue;
        };
        let edits = plan_href_encoding(&text, &hrefs);
        if edits.is_empty() {
            continue; // nothing we could locate — decline rather than guess
        }

        let preview: Vec<Change> = hrefs
            .iter()
            .filter(|h| h.contains(' '))
            .map(|h| Change {
                path: opf.clone(),
                note: format!("encode href \"{h}\" → \"{}\"", h.replace(' ', "%20")),
            })
            .collect();
        let n = edits.len();
        let opf_for_apply = opf.clone();
        let hrefs_for_apply = hrefs.clone();

        fixes.push(ProposedFix {
            fix_id: "fix.manifest_href_spaces",
            addresses_id: "RSC-020".to_string(),
            addresses_rule: Some("opf.manifest_item.unencoded_space_in_href"),
            addresses_severity: addressed_severity(
                report,
                "RSC-020",
                Some("opf.manifest_item.unencoded_space_in_href"),
            ),
            tier: Tier::AutoSafe,
            title: format!(
                "Percent-encode {n} manifest href{} containing spaces in {opf}",
                if n == 1 { "" } else { "s" }
            ),
            rationale: "A manifest `href` is a URL, and a raw space is not a legal URL character. \
                 Each flagged space becomes `%20`, which resolves to the very same file — the \
                 entry's name in the container is not changed. Only the spaces epubveri flagged \
                 are encoded; nothing else in the href is touched."
                .to_string(),
            preview,
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&opf_for_apply) {
                    let edits = plan_href_encoding(&text, &hrefs_for_apply);
                    ws.set_text(&opf_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// One edit per NCX `<content>` whose `src` is exactly one of `srcs`: the same
/// element with its `src`'s spaces percent-encoded. Elements we can't locate are
/// skipped (no edit), never guessed at.
///
/// Every element carrying the value is edited, not the first: a single document
/// is typically named by many `<navPoint>`s, epubveri reports one finding per
/// navPoint, and they are all the same edit.
fn plan_src_encoding(ncx: &str, srcs: &BTreeSet<String>) -> Vec<MetaEdit> {
    let Some(doc) = parse_xml(ncx) else {
        return Vec::new();
    };
    let mut edits = Vec::new();
    for n in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "content")
    {
        let Some(src) = n.attr_no_ns("src") else {
            continue;
        };
        if !srcs.contains(src) || !src.contains(' ') {
            continue;
        }
        let range = n.range();
        if let Some(replacement) =
            set_attr_value(&ncx[range.clone()], "src", &src.replace(' ', "%20"))
        {
            edits.push(MetaEdit { range, replacement });
        }
    }
    edits
}

/// `RSC-020` / `opf.ncx.content_src_unencoded_space`: a `<navPoint>`'s
/// `<content src>` contains a raw space. The NCX sibling of
/// [`manifest_href_spaces`], with the same argument and the same edit — a `src`
/// is a URL, a raw space is not a legal URL character, and `%20` resolves back
/// to exactly the same container entry. The **file keeps its name**. `AutoSafe`.
///
/// **Repairing only the manifest leaves the book invalid**, which is why this
/// exists as its own fixer rather than as an extension of the other. epubveri
/// measured the three states against epubcheck 5.3.0 on a book whose one content
/// document is named `a b.xhtml`: both references raw is invalid in both tools,
/// **manifest-only encoded is still invalid**, both encoded is valid in both. Until
/// epubveri 0.9.26 the second finding did not exist, so the manifest fix looked
/// complete; it was never complete, it was unobserved.
///
/// The finding is located in the **NCX**, not the package document — the one
/// structural difference from the manifest sibling.
///
/// `PKG-006` survives this fix and should: it is a *warning* about the space in
/// the ZIP entry name itself, and the verdict is valid with it present.
fn ncx_content_src_spaces(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // ncx path -> the srcs epubveri flagged in it (params[0]), deduplicated.
    let mut by_ncx: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for m in &report.messages {
        if m.rule != Some("opf.ncx.content_src_unencoded_space") {
            continue;
        }
        let (Some(ncx), Some(src)) = (m.location.as_deref(), m.params.first()) else {
            continue;
        };
        by_ncx
            .entry(ncx.to_string())
            .or_default()
            .insert(src.clone());
    }

    let mut fixes = Vec::new();
    for (ncx, srcs) in by_ncx {
        let Some(text) = ws.get_text(&ncx) else {
            continue;
        };
        let edits = plan_src_encoding(&text, &srcs);
        if edits.is_empty() {
            continue; // nothing we could locate — decline rather than guess
        }

        let preview: Vec<Change> = srcs
            .iter()
            .filter(|s| s.contains(' '))
            .map(|s| Change {
                path: ncx.clone(),
                note: format!("encode src \"{s}\" → \"{}\"", s.replace(' ', "%20")),
            })
            .collect();
        let n = edits.len();
        let ncx_for_apply = ncx.clone();
        let srcs_for_apply = srcs.clone();

        fixes.push(ProposedFix {
            fix_id: "fix.ncx_content_src_spaces",
            addresses_id: "RSC-020".to_string(),
            addresses_rule: Some("opf.ncx.content_src_unencoded_space"),
            addresses_severity: addressed_severity(
                report,
                "RSC-020",
                Some("opf.ncx.content_src_unencoded_space"),
            ),
            tier: Tier::AutoSafe,
            title: format!(
                "Percent-encode {n} navigation target{} containing spaces in {ncx}",
                if n == 1 { "" } else { "s" }
            ),
            rationale: "A `<content src>` is a URL, and a raw space is not a legal URL character. \
                 Each flagged space becomes `%20`, which resolves to the very same file — the \
                 entry's name in the container is not changed. The same document is usually \
                 named by several navigation points; every one carrying a flagged value is \
                 encoded, and nothing else in the src is touched."
                .to_string(),
            preview,
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&ncx_for_apply) {
                    let edits = plan_src_encoding(&text, &srcs_for_apply);
                    ws.set_text(&ncx_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// The rule a malformed relative URL in a content document is reported under.
const MALFORMED_RELATIVE_URL_RULE: &str = "opf.content_document.malformed_relative_url";

/// `RSC-020` / `opf.content_document.malformed_relative_url`, where the defect
/// is a raw space: `<img src="../Images/Screen Shot 1.png">`, or a `nav.xhtml`
/// link an EPUB 2 → 3 upgrade copied from the NCX unencoded. The third sibling
/// of [`manifest_href_spaces`] and [`ncx_content_src_spaces`], with the same
/// argument and edit: `%20` resolves back to exactly the same container entry,
/// and no file is renamed. `AutoSafe`.
///
/// `params[0]` is the value and `element_path` the element; the attribute is
/// the one on that element whose value is exactly `params[0]`, and an element
/// with none or two such attributes is declined. Only **interior** spaces are
/// encoded: the URL parser strips leading and trailing ones, and encoding one
/// would make it part of the path.
///
/// **And only where epubveri accepts the result.** The rule covers five URL
/// defects and the message names only the first, so a space may hide a
/// backslash after it. Rather than keep a table of URL syntax here (a second
/// oracle), every planned encoding is tried on a copy of the book and one the
/// detector still reports is declined — the pattern of [`svg_attribute_case`].
fn content_url_spaces(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // document -> (reported element path -> the reported values)
    let mut by_doc: BTreeMap<String, BTreeMap<String, BTreeSet<String>>> = BTreeMap::new();
    for m in &report.messages {
        if m.rule != Some(MALFORMED_RELATIVE_URL_RULE) {
            continue;
        }
        let (Some(doc), Some(np), Some(value)) = (
            m.location.as_deref(),
            m.element_path.as_ref(),
            m.params.first(),
        ) else {
            continue;
        };
        let Some(path) = svg_reported_path(np) else {
            continue;
        };
        by_doc
            .entry(doc.to_string())
            .or_default()
            .entry(path)
            .or_default()
            .insert(value.clone());
    }

    let mut planned: BTreeMap<String, Vec<UrlSpaceEdit>> = BTreeMap::new();
    for (doc, reported) in &by_doc {
        let Some(text) = ws.get_text(doc) else {
            continue;
        };
        let Some(edits) = plan_url_space_encoding(&text, reported) else {
            continue; // won't parse: decline
        };
        if !edits.is_empty() {
            planned.insert(doc.clone(), edits);
        }
    }
    if planned.is_empty() {
        return Vec::new();
    }

    // Ask the detector about the result before proposing it.
    let Some(still_reported) = urls_still_reported(
        ws,
        &planned,
        &by_doc,
        MALFORMED_RELATIVE_URL_RULE,
        plan_url_space_encoding,
    ) else {
        return Vec::new();
    };

    let mut fixes = Vec::new();
    for (doc, edits) in planned {
        let kept: BTreeMap<String, BTreeSet<String>> = edits
            .into_iter()
            .filter(|e| !still_reported.contains(&(doc.clone(), e.path.clone(), e.encoded.clone())))
            .fold(BTreeMap::new(), |mut acc, e| {
                acc.entry(e.path).or_default().insert(e.value);
                acc
            });
        let n: usize = kept.values().map(BTreeSet::len).sum();
        if n == 0 {
            continue;
        }
        let distinct: BTreeSet<&String> = kept.values().flatten().collect();
        let preview: Vec<Change> = distinct
            .iter()
            .take(6)
            .map(|v| Change {
                path: doc.clone(),
                note: format!("encode \"{v}\" → \"{}\"", encode_interior_spaces(v)),
            })
            .collect();
        let doc_for_apply = doc.clone();

        fixes.push(ProposedFix {
            fix_id: "fix.content_url_spaces",
            addresses_id: "RSC-020".to_string(),
            addresses_rule: Some(MALFORMED_RELATIVE_URL_RULE),
            addresses_severity: addressed_severity(
                report,
                "RSC-020",
                Some(MALFORMED_RELATIVE_URL_RULE),
            ),
            tier: Tier::AutoSafe,
            title: format!(
                "Percent-encode {n} URL{} containing spaces in {doc}",
                if n == 1 { "" } else { "s" }
            ),
            rationale: "A link or image reference is a URL, and a raw space is not a legal URL \
                 character. Each space inside it becomes `%20`, which resolves to the very same \
                 file — no file in the book is renamed. Only the reported references are \
                 encoded, nothing else in them is touched, and one the validator would still \
                 reject is left out."
                .to_string(),
            preview,
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&doc_for_apply)
                    && let Some(edits) = plan_url_space_encoding(&text, &kept)
                {
                    ws.set_text(&doc_for_apply, apply_edits(&text, url_space_edits(edits)));
                }
            }),
        });
    }
    fixes
}

/// One planned encoding: the reported element path, the value as reported,
/// the attribute value's byte range in the original text, and the result.
struct UrlSpaceEdit {
    path: String,
    value: String,
    range: Range<usize>,
    encoded: String,
}

fn url_space_edits(edits: Vec<UrlSpaceEdit>) -> Vec<MetaEdit> {
    edits
        .into_iter()
        .map(|e| MetaEdit {
            range: e.range,
            replacement: e.encoded,
        })
        .collect()
}

/// `value` with every space between its first and last non-space character as
/// `%20`. The URL standard strips leading and trailing C0 controls and spaces
/// before parsing, so those are left exactly where they are.
fn encode_interior_spaces(value: &str) -> String {
    let is_edge = |c: char| c <= ' ';
    let start = value.len() - value.trim_start_matches(is_edge).len();
    let end = value.trim_end_matches(is_edge).len().max(start);
    format!(
        "{}{}{}",
        &value[..start],
        value[start..end].replace(' ', "%20"),
        &value[end..]
    )
}

/// The encodings for every reported `(element path, value)`: on that element,
/// the one attribute whose value is exactly the reported one, spelled in the
/// file exactly so, with an interior space. `None` (decline) if the document
/// doesn't parse.
fn plan_url_space_encoding(
    text: &str,
    reported: &BTreeMap<String, BTreeSet<String>>,
) -> Option<Vec<UrlSpaceEdit>> {
    let prepared = prepare_content_doc(text);
    let doc = prepared.parse()?;
    let mut edits = Vec::new();
    for node in doc.descendants().filter(|n| n.is_element()) {
        let Some(path) = svg_element_path(node) else {
            continue;
        };
        let Some(values) = reported.get(&path) else {
            continue;
        };
        for value in values {
            // A value with no interior space comes back unchanged, and the
            // trial declines it like any other URL the detector still reports.
            let encoded = encode_interior_spaces(value);
            let mut carriers = node.attributes().filter(|a| a.value() == value);
            let (Some(attr), None) = (carriers.next(), carriers.next()) else {
                continue; // none, or two attributes: which is the URL is a guess
            };
            let range = prepared.unshift(attr.range_value());
            if text.get(range.clone()) != Some(value.as_str()) {
                continue; // spelled with a reference in the file
            }
            edits.push(UrlSpaceEdit {
                path: path.clone(),
                value: value.clone(),
                range,
                encoded,
            });
        }
    }
    Some(edits)
}

/// How a URL fixer plans its edits to one document, from the reported values.
type UrlPlan = fn(&str, &BTreeMap<String, BTreeSet<String>>) -> Option<Vec<UrlSpaceEdit>>;

/// Apply every planned rewrite to a copy of the book and return the
/// `(document, element path, value)` triples the detector still reports under
/// `rule`. `None` if the copy cannot be built or read, and the caller then
/// declines.
fn urls_still_reported(
    ws: &Workspace,
    planned: &BTreeMap<String, Vec<UrlSpaceEdit>>,
    reported: &BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
    rule: &str,
    plan: UrlPlan,
) -> Option<BTreeSet<(String, String, String)>> {
    let mut trial = Workspace::load(&ws.serialize().ok()?).ok()?;
    for doc in planned.keys() {
        let text = trial.get_text(doc)?;
        let edits = plan(&text, &reported[doc])?;
        trial.set_text(doc, apply_edits(&text, url_space_edits(edits)));
    }
    let report = trial.detect().ok()?;
    Some(
        report
            .messages
            .iter()
            .filter(|m| m.rule == Some(rule))
            .filter_map(|m| {
                Some((
                    m.location.clone()?,
                    svg_reported_path(m.element_path.as_ref()?)?,
                    m.params.first()?.clone(),
                ))
            })
            .collect(),
    )
}

const MALFORMED_ABSOLUTE_URL_RULE: &str = "opf.content_document.malformed_absolute_url";

/// `RSC-020` / `opf.content_document.malformed_absolute_url`, where the URL is
/// an email address written as a web address: `<a
/// href="http://kitap%40kapital.com.tr">kitap@kapital.com.tr</a>`. The `href`
/// becomes `mailto:kitap@kapital.com.tr`, only when the link's own text is
/// exactly that address. `ConfirmNeeded`: the text is the evidence, but the
/// link now goes somewhere else.
///
/// Every planned rewrite is tried on a copy of the book, and one the detector
/// still reports is declined, the pattern of [`content_url_spaces`].
fn email_as_http_url(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // document -> (reported element path -> the reported values)
    let mut by_doc: BTreeMap<String, BTreeMap<String, BTreeSet<String>>> = BTreeMap::new();
    for m in &report.messages {
        if m.rule != Some(MALFORMED_ABSOLUTE_URL_RULE) {
            continue;
        }
        let (Some(doc), Some(np), Some(value)) = (
            m.location.as_deref(),
            m.element_path.as_ref(),
            m.params.first(),
        ) else {
            continue;
        };
        let Some(path) = svg_reported_path(np) else {
            continue;
        };
        by_doc
            .entry(doc.to_string())
            .or_default()
            .entry(path)
            .or_default()
            .insert(value.clone());
    }

    let mut planned: BTreeMap<String, Vec<UrlSpaceEdit>> = BTreeMap::new();
    for (doc, reported) in &by_doc {
        let Some(text) = ws.get_text(doc) else {
            continue;
        };
        let Some(edits) = plan_email_links(&text, reported) else {
            continue; // won't parse: decline
        };
        if !edits.is_empty() {
            planned.insert(doc.clone(), edits);
        }
    }
    if planned.is_empty() {
        return Vec::new();
    }

    let Some(still_reported) = urls_still_reported(
        ws,
        &planned,
        &by_doc,
        MALFORMED_ABSOLUTE_URL_RULE,
        plan_email_links,
    ) else {
        return Vec::new();
    };

    let mut fixes = Vec::new();
    for (doc, edits) in planned {
        let mut kept: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut preview = Vec::new();
        for e in edits {
            if still_reported.contains(&(doc.clone(), e.path.clone(), e.encoded.clone())) {
                continue;
            }
            preview.push(Change {
                path: doc.clone(),
                note: format!("\"{}\" → \"{}\"", e.value, e.encoded),
            });
            kept.entry(e.path).or_default().insert(e.value);
        }
        let n = preview.len();
        if n == 0 {
            continue;
        }
        let doc_for_apply = doc.clone();
        fixes.push(ProposedFix {
            fix_id: "fix.email_as_http_url",
            addresses_id: "RSC-020".to_string(),
            addresses_rule: Some(MALFORMED_ABSOLUTE_URL_RULE),
            addresses_severity: addressed_severity(
                report,
                "RSC-020",
                Some(MALFORMED_ABSOLUTE_URL_RULE),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!(
                "Turn {n} email address{} written as a web address into mailto: links in {doc}",
                if n == 1 { "" } else { "es" }
            ),
            rationale: "The link is written as a web address, with the @ percent-encoded, which \
                 is not a valid URL. The link's own text is exactly that email address, so the \
                 link becomes a mailto: link to it. The text does not change, but where the link \
                 goes does, so this asks first."
                .to_string(),
            preview,
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&doc_for_apply)
                    && let Some(edits) = plan_email_links(&text, &kept)
                {
                    ws.set_text(&doc_for_apply, apply_edits(&text, url_space_edits(edits)));
                }
            }),
        });
    }
    fixes
}

/// The address in `http://name%40domain` or `https://name%40domain`. `None`
/// for anything else after the scheme: a path, a query, a fragment, a port, a
/// raw `@`, another percent-escape, a second `%40`.
fn email_in_http_url(url: &str) -> Option<String> {
    let scheme_end = url.find("://")?;
    let scheme = &url[..scheme_end];
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let (local, domain) = url[scheme_end + 3..].split_once("%40")?;
    let plain = |part: &str| {
        !part.is_empty()
            && !part.chars().any(|c| {
                c <= ' '
                    || c.is_whitespace()
                    || matches!(c, '%' | '@' | '/' | '\\' | '?' | '#' | ':')
            })
    };
    (plain(local) && plain(domain)).then(|| format!("{local}@{domain}"))
}

/// The `mailto:` rewrites for every reported `(element path, value)`: an element
/// whose `href` is the value, spelled so in the file, holding an address
/// that its text, trimmed of XML whitespace, equals exactly. `None` (decline)
/// if the document doesn't parse.
fn plan_email_links(
    text: &str,
    reported: &BTreeMap<String, BTreeSet<String>>,
) -> Option<Vec<UrlSpaceEdit>> {
    let prepared = prepare_content_doc(text);
    let doc = prepared.parse()?;
    let mut edits = Vec::new();
    for node in doc.descendants().filter(|n| n.is_element()) {
        let Some(path) = svg_element_path(node) else {
            continue;
        };
        let Some(values) = reported.get(&path) else {
            continue;
        };
        let Some(attr) = node
            .attributes()
            .find(|a| a.name() == "href" && a.namespace().is_none())
        else {
            continue;
        };
        let value = attr.value();
        if !values.contains(value) {
            continue;
        }
        let Some(address) = email_in_http_url(value) else {
            continue;
        };
        let link_text: String = node
            .descendants()
            .filter(|n| n.is_text())
            .filter_map(|n| n.text())
            .collect();
        if link_text.trim_matches(is_xml_space) != address {
            continue;
        }
        let range = prepared.unshift(attr.range_value());
        if text.get(range.clone()) != Some(value) {
            continue; // spelled with a reference in the file
        }
        edits.push(UrlSpaceEdit {
            path: path.clone(),
            value: value.to_string(),
            range,
            encoded: format!("mailto:{address}"),
        });
    }
    Some(edits)
}

/// The byte range of the non-whitespace span within `range`, or `None` when it
/// is all whitespace. Wrapping this span rather than the whole node is what
/// keeps a document's existing line breaks and indentation outside the new
/// element.
///
/// `raw` must be the node's **source** slice (`&text[range]`), never roxmltree's
/// decoded `text()`: the two differ in length wherever an entity reference
/// appears, and offsets measured against the decoded form would land in the
/// wrong place in the document.
///
/// Whitespace here is XML's four characters, not Rust's `trim`: a no-break
/// space is text to the grammar (epubveri 0.22, as in epubcheck), so one left
/// outside the wrapper is a new stray-text finding.
fn trimmed_span(range: Range<usize>, raw: &str) -> Option<Range<usize>> {
    let lead = raw.len() - raw.trim_start_matches(is_xml_space).len();
    let trail = raw.len() - raw.trim_end_matches(is_xml_space).len();
    if lead + trail >= raw.len() {
        return None; // whitespace only — not the defect, never wrap it
    }
    Some((range.start + lead)..(range.end - trail))
}

/// `RSC-005` / `opf.content_document.schema_violation`, stray text directly in
/// `<body>`: an EPUB 2 content document with text sitting where XHTML 1.1 wants
/// block-level content. (EPUB 3 is HTML5 and allows it, so this only ever fires
/// on EPUB 2 — the scope comes from the grammar rather than from a version test
/// here.)
///
/// **This used to be its own rule, `htm.epub2_dom.bare_text_in_body`.** epubveri
/// deleted it when the RELAX NG grammar started reporting the same thing (its
/// dedicated EPUB 2 DOM check was duplicating the grammar), so the finding now
/// arrives inside `schema_violation` — one rule covering many unrelated
/// violations. Matching it therefore needs more than the rule name:
///
/// - `params[0]` is the **containing element's** name, and we act only on
///   `body`. Stray text in an `<ol>` is a real finding too, but its correct
///   wrapper is an `<li>`, which asserts the text is a list item — a judgement,
///   not a determinate repair. We decline everything that is not `body`.
/// - `params[0]` alone cannot separate this from the family's other shapes
///   (`element "body" is not allowed here` carries the same param), so the
///   message prefix discriminates. That is a coupling to English text and it is
///   the only discriminator the finding offers. It fails in the safe direction:
///   if epubveri ever rewords the message this fixer goes **quiet**, declining
///   rather than editing the wrong thing.
///
/// The finding gives us the file; we parse the document and find the text nodes
/// ourselves, as `content_type_meta` does. So this fixer never needed the
/// per-run `position`/`element_path` that epubveri restored in 0.9.7 — the
/// re-locate-by-predicate strategy `docs/API.md` chose keeps us independent of
/// how precisely a finding is anchored.
///
/// Wraps each run of bare text in a `<div>`, grouped per document. `<div>` and
/// not `<p>` on purpose: it claims nothing about what the text *is* (the corpus
/// shows chapter titles and converter leftovers alike), and it reproduces the
/// anonymous block a reading system already lays the text out in, so nothing
/// moves on the page. That choice of default is what makes this `ConfirmNeeded`
/// rather than `AutoSafe`.
///
/// **Whitespace-only text nodes are never wrapped** — they are the line breaks
/// between sibling elements, epubveri does not report them, and they outnumber
/// the real findings 7594 to 54 on the corpus. Wrapping them would add thousands
/// of empty `<div>`s per book.
fn bare_text_in_body(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let mut docs: BTreeSet<String> = BTreeSet::new();
    for m in &report.messages {
        if (is_stray_text_in_body(m)
            || is_misplaced_inline_element(m)
            || is_incomplete_container(m))
            && let Some(loc) = m.location.as_deref()
        {
            docs.insert(loc.to_string());
        }
    }

    let mut fixes = Vec::new();
    for doc in docs {
        let Some(text) = ws.get_text(&doc) else {
            continue;
        };
        let Some(spans) = plan_body_text_wrapping(&text) else {
            continue; // won't parse, or has no body — decline
        };
        if spans.is_empty() {
            continue;
        }

        let preview: Vec<Change> = spans
            .iter()
            .take(8)
            .map(|r| {
                let snippet: String = text[r.clone()].chars().take(48).collect();
                Change {
                    path: doc.clone(),
                    note: format!("wrap in <div>: \"{snippet}\""),
                }
            })
            .collect();
        let n = spans.len();
        let doc_for_apply = doc.clone();

        fixes.push(ProposedFix {
            fix_id: "fix.bare_text_in_body",
            addresses_id: "RSC-005".to_string(),
            addresses_rule: Some("opf.content_document.schema_violation"),
            addresses_severity: addressed_severity(
                report,
                "RSC-005",
                Some("opf.content_document.schema_violation"),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!(
                "Wrap {n} run{} of non-block content in <div> in {doc}",
                if n == 1 { "" } else { "s" }
            ),
            rationale:
                "XHTML 1.1 requires `<body>` to hold block-level content, so text and inline \
                 elements sitting directly in it are invalid in EPUB 2. Nothing is altered — a \
                 `<div>` is placed around each run and nothing else is touched. A run is taken \
                 whole, text and inline elements together, so a line that rendered as one block \
                 still does. `<div>` rather than `<p>` because it claims nothing about what the \
                 content is, and because a reading system already lays it out in an anonymous \
                 block — which is what a `<div>` is — so the page does not move. An element XHTML \
                 1.1 does not have at all, such as `<figure>`, ends the run and is left alone: \
                 wrapping it would move its violation rather than clear it."
                    .to_string(),
            preview,
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&doc_for_apply)
                    && let Some(spans) = plan_body_text_wrapping(&text)
                {
                    let edits = spans
                        .into_iter()
                        .map(|r| MetaEdit {
                            replacement: format!("<div>{}</div>", &text[r.clone()]),
                            range: r,
                        })
                        .collect();
                    ws.set_text(&doc_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// An attribute's span, extended backwards over the whitespace that separated it
/// from its neighbour — the span to delete when removing an attribute.
///
/// `roxmltree` gives `name="value"` exactly, so deleting that alone would leave
/// `<a href="x"  >`: legal, but it edits the tag's shape for no reason. Taking
/// the run of whitespace in front of it instead leaves the element looking as if
/// the attribute had never been written. The tag name always precedes the first
/// attribute, so this can never eat the `<a` itself.
fn attr_span_with_leading_space(text: &str, attr: Range<usize>) -> Range<usize> {
    let start = text[..attr.start]
        .trim_end_matches(|c: char| c.is_whitespace())
        .len();
    start..attr.end
}

/// Is this finding "an inline element sits where block content is required"?
///
/// Two conditions, and neither is the element's position — the message never
/// says which container it is in. That is fine, because the fixer re-locates by
/// predicate and only ever wraps children of `<body>`; an `<a>` misplaced inside
/// an `<ol>` matches here and is then simply never found, which is the safe
/// direction.
///
/// - `params[0]` is the offending element, and it must be one XHTML 1.1 actually
///   has. `figure`, `section` and `figcaption` arrive through this exact message
///   and are **excluded**: the grammar does not know them at all, so a `<div>`
///   around one would move the violation rather than clear it.
/// - `div` must be among the elements the finding lists as expected. That is the
///   detector telling us a `<div>` belongs at this position, rather than us
///   assuming it — and if it is absent, the objection is to something other than
///   block-level placement.
fn is_misplaced_inline_element(m: &epubveri::report::Message) -> bool {
    is_schema_violation(
        m,
        "opf.content_document.schema_violation",
        ViolationKind::ElementNotAllowed,
    ) && m
        .params
        .first()
        .is_some_and(|e| XHTML11_INLINE.contains(&e.as_str()))
        && m.params.iter().skip(1).any(|p| p == "div")
}

/// The containers whose XHTML 1.1 content model **requires block content and
/// admits `<div>`** — the ones a neutral wrapper actually repairs.
///
/// `<ol>`/`<ul>` want an `<li>` and `<head>` wants a `<title>`; those wrappers
/// assert what the content *is*, which is a judgement rather than a determinate
/// repair, so they are declined. On the 125-book shelf this list is not a
/// compromise but the whole population: stray text is reported in exactly these
/// two containers and nowhere else.
const WRAPPABLE_CONTAINERS: &[&str] = &["blockquote", "body"];

/// Is this finding "the container has non-block content where the grammar wants
/// block content"?
///
/// Two *kinds* describe that one defect from opposite ends, and both are
/// matched — this one and [`is_stray_text_in_body`]. A `<blockquote>` holding
/// only text draws `StrayText` **and** `IncompleteContent`, because its model
/// requires at least one block child; a container holding only an inline
/// element draws just the second. Wrapping the run clears whichever fired.
fn is_incomplete_container(m: &epubveri::report::Message) -> bool {
    is_schema_violation(
        m,
        "opf.content_document.schema_violation",
        ViolationKind::IncompleteContent,
    ) && m
        .params
        .first()
        .is_some_and(|c| WRAPPABLE_CONTAINERS.contains(&c.as_str()))
}

/// Is this finding "stray text sits directly in a container that wants blocks"?
///
/// Two conditions, because `opf.content_document.schema_violation` is one rule
/// over a whole grammar: [`ViolationKind::StrayText`] says which kind of
/// violation this is (see [`is_schema_violation`]), and `params[0]` says which
/// container it is in. Both are required — the kind alone would match stray text
/// in an `<ol>`, where the correct wrapper is an `<li>` and asserting that is a
/// judgement; the param alone would match any other violation naming `body`.
fn is_stray_text_in_body(m: &epubveri::report::Message) -> bool {
    is_schema_violation(
        m,
        "opf.content_document.schema_violation",
        ViolationKind::StrayText,
    ) && m
        .params
        .first()
        .is_some_and(|c| WRAPPABLE_CONTAINERS.contains(&c.as_str()))
}

/// The spans to wrap: every maximal run of non-block content sitting directly
/// inside a [`WRAPPABLE_CONTAINERS`] element. `None` (decline) if the document
/// doesn't parse or holds no such container; an empty vec means there was
/// nothing to wrap.
///
/// The containers never overlap. A `<blockquote>` is a block element, so it ends
/// a run in whatever holds it, and its own children are walked separately.
fn plan_body_text_wrapping(text: &str) -> Option<Vec<Range<usize>>> {
    let prepared = prepare_content_doc(text);
    let doc = prepared.parse()?;
    let containers: Vec<_> = doc
        .descendants()
        .filter(|n| n.is_element() && WRAPPABLE_CONTAINERS.contains(&n.tag_name().name()))
        .collect();
    if containers.is_empty() {
        return None;
    }
    let mut spans: Vec<Range<usize>> = Vec::new();
    for container in containers {
        spans.extend(runs_in(&prepared, text, container));
    }
    spans.sort_by_key(|r| r.start);
    Some(spans)
}

/// The maximal runs of non-block content among `container`'s direct children.
fn runs_in(prepared: &PreparedDoc, text: &str, container: roxmltree::Node) -> Vec<Range<usize>> {
    let kids: Vec<_> = container.children().collect();
    let mut spans: Vec<Range<usize>> = Vec::new();
    let mut i = 0;
    while i < kids.len() {
        let BodyChild::Content(start) = classify_body_child(prepared, text, kids[i]) else {
            i += 1;
            continue;
        };
        // Extend over every following run member, stepping across the
        // whitespace between them so one rendered line becomes one <div>.
        let (mut end, mut last) = (start.end, i);
        let mut j = i + 1;
        while j < kids.len() {
            match classify_body_child(prepared, text, kids[j]) {
                BodyChild::Content(span) => {
                    end = span.end;
                    last = j;
                    j += 1;
                }
                BodyChild::Whitespace => j += 1,
                BodyChild::Barrier => break,
            }
        }
        spans.push(start.start..end);
        i = last + 1;
    }
    spans
}

/// XHTML 1.1's Inline content set — the reference standard's own list, which is
/// why it can be stated rather than guessed at. An element outside it ends a run
/// (see [`BodyChild::Barrier`]).
const XHTML11_INLINE: &[&str] = &[
    "a", "abbr", "acronym", "b", "bdo", "big", "br", "button", "cite", "code", "dfn", "em", "i",
    "img", "input", "kbd", "label", "map", "object", "q", "samp", "select", "small", "span",
    "strong", "sub", "sup", "textarea", "tt", "var",
];

/// What a child of `<body>` means to the run-builder.
enum BodyChild {
    /// Non-block content to wrap: stray text, or an inline element.
    Content(Range<usize>),
    /// Whitespace between run members — stepped over, and kept inside the
    /// wrapper so the source's own line breaks survive.
    Whitespace,
    /// Anything else. A block-level element is already valid here; an element
    /// XHTML 1.1 does not have at all (`figure`, `section`, `figcaption`) is
    /// **not** repairable by wrapping — the grammar would still not know it, so
    /// the violation would move rather than clear. Both end the run.
    Barrier,
}

fn classify_body_child(prepared: &PreparedDoc, text: &str, node: roxmltree::Node) -> BodyChild {
    if node.is_text() {
        let range = prepared.unshift(node.range());
        // The node's own source, so entity references keep their real width.
        let Some(raw) = text.get(range.clone()) else {
            return BodyChild::Whitespace;
        };
        return match trimmed_span(range, raw) {
            Some(span) => BodyChild::Content(span),
            None => BodyChild::Whitespace,
        };
    }
    if node.is_element() && XHTML11_INLINE.contains(&node.tag_name().name()) {
        return BodyChild::Content(prepared.unshift(node.range()));
    }
    BodyChild::Barrier
}

/// `RSC-005` / `htm.obsolete_attribute`, the legacy `<a name="…">` anchor: an
/// attribute XHTML 1.1 removed and epubcheck rejects. `params[0]` is the
/// attribute's name, and this fixer handles exactly one member of a family that
/// also carries `<br clear>` and other presentational leftovers — see
/// `docs/FIXERS.md` for why only the anchor has a determinate repair.
///
/// Drops `name` **only where the element already carries an `id` with the same
/// value**, i.e. where the two attributes say the same thing and every
/// `#fragment` targeting the anchor resolves through the `id` regardless. That
/// makes it a deletion which loses nothing at all, hence `AutoSafe`.
///
/// Deliberately does *not* rename `name` → `id` when there is no `id`: an `id`
/// must be a valid NCName and unique in the document, and a legacy `name` is
/// under neither constraint, so the rename can manufacture a new finding.
fn anchor_name_attrs(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let mut docs: BTreeSet<String> = BTreeSet::new();
    for m in &report.messages {
        if m.rule == Some("htm.obsolete_attribute")
            && m.params.first().is_some_and(|p| p == "name")
            && let Some(loc) = m.location.as_deref()
        {
            docs.insert(loc.to_string());
        }
    }

    let mut fixes = Vec::new();
    for doc in docs {
        let Some(text) = ws.get_text(&doc) else {
            continue;
        };
        let Some(spans) = plan_anchor_name_drops(&text) else {
            continue; // won't parse — decline
        };
        if spans.is_empty() {
            continue; // no <a> matches the shape we repair
        }

        let n = spans.len();
        let preview: Vec<Change> = spans
            .iter()
            .take(8)
            .map(|r| Change {
                path: doc.clone(),
                note: format!("drop redundant attribute:{}", &text[r.clone()]),
            })
            .collect();
        let doc_for_apply = doc.clone();

        fixes.push(ProposedFix {
            fix_id: "fix.anchor_name",
            addresses_id: "RSC-005".to_string(),
            addresses_rule: Some("htm.obsolete_attribute"),
            addresses_severity: addressed_severity(
                report,
                "RSC-005",
                Some("htm.obsolete_attribute"),
            ),
            tier: Tier::AutoSafe,
            title: format!(
                "Drop {n} legacy <a name> attribute{} in {doc}",
                if n == 1 { "" } else { "s" }
            ),
            rationale:
                "`name` on `<a>` is how a link target was declared before `id` existed; XHTML 1.1 \
                 removed it. Each of these elements already carries an `id` with the identical \
                 value, so the anchor is declared the modern way too and every `#fragment` \
                 pointing at it resolves through that `id`. Deleting the duplicate declaration \
                 loses nothing: no text, no other attribute, and nothing outside the attribute's \
                 own span is touched, and nothing that linked to the anchor moves."
                    .to_string(),
            preview,
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&doc_for_apply)
                    && let Some(spans) = plan_anchor_name_drops(&text)
                {
                    let edits = spans
                        .into_iter()
                        .map(|range| MetaEdit {
                            range,
                            replacement: String::new(),
                        })
                        .collect();
                    ws.set_text(&doc_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// The spans to delete: every `<a>`'s `name` attribute whose value the element's
/// own `id` already carries. `None` (decline) if the document doesn't parse.
fn plan_anchor_name_drops(text: &str) -> Option<Vec<Range<usize>>> {
    let prepared = prepare_content_doc(text);
    let doc = prepared.parse()?;
    let mut spans = Vec::new();
    for node in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "a")
    {
        let Some(name) = node.attr_no_ns("name") else {
            continue;
        };
        // Not `id != name` — an absent id is its own decline, spelled out here so
        // the two cases can't be collapsed by accident later.
        if node.attr_no_ns("id") != Some(name) {
            continue;
        }
        let Some(attr) = node
            .attributes()
            .find(|a| a.namespace().is_none() && a.name() == "name")
        else {
            continue;
        };
        spans.push(attr_span_with_leading_space(
            text,
            prepared.unshift(attr.range()),
        ));
    }
    Some(spans)
}

/// `RSC-005` / `htm.obsolete_attribute`, `params[0] == "clear"`: the
/// presentational `<br clear="all">` older calibre writes on every page
/// break. Deletes the attribute **only where nothing in the book can float**
/// ([`book_may_float`]). `clear` positions a box relative to floats and
/// nothing else (CSS 2.1 §9.5.2). Without a float, the EPUB 2 reader that
/// ignores the attribute and the browser-based one that maps it to the
/// property draw the same page, and deleting it keeps that page. Where a
/// float exists, the two readings differ, and which one the author meant is
/// a guess, so the book is declined.
///
/// Acts only on the `<br>` elements epubveri reported (by `element_path`), so
/// it cannot outlive a finding. There is one proposal for the whole book,
/// since the edit is the same in every chapter. `ConfirmNeeded`: the float
/// check is ours, and a reader's own stylesheet is outside what we can read.
fn br_clear_without_float(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // document -> the reported `<br>` paths, `/@clear` stripped
    let mut by_doc: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for m in &report.messages {
        // The path's last step names the attribute (`…/h:br[1]/@clear`), so it
        // is the test; `params[0]` says the same and is not read again.
        if m.rule != Some("htm.obsolete_attribute") {
            continue;
        }
        let (Some(doc), Some(np)) = (m.location.as_deref(), m.element_path.as_ref()) else {
            continue;
        };
        let Some(path) = svg_reported_path(np) else {
            continue;
        };
        let Some(element) = path.strip_suffix("/@clear") else {
            continue;
        };
        by_doc
            .entry(doc.to_string())
            .or_default()
            .insert(element.to_string());
    }
    if by_doc.is_empty() || book_may_float(ws) {
        return Vec::new();
    }

    let mut docs: Vec<(String, BTreeSet<usize>, usize)> = Vec::new();
    for (doc, reported) in by_doc {
        let Some(text) = ws.get_text(&doc) else {
            continue;
        };
        let Some(all) = br_clears(&text) else {
            continue; // won't parse — decline
        };
        let picked: BTreeSet<usize> = all
            .iter()
            .enumerate()
            .filter(|(_, (path, _))| reported.contains(path))
            .map(|(i, _)| i)
            .collect();
        if !picked.is_empty() {
            docs.push((doc, picked, all.len()));
        }
    }
    if docs.is_empty() {
        return Vec::new();
    }

    let n: usize = docs.iter().map(|(_, picked, _)| picked.len()).sum();
    let files = docs.len();
    let preview: Vec<Change> = docs
        .iter()
        .take(6)
        .map(|(doc, picked, _)| Change {
            path: doc.clone(),
            note: format!(
                "drop clear= from {} <br> element{}",
                picked.len(),
                if picked.len() == 1 { "" } else { "s" }
            ),
        })
        .collect();
    let docs_for_apply = docs;

    vec![ProposedFix {
        fix_id: "fix.br_clear_without_float",
        addresses_id: "RSC-005".to_string(),
        addresses_rule: Some("htm.obsolete_attribute"),
        addresses_severity: addressed_severity(report, "RSC-005", Some("htm.obsolete_attribute")),
        tier: Tier::ConfirmNeeded,
        title: format!(
            "Drop `clear` from {n} <br> element{} in {files} file{}",
            if n == 1 { "" } else { "s" },
            if files == 1 { "" } else { "s" }
        ),
        rationale: "`clear` on `<br>` is a presentational attribute XHTML 1.1 does not have. It \
                    only says where a line goes relative to floating boxes, and nothing in this \
                    book floats: no stylesheet or style attribute sets `float`, and no element is \
                    aligned left or right. A reader that ignores the attribute and one that \
                    applies it already draw the same page, so deleting it changes nothing a \
                    reader sees. No text, no other attribute and no other element is touched."
            .to_string(),
        preview,
        apply_fn: Box::new(move |ws: &mut Workspace| {
            for (doc, picked, total) in &docs_for_apply {
                if let Some(text) = ws.get_text(doc)
                    && let Some(spans) = br_clear_spans_at(&text, picked, *total)
                {
                    let edits = spans
                        .into_iter()
                        .map(|range| MetaEdit {
                            range,
                            replacement: String::new(),
                        })
                        .collect();
                    ws.set_text(doc, apply_edits(&text, edits));
                }
            }
        }),
    }]
}

/// Every XHTML `<br>` carrying `clear`, in document order: its element path
/// and the span to delete (the attribute with the whitespace before it).
/// `None` (decline) if the document doesn't parse.
fn br_clears(text: &str) -> Option<Vec<(String, Range<usize>)>> {
    let prepared = prepare_content_doc(text);
    let doc = prepared.parse()?;
    let mut out = Vec::new();
    for node in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "br")
    {
        let Some(path) = xhtml_element_path(node) else {
            continue;
        };
        let Some(attr) = node
            .attributes()
            .find(|a| a.namespace().is_none() && a.name() == "clear")
        else {
            continue;
        };
        out.push((
            path,
            attr_span_with_leading_space(text, prepared.unshift(attr.range())),
        ));
    }
    Some(out)
}

/// The spans to delete when the fix is applied: the `picked` ones, counted
/// among the document's `<br clear>` elements in order. The plan picks them
/// by `element_path` on the original text, but a fix applied before this one
/// can move them (`fix.bare_text_in_body` wraps text in a `<div>`), so the
/// paths no longer match. No other fixer adds or removes a `clear`, so the
/// k-th `<br clear>` is still the same element. If the count has changed,
/// that is not known, and the document is left alone (`None`).
fn br_clear_spans_at(
    text: &str,
    picked: &BTreeSet<usize>,
    total: usize,
) -> Option<Vec<Range<usize>>> {
    let all = br_clears(text)?;
    if all.len() != total {
        return None;
    }
    Some(
        all.into_iter()
            .enumerate()
            .filter(|(i, _)| picked.contains(i))
            .map(|(_, (_, span))| span)
            .collect(),
    )
}

/// The span of the `name` value to lowercase in `text`: the one `<meta>`
/// whose `name`, trimmed of XML whitespace, is `viewport` in another ASCII
/// letter case. `None` (declined) if there is no such `<meta>` or more than
/// one (an exact `<meta name="viewport">` counts), if the document does not
/// parse, or if the value's source bytes are not its value (a character
/// reference, or whitespace the parser normalized). epubveri matches
/// `<meta>` by local name, and so does this.
fn viewport_name_span(text: &str) -> Option<Range<usize>> {
    let prepared = prepare_content_doc(text);
    let doc = prepared.parse()?;
    let mut found = Vec::new();
    for node in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "meta")
    {
        let Some(attr) = node
            .attributes()
            .find(|a| a.namespace().is_none() && a.name() == "name")
        else {
            continue;
        };
        // An exact `viewport` matches too, so beside a miscased one it makes
        // two, and the document is declined.
        if attr
            .value()
            .trim_matches(is_xml_space)
            .eq_ignore_ascii_case("viewport")
        {
            found.push(attr);
        }
    }
    let [attr] = found.as_slice() else {
        return None;
    };
    let span = attr_value_span(text, prepared.unshift(attr.range()))?;
    (text.get(span.clone())? == attr.value()).then_some(span)
}

/// `text` with the `viewport_name_span` value ASCII-lowercased, or `None`.
fn lowercase_viewport_name(text: &str) -> Option<String> {
    let span = viewport_name_span(text)?;
    let mut out = text.to_string();
    out.replace_range(span.clone(), &text[span].to_ascii_lowercase());
    Some(out)
}

/// [`viewport_name_case`]'s rule (`HTM-046`).
const VIEWPORT_MISSING_META: &str = "layout.viewport.missing_meta";

/// `HTM-046`: a fixed-layout XHTML document has no `<meta>`
/// named exactly `viewport`, but has one named `Viewport` (another case).
/// HTML compares meta names ASCII case-insensitively (§4.2.5), so a reader
/// already lays the page out by it; EPUB 3.3 appendix F wants the exact
/// string. The value is lowercased in place. A trial on a copy of the book
/// declines a document where any `(id, rule)` count rises (a `content` the viewport grammar rejects). See `docs/FIXERS.md`.
fn viewport_name_case(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let docs: BTreeSet<&str> = report
        .messages
        .iter()
        .filter(|m| m.rule == Some(VIEWPORT_MISSING_META))
        .filter_map(|m| m.location.as_deref())
        .collect();
    let mut planned: BTreeMap<String, String> = BTreeMap::new();
    for doc in docs {
        if let Some(after) = ws
            .get_text(doc)
            .as_deref()
            .and_then(lowercase_viewport_name)
        {
            planned.insert(doc.to_string(), after);
        }
    }
    if planned.is_empty() {
        return Vec::new();
    }
    let Some(worse) = viewport_trial(report, ws, &planned) else {
        return Vec::new();
    };
    planned.retain(|doc, _| !worse.contains(doc));
    if planned.is_empty() {
        return Vec::new();
    }
    let docs: Vec<String> = planned.into_keys().collect();
    let n = docs.len();
    vec![ProposedFix {
        fix_id: "fix.viewport_name_case",
        addresses_id: "HTM-046".to_string(),
        addresses_rule: Some(VIEWPORT_MISSING_META),
        addresses_severity: addressed_severity(report, "HTM-046", Some(VIEWPORT_MISSING_META)),
        tier: Tier::AutoSafe,
        title: format!(
            "Lowercase the viewport tag's name in {n} fixed-layout document{}",
            if n == 1 { "" } else { "s" }
        ),
        rationale: "EPUB 3.3 requires a fixed-layout document's viewport `<meta>` to be named \
                    exactly `viewport`. This one is named in another letter case. HTML compares \
                    meta names ASCII case-insensitively, so a reader already takes it for the \
                    viewport tag and lays the page out by it. Only the letters of the name \
                    change; its `content` and everything else stay as they are."
            .to_string(),
        preview: docs
            .iter()
            .take(6)
            .map(|d| Change {
                path: d.clone(),
                note: "lowercase <meta name> to \"viewport\"".to_string(),
            })
            .collect(),
        apply_fn: Box::new(move |ws: &mut Workspace| {
            for doc in &docs {
                if let Some(after) = ws
                    .get_text(doc)
                    .as_deref()
                    .and_then(lowercase_viewport_name)
                {
                    ws.set_text(doc, after);
                }
            }
        }),
    }]
}

/// Apply every planned rename to a copy of the book and return the
/// documents in which any `(id, rule)` count located there rose. `HTM-046`
/// itself cannot stay: the renamed value, trimmed, is exactly `viewport`. `None` if the copy cannot be
/// built or read, and the caller then declines.
fn viewport_trial(
    report: &Report,
    ws: &Workspace,
    planned: &BTreeMap<String, String>,
) -> Option<BTreeSet<String>> {
    let mut trial = Workspace::load(&ws.serialize().ok()?).ok()?;
    for (doc, after) in planned {
        trial.set_text(doc, after.clone());
    }
    let after = trial.detect().ok()?;
    let counts = |r: &Report| {
        let mut c: BTreeMap<(String, &str, Option<&str>), usize> = BTreeMap::new();
        for m in &r.messages {
            if let Some(doc) = m.location.as_deref()
                && planned.contains_key(doc)
            {
                *c.entry((doc.to_string(), m.id, m.rule)).or_default() += 1;
            }
        }
        c
    };
    let before = counts(report);
    Some(
        counts(&after)
            .into_iter()
            .filter(|(key, n)| *n > before.get(key).copied().unwrap_or(0))
            .map(|((doc, _, _), _)| doc)
            .collect(),
    )
}

/// The `<body>` attributes `fix.body_link_colors` deletes.
const BODY_LINK_ATTRS: [&str; 3] = ["link", "vlink", "alink"];

/// One attribute to delete: its name, and its span with the whitespace
/// before it.
type AttrDrop = (&'static str, Range<usize>);

/// `RSC-005` / `htm.obsolete_attribute`, `params[0]` ∈ {`link`, `vlink`,
/// `alink`} on `<body>`. HTML §15.3.2 maps each to a presentational hint
/// that sets `color` on the document's links (`:link`, `:visited`, `:active`).
/// The fixer deletes the attribute **only where that hint colours nothing**
/// ([`body_link_drops`]): its value is not a colour, the document has no link,
/// or author CSS certainly sets `color` on every link (a hint is overridden by
/// any author-origin declaration, CSS Cascade 5 §6.5). Then the EPUB 2 reader
/// that ignores the attribute and the browser that applies it draw the same
/// page, and deleting it keeps that page.
///
/// Acts only on the attributes epubveri reported (by `element_path`). One
/// proposal for the whole book, as for `fix.br_clear_without_float`.
/// `ConfirmNeeded`: the cascade answer is ours, and a reader's own stylesheet
/// is outside what we can read.
fn body_link_colors(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // document -> (the reported `<body>` path, the attributes reported on it)
    let mut by_doc: BTreeMap<String, BTreeMap<String, BTreeSet<&'static str>>> = BTreeMap::new();
    for m in &report.messages {
        if m.rule != Some("htm.obsolete_attribute") {
            continue;
        }
        let (Some(doc), Some(np)) = (m.location.as_deref(), m.element_path.as_ref()) else {
            continue;
        };
        let Some(path) = svg_reported_path(np) else {
            continue;
        };
        let Some((element, attr)) = BODY_LINK_ATTRS.iter().find_map(|a| {
            path.strip_suffix(&format!("/@{a}"))
                .map(|e| (e.to_string(), *a))
        }) else {
            continue;
        };
        by_doc
            .entry(doc.to_string())
            .or_default()
            .entry(element)
            .or_default()
            .insert(attr);
    }

    let mut docs: Vec<(String, BTreeSet<&'static str>)> = Vec::new();
    let mut n = 0;
    for (doc, reported) in by_doc {
        let Some(text) = ws.get_text(&doc) else {
            continue;
        };
        let Some((body_path, dropped)) = body_link_drops(ws, &doc, &text, &BODY_LINK_ATTRS) else {
            continue;
        };
        // Only the attributes reported on this very `<body>`.
        let Some(attrs) = reported.get(&body_path) else {
            continue;
        };
        let picked: BTreeSet<&'static str> = dropped
            .into_iter()
            .map(|(a, _)| a)
            .filter(|a| attrs.contains(a))
            .collect();
        if !picked.is_empty() {
            n += picked.len();
            docs.push((doc, picked));
        }
    }
    if docs.is_empty() {
        return Vec::new();
    }

    let files = docs.len();
    let preview: Vec<Change> = docs
        .iter()
        .take(6)
        .map(|(doc, picked)| Change {
            path: doc.clone(),
            note: format!(
                "drop {} from <body>",
                picked
                    .iter()
                    .map(|a| format!("{a}="))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        })
        .collect();
    let docs_for_apply = docs;

    vec![ProposedFix {
        fix_id: "fix.body_link_colors",
        addresses_id: "RSC-005".to_string(),
        addresses_rule: Some("htm.obsolete_attribute"),
        addresses_severity: addressed_severity(report, "RSC-005", Some("htm.obsolete_attribute")),
        tier: Tier::ConfirmNeeded,
        title: format!(
            "Drop {n} link colour attribute{} from <body> in {files} file{}",
            if n == 1 { "" } else { "s" },
            if files == 1 { "" } else { "s" }
        ),
        rationale: "`link`, `vlink` and `alink` on `<body>` are presentational attributes XHTML \
                    1.1 does not have. Each only sets the colour of the document's links, and \
                    here it colours nothing: the document has no link, the value is not a \
                    colour, or the book's own CSS already sets the colour of every link, which \
                    overrides the attribute. A reader that ignores the attribute and one that \
                    applies it already draw the same page, so deleting it changes nothing a \
                    reader sees. No text, no other attribute and no other element is touched."
            .to_string(),
        preview,
        apply_fn: Box::new(move |ws: &mut Workspace| {
            for (doc, picked) in &docs_for_apply {
                let Some(text) = ws.get_text(doc) else {
                    continue;
                };
                // The `<body>` is found by name, so a fix that moved content
                // inside it does not matter; the conditions are asked again.
                let attrs: Vec<&str> = picked.iter().copied().collect();
                if let Some((_, drops)) = body_link_drops(ws, doc, &text, &attrs) {
                    let edits = drops
                        .into_iter()
                        .map(|(_, range)| MetaEdit {
                            range,
                            replacement: String::new(),
                        })
                        .collect();
                    ws.set_text(doc, apply_edits(&text, edits));
                }
            }
        }),
    }]
}

/// Which of `attrs` on the document's `<body>` colour nothing, with the span
/// to delete for each (the attribute and the whitespace before it), and the
/// body's element path. `None` when the document does not parse, has no
/// single XHTML `<body>`, or none of `attrs` can go. The cases are in
/// `docs/FIXERS.md`.
fn body_link_drops(
    ws: &Workspace,
    doc_name: &str,
    text: &str,
    attrs: &[&'static str],
) -> Option<(String, Vec<AttrDrop>)> {
    const XHTML: &str = "http://www.w3.org/1999/xhtml";
    let prepared = prepare_content_doc(text);
    let doc = prepared.parse()?;
    let mut bodies = doc
        .descendants()
        .filter(|n| n.is_element() && n.has_tag_name((XHTML, "body")));
    let body = bodies.next()?;
    if bodies.next().is_some() {
        return None;
    }
    let body_path = xhtml_element_path(body)?;

    // Case 2 does not depend on the attribute; case 4 asks each one in its
    // own link states.
    let links = possible_links(&doc);
    let coloured = match &links {
        Some(links) if !links.is_empty() => coloured_link_attrs(ws, doc_name, &doc, links, attrs),
        _ => BTreeSet::new(),
    };

    let mut drops = Vec::new();
    for &name in attrs {
        let Some(attr) = body
            .attributes()
            .find(|a| a.namespace().is_none() && a.name() == name)
        else {
            continue;
        };
        let colours_nothing = links
            .as_ref()
            .is_some_and(|l| l.is_empty() || coloured.contains(name));
        if is_not_a_legacy_colour(attr.value()) || colours_nothing {
            drops.push((
                name,
                attr_span_with_leading_space(text, prepared.unshift(attr.range())),
            ));
        }
    }
    (!drops.is_empty()).then_some((body_path, drops))
}

/// Case 1: the rules for parsing a legacy colour value (HTML §2.3.6) return
/// failure, so the hint is never applied. Failure is the empty string (the
/// first step) and `transparent` after stripping ASCII whitespace (the second
/// and third). A value that is only whitespace is not counted: the steps do
/// not say what it gives.
fn is_not_a_legacy_colour(value: &str) -> bool {
    value.is_empty()
        || value
            .trim_matches(|c: char| c.is_ascii_whitespace())
            .eq_ignore_ascii_case("transparent")
}

/// Every element of the document that could match `:link` or `:visited`:
/// any element outside `<head>` carrying `href` or `xlink:href`, in any
/// namespace. Wider than HTML's `a`/`area`, since other specifications may
/// make more elements links. `None` (decline) when the document holds a
/// `<script>`, which could add a link.
fn possible_links<'a, 'i>(
    doc: &'a roxmltree::Document<'i>,
) -> Option<Vec<roxmltree::Node<'a, 'i>>> {
    const XHTML: &str = "http://www.w3.org/1999/xhtml";
    const XLINK: &str = "http://www.w3.org/1999/xlink";
    let mut links = Vec::new();
    for n in doc.descendants().filter(|n| n.is_element()) {
        if n.tag_name().name() == "script" {
            return None;
        }
        let is_link = n.attr_no_ns("href").is_some() || n.attribute((XLINK, "href")).is_some();
        if is_link && !n.ancestors().any(|a| a.has_tag_name((XHTML, "head"))) {
            links.push(n);
        }
    }
    Some(links)
}

/// Cases 3 and 4: which of `attrs` author CSS overrides on every link, in
/// every state that attribute's hint applies to (styloria's cascade, `Yes`
/// for `color`; [`LinkState`]). Case 3 is the same question with the states
/// unknown, and the answer is monotone, so asking with the states known
/// keeps every case 3 `Yes`.
///
/// **Only a false `Yes` is a risk, and only a sheet we count but the reader
/// may not apply can make one.** The hint sits below the author origin, so a
/// sheet we do not read (remote, `@import`ed, named by `xml-stylesheet`) can
/// only add author declarations, which never bring the hint back. So those
/// are left out, not declined. What is counted is each sheet that always
/// applies: a `<style>` or a `<link rel="stylesheet">` in the book, with no
/// `title` (a titled sheet is switched off when the reader picks another
/// set) and not `alternate`. A `media` other than `all` is passed as
/// `conditional`, which turns its rules' answers into `Unknown`. `false`
/// (decline) on a counted sheet that does not decode losslessly, which could
/// be misread into a `color` it does not hold.
fn coloured_link_attrs(
    ws: &Workspace,
    doc_name: &str,
    doc: &roxmltree::Document,
    links: &[roxmltree::Node],
    attrs: &[&'static str],
) -> BTreeSet<&'static str> {
    const XHTML: &str = "http://www.w3.org/1999/xhtml";
    let conditional = |n: roxmltree::Node| {
        n.attr_no_ns("media").is_some_and(|m| {
            let m = m.trim_matches(|c: char| c.is_ascii_whitespace());
            !m.is_empty() && !m.eq_ignore_ascii_case("all")
        })
    };
    let mut texts: Vec<(String, bool)> = Vec::new();
    for n in doc.descendants() {
        if n.attr_no_ns("title").is_some() {
            continue;
        }
        if n.has_tag_name((XHTML, "style")) {
            texts.push((
                n.children().filter_map(|c| c.text()).collect(),
                conditional(n),
            ));
        } else if n.has_tag_name((XHTML, "link")) {
            let rel = n.attr_no_ns("rel").unwrap_or_default().to_ascii_lowercase();
            let rel: Vec<&str> = rel.split_ascii_whitespace().collect();
            if !rel.contains(&"stylesheet") || rel.contains(&"alternate") {
                continue;
            }
            let Some(name) = n
                .attr_no_ns("href")
                .and_then(|h| resolve_against(doc_name, h))
            else {
                continue;
            };
            // A file that is not a stylesheet is not applied as one: a
            // browser refuses a sheet whose type is not `text/css`.
            if !crate::workspace::is_stylesheet(&name) {
                continue;
            }
            if !ws.text_round_trips(&name) {
                return BTreeSet::new();
            }
            let Some(css) = ws.get_text(&name) else {
                continue; // not in the book: we cannot read it, and need not
            };
            texts.push((css, conditional(n)));
        }
    }
    let parsed: Vec<_> = texts
        .iter()
        .map(|(t, _)| styloria::parse_stylesheet(t).0)
        .collect();
    let sheets: Vec<styloria::Sheet> = parsed
        .iter()
        .zip(&texts)
        .map(|(stylesheet, (_, conditional))| styloria::Sheet {
            stylesheet,
            conditional: *conditional,
        })
        .collect();
    let cascade = styloria::Cascade::new(&sheets);
    let inline: Vec<_> = links
        .iter()
        .map(|link| {
            link.attr_no_ns("style")
                .map(|s| styloria::parse_block_contents(s).0)
        })
        .collect();
    attrs
        .iter()
        .copied()
        .filter(|&attr| {
            LinkState::for_attr(attr).iter().all(|&state| {
                links.iter().zip(&inline).all(|(link, inline)| {
                    let node = StatedNode {
                        node: *link,
                        state,
                        subject: link.id(),
                    };
                    cascade
                        .style_for(&node, inline.as_deref())
                        .property("color")
                        .status
                        == styloria::Match::Yes
                })
            })
        })
        .collect()
}

/// The state of a link that one of `<body>`'s attributes colours (HTML
/// §15.3.2): `link` the unvisited ones, `vlink` the visited, `alink` the
/// active ones, visited or not.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum LinkState {
    Unvisited,
    Visited,
    ActiveUnvisited,
    ActiveVisited,
}

impl LinkState {
    fn for_attr(attr: &str) -> &'static [LinkState] {
        match attr {
            "link" => &[LinkState::Unvisited],
            "vlink" => &[LinkState::Visited],
            _ => &[LinkState::ActiveUnvisited, LinkState::ActiveVisited],
        }
    }
    fn visited(self) -> bool {
        matches!(self, LinkState::Visited | LinkState::ActiveVisited)
    }
    fn active(self) -> bool {
        matches!(self, LinkState::ActiveUnvisited | LinkState::ActiveVisited)
    }
}

/// What an element is to `:link` and `:visited`: a link by HTML or SVG, an
/// element with an `href` some other specification might make a link, or no
/// link at all.
#[derive(PartialEq, Eq)]
enum LinkKind {
    Link,
    Maybe,
    NotLink,
}

fn link_kind(n: roxmltree::Node) -> LinkKind {
    const XHTML: &str = "http://www.w3.org/1999/xhtml";
    const SVG: &str = "http://www.w3.org/2000/svg";
    const XLINK: &str = "http://www.w3.org/1999/xlink";
    let href = n.attr_no_ns("href").is_some();
    let xlink = n.attribute((XLINK, "href")).is_some();
    let html_link = href && (n.has_tag_name((XHTML, "a")) || n.has_tag_name((XHTML, "area")));
    let svg_link = (href || xlink) && n.has_tag_name((SVG, "a"));
    if html_link || svg_link {
        LinkKind::Link
    } else if href || xlink {
        LinkKind::Maybe
    } else {
        LinkKind::NotLink
    }
}

/// An element asked about in one [`LinkState`]: every link of the document
/// is in that state, and `subject` is the link the question is about, the one
/// that is active in the `alink` states. The table is in `docs/FIXERS.md`.
#[derive(Clone, Copy)]
struct StatedNode<'a, 'i> {
    node: roxmltree::Node<'a, 'i>,
    state: LinkState,
    subject: roxmltree::NodeId,
}

impl<'a, 'i> StatedNode<'a, 'i> {
    fn with(&self, node: Option<roxmltree::Node<'a, 'i>>) -> Option<Self> {
        node.map(|node| StatedNode { node, ..*self })
    }
}

impl styloria::Element for StatedNode<'_, '_> {
    fn parent(&self) -> Option<Self> {
        self.with(self.node.parent_element())
    }
    fn prev_sibling(&self) -> Option<Self> {
        self.with(self.node.prev_sibling_element())
    }
    fn next_sibling(&self) -> Option<Self> {
        self.with(self.node.next_sibling_element())
    }
    fn has_children(&self) -> bool {
        StyledNode(self.node).has_children()
    }
    fn local_name(&self) -> &str {
        self.node.tag_name().name()
    }
    fn namespace(&self) -> Option<&str> {
        self.node.tag_name().namespace()
    }
    fn attribute(&self, local_name: &str) -> Option<&str> {
        self.node
            .attributes()
            .find(|a| a.namespace().is_none() && a.name() == local_name)
            .map(|a| a.value())
    }
    fn attribute_ns(&self, namespace_uri: &str, local_name: &str) -> Option<&str> {
        self.node.attribute((namespace_uri, local_name))
    }
    fn is_html_document(&self) -> bool {
        false
    }
    fn pseudo_class(&self, name: &str) -> styloria::Match {
        use styloria::Match;
        let kind = link_kind(self.node);
        match name {
            "link" | "visited" | "any-link" => match kind {
                LinkKind::NotLink => Match::No,
                LinkKind::Maybe => Match::Unknown,
                LinkKind::Link => match name {
                    "link" => Match::from(!self.state.visited()),
                    "visited" => Match::from(self.state.visited()),
                    _ => Match::Yes,
                },
            },
            "active"
                if self.state.active()
                    && kind == LinkKind::Link
                    && self.node.id() == self.subject =>
            {
                Match::Yes
            }
            _ => Match::Unknown,
        }
    }
}

/// Whether anything in the book can make a box float, or a file that would
/// have to be read to say so cannot be. Every stylesheet in the book counts,
/// linked or not. The list is in `docs/FIXERS.md`.
fn book_may_float(ws: &Workspace) -> bool {
    ws.names().any(|name| {
        if crate::workspace::is_stylesheet(name) {
            if !ws.text_round_trips(name) {
                return true;
            }
            return ws.get_text(name).is_none_or(|css| css_may_float(&css));
        }
        if !is_markup_entry(name) {
            return false;
        }
        // `name` comes from `names()`, so the entry exists and `get_text` has
        // it (lossily if it is not UTF-8, which then fails to parse).
        let text = ws.get_text(name).unwrap_or_default();
        let prepared = prepare_content_doc(&text);
        let Some(doc) = prepared.parse() else {
            return true;
        };
        doc.descendants().any(|n| {
            if n.is_pi() {
                return n.pi().is_some_and(|pi| {
                    pi.target == "xml-stylesheet"
                        && pi
                            .value
                            .is_some_and(|v| v.split_whitespace().any(pseudo_attr_is_remote_href))
                });
            }
            if !n.is_element() {
                return false;
            }
            let tag = n.tag_name().name();
            (tag == "style"
                && css_may_float(&n.children().filter_map(|c| c.text()).collect::<String>()))
                || (tag == "link" && n.attr_no_ns("href").is_some_and(is_remote_href))
                || n.attributes()
                    .filter(|a| a.namespace().is_none())
                    .any(|a| match a.name() {
                        "align" => {
                            let v = a.value().trim();
                            v.eq_ignore_ascii_case("left") || v.eq_ignore_ascii_case("right")
                        }
                        "style" => {
                            let (items, _) = styloria::parse_block_contents(a.value());
                            items_may_float(a.value(), &items)
                        }
                        _ => false,
                    })
        })
    })
}

/// Whether a stylesheet holds a `float` that is not `none`, at any depth, or
/// an `@import` (which may bring in a sheet we do not read).
fn css_may_float(css: &str) -> bool {
    let (sheet, _) = styloria::parse_stylesheet(css);
    let mut stack: Vec<&styloria::Spanned<styloria::Rule<'_>>> = sheet.rules.iter().collect();
    while let Some(rule) = stack.pop() {
        if let styloria::Rule::At(a) = &rule.node
            && a.name.eq_ignore_ascii_case("import")
        {
            return true;
        }
        if rule
            .node
            .block()
            .is_some_and(|b| items_may_float(css, &b.node))
        {
            return true;
        }
        push_nested_rules(&rule.node, &mut stack);
    }
    false
}

/// Whether `items` hold, directly, a `float` declaration whose value as
/// written is anything but `none`. Nested rules are walked by the caller.
fn items_may_float(css: &str, items: &[styloria::BlockItem<'_>]) -> bool {
    items.iter().any(|item| match item {
        styloria::BlockItem::Declaration(d) => {
            d.node.name.eq_ignore_ascii_case("float") && !is_value_exactly(css, &d.node, "none")
        }
        styloria::BlockItem::Rule(_) => false,
    })
}

/// Whether a declaration's value, as written, is `word` and nothing else (ASCII
/// case-insensitive). A comment or an escape in it reads as something else.
fn is_value_exactly(css: &str, d: &styloria::Declaration<'_>, word: &str) -> bool {
    let (Some(first), Some(last)) = (d.value.first(), d.value.last()) else {
        return false;
    };
    css.get(first.span.start..last.span.end)
        .is_some_and(|v| v.eq_ignore_ascii_case(word))
}

/// A URL that names a resource outside the book: one with a scheme
/// (`https:`, `file:`, …) or a network-path reference (`//host/…`).
fn is_remote_href(href: &str) -> bool {
    let h = href.trim();
    if h.starts_with("//") {
        return true;
    }
    let Some(colon) = h.find(':') else {
        return false;
    };
    let scheme = &h[..colon];
    scheme
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// An `href="…"` pseudo-attribute of an `xml-stylesheet` instruction whose
/// value is remote. The instruction's data is not parsed as XML, so this
/// reads the one token form; any other spelling of `href` matches nothing,
/// and the sheet it names, if it is in the book, is checked as a stylesheet.
fn pseudo_attr_is_remote_href(token: &str) -> bool {
    token
        .strip_prefix("href=")
        .map(|v| v.trim_matches(|c| c == '"' || c == '\''))
        .is_some_and(is_remote_href)
}

/// `RSC-005` / `opf.content_document.schema_violation`, kind
/// `attribute_not_allowed`, `params[0] == "value"`, on an Adobe ADEPT
/// `<meta name="Adept.resource" value="urn:uuid:…"/>` in a content document's
/// `<head>`.
///
/// Adobe's DRM tooling writes one into every chapter, with the identifier in
/// `value` — an attribute `<meta>` has never had in XHTML 1.1 or HTML. The
/// repair **renames `value` to `content`**, the attribute that carries a named
/// `<meta>`'s value, and touches nothing else: the name and the identifier
/// survive byte for byte. Deleting the element would clear the finding equally
/// well and loses the identifier, so it was measured and rejected
/// (`adept_version_trial.rs`, 544 books, epubveri 0.19.1: 11 books, 445
/// findings, both edits cleared all of them and authored nothing at any
/// severity; only the rename keeps the data).
///
/// **Acts only on the elements epubveri reported.** Each finding's
/// `element_path` names its node (`/h:html[1]/h:head[1]/h:meta[3]/@value`), and
/// a candidate is renamed only when its own path is in that set — so this
/// fixer cannot outlive a finding upstream stops making, which is the failure a
/// file-dispatched fixer is prone to.
///
/// **Declines:** any other `name` (only ADEPT's is known here; another is
/// someone else's vocabulary), and a `<meta>` that already carries `content`
/// (two values, and which one is right is a choice).
fn adept_meta_value(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // document -> the reported element paths, `/@value` stripped
    let mut by_doc: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for m in &report.messages {
        if !is_schema_violation(
            m,
            "opf.content_document.schema_violation",
            ViolationKind::AttributeNotAllowed,
        ) || m.params.first().map(String::as_str) != Some("value")
        {
            continue;
        }
        let (Some(doc), Some(np)) = (m.location.as_deref(), m.element_path.as_ref()) else {
            continue;
        };
        let Some(element) = np.path.strip_suffix("/@value") else {
            continue;
        };
        by_doc
            .entry(doc.to_string())
            .or_default()
            .insert(element.to_string());
    }

    // One proposal for the whole book: the edit is identical in every chapter,
    // and asking once per file would put 71 confirmations in front of one book
    // on the shelf for a single decision.
    let mut docs: Vec<(String, BTreeSet<String>, usize)> = Vec::new();
    for (doc, reported) in by_doc {
        let Some(text) = ws.get_text(&doc) else {
            continue;
        };
        let Some(spans) = plan_adept_renames(&text, &reported) else {
            continue; // won't parse — decline
        };
        if !spans.is_empty() {
            docs.push((doc, reported, spans.len()));
        }
    }
    if docs.is_empty() {
        return Vec::new();
    }

    let n: usize = docs.iter().map(|(_, _, k)| k).sum();
    let files = docs.len();
    let preview: Vec<Change> = docs
        .iter()
        .take(6)
        .map(|(doc, _, k)| Change {
            path: doc.clone(),
            note: format!(
                "rename value= to content= on {k} <meta name=\"Adept.resource\"> element{}",
                if *k == 1 { "" } else { "s" }
            ),
        })
        .collect();
    let docs_for_apply: Vec<(String, BTreeSet<String>)> =
        docs.into_iter().map(|(d, r, _)| (d, r)).collect();

    vec![ProposedFix {
        fix_id: "fix.adept_meta_value",
        addresses_id: "RSC-005".to_string(),
        addresses_rule: Some("opf.content_document.schema_violation"),
        addresses_severity: addressed_severity(
            report,
            "RSC-005",
            Some("opf.content_document.schema_violation"),
        ),
        tier: Tier::AutoSafe,
        title: format!(
            "Rename `value` to `content` on {n} Adobe ADEPT <meta> element{} in {files} file{}",
            if n == 1 { "" } else { "s" },
            if files == 1 { "" } else { "s" }
        ),
        rationale: "Adobe's DRM tooling writes `<meta name=\"Adept.resource\" value=\"…\"/>` into \
                    each chapter. `<meta>` has no `value` attribute; a named `<meta>` carries its \
                    value in `content`. Renaming the attribute makes the element valid and keeps \
                    the name and the identifier exactly as they were. No text, no other element \
                    and no other attribute is touched. A `<meta>` with any other name, or one \
                    that already has `content`, is left alone."
            .to_string(),
        preview,
        apply_fn: Box::new(move |ws: &mut Workspace| {
            for (doc, reported) in &docs_for_apply {
                if let Some(text) = ws.get_text(doc)
                    && let Some(spans) = plan_adept_renames(&text, reported)
                {
                    let edits = spans
                        .into_iter()
                        .map(|range| MetaEdit {
                            range,
                            replacement: "content".to_string(),
                        })
                        .collect();
                    ws.set_text(doc, apply_edits(&text, edits));
                }
            }
        }),
    }]
}

/// The byte ranges of the `value` attribute *names* to rename: one per
/// `<meta name="Adept.resource">` without `content` whose element path is in
/// `reported`. `None` (decline) if the document doesn't parse.
fn plan_adept_renames(text: &str, reported: &BTreeSet<String>) -> Option<Vec<Range<usize>>> {
    let prepared = prepare_content_doc(text);
    let doc = prepared.parse()?;
    let mut spans = Vec::new();
    for node in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "meta")
    {
        if node.attr_no_ns("name") != Some("Adept.resource") || node.attr_no_ns("content").is_some()
        {
            continue;
        }
        let Some(path) = xhtml_element_path(node) else {
            continue;
        };
        if !reported.contains(&path) {
            continue;
        }
        let Some(attr) = node
            .attributes()
            .find(|a| a.namespace().is_none() && a.name() == "value")
        else {
            continue;
        };
        // An attribute's range starts at its name; the exact-output test pins
        // that, so a roxmltree change would fail a test rather than a book.
        let r = prepared.unshift(attr.range());
        spans.push(r.start..r.start + "value".len());
    }
    Some(spans)
}

/// The path epubveri writes into `element_path` for an element whose every
/// ancestor is in the XHTML namespace: `/h:html[1]/h:head[1]/h:meta[3]`, with
/// 1-based indices among same-named siblings. `None` for anything outside that
/// namespace, which then matches no reported path and declines.
fn xhtml_element_path(node: roxmltree::Node) -> Option<String> {
    const XHTML: &str = "http://www.w3.org/1999/xhtml";
    let mut steps = Vec::new();
    for n in node.ancestors().filter(|n| n.is_element()) {
        if n.tag_name().namespace() != Some(XHTML) {
            return None;
        }
        let name = n.tag_name().name();
        let index = 1 + n
            .prev_siblings()
            .skip(1)
            .filter(|s| s.is_element() && s.tag_name() == n.tag_name())
            .count();
        steps.push(format!("/h:{name}[{index}]"));
    }
    steps.reverse();
    Some(steps.concat())
}

/// The rule an SVG attribute its element does not take is reported under
/// (epubveri 0.26.0): `RSC-005` on EPUB 2, `RSC-025` (usage) on EPUB 3.
const SVG_ATTRIBUTE_RULE: &str = "svg.attributes.attribute_not_allowed";

/// The HTML standard's *adjust SVG attributes* table, verbatim (WHATWG HTML,
/// "Parsing HTML documents", 58 rows; fetched 2026-10-14): the camelCase SVG
/// attributes an HTML parser restores from their lowercased form. It is the
/// inverse of exactly the damage this fixer repairs, total and one-to-one on
/// its rows, so a name in the first column has one correct spelling.
const SVG_ATTRIBUTE_CASE: [(&str, &str); 58] = [
    ("attributename", "attributeName"),
    ("attributetype", "attributeType"),
    ("basefrequency", "baseFrequency"),
    ("baseprofile", "baseProfile"),
    ("calcmode", "calcMode"),
    ("clippathunits", "clipPathUnits"),
    ("diffuseconstant", "diffuseConstant"),
    ("edgemode", "edgeMode"),
    ("filterunits", "filterUnits"),
    ("glyphref", "glyphRef"),
    ("gradienttransform", "gradientTransform"),
    ("gradientunits", "gradientUnits"),
    ("kernelmatrix", "kernelMatrix"),
    ("kernelunitlength", "kernelUnitLength"),
    ("keypoints", "keyPoints"),
    ("keysplines", "keySplines"),
    ("keytimes", "keyTimes"),
    ("lengthadjust", "lengthAdjust"),
    ("limitingconeangle", "limitingConeAngle"),
    ("markerheight", "markerHeight"),
    ("markerunits", "markerUnits"),
    ("markerwidth", "markerWidth"),
    ("maskcontentunits", "maskContentUnits"),
    ("maskunits", "maskUnits"),
    ("numoctaves", "numOctaves"),
    ("pathlength", "pathLength"),
    ("patterncontentunits", "patternContentUnits"),
    ("patterntransform", "patternTransform"),
    ("patternunits", "patternUnits"),
    ("pointsatx", "pointsAtX"),
    ("pointsaty", "pointsAtY"),
    ("pointsatz", "pointsAtZ"),
    ("preservealpha", "preserveAlpha"),
    ("preserveaspectratio", "preserveAspectRatio"),
    ("primitiveunits", "primitiveUnits"),
    ("refx", "refX"),
    ("refy", "refY"),
    ("repeatcount", "repeatCount"),
    ("repeatdur", "repeatDur"),
    ("requiredextensions", "requiredExtensions"),
    ("requiredfeatures", "requiredFeatures"),
    ("specularconstant", "specularConstant"),
    ("specularexponent", "specularExponent"),
    ("spreadmethod", "spreadMethod"),
    ("startoffset", "startOffset"),
    ("stddeviation", "stdDeviation"),
    ("stitchtiles", "stitchTiles"),
    ("surfacescale", "surfaceScale"),
    ("systemlanguage", "systemLanguage"),
    ("tablevalues", "tableValues"),
    ("targetx", "targetX"),
    ("targety", "targetY"),
    ("textlength", "textLength"),
    ("viewbox", "viewBox"),
    ("viewtarget", "viewTarget"),
    ("xchannelselector", "xChannelSelector"),
    ("ychannelselector", "yChannelSelector"),
    ("zoomandpan", "zoomAndPan"),
];

/// `RSC-005` / `RSC-025` / `svg.attributes.attribute_not_allowed`, where the
/// attribute is a camelCase SVG name an HTML tool lowercased: `viewbox` for
/// `viewBox`, `preserveaspectratio` for `preserveAspectRatio`. An XML reading
/// system ignores the lowercased name, so a cover loses its scaling.
///
/// The repair **renames the attribute to the [`SVG_ATTRIBUTE_CASE`] spelling**,
/// the one an HTML parser would give it. Only the name's bytes change.
///
/// **Acts only on what epubveri reported.** `element_path` names the attribute
/// (`/h:html[1]/h:body[1]/h:div[1]/svg:svg[1]/@viewbox`), and a candidate is
/// renamed only when its own path is in that set.
///
/// **And only where epubveri accepts the result.** No table of which element
/// takes which attribute is kept here: that would be a second oracle. Instead
/// every planned rename is tried on a copy of the book, and a rename the
/// detector still reports under its restored name is declined, since it would
/// change the file and fix nothing. That costs one extra validation, and only
/// for a book that has a candidate.
///
/// **Declines:** a name not in the table (`alt` on `<image>` is the common
/// one, and it has no single repair), an element that already carries the
/// camelCase name (two values), an attribute in a namespace (the table is for
/// unprefixed names; `x:viewbox` would otherwise share the reported path), and
/// a document that does not parse.
fn svg_attribute_case(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // document -> the reported attribute paths (`…/@viewbox`)
    let mut by_doc: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut ids: BTreeSet<&str> = BTreeSet::new();
    for m in &report.messages {
        if m.rule != Some(SVG_ATTRIBUTE_RULE) {
            continue;
        }
        let (Some(doc), Some(np)) = (m.location.as_deref(), m.element_path.as_ref()) else {
            continue;
        };
        let Some(path) = svg_reported_path(np) else {
            continue;
        };
        ids.insert(m.id);
        by_doc.entry(doc.to_string()).or_default().insert(path);
    }
    // One book is one EPUB version, so every finding here has the same id.
    let Some(&id) = ids.first() else {
        return Vec::new();
    };

    let mut planned: BTreeMap<String, Vec<SvgRename>> = BTreeMap::new();
    for (doc, reported) in &by_doc {
        let Some(text) = ws.get_text(doc) else {
            continue;
        };
        let Some(renames) = plan_svg_case_renames(&text, reported) else {
            continue; // won't parse: decline
        };
        if !renames.is_empty() {
            planned.insert(doc.clone(), renames);
        }
    }
    if planned.is_empty() {
        return Vec::new();
    }

    // Ask the detector about the result before proposing it.
    let Some(still_reported) = svg_renames_still_reported(ws, &planned) else {
        return Vec::new();
    };
    let mut accepted: Vec<(String, Vec<SvgRename>)> = Vec::new();
    for (doc, renames) in planned {
        let kept: Vec<SvgRename> = renames
            .into_iter()
            .filter(|r| !still_reported.contains(&(doc.clone(), r.restored_path())))
            .collect();
        if !kept.is_empty() {
            accepted.push((doc, kept));
        }
    }
    if accepted.is_empty() {
        return Vec::new();
    }

    let n: usize = accepted.iter().map(|(_, k)| k.len()).sum();
    let files = accepted.len();
    let preview: Vec<Change> = accepted
        .iter()
        .take(6)
        .map(|(doc, kept)| {
            let distinct: BTreeSet<String> = kept
                .iter()
                .map(|r| format!("{}= to {}=", r.lower, r.camel))
                .collect();
            Change {
                path: doc.clone(),
                note: format!(
                    "rename {}",
                    distinct.into_iter().collect::<Vec<_>>().join(", ")
                ),
            }
        })
        .collect();
    let docs_for_apply: Vec<(String, BTreeSet<String>)> = accepted
        .into_iter()
        .map(|(d, k)| (d, k.into_iter().map(|r| r.path).collect()))
        .collect();

    vec![ProposedFix {
        fix_id: "fix.svg_attribute_case",
        addresses_id: id.to_string(),
        addresses_rule: Some(SVG_ATTRIBUTE_RULE),
        addresses_severity: addressed_severity(report, id, Some(SVG_ATTRIBUTE_RULE)),
        tier: Tier::AutoSafe,
        title: format!(
            "Restore the case of {n} SVG attribute name{} in {files} file{}",
            if n == 1 { "" } else { "s" },
            if files == 1 { "" } else { "s" }
        ),
        rationale: "SVG attribute names are case-sensitive, and a tool that treated this XHTML \
                    as HTML lowercased some of them (`viewbox` for `viewBox`). An XML reading \
                    system ignores the lowercased name. Each is renamed to the spelling the HTML \
                    standard's own table gives it, which is what an HTML parser would read. Only \
                    the name changes; its value and everything else stay as they are. A rename \
                    the validator would still reject is left out."
            .to_string(),
        preview,
        apply_fn: Box::new(move |ws: &mut Workspace| {
            for (doc, paths) in &docs_for_apply {
                if let Some(text) = ws.get_text(doc)
                    && let Some(renames) = plan_svg_case_renames(&text, paths)
                {
                    ws.set_text(doc, apply_edits(&text, svg_rename_edits(renames)));
                }
            }
        }),
    }]
}

/// One planned rename: the reported attribute path, the name's byte range in
/// the original text, and the two spellings.
struct SvgRename {
    path: String,
    range: Range<usize>,
    lower: &'static str,
    camel: &'static str,
}

impl SvgRename {
    /// The path epubveri would report the attribute under once renamed.
    fn restored_path(&self) -> String {
        let element = self.path.strip_suffix(self.lower).unwrap_or(&self.path);
        format!("{element}{}", self.camel)
    }
}

fn svg_rename_edits(renames: Vec<SvgRename>) -> Vec<MetaEdit> {
    renames
        .into_iter()
        .map(|r| MetaEdit {
            range: r.range,
            replacement: r.camel.to_string(),
        })
        .collect()
}

/// The renames for every reported attribute path in `reported` that names an
/// unprefixed table attribute on an SVG element without its camelCase twin.
/// `None` (decline) if the document doesn't parse.
fn plan_svg_case_renames(text: &str, reported: &BTreeSet<String>) -> Option<Vec<SvgRename>> {
    let prepared = prepare_content_doc(text);
    let doc = prepared.parse()?;
    let mut renames = Vec::new();
    for node in doc.descendants().filter(|n| n.is_element()) {
        // Only an SVG element's path can be one this rule reported.
        let Some(element) = svg_element_path(node) else {
            continue;
        };
        for attr in node.attributes().filter(|a| a.namespace().is_none()) {
            let Some((lower, camel)) = SVG_ATTRIBUTE_CASE
                .iter()
                .find(|(l, _)| *l == attr.name())
                .copied()
            else {
                continue;
            };
            let path = format!("{element}/@{lower}");
            if !reported.contains(&path) || node.attr_no_ns(camel).is_some() {
                continue;
            }
            // An attribute's range starts at its name; the exact-output test
            // pins that, so a roxmltree change would fail a test, not a book.
            let r = prepared.unshift(attr.range());
            renames.push(SvgRename {
                path,
                range: r.start..r.start + lower.len(),
                lower,
                camel,
            });
        }
    }
    Some(renames)
}

/// A reported `element_path`, with each element step's prefix replaced by the
/// one [`svg_element_path`] writes for its namespace: `h` for XHTML, `svg` for
/// SVG. epubveri prefers the prefix the document itself uses, so an SVG written
/// as `<s:svg>` is reported as `/…/s:svg[1]`; only the `namespaces` map says
/// what `s` means. `None` if a prefix is unbound or names another namespace
/// (the step could then match nothing we write). Attribute steps stay as they
/// are.
fn svg_reported_path(np: &epubveri::xmlext::NodePath) -> Option<String> {
    const XHTML: &str = "http://www.w3.org/1999/xhtml";
    const SVG: &str = "http://www.w3.org/2000/svg";
    let mut out = String::with_capacity(np.path.len());
    for step in np.path.split('/').skip(1) {
        out.push('/');
        if step.starts_with('@') {
            out.push_str(step);
            continue;
        }
        let (prefix, rest) = step.split_once(':')?;
        out.push_str(match np.namespaces.get(prefix).map(String::as_str) {
            Some(XHTML) => "h",
            Some(SVG) => "svg",
            _ => return None,
        });
        out.push(':');
        out.push_str(rest);
    }
    Some(out)
}

/// The path epubveri writes into `element_path` for an element whose ancestors
/// are XHTML or SVG: `/h:html[1]/h:body[1]/svg:svg[1]`, 1-based among
/// same-named siblings. `None` for any other namespace, which then matches no
/// reported path and declines.
fn svg_element_path(node: roxmltree::Node) -> Option<String> {
    const XHTML: &str = "http://www.w3.org/1999/xhtml";
    const SVG: &str = "http://www.w3.org/2000/svg";
    let mut steps = Vec::new();
    for n in node.ancestors().filter(|n| n.is_element()) {
        let prefix = match n.tag_name().namespace() {
            Some(XHTML) => "h",
            Some(SVG) => "svg",
            _ => return None,
        };
        let index = 1 + n
            .prev_siblings()
            .skip(1)
            .filter(|s| s.is_element() && s.tag_name() == n.tag_name())
            .count();
        steps.push(format!("/{prefix}:{}[{index}]", n.tag_name().name()));
    }
    steps.reverse();
    Some(steps.concat())
}

/// Apply every planned rename to a copy of the book and return the
/// `(document, restored attribute path)` pairs the detector still reports.
/// `None` if the copy cannot be built or read, and the caller then declines.
fn svg_renames_still_reported(
    ws: &Workspace,
    planned: &BTreeMap<String, Vec<SvgRename>>,
) -> Option<BTreeSet<(String, String)>> {
    let mut trial = Workspace::load(&ws.serialize().ok()?).ok()?;
    for doc in planned.keys() {
        let text = trial.get_text(doc)?;
        let renames = plan_svg_case_renames(
            &text,
            &planned[doc].iter().map(|r| r.path.clone()).collect(),
        )?;
        trial.set_text(doc, apply_edits(&text, svg_rename_edits(renames)));
    }
    let report = trial.detect().ok()?;
    Some(
        report
            .messages
            .iter()
            .filter(|m| m.rule == Some(SVG_ATTRIBUTE_RULE))
            .filter_map(|m| {
                Some((
                    m.location.clone()?,
                    svg_reported_path(m.element_path.as_ref()?)?,
                ))
            })
            .collect(),
    )
}

/// The rule an SVG element name the SVG vocabulary does not know is reported
/// under (epubveri 0.28.0): `RSC-005` on EPUB 2, `RSC-025` (usage) on EPUB 3.
const SVG_ELEMENT_RULE: &str = "svg.elements.element_not_allowed";

/// The HTML standard's *adjust SVG tag names* table, verbatim (WHATWG HTML,
/// "Parsing HTML documents", 37 rows; fetched 2026-10-15): the camelCase SVG
/// elements an HTML parser restores from their lowercased form. The sibling of
/// [`SVG_ATTRIBUTE_CASE`], and one-to-one on its rows in the same way.
const SVG_ELEMENT_CASE: [(&str, &str); 37] = [
    ("altglyph", "altGlyph"),
    ("altglyphdef", "altGlyphDef"),
    ("altglyphitem", "altGlyphItem"),
    ("animatecolor", "animateColor"),
    ("animatemotion", "animateMotion"),
    ("animatetransform", "animateTransform"),
    ("clippath", "clipPath"),
    ("feblend", "feBlend"),
    ("fecolormatrix", "feColorMatrix"),
    ("fecomponenttransfer", "feComponentTransfer"),
    ("fecomposite", "feComposite"),
    ("feconvolvematrix", "feConvolveMatrix"),
    ("fediffuselighting", "feDiffuseLighting"),
    ("fedisplacementmap", "feDisplacementMap"),
    ("fedistantlight", "feDistantLight"),
    ("fedropshadow", "feDropShadow"),
    ("feflood", "feFlood"),
    ("fefunca", "feFuncA"),
    ("fefuncb", "feFuncB"),
    ("fefuncg", "feFuncG"),
    ("fefuncr", "feFuncR"),
    ("fegaussianblur", "feGaussianBlur"),
    ("feimage", "feImage"),
    ("femerge", "feMerge"),
    ("femergenode", "feMergeNode"),
    ("femorphology", "feMorphology"),
    ("feoffset", "feOffset"),
    ("fepointlight", "fePointLight"),
    ("fespecularlighting", "feSpecularLighting"),
    ("fespotlight", "feSpotLight"),
    ("fetile", "feTile"),
    ("feturbulence", "feTurbulence"),
    ("foreignobject", "foreignObject"),
    ("glyphref", "glyphRef"),
    ("lineargradient", "linearGradient"),
    ("radialgradient", "radialGradient"),
    ("textpath", "textPath"),
];

/// `RSC-005` / `RSC-025` / `svg.elements.element_not_allowed`, where the
/// element is a camelCase SVG name an HTML tool lowercased: `lineargradient`
/// for `linearGradient`, `clippath` for `clipPath`. An XML reading system does
/// not know the lowercased element, so a cover loses its gradient or clipping.
///
/// The repair **renames the element, in its start and end tag, to the
/// [`SVG_ELEMENT_CASE`] spelling**. Only the local name's bytes change; a
/// prefix stays. A case-only rename keeps every byte offset in the file.
///
/// **Acts only on what epubveri reported** (`element_path` names the element),
/// **and only where epubveri accepts the result**: every planned rename is
/// tried on a copy of the book first, as in [`svg_attribute_case`].
///
/// **Planned after [`svg_attribute_case`]:** a lowercased element's
/// lowercased attributes are reported at a path that runs through the
/// element's name, and that fixer finds them by it at apply time.
///
/// **Declines:** a name not in the table (the rule also fires on a real typo,
/// which has no single spelling), a tag whose name cannot be found where the
/// parser put it, and a document that does not parse.
fn svg_element_case(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // document -> the reported element paths
    let mut by_doc: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut ids: BTreeSet<&str> = BTreeSet::new();
    for m in &report.messages {
        if m.rule != Some(SVG_ELEMENT_RULE) {
            continue;
        }
        let (Some(doc), Some(np)) = (m.location.as_deref(), m.element_path.as_ref()) else {
            continue;
        };
        let Some(path) = svg_reported_path(np) else {
            continue;
        };
        ids.insert(m.id);
        by_doc.entry(doc.to_string()).or_default().insert(path);
    }
    // One book is one EPUB version, so every finding here has the same id.
    let Some(&id) = ids.first() else {
        return Vec::new();
    };

    let mut planned: BTreeMap<String, Vec<SvgElementRename>> = BTreeMap::new();
    for (doc, reported) in &by_doc {
        let Some(text) = ws.get_text(doc) else {
            continue;
        };
        let Some(renames) = plan_svg_element_renames(&text, reported) else {
            continue; // won't parse: decline
        };
        if !renames.is_empty() {
            planned.insert(doc.clone(), renames);
        }
    }
    if planned.is_empty() {
        return Vec::new();
    }

    // Ask the detector about the result before proposing it.
    let Some((still_reported, worse)) = svg_element_renames_trial(report, ws, &planned) else {
        return Vec::new();
    };
    let mut accepted: Vec<(String, Vec<SvgElementRename>)> = Vec::new();
    for (doc, renames) in planned {
        if worse.contains(&doc) {
            continue;
        }
        let kept: Vec<SvgElementRename> = renames
            .into_iter()
            .filter(|r| !still_reported.contains(&(doc.clone(), r.start)))
            .collect();
        if !kept.is_empty() {
            accepted.push((doc, kept));
        }
    }
    if accepted.is_empty() {
        return Vec::new();
    }

    let n: usize = accepted.iter().map(|(_, k)| k.len()).sum();
    let files = accepted.len();
    let preview: Vec<Change> = accepted
        .iter()
        .take(6)
        .map(|(doc, kept)| {
            let distinct: BTreeSet<String> = kept
                .iter()
                .map(|r| format!("<{}> to <{}>", r.lower, r.camel))
                .collect();
            Change {
                path: doc.clone(),
                note: format!(
                    "rename {}",
                    distinct.into_iter().collect::<Vec<_>>().join(", ")
                ),
            }
        })
        .collect();
    let docs_for_apply: Vec<(String, BTreeSet<String>)> = accepted
        .into_iter()
        .map(|(d, k)| (d, k.into_iter().map(|r| r.path).collect()))
        .collect();

    vec![ProposedFix {
        fix_id: "fix.svg_element_case",
        addresses_id: id.to_string(),
        addresses_rule: Some(SVG_ELEMENT_RULE),
        addresses_severity: addressed_severity(report, id, Some(SVG_ELEMENT_RULE)),
        tier: Tier::AutoSafe,
        title: format!(
            "Restore the case of {n} SVG element name{} in {files} file{}",
            if n == 1 { "" } else { "s" },
            if files == 1 { "" } else { "s" }
        ),
        rationale: "SVG element names are case-sensitive, and a tool that treated this XHTML \
                    as HTML lowercased some of them (`lineargradient` for `linearGradient`). An \
                    XML reading system does not know the lowercased element. Each is renamed, in \
                    its start and end tag, to the spelling the HTML standard's own table gives \
                    it, which is what an HTML parser would read. Only the name changes; its \
                    attributes and content stay as they are. A rename the validator would still \
                    reject is left out."
            .to_string(),
        preview,
        apply_fn: Box::new(move |ws: &mut Workspace| {
            for (doc, paths) in &docs_for_apply {
                if let Some(text) = ws.get_text(doc)
                    && let Some(renames) = plan_svg_element_renames(&text, paths)
                {
                    ws.set_text(doc, apply_edits(&text, svg_element_rename_edits(renames)));
                }
            }
        }),
    }]
}

/// One planned element rename: the reported path, the byte offset of the
/// element's `<` in the original text (unchanged by a case-only rename, so it
/// finds the element again in a renamed copy), the local name's byte range in
/// the start tag and, unless the element is self-closing, in the end tag.
struct SvgElementRename {
    path: String,
    start: usize,
    names: Vec<Range<usize>>,
    lower: &'static str,
    camel: &'static str,
}

fn svg_element_rename_edits(renames: Vec<SvgElementRename>) -> Vec<MetaEdit> {
    renames
        .into_iter()
        .flat_map(|r| {
            r.names.into_iter().map(move |range| MetaEdit {
                range,
                replacement: r.camel.to_string(),
            })
        })
        .collect()
}

/// The renames for every reported element path in `reported` that names an
/// SVG element whose local name is in the table. `None` (decline) if the
/// document doesn't parse; an element whose tag names cannot be located in the
/// text is skipped.
fn plan_svg_element_renames(
    text: &str,
    reported: &BTreeSet<String>,
) -> Option<Vec<SvgElementRename>> {
    let prepared = prepare_content_doc(text);
    let doc = prepared.parse()?;
    let mut renames = Vec::new();
    for node in doc.descendants().filter(|n| n.is_element()) {
        // Only an SVG element's path can be one this rule reported, so the
        // `reported` check below is also the namespace check.
        let Some((lower, camel)) = SVG_ELEMENT_CASE
            .iter()
            .find(|(l, _)| *l == node.tag_name().name())
            .copied()
        else {
            continue;
        };
        let Some(path) = svg_element_path(node) else {
            continue;
        };
        if !reported.contains(&path) {
            continue;
        }
        let Some(local) = tag_local_name_ranges(&prepared.working, node.range(), lower) else {
            continue;
        };
        renames.push(SvgElementRename {
            path,
            start: prepared.unshift(node.range()).start,
            names: local.into_iter().map(|r| prepared.unshift(r)).collect(),
            lower,
            camel,
        });
    }
    Some(renames)
}

/// The byte ranges of an element's local name `local` in its start tag and,
/// unless it is self-closing, in its end tag, given the element's whole range
/// (`<` to the final `>`) in a document that parsed. `None` if the start tag's
/// local name is not `local`, which the caller treats as a decline.
fn tag_local_name_ranges(
    text: &str,
    element: Range<usize>,
    local: &str,
) -> Option<Vec<Range<usize>>> {
    let s = text.get(element.clone())?;
    let after = s.strip_prefix('<')?;
    let qname_len = after.find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>')?;
    let qname = &after[..qname_len];
    if qname.rsplit(':').next() != Some(local) {
        return None;
    }
    let in_qname = qname_len - local.len();
    let mut out = Vec::with_capacity(2);
    out.push(element.start + 1 + in_qname..element.start + 1 + qname_len);
    if !s.ends_with("/>") {
        // The document parsed, so the end tag is the last `</` and names the
        // same qname: well-formedness, not a check that could decline.
        let close = s.rfind("</")?;
        debug_assert!(s[close + 2..].starts_with(qname));
        let at = element.start + close + 2 + in_qname;
        out.push(at..at + local.len());
    }
    Some(out)
}

/// What the trial validation of the element renames found: the `(document,
/// element start)` pairs still reported, and the documents made worse.
type SvgElementTrial = (BTreeSet<(String, usize)>, BTreeSet<String>);

/// Apply every planned element rename to a copy of the book and ask the
/// detector two things. First, the `(document, element start)` pairs whose
/// renamed element it still reports under the rule. Second, the documents in
/// which any other `(id, rule)` count rose: a restored name is a known element,
/// so the content model now applies to it (`<svg><textpath>` becomes a
/// misplaced `textPath`), and that finding carries no path to blame one element
/// by. Every rename in such a document is declined, since `repair()` would undo
/// it anyway. `None` if the copy cannot be built or read, and the caller then
/// declines.
fn svg_element_renames_trial(
    report: &Report,
    ws: &Workspace,
    planned: &BTreeMap<String, Vec<SvgElementRename>>,
) -> Option<SvgElementTrial> {
    let mut trial = Workspace::load(&ws.serialize().ok()?).ok()?;
    for (doc, renames) in planned {
        let text = trial.get_text(doc)?;
        let renames =
            plan_svg_element_renames(&text, &renames.iter().map(|r| r.path.clone()).collect())?;
        trial.set_text(doc, apply_edits(&text, svg_element_rename_edits(renames)));
    }
    let report_after = trial.detect().ok()?;
    let mut reported: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for m in &report_after.messages {
        if m.rule != Some(SVG_ELEMENT_RULE) {
            continue;
        }
        if let (Some(doc), Some(path)) = (
            m.location.clone(),
            m.element_path.as_ref().and_then(svg_reported_path),
        ) {
            reported.entry(doc).or_default().insert(path);
        }
    }
    // A case-only rename moves no byte, so each renamed element is found in
    // the copy at the offset it had, and its new path read from there.
    let mut still = BTreeSet::new();
    for (doc, renames) in planned {
        let Some(paths) = reported.get(doc) else {
            continue;
        };
        let text = trial.get_text(doc)?;
        let prepared = prepare_content_doc(&text);
        let parsed = prepared.parse()?;
        for r in renames {
            let node = parsed
                .descendants()
                .find(|n| n.is_element() && prepared.unshift(n.range()).start == r.start)?;
            if svg_element_path(node).is_some_and(|p| paths.contains(&p)) {
                still.insert((doc.clone(), r.start));
            }
        }
    }
    let counts = |r: &Report| {
        let mut c: BTreeMap<(String, &str, Option<&str>), usize> = BTreeMap::new();
        for m in &r.messages {
            if let Some(doc) = m.location.as_deref()
                && planned.contains_key(doc)
                && m.rule != Some(SVG_ELEMENT_RULE)
            {
                *c.entry((doc.to_string(), m.id, m.rule)).or_default() += 1;
            }
        }
        c
    };
    let before = counts(report);
    let worse: BTreeSet<String> = counts(&report_after)
        .into_iter()
        .filter(|(k, n)| *n > before.get(k).copied().unwrap_or(0))
        .map(|((doc, _, _), _)| doc)
        .collect();
    Some((still, worse))
}

/// `RSC-005` / `opf.content_document.schema_violation`, kind
/// `invalid_attribute_value`, `params` = `["dir", value]`, where the value is
/// `ltr` or `rtl` written with capitals: calibre writes
/// `<body dir="LTR">`. HTML reads enumerated values without regard to ASCII
/// case, so this is `ltr` to a browser. The XHTML grammar compares exactly.
///
/// The repair **lowercases the value**. Only its bytes change. `ltr` and `rtl`
/// are valid wherever `dir` is, in EPUB 2 and EPUB 3, and an invalid-value
/// finding means the attribute itself is allowed there, so nothing else needs
/// checking.
///
/// **Acts only on what epubveri reported:** `element_path` names the attribute
/// (`/h:html[1]/h:body[1]/@dir`), and a candidate is edited only when its own
/// path is in that set and its value between the quotes is exactly the
/// reported one.
///
/// **Declines:** a value whose lowercase is not `ltr` or `rtl` (`AUTO` is EPUB 3
/// only), a value that differs from the reported one (padding, an entity), and
/// a document that does not parse.
fn dir_case(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // document -> reported element path (`/@dir` stripped) -> reported value
    let mut by_doc: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for m in &report.messages {
        if !is_schema_violation(
            m,
            "opf.content_document.schema_violation",
            ViolationKind::InvalidAttributeValue,
        ) {
            continue;
        }
        let (Some(doc), Some(np), Some(value)) = (
            m.location.as_deref(),
            m.element_path.as_ref(),
            m.params.get(1),
        ) else {
            continue;
        };
        if !matches!(value.to_ascii_lowercase().as_str(), "ltr" | "rtl") {
            continue;
        }
        // The path names the attribute, so `/@dir` is what selects `dir`
        // (`params[0]` says the same and is not read twice).
        let Some(element) = np.path.strip_suffix("/@dir") else {
            continue;
        };
        by_doc
            .entry(doc.to_string())
            .or_default()
            .insert(element.to_string(), value.clone());
    }

    let mut docs: Vec<(String, BTreeMap<String, String>, BTreeSet<String>)> = Vec::new();
    for (doc, reported) in by_doc {
        let Some(text) = ws.get_text(&doc) else {
            continue;
        };
        let Some(edits) = plan_dir_case(&text, &reported) else {
            continue; // won't parse: decline
        };
        if !edits.is_empty() {
            let values = edits.iter().map(|e| e.replacement.clone()).collect();
            docs.push((doc, reported, values));
        }
    }
    if docs.is_empty() {
        return Vec::new();
    }

    let files = docs.len();
    let preview: Vec<Change> = docs
        .iter()
        .take(6)
        .map(|(doc, reported, values)| Change {
            path: doc.clone(),
            note: format!(
                "lowercase dir={} to dir={}",
                reported
                    .values()
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join("/"),
                values
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join("/")
            ),
        })
        .collect();
    let docs_for_apply: Vec<(String, BTreeMap<String, String>)> =
        docs.into_iter().map(|(d, r, _)| (d, r)).collect();

    vec![ProposedFix {
        fix_id: "fix.dir_case",
        addresses_id: "RSC-005".to_string(),
        addresses_rule: Some("opf.content_document.schema_violation"),
        addresses_severity: addressed_severity(
            report,
            "RSC-005",
            Some("opf.content_document.schema_violation"),
        ),
        tier: Tier::AutoSafe,
        title: format!(
            "Lowercase the text direction (`dir`) in {files} file{}",
            if files == 1 { "" } else { "s" }
        ),
        rationale: "`dir` takes `ltr` or `rtl` in lowercase. A browser reads `LTR` as `ltr`, \
                    but the XHTML grammar rejects it. Lowercasing the value keeps the text \
                    direction exactly as it was and changes nothing else. A value that is not \
                    `ltr` or `rtl` in some case is left alone."
            .to_string(),
        preview,
        apply_fn: Box::new(move |ws: &mut Workspace| {
            for (doc, reported) in &docs_for_apply {
                if let Some(text) = ws.get_text(doc)
                    && let Some(edits) = plan_dir_case(&text, reported)
                {
                    ws.set_text(doc, apply_edits(&text, edits));
                }
            }
        }),
    }]
}

/// The edits lowercasing each reported `dir` value: one per element whose path
/// is in `reported` and whose raw value between the quotes is exactly the
/// reported one. `None` (decline) if the document doesn't parse.
fn plan_dir_case(text: &str, reported: &BTreeMap<String, String>) -> Option<Vec<MetaEdit>> {
    let prepared = prepare_content_doc(text);
    let doc = prepared.parse()?;
    let mut edits = Vec::new();
    for node in doc.descendants().filter(|n| n.is_element()) {
        let Some(attr) = node
            .attributes()
            .find(|a| a.namespace().is_none() && a.name() == "dir")
        else {
            continue;
        };
        let Some(value) = xhtml_element_path(node).and_then(|p| reported.get(&p)) else {
            continue;
        };
        let range = prepared.unshift(attr.range_value());
        if text.get(range.clone()) != Some(value.as_str()) {
            continue;
        }
        edits.push(MetaEdit {
            range,
            replacement: value.to_ascii_lowercase(),
        });
    }
    Some(edits)
}

/// Is this finding "an empty `lang` / `xml:lang`"?
///
/// Same two-part match as the stray-text fixer, for the same reason —
/// `schema_violation` spans a whole grammar. Here `params` carries both the
/// attribute and its value, so the emptiness is checked from the finding itself
/// rather than inferred: a *malformed* tag (`en_US`) is a different defect and
/// must not reach the fixer.
fn is_empty_lang(m: &epubveri::report::Message) -> bool {
    is_schema_violation(
        m,
        "opf.content_document.schema_violation",
        ViolationKind::InvalidAttributeValue,
    ) && m
        .params
        .first()
        .is_some_and(|p| p == "lang" || p == "xml:lang")
        && m.params.get(1).is_some_and(|v| v.is_empty())
}

/// `RSC-005` / `opf.content_document.schema_violation`, an empty `lang` or
/// `xml:lang`: EPUB 2's grammar types them as a language tag and the empty string
/// is not one. (EPUB 3 is HTML5, where `lang=""` legally means *undetermined* —
/// so this only arises on EPUB 2, by the grammar rather than a version test.)
///
/// `ConfirmNeeded`, and the reason is worth keeping in view: the deletion looks
/// inert but is not. `<p lang="">` inside `<html lang="tr">` declares
/// *undetermined* today; with the attribute gone it inherits `tr`, which a
/// reading system acts on (hyphenation, TTS voice, CJK font selection). XHTML 1.1
/// has no valid spelling for "undetermined", so the choice is between an invalid
/// document and inheriting the parent's language — a decision about the book,
/// which is the caller's to make.
fn empty_lang_attrs(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let mut docs: BTreeSet<String> = BTreeSet::new();
    for m in &report.messages {
        if is_empty_lang(m)
            && let Some(loc) = m.location.as_deref()
        {
            docs.insert(loc.to_string());
        }
    }

    // Read once for the whole run: the language every filled attribute takes.
    let book_lang = sole_book_language(ws);

    let mut fixes = Vec::new();
    for doc in docs {
        let Some(text) = ws.get_text(&doc) else {
            continue;
        };
        let Some(edits) = plan_empty_lang_edits(&text, book_lang.as_deref()) else {
            continue;
        };
        if edits.is_empty() {
            continue;
        }

        let n = edits.len();
        let filled = edits.iter().filter(|e| !e.replacement.is_empty()).count();
        let preview: Vec<Change> = edits
            .iter()
            .take(8)
            .map(|e| Change {
                path: doc.clone(),
                note: if e.replacement.is_empty() {
                    format!("delete empty attribute:{}", text[e.range.clone()].trim())
                } else {
                    format!("set {}", e.replacement)
                },
            })
            .collect();
        let doc_for_apply = doc.clone();
        let lang_for_apply = book_lang.clone();

        fixes.push(ProposedFix {
            fix_id: "fix.empty_lang",
            addresses_id: "RSC-005".to_string(),
            addresses_rule: Some("opf.content_document.schema_violation"),
            addresses_severity: addressed_severity(
                report,
                "RSC-005",
                Some("opf.content_document.schema_violation"),
            ),
            tier: Tier::ConfirmNeeded,
            title: match (filled, n - filled) {
                (f, 0) => format!(
                    "Set {f} empty lang/xml:lang attribute{} to the book's language in {doc}",
                    if f == 1 { "" } else { "s" }
                ),
                (0, d) => format!(
                    "Delete {d} empty lang/xml:lang attribute{} in {doc}",
                    if d == 1 { "" } else { "s" }
                ),
                (f, d) => format!("Set {f} and delete {d} empty lang/xml:lang attributes in {doc}"),
            },
            rationale:
                "An empty language tag names no language, and EPUB 2's grammar does not allow it \
                 — XHTML 1.1 has no valid way to spell HTML5's \"undetermined\". On the root \
                 <html> the attribute is filled with the book's own <dc:language> rather than \
                 deleted: there is no ancestor to inherit from, so deleting would leave the \
                 document stating no language at all. The value is read out of the book, never \
                 invented, and is used only when the package declares exactly one well-formed \
                 language. Anywhere else the attribute is deleted and the element inherits its \
                 parent's language, which a reading system uses for hyphenation, text-to-speech \
                 and font selection. Nothing else in the document is touched."
                    .to_string(),
            preview,
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&doc_for_apply)
                    && let Some(edits) = plan_empty_lang_edits(&text, lang_for_apply.as_deref())
                {
                    ws.set_text(&doc_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// Is `tag` shaped like a language tag? A **deliberately narrow** BCP-47 check:
/// a 2- or 3-letter primary subtag (ISO 639), then any number of alphanumeric
/// subtags. `tr`, `en-US`, `zh-Hant-TW` pass; `en_US` and `turkish` do not.
///
/// BCP-47 does allow 4-8 letter primary subtags, but they are reserved or
/// registered and do not occur in real EPUB metadata — whereas someone writing
/// the language's *name* into `<dc:language>` does. Being narrow costs nothing
/// and catches that, which matters because this decides whether a value is
/// written into a document: an ill-formed tag would trade an invalid empty
/// attribute for an invalid non-empty one, which is not a repair.
fn is_language_tag(tag: &str) -> bool {
    let mut parts = tag.split('-');
    let Some(primary) = parts.next() else {
        return false;
    };
    if !(2..=3).contains(&primary.len()) || !primary.chars().all(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    parts.all(|p| (1..=8).contains(&p.len()) && p.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// The one language the package declares, if it declares exactly one usable one.
///
/// `None` — and so a fall back to deleting — when the book declares none, more
/// than one (which is the *document's* root language is then editorial), an
/// empty one, or something that is not a language tag.
fn sole_book_language(ws: &Workspace) -> Option<String> {
    let opf = ws
        .names()
        .find(|n| n.ends_with(".opf"))
        .and_then(|n| ws.get_text(n))?;
    let doc = parse_xml(&opf)?;
    let metadata = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "metadata")?;
    let mut found: Option<String> = None;
    for n in metadata
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "language")
    {
        let text: String = n
            .descendants()
            .filter(|t| t.is_text())
            .filter_map(|t| t.text())
            .collect();
        let text = text.trim().to_string();
        if text.is_empty() {
            continue;
        }
        if found.is_some() {
            return None; // more than one: not ours to choose between
        }
        found = Some(text);
    }
    found.filter(|t| is_language_tag(t))
}

/// The edits for every empty-valued `lang`, plain or `xml:`-prefixed.
///
/// **On the root `<html>` the attribute is filled rather than deleted**, when the
/// book declares a single usable `<dc:language>`: there is no ancestor to inherit
/// from, so deleting would leave the document stating no language at all, while
/// filling states the one the book itself declares — read out of the book, the
/// way `empty_title` reads a title out of its table of contents. Everywhere else
/// the attribute is deleted and the element inherits from its parent.
///
/// `None` (decline) if the document doesn't parse.
///
/// One predicate covers both spellings: `roxmltree` reports the local name, so
/// `lang` and `xml:lang` are both `"lang"` and differ only in namespace — and
/// both are equally invalid when empty, so neither is special-cased.
fn plan_empty_lang_edits(text: &str, book_lang: Option<&str>) -> Option<Vec<MetaEdit>> {
    let prepared = prepare_content_doc(text);
    let doc = prepared.parse()?;
    let mut edits = Vec::new();
    for node in doc.descendants().filter(|n| n.is_element()) {
        let on_root = node.tag_name().name() == "html" && node.parent_element().is_none();
        for attr in node
            .attributes()
            .filter(|a| a.name() == "lang" && a.value().is_empty())
        {
            let range = prepared.unshift(attr.range());
            match book_lang.filter(|_| on_root) {
                // Keep the attribute, its spelling (`lang` vs `xml:lang`) and its
                // quote character; only the empty value changes.
                Some(lang) => {
                    let raw = &text[range.clone()];
                    let Some(eq) = raw.find('=') else { continue };
                    let quote = raw[eq + 1..].chars().next().unwrap_or('"');
                    edits.push(MetaEdit {
                        range,
                        replacement: format!("{}{quote}{lang}{quote}", &raw[..=eq]),
                    });
                }
                None => edits.push(MetaEdit {
                    range: attr_span_with_leading_space(text, range),
                    replacement: String::new(),
                }),
            }
        }
    }
    edits.sort_by_key(|e| e.range.start);
    Some(edits)
}

/// The `<itemref>` children of the package's `<spine>`, in document order.
fn spine_itemrefs<'a, 'i>(doc: &'a roxmltree::Document<'i>) -> Vec<roxmltree::Node<'a, 'i>> {
    doc.descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "spine")
        .map(|s| {
            s.children()
                .filter(|n| n.is_element() && n.tag_name().name() == "itemref")
                .collect()
        })
        .unwrap_or_default()
}

/// Every `id` declared by a manifest `<item>`.
fn manifest_ids<'a>(doc: &'a roxmltree::Document<'_>) -> HashSet<&'a str> {
    doc.descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
        .filter_map(|n| n.attr_no_ns("id"))
        .collect()
}

/// The manifest ids named by an id-valued attribute on `<spine>` itself, rather
/// than by an `<itemref>`.
///
/// There are two: `toc`, which names the NCX, and `page-map`, Adobe's extension.
/// Both hold a manifest id and neither is an `<itemref>`, so
/// [`spine_itemrefs`] — which is what every other check here walks — cannot see
/// either of them.
///
/// A real book paid for that blind spot: dropping a manifest item named by
/// `<spine page-map="_page_map_">` cleared its `RSC-001` and authored an
/// `OPF-063` in its place, which is the trade the sibling guards exist to
/// refuse. `toc` is included on the same argument rather than on a measurement —
/// no shelf book has a dangling NCX item — because the two attributes are the
/// same shape and finding out by shipping the second one is not worth the
/// saving.
fn spine_id_attr_refs(doc: &roxmltree::Document<'_>) -> BTreeSet<String> {
    doc.descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "spine")
        .into_iter()
        .flat_map(|s| {
            ["toc", "page-map"]
                .into_iter()
                .filter_map(move |a| s.attr_no_ns(a).map(String::from))
        })
        .collect()
}

/// The manifest ids that declare the publication's navigation document.
///
/// `properties` is a space-separated token list, so this matches the `nav`
/// **token** — `properties="mathml"` is not a navigation document, and neither
/// is one whose value merely contains those three letters.
fn nav_item_ids(opf: &str) -> BTreeSet<String> {
    let Some(doc) = parse_xml(opf) else {
        return BTreeSet::new();
    };
    doc.descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
        .filter(|n| {
            n.attr_no_ns("properties")
                .is_some_and(|p| p.split(is_xml_space).any(|t| t == "nav"))
        })
        .filter_map(|n| n.attr_no_ns("id").map(String::from))
        .collect()
}

/// The manifest ids epubveri reported as declaring a missing resource, **minus
/// the navigation document**, which `manifest_dangling_items` declines to drop.
///
/// The subtraction is what keeps the shared spine guard honest: the guard asks
/// "would a reading order survive every deletion these fixers could propose?",
/// so counting a deletion that will never be proposed would make it decline
/// runs that are perfectly safe.
fn dangling_item_ids<'r>(
    report: &'r Report,
    opf: &str,
    opf_path: &str,
    ws: &Workspace,
) -> BTreeSet<&'r str> {
    let nav = nav_item_ids(opf);
    report
        .messages
        .iter()
        .filter(|m| m.rule == Some("opf.manifest_item.missing_resource"))
        .filter(|m| {
            m.params
                .get(1)
                .is_none_or(|href| !dangling_href_is_declined(href, opf_path, ws))
        })
        .filter_map(|m| m.params.first().map(String::as_str))
        .filter(|id| !nav.contains(*id))
        .collect()
}

/// Is `url` in a special scheme, spelled without `//`?
///
/// `https:x` is a path inside the container to epubcheck, and so to epubveri,
/// which reports it missing when nothing is there. A URL parser reading it
/// against a base in another scheme gets the remote `https://x/`. So the finding
/// does not settle the repair: the fixers that delete on a missing resource
/// decline this shape and leave the finding in the report.
fn is_special_scheme_without_slashes(url: &str) -> bool {
    let url = url.trim_start_matches(|c: char| c <= ' ');
    let Some((scheme, rest)) = url.split_once(':') else {
        return false;
    };
    ["http", "https", "ftp", "ws", "wss", "file"]
        .iter()
        .any(|s| scheme.eq_ignore_ascii_case(s))
        && !rest.starts_with("//")
}

/// Should `fix.manifest_dangling_item` leave this `RSC-001` alone?
///
/// A fragment makes the href name no file (epubveri 0.36.0, as in epubcheck),
/// but when the part before it names a file the bytes are present and the item
/// says what it meant. Dropping it can take a chapter out of the reading order,
/// and rollback does not see that if another item declares the file.
fn dangling_href_is_declined(href: &str, opf_path: &str, ws: &Workspace) -> bool {
    if is_special_scheme_without_slashes(href) {
        return true;
    }
    let Some((path, _)) = href.split_once('#') else {
        return false;
    };
    resolve_against(opf_path, path).is_some_and(|target| {
        let target = nfc(&target);
        ws.names().any(|n| nfc(n) == target)
    })
}

/// Would the book still have a reading order if **every** spine deletion this
/// pair of fixers could propose were approved?
///
/// The guard is shared, and computed against the whole book rather than one fix
/// at a time, because that is the only way it holds: two dangling items with one
/// spine entry each pass an individual check and empty the spine together. A
/// spine-less EPUB is not a repaired book — it trades these findings for a
/// differently broken book — so when nothing would survive, both fixers decline
/// everything and leave it to a human.
///
/// An `<itemref>` dies if its `idref` names a dangling manifest item (the
/// cascade) or names nothing in the manifest at all (a pre-existing `OPF-049`).
/// Those two sets are disjoint by construction — see `spine_dangling_itemrefs`.
fn spine_survives_dangling_drops(opf: &str, dangling: &BTreeSet<&str>) -> bool {
    let Some(doc) = parse_xml(opf) else {
        return false;
    };
    let ids = manifest_ids(&doc);
    spine_itemrefs(&doc).iter().any(|ir| {
        // An itemref with no `idref` at all is a different defect and not one we
        // can count on as a survivor.
        ir.attr_no_ns("idref")
            .is_some_and(|idref| !dangling.contains(idref) && ids.contains(idref))
    })
}

/// Does any container entry still point at `target` (a container-absolute entry
/// name), other than the package document itself?
///
/// This is the third guard on `fix.manifest_dangling_item`, and it exists for
/// the same reason as the other two: dropping the declaration must not author a
/// finding in place of the one it clears. A missing `cover.jpg` that `cover.xhtml`
/// links to is reported once, against the manifest (`RSC-001`); delete the item
/// and the same absent file is reported again, now against the reference
/// (`RSC-007`). Measured on a real book where the error count was **6 before and
/// 6 after** — an instrument watching totals would have called that a repair.
///
/// The package document is excluded because its own manifest entry is precisely
/// what is being dropped, and the `<meta name="cover">` that may name it goes in
/// the same edit.
///
/// **Scanned as text, not parsed.** These are books being repaired *because*
/// their markup is defective, and a document that fails to parse would silently
/// answer "nothing references it" — the unsafe direction for a guard. The walk
/// back to the opening quote is `reference_path`'s, bounded by the characters
/// that cannot occur inside an attribute value.
fn any_entry_references(ws: &Workspace, target: &str, except: &str) -> bool {
    let Some(base) = target.rsplit('/').next() else {
        return false;
    };
    let spellings: BTreeSet<String> = [base.to_string(), nfc(base), base.nfd().collect()]
        .iter()
        .flat_map(|b| escaped_spellings(b))
        .collect();
    let target = nfc(target);
    for name in ws.names() {
        if name == except || !can_reference_a_fragment(name) {
            continue;
        }
        let Some(text) = ws.get_text(name) else {
            continue;
        };
        for needle in &spellings {
            for (at, _) in text.match_indices(needle.as_str()) {
                let Some(value) = enclosing_attr_value(&text, at, needle.len()) else {
                    continue;
                };
                let path = value.split(['#', '?']).next().unwrap_or_default();
                if path.is_empty() || path.contains(':') {
                    continue; // a remote or data URL names no container entry
                }
                if resolve_against(name, path).is_some_and(|p| nfc(&p) == target) {
                    return true;
                }
            }
        }
    }
    false
}

/// The ways a link can spell the entry name `base`: as is, and with its space
/// and non-ASCII bytes percent-escaped (either hex case). Only the search uses
/// these — every hit is still resolved and compared with the target — so a
/// spelling missing here can only make the guard see less, never invent a
/// reference.
fn escaped_spellings(base: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::from([base.to_string()]);
    for upper in [true, false] {
        let escaped: String = base
            .bytes()
            .map(|b| match b {
                b' ' | 0x80.. if upper => format!("%{b:02X}"),
                b' ' | 0x80.. => format!("%{b:02x}"),
                _ => (b as char).to_string(),
            })
            .collect();
        out.insert(escaped);
    }
    out.insert(base.replace(' ', "%20"));
    out
}

/// The whole quoted attribute value containing `text[at..at + len]`, or `None`
/// when that occurrence is not inside one — prose, a comment, script, or a value
/// the scan cannot bound. Unlike [`reference_path`] this returns the value in
/// full rather than the part before a fragment, because the caller splits it
/// itself.
fn enclosing_attr_value(text: &str, at: usize, len: usize) -> Option<String> {
    let before = &text[..at];
    let (qpos, qchar) = before
        .char_indices()
        .rev()
        .take(512)
        .find(|(_, c)| matches!(c, '"' | '\'' | '<' | '>' | '\n'))
        .and_then(|(i, c)| matches!(c, '"' | '\'').then_some((i, c)))?;
    let after = &text[at + len..];
    let close = after.find(qchar)?;
    let tail = &after[..close];
    if tail.contains(['"', '\'', '<', '>']) {
        return None;
    }
    Some(text[qpos + 1..at + len + close].to_string())
}

/// `RSC-001` / `opf.manifest_item.missing_resource`: a manifest `<item>` declares
/// a resource the container doesn't hold. The declaration is simply false, and
/// nothing in the book records what it was meant to point at — so the entry
/// cannot be repaired *into* anything. Drop it, or keep the error; there is no
/// third option a human would pick, which is what makes the fix determinate.
///
/// **The cascade travels with it, in the same proposal.** Dropping the item
/// orphans every `<itemref>` naming it (an `OPF-049` epubsana would have created
/// itself) and any legacy `<meta name="cover">` pointing at it. Those are not
/// separate decisions and are deliberately not offered as separate choices: a
/// user who approved the item and declined the spine entry would be left with a
/// worse book than they started with.
///
/// We never re-resolve the href — epubveri reports the `id` in `params[0]` and
/// the fixer finds the element by it. So "is this href remote rather than a
/// container path?" never arises here: that is epubveri's call (its `RSC-001`
/// site is guarded by `!is_external`), and a second opinion about what counts as
/// missing would make epubsana a second detector.
///
/// `ConfirmNeeded`: it is a deletion that can shorten the reading order and can
/// remove the book's cover declaration — both visible in a reading system's UI.
fn manifest_dangling_items(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // id -> the missing href, for the proposal text.
    let mut items: BTreeMap<String, String> = BTreeMap::new();
    for m in &report.messages {
        if m.rule != Some("opf.manifest_item.missing_resource") {
            continue;
        }
        let (Some(id), Some(href)) = (m.params.first(), m.params.get(1)) else {
            continue;
        };
        items.insert(id.clone(), href.clone());
    }
    if items.is_empty() {
        return Vec::new();
    }
    let Some(opf_path) = opf_path(ws) else {
        return Vec::new();
    };
    let Some(opf) = ws.get_text(&opf_path) else {
        return Vec::new();
    };
    if !spine_survives_dangling_drops(&opf, &dangling_item_ids(report, &opf, &opf_path, ws)) {
        return Vec::new();
    }
    let nav = nav_item_ids(&opf);
    let spine_attr_refs = parse_xml(&opf)
        .map(|d| spine_id_attr_refs(&d))
        .unwrap_or_default();

    let mut fixes = Vec::new();
    for (id, href) in items {
        if dangling_href_is_declined(&href, &opf_path, ws) {
            continue;
        }
        // The navigation document is not droppable. A publication that declares
        // one must have it, so deleting the item clears `RSC-001` and produces
        // `opf.package.missing_nav_document` in its place — the book is still
        // invalid, and now it has no table of contents either. Measured on a
        // real book, where it was the only finding epubsana introduced across
        // the whole shelf.
        //
        // This is the spine guard's principle applied one level down: a repair
        // that trades one error for another is not a repair. Note what it does
        // *not* do — it does not ask which EPUB version this is. In an EPUB 2
        // book the `nav` property is itself invalid, and a second defect on the
        // same element is a reason for a human to look at it, not a licence for
        // us to delete it faster.
        if nav.contains(&id) {
            continue;
        }
        // `<spine toc="...">` or `<spine page-map="...">` names this item. The
        // resource is missing either way, so the reference is already dead —
        // but dropping the item turns a dead reference into a *dangling* one,
        // and epubveri says so (`OPF-063` for the page map). Trading `RSC-001`
        // for `OPF-063` is the nav guard's principle at a second site: a repair
        // that swaps one finding for another is not a repair. Repairing it
        // properly means also deleting the attribute, which is a different
        // edit in a different element and is not this fixer's to make.
        if spine_attr_refs.contains(&id) {
            continue;
        }
        // Something in the book still links to the absent file. Dropping the
        // declaration does not make it present; it only moves the finding from
        // the manifest to the reference, which is a trade rather than a repair.
        // See `any_entry_references`.
        if resolve_against(&opf_path, &href)
            .is_some_and(|target| any_entry_references(ws, &target, &opf_path))
        {
            continue;
        }
        let Some((_, spine_drops, cover_meta)) = compute_dangling_item_edits(&opf, &id) else {
            continue;
        };

        let mut preview = vec![Change {
            path: opf_path.clone(),
            note: format!("manifest: drop item id=\"{id}\" (href=\"{href}\", missing)"),
        }];
        if spine_drops > 0 {
            preview.push(Change {
                path: opf_path.clone(),
                note: format!("spine: drop {spine_drops} itemref(s) naming \"{id}\""),
            });
        }
        if cover_meta {
            preview.push(Change {
                path: opf_path.clone(),
                note: format!("metadata: drop <meta name=\"cover\"> naming \"{id}\""),
            });
        }

        let opf_for_apply = opf_path.clone();
        let id_for_apply = id.clone();
        fixes.push(ProposedFix {
            fix_id: "fix.manifest_dangling_item",
            addresses_id: "RSC-001".to_string(),
            addresses_rule: Some("opf.manifest_item.missing_resource"),
            addresses_severity: addressed_severity(
                report,
                "RSC-001",
                Some("opf.manifest_item.missing_resource"),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!("Drop the manifest item \"{id}\" — its resource \"{href}\" is missing"),
            rationale:
                "A manifest item claims a resource is part of the publication; the bytes are not \
                 in the container, so the claim is false and nothing in the book records what it \
                 was meant to point at. Every reference that named the item goes with it in the \
                 same edit — the spine entries it orphans (a position no reading system could \
                 render) and any legacy cover meta pointing at it. Nothing readable is lost: the \
                 resource was already gone before the fix."
                    .to_string(),
            preview,
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&opf_for_apply)
                    && let Some((edits, _, _)) = compute_dangling_item_edits(&text, &id_for_apply)
                {
                    ws.set_text(&opf_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// The edits that drop the manifest `<item>` with `id` **and every reference
/// that named it**: the spine `<itemref>`s, and the legacy `<meta name="cover">`.
/// Also returns how many spine entries and whether a cover meta went with it, for
/// the preview. `None` (decline) when the OPF won't parse or no item has that id.
///
/// The ranges are distinct elements and so never overlap. Deleting exactly the
/// element's own bytes leaves the surrounding whitespace alone, which is the
/// convention every surgical fixer here follows.
fn compute_dangling_item_edits(opf: &str, id: &str) -> Option<(Vec<MetaEdit>, usize, bool)> {
    let doc = parse_xml(opf)?;

    // Exactly one item, or nothing. An `id` is meant to be unique and a book
    // that breaks that is telling us it has a second defect, not granting us a
    // guess: with two `<item id="added2">` — one naming the missing font the
    // finding is about, one naming a font the container really holds — a
    // first-match lookup deleted the *present* one, left `RSC-001` standing and
    // authored an `OPF-003`. It did not repair anything and it removed a real
    // resource's only declaration.
    //
    // Narrowing by the reported href instead was the alternative and was
    // rejected: the manifest's spelling of an href and the one epubveri reports
    // need not agree character for character, so it would trade a wrong deletion
    // for an occasionally-wrong one. Declining costs a single proposal on the
    // shelf and that proposal was the damaging one.
    //
    // The ambiguity is not confined to this lookup either — `<itemref idref>`
    // and `<meta name="cover" content>` below key on the same id — so there is
    // no version of this proposal that is safe while the id is shared.
    let mut items = doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
        .filter(|n| n.attr_no_ns("id") == Some(id));
    let item = items.next()?;
    if items.next().is_some() {
        return None;
    }

    let mut edits = vec![MetaEdit {
        range: item.range(),
        replacement: String::new(),
    }];

    let mut spine_drops = 0usize;
    for ir in spine_itemrefs(&doc) {
        if ir.attr_no_ns("idref") == Some(id) {
            edits.push(MetaEdit {
                range: ir.range(),
                replacement: String::new(),
            });
            spine_drops += 1;
        }
    }

    let mut cover_meta = false;
    for m in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "meta")
    {
        if m.attr_no_ns("name") == Some("cover") && m.attr_no_ns("content") == Some(id) {
            edits.push(MetaEdit {
                range: m.range(),
                replacement: String::new(),
            });
            cover_meta = true;
        }
    }

    Some((edits, spine_drops, cover_meta))
}

/// `OPF-049` / `opf.spine.itemref_idref_not_in_manifest`: a `<spine>` entry names
/// a manifest id that doesn't exist. The entry is inert — no item, so no
/// document, so nothing to render at that position. As with its sibling there is
/// no information anywhere about what it meant to name, so drop it or keep the
/// error. Deletion only; the reading order of everything remaining is unchanged.
///
/// **Why this cannot collide with `fix.manifest_dangling_item`,** which drops the
/// itemrefs it orphans itself — a real worry given that epubsana plans every fix
/// once, from the original report, and never re-plans. This fixer only ever sees
/// an `OPF-049` *from that original report*, i.e. an `idref` already absent from
/// the manifest before any fix ran; the cascade only ever touches `idref`s whose
/// item was present at plan time (the item exists — its file is missing). The two
/// sets are disjoint by construction, so plan-once is sound here rather than
/// merely lucky. Anyone adding re-planning should re-check that argument.
///
/// `ConfirmNeeded`: a deletion from the reading order, and deletions get looked at.
///
/// **Except where the book does say what the itemref named:** an idref that
/// [`restorable_idrefs`] accepts gets `fix.manifest_item_restore` instead, and
/// never the drop. Both come out of this one function, from one set, so the
/// two can never be proposed for the same idref.
fn spine_dangling_itemrefs(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let idrefs: BTreeSet<String> = report
        .messages
        .iter()
        .filter(|m| m.rule == Some("opf.spine.itemref_idref_not_in_manifest"))
        .filter_map(|m| m.params.first().cloned())
        .collect();
    if idrefs.is_empty() {
        return Vec::new();
    }
    let Some(opf_path) = opf_path(ws) else {
        return Vec::new();
    };
    let Some(opf) = ws.get_text(&opf_path) else {
        return Vec::new();
    };

    let restorable = restorable_idrefs(report, ws, &opf_path, &opf, &idrefs);
    let mut fixes: Vec<ProposedFix> = restorable
        .iter()
        .map(|(idref, r)| manifest_item_restore_fix(report, &opf_path, idref, r))
        .collect();

    if !spine_survives_dangling_drops(&opf, &dangling_item_ids(report, &opf, &opf_path, ws)) {
        return fixes;
    }
    for idref in idrefs.into_iter().filter(|i| !restorable.contains_key(i)) {
        let Some(edits) = compute_dangling_itemref_edits(&opf, &idref) else {
            continue;
        };
        let n = edits.len();

        let opf_for_apply = opf_path.clone();
        let idref_for_apply = idref.clone();
        fixes.push(ProposedFix {
            fix_id: "fix.spine_dangling_itemref",
            addresses_id: "OPF-049".to_string(),
            addresses_rule: Some("opf.spine.itemref_idref_not_in_manifest"),
            addresses_severity: addressed_severity(
                report,
                "OPF-049",
                Some("opf.spine.itemref_idref_not_in_manifest"),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!("Drop the spine itemref \"{idref}\" — no manifest item declares it"),
            rationale:
                "A spine itemref whose idref resolves to nothing is a pointer to a hole: there is \
                 no manifest item, therefore no document, therefore nothing a reading system can \
                 render at that position. It cannot be repaired into anything, because nothing in \
                 the book records what it was supposed to name. Every other spine entry keeps its \
                 place."
                    .to_string(),
            preview: vec![Change {
                path: opf_path.clone(),
                note: format!("spine: drop {n} itemref(s) with idref=\"{idref}\""),
            }],
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&opf_for_apply)
                    && let Some(edits) = compute_dangling_itemref_edits(&text, &idref_for_apply)
                {
                    ws.set_text(&opf_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// A manifest item `fix.manifest_item_restore` would put back: the container
/// entry the idref names, and the `href` that reaches it from the package.
#[derive(Clone)]
struct Restore {
    entry: String,
    href: String,
}

/// The dangling idrefs whose file is still in the book (`docs/FIXERS.md`,
/// "OPF-049 + OPF-003"), each with the item that would restore it: the
/// [`restore_candidates`] that a trial on a copy of the book finds raising no
/// `(id, rule)` count. Everything else is left to the drop.
fn restorable_idrefs(
    report: &Report,
    ws: &Workspace,
    opf_path: &str,
    opf: &str,
    idrefs: &BTreeSet<String>,
) -> BTreeMap<String, Restore> {
    restore_candidates(report, ws, opf_path, opf, idrefs)
        .into_iter()
        .filter(|(idref, r)| restore_trial_is_clean(report, ws, opf_path, idref, r))
        .collect()
}

/// The idrefs the book itself says how to restore, before any trial: a valid
/// NCName no element of the package already carries as an `id`; exactly one
/// `OPF-003` entry has it as its basename, byte for byte; that entry is an
/// `.xhtml`/`.html`/`.htm` file that parses as XML; its href needs no
/// percent-encoding; and the package has a `<manifest>` with an `<item>`.
///
/// Several of these the trial would also catch (a duplicate id, a file that is
/// not XML). They are checked here first because each is a claim of the spec,
/// and because a trial validates the whole book.
fn restore_candidates(
    report: &Report,
    ws: &Workspace,
    opf_path: &str,
    opf: &str,
    idrefs: &BTreeSet<String>,
) -> BTreeMap<String, Restore> {
    let mut out = BTreeMap::new();
    let Some(doc) = parse_xml(opf) else {
        return out;
    };
    let has_items = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "manifest")
        .is_some_and(|m| {
            m.children()
                .any(|n| n.is_element() && n.tag_name().name() == "item")
        });
    if !has_items {
        return out;
    }
    let ids: HashSet<&str> = doc
        .descendants()
        .filter(|n| n.is_element())
        .filter_map(|n| n.attr_no_ns("id"))
        .collect();
    let unlisted: Vec<&str> = report
        .messages
        .iter()
        .filter(|m| m.rule == Some("opf.container.resource_not_in_manifest"))
        .filter_map(|m| m.params.first().map(String::as_str))
        .collect();
    for idref in idrefs {
        if !is_ncname(idref) || ids.contains(idref.as_str()) {
            continue;
        }
        let matches: Vec<&str> = unlisted
            .iter()
            .copied()
            .filter(|u| u.rsplit('/').next() == Some(idref.as_str()))
            .collect();
        let [entry] = matches[..] else {
            continue;
        };
        let lower = entry.to_ascii_lowercase();
        if ![".xhtml", ".html", ".htm"]
            .iter()
            .any(|e| lower.ends_with(e))
        {
            continue;
        }
        if ws.get_text(entry).as_deref().and_then(parse_xml).is_none() {
            continue;
        }
        let href = href_from_package(opf_path, entry);
        if !href.bytes().all(href_byte_needs_no_encoding) {
            continue;
        }
        out.insert(
            idref.clone(),
            Restore {
                entry: entry.to_string(),
                href,
            },
        );
    }
    out
}

/// The path from the package document's directory to `entry`, both
/// container-absolute, with `../` where `entry` sits outside it.
fn href_from_package(opf_path: &str, entry: &str) -> String {
    let dir: Vec<&str> = opf_path.split('/').collect();
    let dir = &dir[..dir.len() - 1];
    let target: Vec<&str> = entry.split('/').collect();
    let (target_dir, file) = target.split_at(target.len() - 1);
    let common = dir
        .iter()
        .zip(target_dir)
        .take_while(|(a, b)| a == b)
        .count();
    let mut parts: Vec<&str> = vec![".."; dir.len() - common];
    parts.extend(&target_dir[common..]);
    parts.extend(file);
    parts.join("/")
}

/// A byte an `href` can carry as itself: ASCII letters and digits and
/// `-._~/!$()*+,;=:@`. Everything else (a space, `%`, `#`, `?`, `&`, a quote,
/// any non-ASCII byte) would need encoding or escaping, and this version
/// declines rather than write it.
fn href_byte_needs_no_encoding(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"-._~/!$()*+,;=:@".contains(&b)
}

/// Restore the item in a copy of the book and ask epubveri: `true` when no
/// `(id, rule)` count rose anywhere. A restored chapter is validated for the
/// first time, so a defect of its own counts as a rise and declines it, as
/// `repair()` would revert it.
fn restore_trial_is_clean(
    report: &Report,
    ws: &Workspace,
    opf_path: &str,
    idref: &str,
    r: &Restore,
) -> bool {
    let trial = || -> Option<bool> {
        let mut trial = Workspace::load(&ws.serialize().ok()?).ok()?;
        let text = trial.get_text(opf_path)?;
        trial.set_text(
            opf_path,
            apply_edits(&text, restore_edits(&text, idref, r)?),
        );
        let after = trial.detect().ok()?;
        let counts = |r: &Report| {
            let mut c: BTreeMap<(&str, Option<&str>), usize> = BTreeMap::new();
            for m in &r.messages {
                *c.entry((m.id, m.rule)).or_default() += 1;
            }
            c
        };
        let before = counts(report);
        Some(
            counts(&after)
                .iter()
                .all(|(k, n)| *n <= before.get(k).copied().unwrap_or(0)),
        )
    };
    trial().unwrap_or(false)
}

/// The one edit that inserts the restored `<item>`: after the item the spine's
/// nearest earlier itemref names, else before the one its nearest later itemref
/// names, else after the manifest's last item. The new element takes that
/// item's tag spelling (its prefix, if any) and indentation. `None` (decline)
/// when the OPF won't parse, an item with that id already exists, or the spine
/// no longer carries the idref.
fn restore_edits(opf: &str, idref: &str, r: &Restore) -> Option<Vec<MetaEdit>> {
    let doc = parse_xml(opf)?;
    let items: Vec<roxmltree::Node> = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "manifest")?
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
        .collect();
    if items.iter().any(|i| i.attr_no_ns("id") == Some(idref)) {
        return None;
    }
    let by_id = |id: &str| items.iter().find(|i| i.attr_no_ns("id") == Some(id));
    let spine: Vec<&str> = spine_itemrefs(&doc)
        .iter()
        .map(|ir| ir.attr_no_ns("idref").unwrap_or(""))
        .collect();
    let pos = spine.iter().position(|i| *i == idref)?;
    let (anchor, after) = if let Some(a) = spine[..pos].iter().rev().find_map(|i| by_id(i)) {
        (a, true)
    } else if let Some(a) = spine[pos + 1..].iter().find_map(|i| by_id(i)) {
        (a, false)
    } else {
        (items.last()?, true)
    };
    let start = anchor.range().start;
    let qname: String = opf[start + 1..]
        .chars()
        .take_while(|c| !c.is_whitespace() && *c != '/' && *c != '>')
        .collect();
    let line_start = opf[..start].rfind('\n').map_or(0, |i| i + 1);
    let lead = &opf[line_start..start];
    let sep = if lead.chars().all(|c| c == ' ' || c == '\t') {
        format!("\n{lead}")
    } else {
        String::new()
    };
    let element = format!(
        "<{qname} id=\"{idref}\" href=\"{}\" media-type=\"application/xhtml+xml\"/>",
        r.href
    );
    let (at, replacement) = if after {
        (anchor.range().end, format!("{sep}{element}"))
    } else if sep.is_empty() {
        (start, element)
    } else {
        (start, format!("{element}{sep}"))
    };
    Some(vec![MetaEdit {
        range: at..at,
        replacement,
    }])
}

/// `fix.manifest_item_restore`: put back the manifest item a dangling itemref
/// names, when [`restorable_idrefs`] found its file in the book.
fn manifest_item_restore_fix(
    report: &Report,
    opf_path: &str,
    idref: &str,
    r: &Restore,
) -> ProposedFix {
    let opf_for_apply = opf_path.to_string();
    let idref_for_apply = idref.to_string();
    let r_for_apply = r.clone();
    ProposedFix {
        fix_id: "fix.manifest_item_restore",
        addresses_id: "OPF-049".to_string(),
        addresses_rule: Some("opf.spine.itemref_idref_not_in_manifest"),
        addresses_severity: addressed_severity(
            report,
            "OPF-049",
            Some("opf.spine.itemref_idref_not_in_manifest"),
        ),
        tier: Tier::ConfirmNeeded,
        title: format!(
            "Put \"{}\" back in the manifest — the spine lists it as \"{idref}\" and the file is in the book",
            r.entry
        ),
        rationale: format!(
            "The spine lists \"{idref}\" in its reading order, no manifest item has that id, and \
             the book holds exactly one unlisted document named \"{idref}\" ({}). The manifest \
             entry was lost, not the chapter: restoring it puts the chapter back where the spine \
             already places it, so reading systems can find it again. It adds a chapter that no \
             reader shows today, so check that it belongs there. Declining leaves the book as it \
             is.",
            r.entry
        ),
        preview: vec![Change {
            path: opf_path.to_string(),
            note: format!(
                "manifest: add <item id=\"{idref}\" href=\"{}\" media-type=\"application/xhtml+xml\"/>; the spine keeps it in place",
                r.href
            ),
        }],
        apply_fn: Box::new(move |ws: &mut Workspace| {
            if let Some(text) = ws.get_text(&opf_for_apply)
                && let Some(edits) = restore_edits(&text, &idref_for_apply, &r_for_apply)
            {
                ws.set_text(&opf_for_apply, apply_edits(&text, edits));
            }
        }),
    }
}

/// The edits that drop every spine `<itemref>` carrying `idref`. `None`
/// (decline) when the OPF won't parse or no itemref carries it.
fn compute_dangling_itemref_edits(opf: &str, idref: &str) -> Option<Vec<MetaEdit>> {
    let doc = parse_xml(opf)?;
    let edits: Vec<MetaEdit> = spine_itemrefs(&doc)
        .iter()
        .filter(|ir| ir.attr_no_ns("idref") == Some(idref))
        .map(|ir| MetaEdit {
            range: ir.range(),
            replacement: String::new(),
        })
        .collect();
    (!edits.is_empty()).then_some(edits)
}

/// `opf.spine.duplicate_itemref`: the spine lists the same manifest item twice,
/// so a chapter appears twice in the reading order. Keep the **first**
/// occurrence, drop the later ones — the duplicate carries no information the
/// first doesn't already carry (same `idref`, same document), and the first is
/// where the document actually belongs in the sequence.
///
/// **Dispatches on the `rule`, not the `id`, and that is load-bearing.** epubveri
/// reports the identical condition as `OPF-034` in EPUB 2 but `RSC-005` in EPUB 3
/// (version-scoped, matching each epubcheck fixture). A fixer keyed on `OPF-034`
/// would silently do nothing on every EPUB 3 book — which is precisely what the
/// `rule` sub-code exists to prevent. The proposal inherits `addresses_id` from
/// the message rather than hard-coding one.
///
/// Needs no empty-spine guard, unlike its dangling siblings: the occurrence it
/// keeps is by definition still there.
///
/// `ConfirmNeeded`: a deletion, and one a reader sees — a chapter stops
/// appearing twice.
fn spine_duplicate_itemrefs(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // idref -> the id epubveri filed it under (OPF-034 or RSC-005).
    let mut dupes: BTreeMap<String, String> = BTreeMap::new();
    for m in &report.messages {
        if m.rule != Some("opf.spine.duplicate_itemref") {
            continue;
        }
        let Some(idref) = m.params.first() else {
            continue;
        };
        dupes.insert(idref.clone(), m.id.to_string());
    }
    if dupes.is_empty() {
        return Vec::new();
    }
    let Some(opf_path) = opf_path(ws) else {
        return Vec::new();
    };
    let Some(opf) = ws.get_text(&opf_path) else {
        return Vec::new();
    };

    let mut fixes = Vec::new();
    for (idref, id) in dupes {
        let Some(edits) = compute_duplicate_itemref_edits(&opf, &idref) else {
            continue;
        };
        let n = edits.len();

        let opf_for_apply = opf_path.clone();
        let idref_for_apply = idref.clone();
        let addresses_id = id.clone();
        fixes.push(ProposedFix {
            fix_id: "fix.spine_duplicate_itemref",
            addresses_id: id.clone(),
            addresses_rule: Some("opf.spine.duplicate_itemref"),
            addresses_severity: addressed_severity(
                report,
                &addresses_id,
                Some("opf.spine.duplicate_itemref"),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!(
                "Drop {n} repeat spine entr{} for \"{idref}\" — keep the first",
                if n == 1 { "y" } else { "ies" }
            ),
            rationale:
                "The spine lists this manifest item more than once, so the document appears twice \
                 in the reading order. A later entry carries no information the first doesn't \
                 already carry — same idref, same document — and the first occurrence is where \
                 the document actually belongs in the sequence, so dropping the repeats removes a \
                 repetition, not a position. Nothing else in the spine moves."
                    .to_string(),
            preview: vec![Change {
                path: opf_path.clone(),
                note: format!("spine: drop {n} repeat itemref(s) with idref=\"{idref}\""),
            }],
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&opf_for_apply)
                    && let Some(edits) = compute_duplicate_itemref_edits(&text, &idref_for_apply)
                {
                    ws.set_text(&opf_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// A spine entry's `linear`, normalized: absent means `yes`, so a bare
/// `<itemref idref="x"/>` and `<itemref idref="x" linear="yes"/>` are the same
/// entry and one may be dropped for the other.
fn linear_of(ir: &roxmltree::Node<'_, '_>) -> String {
    ir.attr_no_ns("linear")
        .map(str::trim)
        .unwrap_or("yes")
        .to_ascii_lowercase()
}

/// The edits that drop every spine `<itemref>` for `idref` **after the first**.
///
/// `None` (decline) when the OPF won't parse, fewer than two entries carry the
/// `idref` (a stale finding deletes nothing), or a repeat is not really a
/// duplicate:
///
/// - **its `linear` disagrees with the first's** — the book is saying "in the
///   reading order *and* reachable out-of-line", a real authored intent that
///   deleting would destroy. If any repeat disagrees the whole group is
///   declined rather than half-repaired;
/// - **it carries an `id` the package refines** — an `<itemref id="x">` can be
///   the target of a `<meta refines="#x">`, and dropping it would orphan that
///   metadata: a finding epubsana would have created itself.
fn compute_duplicate_itemref_edits(opf: &str, idref: &str) -> Option<Vec<MetaEdit>> {
    let doc = parse_xml(opf)?;
    let all = spine_itemrefs(&doc);
    let mut hits = all
        .iter()
        .filter(|ir| ir.attr_no_ns("idref") == Some(idref));

    let first = hits.next()?;
    let repeats: Vec<_> = hits.collect();
    if repeats.is_empty() {
        return None; // stale finding — nothing is duplicated
    }

    let keep_linear = linear_of(first);
    for r in &repeats {
        if linear_of(r) != keep_linear {
            return None; // deliberate: one linear, one not
        }
        if let Some(id) = r.attr_no_ns("id")
            && opf.contains(&format!("refines=\"#{id}\""))
        {
            return None; // dropping it would orphan a <meta refines>
        }
    }

    Some(
        repeats
            .iter()
            .map(|r| MetaEdit {
                range: r.range(),
                replacement: String::new(),
            })
            .collect(),
    )
}

/// The `<reference>` children of the OPF's `<guide>`, in document order.
fn guide_references<'a, 'i>(doc: &'a roxmltree::Document<'i>) -> Vec<roxmltree::Node<'a, 'i>> {
    doc.descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "guide")
        .map(|g| {
            g.children()
                .filter(|n| n.is_element() && n.tag_name().name() == "reference")
                .collect()
        })
        .unwrap_or_default()
}

/// `RSC-007` / `opf.guide.reference_missing_resource`: a `<guide>` reference whose
/// `href` resolves to no resource in the container (on the corpus, a wrong
/// extension). It cannot be repaired *into* anything — nothing records what file
/// it meant — so drop it, as with a dangling manifest item or spine itemref.
/// epubveri reports the `href` in `params[0]`; we match on it and never re-resolve
/// paths (that is the detector's call). If dropping empties the `<guide>`, drop the
/// `<guide>` too — an empty guide is invalid and the element is optional.
/// `ConfirmNeeded` (a deletion).
fn guide_dangling_references(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let mut by_file: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for m in &report.messages {
        if m.rule != Some("opf.guide.reference_missing_resource") {
            continue;
        }
        let (Some(file), Some(href)) = (m.location.as_deref(), m.params.first()) else {
            continue;
        };
        if is_special_scheme_without_slashes(href) {
            continue;
        }
        by_file
            .entry(file.to_string())
            .or_default()
            .insert(href.clone());
    }

    let mut fixes = Vec::new();
    for (file, hrefs) in by_file {
        let Some(text) = ws.get_text(&file) else {
            continue;
        };
        let Some((_edits, dropped_guide, n)) = compute_guide_dangling_edits(&text, &hrefs) else {
            continue;
        };

        let file_for_apply = file.clone();
        let hrefs_for_apply = hrefs.clone();
        let listed = hrefs.iter().cloned().collect::<Vec<_>>().join(", ");
        fixes.push(ProposedFix {
            fix_id: "fix.guide_dangling_reference",
            addresses_id: "RSC-007".to_string(),
            addresses_rule: Some("opf.guide.reference_missing_resource"),
            addresses_severity: addressed_severity(
                report,
                "RSC-007",
                Some("opf.guide.reference_missing_resource"),
            ),
            tier: Tier::ConfirmNeeded,
            title: if dropped_guide {
                format!("Drop the <guide> in {file} — all its references are missing ({listed})")
            } else {
                format!("Drop {n} missing guide reference(s) in {file} ({listed})")
            },
            rationale:
                "A guide reference points at a resource that does not exist in the container, so \
                 it names a landmark no reading system can reach and nothing records what file it \
                 meant. Dropping it removes a pointer to a hole; references that still resolve keep \
                 their place. If none remain, the empty <guide> (invalid, and optional) is dropped \
                 too."
                    .to_string(),
            preview: vec![Change {
                path: file.clone(),
                note: if dropped_guide {
                    "drop the entire <guide> (no reference resolves)".to_string()
                } else {
                    format!("drop {n} <reference> element(s): {listed}")
                },
            }],
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&file_for_apply)
                    && let Some((edits, _, _)) =
                        compute_guide_dangling_edits(&text, &hrefs_for_apply)
                {
                    ws.set_text(&file_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// Edits dropping every `<reference>` whose `href` is in `hrefs` — or the whole
/// `<guide>` if that would empty it. Returns (edits, dropped_whole_guide, count).
/// `None` (decline) if the OPF won't parse or no reference carries a listed href.
fn compute_guide_dangling_edits(
    opf: &str,
    hrefs: &BTreeSet<String>,
) -> Option<(Vec<MetaEdit>, bool, usize)> {
    let doc = parse_xml(opf)?;
    let refs = guide_references(&doc);
    let to_drop: Vec<_> = refs
        .iter()
        .filter(|r| r.attr_no_ns("href").is_some_and(|h| hrefs.contains(h)))
        .collect();
    if to_drop.is_empty() {
        return None;
    }
    // Would every reference be dropped? Then remove the <guide> element instead.
    if to_drop.len() == refs.len() {
        let guide = doc
            .descendants()
            .find(|n| n.is_element() && n.tag_name().name() == "guide")?;
        return Some((
            vec![MetaEdit {
                range: guide.range(),
                replacement: String::new(),
            }],
            true,
            to_drop.len(),
        ));
    }
    let n = to_drop.len();
    let edits = to_drop
        .iter()
        .map(|r| MetaEdit {
            range: r.range(),
            replacement: String::new(),
        })
        .collect();
    Some((edits, false, n))
}

/// `RSC-017` / `opf.guide.duplicate_reference`: two or more `<guide>` references
/// share the **same `type` and `href`** — a redundant repeat carrying no
/// information the first doesn't. Keep the first of each identical pair, drop the
/// later ones. Cannot empty the guide (a first is always kept). `ConfirmNeeded`.
fn guide_duplicate_references(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let files: BTreeSet<&str> = report
        .messages
        .iter()
        .filter(|m| m.rule == Some("opf.guide.duplicate_reference"))
        .filter_map(|m| m.location.as_deref())
        .collect();

    let mut fixes = Vec::new();
    for file in files {
        let Some(text) = ws.get_text(file) else {
            continue;
        };
        let Some(edits) = compute_guide_duplicate_edits(&text) else {
            continue;
        };
        let n = edits.len();

        let file_for_apply = file.to_string();
        fixes.push(ProposedFix {
            fix_id: "fix.guide_duplicate_reference",
            addresses_id: "RSC-017".to_string(),
            addresses_rule: Some("opf.guide.duplicate_reference"),
            addresses_severity: addressed_severity(
                report,
                "RSC-017",
                Some("opf.guide.duplicate_reference"),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!("Drop {n} duplicate guide reference(s) in {file}"),
            rationale:
                "Two or more guide references share the same type and href, so the later ones name \
                 the same landmark at the same target as the first and carry no new information. \
                 The first of each pair is kept; the redundant repeats are dropped."
                    .to_string(),
            preview: vec![Change {
                path: file.to_string(),
                note: format!("drop {n} duplicate <reference> element(s) (same type + href)"),
            }],
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&file_for_apply)
                    && let Some(edits) = compute_guide_duplicate_edits(&text)
                {
                    ws.set_text(&file_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// Edits dropping every `<guide>` reference after the first of each identical
/// `(type, href)` pair. `None` (decline) if the OPF won't parse or nothing repeats.
fn compute_guide_duplicate_edits(opf: &str) -> Option<Vec<MetaEdit>> {
    let doc = parse_xml(opf)?;
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    let mut edits = Vec::new();
    for r in guide_references(&doc) {
        // Only references with a `type` are considered (matching epubveri).
        let (Some(ty), Some(href)) = (r.attr_no_ns("type"), r.attr_no_ns("href")) else {
            continue;
        };
        let key = (ty.to_string(), href.to_string());
        if !seen.insert(key) {
            edits.push(MetaEdit {
                range: r.range(),
                replacement: String::new(),
            });
        }
    }
    (!edits.is_empty()).then_some(edits)
}

/// `RSC-012` / `opf.guide.reference_fragment_not_defined` (epubveri 0.9.16+): a
/// `<guide>` reference's `#fragment` resolves to no `id` in a target document
/// that **does** exist. Drop the fragment and keep the path: the reference goes
/// on naming the same document and stops claiming a position inside it.
///
/// This is the one member of the family that deletes nothing reachable. A
/// fragment resolving to no `id` already takes a reading system to the top of the
/// document — exactly where the fragment-less href lands — so the edit writes
/// down the behaviour the book already has, and the author's real choice (*which*
/// document is the landmark) is untouched. Dropping the whole reference, as the
/// two sibling fixers do, would throw away working navigation; retargeting the
/// fragment at some other `id` would be inventing.
///
/// `params[0]` is the fragment and `params[1]` the resolved target path. Both are
/// matched, so a reference is only edited when it is the one epubveri blamed.
/// `ConfirmNeeded`.
fn guide_dangling_fragments(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // file -> the (fragment, resolved target) pairs flagged in it.
    let mut by_file: BTreeMap<String, BTreeSet<(String, String)>> = BTreeMap::new();
    for m in &report.messages {
        if m.rule != Some("opf.guide.reference_fragment_not_defined") {
            continue;
        }
        let (Some(file), Some(frag), Some(target)) =
            (m.location.as_deref(), m.params.first(), m.params.get(1))
        else {
            continue;
        };
        by_file
            .entry(file.to_string())
            .or_default()
            .insert((frag.clone(), target.clone()));
    }

    let mut fixes = Vec::new();
    for (file, flagged) in by_file {
        let Some(text) = ws.get_text(&file) else {
            continue;
        };
        let Some(rewrites) = compute_guide_fragment_edits(&text, &file, &flagged) else {
            continue;
        };
        let n = rewrites.len();
        let listed = rewrites
            .iter()
            .map(|(from, to, _)| format!("{from} → {to}"))
            .collect::<Vec<_>>()
            .join(", ");

        let file_for_apply = file.clone();
        let flagged_for_apply = flagged.clone();
        fixes.push(ProposedFix {
            fix_id: "fix.guide_dangling_fragment",
            addresses_id: "RSC-012".to_string(),
            addresses_rule: Some("opf.guide.reference_fragment_not_defined"),
            addresses_severity: addressed_severity(
                report,
                "RSC-012",
                Some("opf.guide.reference_fragment_not_defined"),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!("Drop {n} dangling guide fragment(s) in {file} ({listed})"),
            rationale:
                "A guide reference points into a document that exists, at a fragment that document \
                 does not define — typically an anchor left behind by a conversion. It already \
                 takes a reader to the top of that document, because there is nothing else for it \
                 to resolve to, so dropping the fragment changes no behaviour: it makes the file \
                 say what already happens. The path, and with it the landmark's target document, \
                 is kept exactly as written. Nothing in the book records the position the fragment \
                 meant, so it is not repointed — that would be a guess."
                    .to_string(),
            preview: rewrites
                .iter()
                .take(6)
                .map(|(from, to, _)| Change {
                    path: file.clone(),
                    note: format!("rewrite href {from} → {to}"),
                })
                .collect(),
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&file_for_apply)
                    && let Some(rewrites) =
                        compute_guide_fragment_edits(&text, &file_for_apply, &flagged_for_apply)
                {
                    let edits = rewrites.into_iter().map(|(_, _, edit)| edit).collect();
                    ws.set_text(&file_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// The href rewrites clearing every flagged dangling fragment in one OPF, as
/// `(href before, href after, edit)`. `None` (decline) if the OPF won't parse or
/// no reference matches a flagged `(fragment, target)` pair.
///
/// **The collision guard is the reason this returns the whole post-edit guide's
/// worth of state rather than one edit at a time.** Dropping a fragment can make
/// a reference identical to another one — clearing an `RSC-012` by creating an
/// `RSC-017` (`opf.guide.duplicate_reference`), which leaves the book no better.
/// A reference whose post-edit `(type, href)` pair is already claimed is left
/// alone; every other flagged reference in the same guide is still repaired. The
/// pairs are collected over the whole guide **after** the edits, so two flagged
/// references that would collide with *each other* are both declined rather than
/// silently merged.
#[allow(clippy::type_complexity)]
fn compute_guide_fragment_edits(
    opf: &str,
    opf_path: &str,
    flagged: &BTreeSet<(String, String)>,
) -> Option<Vec<(String, String, MetaEdit)>> {
    let doc = parse_xml(opf)?;
    let base = dir_of(opf_path);
    let refs = guide_references(&doc);

    // Every reference that epubveri blamed, with the href it would become.
    let mut candidates: Vec<(roxmltree::Node, String, String)> = Vec::new();
    for r in &refs {
        let Some(href) = r.attr_no_ns("href") else {
            continue;
        };
        let Some((path, frag)) = href.split_once('#') else {
            continue;
        };
        if is_special_scheme_without_slashes(href) {
            continue;
        }
        if !flagged.contains(&(frag.to_string(), resolve(&base, href))) {
            continue;
        }
        candidates.push((*r, href.to_string(), path.to_string()));
    }
    if candidates.is_empty() {
        return None;
    }

    // The `(type, href)` pairs the guide would hold once every candidate is
    // rewritten — the set a collision is measured against.
    let dropping: BTreeSet<u32> = candidates.iter().map(|(r, _, _)| r.id().get()).collect();
    let mut occupied: BTreeMap<(String, String), usize> = BTreeMap::new();
    for r in &refs {
        let ty = r.attr_no_ns("type").unwrap_or("").to_string();
        let href = match r.attr_no_ns("href") {
            Some(h) if dropping.contains(&r.id().get()) => {
                h.split('#').next().unwrap_or(h).to_string()
            }
            Some(h) => h.to_string(),
            None => continue,
        };
        *occupied.entry((ty, href)).or_insert(0) += 1;
    }

    let mut out = Vec::new();
    for (r, before, after) in candidates {
        let ty = r.attr_no_ns("type").unwrap_or("").to_string();
        // >1 holder of the post-edit pair means this rewrite would collide.
        if occupied.get(&(ty, after.clone())).copied().unwrap_or(0) > 1 {
            continue;
        }
        let Some(rewritten) = set_attr_value(&opf[r.range()], "href", &after) else {
            continue;
        };
        out.push((
            before,
            after,
            MetaEdit {
                range: r.range(),
                replacement: rewritten,
            },
        ));
    }
    (!out.is_empty()).then_some(out)
}

/// True if `c` may appear inside an id/fragment, so `#09` is not seen inside
/// `#0099ff` (a CSS colour) and `#ch1` is not seen inside `#ch10`.
fn is_frag_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':')
}

/// The byte span of the *value* of the single boundary `id="bad"` occurrence.
/// The caller checks uniqueness first; this returns the first boundary match.
fn id_attr_value_span(text: &str, bad: &str) -> Option<Range<usize>> {
    for quote in ['"', '\''] {
        let needle = format!("id={quote}{bad}{quote}");
        let mut from = 0;
        while let Some(rel) = text[from..].find(needle.as_str()) {
            let start = from + rel;
            if is_attr_boundary(text, start) {
                let vstart = start + format!("id={quote}").len();
                return Some(vstart..vstart + bad.len());
            }
            from = start + needle.len();
        }
    }
    None
}

/// Every `#value` occurrence in `text`, as (span of the `#`, span of the value).
/// Bounded by [`is_frag_char`] and `%` so a longer id that merely starts with
/// `value`, or an escaped one (`#k10%20` for `k10`), is never matched.
///
/// A reader percent-decodes a fragment before matching it (URL Standard), so a
/// run of fragment characters holding a `%` is also decoded and matched; its
/// span is the whole escaped run.
fn fragment_spans(text: &str, value: &str) -> Vec<(usize, Range<usize>)> {
    let needle = format!("#{value}");
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(rel) = text[from..].find(needle.as_str()) {
        let hash = from + rel;
        let end = hash + needle.len();
        let next_ok = text[end..]
            .chars()
            .next()
            .is_none_or(|c| !is_frag_char(c) && c != '%');
        if next_ok {
            out.push((hash, (hash + 1)..end));
        }
        from = hash + needle.len();
    }
    for (hash, _) in text.match_indices('#') {
        let run = &text[hash + 1..];
        let len = run
            .find(|c: char| !is_frag_char(c) && c != '%')
            .unwrap_or(run.len());
        let run = &run[..len];
        if run.contains('%') && percent_decoded(run).as_deref() == Some(value) {
            out.push((hash, (hash + 1)..hash + 1 + len));
        }
    }
    out
}

/// `s` percent-decoded as a URL fragment is: a `%` not followed by two hex
/// digits stays as written. `None` when the bytes are not UTF-8, since no id
/// in a text document can be spelled by them.
fn percent_decoded(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |j: usize| b.get(j).and_then(|&c| (c as char).to_digit(16));
        match (b[i], hex(i + 1), hex(i + 2)) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (c, _, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// What the reference at `hash` points at: the **path part** of the attribute
/// value the fragment sits in (`""` for a bare `#frag`, i.e. this same file).
///
/// `None` means *unclassifiable*, and the caller must then decline the whole
/// rename. That is the safety net for everything this fixer cannot reason about:
/// a `#frag` in a CSS selector or stylesheet, in script, or in ordinary prose —
/// none of which is a quoted attribute value, so none of which can be rewritten
/// with confidence. The walk back is bounded by the characters that cannot occur
/// inside an attribute value, so it can never wander into a neighbouring tag.
fn reference_path(text: &str, hash: usize) -> Option<String> {
    let before = &text[..hash];
    let quote = before
        .char_indices()
        .rev()
        .take(512)
        .find(|(_, c)| matches!(c, '"' | '\'' | '<' | '>' | '\n'))
        .and_then(|(i, c)| matches!(c, '"' | '\'').then_some((i, c)))?;
    let (qpos, qchar) = quote;
    // The value must END at the fragment: anything after it (a query string, a
    // second fragment) is a shape this fixer does not claim to understand.
    let after = &text[hash..];
    let close = after.find(qchar)?;
    let tail = &after[..close];
    if tail.contains(['"', '\'', '<', '>']) {
        return None;
    }
    Some(text[qpos + 1..hash].to_string())
}

/// Whether `name` is a kind of file that can hold a fragment reference at all.
///
/// This is a **correctness** filter, not an optimization. `Workspace::get_text`
/// will hand back the bytes of a JPEG as a string, and a cover image reliably
/// contains a byte pair spelling `#1` somewhere; that occurrence is not a
/// reference, cannot be classified, and — since an unclassifiable occurrence
/// makes this fixer decline — one cover image was enough to abandon ten
/// perfectly repairable ids on a real book. Only markup, styles and script can
/// point at a fragment, so only those are scanned.
fn can_reference_a_fragment(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        ".xhtml", ".html", ".htm", ".xml", ".ncx", ".opf", ".svg", ".css", ".js",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

/// `path` resolved against the directory of `from`, as a container-absolute
/// name, the way the validator resolves it (`opf::resolve`: split on `/`, then
/// each segment percent-decoded). `None` if it climbs above the container root,
/// which `resolve` would silently clamp. Callers only compare the result; none
/// writes it back, so decoding an escape is never a guess at how to re-emit it.
fn resolve_against(from: &str, path: &str) -> Option<String> {
    let base = dir_of(from);
    let mut depth = if path.starts_with('/') {
        0
    } else {
        base.split('/').filter(|s| !s.is_empty()).count()
    };
    let path_part = path.split(['#', '?']).next().unwrap_or_default();
    for seg in path_part.split('/') {
        match seg {
            "" | "." => {}
            ".." => depth = depth.checked_sub(1)?,
            _ => depth += 1,
        }
    }
    Some(resolve(&base, path))
}

/// `RSC-005` / `opf.content_document.schema_violation`, *value of attribute
/// "id" is invalid*: a content document carries an `id` that is not a valid XML
/// NCName. On the 94-book shelf this is **one** defect wearing one shape — all
/// 312 findings are an id that starts with a digit — so the repair is the same
/// sanitize-and-rename the NCX fixer does.
///
/// **What makes this different from `ncx_ncnames`, and why it is the first
/// cross-file fixer.** That fixer could rename freely because NCX ids are not
/// reference targets. These are: 191 of the 312 are pointed at from somewhere —
/// 181 from the NCX, 150 from other content documents, 2 from the OPF. A rename
/// that does not move every reference with it trades this finding for a dangling
/// fragment, which is the self-inflicted-regression class the house rules care
/// most about.
///
/// **The hazard is measured, not hypothetical.** Six bad values on the shelf are
/// carried by 6–12 *different documents of the same book*, so a global search for
/// `#value` would rewrite links that legitimately target another document's
/// identically-named id. Every reference is therefore resolved: the path part of
/// the attribute value it sits in is resolved against the **referring** file's
/// own directory (the mistake `frag_diag` made once and `docs/API.md` records)
/// and rewritten only when it lands on this document.
///
/// **Anything it cannot resolve, it declines** — see [`reference_path`]. A
/// `#value` in a stylesheet, in script or in prose is not a quoted attribute
/// value, and rather than guess, the whole rename for that id is abandoned.
///
/// `ConfirmNeeded`: it renames an anchor and rewrites links across files.
fn content_document_invalid_ids(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let mut by_doc: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for m in &report.messages {
        if !is_schema_violation(
            m,
            "opf.content_document.schema_violation",
            ViolationKind::InvalidAttributeValue,
        ) || m.params.first().map(String::as_str) != Some("id")
        {
            continue;
        }
        let (Some(doc), Some(value)) = (m.location.as_deref(), m.params.get(1)) else {
            continue;
        };
        if value.is_empty() {
            continue;
        }
        by_doc
            .entry(doc.to_string())
            .or_default()
            .insert(value.clone());
    }

    let mut fixes = Vec::new();
    for (doc, values) in by_doc {
        let Some(plan) = plan_id_renames(ws, &doc, &values) else {
            continue;
        };
        let renamed = plan.renames.len();
        let listed = plan
            .renames
            .iter()
            .take(3)
            .map(|(old, new)| format!("{old} → {new}"))
            .collect::<Vec<_>>()
            .join(", ");
        let refs: usize = plan
            .edits
            .iter()
            .map(|(f, e)| {
                if *f == doc {
                    e.len() - renamed
                } else {
                    e.len()
                }
            })
            .sum();

        let preview = plan
            .edits
            .keys()
            .map(|f| Change {
                path: f.clone(),
                note: if *f == doc {
                    format!("rename {renamed} invalid id(s): {listed}")
                } else {
                    "rewrite the references that pointed at them".to_string()
                },
            })
            .collect();

        let doc_for_apply = doc.clone();
        let values_for_apply = values.clone();
        fixes.push(ProposedFix {
            fix_id: "fix.content_document_invalid_id",
            addresses_id: "RSC-005".to_string(),
            addresses_rule: Some("opf.content_document.schema_violation"),
            addresses_severity: addressed_severity(
                report,
                "RSC-005",
                Some("opf.content_document.schema_violation"),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!(
                "Rename {renamed} invalid id(s) in {doc}, moving {refs} reference(s) with them"
            ),
            rationale: "An XML id must be an NCName, and these are not — on this shelf they \
                 start with a digit. Each is sanitized to the nearest valid, unique name, and \
                 every reference that pointed at it is rewritten in the same edit: fragments \
                 inside this document, the attributes that name an id (a table cell's \
                 `headers`, a label's `for`, `aria-labelledby` and the like), links from \
                 other documents, and the NCX. Links are \
                 resolved against the referring file's own directory, so a link meaning another \
                 document's identically-named id is left alone. If any occurrence cannot be \
                 resolved — a fragment in a stylesheet, in script or in prose — that id is not \
                 renamed at all."
                .to_string(),
            preview,
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(plan) = plan_id_renames(ws, &doc_for_apply, &values_for_apply) {
                    for (file, edits) in plan.edits {
                        if let Some(text) = ws.get_text(&file) {
                            ws.set_text(&file, apply_edits(&text, edits));
                        }
                    }
                }
            }),
        });
    }
    fixes
}

/// An id or attribute selector, from a stylesheet or a `<style>` element,
/// whose match on an element's `id` a rename could change.
enum IdSelector {
    /// `#value`, escapes resolved.
    Id(String),
    /// `[id op value flag]`; presence alone (`[id]`) is never kept, since no
    /// rename changes it.
    Attr {
        operator: styloria::AttributeOperator,
        value: String,
        case: Option<bool>,
    },
}

impl IdSelector {
    /// Whether the selector matches one of `old` and `new` but not the
    /// other, so renaming `old` to `new` changes what it styles. Where the
    /// case rule is the document language's (no flag, an unknown flag, and
    /// always for `#id`), both readings are tried: that can only decline more.
    fn tells_apart(&self, old: &str, new: &str) -> bool {
        let differs =
            |sensitive: bool| self.matches(old, sensitive) != self.matches(new, sensitive);
        let case = match self {
            IdSelector::Id(_) => None,
            IdSelector::Attr { case, .. } => *case,
        };
        match case {
            Some(sensitive) => differs(sensitive),
            None => differs(true) || differs(false),
        }
    }

    /// Selectors 4 §6 attribute matching, of `id` against this selector.
    fn matches(&self, id: &str, sensitive: bool) -> bool {
        use styloria::AttributeOperator as Op;
        let fold = |s: &str| {
            if sensitive {
                s.to_string()
            } else {
                s.to_ascii_lowercase()
            }
        };
        let (a, op, v) = match self {
            IdSelector::Id(v) => (fold(id), Op::Equal, fold(v)),
            IdSelector::Attr {
                operator, value, ..
            } => (fold(id), *operator, fold(value)),
        };
        match op {
            Op::Equal => a == v,
            // A value holding a space equals no word, so it matches nothing.
            Op::Includes => !v.is_empty() && a.split(is_css_space).any(|w| w == v),
            Op::DashMatch => a == v || a.starts_with(&format!("{v}-")),
            Op::Prefix => !v.is_empty() && a.starts_with(&v),
            Op::Suffix => !v.is_empty() && a.ends_with(&v),
            Op::Substring => !v.is_empty() && a.contains(&v),
        }
    }
}

/// CSS whitespace, which separates the words `~=` compares.
fn is_css_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}')
}

/// Every id and attribute-on-`id` selector in the book's stylesheets and
/// `<style>` elements, from styloria's `selector_references` (any depth,
/// escapes resolved), except those in a rule a browser drops. `None` when one
/// cannot be read: a stylesheet that does not decode losslessly, or a markup
/// document holding a `<style>` that does not parse.
fn css_id_selectors(ws: &Workspace, files: &[(String, String)]) -> Option<Vec<IdSelector>> {
    let mut out = Vec::new();
    for (name, text) in files {
        if crate::workspace::is_stylesheet(name) {
            if !ws.text_round_trips(name) {
                return None;
            }
            collect_id_selectors(text, &mut out);
        } else if is_markup_entry(name) && text.to_ascii_lowercase().contains("<style") {
            let prepared = prepare_content_doc(text);
            let doc = prepared.parse()?;
            for style in doc
                .descendants()
                .filter(|n| n.is_element() && n.tag_name().name() == "style")
            {
                let css: String = style
                    .descendants()
                    .filter(|n| n.is_text())
                    .filter_map(|n| n.text())
                    .collect();
                collect_id_selectors(&css, &mut out);
            }
        }
    }
    Some(out)
}

fn collect_id_selectors(css: &str, out: &mut Vec<IdSelector>) {
    let (sheet, _) = styloria::parse_stylesheet(css);
    for r in styloria::selector_references(&sheet) {
        if r.dropped {
            continue;
        }
        match r.selector.node {
            styloria::SimpleSelector::Id(v) => out.push(IdSelector::Id(v.into_owned())),
            styloria::SimpleSelector::Attribute(a)
                if a.name.local.node.eq_ignore_ascii_case("id") =>
            {
                let Some(v) = a.value else {
                    continue;
                };
                let case = match v.case {
                    styloria::AttributeCase::Sensitive => Some(true),
                    styloria::AttributeCase::Insensitive => Some(false),
                    styloria::AttributeCase::Default | styloria::AttributeCase::Other(_) => None,
                };
                out.push(IdSelector::Attr {
                    operator: v.operator,
                    value: v.value.into_owned(),
                    case,
                });
            }
            _ => {}
        }
    }
}

/// Attributes whose whole value is one id of the same document (HTML,
/// WAI-ARIA). `for` is here for `<label>`; on `<output>` it is a list.
const ID_ATTRS: [&str; 6] = [
    "for",
    "form",
    "list",
    "popovertarget",
    "commandfor",
    "aria-activedescendant",
];

/// Attributes holding a space-separated list of such ids.
const ID_LIST_ATTRS: [&str; 10] = [
    "headers",
    "itemref",
    "aria-controls",
    "aria-describedby",
    "aria-details",
    "aria-errormessage",
    "aria-flowto",
    "aria-labelledby",
    "aria-owns",
    "for",
];

/// One attribute that names an id of its own document without a `#`.
struct BareIdRef {
    /// The value's span in the document, and the value as parsed.
    range: Range<usize>,
    value: String,
    list: bool,
    /// `<map name>`, which `usemap="#x"` matches instead of an `id`.
    map_name: bool,
}

/// Every [`BareIdRef`] in a content document, or `None` if it will not parse.
fn bare_id_refs(text: &str) -> Option<Vec<BareIdRef>> {
    let prepared = prepare_content_doc(text);
    let doc = prepared.parse()?;
    let mut out = Vec::new();
    for node in doc.descendants().filter(|n| n.is_element()) {
        let element = node.tag_name().name();
        for attr in node.attributes().filter(|a| a.namespace().is_none()) {
            let name = attr.name();
            let map_name = element == "map" && name == "name";
            let list = ID_LIST_ATTRS.contains(&name) && (name != "for" || element == "output");
            let one = ID_ATTRS.contains(&name) && (name != "for" || element == "label");
            if map_name || list || one {
                out.push(BareIdRef {
                    range: prepared.unshift(attr.range_value()),
                    value: attr.value().to_string(),
                    list,
                    map_name,
                });
            }
        }
    }
    Some(out)
}

/// The spans in `text` where `refs` name `id`, or `None` when one of them
/// cannot be renamed: it is spelled with a character reference, or it is a
/// `<map>`'s `name`.
fn bare_id_spans(text: &str, refs: &[BareIdRef], id: &str) -> Option<Vec<Range<usize>>> {
    let mut out = Vec::new();
    for r in refs {
        let named = if r.list {
            r.value.split_ascii_whitespace().any(|t| t == id)
        } else {
            r.value == id
        };
        if !named {
            continue;
        }
        let raw = text.get(r.range.clone())?;
        if r.map_name || raw.contains('&') {
            return None;
        }
        if !r.list {
            out.push(r.range.clone());
            continue;
        }
        let mut at = 0;
        for token in raw.split(|c: char| c.is_ascii_whitespace()) {
            if token == id {
                let start = r.range.start + at;
                out.push(start..start + token.len());
            }
            at += token.len() + 1;
        }
    }
    Some(out)
}

/// A rename plan: the (old, new) pairs and every edit they imply, by file.
struct IdRenamePlan {
    renames: Vec<(String, String)>,
    edits: BTreeMap<String, Vec<MetaEdit>>,
}

/// Build the rename plan for `doc`'s invalid ids, or `None` (decline) when
/// nothing can be renamed safely.
///
/// An individual id is skipped — leaving its finding in place — when it cannot
/// be sanitized, when it is not carried by exactly one `id=` attribute (two
/// elements sharing an id is a *different* defect and not this fixer's to guess
/// at), or when any reference to it cannot be resolved.
fn plan_id_renames(ws: &Workspace, doc: &str, values: &BTreeSet<String>) -> Option<IdRenamePlan> {
    let doc_text = ws.get_text(doc)?;
    let files: Vec<(String, String)> = ws
        .names()
        .cloned()
        .collect::<Vec<_>>()
        .into_iter()
        .filter(|n| can_reference_a_fragment(n))
        .filter_map(|n| ws.get_text(&n).map(|t| (n, t)))
        .collect();
    let selectors = css_id_selectors(ws, &files)?;
    let bare_refs = bare_id_refs(&doc_text)?;

    let mut used = existing_ids(&doc_text);
    let mut renames = Vec::new();
    let mut edits: BTreeMap<String, Vec<MetaEdit>> = BTreeMap::new();

    for old in values {
        if attr_occurrences(&doc_text, old) != 1 {
            continue;
        }
        if old.contains('%') {
            continue; // a link spelling it as written decodes to another value
        }
        let Some(base) = sanitize_ncname(old) else {
            continue;
        };
        let new = make_unique(base, &used);
        if selectors.iter().any(|s| s.tells_apart(old, &new)) {
            continue; // a stylesheet would style the element differently
        }
        let Some(id_span) = id_attr_value_span(&doc_text, old) else {
            continue;
        };

        // Every reference to this id, or a reason to abandon it.
        let Some(bare) = bare_id_spans(&doc_text, &bare_refs, old) else {
            continue;
        };
        let mut ref_edits: Vec<(String, MetaEdit)> = bare
            .into_iter()
            .map(|range| {
                let replacement = new.clone();
                (doc.to_string(), MetaEdit { range, replacement })
            })
            .collect();
        let mut resolvable = true;
        for (file, text) in &files {
            for (hash, span) in fragment_spans(text, old) {
                let Some(path) = reference_path(text, hash) else {
                    resolvable = false;
                    break;
                };
                let target = if path.is_empty() {
                    file.clone()
                } else {
                    match resolve_against(file, &path) {
                        Some(t) => to_entry(ws, t),
                        None => {
                            resolvable = false;
                            break;
                        }
                    }
                };
                if target == doc {
                    ref_edits.push((
                        file.clone(),
                        MetaEdit {
                            range: span,
                            replacement: new.clone(),
                        },
                    ));
                }
            }
            if !resolvable {
                break;
            }
        }
        if !resolvable {
            continue;
        }

        used.insert(new.clone());
        renames.push((old.clone(), new.clone()));
        edits.entry(doc.to_string()).or_default().push(MetaEdit {
            range: id_span,
            replacement: new,
        });
        for (file, edit) in ref_edits {
            edits.entry(file).or_default().push(edit);
        }
    }

    (!renames.is_empty()).then_some(IdRenamePlan { renames, edits })
}

/// `RSC-005` / `opf.package.schema_violation`: an attribute EPUB 3 introduced,
/// sitting on a package document that declares `version="2.0"`.
///
/// **Not to be confused with its content-document twin.** `attribute "X" is not
/// allowed here` under `opf.content_document.schema_violation` is the largest and
/// least repairable surface epubveri reports; `docs/COVERAGE.md` says to stay
/// away from it. This is a different rule over the package document's much
/// smaller vocabulary — 4 findings on the shelf, not thousands — so the **rule
/// name**, never the message text, is what selects this fixer.
///
/// **Deleted only after the redundancy is verified in that book**, which is what
/// makes it `AutoSafe`:
///
/// - `properties="cover-image"` on a manifest item, when the package also
///   carries `<meta name="cover" content="…">` naming that same item's `id`. The
///   cover is then already declared the way EPUB 2 declares it; the attribute
///   repeats it.
/// - `page-progression-direction="ltr"`, which is EPUB 3's own default and so
///   asserts nothing anywhere.
///
/// Everything else declines — another `properties` token (EPUB 2 has no
/// equivalent, so dropping it would discard a real claim), a `cover-image` with
/// no matching or a mismatched `<meta name="cover">` (then the attribute is the
/// *only* cover declaration), and `rtl` (authored information EPUB 2 has nowhere
/// to put, which is a reason to leave the book alone rather than erase it).
fn epub3_attrs_in_epub2_package(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let mut by_file: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for m in &report.messages {
        if !is_schema_violation(
            m,
            "opf.package.schema_violation",
            ViolationKind::AttributeNotAllowed,
        ) {
            continue;
        }
        let (Some(file), Some(attr)) = (m.location.as_deref(), m.params.first()) else {
            continue;
        };
        // NB the two spellings differ: since epubveri 0.9.19 an OPF-namespaced
        // name arrives here prefixed (`opf:file-as`), while the lookup below is
        // roxmltree's `attr.name()`, which is the local name. Harmless today —
        // the only shapes this fixer accepts are unprefixed — but a prefixed
        // attribute would never match, so resolve the name properly before
        // adding one.
        by_file
            .entry(file.to_string())
            .or_default()
            .insert(attr.clone());
    }

    let mut fixes = Vec::new();
    for (file, attrs) in by_file {
        let Some(text) = ws.get_text(&file) else {
            continue;
        };
        let Some(dropped) = compute_epub3_attr_edits(&text, &attrs) else {
            continue;
        };
        let n = dropped.len();
        let listed = dropped
            .iter()
            .map(|d| d.name.clone())
            .collect::<Vec<_>>()
            .join(", ");

        let file_for_apply = file.clone();
        let attrs_for_apply = attrs.clone();
        fixes.push(ProposedFix {
            fix_id: "fix.epub3_attr_in_epub2_package",
            addresses_id: "RSC-005".to_string(),
            addresses_rule: Some("opf.package.schema_violation"),
            addresses_severity: addressed_severity(
                report,
                "RSC-005",
                Some("opf.package.schema_violation"),
            ),
            tier: Tier::AutoSafe,
            title: format!("Delete {n} EPUB 3 attribute(s) in {file} ({listed})"),
            rationale: "The package document declares EPUB 2, and these attributes were \
                 introduced by EPUB 3. Each is deleted only after checking that it says nothing \
                 this book does not already say: a properties=\"cover-image\" whose cover is \
                 also declared by <meta name=\"cover\"> on the same item, or a \
                 page-progression-direction of \"ltr\", which is the default everywhere. Any \
                 other value carries information EPUB 2 cannot express, and is left alone."
                .to_string(),
            preview: dropped
                .iter()
                .map(|d| Change {
                    path: file.clone(),
                    note: format!("delete {} ({})", text[d.edit.range.clone()].trim(), d.why),
                })
                .collect(),
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&file_for_apply)
                    && let Some(dropped) = compute_epub3_attr_edits(&text, &attrs_for_apply)
                {
                    let edits = dropped.into_iter().map(|d| d.edit).collect();
                    ws.set_text(&file_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// One attribute this fixer is willing to delete, and the reason it is safe.
struct DroppableAttr {
    name: String,
    why: &'static str,
    edit: MetaEdit,
}

/// Every reported attribute that is verifiably redundant *in this package*.
/// `None` (decline) if it won't parse or nothing qualifies.
fn compute_epub3_attr_edits(opf: &str, attrs: &BTreeSet<String>) -> Option<Vec<DroppableAttr>> {
    let doc = parse_xml(opf)?;
    // The id the legacy EPUB 2 cover declaration points at, if there is one.
    let legacy_cover: Option<&str> = doc
        .descendants()
        .find(|n| {
            n.is_element() && n.tag_name().name() == "meta" && n.attr_no_ns("name") == Some("cover")
        })
        .and_then(|n| n.attr_no_ns("content"));

    let mut out = Vec::new();
    for node in doc.descendants().filter(|n| n.is_element()) {
        for attr in node.attributes() {
            let name = attr.name();
            if !attrs.contains(name) {
                continue;
            }
            let why = match (node.tag_name().name(), name, attr.value().trim()) {
                // The cover is already declared the way EPUB 2 declares it, on
                // this very item — so the EPUB 3 attribute only repeats it.
                ("item", "properties", "cover-image")
                    if legacy_cover.is_some() && legacy_cover == node.attr_no_ns("id") =>
                {
                    "the cover is already declared by <meta name=\"cover\"> on this item"
                }
                // EPUB 3's own default: the attribute asserts nothing anywhere.
                ("spine", "page-progression-direction", "ltr") => {
                    "\"ltr\" is the default reading direction"
                }
                _ => continue,
            };
            out.push(DroppableAttr {
                name: name.to_string(),
                why,
                edit: MetaEdit {
                    range: attr_span_with_leading_space(opf, attr.range()),
                    replacement: String::new(),
                },
            });
        }
    }
    (!out.is_empty()).then_some(out)
}

/// `RSC-005` / `opf.content_document.duplicate_id`: two or more elements in one
/// content document carry the same `id`, which XML forbids. The **first**
/// occurrence keeps it; every later one is renamed to a unique value.
///
/// **Why no reference moves, which is the whole argument here.** Content-document
/// ids *are* reference targets, unlike the NCX ids of [`ncx_duplicate_ids`], so
/// "rename and touch nothing else" has to be justified rather than assumed. It
/// holds because a fragment into a document with a duplicated id already resolves
/// to the **first** element in tree order carrying it — that is what every
/// conforming processor does, and what a reader has been seeing. Keeping the
/// first therefore leaves every `#fragment` pointing at the element it already
/// pointed at. Renaming the first and moving references would be the riskier
/// repair for no gain.
///
/// On the shelf the point is moot twice over: none of the 21 duplicated ids is
/// referenced from anywhere in its book. The reasoning carries this fixer, not
/// the corpus.
///
/// **Disjoint from [`content_document_invalid_ids`] by construction.** That fixer
/// renames an id it can prove occurs exactly once and declines a duplicated one,
/// because which element a reference meant would then be a guess; this one takes
/// the other case. New names are built from the *sanitized* stem, so a value that
/// is both duplicated and not a valid NCName cannot yield more invalid names than
/// it found.
fn content_document_duplicate_ids(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // file -> ordered, de-duplicated reported id values.
    let mut by_file: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for m in &report.messages {
        if m.rule != Some("opf.content_document.duplicate_id") {
            continue;
        }
        let (Some(file), Some(dup)) = (m.location.as_deref(), m.params.first()) else {
            continue;
        };
        let list = by_file.entry(file.to_string()).or_default();
        if !list.contains(dup) {
            list.push(dup.clone());
        }
    }

    let mut fixes = Vec::new();
    for (file, dups) in by_file {
        let Some(text) = ws.get_text(&file) else {
            continue;
        };
        let mut used = existing_ids(&text);
        // Plan the fixed new-id per later occurrence, so apply is deterministic
        // and robust to any earlier edit of this document.
        let mut plan: Vec<(String, Vec<String>)> = Vec::new();
        for dup in &dups {
            let occ = attr_occurrences(&text, dup);
            if occ < 2 {
                continue; // stale finding — nothing duplicated
            }
            let stem = sanitize_ncname(dup).unwrap_or_else(|| dup.clone());
            let news: Vec<String> = (1..occ)
                .map(|_| {
                    let new = make_unique(stem.clone(), &used);
                    used.insert(new.clone());
                    new
                })
                .collect();
            plan.push((dup.clone(), news));
        }
        if plan.is_empty() {
            continue;
        }

        let preview: Vec<Change> = plan
            .iter()
            .map(|(dup, news)| Change {
                path: file.clone(),
                note: format!("rename {} duplicate id(s) \"{dup}\" → {news:?}", news.len()),
            })
            .collect();
        let n: usize = plan.iter().map(|(_, news)| news.len()).sum();
        let plan_for_apply = plan.clone();
        let file_for_apply = file.clone();

        fixes.push(ProposedFix {
            fix_id: "fix.content_document_duplicate_id",
            addresses_id: "RSC-005".to_string(),
            addresses_rule: Some("opf.content_document.duplicate_id"),
            addresses_severity: addressed_severity(
                report,
                "RSC-005",
                Some("opf.content_document.duplicate_id"),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!(
                "Make {n} duplicate id{} unique in {file}",
                if n == 1 { "" } else { "s" },
            ),
            rationale:
                "Two or more elements in this document share an id, which XML forbids. The first \
                 occurrence keeps it and each later one is renamed to a unique value. No reference \
                 is rewritten, and none needs to be: a fragment into a document with a duplicated \
                 id already resolves to the first element carrying it, so keeping the first leaves \
                 every link pointing exactly where it pointed before."
                    .to_string(),
            preview,
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(mut text) = ws.get_text(&file_for_apply) {
                    for (dup, news) in &plan_for_apply {
                        text = rename_later_id_occurrences(&text, dup, news);
                    }
                    ws.set_text(&file_for_apply, text);
                }
            }),
        });
    }
    fixes
}

/// `RSC-007` / `opf.content_document.reference_missing_resource`: a link whose
/// path does not resolve, but whose target is still in the container under the
/// same name — a book restructured after it was authored, with the old prefix
/// left behind (`../Text/DiPNOTLAR.xhtml#a8` where the file now sits beside the
/// referring document).
///
/// **This rule was closed as human-only on 2026-08-06 and reopened by the
/// corpus.** On the 94-book shelf every case was a scheme-less bare hostname or
/// placeholder junk, neither repairable. The 115-book shelf brought this shape,
/// which is determinate: the reference names a file by basename, exactly one
/// entry in the container has that basename, so that entry is the file it meant.
///
/// **The fragment is a guard and a corroboration at once.** Rewriting a path
/// could trade this finding for a dangling `RSC-012`, so the fragment must
/// already exist in the chosen target. That check also does evidential work — a
/// same-named file that merely happened to be elsewhere would not carry `#a8`.
///
/// Everything else declines: a basename matching nothing (the file is genuinely
/// absent) or several entries (which one it meant is a guess), an external URL, a
/// bare hostname, placeholder junk, a percent-encoded path, and a reference that
/// cannot be found as a quoted attribute value in the document.
fn reference_wrong_path(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let mut by_doc: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for m in &report.messages {
        if m.rule != Some("opf.content_document.reference_missing_resource") {
            continue;
        }
        let (Some(doc), Some(raw)) = (m.location.as_deref(), m.params.first()) else {
            continue;
        };
        by_doc
            .entry(doc.to_string())
            .or_default()
            .insert(raw.clone());
    }

    let mut fixes = Vec::new();
    for (doc, raws) in by_doc {
        let Some(text) = ws.get_text(&doc) else {
            continue;
        };
        let names: Vec<String> = ws.names().cloned().collect();
        let mut repoints: Vec<(String, String)> = Vec::new();
        for raw in &raws {
            let Some(fixed) = repointed_reference(ws, &names, &doc, raw) else {
                continue;
            };
            if quoted_attr_span(&text, raw).is_none() {
                continue; // not visible as an attribute value — go quiet
            }
            repoints.push((raw.clone(), fixed));
        }
        if repoints.is_empty() {
            continue;
        }

        let n = repoints.len();
        let preview: Vec<Change> = repoints
            .iter()
            .take(6)
            .map(|(from, to)| Change {
                path: doc.clone(),
                note: format!("repoint {from} → {to}"),
            })
            .collect();
        let doc_for_apply = doc.clone();
        let repoints_for_apply = repoints.clone();

        fixes.push(ProposedFix {
            fix_id: "fix.reference_wrong_path",
            addresses_id: "RSC-007".to_string(),
            addresses_rule: Some("opf.content_document.reference_missing_resource"),
            addresses_severity: addressed_severity(
                report,
                "RSC-007",
                Some("opf.content_document.reference_missing_resource"),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!(
                "Repoint {n} stale reference{} in {doc}",
                if n == 1 { "" } else { "s" }
            ),
            rationale:
                "These links name a file the container still holds, by a path that no longer \
                 resolves — the book was restructured after it was written. Exactly one entry \
                 carries each name, so the target is not a guess, and the fragment already exists \
                 in that entry, so the link resolves after the repair rather than dangling. Only \
                 the path is rewritten; the fragment and everything else are untouched. A name \
                 matching nothing, or more than one entry, is left alone."
                    .to_string(),
            preview,
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&doc_for_apply) {
                    let mut edits = Vec::new();
                    for (from, to) in &repoints_for_apply {
                        if let Some(span) = quoted_attr_span(&text, from) {
                            edits.push(MetaEdit {
                                range: span,
                                replacement: to.clone(),
                            });
                        }
                    }
                    ws.set_text(&doc_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// The corrected reference for `raw` as written in `doc`, or `None` to decline.
/// `RSC-007` / `opf.ncx.content_src_missing_resource`: a `<navPoint>`'s
/// `<content src>` names a file that is not at that path, but the container
/// still holds it under the same name.
///
/// **The NCX member of a family already closed at four other sites**, and it
/// shares [`repointed_reference`] with [`reference_wrong_path`] rather than
/// re-deriving the rule — one basename match, the fragment must already exist in
/// the chosen target, everything else declines. Sharing the decision is the
/// point: two copies of "which entry did it mean" would drift, and the guards are
/// the whole safety argument.
///
/// **Closed on 2026-08-12 and re-opened by the corpus on 2026-08-21, which is the
/// second time this has happened in this file.** `ncx_src_probe` measured all
/// seven findings on the 157-book shelf and every one pointed at a file simply
/// absent from the book — nothing to repair toward, so the rule was left alone.
/// At 385 books there are 46 findings across 5 books and **exactly one** has the
/// determinate shape: a Calibre book whose NCX says `OEBPS/Text/titlepage.xhtml`
/// while the file sits at the container root. The same reopening happened to
/// `opf.content_document.reference_missing_resource` on 2026-08-07.
///
/// `ConfirmNeeded`, matching its sibling: rewriting a navigation path is a
/// visible change to the book's table of contents.
fn ncx_src_wrong_path(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let mut by_ncx: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for m in &report.messages {
        if m.rule != Some("opf.ncx.content_src_missing_resource") {
            continue;
        }
        let (Some(ncx), Some(raw)) = (m.location.as_deref(), m.params.first()) else {
            continue;
        };
        by_ncx
            .entry(ncx.to_string())
            .or_default()
            .insert(raw.clone());
    }

    let mut fixes = Vec::new();
    for (ncx, raws) in by_ncx {
        let Some(text) = ws.get_text(&ncx) else {
            continue;
        };
        let names: Vec<String> = ws.names().cloned().collect();
        let mut repoints: Vec<(String, String)> = Vec::new();
        for raw in &raws {
            let Some(fixed) = repointed_reference(ws, &names, &ncx, raw) else {
                continue;
            };
            if quoted_attr_span(&text, raw).is_none() {
                continue; // not visible as an attribute value — go quiet
            }
            repoints.push((raw.clone(), fixed));
        }
        if repoints.is_empty() {
            continue;
        }

        let n = repoints.len();
        let preview: Vec<Change> = repoints
            .iter()
            .take(6)
            .map(|(from, to)| Change {
                path: ncx.clone(),
                note: format!("repoint {from} → {to}"),
            })
            .collect();
        let ncx_for_apply = ncx.clone();
        let repoints_for_apply = repoints.clone();

        fixes.push(ProposedFix {
            fix_id: "fix.ncx_src_wrong_path",
            addresses_id: "RSC-007".to_string(),
            addresses_rule: Some("opf.ncx.content_src_missing_resource"),
            addresses_severity: addressed_severity(
                report,
                "RSC-007",
                Some("opf.ncx.content_src_missing_resource"),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!(
                "Repoint {n} navigation target{} in {ncx}",
                if n == 1 { "" } else { "s" }
            ),
            rationale:
                "These navigation entries name a file the container still holds, by a path that \
                 no longer resolves — the book was restructured after its table of contents was \
                 written. Exactly one entry carries each name, so the target is not a guess, and \
                 where a fragment is present it already exists in that entry, so the entry \
                 resolves after the repair rather than dangling. Only the path is rewritten. A \
                 name matching nothing, or more than one entry, is left alone."
                    .to_string(),
            preview,
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&ncx_for_apply) {
                    let mut edits = Vec::new();
                    for (from, to) in &repoints_for_apply {
                        if let Some(span) = quoted_attr_span(&text, from) {
                            edits.push(MetaEdit {
                                range: span,
                                replacement: to.clone(),
                            });
                        }
                    }
                    ws.set_text(&ncx_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// `RSC-012` / `opf.content_document.dangling_fragment`: a link's `#fragment` is
/// not defined in the document the link resolves to, but **exactly one** entry in
/// the container does define it — the fragment did not die, it moved.
///
/// On the corpus this is an editor splitting a file at a page break: a footnote
/// link and its return link were left as bare `#frag`s pointing into the wrong
/// half. The repair writes the path in front of the fragment, relative to the
/// referring document, and touches nothing else.
///
/// **Third member of the family beside [`reference_wrong_path`] and
/// [`ncx_src_wrong_path`]**, sharing [`relative_path`] and the
/// whole-quoted-attribute discipline. It cannot share [`repointed_reference`]:
/// those two ask *which entry carries this basename*, this one asks *which entry
/// defines this id*. Same discipline — exactly one answer or decline.
///
/// **`params[1]` is evidence, never a needle.** It is the target resolved and
/// NFC-normalised, so it is not a string the referring document contains; the
/// document holds a relative href. `params[0]`, the fragment, is the findable
/// half, and the reference is located by its attribute value's fragment.
///
/// **The home may be the referring document itself** (2 of 22 on the shelf), and
/// then the repair is a bare `#fragment` rather than a path to the document's own
/// name — same-document is what a bare fragment means.
///
/// **Declines**, every one of them measured (`frag_spec.rs`, 474 books): several
/// entries define the id (71 findings / 8 books — which one it meant is a guess);
/// the id is nowhere in the book (109 / 19 — only "drop the fragment" is
/// available, and that loses the author's target); the home is outside the
/// spine (0 of 22 here, and written anyway — repointing at a document outside
/// the reading order trades this finding for `hyperlink_target_not_in_spine`,
/// and a file the manifest never declared cannot be in the spine either); the
/// reference is not visible as a whole quoted attribute value (0 of 22); **the
/// document the link names is not in the container** (added 2026-09-30, 0 of
/// 544 books). epubveri 0.19.0 started reporting a fragment into a document the
/// manifest declares and the container lacks, as epubcheck does. "The anchor
/// moved" was measured only on targets that exist; with the target gone, an id
/// defined once elsewhere — `note1`, `p1` — is a coincidence as often as a move,
/// and the book's real defect is the missing file, which RSC-001 already names.
/// One finding of that shape declines its fragment in that document entirely,
/// since the rewrite reaches every reference to the fragment.
fn fragment_wrong_path(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // referring document -> the fragments epubveri flagged in it
    let mut by_doc: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    // referring document -> the fragments whose link names a document the
    // container does not hold; declined whole, see the doc comment
    let mut target_absent: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let names: BTreeSet<&str> = ws.names().map(String::as_str).collect();
    for m in &report.messages {
        if m.rule != Some("opf.content_document.dangling_fragment") {
            continue;
        }
        let (Some(doc), Some(frag)) = (m.location.as_deref(), m.params.first()) else {
            continue;
        };
        if frag.is_empty() {
            continue;
        }
        // `params[1]` is read as evidence here, never searched for: it is the
        // resolved, NFC-normalised target, so a container name that is not NFC
        // fails this test and declines — the safe direction.
        if m.params.get(1).is_none_or(|t| !names.contains(t.as_str())) {
            target_absent
                .entry(doc.to_string())
                .or_default()
                .insert(frag.clone());
        }
        by_doc
            .entry(doc.to_string())
            .or_default()
            .insert(frag.clone());
    }
    if by_doc.is_empty() {
        return Vec::new();
    }

    let Some(opf_path) = opf_path(ws) else {
        return Vec::new();
    };
    let Some(opf) = ws.get_text(&opf_path) else {
        return Vec::new();
    };
    let in_spine = spine_paths(&opf, &dir_of(&opf_path));

    let mut fixes = Vec::new();
    for (doc, frags) in by_doc {
        let Some(text) = ws.get_text(&doc) else {
            continue;
        };
        let mut repoints: Vec<(String, String, String)> = Vec::new(); // (frag, from, to)
        for frag in &frags {
            if target_absent.get(&doc).is_some_and(|a| a.contains(frag)) {
                continue;
            }
            let Some(home) = sole_id_home(ws, frag) else {
                continue;
            };
            if !in_spine.contains(&nfc(&home)) {
                continue;
            }
            let replacement = if home == doc {
                format!("#{frag}")
            } else {
                let Some(rel) = relative_path(&doc, &home) else {
                    continue;
                };
                format!("{rel}#{frag}")
            };
            for from in references_to_fragment(&text, frag) {
                if from == replacement {
                    continue; // already says what we would write
                }
                repoints.push((frag.clone(), from, replacement.clone()));
            }
        }
        if repoints.is_empty() {
            continue;
        }

        let n = repoints.len();
        let preview: Vec<Change> = repoints
            .iter()
            .take(6)
            .map(|(_, from, to)| Change {
                path: doc.clone(),
                note: format!("repoint {from} → {to}"),
            })
            .collect();
        let doc_for_apply = doc.clone();
        let repoints_for_apply = repoints.clone();

        fixes.push(ProposedFix {
            fix_id: "fix.fragment_wrong_path",
            addresses_id: "RSC-012".to_string(),
            addresses_rule: Some("opf.content_document.dangling_fragment"),
            addresses_severity: addressed_severity(
                report,
                "RSC-012",
                Some("opf.content_document.dangling_fragment"),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!(
                "Repoint {n} moved fragment{} in {doc}",
                if n == 1 { "" } else { "s" }
            ),
            rationale:
                "These links name an anchor the book still contains, in a document other than the \
                 one the link points at — the file was split after it was written, and the anchor \
                 stayed on one side while the link stayed on the other. Exactly one document \
                 defines each anchor, so the target is not a guess; it is a manifest item and part \
                 of the reading order, so the repair cannot trade this defect for another. Only \
                 the path in front of the fragment is written, and where the anchor turns out to \
                 be in this very document the link becomes a plain same-document fragment. An \
                 anchor defined in several documents, or in none, is left alone."
                    .to_string(),
            preview,
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&doc_for_apply) {
                    let mut edits = Vec::new();
                    for (_, from, to) in &repoints_for_apply {
                        for span in quoted_attr_spans(&text, from) {
                            edits.push(MetaEdit {
                                range: span,
                                replacement: to.clone(),
                            });
                        }
                    }
                    ws.set_text(&doc_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// The container entry paths the spine puts in the reading order.
///
/// **This subsumes "is it a manifest item".** The set is built by resolving each
/// `<itemref idref>` through the manifest, so a path can only be in it if an
/// `<item>` declared it — a separate manifest check cannot fire and was deleted
/// rather than kept as decoration. Mutation-testing is what found it: removing
/// the manifest half of the condition broke no test, because no container entry
/// can be outside the manifest and inside the spine.
fn spine_paths(opf: &str, base: &str) -> BTreeSet<String> {
    let Some(doc) = parse_xml(opf) else {
        return BTreeSet::new();
    };
    let by_id: BTreeMap<String, String> = doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
        .filter_map(|n| {
            Some((
                n.attr_no_ns("id")?.to_string(),
                nfc(&resolve(base, n.attr_no_ns("href")?)),
            ))
        })
        .collect();
    spine_itemrefs(&doc)
        .iter()
        .filter_map(|n| n.attr_no_ns("idref"))
        .filter_map(|id| by_id.get(id).cloned())
        .collect()
}

/// The one container entry defining `frag` as an anchor, or `None` when several
/// do or none does.
///
/// Matches the same four spellings [`repointed_reference`] accepts — `id` and the
/// legacy `name`, either quoting — because those are the two attributes a
/// fragment can address in the documents this corpus holds.
fn sole_id_home(ws: &Workspace, frag: &str) -> Option<String> {
    let anchored = [
        format!("id=\"{frag}\""),
        format!("id='{frag}'"),
        format!("name=\"{frag}\""),
        format!("name='{frag}'"),
    ];
    let mut home = None;
    for name in ws.names() {
        if !is_markup_entry(name) {
            continue;
        }
        let Some(text) = ws.get_text(name) else {
            continue;
        };
        if anchored.iter().any(|a| text.contains(a.as_str())) {
            if home.is_some() {
                return None; // several documents define it — which one is a guess
            }
            home = Some(name.clone());
        }
    }
    home
}

/// Whether `name` is an entry this project will search for an anchor: a content
/// document or an SVG. Deliberately extension-based — the manifest's media type
/// is the authority elsewhere, but here a false negative only costs a decline.
fn is_markup_entry(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".xhtml", ".html", ".htm", ".xht", ".svg"]
        .iter()
        .any(|e| lower.ends_with(e))
}

/// Every whole quoted attribute value in `text` whose fragment is exactly
/// `frag`, deduplicated and in document order.
///
/// A value carrying `%` or a scheme is skipped: a percent-encoded path is not
/// ours to rewrite, and a fragment on an absolute URL is not this finding.
fn references_to_fragment(text: &str, frag: &str) -> Vec<String> {
    let suffix = format!("#{frag}");
    let mut out: Vec<String> = Vec::new();
    for quote in ['"', '\''] {
        let open = format!("={quote}");
        let mut from = 0usize;
        while let Some(at) = text[from..].find(open.as_str()) {
            let start = from + at + 2;
            let Some(end_rel) = text[start..].find(quote) else {
                break;
            };
            let value = &text[start..start + end_rel];
            from = start + end_rel;
            if value.ends_with(suffix.as_str())
                && !value.contains('%')
                && !value.contains(':')
                && !out.iter().any(|v| v == value)
            {
                out.push(value.to_string());
            }
        }
    }
    out
}

/// **Every** span where `value` is a whole quoted attribute value, not just the
/// first.
///
/// [`quoted_attr_span`] returns one span, which is right for its callers — they
/// rewrite a path that appears once. A moved fragment does not: the same
/// `#frag` is routinely linked from two places in one document, and rewriting
/// only the first would leave the second dangling and the finding standing.
fn quoted_attr_spans(text: &str, value: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    for quote in ['"', '\''] {
        let needle = format!("={quote}{value}{quote}");
        let mut from = 0usize;
        while let Some(at) = text[from..].find(needle.as_str()) {
            let start = from + at + 2;
            out.push(start..start + value.len());
            from = start + value.len();
        }
    }
    out.sort_by_key(|r| r.start);
    out
}

fn repointed_reference(ws: &Workspace, names: &[String], doc: &str, raw: &str) -> Option<String> {
    let (path, fragment) = match raw.split_once('#') {
        Some((p, f)) => (p, Some(f)),
        None => (raw, None),
    };
    if path.is_empty()
        || path.contains('%')
        || path.contains(':')
        || path.starts_with("www.")
        || path.chars().all(|c| c == 'X')
    {
        return None;
    }
    let base = path.rsplit('/').next()?;
    let mut matches = names.iter().filter(|n| n.rsplit('/').next() == Some(base));
    let target = matches.next()?;
    if matches.next().is_some() {
        return None; // several entries share the name — which one is a guess
    }
    // Clearing this finding by creating a dangling fragment is not a repair.
    if let Some(frag) = fragment.filter(|f| !f.is_empty()) {
        let text = ws.get_text(target)?;
        let anchored = [
            format!("id=\"{frag}\""),
            format!("id='{frag}'"),
            format!("name=\"{frag}\""),
            format!("name='{frag}'"),
        ];
        if !anchored.iter().any(|a| text.contains(a.as_str())) {
            return None;
        }
    }
    let rel = relative_path(doc, target)?;
    Some(match fragment {
        Some(f) => format!("{rel}#{f}"),
        None => rel,
    })
}

/// `target` expressed relative to the directory holding `from`, both being
/// container-absolute entry names.
fn relative_path(from: &str, target: &str) -> Option<String> {
    let from_dir: Vec<&str> = from.split('/').collect();
    let from_dir = &from_dir[..from_dir.len().checked_sub(1)?];
    let target_parts: Vec<&str> = target.split('/').collect();
    let shared = from_dir
        .iter()
        .zip(target_parts.iter())
        .take_while(|(a, b)| a == b)
        .count();
    let mut out: Vec<&str> = vec![".."; from_dir.len() - shared];
    out.extend_from_slice(&target_parts[shared..]);
    (!out.is_empty()).then(|| out.join("/"))
}

/// The span of `value` where it is a whole quoted attribute value (`="value"`),
/// so a reference is never rewritten from inside a longer string. `None` if it
/// does not appear that way.
fn quoted_attr_span(text: &str, value: &str) -> Option<Range<usize>> {
    for quote in ['"', '\''] {
        let needle = format!("={quote}{value}{quote}");
        if let Some(at) = text.find(needle.as_str()) {
            let start = at + 2; // past `=` and the opening quote
            return Some(start..start + value.len());
        }
    }
    None
}

/// `OPF-001` / `opf.package.unrecognized_version`: the `<package>` declares a
/// `version` that is neither `2.x` nor `3.x` — on the shelf, `1.0` on six books
/// from InDesign and Sigil.
///
/// **This is the one finding that hides all the others.** epubveri, like
/// epubcheck, chooses its checks by version and runs none for an unknown one,
/// so such a book reports `OPF-001` and nothing else: "one error" means "never
/// checked". The repair writes `version="2.0"`, and the next validation is the
/// book's first. What it finds was always there, which is why [`crate::repair`]
/// accepts it as revealed rather than reverting this fix (Baris, 2026-09-30).
///
/// **Why 2.0 is not a guess.** The package is in the 2007 OPF namespace, which
/// only EPUB 2 and EPUB 3 use (OEB 1.x had its own); EPUB 3 requires a
/// navigation document and the manifest declares none, while it does declare an
/// NCX. Only 2.0 is consistent with the book's own structure.
///
/// **Declines:** a package outside the 2007 namespace (an OEB 1.x package is a
/// different format, and epubcheck's own fixture for one expects exactly this
/// finding and nothing else); a manifest item with the `nav` property, or no NCX
/// item (then 3.0 is possible, or neither fits, and the version is a choice); a
/// `version` in the file that is not the one reported.
///
/// Measured (`v1_probe.rs`, 544 books, epubveri 0.19.1): six books, all six
/// proposed. After this fix and a second run, four are valid; two keep an empty
/// identifier that only an editor can fill.
fn package_version(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let mut targets: BTreeMap<String, String> = BTreeMap::new();
    for m in &report.messages {
        if m.rule != Some("opf.package.unrecognized_version") {
            continue;
        }
        let (Some(opf), Some(v)) = (m.location.as_deref(), m.params.first()) else {
            continue;
        };
        targets.insert(opf.to_string(), v.clone());
    }

    let mut fixes = Vec::new();
    for (opf, declared) in targets {
        let Some(text) = ws.get_text(&opf) else {
            continue;
        };
        if plan_version_edit(&text, &declared).is_none() {
            continue;
        }
        let declared_for_apply = declared.clone();
        let opf_for_apply = opf.clone();

        fixes.push(ProposedFix {
            fix_id: "fix.package_version",
            addresses_id: "OPF-001".to_string(),
            addresses_rule: Some("opf.package.unrecognized_version"),
            addresses_severity: addressed_severity(
                report,
                "OPF-001",
                Some("opf.package.unrecognized_version"),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!(
                "Set the package version from \"{declared}\" to \"2.0\" in {opf} \
                 (the book will be checked for the first time)"
            ),
            rationale: format!(
                "\"{declared}\" is not an EPUB version, so no validator has ever checked this book: \
                 epubveri and epubcheck both stop at this one finding. The package uses the EPUB \
                 namespace and declares an NCX and no navigation document, which only EPUB 2.0 \
                 is consistent with. After this change the book is checked for the first time, \
                 and it may show defects that were always in it. Run epubsana again on the \
                 output to repair the ones it can; the rest are for an editor."
            ),
            preview: vec![Change {
                path: opf.clone(),
                note: format!("version=\"{declared}\" → version=\"2.0\""),
            }],
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&opf_for_apply)
                    && let Some(edit) = plan_version_edit(&text, &declared_for_apply)
                {
                    ws.set_text(&opf_for_apply, apply_edits(&text, vec![edit]));
                }
            }),
        });
    }
    fixes
}

/// The edit that sets `version="2.0"` on this package, or `None` (decline) when
/// the package is not unambiguously EPUB 2 — see [`package_version`]. Computed
/// again at apply time, because an earlier fix may have moved the bytes.
fn plan_version_edit(text: &str, declared: &str) -> Option<MetaEdit> {
    const OPF_NS: &str = "http://www.idpf.org/2007/opf";
    let doc = parse_xml(text)?;
    let pkg = doc.root_element();
    if pkg.tag_name().name() != "package" || pkg.tag_name().namespace() != Some(OPF_NS) {
        return None; // not a 2007 package — OEB 1.x is a different format
    }
    let attr = pkg
        .attributes()
        .find(|a| a.namespace().is_none() && a.name() == "version")?;
    if attr.value() != declared {
        return None; // the file is not what was reported
    }
    let items: Vec<_> = pkg
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "manifest")
        .flat_map(|m| m.children())
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
        .collect();
    let has_ncx = items
        .iter()
        .any(|i| i.attr_no_ns("media-type") == Some("application/x-dtbncx+xml"));
    let has_nav = items.iter().any(|i| {
        i.attr_no_ns("properties")
            .is_some_and(|p| p.split_ascii_whitespace().any(|t| t == "nav"))
    });
    if !has_ncx || has_nav {
        return None; // not unambiguously EPUB 2
    }
    let range = attr.range();
    let quote = text[range.clone()]
        .chars()
        .rev()
        .find(|c| *c == '"' || *c == '\'')
        .unwrap_or('"');
    Some(MetaEdit {
        range,
        replacement: format!("version={quote}2.0{quote}"),
    })
}

/// `OPF-030` / `RSC-005`: the package declares which identifier is canonical and
/// that declaration lands on nothing usable — either no `<dc:identifier>` carries
/// the named id (`opf.package.unique_identifier_unresolved`), or the one that
/// does is empty (`opf.package.opf_identifier_not_empty`). Two rules, one defect
/// at two stages; on the shelf they hit disjoint sets of five books each.
///
/// **Nothing is invented.** The value is already in the book, written by its
/// producer; the id is already in the book, written in `unique-identifier`. The
/// repair only attaches the one to the other — the same principle as
/// [`empty_titles`], which moves a TOC label the author already wrote.
///
/// **Why not the alternatives.** Copying a sibling's value *into* the empty
/// element would leave two identifiers asserting the same string; repointing
/// `unique-identifier` elsewhere would be choosing which of the book's identities
/// is canonical. Moving the declared id onto the sole real identifier does
/// neither.
///
/// **It carries the NCX with it, in the same proposal.** Making the package
/// identifier resolvable is what first lets epubveri compare the NCX's `dtb:uid`
/// against it — so on three shelf books the repair *unmasked* a pre-existing
/// mismatch and produced `NCX-001` where there had been none. A whole-shelf audit
/// caught that; no unit test could have, because the edit was correct and the
/// *book* ended up worse. So the `dtb:uid` is synced to the same value in the
/// same edit, on the pattern [`manifest_dangling_items`] already sets: approving
/// half of this would leave a finding epubsana created itself.
///
/// **It declines on 7 of the 10 shelf books**, and that is the point of it: four
/// carry both a UUID and an ISBN with no `id` on either, where which is canonical
/// is an editorial decision (the attribute's *name* hints, and hints are not
/// evidence); two carry no `<dc:identifier>` at all, where the repair would have
/// to generate one.
fn package_identifier(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let mut files: BTreeMap<String, &'static str> = BTreeMap::new();
    for m in &report.messages {
        let stage = match m.rule {
            Some("opf.package.unique_identifier_unresolved") => "OPF-030",
            Some("opf.package.opf_identifier_not_empty") => "RSC-005",
            _ => continue,
        };
        if let Some(f) = m.location.as_deref() {
            files.insert(f.to_string(), stage);
        }
    }

    let mut fixes = Vec::new();
    for (file, id_code) in files {
        let Some(text) = ws.get_text(&file) else {
            continue;
        };
        let Some(plan) = plan_package_identifier(&text, ws) else {
            continue;
        };
        let note = match plan.drop_empty {
            Some(_) => format!(
                "give id=\"{}\" to the identifier holding {:?}, and drop the empty one",
                plan.uid, plan.value
            ),
            None => format!(
                "give id=\"{}\" to the identifier holding {:?}",
                plan.uid, plan.value
            ),
        };
        let rule = if id_code == "OPF-030" {
            "opf.package.unique_identifier_unresolved"
        } else {
            "opf.package.opf_identifier_not_empty"
        };

        let file_for_apply = file.clone();
        fixes.push(ProposedFix {
            fix_id: "fix.package_identifier",
            addresses_id: id_code.to_string(),
            addresses_rule: Some(rule),
            addresses_severity: addressed_severity(report, id_code, Some(rule)),
            tier: Tier::ConfirmNeeded,
            title: format!("Point the package's unique-identifier at a real identifier in {file}"),
            rationale:
                "The package says which identifier is canonical, and that declaration lands on \
                 nothing a reading system can use — either no dc:identifier carries the named id, \
                 or the one that does is empty. The book holds exactly one identifier that could \
                 be meant, so the declared id is attached to it and, where an empty element is \
                 left over, that element is dropped. Nothing is invented: the value was already \
                 in the book and the id was already in the package. Where a book carries two \
                 candidates — a UUID and an ISBN, say — which is canonical is an editorial \
                 decision and this declines."
                    .to_string(),
            preview: {
                let mut p = vec![Change {
                    path: file.clone(),
                    note,
                }];
                p.extend(plan.ncx.iter().map(|(ncx, _)| Change {
                    path: ncx.clone(),
                    note: format!("sync dtb:uid to {:?} so the NCX still agrees", plan.value),
                }));
                p
            },
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&file_for_apply)
                    && let Some(plan) = plan_package_identifier(&text, ws)
                {
                    let mut edits = vec![MetaEdit {
                        range: plan.insert_at..plan.insert_at,
                        replacement: format!(" id=\"{}\"", plan.uid),
                    }];
                    if let Some(drop) = plan.drop_empty {
                        edits.push(MetaEdit {
                            range: drop,
                            replacement: String::new(),
                        });
                    }
                    ws.set_text(&file_for_apply, apply_edits(&text, edits));
                    for (ncx, edit) in plan.ncx {
                        if let Some(ncx_text) = ws.get_text(&ncx) {
                            ws.set_text(&ncx, apply_edits(&ncx_text, vec![edit]));
                        }
                    }
                }
            }),
        });
    }
    fixes
}

/// Where to attach the declared id, which empty element (if any) to drop, and
/// the NCX edits that must travel with it.
struct IdentifierPlan {
    uid: String,
    value: String,
    /// Byte offset just past the target element's name, where ` id="…"` goes.
    insert_at: usize,
    drop_empty: Option<Range<usize>>,
    /// `dtb:uid` syncs, by NCX path. Empty when the book has no NCX or it
    /// already agrees.
    ncx: Vec<(String, MetaEdit)>,
}

/// The `dtb:uid` edits needed so every NCX in the container agrees with `value`.
///
/// Read [`package_identifier`] for why this is not a separate fix: the package
/// repair is what makes the comparison possible at all, so leaving the NCX behind
/// trades one finding for another.
fn ncx_uid_syncs(ws: &Workspace, value: &str) -> Vec<(String, MetaEdit)> {
    let mut out = Vec::new();
    for name in ws.names().cloned().collect::<Vec<_>>() {
        if !name.to_ascii_lowercase().ends_with(".ncx") {
            continue;
        }
        let Some(text) = ws.get_text(&name) else {
            continue;
        };
        let Some((range, old)) = find_dtb_uid_meta(&text) else {
            continue;
        };
        if trim_xml(&old) == value {
            continue;
        }
        let Some(new_element) = set_content_attr(&text[range.clone()], value) else {
            continue;
        };
        out.push((
            name,
            MetaEdit {
                range,
                replacement: new_element,
            },
        ));
    }
    out
}

/// `None` (decline) unless the package names a `unique-identifier` and the book
/// holds **exactly one** `<dc:identifier>` that is a candidate for it: no `id` of
/// its own, and a non-empty value.
fn plan_package_identifier(opf: &str, ws: &Workspace) -> Option<IdentifierPlan> {
    let doc = parse_xml(opf)?;
    let package = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "package")?;
    // The repair writes this value as an `id`, so it must be one: an NCName,
    // exactly as written. epubveri compares `unique-identifier` untrimmed
    // against a trimmed `id`, so a padded value names nothing whatever we
    // write, and one carrying a no-break space would resolve only through an
    // `id` that is itself RSC-005. Either way the trade is not a repair.
    let uid = package.attr_no_ns("unique-identifier")?.to_string();
    if !is_ncname(&uid) {
        return None;
    }
    let metadata = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "metadata")?;
    let identifiers: Vec<_> = metadata
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "identifier")
        .collect();

    let text_of = |n: &roxmltree::Node| -> String {
        n.descendants()
            .filter(|t| t.is_text())
            .filter_map(|t| t.text())
            .collect::<String>()
            .trim_matches(is_xml_space)
            .to_string()
    };

    // The element the declaration currently lands on, if any.
    let declared = identifiers
        .iter()
        .find(|n| n.attr_no_ns("id").map(trim_xml) == Some(uid.as_str()));
    let drop_empty = match declared {
        // Already resolved and non-empty: nothing to do (or a stale finding).
        Some(n) if !text_of(n).is_empty() => return None,
        Some(n) => Some(with_leading_whitespace(opf, n.range())),
        None => None,
    };

    // Candidates: no id of their own, a real value, and not the empty element.
    let mut candidates = identifiers
        .iter()
        .filter(|n| n.attr_no_ns("id").is_none() && !text_of(n).is_empty());
    let target = candidates.next()?;
    if candidates.next().is_some() {
        return None; // which identity is canonical is not ours to choose
    }

    let value = text_of(target);
    let ncx = ncx_uid_syncs(ws, &value);
    Some(IdentifierPlan {
        uid,
        value,
        insert_at: element_name_end(opf, target.range().start)?,
        drop_empty,
        ncx,
    })
}

/// The byte offset just past an element's name in its start tag, where a new
/// attribute can be inserted. `<dc:identifier …` → the offset after `identifier`.
fn element_name_end(text: &str, tag_start: usize) -> Option<usize> {
    let rest = text.get(tag_start..)?;
    let mut it = rest.char_indices();
    if it.next()?.1 != '<' {
        return None;
    }
    for (i, c) in it {
        if !(c.is_alphanumeric() || matches!(c, ':' | '-' | '_' | '.')) {
            return Some(tag_start + i);
        }
    }
    None
}

/// `RSC-005` / `htm.epub2_dom.nested_anchor` (EPUB 2) and
/// `opf.content_document.no_interactive_in_a__a` (EPUB 3): an `<a>` containing
/// another `<a>`, which XHTML forbids. On the shelf every case is one shape — a footnote
/// reference whose **outer** anchor carries no `href`:
///
/// ```text
/// <a id="bookmark1"><sup><a href="#footnote1">1</a></sup></a>
/// ```
///
/// The outer element is not a link; it is an **anchor target**, the legacy way of
/// naming a position from before every element could carry an `id`. So the repair
/// is to unwrap it and move the `id` to its single element child — `#bookmark1`
/// still resolves, to an element at the same place in the same rendered line, and
/// nothing is deleted but a wrapper that held no information of its own.
///
/// Declines when the outer anchor has an `href` (it is then a real link, and
/// which of two nested links to keep is not ours to decide), when it carries any
/// attribute besides `id` (they would be lost, and re-attaching them to a
/// different element asserts they apply to it), when the child already has an
/// `id`, or when the anchor wraps more than that one child.
///
/// The EPUB 3 rule is a Schematron pattern that also reports an `<a>` inside a
/// `<button>`. That shape is never edited: the planner only looks at an `<a>`
/// that contains another `<a>`, so a document whose only finding is the button
/// one gets no proposal.
fn nested_anchors(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let docs: BTreeMap<&str, &'static str> = report
        .messages
        .iter()
        .filter_map(|m| {
            let rule = NESTED_ANCHOR_RULES
                .into_iter()
                .find(|r| m.rule == Some(*r))?;
            Some((m.location.as_deref()?, rule))
        })
        .collect();

    let mut fixes = Vec::new();
    for (doc, rule) in docs {
        let Some(text) = ws.get_text(doc) else {
            continue;
        };
        let Some(edits) = plan_nested_anchor_unwraps(&text) else {
            continue;
        };
        let n = edits.len();

        let doc_for_apply = doc.to_string();
        fixes.push(ProposedFix {
            fix_id: "fix.nested_anchor",
            addresses_id: "RSC-005".to_string(),
            addresses_rule: Some(rule),
            addresses_severity: addressed_severity(report, "RSC-005", Some(rule)),
            tier: Tier::ConfirmNeeded,
            title: format!(
                "Unwrap {n} anchor target{} wrapped around a link in {doc}",
                if n == 1 { "" } else { "s" }
            ),
            rationale:
                "An <a> cannot contain another <a>. Here the outer one carries no href — it is \
                 not a link but an anchor target, the legacy way of naming a position before \
                 every element could hold an id. It is unwrapped and its id moves to its single \
                 child, so the fragment still resolves, to an element in the same place on the \
                 page. An outer anchor that is a real link, or that carries anything besides an \
                 id, is left alone."
                    .to_string(),
            preview: vec![Change {
                path: doc.to_string(),
                note: format!("unwrap {n} <a id=\"…\"> wrapper(s), moving the id to the child"),
            }],
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&doc_for_apply)
                    && let Some(edits) = plan_nested_anchor_unwraps(&text)
                {
                    ws.set_text(&doc_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// The two rules [`nested_anchors`] repairs: EPUB 2's, then EPUB 3's.
const NESTED_ANCHOR_RULES: [&str; 2] = [
    "htm.epub2_dom.nested_anchor",
    "opf.content_document.no_interactive_in_a__a",
];

/// Replace each qualifying outer `<a>` with its child, `id` moved across.
/// `None` (decline) if the document won't parse or nothing qualifies.
fn plan_nested_anchor_unwraps(text: &str) -> Option<Vec<MetaEdit>> {
    let prepared = prepare_content_doc(text);
    let doc = prepared.parse()?;
    let mut edits = Vec::new();

    for outer in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "a")
    {
        // Only anchors that actually contain another anchor are in scope.
        if !outer
            .descendants()
            .skip(1) // `descendants()` yields the node itself first
            .any(|d| d.is_element() && d.tag_name().name() == "a")
        {
            continue;
        }
        // A link, not a target: not ours to unwrap. And `id` must be the only
        // attribute, or unwrapping loses something.
        let mut attrs = outer.attributes();
        let Some(id_attr) = attrs.next().filter(|a| a.name() == "id") else {
            continue;
        };
        if attrs.next().is_some() {
            continue;
        }
        // Exactly one element child, and nothing else but whitespace.
        let mut child = None;
        let mut extra = false;
        for c in outer.children() {
            if c.is_element() {
                if child.is_some() {
                    extra = true;
                }
                child = Some(c);
            } else if c.is_text() && !epubveri::xmlext::is_xml_blank(c.text().unwrap_or("")) {
                // A NO-BREAK SPACE beside the inner anchor is *rendered* — the
                // author typed it — so unwrapping would delete a space a reader
                // can see. This is not the parity argument the three metadata
                // sites make; it is the plainer one that `trim()` swallows
                // content in a content document.
                extra = true;
            }
        }
        let (Some(child), false) = (child, extra) else {
            continue;
        };
        if child.attribute("id").is_some() {
            continue;
        }

        let outer_span = prepared.unshift(outer.range());
        let child_span = prepared.unshift(child.range());
        let child_src = text.get(child_span.clone())?;
        let insert_at = element_name_end(child_src, 0)?;
        let mut replacement = String::with_capacity(child_src.len() + 16);
        replacement.push_str(&child_src[..insert_at]);
        replacement.push_str(&format!(" id=\"{}\"", id_attr.value()));
        replacement.push_str(&child_src[insert_at..]);
        edits.push(MetaEdit {
            range: outer_span,
            replacement,
        });
    }
    (!edits.is_empty()).then_some(edits)
}

/// [`empty_dc_date`]'s rule (`OPF-054`).
const DC_DATE_INVALID: &str = "opf.metadata.date_invalid";

/// `OPF-054`: a `<dc:date>` that holds no date at all. Drop the element.
///
/// **Dispatches on the bare `id`** — this site has no `rule` and needs none: it
/// says one thing, and the finding is only a trigger. We re-find the element in
/// the package document ourselves, the same re-locate-by-predicate strategy the
/// other structural fixers use, so no `params` are required either.
///
/// **The id is narrower than it looks, and the trigger is wider.** epubveri runs
/// one check (`is_valid_dc_date`) and splits by version: `OPF-054`/Error on EPUB
/// 2, `OPF-053`/**Warning** on EPUB 3 — so this only ever moves the validity
/// line on EPUB 2, and the scope comes from the detector rather than from a
/// version test here. The check is *not* "is it empty" but "is it a valid W3C-DTF
/// date", which reports an empty value and a malformed one under the same id and
/// the same message text.
///
/// That distinction is this fixer's whole content, because the two need opposite
/// treatment. An empty element states nothing and `dc:date` is optional in EPUB 2
/// (only `title`, `identifier` and `language` are required), so dropping it loses
/// nothing. A malformed but non-empty value — `2022-09-08)`, `March 2019` — is a
/// real authored date: dropping it destroys information the book has, and
/// repairing it means deciding which characters are stray, or parsing natural
/// language. **Every non-empty value is declined**, and the finding survives the
/// repair. Filling an empty one from a catalogue is not on the table either: the
/// date is not in the container, so writing one would be asserting a fact about
/// the world (see `docs/FIXERS.md`).
///
/// `ConfirmNeeded`: it deletes authored markup, and an empty `<dc:date>` is a
/// statement that a date was *meant* to be here.
fn empty_dc_date(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let files: BTreeSet<&str> = report
        .messages
        .iter()
        .filter(|m| m.rule == Some(DC_DATE_INVALID))
        .filter_map(|m| m.location.as_deref())
        .collect();

    let mut fixes = Vec::new();
    for file in files {
        let Some(text) = ws.get_text(file) else {
            continue;
        };
        let Some(edits) = compute_empty_dc_date_edits(&text) else {
            continue;
        };
        let n = edits.len();

        let file_for_apply = file.to_string();
        fixes.push(ProposedFix {
            fix_id: "fix.empty_dc_date",
            addresses_id: "OPF-054".to_string(),
            addresses_rule: Some(DC_DATE_INVALID),
            addresses_severity: addressed_severity(report, "OPF-054", Some(DC_DATE_INVALID)),
            tier: Tier::ConfirmNeeded,
            title: format!("Drop {n} empty <dc:date> element(s) in {file}"),
            rationale: "A <dc:date> with no content states no date: there is nothing in it to \
                 lose, and dc:date is optional, so an absent one is valid. Only elements that are \
                 empty or whitespace-only are dropped — a malformed but non-empty date carries a \
                 real authored value and is left exactly as it is, finding and all."
                .to_string(),
            preview: vec![Change {
                path: file.to_string(),
                note: format!("drop {n} empty <dc:date> element(s)"),
            }],
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&file_for_apply)
                    && let Some(edits) = compute_empty_dc_date_edits(&text)
                {
                    ws.set_text(&file_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// Edits dropping every empty `<dc:date>`, with the whitespace that preceded it.
/// `None` (decline) if the package document won't parse or no date is empty.
///
/// `<metadata>`'s children named `date` are the candidates, matched exactly as
/// epubveri matches them, so the two never disagree about which element a finding
/// is about.
fn compute_empty_dc_date_edits(opf: &str) -> Option<Vec<MetaEdit>> {
    let doc = parse_xml(opf)?;
    let metadata = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "metadata")?;
    // An `id` a `<meta refines="#…">` targets: dropping its element would orphan
    // the refinement, trading this finding for another.
    let refined: BTreeSet<&str> = doc
        .descendants()
        .filter(|n| n.is_element())
        .filter_map(|n| n.attribute("refines"))
        .filter_map(|r| r.strip_prefix('#'))
        .collect();

    let mut edits = Vec::new();
    for n in metadata
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "date")
    {
        let text: String = n
            .descendants()
            .filter(|t| t.is_text())
            .filter_map(|t| t.text())
            .collect();
        if !epubveri::xmlext::is_xml_blank(&text) {
            continue; // a real date, however malformed — never ours to delete
        }
        if n.attribute("id").is_some_and(|id| refined.contains(id)) {
            continue;
        }
        edits.push(MetaEdit {
            range: with_leading_whitespace(opf, n.range()),
            replacement: String::new(),
        });
    }
    (!edits.is_empty()).then_some(edits)
}

/// `OPF-072` / `opf.metadata.empty_element` (EPUB 2) and `RSC-005` /
/// `opf.package.dc_value_not_empty` (EPUB 3): a Dublin Core element in
/// `<metadata>` with no content. The sibling of [`empty_dc_date`], generalised to
/// the rest of the DC set, and safe for the identical reason: an empty element
/// states nothing, so there is no value in it to lose.
///
/// **One fixer for both rules**, because the defect and the repair are the same
/// and only epubveri's version split differs. The rule reported for the file
/// picks the set: on EPUB 2 `dc:date` is left to [`empty_dc_date`] (its
/// `OPF-054` fires there too); on EPUB 3 nothing else drops an empty date, so
/// this does. The required three are never touched on either: deleting one
/// would trade "it is empty" for "it is missing".
///
/// **On EPUB 3 it drops only what was reported.** The findings name the element
/// in `params[0]`; if this fixer would drop more of a name than epubveri
/// reported in the file, the two disagree about what is empty and it declines.
/// It cannot fire while the predicates agree; it is there for the day one moves,
/// since a file-dispatched fixer otherwise deletes what nobody reported.
///
/// `ConfirmNeeded`, matching its sibling: the edit is a deletion, however empty
/// the thing deleted.
fn empty_metadata_element(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // file -> (the rule reported there, how often each element name was reported)
    let mut by_file: BTreeMap<&str, (DcEmptyRule, BTreeMap<&str, usize>)> = BTreeMap::new();
    for m in &report.messages {
        let rule = match m.rule {
            Some("opf.metadata.empty_element") => DcEmptyRule::Epub2,
            Some("opf.package.dc_value_not_empty") => DcEmptyRule::Epub3,
            _ => continue,
        };
        let Some(file) = m.location.as_deref() else {
            continue;
        };
        let (_, names) = by_file
            .entry(file)
            .or_insert_with(|| (rule, BTreeMap::new()));
        if let Some(name) = m.params.first() {
            *names.entry(name.as_str()).or_default() += 1;
        }
    }

    let mut fixes = Vec::new();
    for (file, (rule, reported)) in by_file {
        let Some(text) = ws.get_text(file) else {
            continue;
        };
        let Some(drops) = empty_metadata_drops(&text, rule.kept()) else {
            continue;
        };
        if rule == DcEmptyRule::Epub3 && !all_reported(&drops, &reported) {
            continue;
        }
        let n = drops.len();
        let (id, rule_key) = rule.addresses();

        let file_for_apply = file.to_string();
        fixes.push(ProposedFix {
            fix_id: "fix.empty_metadata_element",
            addresses_id: id.to_string(),
            addresses_rule: Some(rule_key),
            addresses_severity: addressed_severity(report, id, Some(rule_key)),
            tier: Tier::ConfirmNeeded,
            title: format!("Drop {n} empty optional metadata element(s) in {file}"),
            rationale:
                "An empty Dublin Core element states nothing — there is no value in it to lose \
                 — and every element this can reach is optional, so its absence is valid. The \
                 required three (dc:title, dc:identifier, dc:language) are never touched, and an \
                 element a <meta refines=\"#id\"> points at is left alone so the refinement is \
                 not orphaned."
                    .to_string(),
            preview: vec![Change {
                path: file.to_string(),
                note: format!("drop {n} empty optional <dc:*> element(s)"),
            }],
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&file_for_apply)
                    && let Some(drops) = empty_metadata_drops(&text, rule.kept())
                {
                    let edits = drops.into_iter().map(|(_, e)| e).collect();
                    ws.set_text(&file_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// Which of epubveri's two empty-DC rules a package document drew.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DcEmptyRule {
    /// `OPF-072` / `opf.metadata.empty_element`, usage.
    Epub2,
    /// `RSC-005` / `opf.package.dc_value_not_empty`, error.
    Epub3,
}

impl DcEmptyRule {
    fn addresses(self) -> (&'static str, &'static str) {
        match self {
            DcEmptyRule::Epub2 => ("OPF-072", "opf.metadata.empty_element"),
            DcEmptyRule::Epub3 => ("RSC-005", "opf.package.dc_value_not_empty"),
        }
    }

    /// The local names never dropped under this rule.
    fn kept(self) -> &'static [&'static str] {
        match self {
            DcEmptyRule::Epub2 => &NEVER_DROPPED_METADATA,
            DcEmptyRule::Epub3 => &REQUIRED_METADATA,
        }
    }
}

/// Whether every element in `drops` was reported: per qualified name, no more
/// drops than findings.
fn all_reported(drops: &[(String, MetaEdit)], reported: &BTreeMap<&str, usize>) -> bool {
    let mut ours: BTreeMap<&str, usize> = BTreeMap::new();
    for (name, _) in drops {
        *ours.entry(name.as_str()).or_default() += 1;
    }
    ours.iter()
        .all(|(name, n)| reported.get(name).is_some_and(|r| r >= n))
}

/// `RSC-007` / `css.font_face.missing_target`: a `@font-face` rule sources a font
/// file the publication does not contain.
///
/// Deletes the whole rule. The font does not load today and cannot — the file is
/// absent — so anything using that family already falls back to a substitute,
/// and removing a rule that never applied changes nothing a reader sees.
///
/// **Declines a rule holding more than one `url(`**: a second source may be
/// present and working, and choosing which line to cut would be editing CSS
/// rather than deleting a dead rule. Every affected rule on the shelf holds
/// exactly one, which is what makes the whole-rule deletion determinate.
///
/// styloria finds the rules and the urls in them; epubveri's `params[0]` says
/// which url is missing. styloria locates, it never decides, and this does not
/// open the rest of the `css.*` family, which is open-ended in a way this
/// member is not. A stylesheet that does not decode losslessly is declined,
/// since writing it back would put U+FFFD where its undecodable bytes were.
fn font_face_missing_target(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // file -> the urls reported missing in it
    let mut by_file: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for m in &report.messages {
        if m.rule != Some("css.font_face.missing_target") {
            continue;
        }
        let (Some(file), Some(url)) = (m.location.as_deref(), m.params.first()) else {
            continue;
        };
        if is_special_scheme_without_slashes(url) {
            continue;
        }
        by_file
            .entry(file.to_string())
            .or_default()
            .insert(url.clone());
    }

    let mut fixes = Vec::new();
    for (file, urls) in by_file {
        if !ws.text_round_trips(&file) {
            continue;
        }
        let Some(text) = ws.get_text(&file) else {
            continue;
        };
        let Some(edits) = plan_font_face_file(&file, &text, &urls) else {
            continue;
        };
        let n = edits.len();

        let file_for_apply = file.clone();
        let urls_for_apply = urls.clone();
        fixes.push(ProposedFix {
            fix_id: "fix.font_face_missing_target",
            addresses_id: "RSC-007".to_string(),
            addresses_rule: Some("css.font_face.missing_target"),
            addresses_severity: addressed_severity(
                report,
                "RSC-007",
                Some("css.font_face.missing_target"),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!(
                "Drop {n} @font-face rule{} sourcing a missing font in {file}",
                if n == 1 { "" } else { "s" }
            ),
            rationale:
                "The font file is not in the book, so the rule cannot load anything and never \
                 has: text using that family already falls back to whatever the reading system \
                 substitutes, and deleting a rule that never applied changes nothing a reader \
                 sees. A rule holding more than one url() is left alone — a second source may be \
                 present and working, and choosing between them would be editing the stylesheet \
                 rather than removing a dead declaration."
                    .to_string(),
            preview: vec![Change {
                path: file.clone(),
                note: format!(
                    "drop {n} @font-face rule(s): {}",
                    urls.iter().cloned().collect::<Vec<_>>().join(", ")
                ),
            }],
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&file_for_apply)
                    && let Some(edits) =
                        plan_font_face_file(&file_for_apply, &text, &urls_for_apply)
                {
                    ws.set_text(&file_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// The `@font-face` deletions in `file`: the whole text when it is a
/// stylesheet, each inline `<style>` when it is a markup document.
fn plan_font_face_file(file: &str, text: &str, urls: &BTreeSet<String>) -> Option<Vec<MetaEdit>> {
    if !is_markup_entry(file) {
        return plan_font_face_drops(text, urls);
    }
    let mut edits = Vec::new();
    for at in inline_style_ranges(text) {
        for e in plan_font_face_drops(&text[at.clone()], urls).unwrap_or_default() {
            edits.push(MetaEdit {
                range: e.range.start + at.start..e.range.end + at.start,
                replacement: e.replacement,
            });
        }
    }
    (!edits.is_empty()).then_some(edits)
}

/// The byte ranges of the CSS text of each `<style>` element in a markup
/// document, where that text is the bytes as written: the element's only
/// child is one text node holding no `&` and no `<`. A `<style>` with an
/// entity, a CDATA section or a comment in it is skipped, since a span in the
/// text it holds would not be a span in the file.
fn inline_style_ranges(text: &str) -> Vec<Range<usize>> {
    let prepared = prepare_content_doc(text);
    let Some(doc) = prepared.parse() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for style in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "style")
    {
        let mut children = style.children();
        let (Some(only), None) = (children.next(), children.next()) else {
            continue;
        };
        if !only.is_text() {
            continue;
        }
        let range = prepared.unshift(only.range());
        if text
            .get(range.clone())
            .is_some_and(|raw| !raw.contains(['&', '<']))
        {
            out.push(range);
        }
    }
    out
}

/// The `@font-face` rules to delete, at any depth: those whose only url
/// names one of `urls`. `None` (decline) when nothing is deletable.
///
/// A rule whose block is never closed, or holds a nested rule, is left
/// alone: a stylesheet shaped that way is not one to rewrite.
fn plan_font_face_drops(css: &str, urls: &BTreeSet<String>) -> Option<Vec<MetaEdit>> {
    let (sheet, _) = styloria::parse_stylesheet(css);
    let mut edits: Vec<MetaEdit> = Vec::new();
    let mut stack: Vec<&styloria::Spanned<styloria::Rule<'_>>> = sheet.rules.iter().collect();
    while let Some(rule) = stack.pop() {
        let styloria::Rule::At(at) = &rule.node else {
            push_nested_rules(&rule.node, &mut stack);
            continue;
        };
        if !at.name.eq_ignore_ascii_case("font-face") {
            push_nested_rules(&rule.node, &mut stack);
            continue;
        }
        let Some(block) = &at.block else {
            continue;
        };
        let span = rule.span;
        if !block.closed
            || block
                .node
                .iter()
                .any(|i| matches!(i, styloria::BlockItem::Rule(_)))
        {
            continue;
        }
        // Exactly one source, and it is one epubveri reported missing.
        let refs = styloria::block_url_references(&block.node);
        let [only] = refs.as_slice() else {
            continue;
        };
        if !font_face_url(only).is_some_and(|u| urls.contains(u)) {
            continue;
        }
        edits.push(MetaEdit {
            range: with_leading_whitespace(css, span.start..span.end),
            replacement: String::new(),
        });
    }
    (!edits.is_empty()).then_some(edits)
}

/// The url of `r` in the form epubveri's `params[0]` carries, to be compared
/// by equality: a substring match took `url(myfont.ttf)` for a missing
/// `font.ttf`. styloria resolves escapes as epubveri does. `None` for a
/// `<bad-url-token>`: it refers to nothing, and since epubveri 0.41.0 it is
/// never reported missing, so a rule whose source it is was not the finding.
fn font_face_url<'a>(r: &'a styloria::UrlReference<'_>) -> Option<&'a str> {
    (r.form != styloria::UrlForm::BadUrl).then_some(&*r.url)
}

/// The rules directly inside `rule`'s block, pushed for a depth-first walk.
fn push_nested_rules<'s, 'a>(
    rule: &'s styloria::Rule<'a>,
    stack: &mut Vec<&'s styloria::Spanned<styloria::Rule<'a>>>,
) {
    if let Some(block) = rule.block() {
        stack.extend(block.node.iter().filter_map(|i| match i {
            styloria::BlockItem::Rule(r) => Some(r),
            styloria::BlockItem::Declaration(_) => None,
        }));
    }
}

/// [`css_direction_ltr`]'s rule (`CSS-001`).
const CSS_DIRECTION_OR_BIDI: &str = "css.property.direction_or_bidi";

/// `CSS-001`: `direction: ltr` in an EPUB 3 book, where EPUB 3.3 §6.3.1.2 says a
/// style sheet "MUST NOT include the `direction` property". `ltr` is the
/// property's initial value, so deleting it changes nothing unless something
/// sets another direction, and [`book_may_set_direction`] checks the whole book
/// for that first. `ConfirmNeeded`: the check is ours and the edit deletes CSS
/// a reader does read, so the book's owner decides.
///
/// Stylesheets and inline `<style>` only. A `style` attribute stays reported.
fn css_direction_ltr(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let files: BTreeSet<&str> = report
        .messages
        .iter()
        .filter(|m| m.rule == Some(CSS_DIRECTION_OR_BIDI))
        .filter_map(|m| m.location.as_deref())
        .collect();
    if files.is_empty() || book_may_set_direction(ws) {
        return Vec::new();
    }

    let mut fixes = Vec::new();
    for file in files {
        let Some(text) = ws.get_text(file) else {
            continue;
        };
        let edits = plan_direction_file(file, &text);
        let n = edits.len();
        if n == 0 {
            continue;
        }
        let file_for_apply = file.to_string();
        fixes.push(ProposedFix {
            fix_id: "fix.css_direction_ltr",
            addresses_id: "CSS-001".to_string(),
            addresses_rule: Some(CSS_DIRECTION_OR_BIDI),
            addresses_severity: addressed_severity(report, "CSS-001", Some(CSS_DIRECTION_OR_BIDI)),
            tier: Tier::ConfirmNeeded,
            title: format!(
                "Delete {n} `direction: ltr` declaration{} in {file}",
                if n == 1 { "" } else { "s" }
            ),
            rationale: "EPUB 3 does not allow the direction property in CSS. ltr is its initial \
                 value, and nothing in this book sets another text direction, so deleting the \
                 declaration changes nothing a reader sees."
                .to_string(),
            preview: vec![Change {
                path: file.to_string(),
                note: format!("delete {n} `direction: ltr` declaration(s)"),
            }],
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&file_for_apply) {
                    let edits = plan_direction_file(&file_for_apply, &text);
                    ws.set_text(&file_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// Whether anything in the book can set a text direction other than `ltr`, or
/// a file that would have to be read to say so cannot be. The list is in
/// `docs/FIXERS.md`.
fn book_may_set_direction(ws: &Workspace) -> bool {
    ws.names().any(|name| {
        if crate::workspace::is_stylesheet(name) {
            if !ws.text_round_trips(name) {
                return true;
            }
            return ws.get_text(name).is_none_or(|css| css_sets_direction(&css));
        }
        let Some(text) = ws.get_text(name) else {
            return is_markup_entry(name) || name.to_ascii_lowercase().ends_with(".opf");
        };
        if name.to_ascii_lowercase().ends_with(".opf") {
            let Some(doc) = parse_xml(&text) else {
                return true;
            };
            return doc.descendants().any(|n| {
                n.attribute("page-progression-direction")
                    .is_some_and(|v| v.eq_ignore_ascii_case("rtl"))
            });
        }
        if !is_markup_entry(name) {
            return false;
        }
        let prepared = prepare_content_doc(&text);
        let Some(doc) = prepared.parse() else {
            return true;
        };
        doc.descendants().filter(|n| n.is_element()).any(|n| {
            let tag = n.tag_name().name();
            tag == "bdi"
                || (tag == "style"
                    && css_sets_direction(
                        &n.children().filter_map(|c| c.text()).collect::<String>(),
                    ))
                || n.attributes()
                    .filter(|a| a.namespace().is_none())
                    .any(|a| match a.name() {
                        "dir" | "direction" => !a.value().eq_ignore_ascii_case("ltr"),
                        "unicode-bidi" => true,
                        "style" => {
                            let (items, _) = styloria::parse_block_contents(a.value());
                            items_set_direction(a.value(), &items)
                        }
                        _ => false,
                    })
        })
    })
}

fn css_sets_direction(css: &str) -> bool {
    let (sheet, _) = styloria::parse_stylesheet(css);
    sheet.rules.iter().any(|r| {
        r.node
            .block()
            .is_some_and(|b| items_set_direction(css, &b.node))
    })
}

/// Whether `items` hold, at any depth, a `unicode-bidi` declaration or a
/// `direction` one whose value is not exactly `ltr`.
fn items_set_direction(css: &str, items: &[styloria::BlockItem<'_>]) -> bool {
    items.iter().any(|item| match item {
        styloria::BlockItem::Declaration(d) => {
            d.node.name.eq_ignore_ascii_case("unicode-bidi")
                || (d.node.name.eq_ignore_ascii_case("direction")
                    && !is_direction_ltr(css, &d.node))
        }
        styloria::BlockItem::Rule(r) => r
            .node
            .block()
            .is_some_and(|b| items_set_direction(css, &b.node)),
    })
}

/// Whether a `direction` declaration's value, as written, is `ltr` and nothing
/// else. A comment or an escape in it reads as something else.
fn is_direction_ltr(css: &str, d: &styloria::Declaration<'_>) -> bool {
    let (Some(first), Some(last)) = (d.value.first(), d.value.last()) else {
        return false;
    };
    css.get(first.span.start..last.span.end)
        .is_some_and(|v| v.eq_ignore_ascii_case("ltr"))
}

/// The deletions in `file`: the whole text when it is a stylesheet, each inline
/// `<style>` when it is a markup document. A stylesheet that does not decode
/// losslessly never gets here: [`book_may_set_direction`] declined the book.
fn plan_direction_file(file: &str, text: &str) -> Vec<MetaEdit> {
    if !is_markup_entry(file) {
        return plan_direction_drops(text);
    }
    let mut edits = Vec::new();
    for at in inline_style_ranges(text) {
        for e in plan_direction_drops(&text[at.clone()]) {
            edits.push(MetaEdit {
                range: e.range.start + at.start..e.range.end + at.start,
                replacement: e.replacement,
            });
        }
    }
    edits
}

fn plan_direction_drops(css: &str) -> Vec<MetaEdit> {
    fn walk(css: &str, items: &[styloria::BlockItem<'_>], out: &mut Vec<MetaEdit>) {
        for item in items {
            match item {
                styloria::BlockItem::Declaration(d) => {
                    if d.node.name.eq_ignore_ascii_case("direction")
                        && is_direction_ltr(css, &d.node)
                    {
                        // The declaration, the whitespace before it, its `;`.
                        let range = with_leading_whitespace(css, d.span.start..d.span.end);
                        let mut end = range.end;
                        if !css[range.clone()].ends_with(';') {
                            let rest = css[end..].trim_start_matches(is_xml_space);
                            if rest.starts_with(';') {
                                end = css.len() - rest.len() + 1;
                            }
                        }
                        out.push(MetaEdit {
                            range: range.start..end,
                            replacement: String::new(),
                        });
                    }
                }
                styloria::BlockItem::Rule(r) => {
                    if let Some(b) = r.node.block() {
                        walk(css, &b.node, out);
                    }
                }
            }
        }
    }
    let (sheet, _) = styloria::parse_stylesheet(css);
    let mut out = Vec::new();
    for r in &sheet.rules {
        if let Some(b) = r.node.block() {
            walk(css, &b.node, &mut out);
        }
    }
    out
}

/// `CSS-008` / `css.stylesheet.unterminated`: a `{` the stylesheet never
/// closes. Appends one `}` per open block at the end of the text, which is
/// where CSS Syntax already closes them (§5.4), so a reader sees nothing new.
/// Proposed only where those `}`s close every block (`close_open_blocks`).
/// A stylesheet that does not decode losslessly is
/// declined, as for every CSS write.
fn css_unterminated(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let files: BTreeSet<String> = report
        .messages
        .iter()
        .filter(|m| m.rule == Some("css.stylesheet.unterminated"))
        .filter_map(|m| m.location.clone())
        .collect();

    let mut fixes = Vec::new();
    for file in files {
        if !ws.text_round_trips(&file) {
            continue;
        }
        let Some(text) = ws.get_text(&file) else {
            continue;
        };
        let Some(edits) = plan_unterminated_file(&file, &text) else {
            continue;
        };
        let n: usize = edits.iter().map(|e| e.replacement.len()).sum();

        let file_for_apply = file.clone();
        fixes.push(ProposedFix {
            fix_id: "fix.css_unterminated",
            addresses_id: "CSS-008".to_string(),
            addresses_rule: Some("css.stylesheet.unterminated"),
            addresses_severity: addressed_severity(
                report,
                "CSS-008",
                Some("css.stylesheet.unterminated"),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!(
                "Close {n} unclosed block{} at the end of {file}",
                if n == 1 { "" } else { "s" }
            ),
            rationale:
                "CSS closes every open block at the end of the stylesheet, so a reading system \
                 already reads it as if the '}' were there; appending it changes nothing a \
                 reader sees. It closes the block where the reader closes it today, which may \
                 not be where the author meant to: moving it would change the rendering and be \
                 a guess."
                    .to_string(),
            preview: vec![Change {
                path: file.clone(),
                note: format!("append {}", "}".repeat(n)),
            }],
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&file_for_apply)
                    && let Some(edits) = plan_unterminated_file(&file_for_apply, &text)
                {
                    ws.set_text(&file_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// The `}`s to append in `file`: at the end of the text when it is a
/// stylesheet, at the end of each inline `<style>` when it is a markup
/// document.
fn plan_unterminated_file(file: &str, text: &str) -> Option<Vec<MetaEdit>> {
    let ranges = if is_markup_entry(file) {
        inline_style_ranges(text)
    } else {
        std::iter::once(0..text.len()).collect()
    };
    let edits: Vec<MetaEdit> = ranges
        .into_iter()
        .filter_map(|at| {
            close_open_blocks(&text[at.clone()]).map(|closers| MetaEdit {
                range: at.end..at.end,
                replacement: closers,
            })
        })
        .collect();
    (!edits.is_empty()).then_some(edits)
}

/// The `}`s that close every block `css` leaves open, or `None`. A `}` at the
/// end either closes a block, which gives the tree CSS already builds there
/// (§5.4), or is taken into a token (a comment, a string, an open `[` or `(`)
/// and leaves the block open. So the one test is that nothing is left open.
/// Measured on 35,120 cuts of the shelf's stylesheets (2026-10-23): wherever
/// nothing is left open, the repaired text serializes as the original does.
fn close_open_blocks(css: &str) -> Option<String> {
    let closers = "}".repeat(open_block_count(css));
    (!closers.is_empty() && open_block_count(&format!("{css}{closers}")) == 0).then_some(closers)
}

/// How many blocks `css` leaves open at its end: those styloria's parser
/// closed at the end of input rather than at their own `}` (`Block::closed`),
/// which is what epubveri reads for `css.stylesheet.unterminated` (0.46.0).
/// Only the parser can tell: `p { "}` ends in a `}` byte and is still open.
/// The open ones form one chain, each the last item of the one around it.
fn open_block_count(css: &str) -> usize {
    let (sheet, _) = styloria::parse_stylesheet(css);
    let mut stack: Vec<&styloria::Spanned<styloria::Rule<'_>>> = sheet.rules.iter().collect();
    let mut open = 0;
    while let Some(rule) = stack.pop() {
        if rule.node.block().is_some_and(|b| !b.closed) {
            open += 1;
        }
        push_nested_rules(&rule.node, &mut stack);
    }
    open
}

/// The properties where an image that does not load draws what `none` draws:
/// a layer that paints nothing (CSS Backgrounds 3 §3.1), or the
/// `list-style-type` marker (CSS Lists 3). Not the `list-style` shorthand,
/// where `none` would also set the type.
const NONE_EQUIVALENT_IMAGE_PROPERTIES: [&str; 3] =
    ["background", "background-image", "list-style-image"];

/// `RSC-007` / `css.url.missing_resource`: a background or list image that is
/// in neither the manifest nor the container. Writes `none` for the `url(…)`,
/// which draws exactly what the missing image draws today. Deleting the
/// declaration would let an earlier rule's image win the cascade; fixing the
/// path would be a guess, and a file of that name elsewhere in the container
/// declines the url for that reason.
fn css_missing_image(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // file -> the urls reported missing in it
    let mut by_file: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for m in &report.messages {
        if m.rule != Some("css.url.missing_resource") {
            continue;
        }
        let (Some(file), Some(url)) = (m.location.as_deref(), m.params.first()) else {
            continue;
        };
        if is_special_scheme_without_slashes(url) {
            continue;
        }
        by_file
            .entry(file.to_string())
            .or_default()
            .insert(url.clone());
    }
    let names: BTreeSet<String> = ws
        .names()
        .filter_map(|n| n.rsplit('/').next())
        .map(nfc)
        .collect();

    let mut fixes = Vec::new();
    for (file, urls) in by_file {
        let urls: BTreeSet<String> = urls
            .into_iter()
            .filter(|u| {
                let path = u.split(['?', '#']).next().unwrap_or(u);
                let base = path.rsplit('/').next().unwrap_or(path);
                let base = percent_decoded(base).unwrap_or_else(|| base.to_string());
                !names.contains(&nfc(&base))
            })
            .collect();
        if urls.is_empty() || !ws.text_round_trips(&file) {
            continue;
        }
        let Some(text) = ws.get_text(&file) else {
            continue;
        };
        let Some(edits) = plan_missing_image_file(&file, &text, &urls) else {
            continue;
        };
        let n = edits.len();

        let file_for_apply = file.clone();
        let urls_for_apply = urls.clone();
        fixes.push(ProposedFix {
            fix_id: "fix.css_missing_image",
            addresses_id: "RSC-007".to_string(),
            addresses_rule: Some("css.url.missing_resource"),
            addresses_severity: addressed_severity(
                report,
                "RSC-007",
                Some("css.url.missing_resource"),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!(
                "Write none for {n} missing image{} in {file}",
                if n == 1 { "" } else { "s" }
            ),
            rationale:
                "The image is not in the book, so it has never loaded. CSS draws an image that \
                 does not load exactly as it draws none: a background layer that paints nothing, \
                 or the list marker. Writing none changes nothing a reader sees. Deleting the \
                 declaration would let another rule's image apply; fixing the path would be a \
                 guess."
                    .to_string(),
            preview: vec![Change {
                path: file.clone(),
                note: format!(
                    "url(…) → none: {}",
                    urls.iter().cloned().collect::<Vec<_>>().join(", ")
                ),
            }],
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&file_for_apply)
                    && let Some(edits) =
                        plan_missing_image_file(&file_for_apply, &text, &urls_for_apply)
                {
                    ws.set_text(&file_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// The `url(…)` → `none` edits in `file`: the whole text when it is a
/// stylesheet, each inline `<style>` when it is a markup document.
fn plan_missing_image_file(
    file: &str,
    text: &str,
    urls: &BTreeSet<String>,
) -> Option<Vec<MetaEdit>> {
    if !is_markup_entry(file) {
        return plan_missing_images(text, urls);
    }
    let mut edits = Vec::new();
    for at in inline_style_ranges(text) {
        for e in plan_missing_images(&text[at.clone()], urls).unwrap_or_default() {
            edits.push(MetaEdit {
                range: e.range.start + at.start..e.range.end + at.start,
                replacement: e.replacement,
            });
        }
    }
    (!edits.is_empty()).then_some(edits)
}

/// The `url(…)`s in `css` to write as `none`: in a style rule, a top-level
/// value of a [`NONE_EQUIVALENT_IMAGE_PROPERTIES`] declaration, written as
/// `url(a)` or `url("a")`, naming one of `urls`. A url nested in a function
/// (`image-set()`) would make the declaration invalid. A `src()` that a
/// reading system does not read drops its declaration today, and `none` would
/// bring it back.
fn plan_missing_images(css: &str, urls: &BTreeSet<String>) -> Option<Vec<MetaEdit>> {
    let (sheet, _) = styloria::parse_stylesheet(css);
    let mut edits = Vec::new();
    let mut stack: Vec<&styloria::Spanned<styloria::Rule<'_>>> = sheet.rules.iter().collect();
    while let Some(rule) = stack.pop() {
        push_nested_rules(&rule.node, &mut stack);
        let (styloria::Rule::Qualified(_), Some(block)) = (&rule.node, rule.node.block()) else {
            continue;
        };
        let top_level: BTreeSet<(usize, usize)> = block
            .node
            .iter()
            .filter_map(|i| match i {
                styloria::BlockItem::Declaration(d) => Some(d),
                styloria::BlockItem::Rule(_) => None,
            })
            .filter(|d| {
                NONE_EQUIVALENT_IMAGE_PROPERTIES
                    .iter()
                    .any(|p| d.node.name.eq_ignore_ascii_case(p))
            })
            .flat_map(|d| d.node.value.iter().map(|v| (v.span.start, v.span.end)))
            .collect();
        for r in styloria::block_url_references(&block.node) {
            if matches!(
                r.form,
                styloria::UrlForm::UrlToken | styloria::UrlForm::UrlFunction
            ) && top_level.contains(&(r.span.start, r.span.end))
                && urls.contains(r.url.as_ref())
            {
                edits.push(MetaEdit {
                    range: r.span.start..r.span.end,
                    replacement: "none".to_string(),
                });
            }
        }
    }
    (!edits.is_empty()).then_some(edits)
}

/// `RSC-005` / `opf.content_document.schema_violation` (`element_not_allowed`
/// on a `ul`/`ol`): a nested list sits directly in its parent list, after an
/// `<li>`, where only `<li>` may stand. Moves that `<li>`'s end tag to just
/// after the list, so the list nests in the item before it.
///
/// **A move, not an invention.** The end tag is the `<li>`'s own, byte for
/// byte, and the element sequence is the same before and after; only the
/// point where the item closes moves. A list with anything but whitespace
/// between it and an `<li>`, or with no `<li>` before it, declines: where it
/// would go, or what item it would need, is a choice.
///
/// **The book's CSS is asked, not assumed** ([`styling_unchanged`]): author
/// selectors such as `li > ul` or `li:last-child` can tell the two positions
/// apart, so every selector is matched against both trees with styloria and
/// one different (or `Unknown`) answer declines the document.
fn nested_lists_in_lists(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // document -> the reported lists' element paths
    let mut by_doc: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for m in &report.messages {
        if !is_schema_violation(
            m,
            "opf.content_document.schema_violation",
            ViolationKind::ElementNotAllowed,
        ) || !matches!(m.params.first().map(String::as_str), Some("ul" | "ol"))
        {
            continue;
        }
        let (Some(doc), Some(path)) = (
            m.location.as_deref(),
            m.element_path.as_ref().and_then(svg_reported_path),
        ) else {
            continue;
        };
        by_doc.entry(doc.to_string()).or_default().insert(path);
    }
    if by_doc.is_empty() {
        return Vec::new();
    }
    let Some(sheets) = book_stylesheets(ws) else {
        return Vec::new();
    };

    let mut fixes = Vec::new();
    for (doc, reported) in by_doc {
        let Some(text) = ws.get_text(&doc) else {
            continue;
        };
        let Some((_, moved)) = plan_list_moves(&text, &reported, &sheets) else {
            continue;
        };
        let doc_for_apply = doc.clone();
        fixes.push(ProposedFix {
            fix_id: "fix.nested_list_in_list",
            addresses_id: "RSC-005".to_string(),
            addresses_rule: Some("opf.content_document.schema_violation"),
            addresses_severity: addressed_severity(
                report,
                "RSC-005",
                Some("opf.content_document.schema_violation"),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!("Nest {moved} list(s) inside the list item before them in {doc}"),
            rationale: "A <ul> or <ol> may hold only <li> elements, and each of these lists \
                        sits directly in its parent list, right after an <li>. Moving that \
                        <li>'s end tag past the list puts the list inside the item it nests \
                        under. Nothing is added or deleted, and the book's own stylesheets \
                        were checked: every selector in them matches the same elements \
                        before and after the move."
                .to_string(),
            preview: vec![Change {
                path: doc.clone(),
                note: format!("move {moved} nested list(s) into the <li> before them"),
            }],
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&doc_for_apply)
                    && let Some(sheets) = book_stylesheets(ws)
                    && let Some((edits, _)) = plan_list_moves(&text, &reported, &sheets)
                {
                    ws.set_text(&doc_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// `fix.wbr_epub2`: delete each `<wbr>` that an EPUB 2 document's grammar
/// (XHTML 1.1) reports. It carries no text (HTML §4.5.28: its content "must
/// not be considered part of the surrounding text"), so deleting it keeps the
/// text as written; writing U+200B instead would add a character. Spec:
/// `docs/FIXERS.md`, "RSC-005 — `<wbr>` in an EPUB 2 document".
fn wbr_in_epub2(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // document -> the reported elements' paths. `params[0]` is not read: a
    // path names its element, and only `<wbr>` elements are ever picked from
    // it (`plan_wbr_deletions`), so another element's path picks nothing.
    let mut by_doc: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for m in &report.messages {
        if !is_schema_violation(
            m,
            "opf.content_document.schema_violation",
            ViolationKind::ElementNotAllowed,
        ) {
            continue;
        }
        let (Some(doc), Some(path)) = (
            m.location.as_deref(),
            m.element_path.as_ref().and_then(svg_reported_path),
        ) else {
            continue;
        };
        by_doc.entry(doc.to_string()).or_default().insert(path);
    }
    if by_doc.is_empty() {
        return Vec::new();
    }
    // In EPUB 3 a reported `<wbr>` is misplaced, not unknown: another defect.
    if !opf_path(ws)
        .and_then(|p| ws.get_text(&p))
        .is_some_and(|t| is_epub2_package(&t))
    {
        return Vec::new();
    }
    let Some(sheets) = book_stylesheets(ws) else {
        return Vec::new();
    };

    let mut fixes = Vec::new();
    for (doc, reported) in by_doc {
        let Some(text) = ws.get_text(&doc) else {
            continue;
        };
        let by_path = |_: usize, n: roxmltree::Node| {
            svg_element_path(n).is_some_and(|p| reported.contains(&p))
        };
        let Some(plan) = plan_wbr_deletions(&text, by_path, &sheets) else {
            continue;
        };
        let (n, picked, total) = (plan.picked.len(), plan.picked, plan.total);
        let doc_for_apply = doc.clone();
        fixes.push(ProposedFix {
            fix_id: "fix.wbr_epub2",
            addresses_id: "RSC-005".to_string(),
            addresses_rule: Some("opf.content_document.schema_violation"),
            addresses_severity: addressed_severity(
                report,
                "RSC-005",
                Some("opf.content_document.schema_violation"),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!("Delete {n} <wbr> line break opportunity tag(s) in {doc}"),
            rationale: "EPUB 2 documents are XHTML 1.1, which has no <wbr> element. A <wbr> \
                        marks a place where a long word or URL may wrap and holds no text, \
                        so deleting it leaves the text exactly as written; writing a \
                        zero-width space instead would add a character to it. What is \
                        lost: a reader that honours <wbr> will no longer wrap at that \
                        point. The book's own stylesheets were checked: no selector in \
                        them matches a deleted <wbr>, and every other element matches \
                        the same selectors before and after."
                .to_string(),
            preview: vec![Change {
                path: doc.clone(),
                note: format!("delete {n} empty <wbr/> element(s); no text changes"),
            }],
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&doc_for_apply)
                    && let Some(sheets) = book_stylesheets(ws)
                    && let Some(plan) =
                        plan_wbr_deletions(&text, |i, _| picked.contains(&i), &sheets)
                    && plan.total == total
                {
                    ws.set_text(&doc_for_apply, apply_edits(&text, plan.edits));
                }
            }),
        });
    }
    fixes
}

/// The deletions [`plan_wbr_deletions`] plans for one document.
struct WbrPlan {
    edits: Vec<MetaEdit>,
    /// The deleted ones, counted among the document's XHTML `<wbr>` elements
    /// in order.
    picked: BTreeSet<usize>,
    /// How many XHTML `<wbr>` elements the document has.
    total: usize,
}

/// The edits deleting every empty, attribute-less XHTML `<wbr>` in `text`
/// that `pick` takes, given its ordinal among the document's XHTML `<wbr>`
/// elements. `None` (decline) when there is none, the document does not
/// parse, or the book's CSS could see the deletion.
///
/// The plan picks by `element_path` on the original text; the apply picks by
/// ordinal, because a fix applied before this one can move the elements
/// (`fix.bare_text_in_body` wraps them in a `<div>`) and the paths no longer
/// match. No other fixer adds or removes a `<wbr>`, so the k-th is still the
/// same element; the caller checks that the count is unchanged.
/// A reported path names its element, so the name needs no second check; the
/// namespace does, since a path step can be SVG's.
fn plan_wbr_deletions(
    text: &str,
    pick: impl Fn(usize, roxmltree::Node) -> bool,
    sheets: &[String],
) -> Option<WbrPlan> {
    const XHTML: &str = "http://www.w3.org/1999/xhtml";
    let prepared = prepare_content_doc(text);
    let doc = prepared.parse()?;
    let mut gone = Vec::new();
    let mut picked = BTreeSet::new();
    let mut edits = Vec::new();
    let wbrs = doc.descendants().filter(|n| {
        n.is_element() && n.tag_name().namespace() == Some(XHTML) && n.tag_name().name() == "wbr"
    });
    let mut total = 0;
    for (i, n) in wbrs.enumerate() {
        total += 1;
        if n.attributes().len() != 0 || n.has_children() || !pick(i, n) {
            continue;
        }
        gone.push(n.id());
        picked.insert(i);
        edits.push(MetaEdit {
            range: prepared.unshift(n.range()),
            replacement: String::new(),
        });
    }
    if edits.is_empty()
        || !styling_unchanged_without(&doc, &apply_edits(text, edits.clone()), sheets, |n| {
            gone.contains(&n.id())
        })
    {
        return None;
    }
    Some(WbrPlan {
        edits,
        picked,
        total,
    })
}

/// Every stylesheet of the book, decoded. `None` (decline) when one does not
/// decode losslessly: its selectors might be misread.
fn book_stylesheets(ws: &Workspace) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for name in ws.names().filter(|n| crate::workspace::is_stylesheet(n)) {
        if !ws.text_round_trips(name) {
            return None;
        }
        out.push(ws.get_text(name)?);
    }
    Some(out)
}

/// The edits nesting every reported list in `text` into the `<li>` before it,
/// and how many lists move. `None` (decline) when nothing can move, the
/// document does not parse, or the book's CSS would style it differently.
fn plan_list_moves(
    text: &str,
    reported: &BTreeSet<String>,
    sheets: &[String],
) -> Option<(Vec<MetaEdit>, usize)> {
    const XHTML: &str = "http://www.w3.org/1999/xhtml";
    let is_list = |n: &roxmltree::Node| {
        n.is_element()
            && n.tag_name().namespace() == Some(XHTML)
            && matches!(n.tag_name().name(), "ul" | "ol")
    };
    let is_reported = |n: &roxmltree::Node| {
        is_list(n)
            && n.parent().is_some_and(|p| is_list(&p))
            && svg_element_path(*n).is_some_and(|p| reported.contains(&p))
    };
    let is_blank =
        |n: &roxmltree::Node| n.is_text() && n.text().is_some_and(epubveri::xmlext::is_xml_blank);

    let prepared = prepare_content_doc(text);
    let doc = prepared.parse()?;
    let mut edits = Vec::new();
    let mut moved = 0;
    for list in doc.descendants().filter(is_reported) {
        // Only the last list of a run moves the end tag, past all of them.
        if list
            .next_siblings()
            .skip(1)
            .find(|n| !is_blank(n))
            .is_some_and(|n| is_reported(&n))
        {
            continue;
        }
        let mut run = 1;
        let mut item = None;
        for n in list.prev_siblings().skip(1) {
            if is_blank(&n) {
                continue;
            }
            if is_reported(&n) {
                run += 1;
                continue;
            }
            if n.is_element()
                && n.tag_name().namespace() == Some(XHTML)
                && n.tag_name().name() == "li"
            {
                item = Some(n);
            }
            break;
        }
        let Some(item) = item else {
            continue;
        };
        let r = item.range();
        let source = &prepared.working[r.clone()];
        let Some(lt) = source.rfind('<') else {
            continue;
        };
        if !source[lt..].starts_with("</") {
            continue; // `<li/>` has no end tag to move
        }
        let end_tag = prepared.unshift(r.start + lt..r.end);
        let after = prepared.unshift(list.range()).end;
        edits.push(MetaEdit {
            range: after..after,
            replacement: text[end_tag.clone()].to_string(),
        });
        edits.push(MetaEdit {
            range: end_tag,
            replacement: String::new(),
        });
        moved += run;
    }
    if edits.is_empty() || !styling_unchanged(&doc, &apply_edits(text, edits.clone()), sheets) {
        return None;
    }
    Some((edits, moved))
}

/// Whether every style rule of `sheets` and of `before`'s own `<style>`
/// elements matches every element of `after_text` exactly as it matches the
/// same element (by document order) of `before`. `false` on any `Unknown`
/// answer, and on a style rule nested in another. Each sheet's selectors are
/// matched under the namespaces it declares (`@namespace`).
fn styling_unchanged(before: &roxmltree::Document, after_text: &str, sheets: &[String]) -> bool {
    styling_unchanged_without(before, after_text, sheets, |_| false)
}

/// [`styling_unchanged`] for an edit whose only change is to delete the
/// elements of `before` that `removed` picks, each **empty**: they are left out
/// of the pairing, and no selector may match one of them (`Yes` or `Unknown`),
/// since a reader that does not know the element still draws its box.
///
/// Deleting empty elements changes no other element's ancestors, their names
/// or attributes; it changes only who is whose sibling and whether a parent is
/// empty. So a selector that reads neither ([`selector_is_local`]) can only
/// answer differently on a deleted element, and it is checked there alone. That
/// is what keeps `a:link`, which answers `Unknown` on every `<a>`, from
/// declining a document over a link nowhere near the deletion. Every other
/// selector is compared on every element, as in [`styling_unchanged`].
fn styling_unchanged_without(
    before: &roxmltree::Document,
    after_text: &str,
    sheets: &[String],
    removed: impl Fn(&roxmltree::Node) -> bool,
) -> bool {
    let prepared = prepare_content_doc(after_text);
    let Some(after) = prepared.parse() else {
        return false;
    };
    // Paired by document order: moving an end tag moves no start tag, and a
    // deletion removes exactly the elements left out here, so the two
    // sequences are the same elements.
    let (gone, b): (Vec<_>, Vec<_>) = before
        .descendants()
        .filter(|n| n.is_element())
        .partition(|n| removed(n));
    let a: Vec<_> = after.descendants().filter(|n| n.is_element()).collect();
    let inline: Vec<String> = before
        .descendants()
        .filter(|n| n.is_element())
        .filter(|n| {
            n.tag_name().namespace() == Some("http://www.w3.org/1999/xhtml")
                && n.tag_name().name() == "style"
        })
        .map(|n| {
            n.descendants()
                .filter(|d| d.is_text())
                .filter_map(|d| d.text())
                .collect()
        })
        .collect();
    let parsed: Vec<_> = sheets
        .iter()
        .chain(&inline)
        .map(|t| styloria::parse_stylesheet(t).0)
        .collect();
    let namespaces: Vec<_> = parsed
        .iter()
        .map(styloria::Namespaces::from_stylesheet)
        .collect();
    let mut selectors = Vec::new();
    for (sheet, ns) in parsed.iter().zip(&namespaces) {
        let mut own = Vec::new();
        if !style_selectors(&sheet.rules.iter().collect::<Vec<_>>(), ns, &mut own) {
            return false;
        }
        selectors.extend(own.into_iter().map(|s| (s, ns)));
    }
    selectors.iter().all(|(s, ns)| {
        gone.iter()
            .all(|x| s.matches(&StyledNode(*x), ns) == styloria::Match::No)
            && (!gone.is_empty() && selector_is_local(s)
                || b.iter().zip(&a).all(|(x, y)| {
                    let before = s.matches(&StyledNode(*x), ns);
                    before != styloria::Match::Unknown && s.matches(&StyledNode(*y), ns) == before
                }))
    })
}

/// Whether `s` matches an element by that element and its ancestors alone:
/// no sibling combinator, and no pseudo-class that counts siblings or looks
/// at children (`:first-child`, `:nth-*`, `:empty`, `:has()`), at any depth of
/// `:not()`, `:is()` and `:where()`. Of the other pseudo-classes only the
/// element's own states and `:lang()` count as local; an unknown one does not.
fn selector_is_local(s: &styloria::ComplexSelector) -> bool {
    use styloria::{Combinator, PseudoClass, SimpleSelector};
    let list_is_local =
        |l: &styloria::SelectorList| l.selectors.iter().all(|x| selector_is_local(&x.node));
    // `leading` is set only in a relative selector, which is only ever in
    // `:has()` (not local) or a nested rule (declined before this).
    s.combinators
        .iter()
        .all(|c| matches!(c, Combinator::Descendant | Combinator::Child))
        && s.compounds
            .iter()
            .flat_map(|c| &c.node.simples)
            .all(|x| match &x.node {
                SimpleSelector::PseudoClass(p) => match p {
                    PseudoClass::Root => true,
                    PseudoClass::Not(l)
                    | PseudoClass::Is { selectors: l, .. }
                    | PseudoClass::Where { selectors: l, .. } => list_is_local(l),
                    PseudoClass::Other { name, .. } => matches!(
                        name.to_ascii_lowercase().as_str(),
                        "link" | "visited" | "any-link" | "hover" | "active" | "focus" | "lang"
                    ),
                    _ => false,
                },
                _ => true,
            })
}

/// Every selector of the style rules in `rules`, at any depth of at-rules,
/// with any pseudo-element cut off: the box it styles is generated by the
/// element the rest matches. A selector list the browser drops is skipped,
/// including one using a prefix `namespaces` does not declare. An
/// `@namespace` rule is skipped: [`styloria::Namespaces::from_stylesheet`]
/// reads the ones in their place, and a browser ignores the others. `false`
/// for a style rule nested in a style rule.
fn style_selectors<'a>(
    rules: &[&styloria::Spanned<styloria::Rule<'a>>],
    namespaces: &styloria::Namespaces<'_>,
    out: &mut Vec<styloria::ComplexSelector<'a>>,
) -> bool {
    for rule in rules {
        let mut nested = Vec::new();
        push_nested_rules(&rule.node, &mut nested);
        match &rule.node {
            styloria::Rule::Qualified(q) => {
                if !nested.is_empty() {
                    return false;
                }
                let Ok(list) = styloria::parse_selector_list(&q.prelude) else {
                    continue;
                };
                if list.undeclared_prefix(namespaces).is_some() {
                    continue;
                }
                for s in list.selectors {
                    let mut s = s.node;
                    for c in &mut s.compounds {
                        if let Some(i) = c.node.simples.iter().position(|x| {
                            matches!(x.node, styloria::SimpleSelector::PseudoElement(_))
                        }) {
                            c.node.simples.truncate(i);
                        }
                    }
                    out.push(s);
                }
            }
            styloria::Rule::At(a) => {
                if a.name.eq_ignore_ascii_case("namespace") {
                    continue;
                }
                if !style_selectors(&nested, namespaces, out) {
                    return false;
                }
            }
        }
    }
    true
}

/// A parsed element, as styloria's matching asks about it. XHTML is XML, so
/// names compare case-sensitively; `:empty` counts text and elements only.
#[derive(Clone, Copy)]
struct StyledNode<'a, 'i>(roxmltree::Node<'a, 'i>);

impl styloria::Element for StyledNode<'_, '_> {
    fn parent(&self) -> Option<Self> {
        self.0.parent_element().map(StyledNode)
    }
    fn prev_sibling(&self) -> Option<Self> {
        self.0.prev_sibling_element().map(StyledNode)
    }
    fn next_sibling(&self) -> Option<Self> {
        self.0.next_sibling_element().map(StyledNode)
    }
    fn has_children(&self) -> bool {
        self.0.children().any(|c| c.is_element() || c.is_text())
    }
    fn local_name(&self) -> &str {
        self.0.tag_name().name()
    }
    fn namespace(&self) -> Option<&str> {
        self.0.tag_name().namespace()
    }
    fn attribute(&self, local_name: &str) -> Option<&str> {
        self.0
            .attributes()
            .find(|a| a.namespace().is_none() && a.name() == local_name)
            .map(|a| a.value())
    }
    fn attribute_ns(&self, namespace_uri: &str, local_name: &str) -> Option<&str> {
        self.0.attribute((namespace_uri, local_name))
    }
    fn is_html_document(&self) -> bool {
        false
    }
}

/// The rule this fixer dispatches on, spelled once.
const NON_PREFERRED_MEDIA_TYPE: &str = "opf.manifest_item.non_preferred_media_type";

/// `OPF-090` / `opf.manifest_item.non_preferred_media_type`: a manifest item
/// declares a valid Core Media Type under a name the spec has superseded.
///
/// Renames the declaration to **the type the finding names** (`params[1]`).
/// Nothing is asserted about the bytes on disk — which is what separates this
/// from `declared_media_type_mismatch`, where the declaration and the file
/// genuinely disagree and choosing between them is not ours.
///
/// **The mapping is epubveri's, not ours (2026-09-11).** This fixer used to
/// carry a five-row table of its own, written when epubveri held only a *set*
/// of non-preferred types; it has named the replacement in `params[1]` since
/// **0.12.3**, so the table was a second answer to a question the detector was
/// already answering — and a second answer is a second oracle. Reading `params`
/// also closes the hole the table could not see: where the detector refuses to
/// name a target because the resource's own signature rules it out (an `OTTO`
/// font declared `application/x-font-ttf`), a table-driven fixer renames it
/// anyway. See `docs/FIXERS.md` for the measured population of that shape
/// (zero, on 474 books) and for why `application/font-sfnt` is now repairable.
///
/// `ConfirmNeeded`: the edit is small and provably safe, but it is a
/// declaration a publisher may have written deliberately.
fn non_preferred_media_type(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // file -> declared type (base) -> the target every finding for it agrees
    // on. `None` means *decline this declared type*: either a finding named no
    // target, or two findings named different ones. Both are real — since
    // 0.14.1 the answer for `application/font-sfnt` depends on each file's own
    // bytes, so one manifest can carry two different right answers for one
    // spelling, and this fixer renames per declared type.
    let mut fixes = Vec::new();
    for (file, renames) in media_type_renames(report) {
        let Some(text) = ws.get_text(file) else {
            continue;
        };
        let Some(edits) = compute_media_type_edits(&text, &renames) else {
            continue;
        };
        let n = edits.len();

        let file_for_apply = file.to_string();
        fixes.push(ProposedFix {
            fix_id: "fix.non_preferred_media_type",
            addresses_id: "OPF-090".to_string(),
            addresses_rule: Some(NON_PREFERRED_MEDIA_TYPE),
            addresses_severity: addressed_severity(
                report,
                "OPF-090",
                Some(NON_PREFERRED_MEDIA_TYPE),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!("Rename {n} superseded media-type declaration(s) in {file}"),
            rationale:
                "Both names denote the same format, so this renames a declaration and asserts \
                 nothing new about the file itself. The replacement is the one the finding \
                 names: where epubveri declines to name a type — because the resource's own \
                 signature rules it out, or because the spec's table leaves the case open — \
                 this declines too."
                    .to_string(),
            preview: vec![Change {
                path: file.to_string(),
                note: format!("rename {n} superseded media-type declaration(s)"),
            }],
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&file_for_apply)
                    && let Some(edits) = compute_media_type_edits(&text, &renames)
                {
                    ws.set_text(&file_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// Per package document, the rename each declared type's findings agree on.
///
/// A declared type is **dropped** when a finding for it named no target, or two
/// findings named different ones. Both cases are real: epubveri names no type
/// when the resource's own signature rules the row's candidate out, and since
/// 0.14.1 the answer for `application/font-sfnt` is decided per file — so one
/// manifest can legitimately carry two right answers for one spelling, and this
/// fixer, which renames per declared type across the manifest, can honour
/// neither. Declining a repair that exists is the cheap error here.
fn media_type_renames(report: &Report) -> BTreeMap<&str, BTreeMap<String, String>> {
    let mut agreed: BTreeMap<&str, BTreeMap<String, Option<String>>> = BTreeMap::new();
    for m in report
        .messages
        .iter()
        .filter(|m| m.rule == Some(NON_PREFERRED_MEDIA_TYPE))
    {
        let (Some(file), Some(declared)) = (m.location.as_deref(), m.params.first()) else {
            continue;
        };
        let target = m.params.get(1).filter(|t| is_media_type(t)).cloned();
        match agreed
            .entry(file)
            .or_default()
            .entry(base_media_type(declared).to_string())
        {
            Entry::Vacant(v) => {
                v.insert(target);
            }
            Entry::Occupied(mut o) => {
                if *o.get() != target {
                    o.insert(None);
                }
            }
        }
    }
    agreed
        .into_iter()
        .filter_map(|(file, declared)| {
            let renames: BTreeMap<String, String> = declared
                .into_iter()
                .filter_map(|(d, t)| t.map(|t| (d, t)))
                .collect();
            (!renames.is_empty()).then_some((file, renames))
        })
        .collect()
}

/// Strip any `; charset=…` parameter before comparing a declared media type,
/// exactly as epubveri does (`epubveri/src/cmt.rs`, `base_media_type`) — so the
/// two never disagree about which declaration a finding is about.
fn base_media_type(mt: &str) -> &str {
    mt.split(';').next().unwrap_or(mt).trim()
}

/// Whether a string is shaped like a bare `type/subtype` this fixer may write
/// into a manifest verbatim.
///
/// epubveri contracts that only a real media type reaches `params[1]`, and this
/// does not second-guess *which* type it named. It is a guard on the one thing
/// a value written verbatim into a document must be: **0.13.x put the human
/// hint `font/(ttf|otf)` in that slot**, so the malformed shape is a version
/// away rather than hypothetical, and a `media-type="font/(ttf|otf)"` would be
/// this fixer authoring a defect of its own.
fn is_media_type(s: &str) -> bool {
    let mut parts = s.split('/');
    let (Some(t), Some(sub), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !t.is_empty()
        && !sub.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '+' | '-' | '.'))
}

/// Edits renaming each `<manifest>` item whose declared type `renames` has an
/// answer for. `None` (decline) if the package document won't parse or nothing
/// is renameable.
fn compute_media_type_edits(
    opf: &str,
    renames: &BTreeMap<String, String>,
) -> Option<Vec<MetaEdit>> {
    let doc = parse_xml(opf)?;
    let manifest = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "manifest")?;

    let mut edits = Vec::new();
    for n in manifest
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
    {
        let Some(mt) = n.attribute("media-type") else {
            continue;
        };
        // Parameters are stripped before matching, as epubveri strips them —
        // but the replacement takes the whole value, so a `; charset=…` goes
        // with the old name rather than being carried onto the new one.
        let Some(current) = renames.get(base_media_type(mt)) else {
            continue;
        };
        let Some(attr) = n.attribute_node("media-type") else {
            continue;
        };
        edits.push(MetaEdit {
            range: attr.range(),
            replacement: format!("media-type=\"{current}\""),
        });
    }
    (!edits.is_empty()).then_some(edits)
}

/// The two findings for an XHTML file declared `text/html`: `OPF-035` (EPUB 2,
/// warning, at the manifest `<item>`) and `OPF-043` (EPUB 3, error, at the spine
/// `<itemref>`), by rule.
const HTML_MEDIA_TYPE_RULES: [&str; 2] = [
    "opf.manifest_item.text_html_media_type",
    "opf.spine.non_content_no_fallback",
];

/// `OPF-035` / `OPF-043`: a manifest item declares `text/html` for a file that is
/// XHTML. Rewrites the declaration to `application/xhtml+xml`.
///
/// **One repair, not a choice.** `text/html` is not an EPUB content document
/// type in either version, so no edit to the file could make the declaration
/// right; only the declaration can move, and to one value. Which is why the file
/// must first be shown to be XHTML ([`is_xhtml_document`]): real HTML would trade
/// a warning for a fatal, and converting it is an editor's job.
///
/// **The finding is found by its position,** which both ids carry: the reported line and column name the element, and the
/// element must be what the finding describes — an `<item>` declared `text/html`,
/// or an `<itemref>` whose one item is — or the finding is declined, never
/// re-anchored. `OPF-043` is raised for any non-content spine type; an itemref on
/// audio or an image is not ours.
///
/// **The file has never been fully checked.** epubveri does not open an EPUB 3
/// spine item of a non-content type, and in EPUB 2 it checks a `text/html`
/// item's references but not its ids. So relabelling is the document's first
/// full validation, and [`crate::repair`] counts both ids among the findings
/// that mean the detector could not look. `ConfirmNeeded`, like
/// [`package_version`], for the same reason.
fn html_media_type(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    type Key<'a> = (&'a str, &'static str, Option<&'static str>);
    let mut found: BTreeMap<Key, Vec<(u32, u32)>> = BTreeMap::new();
    for m in report
        .messages
        .iter()
        .filter(|m| m.rule.is_some_and(|r| HTML_MEDIA_TYPE_RULES.contains(&r)))
    {
        let (Some(opf), Some(p)) = (m.location.as_deref(), m.position.as_ref()) else {
            continue;
        };
        found
            .entry((opf, m.id, m.rule))
            .or_default()
            .push((p.line, p.column));
    }

    let mut fixes = Vec::new();
    for ((opf, id, rule), positions) in found {
        let Some(text) = ws.get_text(opf) else {
            continue;
        };
        let Some(items) = html_items_at(&text, id, &positions) else {
            continue;
        };
        let base = dir_of(opf);
        let ids: BTreeSet<String> = items
            .into_iter()
            .filter(|(_, href)| {
                ws.get_text(&to_entry(ws, resolve(&base, href)))
                    .is_some_and(|t| is_xhtml_document(&t))
            })
            .map(|(item_id, _)| item_id)
            .collect();
        let Some(edits) = compute_html_media_type_edits(&text, &ids) else {
            continue;
        };
        let n = edits.len();

        let opf_for_apply = opf.to_string();
        fixes.push(ProposedFix {
            fix_id: "fix.html_media_type",
            addresses_id: id.to_string(),
            addresses_rule: rule,
            addresses_severity: addressed_severity(report, id, rule),
            tier: Tier::ConfirmNeeded,
            title: format!(
                "Declare {n} XHTML file(s) application/xhtml+xml instead of text/html in {opf} \
                 (they will be fully checked for the first time)"
            ),
            rationale: "Each file parses as XML with an XHTML <html> root, so it is XHTML, and \
                        text/html is not an EPUB content document type: only the declaration can be \
                        wrong, and it has one right value. The files are not changed. epubveri does \
                        not check a file declared text/html as a content document: in EPUB 3 it \
                        does not open a spine item so declared, and in EPUB 2 it checks the \
                        file's references but not, for one, its ids. So these files may show \
                        defects that were always in them. Run epubsana again on the output to \
                        repair the ones it can."
                .to_string(),
            preview: vec![Change {
                path: opf.to_string(),
                note: format!("text/html → application/xhtml+xml on {n} manifest item(s)"),
            }],
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&opf_for_apply)
                    && let Some(edits) = compute_html_media_type_edits(&text, &ids)
                {
                    ws.set_text(&opf_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// The rule [`image_media_type`] dispatches on, spelled once.
const DECLARED_MEDIA_TYPE_MISMATCH: &str = "opf.manifest_item.declared_media_type_mismatch";

/// The image types core in EPUB 2 **and** EPUB 3: the only ones a file may hold
/// for [`image_media_type`] to declare it. WebP is core in 3.3 alone.
const CORE_IMAGE_TYPES: [&str; 3] = ["image/gif", "image/jpeg", "image/png"];

/// `OPF-029` / `opf.manifest_item.declared_media_type_mismatch`: an image
/// declared as one core image type holds another (a PNG declared `image/jpeg`).
/// Rewrites the declaration to the type the detector sniffed (`params[1]`).
///
/// **One repair, not a choice, for this shape only.** Elsewhere the declaration
/// and the file disagree and choosing between them is not ours. But a reader
/// shows the bytes, and the one content-preserving edit is the declaration:
/// re-encoding the image is image work. So the file must hold a type core in
/// both versions ([`CORE_IMAGE_TYPES`]), and the declaration must name a core
/// raster type too; a TIFF or BMP behind it, or a foreign declaration that may
/// carry a fallback written for it, declines.
///
/// The finding is located at the **image's** path, so the manifest item is
/// found by resolving every `href`; none or two is a decline.
fn image_media_type(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // image path -> (declared type, base; the type the file holds)
    let mut wanted: BTreeMap<String, (String, String)> = BTreeMap::new();
    for m in report
        .messages
        .iter()
        .filter(|m| m.rule == Some(DECLARED_MEDIA_TYPE_MISMATCH))
    {
        let (Some(path), Some(declared), Some(actual)) =
            (m.location.as_deref(), m.params.first(), m.params.get(1))
        else {
            continue;
        };
        let declared = base_media_type(declared);
        if !CORE_IMAGE_TYPES.contains(&actual.as_str())
            || !(CORE_IMAGE_TYPES.contains(&declared) || declared == "image/webp")
        {
            continue;
        }
        wanted.insert(path.to_string(), (declared.to_string(), actual.clone()));
    }
    if wanted.is_empty() {
        return Vec::new();
    }
    let Some(opf) = opf_path(ws) else {
        return Vec::new();
    };
    let Some(text) = ws.get_text(&opf) else {
        return Vec::new();
    };
    let Some(renamed) = compute_image_media_type_edits(&text, &opf, &wanted) else {
        return Vec::new();
    };
    let n = renamed.len();
    let opf_for_apply = opf.clone();
    vec![ProposedFix {
        fix_id: "fix.image_media_type",
        addresses_id: "OPF-029".to_string(),
        addresses_rule: Some(DECLARED_MEDIA_TYPE_MISMATCH),
        addresses_severity: addressed_severity(
            report,
            "OPF-029",
            Some(DECLARED_MEDIA_TYPE_MISMATCH),
        ),
        tier: Tier::ConfirmNeeded,
        title: format!("Declare {n} image(s) as the type the file holds in {opf}"),
        rationale: "Each image is declared as one core image type and its bytes are another, \
                    which epubveri read from the file's signature. A reading system shows the \
                    bytes, so the declaration is what is wrong, and it has one right value. \
                    The images are not changed, nor their file names. A file holding a type \
                    that is not core in both EPUB versions (TIFF, BMP, WebP) is left alone: \
                    it needs converting, which is not a repair."
            .to_string(),
        preview: renamed
            .iter()
            .map(|(path, declared, actual, _)| Change {
                path: opf.clone(),
                note: format!("{path}: {declared} → {actual}"),
            })
            .collect(),
        apply_fn: Box::new(move |ws: &mut Workspace| {
            if let Some(text) = ws.get_text(&opf_for_apply)
                && let Some(renamed) =
                    compute_image_media_type_edits(&text, &opf_for_apply, &wanted)
            {
                let edits = renamed.into_iter().map(|(_, _, _, e)| e).collect();
                ws.set_text(&opf_for_apply, apply_edits(&text, edits));
            }
        }),
    }]
}

/// For each image in `wanted`, the edit to the one manifest item whose `href`
/// resolves to it, as `(path, declared, actual, edit)`. An image is skipped when
/// no item or two resolve to it, or the item no longer declares the reported
/// type. `None` when the package does not parse or nothing is left.
fn compute_image_media_type_edits(
    opf: &str,
    opf_path: &str,
    wanted: &BTreeMap<String, (String, String)>,
) -> Option<Vec<(String, String, String, MetaEdit)>> {
    let doc = parse_xml(opf)?;
    let base = dir_of(opf_path);
    let items: Vec<_> = doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "manifest")
        .flat_map(|m| m.children())
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
        .collect();
    let mut out = Vec::new();
    for (path, (declared, actual)) in wanted {
        let key = nfc(path);
        let mut hits = items.iter().filter(|n| {
            n.attr_no_ns("href")
                .is_some_and(|h| nfc(&resolve(&base, h)) == key)
        });
        let (Some(item), None) = (hits.next(), hits.next()) else {
            continue;
        };
        if item.attr_no_ns("media-type").map(base_media_type) != Some(declared.as_str()) {
            continue;
        }
        let Some(attr) = item.attribute_node("media-type") else {
            continue;
        };
        out.push((
            path.clone(),
            declared.clone(),
            actual.clone(),
            MetaEdit {
                range: attr.range(),
                replacement: format!("media-type=\"{actual}\""),
            },
        ));
    }
    (!out.is_empty()).then_some(out)
}

/// Whether a declared media type is `text/html`, compared as epubveri compares it
/// (XML whitespace trimmed, no parameter).
fn is_text_html(mt: &str) -> bool {
    mt.trim_matches(epubveri::xmlext::is_xml_space) == "text/html"
}

/// The manifest items `(id, href)` the findings at `positions` are about: for
/// `OPF-035` the `<item>` at the position, for `OPF-043` the item the
/// `<itemref>` at the position names. A position naming anything else
/// contributes nothing. That the item is declared `text/html` and is the only
/// one with its id is [`compute_html_media_type_edits`]'s to check, at plan and
/// at apply time alike. `None` if the package will not parse.
fn html_items_at(opf: &str, id: &str, positions: &[(u32, u32)]) -> Option<Vec<(String, String)>> {
    let doc = parse_xml(opf)?;
    let item_named = |item_id: &str| {
        doc.descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "manifest")
            .flat_map(|m| m.children())
            .find(|n| {
                n.is_element()
                    && n.tag_name().name() == "item"
                    && n.attr_no_ns("id") == Some(item_id)
            })
    };
    let (wanted, key) = if id == "OPF-035" {
        ("item", "id")
    } else {
        ("itemref", "idref")
    };
    let mut out = Vec::new();
    for n in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == wanted)
    {
        let at = doc.text_pos_at(n.range().start);
        if !positions.contains(&(at.row, at.col)) {
            continue;
        }
        let Some(item) = n.attr_no_ns(key).and_then(item_named) else {
            continue;
        };
        let (Some(item_id), Some(href)) = (item.attr_no_ns("id"), item.attr_no_ns("href")) else {
            continue;
        };
        out.push((item_id.to_string(), href.to_string()));
    }
    Some(out)
}

/// Whether a file is XHTML: it parses as XML, after the DTD-entity step every
/// structural fixer uses, and its root element is `html` in the XHTML namespace.
fn is_xhtml_document(text: &str) -> bool {
    let prepared = prepare_content_doc(text);
    prepared.parse().is_some_and(|d| {
        let root = d.root_element();
        root.tag_name().name() == "html"
            && root.tag_name().namespace() == Some("http://www.w3.org/1999/xhtml")
    })
}

/// Edits declaring each manifest item in `ids` `application/xhtml+xml`, where it
/// is still the one item with that id and still declared `text/html`. Computed
/// again at apply time, because an earlier fix may have moved the bytes. `None`
/// (decline) if the package won't parse or nothing is left to rename.
fn compute_html_media_type_edits(opf: &str, ids: &BTreeSet<String>) -> Option<Vec<MetaEdit>> {
    let doc = parse_xml(opf)?;
    let items: Vec<_> = doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "manifest")
        .flat_map(|m| m.children())
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
        .collect();
    let mut edits = Vec::new();
    for id in ids {
        let mut hits = items
            .iter()
            .filter(|i| i.attr_no_ns("id") == Some(id.as_str()));
        let (Some(item), None) = (hits.next(), hits.next()) else {
            continue;
        };
        if !item.attr_no_ns("media-type").is_some_and(is_text_html) {
            continue;
        }
        let Some(attr) = item.attribute_node("media-type") else {
            continue;
        };
        edits.push(MetaEdit {
            range: attr.range(),
            replacement: "media-type=\"application/xhtml+xml\"".to_string(),
        });
    }
    (!edits.is_empty()).then_some(edits)
}

/// The Dublin Core elements namespace. Matched exactly as epubveri matches it
/// (`epubveri/src/opf.rs:1217`) so the two never disagree about which element a
/// finding is about — the same principle [`compute_empty_dc_date_edits`] states.
const DC_ELEMENTS_NS: &str = "http://purl.org/dc/elements/1.1/";

/// Names this fixer will never delete, mirroring epubveri's own exclusion list.
///
/// `title`/`identifier`/`language` are **required** in EPUB 2 — deleting an empty
/// one would trade "it is empty" for "it is missing". `date` is excluded because
/// it belongs to [`empty_dc_date`]; two fixers proposing on one element would be
/// two edits to the same range.
const NEVER_DROPPED_METADATA: [&str; 4] = ["identifier", "date", "title", "language"];

/// The three DC elements EPUB 3.3 requires (§5.5.3.2.1), never dropped on EPUB 3.
/// `date` is not among them: there it is optional and no other fixer drops it.
const REQUIRED_METADATA: [&str; 3] = ["identifier", "title", "language"];

/// [`empty_metadata_drops`] under the EPUB 2 set, as bare edits.
#[cfg(test)]
fn compute_empty_metadata_edits(opf: &str) -> Option<Vec<MetaEdit>> {
    empty_metadata_drops(opf, &NEVER_DROPPED_METADATA)
        .map(|drops| drops.into_iter().map(|(_, e)| e).collect())
}

/// Every empty DC element in `<metadata>` whose local name is not in `kept`, as
/// its qualified name (`dc:rights`, the spelling epubveri's `params` use) and the
/// edit dropping it with the whitespace that preceded it. `None` (decline) if the
/// package document won't parse or nothing is droppable.
fn empty_metadata_drops(opf: &str, kept: &[&str]) -> Option<Vec<(String, MetaEdit)>> {
    let doc = parse_xml(opf)?;
    let metadata = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "metadata")?;
    let refined: BTreeSet<&str> = doc
        .descendants()
        .filter(|n| n.is_element())
        .filter_map(|n| n.attribute("refines"))
        .filter_map(|r| r.strip_prefix('#'))
        .collect();

    let mut edits = Vec::new();
    for n in metadata.children().filter(|n| {
        n.is_element()
            && n.tag_name().namespace() == Some(DC_ELEMENTS_NS)
            && !kept.contains(&n.tag_name().name())
    }) {
        let text: String = n
            .descendants()
            .filter(|t| t.is_text())
            .filter_map(|t| t.text())
            .collect();
        if !epubveri::xmlext::is_xml_blank(&text) {
            continue; // it says something — never ours to delete
        }
        if n.attribute("id").is_some_and(|id| refined.contains(id)) {
            continue;
        }
        edits.push((
            format!("dc:{}", n.tag_name().name()),
            MetaEdit {
                range: with_leading_whitespace(opf, n.range()),
                replacement: String::new(),
            },
        ));
    }
    (!edits.is_empty()).then_some(edits)
}

/// `RSC-005` / `opf.package.opf_identifier_not_empty`, for an empty
/// `<dc:identifier>` that is **not** the package's unique identifier: no `id`,
/// so nothing can point at it, and a non-empty `<dc:identifier>` beside it.
///
/// [`empty_metadata_element`] never drops a `dc:identifier`, because deleting
/// the book's only one would trade "it is empty" for "it is missing". That
/// argument does not reach an extra one: with a real identifier left, deleting
/// an empty, unreferenced sibling loses nothing and the requirement still holds.
/// Found by epublift (2026-10-01) on a Calibre book carrying an empty anchor, an
/// empty extra and two real identifiers; their old repair dropped the extra.
///
/// **The empty unique-identifier anchor is never touched here.** It carries the
/// `id` the package names, and filling it, or moving the `id` to one of the real
/// identifiers, is choosing the book's identity — [`package_identifier`]'s
/// shape, which declines when there is more than one candidate.
///
/// **The findings carry neither a path nor `params`** (a Schematron assertion,
/// located at the package document only), so they cannot name the element. The
/// guard is a count instead: every empty `<dc:identifier>` draws one finding, so
/// the number of findings in the file must equal the number of empty elements
/// this fixer sees. If they differ, the detector and this fixer disagree about
/// what is empty, and it declines. Empty means epubveri's own
/// [`epubveri::xmlext::is_xml_blank`].
///
/// Measured (epubveri 0.20.0, 544 books): one book has the shape.
fn empty_extra_identifier(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let mut findings: BTreeMap<String, usize> = BTreeMap::new();
    for m in &report.messages {
        if m.rule == Some("opf.package.opf_identifier_not_empty")
            && let Some(loc) = m.location.as_deref()
        {
            *findings.entry(loc.to_string()).or_default() += 1;
        }
    }

    let mut fixes = Vec::new();
    for (opf, reported) in findings {
        let Some(text) = ws.get_text(&opf) else {
            continue;
        };
        let Some((blank, edits)) = plan_extra_identifier_drops(&text) else {
            continue;
        };
        if blank != reported || edits.is_empty() {
            continue; // the detector and this fixer disagree, or nothing is ours
        }
        let n = edits.len();
        let opf_for_apply = opf.clone();
        fixes.push(ProposedFix {
            fix_id: "fix.empty_extra_identifier",
            addresses_id: "RSC-005".to_string(),
            addresses_rule: Some("opf.package.opf_identifier_not_empty"),
            addresses_severity: addressed_severity(
                report,
                "RSC-005",
                Some("opf.package.opf_identifier_not_empty"),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!(
                "Drop {n} empty extra <dc:identifier> element{} in {opf}",
                if n == 1 { "" } else { "s" }
            ),
            rationale: "An empty <dc:identifier> with no id states nothing and nothing can refer \
                 to it, and the book keeps at least one real identifier, so the requirement for \
                 one is still met after it goes. The identifier the package names as its unique \
                 identifier is never touched here, even when it is empty: choosing the book's \
                 identity is the author's decision."
                .to_string(),
            preview: vec![Change {
                path: opf.clone(),
                note: format!("drop {n} empty <dc:identifier> without an id"),
            }],
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&opf_for_apply)
                    && let Some((_, edits)) = plan_extra_identifier_drops(&text)
                {
                    ws.set_text(&opf_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// The number of empty `<dc:identifier>` elements in the package, and the edits
/// dropping those of them that have no `id` — none at all unless a non-empty
/// identifier survives. `None` (decline) if the package does not parse.
fn plan_extra_identifier_drops(opf: &str) -> Option<(usize, Vec<MetaEdit>)> {
    let doc = parse_xml(opf)?;
    let metadata = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "metadata")?;
    let identifiers: Vec<_> = metadata
        .children()
        .filter(|n| {
            n.is_element()
                && n.tag_name().namespace() == Some(DC_ELEMENTS_NS)
                && n.tag_name().name() == "identifier"
        })
        .collect();
    let is_blank = |n: &roxmltree::Node| {
        let text: String = n
            .descendants()
            .filter(|t| t.is_text())
            .filter_map(|t| t.text())
            .collect();
        epubveri::xmlext::is_xml_blank(&text)
    };
    let blank = identifiers.iter().filter(|n| is_blank(n)).count();
    if identifiers.iter().all(is_blank) {
        return Some((blank, Vec::new())); // dropping would leave none
    }
    let edits = identifiers
        .iter()
        .filter(|n| is_blank(n) && n.attribute("id").is_none())
        .map(|n| MetaEdit {
            range: with_leading_whitespace(opf, n.range()),
            replacement: String::new(),
        })
        .collect();
    Some((blank, edits))
}

/// `range` extended back over the whitespace that preceded it, so dropping an
/// element on its own line doesn't leave the blank line behind. XML whitespace
/// only: a no-break space before the element is text, and is kept.
fn with_leading_whitespace(text: &str, range: Range<usize>) -> Range<usize> {
    let start = text[..range.start].trim_end_matches(is_xml_space).len();
    start..range.end
}

/// `RSC-005` / `navdoc.ol.empty`: an `<ol>` in the EPUB 3 navigation document has
/// no `<li>`. The repair deletes the **whole optional `<nav>`** the empty list
/// belongs to — a `landmarks` or `page-list` nav is optional, and one whose list
/// is empty states nothing, which is the argument [`empty_metadata_element`]
/// makes for an empty `<dc:*>`.
///
/// **Deleting only the `<ol>` is the wrong repair, measured rather than
/// reasoned.** It leaves the `<nav>` incomplete and produces `navdoc.nav.missing_ol`
/// (error) plus `navdoc.nav.not_flat` (warning) in place of the finding — the
/// trade every guard in this file exists to refuse.
///
/// **This fixer dispatches per file and re-derives its own target, which is the
/// dangerous shape.** The finding carries **empty `params`**, so nothing in
/// `params` says *which* `<ol>` is meant — four shapes emit the identical
/// message and only the first below is repairable, while a fifth emits nothing
/// at all and must never be acted on.
///
/// **The `Message` itself is not silent, though, and this comment used to say it
/// was.** `navdoc.ol.empty` is pushed through `push_node`, which sets
/// `element_path` — `/h:html[1]/h:body[1]/h:nav[2]/h:ol[1]` on all three shelf
/// books, naming the exact node. Reading it would remove the re-derivation
/// entirely; it is not read here, and that is a choice (see `docs/FIXERS.md`).
///
/// **What makes the choice safe is a subset property, not the predicate's
/// fidelity.** For a typed `<nav>` whose single element child is an `<ol>`,
/// upstream's `check_nav_content_model` always reaches `check_ol`, and
/// `check_ol` always reports an empty `<ol>` — so every node
/// [`plan_empty_nav_drops`] selects is one epubveri reported. That is an
/// argument about upstream's source, and it is the thing to re-check if either
/// grammar moves:
///
/// | shape | detector | here |
/// |---|---|---|
/// | optional nav, own `<ol>` empty | `navdoc.ol.empty` | repair |
/// | `toc` nav, own `<ol>` empty | `navdoc.ol.empty` | decline |
/// | empty `<ol>` nested in an `<li>` | `navdoc.ol.empty` | decline |
/// | `<nav>` with no `epub:type` | **nothing** | never act |
///
/// `ConfirmNeeded`: it is a deletion, however empty the thing deleted.
fn navdoc_empty_navs(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let docs: BTreeSet<&str> = report
        .messages
        .iter()
        .filter(|m| m.rule == Some("navdoc.ol.empty"))
        .filter_map(|m| m.location.as_deref())
        .collect();

    let mut fixes = Vec::new();
    for doc in docs {
        let Some(text) = ws.get_text(doc) else {
            continue;
        };
        let Some(edits) = plan_empty_nav_drops(&text) else {
            continue;
        };
        let n = edits.len();

        let doc_for_apply = doc.to_string();
        fixes.push(ProposedFix {
            fix_id: "fix.navdoc_empty_nav",
            addresses_id: "RSC-005".to_string(),
            addresses_rule: Some("navdoc.ol.empty"),
            addresses_severity: addressed_severity(report, "RSC-005", Some("navdoc.ol.empty")),
            tier: Tier::ConfirmNeeded,
            title: format!(
                "Drop {n} optional <nav> element(s) with an empty list in {doc}"
            ),
            rationale:
                "A landmarks or page-list nav is optional, and one whose <ol> holds no <li>                  states nothing — there is no entry in it to lose. The whole <nav> goes rather                  than just the list, because a <nav> without an <ol> is itself invalid. The toc                  nav is never touched, nor is a list nested inside an <li>, nor a nav carrying a                  heading or an id."
                    .to_string(),
            preview: vec![Change {
                path: doc.to_string(),
                note: format!("drop {n} optional <nav> element(s) whose <ol> is empty"),
            }],
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&doc_for_apply)
                    && let Some(edits) = plan_empty_nav_drops(&text)
                {
                    ws.set_text(&doc_for_apply, apply_edits(&text, edits));
                }
            }),
        });
    }
    fixes
}

/// The `epub:type` namespace, matched by URI rather than by the `epub:` prefix —
/// a document is free to bind it to any prefix it likes.
const EPUB_OPS_NS: &str = "http://www.idpf.org/2007/ops";

/// Deletions for every optional `<nav>` whose own `<ol>` is empty.
/// `None` (decline) if the document won't parse or nothing qualifies.
///
/// Every condition below is a decline the spec argues for; see
/// `docs/FIXERS.md`. The order is deliberate — the document-level check comes
/// first, because a book with no `toc` nav has a larger defect than this one and
/// repairing around it is not this fixer's business.
fn plan_empty_nav_drops(text: &str) -> Option<Vec<MetaEdit>> {
    let prepared = prepare_content_doc(text);
    let doc = prepared.parse()?;

    let nav_type = |n: &roxmltree::Node| -> Option<String> {
        n.attribute((EPUB_OPS_NS, "type")).map(str::to_string)
    };

    let navs: Vec<_> = doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "nav")
        .collect();

    // No `toc` nav to survive the deletion: leave the whole document alone.
    if !navs.iter().any(|n| nav_type(n).as_deref() == Some("toc")) {
        return None;
    }

    let mut edits = Vec::new();
    for nav in &navs {
        // An untyped <nav> has an unrestricted content model, so the detector
        // never reports its list. Acting on one would be repairing something
        // nothing reported — the file-dispatch trap this fixer is shaped like.
        let Some(ty) = nav_type(nav) else {
            continue;
        };
        // The table of contents is required; dropping it produces
        // `navdoc.document.missing_toc` in place of this finding.
        if ty == "toc" {
            continue;
        }
        // Exactly one element child, and it is the `<ol>`. This single
        // destructuring carries two of the spec's declines at once:
        //
        // - **a heading.** `<nav><h2>Landmarks</h2><ol></ol></nav>` has two
        //   element children. The heading is visible text, so two repairs exist
        //   — drop the nav, or fill the list — and it is not determinate.
        // - **anything else the content model allows**, which would be lost.
        let children: Vec<_> = nav.children().filter(|c| c.is_element()).collect();
        let [only] = children.as_slice() else {
            continue;
        };
        if only.tag_name().name() != "ol" {
            continue;
        }
        // The nav's OWN list, never one nested inside an `<li>`: the nested
        // shape draws the identical message, and there the whole-`<nav>`
        // deletion would remove a populated table of contents.
        if only
            .children()
            .any(|c| c.is_element() && c.tag_name().name() == "li")
        {
            continue;
        }
        // Anything in the deleted subtree may be the target of a fragment link
        // from anywhere in the book. Stricter than a reference scan and accepted
        // as such: the subtree is two elements.
        if nav
            .descendants()
            .filter(|n| n.is_element())
            .any(|n| n.attr_no_ns("id").is_some())
        {
            continue;
        }
        edits.push(MetaEdit {
            range: with_leading_whitespace(text, prepared.unshift(nav.range())),
            replacement: String::new(),
        });
    }
    (!edits.is_empty()).then_some(edits)
}

/// `PKG-006`: the archive carries a `mimetype` entry, but not first. OCF wants
/// it first and stored so a reader can identify the file from its opening bytes.
///
/// Dispatches on the bare `id` — `PKG-006` has no `rule` sub-code and needs
/// none: it says one thing, and its subject is the container itself, so unlike
/// `OPF-073` there is nothing to disambiguate.
///
/// The only fixer that touches **no content at all**: not one byte of any entry,
/// `mimetype` included. Only its position and compression method change, and OCF
/// allows exactly one answer for both. Pure `AutoSafe`.
///
/// Through 0.3.2 the writer did this unconditionally, repairing the defect as a
/// side effect of producing output — no proposal, no approval. The writer now
/// preserves packaging, and this proposes the repair in the open.
/// `PKG-007`'s rule for a `mimetype` entry that is first but compressed.
const MIMETYPE_NOT_STORED: &str = "ocf.mimetype.not_stored_uncompressed";
/// `PKG-006`'s rule: the `mimetype` entry is not the first.
const MIMETYPE_NOT_FIRST: &str = "ocf.mimetype.not_first_entry";
/// `PKG-005`'s rule: the `mimetype` entry's ZIP header has an extra field.
const MIMETYPE_EXTRA_FIELD: &str = "ocf.mimetype.extra_field";

fn mimetype_packaging(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // PKG-006 (not first), PKG-007 `not_stored_uncompressed` (first but
    // compressed) and PKG-005 (an extra field in its ZIP header) are repaired
    // by the same edit: re-emit `mimetype` first, stored, with its own header
    // fields but no local extra field. The largest change present leads.
    // PKG-007's other rule, `wrong_content`, is about the bytes, which this
    // edit writes unchanged, so it is not read here.
    let id = [
        ("PKG-006", MIMETYPE_NOT_FIRST),
        ("PKG-007", MIMETYPE_NOT_STORED),
        ("PKG-005", MIMETYPE_EXTRA_FIELD),
    ]
    .into_iter()
    .find(|(_, rule)| report.messages.iter().any(|m| m.rule == Some(*rule)));
    let Some((id, rule)) = id else {
        return Vec::new();
    };
    // Nothing to move — and we will not invent a mimetype, since that asserts
    // what the file *is* rather than repairing how it is packaged.
    if ws.get_text("mimetype").is_none() {
        return Vec::new();
    }
    let (title, note) = if id == "PKG-006" {
        (
            "Move the `mimetype` entry first in the container, stored uncompressed",
            "move to the first entry in the ZIP and store it uncompressed (contents unchanged)",
        )
    } else if id == "PKG-007" {
        (
            "Store the `mimetype` entry uncompressed",
            "store the entry uncompressed, still first (contents unchanged)",
        )
    } else {
        (
            "Rewrite the `mimetype` entry's ZIP header without its extra field",
            "write the entry's header without the extra field (contents unchanged)",
        )
    };

    vec![ProposedFix {
        fix_id: "fix.mimetype_packaging",
        addresses_id: id.to_string(),
        addresses_rule: Some(rule),
        addresses_severity: addressed_severity(report, id, Some(rule)),
        tier: Tier::AutoSafe,
        title: title.to_string(),
        rationale: "OCF requires the `mimetype` entry to be the archive's first entry, stored \
             uncompressed, with no extra field in its ZIP header, so a reading system can identify \
             the file from its opening bytes at a fixed offset. This changes no content \
             whatsoever — not one byte of any entry, `mimetype` included — only where that entry \
             sits, how it is compressed and what its header carries. Every other entry keeps its \
             original order, bytes and compression."
            .to_string(),
        preview: vec![Change {
            path: "mimetype".to_string(),
            note: note.to_string(),
        }],
        apply_fn: Box::new(move |ws: &mut Workspace| ws.repackage_mimetype()),
    }]
}

/// `PKG-007`'s rule for a `mimetype` entry whose bytes are not exactly
/// `application/epub+zip`.
const MIMETYPE_WRONG_CONTENT: &str = "ocf.mimetype.wrong_content";

/// The only content OCF allows in the `mimetype` entry.
const EPUB_MEDIA_TYPE: &str = "application/epub+zip";

/// Whether `text`, the `mimetype` entry decoded as UTF-8, still names the
/// EPUB media type: after one leading BOM (Encoding's *UTF-8 decode*) and
/// leading and trailing HTTP whitespace (MIME Sniffing's *parse a MIME
/// type*) are removed, it equals `application/epub+zip` ASCII
/// case-insensitively (type and subtype are case-insensitive, RFC 6838
/// §4.2). A lossy decode's U+FFFD never matches.
fn names_the_epub_media_type(text: &str) -> bool {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let http_ws = |c: char| matches!(c, '\t' | '\n' | '\r' | ' ');
    text.trim_matches(http_ws)
        .eq_ignore_ascii_case(EPUB_MEDIA_TYPE)
}

/// `PKG-007` / `ocf.mimetype.wrong_content`: the `mimetype` entry names
/// `application/epub+zip` but not in exactly those bytes (a BOM, a trailing
/// newline, a leading space, upper case). The repair writes the exact string;
/// another media type is declined. Where the entry sits and how it is
/// compressed are `fix.mimetype_packaging`'s. See `docs/FIXERS.md`.
fn mimetype_content(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    if !report
        .messages
        .iter()
        .any(|m| m.id == "PKG-007" && m.rule == Some(MIMETYPE_WRONG_CONTENT))
    {
        return Vec::new();
    }
    let Some(text) = ws.get_text("mimetype") else {
        return Vec::new();
    };
    if text == EPUB_MEDIA_TYPE || !names_the_epub_media_type(&text) {
        return Vec::new();
    }
    vec![ProposedFix {
        fix_id: "fix.mimetype_content",
        addresses_id: "PKG-007".to_string(),
        addresses_rule: Some(MIMETYPE_WRONG_CONTENT),
        addresses_severity: addressed_severity(report, "PKG-007", Some(MIMETYPE_WRONG_CONTENT)),
        tier: Tier::ConfirmNeeded,
        title: "Write the `mimetype` entry as exactly `application/epub+zip`".to_string(),
        rationale: format!(
            "OCF requires the `mimetype` entry to hold exactly the ASCII string \
             `application/epub+zip`, with no BOM, whitespace or newline. This one holds {text:?}: \
             the same media type, since decoding drops a leading BOM, parsing a media type \
             drops surrounding whitespace, and type and subtype are case-insensitive. Only \
             these bytes change; the entry's place and compression stay."
        ),
        preview: vec![Change {
            path: "mimetype".to_string(),
            note: format!("{text:?} → \"{EPUB_MEDIA_TYPE}\""),
        }],
        apply_fn: Box::new(|ws: &mut Workspace| {
            ws.set_bytes("mimetype", EPUB_MEDIA_TYPE.as_bytes().to_vec())
        }),
    }]
}

/// `RSC-028`'s rule for an XML file, other than the package document, that
/// declares an encoding other than UTF-8.
const XML_DECLARED_NON_UTF8: &str = "xml.encoding.declared_non_utf8";

/// `RSC-028`'s rule for the package document doing the same.
const OPF_DECLARED_NON_UTF8: &str = "opf.encoding.declared_non_utf8";

/// What `fix.charset_label` / `fix.charset_transcode` would write for one
/// file, and which of the two it is.
#[derive(Debug, Clone, PartialEq, Eq)]
enum CharsetPlan {
    /// Every byte is ASCII: only the label changes, and the label of each of
    /// `metas` `<meta>` tags that named the same encoding.
    Label { metas: usize },
    /// Single-byte text, not UTF-8: transcoded. `sample` quotes the first
    /// decoded non-ASCII characters in context, for the preview.
    Transcode { sample: String, metas: usize },
}

/// The byte span of the declared label: inside `@charset "…";` for a
/// stylesheet (CSS Syntax 3's byte-exact form, `styloria::charset_rule`), or
/// the `encoding` pseudo-attribute's value in an XML declaration at the very
/// start. `None` if there is no such declaration.
fn charset_label_span(bytes: &[u8], css: bool) -> Option<Range<usize>> {
    if css {
        let label = styloria::charset_rule(bytes)?;
        let start = b"@charset \"".len();
        return Some(start..start + label.len());
    }
    let head = &bytes[..bytes.len().min(1024)];
    let rest = head.strip_prefix(b"<?xml")?;
    let end = rest.windows(2).position(|w| w == b"?>")?;
    let decl = &rest[..end];
    let ws = |b: &u8| matches!(b, b' ' | b'\t' | b'\r' | b'\n');
    let at = decl
        .windows(9)
        .position(|w| ws(&w[0]) && &w[1..] == b"encoding")?
        + 9;
    let mut i = at;
    while decl.get(i).is_some_and(ws) {
        i += 1;
    }
    if decl.get(i) != Some(&b'=') {
        return None;
    }
    i += 1;
    while decl.get(i).is_some_and(ws) {
        i += 1;
    }
    let quote = *decl.get(i).filter(|q| matches!(q, b'"' | b'\''))?;
    let close = decl[i + 1..].iter().position(|&b| b == quote)? + i + 1;
    let offset = b"<?xml".len();
    Some(offset + i + 1..offset + close)
}

/// The spans, in `text`, of the encoding labels in `<meta charset>` and
/// `Content-Type` `<meta http-equiv>` tags that name `declared`: the edit
/// rewrites them as `utf-8` with the declaration, so that no tag is left
/// saying something false. A tag that names UTF-8 is left as it is. `None`
/// (declined) if the document does not parse, if a tag names another
/// encoding or a label the Encoding Standard does not know, or if a value to
/// edit is not spelled in the source as it reads (a character reference).
fn meta_charset_spans(text: &str, declared: styloria::Encoding) -> Option<Vec<Range<usize>>> {
    let prepared = prepare_content_doc(text);
    let doc = prepared.parse()?;
    let mut spans = Vec::new();
    // The label at `within` of an attribute's value, as a span in `text`.
    let mut take = |attr: roxmltree::Attribute, within: Range<usize>| -> Option<()> {
        let label = attr.value().get(within.clone())?;
        let encoding = styloria::Encoding::for_label(label)?;
        if encoding == styloria::Encoding::UTF_8 {
            return Some(());
        }
        if encoding != declared {
            return None;
        }
        let value = attr_value_span(text, prepared.unshift(attr.range()))?;
        if text.get(value.clone())? != attr.value() {
            return None;
        }
        spans.push(value.start + within.start..value.start + within.end);
        Some(())
    };
    for n in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "meta")
    {
        for attr in n.attributes().filter(|a| a.namespace().is_none()) {
            if attr.name() == "charset" {
                take(attr, 0..attr.value().len())?;
            }
        }
        let content_type = n.attribute("http-equiv").is_some_and(|h| {
            h.trim_matches(is_xml_space)
                .eq_ignore_ascii_case("content-type")
        });
        if !content_type {
            continue;
        }
        let Some(attr) = n
            .attributes()
            .find(|a| a.namespace().is_none() && a.name() == "content")
        else {
            continue;
        };
        let value = attr.value();
        let Some(at) = value.to_ascii_lowercase().find("charset=") else {
            continue;
        };
        let start = at + "charset=".len();
        let end = value[start..].find(';').map_or(value.len(), |i| start + i);
        let skip = |c: char| c.is_ascii_whitespace() || c == '"' || c == '\'';
        let label = &value[start..end];
        let lead = label.len() - label.trim_start_matches(skip).len();
        let trail = label.len() - label.trim_end_matches(skip).len();
        take(attr, start + lead..end - trail)?;
    }
    // In document order already, as `descendants` and `attributes` are.
    Some(spans)
}

/// Whether `label` names a Windows code page by its own name
/// (`windows-1252`, `cp1252`, `x-cp1252`), not by an alias the Encoding
/// Standard maps to one (`ISO-8859-1` and `latin1` are windows-1252 there,
/// ISO-8859-1 in an XML parser).
fn is_windows_label(label: &str) -> bool {
    let lower = label
        .trim_matches(|c: char| c.is_ascii_whitespace())
        .to_ascii_lowercase();
    ["windows-", "x-cp", "cp"].iter().any(|p| {
        lower
            .strip_prefix(p)
            .and_then(|n| n.strip_prefix("125"))
            .is_some_and(|d| matches!(d.as_bytes(), [b'0'..=b'8']))
    })
}

/// The plan for one reported file, and the bytes it would write; `None`
/// declines. `expected` is the label the finding named (`params[0]`), if it
/// carries one. The cases are in `docs/FIXERS.md`.
fn plan_charset(
    bytes: &[u8],
    file: &str,
    expected: Option<&str>,
) -> Option<(CharsetPlan, Vec<u8>)> {
    // A byte order mark is declined by construction: both declarations
    // must start the file, and a BOM before one stops it from counting.
    let css = crate::workspace::is_stylesheet(file);
    let span = charset_label_span(bytes, css)?;
    // Everything up to the label is ASCII, so it sits at the same offsets in
    // the decoded text.
    if !bytes[..span.end].is_ascii() {
        return None;
    }
    let label = std::str::from_utf8(&bytes[span.clone()]).ok()?;
    if expected.is_some_and(|e| e != label) {
        return None;
    }
    let encoding = styloria::Encoding::for_label(label)?;
    if matches!(
        encoding.name(),
        "UTF-16BE" | "UTF-16LE" | "replacement" | "ISO-2022-JP"
    ) {
        return None;
    }
    let splice = |text: &[u8]| {
        let mut out = text[..span.start].to_vec();
        out.extend_from_slice(b"UTF-8");
        out.extend_from_slice(&text[span.end..]);
        out
    };
    // The `<meta>` tags naming the same encoding are rewritten with it.
    let with_metas = |out: Vec<u8>| -> Option<(Vec<u8>, usize)> {
        if !is_markup_entry(file) {
            return Some((out, 0));
        }
        let text = String::from_utf8(out).ok()?;
        let spans = meta_charset_spans(&text, encoding)?;
        let n = spans.len();
        let mut edited = text;
        for r in spans.into_iter().rev() {
            edited.replace_range(r, "utf-8");
        }
        Some((edited.into_bytes(), n))
    };
    if bytes.is_ascii() {
        let (out, metas) = with_metas(splice(bytes))?;
        return Some((CharsetPlan::Label { metas }, out));
    }
    // 0x80–0x9F: windows-1252 in the Encoding Standard, C1 controls in an
    // XML parser's ISO-8859-1. Only a Windows code page's own name settles it.
    if std::str::from_utf8(bytes).is_ok()
        || (!is_windows_label(label) && bytes.iter().any(|b| (0x80..=0x9F).contains(b)))
    {
        return None;
    }
    // No BOM, so the protocol label decides: the file decoded with its own.
    // The multi-byte legacy encodings fail here, as `Unsupported`: styloria
    // decodes them only with its `legacy-cjk` feature, which nothing in our
    // tree enables (`legacy_cjk_stays_undecoded` pins it).
    let decoded = styloria::decode_stylesheet(bytes, Some(label), None).ok()?;
    // A C1 control here is a byte the code page leaves undefined (0x81,
    // 0x8D, … in windows-1252), which the Encoding Standard passes through.
    if !decoded.lossless
        || decoded
            .text
            .chars()
            .any(|c| ('\u{80}'..='\u{9f}').contains(&c))
    {
        return None;
    }
    let sample = charset_sample(&decoded.text);
    let (out, metas) = with_metas(splice(decoded.text.as_bytes()))?;
    Some((CharsetPlan::Transcode { sample, metas }, out))
}

/// The first non-ASCII characters of `text` with a few characters of
/// context, quoted, so a reader can tell whether the decode is right.
fn charset_sample(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let Some(first) = chars.iter().position(|c| !c.is_ascii()) else {
        return String::new();
    };
    let start = chars[..first]
        .iter()
        .rposition(|c| c.is_whitespace() || matches!(c, '>' | '"' | '\''))
        .map_or(first.saturating_sub(12), |i| i + 1)
        .max(first.saturating_sub(24));
    let end = chars[first..]
        .iter()
        .position(|c| c.is_whitespace() || matches!(c, '<' | '"' | '\''))
        .map_or(chars.len(), |i| first + i)
        .min(first + 24);
    format!("{:?}", chars[start..end].iter().collect::<String>())
}

/// The reported files: file -> (id, rule, the label the finding named).
type CharsetFindings = BTreeMap<String, (&'static str, Option<&'static str>, Option<String>)>;

/// (transcode?, id, rule) -> the files, one proposal each.
type CharsetGroups =
    BTreeMap<(bool, &'static str, Option<&'static str>), Vec<(String, CharsetPlan)>>;

/// `CSS-004`'s two rules.
const CSS_CHARSET_NOT_UTF: &str = "css.charset.not_utf8_or_utf16";
const CSS_ENCODING_UTF32: &str = "css.encoding.utf32";

fn charset_findings(report: &Report) -> CharsetFindings {
    let mut out = CharsetFindings::new();
    for m in &report.messages {
        let key = match (m.id, m.rule) {
            ("CSS-004", Some(CSS_CHARSET_NOT_UTF | CSS_ENCODING_UTF32)) => (m.id, m.rule, None),
            ("RSC-028", Some(XML_DECLARED_NON_UTF8 | OPF_DECLARED_NON_UTF8)) => {
                (m.id, m.rule, m.params.first().cloned())
            }
            _ => continue,
        };
        if let Some(file) = m.location.as_deref() {
            out.insert(file.to_string(), key);
        }
    }
    out
}

/// `CSS-004` and `RSC-028` (`declared_non_utf8`): a stylesheet or an XML
/// file that declares a legacy encoding. `fix.charset_label` (AutoSafe)
/// rewrites the label of an all-ASCII file; `fix.charset_transcode`
/// (ConfirmNeeded) transcodes single-byte text that is not UTF-8. One
/// proposal per fixer and finding key.
fn charset_fixes(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let findings = charset_findings(report);
    let mut planned: BTreeMap<String, (CharsetPlan, Vec<u8>)> = BTreeMap::new();
    for (file, (_, _, expected)) in &findings {
        if let Some(p) = ws
            .raw(file)
            .and_then(|b| plan_charset(b, file, expected.as_deref()))
        {
            planned.insert(file.clone(), p);
        }
    }

    let mut groups: CharsetGroups = BTreeMap::new();
    for (file, (plan, _)) in planned {
        let (id, rule, _) = findings[&file];
        let transcode = matches!(plan, CharsetPlan::Transcode { .. });
        groups
            .entry((transcode, id, rule))
            .or_default()
            .push((file, plan));
    }
    groups
        .into_iter()
        .map(|((transcode, id, rule), files)| charset_proposal(report, transcode, id, rule, files))
        .collect()
}

/// The preview's mention of the `<meta>` tags rewritten with the label.
fn metas_note(n: usize) -> String {
    match n {
        0 => String::new(),
        1 => ", and the `<meta>` that names the same encoding".to_string(),
        n => format!(", and the {n} `<meta>` tags that name the same encoding"),
    }
}

fn charset_proposal(
    report: &Report,
    transcode: bool,
    id: &'static str,
    rule: Option<&'static str>,
    files: Vec<(String, CharsetPlan)>,
) -> ProposedFix {
    let n = files.len();
    let s = if n == 1 { "" } else { "s" };
    let preview = files
        .iter()
        .take(6)
        .map(|(file, plan)| Change {
            path: file.clone(),
            note: match plan {
                CharsetPlan::Label { metas } => format!(
                    "declare UTF-8 (every byte is ASCII, so no other byte changes){}",
                    metas_note(*metas)
                ),
                CharsetPlan::Transcode { sample, metas } => format!(
                    "decode with the declared encoding and write as UTF-8{}; reads {sample}",
                    metas_note(*metas)
                ),
            },
        })
        .collect();
    let names: Vec<String> = files.into_iter().map(|(f, _)| f).collect();
    let (fix_id, tier, title, rationale) = if transcode {
        (
            "fix.charset_transcode",
            Tier::ConfirmNeeded,
            format!("Transcode {n} file{s} from the declared legacy encoding to UTF-8"),
            "EPUB requires UTF-8 (or, for a stylesheet, UTF-16). This file declares a single-byte \
             legacy encoding, and its bytes are not valid UTF-8, so the declaration is what they \
             are in. Each byte is decoded as the declared encoding says and the text is written \
             as UTF-8, with the declaration (and any `<meta>` naming the same encoding) changed \
             to match; the text itself does not change. \
             Check the quoted words: if they read wrong, the declaration was wrong and this \
             should be declined.",
        )
    } else {
        (
            "fix.charset_label",
            Tier::AutoSafe,
            format!("Declare UTF-8 in {n} file{s} whose bytes are all ASCII"),
            "EPUB requires UTF-8 (or, for a stylesheet, UTF-16). This file declares a legacy \
             encoding, but every byte in it is ASCII, which that encoding and UTF-8 read the same \
             way. Only the label changes, to `UTF-8`, with any `<meta>` that names the same \
             encoding; no other byte does.",
        )
    };
    let apply_names = names.clone();
    ProposedFix {
        fix_id,
        addresses_id: id.to_string(),
        addresses_rule: rule,
        addresses_severity: addressed_severity(report, id, rule),
        tier,
        title,
        rationale: rationale.to_string(),
        preview,
        apply_fn: Box::new(move |ws: &mut Workspace| {
            for file in &apply_names {
                // Re-planned on the bytes as they are now (the label was
                // checked against the finding when planning).
                if let Some((_, out)) = ws.raw(file).and_then(|b| plan_charset(b, file, None)) {
                    ws.set_bytes(file, out);
                }
            }
        }),
    }
}

/// The root elements whose `version` attribute has one allowed value: the
/// rule, the element's namespace and local name, and the value.
const FIXED_VERSIONS: [(&str, &str, &str, &str); 2] = [
    (
        "ncx.schema_violation",
        "http://www.daisy.org/z3986/2005/ncx/",
        "ncx",
        "2005-1",
    ),
    (
        "ocf.container.schema_violation",
        "urn:oasis:names:tc:opendocument:xmlns:container",
        "container",
        "1.0",
    ),
];

/// Where to insert ` version="…"` in `text`: right after the root element's
/// qualified name, if the root is `ns`/`local` and has no `version`.
fn fixed_version_insert_at(text: &str, ns: &str, local: &str) -> Option<usize> {
    let doc = parse_xml(text)?;
    let root = doc.root_element();
    if root.tag_name().namespace() != Some(ns)
        || root.tag_name().name() != local
        || root
            .attributes()
            .any(|a| a.namespace().is_none() && a.name() == "version")
    {
        return None;
    }
    let start = root.range().start;
    let tag = text.get(start..)?.strip_prefix('<')?;
    let qname = tag
        .find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
        .unwrap_or(tag.len());
    Some(start + 1 + qname)
}

/// `RSC-005`, `missing_attribute` `version` on `<ncx>` or `<container>`:
/// add the one value each grammar allows (`2005-1`, `1.0`). See
/// `docs/FIXERS.md`.
fn fixed_version_attributes(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let mut fixes = Vec::new();
    for (rule, ns, local, value) in FIXED_VERSIONS {
        let files: BTreeSet<&str> = report
            .messages
            .iter()
            .filter(|m| is_schema_violation(m, rule, ViolationKind::MissingAttribute))
            .filter(|m| m.params == [local, "version"])
            .filter_map(|m| m.location.as_deref())
            .collect();
        for file in files {
            let Some(text) = ws.get_text(file) else {
                continue;
            };
            if fixed_version_insert_at(&text, ns, local).is_none() {
                continue;
            }
            let file = file.to_string();
            let apply_file = file.clone();
            fixes.push(ProposedFix {
                fix_id: "fix.fixed_version_attribute",
                addresses_id: "RSC-005".to_string(),
                addresses_rule: Some(rule),
                addresses_severity: addressed_severity(report, "RSC-005", Some(rule)),
                tier: Tier::AutoSafe,
                title: format!("Add version=\"{value}\" to <{local}> in {file}"),
                rationale: format!(
                    "The grammar requires a `version` on `<{local}>`, and allows one value: \
                     `{value}`. It is added; nothing else changes."
                ),
                preview: vec![Change {
                    path: file,
                    note: format!("add version=\"{value}\" to <{local}>"),
                }],
                apply_fn: Box::new(move |ws: &mut Workspace| {
                    if let Some(text) = ws.get_text(&apply_file)
                        && let Some(at) = fixed_version_insert_at(&text, ns, local)
                    {
                        let mut out = text;
                        out.insert_str(at, &format!(" version=\"{value}\""));
                        ws.set_text(&apply_file, out);
                    }
                }),
            });
        }
    }
    fixes
}

/// The NCX media type, which `<spine toc>` must name.
const NCX_MEDIA_TYPE: &str = "application/x-dtbncx+xml";

/// The edit that points `<spine toc>` at the manifest's one NCX, and that
/// NCX's id: insert `toc` if absent, or rewrite its value. `None` (decline)
/// if there is no NCX item or more than one, not exactly one `<spine>`, or
/// the value's source spelling is not its value.
fn spine_toc_edit(opf: &str) -> Option<(MetaEdit, String)> {
    let doc = parse_xml(opf)?;
    let ncx: Vec<&str> = doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
        .filter(|n| {
            n.attr_no_ns("media-type")
                .map(|t| t.trim_matches(is_xml_space))
                == Some(NCX_MEDIA_TYPE)
        })
        .filter_map(|n| n.attr_no_ns("id"))
        .collect();
    let [ncx_id] = ncx.as_slice() else {
        return None;
    };
    let spines: Vec<_> = doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "spine")
        .collect();
    let [spine] = spines.as_slice() else {
        return None;
    };
    let edit = match spine
        .attributes()
        .find(|a| a.namespace().is_none() && a.name() == "toc")
    {
        None => {
            let at = spine.range().start + 1 + spine_qname_len(opf, spine.range().start)?;
            MetaEdit {
                range: at..at,
                replacement: format!(" toc=\"{ncx_id}\""),
            }
        }
        Some(attr) => {
            let span = attr_value_span(opf, attr.range())?;
            if opf.get(span.clone())? != attr.value() {
                return None;
            }
            MetaEdit {
                range: span,
                replacement: (*ncx_id).to_string(),
            }
        }
    };
    Some((edit, (*ncx_id).to_string()))
}

/// The length of the qualified name of the start tag at `start` (`<spine`,
/// `<opf:spine`).
fn spine_qname_len(text: &str, start: usize) -> Option<usize> {
    let tag = text.get(start..)?.strip_prefix('<')?;
    Some(
        tag.find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
            .unwrap_or(tag.len()),
    )
}

/// `RSC-005` `opf.spine.missing_toc_epub2`, `OPF-049`
/// `opf.spine.toc_idref_not_in_manifest`, `OPF-050`
/// `opf.spine.toc_media_type_not_ncx`: `<spine toc>` missing,
/// naming nothing, or naming an item that is not an NCX, while the manifest
/// holds exactly one NCX. `toc` is pointed at it. See `docs/FIXERS.md`.
fn spine_toc(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let Some(opf_path) = opf_path(ws) else {
        return Vec::new();
    };
    let Some(m) = report.messages.iter().find(|m| {
        m.location.as_deref() == Some(opf_path.as_str())
            && matches!(
                (m.id, m.rule),
                ("RSC-005", Some("opf.spine.missing_toc_epub2"))
                    | ("OPF-049", Some("opf.spine.toc_idref_not_in_manifest"))
                    | ("OPF-050", Some("opf.spine.toc_media_type_not_ncx"))
            )
    }) else {
        return Vec::new();
    };
    let Some(opf) = ws.get_text(&opf_path) else {
        return Vec::new();
    };
    let Some((edit, ncx_id)) = spine_toc_edit(&opf) else {
        return Vec::new();
    };
    let (id, rule) = (m.id, m.rule);
    let note = if edit.range.is_empty() {
        format!("spine: add toc=\"{ncx_id}\"")
    } else {
        format!("spine: point toc at \"{ncx_id}\"")
    };
    let apply_path = opf_path.clone();
    vec![ProposedFix {
        fix_id: "fix.spine_toc",
        addresses_id: id.to_string(),
        addresses_rule: rule,
        addresses_severity: addressed_severity(report, id, rule),
        tier: Tier::ConfirmNeeded,
        title: format!("Point the spine's toc at the NCX \"{ncx_id}\""),
        rationale: "The spine's `toc` attribute names the book's NCX, the table of contents an \
                    EPUB 2 reader shows. Here it is missing or names something else, and the \
                    manifest holds exactly one NCX, so that is the only value that is true. A \
                    reader that showed no table of contents will now show the NCX's."
            .to_string(),
        preview: vec![Change {
            path: opf_path,
            note,
        }],
        apply_fn: Box::new(move |ws: &mut Workspace| {
            if let Some(text) = ws.get_text(&apply_path)
                && let Some((edit, _)) = spine_toc_edit(&text)
            {
                ws.set_text(&apply_path, apply_edits(&text, vec![edit]));
            }
        }),
    }]
}

/// Which reserved file an item may name, by the finding that reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reserved {
    /// `OPF-099`: the package document itself.
    PackageDocument,
    /// `SPEC-006`: `mimetype`.
    Mimetype,
    /// `PKG-025`: a file inside `META-INF/`.
    MetaInf,
}

/// The `<item>` elements to delete from `opf`, with the file each names:
/// those whose `href` names a reserved file a finding reported (`targets`),
/// and whose id nothing else in the package document names. `None` if the
/// OPF does not parse.
fn reserved_item_drops(
    opf: &str,
    opf_path: &str,
    targets: &BTreeSet<String>,
) -> Option<Vec<(Range<usize>, String)>> {
    let doc = parse_xml(opf)?;
    let items: Vec<_> = doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
        .collect();
    let mut out = Vec::new();
    for item in &items {
        let (Some(id), Some(href)) = (item.attr_no_ns("id"), item.attr_no_ns("href")) else {
            continue;
        };
        let Some(target) = resolve_against(opf_path, href) else {
            continue;
        };
        if !targets.contains(&target) {
            continue;
        }
        // Any other attribute with the value counts, so a second item with
        // the same id declines it too.
        let named_elsewhere = doc.descendants().filter(|n| n.is_element()).any(|n| {
            n.attributes().any(|a| {
                !(n == *item && a.name() == "id")
                    && (a.value() == id
                        || a.value().strip_prefix('#') == Some(id)
                        || a.value().split_ascii_whitespace().any(|t| t == id))
            })
        });
        if named_elsewhere {
            continue;
        }
        out.push((item.range(), target));
    }
    Some(out)
}

/// [`reserved_manifest_items`]'s three rules.
const ITEM_IS_PACKAGE: &str = "opf.manifest_item.references_package";
const ITEM_IS_MIMETYPE: &str = "opf.manifest.mimetype_listed";
const ITEM_IN_META_INF: &str = "ocf.meta_inf.publication_resource";

/// `OPF-099`, `SPEC-006`, `PKG-025`: the manifest declares the package
/// document, `mimetype`, or a file in `META-INF/`. The `<item>` is deleted
/// where nothing names it; the file stays. See `docs/FIXERS.md`.
fn reserved_manifest_items(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let Some(opf_path) = opf_path(ws) else {
        return Vec::new();
    };
    let mut targets: BTreeMap<String, Reserved> = BTreeMap::new();
    for m in &report.messages {
        match m.rule {
            Some(ITEM_IS_PACKAGE) => {
                targets.insert(opf_path.clone(), Reserved::PackageDocument);
            }
            Some(ITEM_IS_MIMETYPE) => {
                targets.insert("mimetype".to_string(), Reserved::Mimetype);
            }
            Some(ITEM_IN_META_INF) => {
                if let Some(file) = m.location.as_deref() {
                    targets.insert(file.to_string(), Reserved::MetaInf);
                }
            }
            _ => {}
        }
    }
    if targets.is_empty() {
        return Vec::new();
    }
    let Some(opf) = ws.get_text(&opf_path) else {
        return Vec::new();
    };
    let keys: BTreeSet<String> = targets.keys().cloned().collect();
    let Some(drops) = reserved_item_drops(&opf, &opf_path, &keys) else {
        return Vec::new();
    };
    let mut by_kind: BTreeMap<(&'static str, &'static str), Vec<String>> = BTreeMap::new();
    for (_, target) in &drops {
        if any_entry_references(ws, target, &opf_path) {
            continue;
        }
        let id = match targets[target] {
            Reserved::PackageDocument => ("OPF-099", ITEM_IS_PACKAGE),
            Reserved::Mimetype => ("SPEC-006", ITEM_IS_MIMETYPE),
            Reserved::MetaInf => ("PKG-025", ITEM_IN_META_INF),
        };
        by_kind.entry(id).or_default().push(target.clone());
    }
    by_kind
        .into_iter()
        .map(|((id, rule), files)| {
            let apply_path = opf_path.clone();
            let apply_targets: BTreeSet<String> = files.iter().cloned().collect();
            ProposedFix {
                fix_id: "fix.reserved_manifest_item",
                addresses_id: id.to_string(),
                addresses_rule: Some(rule),
                addresses_severity: addressed_severity(report, id, Some(rule)),
                tier: Tier::AutoSafe,
                title: format!(
                    "Drop the manifest item for {}, which is not a publication resource",
                    files.join(", ")
                ),
                rationale: "OCF keeps the package document, `mimetype` and the files in \
                            `META-INF/` out of the publication's resources, and this manifest \
                            declares one of them. Nothing names the item, so the declaration is \
                            dropped; the file itself stays where it is."
                    .to_string(),
                preview: files
                    .iter()
                    .map(|f| Change {
                        path: opf_path.clone(),
                        note: format!("manifest: drop the item for \"{f}\""),
                    })
                    .collect(),
                apply_fn: Box::new(move |ws: &mut Workspace| {
                    if let Some(text) = ws.get_text(&apply_path)
                        && let Some(drops) = reserved_item_drops(&text, &apply_path, &apply_targets)
                    {
                        let edits = drops
                            .into_iter()
                            .map(|(range, _)| MetaEdit {
                                range,
                                replacement: String::new(),
                            })
                            .collect();
                        ws.set_text(&apply_path, apply_edits(&text, edits));
                    }
                }),
            }
        })
        .collect()
}

/// Whether `v` is `CCYY-MM-DDThh:mm:ss+00:00`, the one spelling of a UTC
/// `dcterms:modified` other than `…Z`.
fn is_modified_plus_zero(v: &str) -> bool {
    let b = v.as_bytes();
    b.len() == 25
        && v.ends_with("+00:00")
        && b.iter().enumerate().take(19).all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            10 => *c == b'T',
            13 | 16 => *c == b':',
            _ => c.is_ascii_digit(),
        })
}

/// The span of `+00:00` in the one `<meta property="dcterms:modified">`
/// whose trimmed text is `value`. `None` if there is not exactly one, or its
/// text is not spelled in the source as it reads.
fn modified_offset_span(opf: &str, value: &str) -> Option<Range<usize>> {
    let doc = parse_xml(opf)?;
    let metas: Vec<_> = doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "meta")
        .filter(|n| {
            n.attr_no_ns("property")
                .map(|p| p.trim_matches(is_xml_space))
                == Some("dcterms:modified")
        })
        .filter(|n| n.text().map(|t| t.trim_matches(is_xml_space)) == Some(value))
        .collect();
    let [meta] = metas.as_slice() else {
        return None;
    };
    // The first child, which `text()` read: anything after it (a comment)
    // leaves this text as the whole value.
    let text = meta.first_child().filter(|t| t.is_text())?;
    let range = text.range();
    let raw = opf.get(range.clone())?;
    if raw != text.text()? {
        return None;
    }
    let end = range.start + raw.trim_end_matches(is_xml_space).len();
    Some(end - "+00:00".len()..end)
}

/// `RSC-005` / `opf.metadata.invalid_dcterms_modified` with a value
/// `CCYY-MM-DDThh:mm:ss+00:00`: the same instant as `…Z`, which is written.
/// See `docs/FIXERS.md`.
fn modified_utc_designator(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let Some(value) = report
        .messages
        .iter()
        .filter(|m| m.rule == Some("opf.metadata.invalid_dcterms_modified"))
        .find_map(|m| m.params.first().filter(|v| is_modified_plus_zero(v)))
    else {
        return Vec::new();
    };
    let Some(opf_path) = opf_path(ws) else {
        return Vec::new();
    };
    let Some(opf) = ws.get_text(&opf_path) else {
        return Vec::new();
    };
    if modified_offset_span(&opf, value).is_none() {
        return Vec::new();
    }
    let value = value.clone();
    let fixed = format!("{}Z", &value[..19]);
    let apply_path = opf_path.clone();
    let rule = Some("opf.metadata.invalid_dcterms_modified");
    vec![ProposedFix {
        fix_id: "fix.modified_utc_designator",
        addresses_id: "RSC-005".to_string(),
        addresses_rule: rule,
        addresses_severity: addressed_severity(report, "RSC-005", rule),
        tier: Tier::AutoSafe,
        title: format!("Write dcterms:modified as {fixed}"),
        rationale: "EPUB requires `dcterms:modified` in the form `CCYY-MM-DDThh:mm:ssZ`. This \
                    one ends in `+00:00`, which names the same instant as `Z`; only the \
                    spelling changes."
            .to_string(),
        preview: vec![Change {
            path: opf_path,
            note: format!("dcterms:modified: {value} → {fixed}"),
        }],
        apply_fn: Box::new(move |ws: &mut Workspace| {
            if let Some(text) = ws.get_text(&apply_path)
                && let Some(span) = modified_offset_span(&text, &value)
            {
                let edit = MetaEdit {
                    range: span,
                    replacement: "Z".to_string(),
                };
                ws.set_text(&apply_path, apply_edits(&text, vec![edit]));
            }
        }),
    }]
}

/// Whether `tag` is a POSIX locale for a language and region: 2 or 3
/// letters, `_`, then 2 letters or 3 digits (`en_US`, `es_419`).
fn is_posix_language_region(tag: &str) -> bool {
    let Some((lang, region)) = tag.split_once('_') else {
        return false;
    };
    (2..=3).contains(&lang.len())
        && lang.bytes().all(|b| b.is_ascii_alphabetic())
        && ((region.len() == 2 && region.bytes().all(|b| b.is_ascii_alphabetic()))
            || (region.len() == 3 && region.bytes().all(|b| b.is_ascii_digit())))
}

/// The byte offsets of the `_` in each `slot` value equal to `tag` in the
/// package document: the `dc:language` text, or an `xml:lang` / `hreflang`
/// (on `<link>`) attribute. `None` if the OPF does not parse or such a value
/// is not spelled in the source as it reads.
fn language_separator_offsets(opf: &str, slot: &str, tag: &str) -> Option<Vec<usize>> {
    const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
    let doc = parse_xml(opf)?;
    // The `_` in the source of a value that reads as `tag`; a spelling
    // through a character reference does not contain `tag` and declines.
    let at = |range: Range<usize>| -> Option<usize> {
        let raw = opf.get(range.clone())?;
        Some(range.start + raw.find(tag)? + tag.find('_')?)
    };
    let mut out = Vec::new();
    for n in doc.descendants().filter(|n| n.is_element()) {
        match slot {
            "dc:language" if n.tag_name().name() == "language" => {
                let Some(text) = n.first_child().filter(|t| t.is_text()) else {
                    continue;
                };
                if text.text()?.trim_matches(is_xml_space) == tag {
                    out.push(at(text.range())?);
                }
            }
            "xml:lang" | "hreflang" => {
                for a in n.attributes() {
                    let hit = match slot {
                        "xml:lang" => a.namespace() == Some(XML_NS) && a.name() == "lang",
                        _ => {
                            a.namespace().is_none()
                                && a.name() == "hreflang"
                                && n.tag_name().name() == "link"
                        }
                    };
                    if hit && a.value() == tag {
                        let span = attr_value_span(opf, a.range())?;
                        out.push(at(span)?);
                    }
                }
            }
            _ => {}
        }
    }
    Some(out)
}

/// `OPF-092` / `opf.language.invalid_tag` on a POSIX locale (`en_US`) in the
/// package document: the BCP 47 separator is written (`en-US`). See
/// `docs/FIXERS.md`.
fn language_tag_separator(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let Some(opf_path) = opf_path(ws) else {
        return Vec::new();
    };
    let reported: BTreeSet<(String, String)> = report
        .messages
        .iter()
        .filter(|m| m.rule == Some("opf.language.invalid_tag"))
        .filter(|m| m.location.as_deref() == Some(opf_path.as_str()))
        .filter_map(|m| match m.params.as_slice() {
            [slot, tag] if is_posix_language_region(tag) => Some((slot.clone(), tag.clone())),
            _ => None,
        })
        .collect();
    let Some(opf) = ws.get_text(&opf_path) else {
        return Vec::new();
    };
    let planned: Vec<(String, String)> = reported
        .into_iter()
        .filter(|(slot, tag)| {
            language_separator_offsets(&opf, slot, tag).is_some_and(|o| !o.is_empty())
        })
        .collect();
    if planned.is_empty() {
        return Vec::new();
    }
    let rule = Some("opf.language.invalid_tag");
    let preview = planned
        .iter()
        .map(|(slot, tag)| Change {
            path: opf_path.clone(),
            note: format!("{slot}: {tag} → {}", tag.replace('_', "-")),
        })
        .collect();
    let apply_path = opf_path.clone();
    vec![ProposedFix {
        fix_id: "fix.language_tag_separator",
        addresses_id: "OPF-092".to_string(),
        addresses_rule: rule,
        addresses_severity: addressed_severity(report, "OPF-092", rule),
        tier: Tier::ConfirmNeeded,
        title: format!(
            "Write {} with the BCP 47 separator",
            planned
                .iter()
                .map(|(_, t)| t.as_str())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>()
                .join(", ")
        ),
        rationale: "A language tag separates its subtags with `-`; `en_US` is the POSIX locale \
                    spelling of `en-US`, the same language and region. The `_` becomes `-`. \
                    A reader that could not read the tag will now hyphenate and read aloud by it."
            .to_string(),
        preview,
        apply_fn: Box::new(move |ws: &mut Workspace| {
            let Some(text) = ws.get_text(&apply_path) else {
                return;
            };
            let mut edits = Vec::new();
            for (slot, tag) in &planned {
                for at in language_separator_offsets(&text, slot, tag).unwrap_or_default() {
                    edits.push(MetaEdit {
                        range: at..at + 1,
                        replacement: "-".to_string(),
                    });
                }
            }
            if !edits.is_empty() {
                ws.set_text(&apply_path, apply_edits(&text, edits));
            }
        }),
    }]
}

/// [`empty_directories`]'s rule (`PKG-014`).
const EMPTY_DIRECTORY: &str = "ocf.container.empty_directory";

/// `PKG-014`: a directory entry in the ZIP with nothing inside it
/// (`OEBPS/fonts/`, `OEBPS/images/` — left behind when a tool moved the files
/// and kept the folders). The repair leaves the entry out of the archive.
///
/// A directory entry carries no content and no reading system looks at one, so
/// nothing a reader can see changes. Found by epublift (2026-10-01): three shelf
/// books whose only findings were this and `PKG-005` were left untouched, while
/// their old repair cleared both by re-zipping.
///
/// **Dispatched on the id**, since the finding has no `rule`; its location is
/// the directory's name. Each reported name must be a directory entry of this
/// archive with no entry at all under it — checked here, not taken on trust.
///
/// **Declines the whole book** if dropping the reported directories would
/// leave another directory entry empty (`OEBPS/` holding only `OEBPS/fonts/`):
/// that would trade one `PKG-014` for a new one the detector never reported.
fn empty_directories(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let reported: BTreeSet<String> = report
        .messages
        .iter()
        .filter(|m| m.rule == Some(EMPTY_DIRECTORY))
        .filter_map(|m| m.location.clone())
        .collect();
    if reported.is_empty() {
        return Vec::new();
    }
    let dirs: Vec<String> = ws.directories().cloned().collect();
    let files: Vec<&String> = ws.names().collect();
    let empty = |d: &str, gone: &BTreeSet<String>| {
        !files.iter().any(|f| f.starts_with(d))
            && !dirs
                .iter()
                .any(|o| o != d && o.starts_with(d) && !gone.contains(o))
    };
    let none = BTreeSet::new();
    let drop: BTreeSet<String> = reported
        .into_iter()
        .filter(|d| dirs.contains(d) && empty(d, &none))
        .collect();
    if drop.is_empty() {
        return Vec::new();
    }
    // A directory the drop would empty, which nobody reported: decline.
    if dirs
        .iter()
        .any(|d| !drop.contains(d) && empty(d, &drop) && !empty(d, &none))
    {
        return Vec::new();
    }

    let n = drop.len();
    let preview: Vec<Change> = drop
        .iter()
        .map(|d| Change {
            path: d.clone(),
            note: "drop the empty directory entry (it holds nothing)".to_string(),
        })
        .collect();
    let drop_for_apply: Vec<String> = drop.into_iter().collect();
    vec![ProposedFix {
        fix_id: "fix.empty_directory",
        addresses_id: "PKG-014".to_string(),
        addresses_rule: Some(EMPTY_DIRECTORY),
        addresses_severity: addressed_severity(report, "PKG-014", Some(EMPTY_DIRECTORY)),
        tier: Tier::AutoSafe,
        title: format!(
            "Drop {n} empty directory entr{} from the container",
            if n == 1 { "y" } else { "ies" }
        ),
        rationale: "These ZIP directory entries have nothing inside them: the files they once \
             held were moved or removed and the folders were left behind. A directory entry \
             carries no content and no reading system reads one, so leaving it out changes \
             nothing a reader can see. Every file in the book keeps its bytes, name and order."
            .to_string(),
        preview,
        apply_fn: Box::new(move |ws: &mut Workspace| {
            for d in &drop_for_apply {
                ws.drop_directory(d);
            }
        }),
    }]
}

/// One edit per manifest `item` whose `href` is exactly one of `hrefs`: the same
/// element with its href's spaces percent-encoded. Items we can't locate are
/// skipped (no edit), never guessed at.
fn plan_href_encoding(opf: &str, hrefs: &BTreeSet<String>) -> Vec<MetaEdit> {
    let Some(doc) = parse_xml(opf) else {
        return Vec::new();
    };
    let mut edits = Vec::new();
    for n in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
    {
        let Some(href) = n.attr_no_ns("href") else {
            continue;
        };
        if !hrefs.contains(href) || !href.contains(' ') {
            continue;
        }
        let range = n.range();
        if let Some(replacement) =
            set_attr_value(&opf[range.clone()], "href", &href.replace(' ', "%20"))
        {
            edits.push(MetaEdit { range, replacement });
        }
    }
    edits
}

/// `OPF-014` / `opf.content_document.property_used_undeclared`: a content
/// document uses a feature (`scripted`, `svg`, `remote-resources`, `switch`)
/// that its manifest `item` does not declare. epubveri has already *proven* the
/// usage — it reports the property name in `params[0]` — so the fix is to make
/// the manifest say what the document demonstrably does: add the token to that
/// item's `properties`. It adds a declaration; it never touches the content.
/// Declines when the manifest item can't be located. `AutoSafe`.
///
/// **Declines outright on an EPUB 2 package, and that is the whole point of the
/// version read.** `properties` is an EPUB 3 attribute; OPS 2.0.1's manifest has
/// no such concept, so writing one repairs the reported defect and creates an
/// RSC-005 in its place — the exact attribute [`epub3_attrs_in_epub2_package`]
/// exists to *remove*. Measured on the 375-book shelf (2026-08-20, epubveri
/// 0.9.26): one book carried the shape, `version="2.0"` with
/// `url(res:///system/fonts/…)` in a stylesheet, and this fixer was the shelf's
/// only regression.
///
/// **The finding itself is correct, and that was checked rather than assumed.**
/// It looked like an EPUB-3-rule-leaking-into-EPUB-2 false positive — the
/// neighbouring OPF-014 sites in epubveri are guarded by `is_epub3` and the
/// stylesheet one is not — so it was raised upstream. epubveri measured both
/// versions against epubcheck 5.3.0 on one book differing only in `version`:
/// **epubcheck reports OPF-014 at 2.0 as well**, so the site is correctly
/// ungated and will not change. The neighbour differs because RSC-031 is
/// *advice* ("use https"), which aims at the wrong half of an EPUB 2 book's
/// problem; a missing declaration is not advice.
///
/// That makes this decline a statement about the **edit**, not about the
/// finding: the defect is real, and EPUB 2 simply has nowhere to record the
/// answer. Declining is the only repair available, and it would be right even if
/// the rule were reported differently tomorrow.
fn content_properties(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // content-document path -> the property tokens it uses but doesn't declare.
    let mut by_doc: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for m in &report.messages {
        if m.rule != Some("opf.content_document.property_used_undeclared") {
            continue;
        }
        let (Some(doc), Some(prop)) = (m.location.as_deref(), m.params.first()) else {
            continue;
        };
        by_doc
            .entry(doc.to_string())
            .or_default()
            .insert(prop.clone());
    }
    if by_doc.is_empty() {
        return Vec::new();
    }

    let Some(opf_path) = opf_path(ws) else {
        return Vec::new();
    };
    // EPUB 2 has no `properties` attribute to add the token to. See the note above.
    if ws.get_text(&opf_path).is_some_and(|t| is_epub2_package(&t)) {
        return Vec::new();
    }

    let mut fixes = Vec::new();
    for (doc, props) in by_doc {
        let Some((_, before, after)) = compute_properties_edit(ws, &opf_path, &doc, &props) else {
            continue;
        };

        let preview = vec![Change {
            path: opf_path.clone(),
            note: match &before {
                Some(b) => format!("manifest item for {doc}: properties \"{b}\" → \"{after}\""),
                None => format!("manifest item for {doc}: add properties=\"{after}\""),
            },
        }];
        let opf_for_apply = opf_path.clone();
        let doc_for_apply = doc.clone();
        let props_for_apply = props.clone();
        let listed = props.iter().cloned().collect::<Vec<_>>().join(", ");

        fixes.push(ProposedFix {
            fix_id: "fix.content_properties",
            addresses_id: "OPF-014".to_string(),
            addresses_rule: Some("opf.content_document.property_used_undeclared"),
            addresses_severity: addressed_severity(
                report,
                "OPF-014",
                Some("opf.content_document.property_used_undeclared"),
            ),
            tier: Tier::AutoSafe,
            title: format!("Declare the \"{listed}\" property in the manifest item for {doc}"),
            rationale:
                "EPUB 3.3 requires a manifest item to declare the features its content document \
                 uses. epubveri found the usage in the document itself, so the declaration is not \
                 a guess: the token is added to that item's `properties` (existing tokens are \
                 kept). The content document is not touched — only the manifest is made to tell \
                 the truth about it."
                    .to_string(),
            preview,
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some((edit, _, _)) =
                    compute_properties_edit(ws, &opf_for_apply, &doc_for_apply, &props_for_apply)
                    && let Some(text) = ws.get_text(&opf_for_apply)
                {
                    ws.set_text(&opf_for_apply, apply_edits(&text, vec![edit]));
                }
            }),
        });
    }
    fixes
}

/// The edit that adds `props` to the `properties` of the manifest item for
/// `doc`, plus the old value (if any) and the new one. `None` (decline) when the
/// OPF won't parse, no item resolves to `doc`, or every token is already there.
fn compute_properties_edit(
    ws: &Workspace,
    opf_path: &str,
    doc: &str,
    props: &BTreeSet<String>,
) -> Option<(MetaEdit, Option<String>, String)> {
    let opf = ws.get_text(opf_path)?;
    let parsed = parse_xml(&opf)?;
    let base = dir_of(opf_path);

    let item = parsed
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
        .find(|n| {
            n.attr_no_ns("href")
                .is_some_and(|h| to_entry(ws, resolve(&base, h)) == doc)
        })?;

    let existing = item.attr_no_ns("properties").map(str::to_string);
    let mut tokens: Vec<String> = existing
        .as_deref()
        .unwrap_or("")
        .split(is_xml_space)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect();
    let mut added = false;
    for p in props {
        if !tokens.iter().any(|t| t == p) {
            tokens.push(p.clone());
            added = true;
        }
    }
    if !added {
        return None; // already declared — nothing to do
    }

    let new_value = tokens.join(" ");
    let range = item.range();
    let replacement = match existing {
        Some(_) => set_attr_value(&opf[range.clone()], "properties", &new_value)?,
        None => insert_attr(&opf[range.clone()], "properties", &new_value)?,
    };
    Some((
        MetaEdit { range, replacement },
        item.attr_no_ns("properties").map(str::to_string),
        new_value,
    ))
}

/// The rule a dead `<script src>` is reported under, shared with the other
/// content-document references to a missing resource.
const MISSING_RESOURCE_RULE: &str = "opf.content_document.reference_missing_resource";

/// `RSC-007` / `opf.content_document.reference_missing_resource` on a
/// `<script src>`: the script names a file the book does not contain. On the
/// shelf, a Kobo `kobo.js` left behind in four EPUB 3 books.
///
/// Deletes the element, and — when the document then needs no `scripted`
/// property — removes that token from its manifest item, whether the book
/// declared it or [`content_properties`] has just done so. One proposal per
/// document.
///
/// **What makes a document scripted is the detector's answer**, not a list
/// kept here: the deletion is tried on a copy of the book with the token
/// removed, and if the copy still reports the document as using `scripted`,
/// the token stays. The proposal is made only if no `(id, rule)` count rises
/// anywhere in that copy.
///
/// `ConfirmNeeded`: in a reading system that resolves the URL inside the book
/// the script has never run, but whether a Kobo device supplies its own
/// `kobo.js` is not something we can measure.
fn missing_scripts(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // document -> reported element paths
    let mut by_doc: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for m in &report.messages {
        if m.rule != Some(MISSING_RESOURCE_RULE) {
            continue;
        }
        let (Some(doc), Some(path)) = (
            m.location.as_deref(),
            m.element_path.as_ref().and_then(svg_reported_path),
        ) else {
            continue;
        };
        by_doc.entry(doc.to_string()).or_default().insert(path);
    }
    if by_doc.is_empty() {
        return Vec::new();
    }
    let opf = opf_path(ws);

    let mut fixes = Vec::new();
    for (doc, reported) in by_doc {
        let Some(text) = ws.get_text(&doc) else {
            continue;
        };
        let Some(ranges) = plan_script_deletions(ws, &doc, &text, &reported) else {
            continue;
        };
        if ranges.is_empty() {
            continue;
        }
        let Some(strip) = script_deletion_trial(report, ws, opf.as_deref(), &doc, &reported) else {
            continue;
        };
        let n = ranges.len();
        let opf_for_apply = opf.clone();
        let doc_for_apply = doc.clone();
        let mut preview = vec![Change {
            path: doc.clone(),
            note: format!("delete {n} <script> element(s) whose src is not in the book"),
        }];
        if strip && let Some(opf) = &opf {
            preview.push(Change {
                path: opf.clone(),
                note: format!("manifest item for {doc}: no \"scripted\" property"),
            });
        }

        fixes.push(ProposedFix {
            fix_id: "fix.missing_script",
            addresses_id: "RSC-007".to_string(),
            addresses_rule: Some(MISSING_RESOURCE_RULE),
            addresses_severity: addressed_severity(report, "RSC-007", Some(MISSING_RESOURCE_RULE)),
            tier: Tier::ConfirmNeeded,
            title: format!(
                "Delete {n} <script> element(s) naming a file not in the book, in {doc}"
            ),
            rationale: "The script's file is not in the book, so a reading system that resolves \
                        the reference inside the book has never run it, and the element has no \
                        content of its own: deleting it changes nothing a reader sees. If nothing \
                        else in the document is a script, the manifest item stops declaring \
                        \"scripted\"; epubveri, asked on a copy of the book, decides that. These \
                        references are Kobo's kobo.js, and whether a Kobo device supplies that \
                        file itself is not known to us, so you decide."
                .to_string(),
            preview,
            apply_fn: Box::new(move |ws: &mut Workspace| {
                apply_script_deletion(
                    ws,
                    opf_for_apply.as_deref(),
                    &doc_for_apply,
                    &reported,
                    strip,
                );
            }),
        });
    }
    fixes
}

/// The byte ranges (with the whitespace before each) of every reported
/// `<script>` that is safe to delete: a `script` with a `src` at a reported
/// path, with nothing but whitespace inside, and whose file's name is nowhere
/// in the container (then the reference may be stale, not dead). `None` if the
/// document won't parse.
fn plan_script_deletions(
    ws: &Workspace,
    doc: &str,
    text: &str,
    reported: &BTreeSet<String>,
) -> Option<Vec<Range<usize>>> {
    let prepared = prepare_content_doc(text);
    let parsed = prepared.parse()?;
    let names: BTreeSet<String> = ws
        .names()
        .filter_map(|n| n.rsplit('/').next())
        .map(nfc)
        .collect();
    let mut out = Vec::new();
    for node in parsed
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "script")
    {
        if !svg_element_path(node).is_some_and(|p| reported.contains(&p)) {
            continue;
        }
        let Some(src) = node.attr_no_ns("src") else {
            continue;
        };
        let empty = node
            .children()
            .all(|c| c.is_text() && c.text().is_some_and(epubveri::xmlext::is_xml_blank));
        if !empty {
            continue; // inline code too: deleting it would drop code
        }
        let target = resolve(&dir_of(doc), src);
        let base = target.rsplit('/').next().unwrap_or(&target);
        if names.contains(&nfc(base)) {
            continue; // the file is in the book under another path
        }
        out.push(with_leading_whitespace(
            text,
            prepared.unshift(node.range()),
        ));
    }
    Some(out)
}

/// Try the deletion on a copy of the book, with `scripted` removed from the
/// document's manifest item. `Some(true)` when the copy reports nothing that
/// still makes the document scripted, `Some(false)` when something does (the
/// token must stay), and in both cases no `(id, rule)` count rose against
/// `report`. `None` (decline) if a count rose or the copy cannot be built.
fn script_deletion_trial(
    report: &Report,
    ws: &Workspace,
    opf: Option<&str>,
    doc: &str,
    reported: &BTreeSet<String>,
) -> Option<bool> {
    let counts = |r: &Report| {
        let mut c: BTreeMap<(&str, Option<&str>), usize> = BTreeMap::new();
        for m in &r.messages {
            *c.entry((m.id, m.rule)).or_default() += 1;
        }
        c
    };
    let before = counts(report);
    let rose = |r: &Report| {
        counts(r)
            .iter()
            .any(|(k, n)| *n > before.get(k).copied().unwrap_or(0))
    };
    let still_scripted = |r: &Report| {
        r.messages.iter().any(|m| {
            m.rule == Some("opf.content_document.property_used_undeclared")
                && m.location.as_deref() == Some(doc)
                && m.params.first().map(String::as_str) == Some("scripted")
        })
    };
    for strip in [true, false] {
        let mut trial = Workspace::load(&ws.serialize().ok()?).ok()?;
        apply_script_deletion(&mut trial, opf, doc, reported, strip);
        let after = trial.detect().ok()?;
        if strip && still_scripted(&after) {
            continue; // something else needs the token: keep it, and ask again
        }
        return (!rose(&after)).then_some(strip);
    }
    None
}

/// Delete the reported dead scripts in `doc` and, with `strip`, remove the
/// `scripted` token from its manifest item. Recomputed from the current bytes,
/// because an earlier fix may have moved them.
fn apply_script_deletion(
    ws: &mut Workspace,
    opf: Option<&str>,
    doc: &str,
    reported: &BTreeSet<String>,
    strip: bool,
) {
    if let Some(text) = ws.get_text(doc)
        && let Some(ranges) = plan_script_deletions(ws, doc, &text, reported)
        && !ranges.is_empty()
    {
        let edits = ranges
            .into_iter()
            .map(|range| MetaEdit {
                range,
                replacement: String::new(),
            })
            .collect();
        ws.set_text(doc, apply_edits(&text, edits));
    }
    if strip
        && let Some(opf) = opf
        && let Some(text) = ws.get_text(opf)
        && let Some(edit) = drop_property_edit(ws, opf, &text, doc, "scripted")
    {
        ws.set_text(opf, apply_edits(&text, vec![edit]));
    }
}

/// The edit removing `prop` from the `properties` of the manifest item for
/// `doc`, and the attribute itself when `prop` was its only token. `None` when
/// the package won't parse, no item resolves to `doc`, or the token is absent.
fn drop_property_edit(
    ws: &Workspace,
    opf_path: &str,
    opf: &str,
    doc: &str,
    prop: &str,
) -> Option<MetaEdit> {
    let parsed = parse_xml(opf)?;
    let base = dir_of(opf_path);
    let item = parsed
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
        .find(|n| {
            n.attr_no_ns("href")
                .is_some_and(|h| to_entry(ws, resolve(&base, h)) == doc)
        })?;
    let attr = item
        .attributes()
        .find(|a| a.namespace().is_none() && a.name() == "properties")?;
    let tokens: Vec<&str> = attr
        .value()
        .split(is_xml_space)
        .filter(|t| !t.is_empty())
        .collect();
    if !tokens.contains(&prop) {
        return None;
    }
    let kept: Vec<&str> = tokens.into_iter().filter(|t| *t != prop).collect();
    Some(if kept.is_empty() {
        MetaEdit {
            range: with_leading_whitespace(opf, attr.range()),
            replacement: String::new(),
        }
    } else {
        MetaEdit {
            range: attr.range_value(),
            replacement: kept.join(" "),
        }
    })
}

/// `RSC-005` / `opf.content_document.empty_title`: an XHTML `<title>` element
/// with no text. HTML requires a non-empty title, and it is the **most common
/// defect in the corpus** — whole libraries ship generated documents whose title
/// is `<title></title>`.
///
/// The text is never invented: it comes from the book itself, in the order
/// [`title_source`] gives — the **TOC label** for this document, else its **own
/// first heading**, else the **book's title** (`dc:title`, added 2026-10-14 on
/// JSWolf's argument; `docs/FIXERS.md` has the reasoning). With none, the fixer
/// **declines** and the finding stays reported. `ConfirmNeeded` — it adds
/// visible metadata, so the user sees the text before it goes in.
fn empty_titles(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    let mut docs: BTreeSet<String> = BTreeSet::new();
    for m in &report.messages {
        if m.rule == Some("opf.content_document.empty_title")
            && let Some(loc) = m.location.as_deref()
        {
            docs.insert(loc.to_string());
        }
    }
    if docs.is_empty() {
        return Vec::new();
    }

    let labels = toc_labels(ws);
    let book = book_title(ws);

    let mut fixes = Vec::new();
    for doc in docs {
        let Some(text) = ws.get_text(&doc) else {
            continue;
        };
        let Some((title, source)) = title_source(&labels, book.as_deref(), &doc, &text) else {
            continue; // the book has no words for it — never invent
        };
        if plan_title_fill(&text, &title).is_none() {
            continue; // no empty <title> found (or it won't parse) — decline
        }

        let preview = vec![Change {
            path: doc.clone(),
            note: format!("set <title> to \"{title}\" (from {source})"),
        }];
        let doc_for_apply = doc.clone();
        let title_for_apply = title.clone();

        fixes.push(ProposedFix {
            fix_id: "fix.empty_title",
            addresses_id: "RSC-005".to_string(),
            addresses_rule: Some("opf.content_document.empty_title"),
            addresses_severity: addressed_severity(
                report,
                "RSC-005",
                Some("opf.content_document.empty_title"),
            ),
            tier: Tier::ConfirmNeeded,
            title: format!("Fill the empty <title> in {doc} with \"{title}\""),
            rationale: TITLE_RATIONALE_SOURCES
                .replace("{what}", "An XHTML `<title>` must not be empty."),
            preview,
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&doc_for_apply)
                    && let Some(edit) = plan_title_fill(&text, &title_for_apply)
                {
                    ws.set_text(&doc_for_apply, apply_edits(&text, vec![edit]));
                }
            }),
        });
    }
    fixes
}

/// Where a title's text comes from, shared by [`empty_titles`] and
/// [`missing_titles`]. `{what}` is the sentence naming the defect.
const TITLE_RATIONALE_SOURCES: &str = "{what} The text is taken from the book itself: \
     the label its table of contents gives this document, or failing that the \
     document's own first heading, or failing both the book's title. Nothing is \
     invented. The title is document metadata, not text a reader sees in the \
     chapter. When the book has none of the three, the fix is declined and the \
     finding stays reported.";

/// The text for a document's title, and where it came from: the book's TOC label
/// for `doc`, else the document's first heading, else the book's own title.
/// `None` when the book has none of the three — the caller declines.
fn title_source(
    labels: &BTreeMap<String, String>,
    book: Option<&str>,
    doc: &str,
    text: &str,
) -> Option<(String, &'static str)> {
    if let Some(label) = labels.get(doc) {
        return Some((label.clone(), "the book's table of contents"));
    }
    if let Some(h) = first_heading_text(text) {
        return Some((h, "the document's first heading"));
    }
    book.map(|t| (t.to_string(), "the book's title"))
}

/// The book's title: the first non-empty `<dc:title>` in the package metadata
/// (EPUB 3.3: the first `dc:title` in document order is the main title),
/// whitespace collapsed. `None` when there is none, or the OPF can't be read.
fn book_title(ws: &Workspace) -> Option<String> {
    const DC: &str = "http://purl.org/dc/elements/1.1/";
    let opf = ws.get_text(&opf_path(ws)?)?;
    let doc = parse_xml(&opf)?;
    doc.descendants()
        .filter(|n| n.is_element() && n.tag_name().namespace() == Some(DC))
        .filter(|n| n.tag_name().name() == "title")
        .map(|n| {
            collapse_ws(
                &n.descendants()
                    .filter(|t| t.is_text())
                    .filter_map(|t| t.text())
                    .collect::<String>(),
            )
        })
        .find(|t| !t.is_empty())
}

/// An XHTML `<head>` with no `<title>` at all. EPUB 2's grammar reports it as
/// `RSC-005` / `opf.content_document.schema_violation`, `incomplete_content`,
/// `params` = `["head", "title"]`; EPUB 3 as the warning `RSC-017` /
/// `opf.content_document.head_missing_title`.
/// Insert one right after `<head>`'s start tag, its text from [`title_source`]
/// (the same three sources, in the same order, as [`empty_titles`]).
/// `ConfirmNeeded`, one proposal per document, as for an empty title.
///
/// **Declines:** a finding other than exactly `["head", "title"]`, a `<head>`
/// that already has a `<title>`, a self-closing `<head/>`, a document that
/// doesn't parse, and a book with no source.
fn missing_titles(report: &Report, ws: &Workspace) -> Vec<ProposedFix> {
    // document -> the (id, rule) of the finding it carries
    let mut docs: BTreeMap<String, (String, &'static str)> = BTreeMap::new();
    for m in &report.messages {
        let rule = if is_schema_violation(
            m,
            "opf.content_document.schema_violation",
            ViolationKind::IncompleteContent,
        ) && m.params == ["head", "title"]
        {
            "opf.content_document.schema_violation"
        } else if m.rule == Some("opf.content_document.head_missing_title") {
            "opf.content_document.head_missing_title"
        } else {
            continue;
        };
        if let Some(loc) = m.location.as_deref() {
            docs.entry(loc.to_string())
                .or_insert_with(|| (m.id.to_string(), rule));
        }
    }
    if docs.is_empty() {
        return Vec::new();
    }

    let labels = toc_labels(ws);
    let book = book_title(ws);

    let mut fixes = Vec::new();
    for (doc, (id, rule)) in docs {
        let Some(text) = ws.get_text(&doc) else {
            continue;
        };
        let Some((title, source)) = title_source(&labels, book.as_deref(), &doc, &text) else {
            continue; // the book has no words for it — never invent
        };
        if plan_title_insert(&text, &title).is_none() {
            continue;
        }
        let doc_for_apply = doc.clone();
        let title_for_apply = title.clone();
        fixes.push(ProposedFix {
            fix_id: "fix.missing_title",
            addresses_severity: addressed_severity(report, &id, Some(rule)),
            addresses_id: id,
            addresses_rule: Some(rule),
            tier: Tier::ConfirmNeeded,
            title: format!("Add a <title> to {doc}: \"{title}\""),
            rationale: TITLE_RATIONALE_SOURCES.replace(
                "{what}",
                "An XHTML `<head>` must contain a `<title>`, and this one has none.",
            ),
            preview: vec![Change {
                path: doc.clone(),
                note: format!("add <title>{title}</title> (from {source})"),
            }],
            apply_fn: Box::new(move |ws: &mut Workspace| {
                if let Some(text) = ws.get_text(&doc_for_apply)
                    && let Some(edit) = plan_title_insert(&text, &title_for_apply)
                {
                    ws.set_text(&doc_for_apply, apply_edits(&text, vec![edit]));
                }
            }),
        });
    }
    fixes
}

/// The insertion of `<title>…</title>` right after the start tag of the
/// document's `<head>`. `None` (decline) when it won't parse, there is no
/// `<head>`, it already holds a `<title>`, or it is self-closing. (Both findings
/// are only ever made on an XHTML `<head>`, so the namespace is not re-checked.)
fn plan_title_insert(text: &str, title: &str) -> Option<MetaEdit> {
    let prepared = prepare_content_doc(text);
    let doc = prepared.parse()?;
    let head = doc
        .root_element()
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "head")?;
    if head
        .children()
        .any(|n| n.is_element() && n.tag_name().name() == "title")
    {
        return None; // stale: it has one
    }
    let range = prepared.unshift(head.range());
    let at = range.start + start_tag_len(text.get(range.clone())?)?;
    if text.get(at - 2..at) == Some("/>") {
        return None; // `<head/>`: nothing to insert into without rewriting it
    }
    Some(MetaEdit {
        range: at..at,
        replacement: format!("<title>{}</title>", escape_xml_text(title)),
    })
}

/// The byte length of the start tag `element` opens with, through its `>`,
/// skipping any `>` inside a quoted attribute value.
fn start_tag_len(element: &str) -> Option<usize> {
    let mut quote = None;
    for (i, c) in element.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if c == q => quote = None,
            (None, '>') => return Some(i + 1),
            _ => {}
        }
    }
    None
}

/// The edit that replaces an empty `<title>` element with one carrying `title`.
/// `None` when the document won't parse or its title isn't actually empty (the
/// caller's finding is stale — decline rather than overwrite real text).
fn plan_title_fill(text: &str, title: &str) -> Option<MetaEdit> {
    let prepared = prepare_content_doc(text);
    let doc = prepared.parse()?;
    let node = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "title")?;
    let has_text = node
        .descendants()
        .filter(|n| n.is_text())
        .filter_map(|n| n.text())
        .any(|t| !epubveri::xmlext::is_xml_blank(t));
    if has_text {
        return None; // not empty — never overwrite existing content
    }
    Some(MetaEdit {
        range: prepared.unshift(node.range()),
        replacement: format!("<title>{}</title>", escape_xml_text(title)),
    })
}

/// The label the book's own table of contents gives each content document:
/// container entry name → label (the entry itself, even when the TOC spells
/// it in another Unicode form). Read from the NCX (`navPoint` → `navLabel/text`) and
/// from an EPUB 3 nav document (`<a href>` text). A document listed twice keeps
/// the **first** label, and only non-empty labels are kept.
pub fn toc_labels(ws: &Workspace) -> BTreeMap<String, String> {
    let mut labels: BTreeMap<String, String> = BTreeMap::new();

    let toc_files: Vec<String> = ws
        .names()
        .filter(|n| n.ends_with(".ncx") || n.ends_with(".xhtml") || n.ends_with(".html"))
        .cloned()
        .collect();

    for toc in toc_files {
        let Some(text) = ws.get_text(&toc) else {
            continue;
        };
        let prepared = prepare_content_doc(&text);
        let Some(doc) = prepared.parse() else {
            continue;
        };
        let base = dir_of(&toc);

        // NCX: <navPoint><navLabel><text>Label</text></navLabel><content src="…"/>
        for np in doc
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "navPoint")
        {
            let src = np
                .descendants()
                .find(|n| n.is_element() && n.tag_name().name() == "content")
                .and_then(|n| n.attr_no_ns("src"));
            let label = np
                .descendants()
                .find(|n| n.is_element() && n.tag_name().name() == "text")
                .and_then(|n| n.text());
            if let (Some(src), Some(label)) = (src, label) {
                insert_label(ws, &mut labels, &base, src, label);
            }
        }

        // EPUB 3 nav document: <nav …><ol><li><a href="…">Label</a>
        for a in doc
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "a")
        {
            let Some(href) = a.attr_no_ns("href") else {
                continue;
            };
            let label: String = a
                .descendants()
                .filter(|n| n.is_text())
                .filter_map(|n| n.text())
                .collect();
            insert_label(ws, &mut labels, &base, href, &label);
        }
    }
    labels
}

/// Record `label` for the container entry `href` resolves to, keeping the first
/// label seen and ignoring empty ones. The fragment is dropped: a TOC entry that
/// points *into* a document still names that document.
fn insert_label(
    ws: &Workspace,
    labels: &mut BTreeMap<String, String>,
    base: &str,
    href: &str,
    label: &str,
) {
    let label = collapse_ws(label);
    if label.is_empty() {
        return;
    }
    let path = to_entry(ws, resolve(base, href));
    labels.entry(path).or_insert(label);
}

/// The label the book gives one document, if any (the audit's entry point).
pub fn toc_label_for(ws: &Workspace, doc: &str) -> Option<String> {
    toc_labels(ws).get(doc).cloned()
}

/// The text of a document's first heading (`h1`–`h6`), collapsed to one line.
/// `None` when it won't parse, has no heading, or the heading is empty (a purely
/// decorative one, e.g. a heading holding only an image).
pub fn first_heading_text(text: &str) -> Option<String> {
    let prepared = prepare_content_doc(text);
    let doc = prepared.parse()?;
    let h = doc.descendants().find(|n| {
        n.is_element() && matches!(n.tag_name().name(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
    })?;
    let s: String = h
        .descendants()
        .filter(|n| n.is_text())
        .filter_map(|n| n.text())
        .collect();
    let s = collapse_ws(&s);
    (!s.is_empty()).then_some(s)
}

/// Trim and collapse every run of whitespace to a single space — a title is one
/// line, and generated markup indents its headings across several.
fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The container path of the OPF (via `container.xml`).
fn opf_path(ws: &Workspace) -> Option<String> {
    opf_path_from_container(&ws.get_text("META-INF/container.xml")?)
}

/// Whether the package document declares EPUB 2 (`version="2.0"`, or the `1.x`
/// OEBPS spellings that predate it).
///
/// This exists so a fixer can refuse to write an attribute the target version
/// has no concept of. An absent or unparseable `version` reads as **not** EPUB 2:
/// the callers use it to decline, and declining on a package we cannot read
/// would be guessing in the direction that removes a repair.
fn is_epub2_package(opf: &str) -> bool {
    parse_xml(opf)
        .as_ref()
        .and_then(|d| d.root_element().attr_no_ns("version"))
        .is_some_and(|v| v.trim().starts_with('2') || v.trim().starts_with('1'))
}

/// The directory part of a container path, without a trailing `/` (`""` for a
/// top-level entry) — the `base_dir` epubveri's `opf::resolve` takes.
fn dir_of(path: &str) -> String {
    match path.rfind('/') {
        Some(i) => path[..i].to_string(),
        None => String::new(),
    }
}

/// `s` in Unicode NFC. `opf::resolve` does not normalize, and a reference may
/// spell a name in another form than its ZIP entry (macOS writes NFD); the
/// validator compares the two under NFC, so every comparison here does too.
fn nfc(s: &str) -> String {
    s.nfc().collect()
}

/// The container entry a resolved `path` names: `path` itself when an entry is
/// spelled exactly so, else the one entry equal to it under NFC. Unchanged when
/// none is, or when several are — a container holding two spellings of one
/// name is defective, and which one a link meant is not ours to choose.
fn to_entry(ws: &Workspace, path: String) -> String {
    // A fast path only: the search below gives the same answer.
    if ws.names().any(|n| *n == path) {
        return path;
    }
    let key = nfc(&path);
    let mut hits = ws.names().filter(|n| nfc(n) == key);
    match (hits.next(), hits.next()) {
        (Some(n), None) => n.clone(),
        _ => path,
    }
}

/// Rewrite an existing quoted attribute's value inside one element's source,
/// preserving quote style and every other attribute. `None` if the attribute
/// isn't there in quoted form.
fn set_attr_value(element: &str, name: &str, value: &str) -> Option<String> {
    let lower = element.to_ascii_lowercase();
    let needle = format!("{name}=");
    let mut from = 0;
    let after = loop {
        let i = lower[from..].find(&needle)? + from;
        if is_attr_boundary(element, i) {
            break i + needle.len();
        }
        from = i + needle.len();
    };
    let quote = element[after..].chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let vstart = after + quote.len_utf8();
    let vend = vstart + element[vstart..].find(quote)?;
    Some(format!(
        "{}{}{}",
        &element[..vstart],
        escape_xml_attr(value),
        &element[vend..]
    ))
}

/// Insert a new attribute into an element's start tag, just before its closing
/// `/>` or `>`. `None` if the element's source has no closing bracket (it always
/// does — this keeps `apply` defensive).
fn insert_attr(element: &str, name: &str, value: &str) -> Option<String> {
    let end = element.find("/>").or_else(|| element.find('>'))?;
    let head = element[..end].trim_end();
    Some(format!(
        "{head} {name}=\"{}\"{}",
        escape_xml_attr(value),
        &element[end..]
    ))
}

/// XML-escape text content: only the three characters that can end it.
fn escape_xml_text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// XML-escape a double-quoted attribute value.
fn escape_xml_attr(s: &str) -> String {
    escape_xml_text(s).replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fields every fixture `Message` shares, so a new field upstream is a
    /// one-line edit here instead of a nine-place edit across this module —
    /// which is exactly what epubveri 0.10.0's `violation_kind` would otherwise
    /// have been.
    ///
    /// `Message` deliberately derives no `Default` upstream, and we asked them
    /// not to add one: a finding with a defaulted `id` and `severity` is a
    /// finding that lies. So the default lives here, where it can only ever be
    /// a fixture.
    fn fixture(id: &'static str, rule: &'static str) -> epubveri::report::Message {
        epubveri::report::Message {
            id,
            severity: Severity::Error,
            text: String::new(),
            location: None,
            position: None,
            rule: Some(rule),
            params: Vec::new(),
            element_path: None,
            violation_kind: None,
        }
    }

    /// A schema violation, carrying the kind epubveri would carry.
    ///
    /// **The kind is required here even though no fixer reads it yet.** Upstream
    /// guarantees that a rule carrying kinds always sets one — `None` is a
    /// statement about the rule, never about the finding
    /// (`veripublica/epubveri#85`) — so a schema-violation fixture with `None`
    /// would be a state that cannot occur, and the first fixer to dispatch on
    /// the kind would be tested against a lie.
    fn schema(kind: ViolationKind, text: String, params: Vec<String>) -> epubveri::report::Message {
        epubveri::report::Message {
            text,
            location: Some("OEBPS/ch1.xhtml".to_string()),
            params,
            violation_kind: Some(kind),
            ..fixture("RSC-005", "opf.content_document.schema_violation")
        }
    }

    /// Every violation kind we know about, asserted by name.
    ///
    /// **This is the only mechanical check on either side that a seventh kind
    /// was added.** epubveri's `Blame::kind` mapping is a wildcard-free `match`
    /// kept that way by a code comment, and the compile error people expect from
    /// an exhaustive enum never fires here: our group key needs `Ord`/`Hash`/`Eq`
    /// and our dispatch is equality, neither of which is a `match`. `ALL` exists
    /// for exactly this test (agreed in writing, `veripublica/epubveri#85`), and
    /// it survives the enum becoming `#[non_exhaustive]` at 1.0.
    ///
    /// If this fails, do not just add the name: a new kind means the grammar
    /// grew a class of fault, and `docs/COVERAGE.md` needs the routing verdict
    /// for it before the display can claim anything about it.
    #[test]
    fn violation_kind_all_six_are_known() {
        let names: Vec<&str> = ViolationKind::ALL.iter().map(|k| k.as_str()).collect();
        assert_eq!(
            names,
            [
                "element_not_allowed",
                "incomplete_content",
                "missing_attribute",
                "stray_text",
                "attribute_not_allowed",
                "invalid_attribute_value",
            ]
        );
    }

    /// The parse gap: an EPUB 2 doc with an XHTML 1.1 DOCTYPE and `&nbsp;` that
    /// roxmltree can't parse on its own. The fixer must locate the empty <title>
    /// via entity-declared parsing and edit the ORIGINAL text at the right bytes.
    const NBSP_DOC: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\" \"http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd\">\n\
<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title></title></head>\
<body><p>a&nbsp;b &mdash; c</p></body></html>";

    /// A character reference before a name used to end the scan, leaving the
    /// later name undeclared and the document unreadable to us.
    #[test]
    fn prepared_doc_declares_names_after_a_numeric_reference() {
        for before in ["&#160;", "&#xA0;"] {
            let doc = NBSP_DOC.replace("a&nbsp;b", &format!("a{before}x&nbsp;b"));
            let prepared = prepare_content_doc(&doc);
            assert!(prepared.parse().is_some(), "{before}: {}", prepared.working);
        }
    }

    #[test]
    fn prepared_doc_makes_an_nbsp_document_parse() {
        assert!(
            parse_xml(NBSP_DOC).is_none(),
            "precondition: raw doc does not parse"
        );
        let prepared = prepare_content_doc(NBSP_DOC);
        assert!(prepared.inject_len > 0, "entities were declared");
        assert!(prepared.parse().is_some(), "now it parses");
    }

    #[test]
    fn title_fill_lands_correctly_through_the_parse_gap() {
        let edit = plan_title_fill(NBSP_DOC, "Chapter One").expect("fix");
        // The range is in ORIGINAL coordinates: applying it to NBSP_DOC must
        // replace exactly the empty <title>, nothing shifted.
        let out = apply_edits(NBSP_DOC, vec![edit]);
        assert!(
            out.contains("<title>Chapter One</title>"),
            "title filled: {out}"
        );
        assert!(
            out.contains("a&nbsp;b &mdash; c"),
            "body entities untouched"
        );
        assert!(out.contains("xhtml11.dtd"), "DOCTYPE untouched");
        assert!(
            !out.contains("<!ENTITY"),
            "no injected declarations leak into output"
        );
        // And the result is a well-formed EPUB 2 doc again (parses with the DTD entities declared).
        assert!(prepare_content_doc(&out).parse().is_some());
    }

    fn nested(depth: usize) -> String {
        format!(
            "<html>{}{}</html>",
            "<div>".repeat(depth - 1),
            "</div>".repeat(depth - 1)
        )
    }

    /// Each of `xmlguard`'s four limits, one shape apiece, sized so that a
    /// missing guard makes an assertion fail rather than abort the test binary.
    /// The at-the-limit case really parses 256 levels on the default 2 MiB test
    /// thread, which an unoptimised roxmltree cannot (it aborts at 125,
    /// measured by epubveri); the `[profile.dev.package.roxmltree]` line in
    /// Cargo.toml is what lets it.
    #[test]
    fn parse_xml_declines_what_xmlguard_refuses() {
        use epubveri::xmlguard::{MAX_ATTRIBUTES, MAX_XML_DEPTH};
        assert!(parse_xml(&nested(MAX_XML_DEPTH)).is_some(), "at the limit");
        assert!(parse_xml(&nested(MAX_XML_DEPTH + 1)).is_none(), "too deep");

        let big = "x".repeat(70_000);
        let expansive = format!(
            "<!DOCTYPE r [<!ENTITY a \"{big}\">]><r>{}</r>",
            "&a;".repeat(1_000)
        );
        assert!(parse_xml(&expansive).is_none(), "70 MB of expansion");

        let attrs: String = (0..=MAX_ATTRIBUTES)
            .map(|i| format!(" a{i}=\"\""))
            .collect();
        assert!(
            parse_xml(&format!("<r><p{attrs}/></r>")).is_none(),
            "attributes"
        );

        let elements = format!(
            "<!DOCTYPE r [<!ENTITY b \"{}\">]><r>{}</r>",
            "<b/>".repeat(1_000),
            "&b;".repeat(1_001)
        );
        assert!(parse_xml(&elements).is_none(), "a million elements");
    }

    /// The route the holes were reached by: `toc_labels` parses every content
    /// document, including one the detector refused. The hostile one is skipped
    /// and the rest of the book is still read.
    #[test]
    fn toc_labels_skips_a_document_the_guard_refuses() {
        let nav = "<html xmlns=\"http://www.w3.org/1999/xhtml\"><body><nav>\
                   <ol><li><a href=\"d.xhtml\">Chapter D</a></li></ol></nav></body></html>";
        let ws = container(&[
            ("OEBPS/nav.xhtml", nav),
            ("OEBPS/c.xhtml", &nested(100_000)),
        ]);
        let labels = toc_labels(&ws);
        assert_eq!(
            labels.get("OEBPS/d.xhtml").map(String::as_str),
            Some("Chapter D")
        );
    }

    /// A label is keyed by the entry it names, not by the TOC's spelling.
    #[test]
    fn toc_labels_key_the_entry_even_when_the_toc_spells_it_in_nfc() {
        let doc = format!("OEBPS/{BOLUM_NFD}.xhtml");
        let nav = format!(
            "<html xmlns=\"http://www.w3.org/1999/xhtml\"><body><nav><ol>\
             <li><a href=\"{BOLUM_NFC}.xhtml\">B\u{f6}l\u{fc}m</a></li></ol></nav></body></html>"
        );
        let ws = container(&[("OEBPS/nav.xhtml", nav.as_str()), (doc.as_str(), "x")]);
        assert!(toc_labels(&ws).contains_key(&doc));
    }

    /// The route the 0.23 `percent_decode` panic was reachable by: every nav
    /// href is resolved, so one `%` before a non-ASCII char crashed the run.
    #[test]
    fn toc_labels_reads_an_href_with_a_percent_before_a_multibyte_char() {
        let nav = "<html xmlns=\"http://www.w3.org/1999/xhtml\"><body><nav><ol>\
                   <li><a href=\"%Bölüm.xhtml\">Bölüm</a></li>\
                   <li><a href=\"d.xhtml\">Chapter D</a></li></ol></nav></body></html>";
        let labels = toc_labels(&container(&[("OEBPS/nav.xhtml", nav)]));
        assert_eq!(
            labels.get("OEBPS/d.xhtml").map(String::as_str),
            Some("Chapter D")
        );
    }

    #[test]
    fn prepared_doc_is_a_noop_when_the_document_already_parses() {
        let ok = "<html><head><title></title></head><body><p>hi</p></body></html>";
        let prepared = prepare_content_doc(ok);
        assert_eq!(prepared.inject_len, 0);
        assert_eq!(
            prepared.unshift(5..9),
            5..9,
            "no shift when nothing injected"
        );
    }

    #[test]
    fn first_heading_reads_through_the_parse_gap() {
        let doc = "<?xml version=\"1.0\"?>\n\
<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\" \"http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd\">\n\
<html xmlns=\"http://www.w3.org/1999/xhtml\"><body><h1>Title&nbsp;Here</h1></body></html>";
        assert!(parse_xml(doc).is_none());
        // collapse_ws normalizes the resolved nbsp to a plain space.
        assert_eq!(first_heading_text(doc).as_deref(), Some("Title Here"));
    }

    const GUIDE_OPF: &str = r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0">
  <guide>
    <reference type="cover" title="Cover" href="cover.xhtml"/>
    <reference type="text" title="Text" href="gone.html"/>
    <reference type="text" title="Text" href="ch1.xhtml"/>
    <reference type="cover" title="Cover" href="cover.xhtml"/>
  </guide>
</package>"#;

    fn unwrap_anchors(body: &str) -> Option<String> {
        let doc = format!("<html><body>{body}</body></html>");
        plan_nested_anchor_unwraps(&doc).map(|e| apply_edits(&doc, e))
    }

    /// The shelf's shape: a footnote reference whose outer anchor is a target,
    /// not a link.
    #[test]
    fn an_anchor_target_wrapped_around_a_link_is_unwrapped() {
        let out = unwrap_anchors(
            r##"<p><a id="bookmark1"><sup><a href="#footnote1">1</a></sup></a></p>"##,
        )
        .unwrap();
        assert!(
            out.contains(r##"<sup id="bookmark1"><a href="#footnote1">1</a></sup>"##),
            "{out}"
        );
    }

    /// A NO-BREAK SPACE beside the inner anchor is *rendered* — the author
    /// typed it — so unwrapping the outer anchor would delete a space a reader
    /// can see. Distinct from the metadata sites: the argument here is not
    /// epubcheck parity but that `trim()` swallows content in a content
    /// document. The ordinary-space case still unwraps, which is what shows the
    /// predicate did not simply stop working.
    #[test]
    fn an_outer_anchor_holding_a_no_break_space_declines() {
        assert!(
            unwrap_anchors("<p><a id=\"b1\">\u{a0}<a href=\"#f\">1</a></a></p>").is_none(),
            "the NBSP is content the unwrap would delete"
        );
        assert!(
            unwrap_anchors("<p><a id=\"b1\"> <a href=\"#f\">1</a></a></p>").is_some(),
            "insignificant whitespace is still insignificant"
        );
    }

    /// Which of two nested links to keep is not ours to decide.
    const NAV_TOC: &str = "  <nav epub:type=\"toc\">\n  <ol>\n    <li><a href=\"main-1.xhtml\">One</a></li>\n  </ol>\n</nav>";

    fn navdoc(body: &str) -> String {
        format!(
            "<?xml version='1.0' encoding='utf-8'?>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" lang=\"tr\" xml:lang=\"tr\">\n<head><title>Navigation</title></head>\n<body>\n{body}\n</body>\n</html>"
        )
    }

    fn drop_navs(body: &str) -> Option<String> {
        let doc = navdoc(body);
        plan_empty_nav_drops(&doc).map(|e| apply_edits(&doc, e))
    }

    /// The shelf's shape, all three books: a `landmarks` nav whose `<ol>` holds
    /// nothing, sitting after a populated `toc`.
    #[test]
    fn an_empty_landmarks_nav_is_dropped_whole() {
        let out = drop_navs(&format!(
            "{NAV_TOC}\n  <nav epub:type=\"landmarks\" hidden=\"\">\n  <ol></ol>\n</nav>"
        ))
        .expect("fix");
        assert!(!out.contains("landmarks"), "the whole <nav> goes: {out}");
        assert!(
            !out.contains("<ol></ol>"),
            "not just the nav's tags — the empty list goes with it"
        );
        assert!(
            out.contains("epub:type=\"toc\"") && out.contains("main-1.xhtml"),
            "the table of contents is untouched"
        );
    }

    /// Measured, not reasoned: dropping the `toc` produces
    /// `navdoc.document.missing_toc` in place of this finding.
    #[test]
    fn the_toc_nav_is_never_dropped() {
        assert!(
            drop_navs("  <nav epub:type=\"toc\">\n  <ol></ol>\n</nav>").is_none(),
            "the book would lose its table of contents and stay invalid"
        );
    }

    /// A nested empty `<ol>` inside an `<li>` draws the **identical** message
    /// with the identical (empty) params. Nothing in the report distinguishes it
    /// from the repairable shape, so only this predicate does — and getting it
    /// wrong deletes a populated table of contents.
    #[test]
    fn an_empty_ol_nested_in_an_li_is_not_the_navs_own_list() {
        assert!(
            drop_navs(
                "  <nav epub:type=\"toc\">\n  <ol>\n    <li><a href=\"main-1.xhtml\">One</a><ol></ol></li>\n  </ol>\n</nav>"
            )
            .is_none()
        );
    }

    /// A `<nav>` with no `epub:type` is unrestricted, so the detector reports
    /// nothing about its list (fixture-confirmed, and epubveri's own module
    /// comment says so). Acting on one would be repairing something nothing
    /// reported — see `navdoc_empty_navs`' doc comment.
    #[test]
    fn an_untyped_nav_is_never_touched() {
        assert!(drop_navs(&format!("{NAV_TOC}\n  <nav><ol></ol></nav>")).is_none());
    }

    /// The prefix is not the namespace. A document binding the OPS namespace to
    /// some other prefix must be read the same way.
    #[test]
    fn the_epub_type_namespace_is_matched_not_the_prefix() {
        let doc = "<?xml version='1.0' encoding='utf-8'?>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:e=\"http://www.idpf.org/2007/ops\"><head><title>N</title></head><body>\n  <nav e:type=\"toc\"><ol><li><a href=\"a.xhtml\">A</a></li></ol></nav>\n  <nav e:type=\"landmarks\"><ol></ol></nav>\n</body></html>";
        let out = apply_edits(doc, plan_empty_nav_drops(doc).expect("fix"));
        assert!(!out.contains("landmarks"));
        assert!(out.contains("e:type=\"toc\""));
    }

    #[test]
    fn an_empty_nav_carrying_a_heading_declines() {
        // Deleting it removes visible text, and filling the list is the other
        // repair — so it is not determinate.
        assert!(
            drop_navs(&format!(
                "{NAV_TOC}\n  <nav epub:type=\"landmarks\"><h2>Landmarks</h2><ol></ol></nav>"
            ))
            .is_none()
        );
    }

    #[test]
    fn an_empty_nav_whose_subtree_carries_an_id_declines() {
        // `nav.xhtml#lm` may point at it from anywhere in the book.
        for body in [
            "<nav epub:type=\"landmarks\" id=\"lm\"><ol></ol></nav>",
            "<nav epub:type=\"landmarks\"><ol id=\"lm\"></ol></nav>",
        ] {
            assert!(
                drop_navs(&format!("{NAV_TOC}\n  {body}")).is_none(),
                "deleting it would author a dangling fragment: {body}"
            );
        }
    }

    /// A list with entries is not empty, whatever else is wrong with it.
    #[test]
    fn a_populated_optional_nav_is_left_alone() {
        assert!(
            drop_navs(&format!(
                "{NAV_TOC}\n  <nav epub:type=\"landmarks\"><ol><li><a href=\"main-1.xhtml\">L</a></li></ol></nav>"
            ))
            .is_none()
        );
    }

    #[test]
    fn an_unparseable_navigation_document_declines() {
        assert!(plan_empty_nav_drops("<html><body><nav").is_none());
    }

    #[test]
    fn an_outer_anchor_that_is_a_real_link_declines() {
        assert!(unwrap_anchors(r##"<p><a href="a.xhtml"><a href="#f">1</a></a></p>"##).is_none());
    }

    #[test]
    fn an_outer_anchor_carrying_more_than_an_id_declines() {
        // The class would be lost, and re-attaching it to <sup> asserts it
        // applies there.
        assert!(
            unwrap_anchors(r##"<p><a id="b" class="note"><sup><a href="#f">1</a></sup></a></p>"##)
                .is_none()
        );
    }

    #[test]
    fn a_child_that_already_has_an_id_declines() {
        assert!(
            unwrap_anchors(r##"<p><a id="b"><sup id="s"><a href="#f">1</a></sup></a></p>"##)
                .is_none()
        );
    }

    #[test]
    fn an_anchor_wrapping_more_than_one_child_declines() {
        assert!(
            unwrap_anchors(r##"<p><a id="b"><sup><a href="#f">1</a></sup><em>x</em></a></p>"##)
                .is_none()
        );
        assert!(
            unwrap_anchors(r##"<p><a id="b">text<sup><a href="#f">1</a></sup></a></p>"##).is_none()
        );
    }

    /// The id can also land on the inner anchor itself, which then carries both.
    #[test]
    fn an_anchor_directly_wrapping_an_anchor_merges_the_two() {
        let out = unwrap_anchors(r##"<p><a id="b"><a href="#f">1</a></a></p>"##).unwrap();
        assert!(out.contains(r##"<a id="b" href="#f">1</a>"##), "{out}");
    }

    #[test]
    fn an_anchor_with_no_nested_anchor_is_untouched() {
        assert!(unwrap_anchors(r##"<p><a id="b"><sup>1</sup></a></p>"##).is_none());
    }

    // ---- fix.nested_anchor on EPUB 3 -----------------------------------

    const EPUB3_NESTED_ANCHOR: &str = "opf.content_document.no_interactive_in_a__a";

    /// One finding of `rule` in `OEBPS/ch.xhtml` holding `body`; the proposal's
    /// rule and the document after applying it, or `None` if it declined.
    fn nested_anchor_fix(rule: &'static str, body: &str) -> Option<(&'static str, String)> {
        let doc = format!(
            "<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>t</title></head><body>{body}</body></html>"
        );
        let mut ws = container(&[("OEBPS/ch.xhtml", &doc)]);
        let mut m = fixture("RSC-005", rule);
        m.location = Some("OEBPS/ch.xhtml".to_string());
        let mut report = Report::default();
        report.messages.push(m);
        let fix = nested_anchors(&report, &ws).into_iter().next()?;
        let addressed = fix.addresses_rule?;
        fix.apply(&mut ws);
        Some((addressed, ws.get_text("OEBPS/ch.xhtml")?))
    }

    /// epublift's upgrade output: the EPUB 2 finding has become the Schematron
    /// one, and the same repair answers it, under the rule it was given.
    #[test]
    fn on_epub3_an_anchor_target_around_a_link_is_unwrapped() {
        let (rule, out) = nested_anchor_fix(
            EPUB3_NESTED_ANCHOR,
            r##"<p><a id="b1"><sup><a href="#f1">1</a></sup></a></p>"##,
        )
        .expect("proposed");
        assert_eq!(rule, EPUB3_NESTED_ANCHOR);
        assert!(
            out.contains(r##"<sup id="b1"><a href="#f1">1</a></sup>"##),
            "{out}"
        );
    }

    #[test]
    fn on_epub2_the_proposal_still_names_the_epub2_rule() {
        let (rule, _) = nested_anchor_fix(
            "htm.epub2_dom.nested_anchor",
            r##"<p><a id="b1"><sup><a href="#f1">1</a></sup></a></p>"##,
        )
        .expect("proposed");
        assert_eq!(rule, "htm.epub2_dom.nested_anchor");
    }

    /// The EPUB 3 pattern also reports an `<a>` inside a `<button>`. That is
    /// not an anchor target around a link, and nothing is proposed for it.
    #[test]
    fn on_epub3_an_anchor_inside_a_button_is_left_alone() {
        assert!(
            nested_anchor_fix(
                EPUB3_NESTED_ANCHOR,
                r##"<p><button id="b1"><a href="#f1">1</a></button></p>"##
            )
            .is_none()
        );
    }

    /// A sibling Schematron pattern (a `<button>` inside an `<a>`) is not ours,
    /// even in a document that holds the shape we do repair.
    #[test]
    fn another_interactive_content_pattern_is_not_dispatched() {
        assert!(
            nested_anchor_fix(
                "opf.content_document.no_interactive_in_a__button",
                r##"<p><a id="b1"><sup><a href="#f1">1</a></sup></a></p>"##
            )
            .is_none()
        );
    }

    /// A package with the given `unique-identifier` and `<dc:identifier>` list,
    /// each entry an `(id, value)` pair where an empty id means none.
    fn ident_package(uid: &str, idents: &[(&str, &str)]) -> String {
        let body: String = idents
            .iter()
            .map(|(id, v)| {
                let attr = if id.is_empty() {
                    String::new()
                } else {
                    format!(" id=\"{id}\"")
                };
                if v.is_empty() {
                    format!("    <dc:identifier{attr}/>\n")
                } else {
                    format!("    <dc:identifier{attr}>{v}</dc:identifier>\n")
                }
            })
            .collect();
        format!(
            r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="{uid}">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
{body}    <dc:title>A Book</dc:title>
  </metadata>
</package>"#
        )
    }

    fn ident_plan(opf: &str, extra: &[(&str, &str)]) -> Option<String> {
        let mut files = vec![("OEBPS/package.opf", opf)];
        files.extend_from_slice(extra);
        let ws = container(&files);
        let plan = plan_package_identifier(opf, &ws)?;
        let mut edits = vec![MetaEdit {
            range: plan.insert_at..plan.insert_at,
            replacement: format!(" id=\"{}\"", plan.uid),
        }];
        if let Some(d) = plan.drop_empty {
            edits.push(MetaEdit {
                range: d,
                replacement: String::new(),
            });
        }
        Some(apply_edits(opf, edits))
    }

    #[test]
    fn the_declared_id_is_attached_to_the_one_real_identifier() {
        let opf = ident_package("uuid", &[("", "urn:uuid:abc")]);
        let out = ident_plan(&opf, &[]).unwrap();
        assert!(
            out.contains(r#"<dc:identifier id="uuid">urn:uuid:abc</dc:identifier>"#),
            "{out}"
        );
    }

    /// A UUID and an ISBN are both legitimate publication identifiers, and which
    /// is canonical is an editorial decision.
    #[test]
    fn two_candidate_identifiers_decline() {
        let opf = ident_package("uuid", &[("", "urn:uuid:abc"), ("", "978-1-2345-6789-0")]);
        assert!(ident_plan(&opf, &[]).is_none());
    }

    #[test]
    fn no_identifier_at_all_declines_rather_than_generating_one() {
        let opf = ident_package("uuid_id", &[]);
        assert!(ident_plan(&opf, &[]).is_none());
    }

    #[test]
    fn an_empty_declared_identifier_hands_its_id_over_and_is_dropped() {
        let opf = ident_package("bookid", &[("bookid", ""), ("", "urn:uuid:abc")]);
        let out = ident_plan(&opf, &[]).unwrap();
        assert!(
            out.contains(r#"<dc:identifier id="bookid">urn:uuid:abc</dc:identifier>"#),
            "the real identifier takes the declared id: {out}"
        );
        assert!(
            !out.contains(r#"<dc:identifier id="bookid"/>"#),
            "and the empty element is gone: {out}"
        );
    }

    #[test]
    fn an_empty_declared_identifier_with_two_siblings_declines() {
        let opf = ident_package(
            "bookid",
            &[("bookid", ""), ("", "urn:uuid:abc"), ("", "9786050918120")],
        );
        assert!(ident_plan(&opf, &[]).is_none());
    }

    /// Attaching the id to an empty element would clear OPF-030 and raise the
    /// empty-identifier finding in its place.
    #[test]
    fn a_candidate_that_is_itself_empty_declines() {
        let opf = ident_package("uuid", &[("", "")]);
        assert!(ident_plan(&opf, &[]).is_none());
    }

    /// A padded `unique-identifier` is compared as written against a trimmed
    /// `id`, so no `id` we could write would resolve it; one with a no-break
    /// space resolves only through an `id` that is itself invalid.
    #[test]
    fn a_padded_unique_identifier_is_declined() {
        let opf = ident_package("uuid ", &[("", "urn:uuid:abc")]);
        assert!(ident_plan(&opf, &[]).is_none());
        let opf = ident_package("uuid\u{a0}", &[("", "urn:uuid:abc")]);
        assert!(ident_plan(&opf, &[]).is_none());
    }

    /// An `id` ending in a no-break space does not resolve `uuid`, so the
    /// identifier without an `id` is still the one candidate.
    #[test]
    fn an_id_padded_with_a_no_break_space_does_not_resolve() {
        let opf = ident_package("uuid", &[("uuid\u{a0}", "old"), ("", "urn:uuid:abc")]);
        let out = ident_plan(&opf, &[]).expect("OPF-030 is real here");
        assert!(
            out.contains("<dc:identifier id=\"uuid\">urn:uuid:abc"),
            "{out}"
        );
    }

    /// The identifier's text is trimmed as epubveri trims it, so a value that
    /// is only a no-break space is a value, not an empty element.
    #[test]
    fn an_identifier_of_one_no_break_space_is_not_empty() {
        // With an empty reading, the id-less identifier would be moved onto.
        let opf = ident_package("uuid", &[("uuid", "\u{a0}"), ("", "urn:uuid:abc")]);
        assert!(ident_plan(&opf, &[]).is_none(), "already resolved");
    }

    #[test]
    fn an_identifier_that_already_resolves_is_left_alone() {
        let opf = ident_package("uuid", &[("uuid", "urn:uuid:abc"), ("", "isbn")]);
        assert!(ident_plan(&opf, &[]).is_none());
    }

    /// The repair is what first lets the NCX be compared against the package, so
    /// the `dtb:uid` travels in the same proposal — approving half would leave a
    /// finding epubsana created itself.
    #[test]
    fn the_ncx_uid_is_synced_in_the_same_proposal() {
        let opf = ident_package("uuid", &[("", "urn:uuid:abc")]);
        let ncx = "<ncx><head><meta name=\"dtb:uid\" content=\"stale\"/></head></ncx>";
        let ws = container(&[("OEBPS/package.opf", &opf), ("OEBPS/toc.ncx", ncx)]);
        let plan = plan_package_identifier(&opf, &ws).unwrap();
        assert_eq!(plan.ncx.len(), 1, "the NCX must come along");
        let (name, edit) = &plan.ncx[0];
        let out = apply_edits(ncx, vec![edit.clone()]);
        assert_eq!(name, "OEBPS/toc.ncx");
        assert!(out.contains("urn:uuid:abc"), "{out}");
    }

    #[test]
    fn an_ncx_that_already_agrees_produces_no_edit() {
        let opf = ident_package("uuid", &[("", "urn:uuid:abc")]);
        let ncx = "<ncx><head><meta name=\"dtb:uid\" content=\"urn:uuid:abc\"/></head></ncx>";
        let ws = container(&[("OEBPS/package.opf", &opf), ("OEBPS/toc.ncx", ncx)]);
        assert!(plan_package_identifier(&opf, &ws).unwrap().ncx.is_empty());
    }

    #[test]
    fn an_attribute_is_inserted_just_past_the_element_name() {
        assert_eq!(
            element_name_end("<dc:identifier>x</dc:identifier>", 0),
            Some(14)
        );
        assert_eq!(element_name_end("<identifier/>", 0), Some(11));
        assert_eq!(element_name_end("<dc:identifier a=\"1\"/>", 0), Some(14));
    }

    #[test]
    fn a_relative_path_is_computed_from_the_referring_documents_directory() {
        assert_eq!(
            relative_path("1/Bolum013.xhtml", "1/DiPNOTLAR.xhtml").as_deref(),
            Some("DiPNOTLAR.xhtml")
        );
        assert_eq!(
            relative_path("OEBPS/text/ch1.xhtml", "OEBPS/images/x.svg").as_deref(),
            Some("../images/x.svg")
        );
        assert_eq!(
            relative_path("ch1.xhtml", "OEBPS/text/ch2.xhtml").as_deref(),
            Some("OEBPS/text/ch2.xhtml")
        );
    }

    #[test]
    fn a_reference_is_only_matched_as_a_whole_attribute_value() {
        let t = r##"<a href="../Text/a.xhtml#k1">x</a><a href='../Text/a.xhtml#k2'>y</a>"##;
        let span = quoted_attr_span(t, "../Text/a.xhtml#k1").unwrap();
        assert_eq!(&t[span], "../Text/a.xhtml#k1");
        assert!(
            quoted_attr_span(t, "../Text/a.xhtml#k2").is_some(),
            "single quotes too"
        );
        // A prefix of a longer value must not match: the value ends at `#k1`.
        assert!(quoted_attr_span(t, "../Text/a.xhtml").is_none());
    }

    /// The book the shelf brought: a document links one directory up to a file
    /// that now sits beside it.
    #[test]
    fn a_stale_path_is_repointed_and_the_fragment_carried_across() {
        let ws = container(&[
            (
                "1/Bolum013.xhtml",
                r##"<html><body><a href="../Text/NOTES.xhtml#a8">note</a></body></html>"##,
            ),
            (
                "1/NOTES.xhtml",
                r#"<html><body><p id="a8">the note</p></body></html>"#,
            ),
        ]);
        let names: Vec<String> = ws.names().cloned().collect();
        assert_eq!(
            repointed_reference(&ws, &names, "1/Bolum013.xhtml", "../Text/NOTES.xhtml#a8")
                .as_deref(),
            Some("NOTES.xhtml#a8")
        );
    }

    /// Clearing RSC-007 by creating a dangling RSC-012 is not a repair.
    #[test]
    fn a_fragment_missing_from_the_target_declines() {
        let ws = container(&[
            ("1/ch.xhtml", "<html><body/></html>"),
            (
                "1/NOTES.xhtml",
                r#"<html><body><p id="other">x</p></body></html>"#,
            ),
        ]);
        let names: Vec<String> = ws.names().cloned().collect();
        assert!(repointed_reference(&ws, &names, "1/ch.xhtml", "../Text/NOTES.xhtml#a8").is_none());
    }

    #[test]
    fn an_ambiguous_basename_declines() {
        let ws = container(&[
            ("1/ch.xhtml", "<html><body/></html>"),
            ("1/NOTES.xhtml", r#"<html><body id="a8"/></html>"#),
            ("2/NOTES.xhtml", r#"<html><body id="a8"/></html>"#),
        ]);
        let names: Vec<String> = ws.names().cloned().collect();
        assert!(
            repointed_reference(&ws, &names, "1/ch.xhtml", "../Text/NOTES.xhtml#a8").is_none(),
            "which NOTES.xhtml it meant is a guess"
        );
    }

    #[test]
    fn a_basename_matching_nothing_declines() {
        let ws = container(&[("1/ch.xhtml", "<html><body/></html>")]);
        let names: Vec<String> = ws.names().cloned().collect();
        assert!(repointed_reference(&ws, &names, "1/ch.xhtml", "gone.xhtml").is_none());
    }

    /// The shapes that closed this rule the first time, still declined.
    #[test]
    fn external_and_junk_references_decline() {
        let ws = container(&[
            ("1/ch.xhtml", "<html><body/></html>"),
            ("1/copenhagen.htm", "<html><body/></html>"),
        ]);
        let names: Vec<String> = ws.names().cloned().collect();
        for raw in [
            "https://example.com/copenhagen.htm",
            "www.mfa.gov.tr/grupa/copenhagen.htm",
            "XXXXXXXXXXXXXXXX",
            "1/copen%20hagen.htm",
        ] {
            assert!(
                repointed_reference(&ws, &names, "1/ch.xhtml", raw).is_none(),
                "{raw} must decline"
            );
        }
    }

    /// Plan and apply the duplicate-id renames the way the fixer does.
    fn dedup_ids(doc: &str, dups: &[&str]) -> String {
        let mut used = existing_ids(doc);
        let mut out = doc.to_string();
        for dup in dups {
            let occ = attr_occurrences(doc, dup);
            if occ < 2 {
                continue;
            }
            let stem = sanitize_ncname(dup).unwrap_or_else(|| (*dup).to_string());
            let news: Vec<String> = (1..occ)
                .map(|_| {
                    let new = make_unique(stem.clone(), &used);
                    used.insert(new.clone());
                    new
                })
                .collect();
            out = rename_later_id_occurrences(&out, dup, &news);
        }
        out
    }

    #[test]
    fn the_first_occurrence_keeps_the_id_and_later_ones_are_renamed() {
        let doc =
            r#"<html><body><p id="a">one</p><p id="a">two</p><p id="a">three</p></body></html>"#;
        let out = dedup_ids(doc, &["a"]);
        assert_eq!(
            out,
            r#"<html><body><p id="a">one</p><p id="a-2">two</p><p id="a-3">three</p></body></html>"#
        );
    }

    /// The load-bearing claim of the spec: a fragment already resolves to the
    /// first element carrying the id, so keeping the first means every link
    /// still points where it pointed.
    #[test]
    fn a_reference_to_the_duplicated_id_still_resolves_to_the_same_element() {
        let doc = r##"<html><body><a href="#a">go</a><p id="a">first</p><p id="a">second</p></body></html>"##;
        let out = dedup_ids(doc, &["a"]);
        assert!(
            out.contains(r##"href="#a""##),
            "the reference is untouched: {out}"
        );
        assert!(
            out.contains(r#"<p id="a">first</p>"#),
            "and its target is unchanged: {out}"
        );
        assert!(out.contains(r#"id="a-2""#));
    }

    #[test]
    fn a_new_name_avoids_ids_already_in_the_document() {
        let doc =
            r#"<html><body><p id="a">1</p><p id="a">2</p><p id="a-2">taken</p></body></html>"#;
        let out = dedup_ids(doc, &["a"]);
        assert!(out.contains(r#"id="a-3""#), "must skip a-2: {out}");
        assert!(
            out.contains(r#"id="a-2">taken"#),
            "the squatter is untouched"
        );
    }

    /// A value that is both duplicated and not an NCName must not yield more
    /// invalid names than it found.
    #[test]
    fn a_duplicated_invalid_ncname_is_renamed_from_a_sanitized_stem() {
        let doc = r#"<html><body><p id="09">1</p><p id="09">2</p></body></html>"#;
        let out = dedup_ids(doc, &["09"]);
        assert!(out.contains(r#"id="id_09""#), "{out}");
        assert!(
            out.contains(r#"<p id="09">1</p>"#),
            "the first keeps its value, for the invalid-id fixer to consider"
        );
    }

    #[test]
    fn a_stale_finding_renames_nothing() {
        // The value no longer occurs twice — an earlier fix already moved it.
        let doc = r#"<html><body><p id="a">only</p></body></html>"#;
        assert_eq!(dedup_ids(doc, &["a"]), doc);
    }

    #[test]
    fn only_the_reported_id_is_touched() {
        let doc = r#"<html><body><p id="a">1</p><p id="a">2</p><p id="b">3</p><p id="b">4</p></body></html>"#;
        let out = dedup_ids(doc, &["a"]);
        assert!(out.contains(r#"id="a-2""#));
        assert!(
            out.contains(r#"<p id="b">3</p><p id="b">4</p>"#),
            "b was not reported, so it is left alone: {out}"
        );
    }

    /// An EPUB 2 package with `{cover}` and `{spine}` substituted in.
    fn package(cover_item: &str, meta: &str, spine: &str) -> String {
        format!(
            r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>A Book</dc:title>
    {meta}
  </metadata>
  <manifest>
    {cover_item}
    <item href="ch1.xhtml" id="ch1" media-type="application/xhtml+xml"/>
  </manifest>
  <spine {spine}><itemref idref="ch1"/></spine>
</package>"#
        )
    }

    fn droppable(opf: &str, attrs: &[&str]) -> Vec<String> {
        let set: BTreeSet<String> = attrs.iter().map(|s| s.to_string()).collect();
        compute_epub3_attr_edits(opf, &set)
            .map(|v| v.into_iter().map(|d| d.name).collect())
            .unwrap_or_default()
    }

    const COVER_PROPS: &str =
        r#"<item href="c.jpg" id="cover-image" media-type="image/jpeg" properties="cover-image"/>"#;
    const COVER_META: &str = r#"<meta name="cover" content="cover-image"/>"#;

    #[test]
    fn a_redundant_cover_property_is_dropped() {
        let opf = package(COVER_PROPS, COVER_META, r#"toc="ncx""#);
        assert_eq!(droppable(&opf, &["properties"]), vec!["properties"]);
        let set = BTreeSet::from(["properties".to_string()]);
        let edits = compute_epub3_attr_edits(&opf, &set)
            .unwrap()
            .into_iter()
            .map(|d| d.edit)
            .collect();
        let out = apply_edits(&opf, edits);
        assert!(!out.contains("properties"));
        assert!(
            out.contains(r#"id="cover-image" media-type="image/jpeg"/>"#),
            "the attribute goes with its leading space: {out}"
        );
        assert!(out.contains(COVER_META), "the EPUB 2 declaration stays");
    }

    #[test]
    fn a_cover_property_with_no_legacy_meta_is_declined() {
        // Then the attribute is the ONLY cover declaration — dropping it loses
        // the cover.
        let opf = package(COVER_PROPS, "", r#"toc="ncx""#);
        assert!(droppable(&opf, &["properties"]).is_empty());
    }

    #[test]
    fn a_cover_property_whose_meta_names_another_item_is_declined() {
        let opf = package(
            COVER_PROPS,
            r#"<meta name="cover" content="some-other-item"/>"#,
            r#"toc="ncx""#,
        );
        assert!(droppable(&opf, &["properties"]).is_empty());
    }

    #[test]
    fn a_property_that_is_not_the_cover_is_declined() {
        // EPUB 2 has no equivalent declaration for these, so dropping one would
        // discard a real claim about the document.
        for token in ["nav", "mathml", "scripted", "cover-image mathml"] {
            let item = format!(
                r#"<item href="c.xhtml" id="cover-image" media-type="application/xhtml+xml" properties="{token}"/>"#
            );
            let opf = package(&item, COVER_META, r#"toc="ncx""#);
            assert!(
                droppable(&opf, &["properties"]).is_empty(),
                "properties={token:?} must decline"
            );
        }
    }

    #[test]
    fn a_default_page_progression_direction_is_dropped() {
        let opf = package(
            COVER_PROPS,
            COVER_META,
            r#"toc="ncx" page-progression-direction="ltr""#,
        );
        assert_eq!(
            droppable(&opf, &["page-progression-direction"]),
            vec!["page-progression-direction"]
        );
    }

    #[test]
    fn a_right_to_left_reading_direction_is_declined() {
        // Authored information EPUB 2 has nowhere to put — a reason to leave the
        // book alone, not to erase it.
        let opf = package(
            COVER_PROPS,
            COVER_META,
            r#"toc="ncx" page-progression-direction="rtl""#,
        );
        assert!(droppable(&opf, &["page-progression-direction"]).is_empty());
    }

    #[test]
    fn only_the_attributes_the_finding_named_are_considered() {
        let opf = package(
            COVER_PROPS,
            COVER_META,
            r#"toc="ncx" page-progression-direction="ltr""#,
        );
        // The finding named only `properties`, so the spine attribute is not
        // touched even though it would qualify.
        assert_eq!(droppable(&opf, &["properties"]), vec!["properties"]);
    }

    // ---- fix.mimetype_packaging: PKG-005 ------------------------------

    fn one_finding(id: &'static str, rule: &'static str) -> Report {
        let mut r = Report::default();
        r.messages.push(fixture(id, rule));
        r
    }

    /// An extra field in `mimetype`'s header is repaired by the same
    /// re-emission that repairs its position, and is proposed on its own.
    #[test]
    fn a_mimetype_extra_field_is_proposed_on_its_own() {
        let ws = container(&[("META-INF/container.xml", "<container/>")]);
        let fixes = mimetype_packaging(&one_finding("PKG-005", MIMETYPE_EXTRA_FIELD), &ws);
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes[0].addresses_id, "PKG-005");
        assert!(fixes[0].title.contains("extra field"), "{}", fixes[0].title);
    }

    /// Both at once is one edit, addressed to the larger change.
    #[test]
    fn a_misplaced_mimetype_with_an_extra_field_is_one_fix() {
        let ws = container(&[("META-INF/container.xml", "<container/>")]);
        let mut r = one_finding("PKG-005", MIMETYPE_EXTRA_FIELD);
        r.messages
            .extend(one_finding("PKG-006", MIMETYPE_NOT_FIRST).messages);
        let fixes = mimetype_packaging(&r, &ws);
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes[0].addresses_id, "PKG-006");
    }

    /// `br_book`'s container with `mimetype` still first but compressed
    /// with `method`; every other entry is copied as it is.
    fn mimetype_first_with(method: zip::CompressionMethod) -> Workspace {
        mimetype_book(method, b"application/epub+zip")
    }

    /// The same, with `content` in place of the `mimetype` bytes.
    fn mimetype_book(method: zip::CompressionMethod, content: &[u8]) -> Workspace {
        use std::io::{Read, Write};
        let src = br_book(b"p { margin: 0 }", "", "<body><p>one</p></body>", &[])
            .serialize()
            .unwrap();
        let mut a = zip::ZipArchive::new(std::io::Cursor::new(src)).unwrap();
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            for i in 0..a.len() {
                let mut e = a.by_index(i).unwrap();
                let name = e.name().unwrap().to_string();
                let mut body = Vec::new();
                e.read_to_end(&mut body).unwrap();
                if name == "mimetype" {
                    body = content.to_vec();
                }
                let m = if name == "mimetype" {
                    method
                } else {
                    e.compression()
                };
                let opts = zip::write::SimpleFileOptions::default().compression_method(m);
                zip.start_file(name, opts).unwrap();
                zip.write_all(&body).unwrap();
            }
            zip.finish().unwrap();
        }
        Workspace::load(&buf).unwrap()
    }

    /// The `(id, rule)` of every finding in `ws`, sorted.
    fn finding_keys(ws: &Workspace) -> Vec<(&'static str, Option<&'static str>)> {
        let mut v: Vec<_> = ws
            .detect()
            .unwrap()
            .messages
            .iter()
            .map(|m| (m.id, m.rule))
            .collect();
        v.sort();
        v
    }

    /// A `mimetype` first but deflated, through the real detector: the
    /// proposal names `PKG-007`, and after it the entry is first, stored,
    /// with the same bytes, and the book's findings are those of the same
    /// book stored.
    #[test]
    fn a_compressed_mimetype_is_stored() {
        let stored = finding_keys(&mimetype_first_with(zip::CompressionMethod::Stored));
        let mut ws = mimetype_first_with(zip::CompressionMethod::Deflated);
        let mut expected = stored.clone();
        expected.push(("PKG-007", Some(MIMETYPE_NOT_STORED)));
        expected.sort();
        assert_eq!(finding_keys(&ws), expected);
        let report = ws.detect().unwrap();
        let fixes = mimetype_packaging(&report, &ws);
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes[0].addresses_id, "PKG-007");
        assert_eq!(fixes[0].addresses_rule, Some(MIMETYPE_NOT_STORED));
        assert!(
            fixes[0].title.contains("uncompressed"),
            "{}",
            fixes[0].title
        );
        let fix = fixes.into_iter().next().unwrap();
        fix.apply(&mut ws);
        let out = ws.serialize().unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(out)).unwrap();
        {
            let first = z.by_index(0).unwrap();
            assert_eq!(first.name().unwrap(), "mimetype");
            assert_eq!(first.compression(), zip::CompressionMethod::Stored);
        }
        assert_eq!(ws.get_text("mimetype").unwrap(), "application/epub+zip");
        assert_eq!(finding_keys(&ws), stored);
    }

    /// `PKG-007`'s other rule is about the bytes, which the re-emission
    /// writes unchanged: not proposed. A stored `mimetype` gets nothing.
    #[test]
    fn a_mimetype_with_wrong_content_is_not_repackaged() {
        let ws = mimetype_first_with(zip::CompressionMethod::Stored);
        assert!(
            !finding_keys(&ws)
                .iter()
                .any(|(id, _)| id.starts_with("PKG-"))
        );
        assert!(mimetype_packaging(&ws.detect().unwrap(), &ws).is_empty());
        let mut r = one_finding("PKG-007", "unused");
        r.messages[0].rule = Some("ocf.mimetype.wrong_content");
        assert!(mimetype_packaging(&r, &ws).is_empty());
    }

    /// Compressed and with an extra field: one edit, addressed to the
    /// compression; misplaced as well: addressed to the move.
    #[test]
    fn mimetype_packaging_names_the_largest_change() {
        let ws = container(&[("META-INF/container.xml", "<container/>")]);
        let mut r = one_finding("PKG-005", MIMETYPE_EXTRA_FIELD);
        let c = one_finding("PKG-007", MIMETYPE_NOT_STORED);
        r.messages.extend(c.messages);
        let fixes = mimetype_packaging(&r, &ws);
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes[0].addresses_id, "PKG-007");
        r.messages
            .extend(one_finding("PKG-006", MIMETYPE_NOT_FIRST).messages);
        let fixes = mimetype_packaging(&r, &ws);
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes[0].addresses_id, "PKG-006");
        assert_eq!(fixes[0].addresses_rule, Some(MIMETYPE_NOT_FIRST));
    }

    // ---- fix.mimetype_content ----------------------------------------

    /// Each spelling of the EPUB media type, through the real detector: one
    /// proposal; after it the entry is exactly the 20 bytes, still first and
    /// stored, and the findings are those of the correct book.
    #[test]
    fn a_misspelled_mimetype_is_written_exactly() {
        let stored = finding_keys(&mimetype_first_with(zip::CompressionMethod::Stored));
        for content in [
            &b"application/epub+zip\n"[..],
            b"application/epub+zip\r\n",
            "\u{feff}application/epub+zip".as_bytes(),
            b" application/epub+zip",
            b"\tapplication/epub+zip ",
            b"APPLICATION/EPUB+ZIP",
            b"Application/Epub+Zip\n",
        ] {
            let why = String::from_utf8_lossy(content).into_owned();
            let mut ws = mimetype_book(zip::CompressionMethod::Stored, content);
            let report = ws.detect().unwrap();
            assert!(
                report
                    .messages
                    .iter()
                    .any(|m| m.rule == Some(MIMETYPE_WRONG_CONTENT)),
                "{why:?}: the fixture must carry the finding"
            );
            assert!(mimetype_packaging(&report, &ws).is_empty(), "{why:?}");
            let fixes = mimetype_content(&report, &ws);
            assert_eq!(fixes.len(), 1, "{why:?}");
            assert_eq!(fixes[0].tier, Tier::ConfirmNeeded);
            fixes.into_iter().next().unwrap().apply(&mut ws);
            let out = ws.serialize().unwrap();
            let mut z = zip::ZipArchive::new(std::io::Cursor::new(out)).unwrap();
            let mut first = z.by_index(0).unwrap();
            assert_eq!(first.name().unwrap(), "mimetype");
            assert_eq!(first.compression(), zip::CompressionMethod::Stored);
            let mut body = Vec::new();
            std::io::Read::read_to_end(&mut first, &mut body).unwrap();
            assert_eq!(body, b"application/epub+zip", "{why:?}");
            drop(first);
            assert_eq!(finding_keys(&ws), stored, "{why:?}");
        }
    }

    /// Another media type, a parameter, a character HTTP whitespace does not
    /// cover, a second BOM, or bytes that are not UTF-8: reported, and not
    /// proposed.
    #[test]
    fn a_mimetype_naming_something_else_is_left_alone() {
        for content in [
            &b"application/epub"[..],
            b"application/zip",
            b"application/epub+zip; charset=utf-8",
            b"application/epub+zip\x0c",
            "application/epub+zip\u{a0}".as_bytes(),
            "\u{feff}\u{feff}application/epub+zip".as_bytes(),
            b"application/epub+zip\xff",
            b"application/ epub+zip",
            b"",
        ] {
            let why = String::from_utf8_lossy(content).into_owned();
            let ws = mimetype_book(zip::CompressionMethod::Stored, content);
            let report = ws.detect().unwrap();
            assert!(
                report
                    .messages
                    .iter()
                    .any(|m| m.rule == Some(MIMETYPE_WRONG_CONTENT)),
                "{why:?}: the fixture must carry the finding"
            );
            assert!(mimetype_content(&report, &ws).is_empty(), "{why:?}");
        }
    }

    /// Compressed and misspelled: both fixes, in plan order, compose. The
    /// re-emission writes the new bytes, and nothing is left.
    #[test]
    fn a_compressed_misspelled_mimetype_takes_both_fixes() {
        let stored = finding_keys(&mimetype_first_with(zip::CompressionMethod::Stored));
        let mut ws = mimetype_book(zip::CompressionMethod::Deflated, b"application/epub+zip\n");
        let report = ws.detect().unwrap();
        let fixes: Vec<_> = plan(&report, &ws, crate::Goal::Valid)
            .into_iter()
            .filter(|f| f.fix_id.starts_with("fix.mimetype_"))
            .collect();
        let ids: Vec<_> = fixes.iter().map(|f| f.fix_id).collect();
        assert_eq!(ids, ["fix.mimetype_packaging", "fix.mimetype_content"]);
        for f in fixes {
            f.apply(&mut ws);
        }
        let out = ws.serialize().unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(out)).unwrap();
        assert_eq!(
            z.by_index(0).unwrap().compression(),
            zip::CompressionMethod::Stored
        );
        assert_eq!(ws.get_text("mimetype").unwrap(), "application/epub+zip");
        assert_eq!(finding_keys(&ws), stored);
    }

    /// Only `wrong_content` is read: the same bytes under the other rule, and
    /// an exact entry under this one, get nothing.
    #[test]
    fn mimetype_content_reads_only_its_rule() {
        let ws = mimetype_book(zip::CompressionMethod::Stored, b"application/epub+zip\n");
        let mut r = one_finding("PKG-007", "unused");
        r.messages[0].rule = Some(MIMETYPE_NOT_STORED);
        assert!(mimetype_content(&r, &ws).is_empty());
        r.messages[0].rule = Some(MIMETYPE_WRONG_CONTENT);
        assert_eq!(mimetype_content(&r, &ws).len(), 1);
        let exact = mimetype_first_with(zip::CompressionMethod::Stored);
        assert!(mimetype_content(&r, &exact).is_empty());
    }

    // ---- fix.viewport_name_case --------------------------------------

    /// A fixed-layout EPUB 3 book whose one spine document has `head` in its
    /// `<head>` after the title.
    fn fxl_book(head: &str) -> Workspace {
        use std::io::Write;
        let chapter = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xml:lang="en" lang="en"><head><title>t</title>{head}</head><body><p>one</p></body></html>"#
        );
        let nav = r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" xml:lang="en" lang="en"><head><title>n</title></head><body><nav epub:type="toc"><ol><li><a href="c.xhtml">c</a></li></ol></nav></body></html>"#;
        let opf = r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">urn:uuid:0b4cbe6e-5b4a-4c4e-9e5e-6d8f1f3c2a10</dc:identifier><dc:title>t</dc:title><dc:language>en</dc:language><meta property="dcterms:modified">2026-11-22T00:00:00Z</meta><meta property="rendition:layout">pre-paginated</meta></metadata>
  <manifest><item href="c.xhtml" id="c" media-type="application/xhtml+xml"/><item href="nav.xhtml" id="nav" media-type="application/xhtml+xml" properties="nav"/></manifest>
  <spine><itemref idref="c"/></spine>
</package>"#;
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            let stored = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            for (name, body) in [
                ("mimetype", "application/epub+zip"),
                (
                    "META-INF/container.xml",
                    r#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
                ),
                ("content.opf", opf),
                ("nav.xhtml", nav),
                ("c.xhtml", chapter.as_str()),
            ] {
                zip.start_file(name, stored).unwrap();
                zip.write_all(body.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
        }
        Workspace::load(&buf).unwrap()
    }

    const FXL_VIEWPORT: &str = r#"<meta name="viewport" content="width=1200, height=600"/>"#;

    /// The template is clean with the exact tag, and draws `HTM-046` without.
    #[test]
    fn fxl_book_is_a_clean_fixture() {
        assert_eq!(finding_keys(&fxl_book(FXL_VIEWPORT)), []);
        assert_eq!(
            finding_keys(&fxl_book("")),
            [("HTM-046", Some(VIEWPORT_MISSING_META))]
        );
    }

    /// Each other case, padded or not, through the real detector: only the
    /// letters change, and the book ends clean.
    #[test]
    fn a_viewport_named_in_another_case_is_lowercased() {
        for name in ["Viewport", "VIEWPORT", " ViewPort ", "viewporT"] {
            let head = FXL_VIEWPORT.replace(r#"name="viewport""#, &format!(r#"name="{name}""#));
            let mut ws = fxl_book(&head);
            let before = ws.get_text("c.xhtml").unwrap();
            let report = ws.detect().unwrap();
            assert_eq!(
                finding_keys(&ws),
                [("HTM-046", Some(VIEWPORT_MISSING_META))],
                "{name}"
            );
            let fixes = viewport_name_case(&report, &ws);
            assert_eq!(fixes.len(), 1, "{name}");
            assert_eq!(fixes[0].tier, Tier::AutoSafe);
            let planned: Vec<_> = plan(&report, &ws, crate::Goal::Valid)
                .into_iter()
                .map(|f| f.fix_id)
                .collect();
            assert_eq!(planned, ["fix.viewport_name_case"], "{name}");
            fixes.into_iter().next().unwrap().apply(&mut ws);
            let lower = format!(r#"name="{}""#, name.to_ascii_lowercase());
            assert_eq!(
                ws.get_text("c.xhtml").unwrap(),
                before.replace(&format!(r#"name="{name}""#), &lower),
                "{name}"
            );
            assert_eq!(finding_keys(&ws), [], "{name}");
        }
    }

    /// No such tag, two of them, an exact one beside it, another name, a
    /// character reference, a tab the parser normalizes, or a `content` the
    /// viewport grammar rejects (the trial): nothing proposed.
    #[test]
    fn a_viewport_name_case_is_declined_where_it_is_not_the_one_tag() {
        let named =
            |name: &str, content: &str| format!(r#"<meta name="{name}" content="{content}"/>"#);
        let ok = "width=1200, height=600";
        for (why, head) in [
            ("none", String::new()),
            (
                "two",
                format!("{}{}", named("Viewport", ok), named("VIEWPORT", ok)),
            ),
            ("other name", named("Viewports", ok)),
            ("char ref", named("&#86;iewport", ok)),
            ("tab", named("\tViewport", ok)),
            (
                "namespaced",
                format!(r#"<meta xmlns:x="urn:x" x:name="Viewport" content="{ok}"/>"#),
            ),
            ("bad content", named("Viewport", "width=1200")),
        ] {
            let ws = fxl_book(&head);
            let report = ws.detect().unwrap();
            assert!(
                report.messages.iter().any(|m| m.id == "HTM-046"),
                "{why}: the fixture must carry the finding"
            );
            assert!(viewport_name_case(&report, &ws).is_empty(), "{why}");
        }
        // An exact tag beside a miscased one: no HTM-046, and the span
        // finder declines on its own.
        let both = format!("{FXL_VIEWPORT}{}", named("Viewport", ok));
        assert!(viewport_name_span(&fxl_book(&both).get_text("c.xhtml").unwrap()).is_none());
    }

    /// Only `HTM-046` with its own key is read, and only where it is located.
    #[test]
    fn viewport_name_case_reads_only_its_finding() {
        let head = FXL_VIEWPORT.replace(r#"name="viewport""#, r#"name="Viewport""#);
        let ws = fxl_book(&head);
        let mut r = ws.detect().unwrap();
        assert_eq!(viewport_name_case(&r, &ws).len(), 1);
        r.messages[0].rule = Some("htm.other");
        assert!(viewport_name_case(&r, &ws).is_empty());
        // The proposal carries the finding's own severity.
        r.messages[0].rule = Some(VIEWPORT_MISSING_META);
        r.messages[0].severity = Severity::Warning;
        let fixes = viewport_name_case(&r, &ws);
        assert_eq!(fixes[0].addresses_rule, r.messages[0].rule);
        assert_eq!(fixes[0].addresses_severity, r.messages[0].severity);
        r.messages[0].location = Some("nav.xhtml".to_string());
        assert!(viewport_name_case(&r, &ws).is_empty());
    }

    // ---- fix.charset_label / fix.charset_transcode --------------------

    /// `ws` with entry `name` replaced by `content`, every other entry as it is.
    fn with_entry(ws: &Workspace, name: &str, content: &[u8]) -> Workspace {
        let mut out = Workspace::load(&ws.serialize().unwrap()).unwrap();
        out.set_bytes(name, content.to_vec());
        Workspace::load(&out.serialize().unwrap()).unwrap()
    }

    /// The charset proposals for `ws`: (fix id, tier, id, rule).
    fn charset_plan(ws: &Workspace) -> Vec<(&'static str, Tier, String, Option<&'static str>)> {
        charset_fixes(&ws.detect().unwrap(), ws)
            .into_iter()
            .map(|f| (f.fix_id, f.tier, f.addresses_id, f.addresses_rule))
            .collect()
    }

    fn plain_book() -> Workspace {
        br_book(b"p { margin: 0 }", "", "<body><p>one</p></body>", &[])
    }

    /// Applies every charset proposal and returns the book.
    fn apply_charset(mut ws: Workspace) -> Workspace {
        let report = ws.detect().unwrap();
        for f in charset_fixes(&report, &ws) {
            f.apply(&mut ws);
        }
        ws
    }

    /// An all-ASCII stylesheet under a legacy label: the label alone becomes
    /// `UTF-8`, and the book's findings are those of the plain book.
    #[test]
    fn an_ascii_stylesheet_is_relabelled() {
        let baseline = finding_keys(&plain_book());
        for label in ["windows-1252", " iso-8859-1 ", "latin1", "KOI8-R"] {
            let css = format!("@charset \"{label}\";\np {{ margin: 0 }}");
            let ws = with_entry(&plain_book(), "s.css", css.as_bytes());
            assert_eq!(
                charset_plan(&ws),
                [(
                    "fix.charset_label",
                    Tier::AutoSafe,
                    "CSS-004".to_string(),
                    Some(CSS_CHARSET_NOT_UTF)
                )],
                "{label}"
            );
            let ws = apply_charset(ws);
            assert_eq!(
                ws.raw("s.css").unwrap(),
                b"@charset \"UTF-8\";\np { margin: 0 }",
                "{label}"
            );
            assert_eq!(finding_keys(&ws), baseline, "{label}");
        }
        // Through `plan`, first, and only `CSS-004` with one of its own keys
        // is read.
        let ws = with_entry(&plain_book(), "s.css", b"@charset \"latin1\";\np {}");
        let mut report = ws.detect().unwrap();
        assert_eq!(
            plan(&report, &ws, crate::Goal::Valid)[0].fix_id,
            "fix.charset_label"
        );
        for rule in ["css.charset.not_utf8_or_utf16", "css.encoding.utf32"] {
            for m in &mut report.messages {
                m.rule = Some(rule);
            }
            assert_eq!(charset_fixes(&report, &ws)[0].addresses_rule, Some(rule));
        }
        for m in &mut report.messages {
            m.rule = Some("css.other");
        }
        assert!(charset_fixes(&report, &ws).is_empty());
    }

    /// Latin-1 text in a stylesheet that says so: transcoded, the preview
    /// quotes the decoded word, and nothing else changes.
    #[test]
    fn a_latin1_stylesheet_is_transcoded() {
        let baseline = finding_keys(&plain_book());
        let css = b"@charset \"ISO-8859-1\";\np::before { content: \"caf\xe9\" }";
        let ws = with_entry(&plain_book(), "s.css", css);
        let fixes = charset_fixes(&ws.detect().unwrap(), &ws);
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes[0].fix_id, "fix.charset_transcode");
        assert_eq!(fixes[0].tier, Tier::ConfirmNeeded);
        assert!(
            fixes[0].preview[0].note.contains("\"café\""),
            "{}",
            fixes[0].preview[0].note
        );
        let ws = apply_charset(ws);
        assert_eq!(
            ws.raw("s.css").unwrap(),
            "@charset \"UTF-8\";\np::before { content: \"café\" }".as_bytes()
        );
        assert_eq!(finding_keys(&ws), baseline);
    }

    /// Reported, and not proposed: `replacement`, a byte in 0x80–0x9F under
    /// a Latin-1 label, a byte windows-1252 leaves undefined, UTF-8 bytes
    /// under a Latin-1 label, a multi-byte encoding.
    #[test]
    fn a_stylesheet_charset_is_declined_where_the_bytes_may_say_otherwise() {
        for css in [
            &b"@charset \"iso-2022-kr\";\np { margin: 0 }"[..],
            b"@charset \"ISO-8859-1\";\np::before { content: \"\x93q\x94\" }",
            b"@charset \"windows-1252\";\np::before { content: \"\x81\" }",
            "@charset \"ISO-8859-1\";\np::before { content: \"café\" }".as_bytes(),
            b"@charset \"Shift_JIS\";\np::before { content: \"\x82\xa0\" }",
        ] {
            let why = String::from_utf8_lossy(css).into_owned();
            let ws = with_entry(&plain_book(), "s.css", css);
            assert!(
                finding_keys(&ws).contains(&("CSS-004", Some(CSS_CHARSET_NOT_UTF))),
                "{why}: the fixture must carry the finding"
            );
            assert_eq!(charset_plan(&ws), [], "{why}");
        }
    }

    /// Declined as well: a BOM (it decides, not the label), ISO-2022-JP, a
    /// byte the single-byte table leaves unmapped (windows-1253 0xAA), a
    /// non-ASCII byte before the label, and a label that is not the one the
    /// finding named.
    #[test]
    fn a_charset_is_declined_where_the_label_does_not_decide() {
        let latin1 = xml_chapter("ISO-8859-1", b"caf\xe9");
        let decl = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>";
        assert!(latin1.starts_with(decl));
        let cases: [(&str, &str, Vec<u8>); 4] = [
            // Not markup, so no parse would catch a bad splice or decode.
            ("utf-16", "content.opf", xml_chapter("UTF-16", b"caf\xe9")),
            (
                "iso-2022-jp",
                "s.css",
                b"@charset \"iso-2022-jp\";\np { margin: 0 }".to_vec(),
            ),
            (
                "unmapped",
                "s.css",
                b"@charset \"windows-1253\";\np::before { content: \"\xaa\" }".to_vec(),
            ),
            (
                "before the label",
                "content.opf",
                [
                    &b"<?xml version=\"1.\xe9\" encoding=\"ISO-8859-1\"?>"[..],
                    &latin1[decl.len()..],
                ]
                .concat(),
            ),
        ];
        // Each would be proposed without its guard: the same bytes with the
        // one fault removed are.
        assert!(plan_charset(&latin1, "c.xhtml", None).is_some());
        assert!(plan_charset(&latin1, "content.opf", None).is_some());
        // A BOM before the declaration: there is no declaration to edit.
        let bom = [&b"\xef\xbb\xbf"[..], &latin1].concat();
        assert!(plan_charset(&bom, "c.xhtml", None).is_none());
        for (why, name, bytes) in cases {
            assert!(plan_charset(&bytes, name, None).is_none(), "{why}");
        }
        // The finding names another label than the file holds.
        let ws = with_entry(&plain_book(), "c.xhtml", &xml_chapter("ISO-8859-1", b"one"));
        let mut report = ws.detect().unwrap();
        for m in &mut report.messages {
            if m.rule == Some(XML_DECLARED_NON_UTF8) {
                m.params = vec!["windows-1252".to_string()];
            }
        }
        assert!(charset_fixes(&report, &ws).is_empty());
        // Only the two `declared_non_utf8` rules of `RSC-028` are read.
        for m in &mut report.messages {
            if m.id == "RSC-028" {
                m.rule = Some("xml.encoding.utf16");
                m.params = vec!["ISO-8859-1".to_string()];
            }
        }
        assert!(charset_fixes(&report, &ws).is_empty());
    }

    /// If this fails, something enabled styloria's `legacy-cjk`: restrict
    /// `plan_charset` to single-byte encodings before it transcodes Shift_JIS
    /// (`docs/FIXERS.md`: not ours).
    #[test]
    fn legacy_cjk_stays_undecoded() {
        for label in ["shift_jis", "gbk", "big5", "euc-jp", "euc-kr"] {
            assert!(
                !styloria::Encoding::for_label(label).unwrap().is_supported(),
                "{label}"
            );
        }
    }

    /// The chapter with its declaration naming `label`, and `word` in place
    /// of "one", in `bytes`.
    fn xml_chapter(label: &str, word: &[u8]) -> Vec<u8> {
        let text = plain_book().get_text("c.xhtml").unwrap();
        let text = text.replace(r#"encoding="utf-8""#, &format!(r#"encoding="{label}""#));
        let (a, b) = text.split_once("one").unwrap();
        [a.as_bytes(), word, b.as_bytes()].concat()
    }

    /// A content document: ASCII under ISO-8859-1 is relabelled, Latin-1
    /// text is transcoded, and either ends as the UTF-8 book.
    #[test]
    fn an_xhtml_declaration_is_relabelled_or_transcoded() {
        let baseline = finding_keys(&plain_book());
        let rule = Some(XML_DECLARED_NON_UTF8);
        let ws = with_entry(&plain_book(), "c.xhtml", &xml_chapter("ISO-8859-1", b"one"));
        assert_eq!(
            charset_plan(&ws),
            [(
                "fix.charset_label",
                Tier::AutoSafe,
                "RSC-028".to_string(),
                rule
            )]
        );
        let ws = apply_charset(ws);
        assert_eq!(ws.raw("c.xhtml").unwrap(), xml_chapter("UTF-8", b"one"));
        assert_eq!(finding_keys(&ws), baseline);

        let ws = with_entry(
            &plain_book(),
            "c.xhtml",
            &xml_chapter("ISO-8859-1", b"caf\xe9"),
        );
        assert_eq!(
            charset_plan(&ws),
            [(
                "fix.charset_transcode",
                Tier::ConfirmNeeded,
                "RSC-028".to_string(),
                rule
            )]
        );
        let ws = apply_charset(ws);
        assert_eq!(
            ws.raw("c.xhtml").unwrap(),
            xml_chapter("UTF-8", "café".as_bytes())
        );
        assert_eq!(finding_keys(&ws), baseline);
    }

    /// A `Content-Type` or `charset` `<meta>` naming the declared encoding is
    /// rewritten with it; one naming UTF-8 is left; one naming another
    /// encoding, an unknown label, or written through a character
    /// reference declines the document.
    #[test]
    fn a_charset_meta_is_rewritten_with_the_declaration() {
        let with_meta = |label: &str, word: &[u8], meta: &str| {
            let chapter = xml_chapter(label, word);
            let title = b"<title>t</title>";
            let at = chapter
                .windows(title.len())
                .position(|w| w == title)
                .unwrap()
                + title.len();
            [&chapter[..at], meta.as_bytes(), &chapter[at..]].concat()
        };
        let http = |cs: &str| {
            format!(r#"<meta http-equiv="Content-Type" content="text/html; charset={cs}"/>"#)
        };
        for (meta, expected) in [
            (http("iso-8859-1"), http("utf-8")),
            (http(" ISO-8859-1 "), http(" utf-8 ")),
            (
                r#"<meta charset="windows-1252"/>"#.to_string(),
                r#"<meta charset="utf-8"/>"#.to_string(),
            ),
            (http("utf-8"), http("utf-8")),
            (http("iso-8859-1; x=y"), http("utf-8; x=y")),
            (
                format!(r#"{}<meta charset="iso-8859-1"/>"#, http("iso-8859-1")),
                format!(r#"{}<meta charset="utf-8"/>"#, http("utf-8")),
            ),
        ] {
            for word in [&b"one"[..], b"caf\xe9"] {
                let ws = with_entry(
                    &plain_book(),
                    "c.xhtml",
                    &with_meta("ISO-8859-1", word, &meta),
                );
                let before = finding_keys(&ws);
                assert_eq!(charset_plan(&ws).len(), 1, "{meta}");
                let ws = apply_charset(ws);
                let utf8_word = String::from_utf8_lossy(word).replace('\u{fffd}', "é");
                assert_eq!(
                    ws.raw("c.xhtml").unwrap(),
                    with_meta("UTF-8", utf8_word.as_bytes(), &expected),
                    "{meta}"
                );
                let mut left = before.clone();
                left.retain(|k| k.1 != Some(XML_DECLARED_NON_UTF8));
                assert_eq!(finding_keys(&ws), left, "{meta}");
            }
        }
        for meta in [
            http("koi8-r"),
            http("x-unknown"),
            http(""),
            r#"<meta charset="&#105;so-8859-1"/>"#.to_string(),
        ] {
            let ws = with_entry(
                &plain_book(),
                "c.xhtml",
                &with_meta("ISO-8859-1", b"one", &meta),
            );
            assert!(finding_keys(&ws).contains(&("RSC-028", Some(XML_DECLARED_NON_UTF8))));
            assert_eq!(charset_plan(&ws), [], "{meta}");
        }
    }

    /// A Windows code page by its own name settles 0x80–0x9F: curly quotes
    /// under `windows-1252` are transcoded, under `ISO-8859-1` they are not.
    #[test]
    fn a_windows_label_transcodes_its_c1_bytes() {
        let ws = with_entry(
            &plain_book(),
            "c.xhtml",
            &xml_chapter("windows-1252", b"\x93q\x94"),
        );
        assert_eq!(charset_plan(&ws)[0].0, "fix.charset_transcode");
        let ws = apply_charset(ws);
        assert_eq!(
            ws.raw("c.xhtml").unwrap(),
            xml_chapter("UTF-8", "“q”".as_bytes())
        );
        assert_eq!(finding_keys(&ws), finding_keys(&plain_book()));
        let ws = with_entry(
            &plain_book(),
            "c.xhtml",
            &xml_chapter("ISO-8859-1", b"\x93q\x94"),
        );
        assert_eq!(charset_plan(&ws), []);
        for (label, windows) in [
            ("windows-1252", true),
            (" CP1250 ", true),
            ("x-cp1258", true),
            ("windows-1259", false),
            ("windows-125", false),
            ("iso-8859-1", false),
            ("latin1", false),
            ("cp819", false),
        ] {
            assert_eq!(is_windows_label(label), windows, "{label}");
        }
    }

    /// The package document has its own rule, and the same repair.
    #[test]
    fn a_package_declaration_is_relabelled() {
        let opf = String::from_utf8(plain_book().raw("content.opf").unwrap().to_vec())
            .unwrap()
            .replace(
                r#"<?xml version="1.0"?>"#,
                r#"<?xml version="1.0" encoding="ISO-8859-1"?>"#,
            );
        let ws = with_entry(&plain_book(), "content.opf", opf.as_bytes());
        assert_eq!(
            charset_plan(&ws),
            [(
                "fix.charset_label",
                Tier::AutoSafe,
                "RSC-028".to_string(),
                Some(OPF_DECLARED_NON_UTF8)
            )]
        );
        let ws = apply_charset(ws);
        assert!(
            String::from_utf8(ws.raw("content.opf").unwrap().to_vec())
                .unwrap()
                .starts_with(r#"<?xml version="1.0" encoding="UTF-8"?>"#)
        );
        assert_eq!(finding_keys(&ws), finding_keys(&plain_book()));
    }

    /// The declaration parser: both quotes, whitespace around `=`, and
    /// nothing outside a declaration at the very start.
    #[test]
    fn charset_label_span_reads_the_declaration_only() {
        let at = |b: &[u8]| charset_label_span(b, false).map(|r| b[r].to_vec());
        assert_eq!(
            at(b"<?xml version='1.0' encoding = 'latin1'?><a/>"),
            Some(b"latin1".to_vec())
        );
        assert_eq!(
            at(b"<?xml version=\"1.0\"\n encoding=\"x\"?>"),
            Some(b"x".to_vec())
        );
        assert_eq!(at(b" <?xml version=\"1.0\" encoding=\"x\"?>"), None);
        assert_eq!(at(b"<?xml version=\"1.0\"?><a encoding=\"x\"/>"), None);
        assert_eq!(at(b"<?xml version=\"1.0\"xencoding=\"x\"?>"), None);
    }

    // ---- fix.fixed_version_attribute ---------------------------------

    /// `plain_book` with an NCX in the manifest and named by the spine.
    fn ncx_book(ncx_root: &str) -> Workspace {
        let opf = String::from_utf8(plain_book().raw("content.opf").unwrap().to_vec())
            .unwrap()
            .replace(
                "<manifest>",
                r#"<manifest><item href="toc.ncx" id="ncx" media-type="application/x-dtbncx+xml"/>"#,
            )
            .replace("<spine>", r#"<spine toc="ncx">"#);
        let ncx = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
{ncx_root}<head><meta name="dtb:uid" content="x"/></head><docTitle><text>t</text></docTitle><navMap><navPoint id="p1" playOrder="1"><navLabel><text>c</text></navLabel><content src="c.xhtml"/></navPoint></navMap></ncx>"#
        );
        let ws = with_entry(&plain_book(), "content.opf", opf.as_bytes());
        with_entry(&ws, "toc.ncx", ncx.as_bytes())
    }

    const NCX_ROOT: &str = r#"<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">"#;

    /// The NCX book is clean; without `version` on `<ncx>`, or on
    /// `<container>`, the one allowed value is added and the book is clean
    /// again.
    #[test]
    fn a_missing_fixed_version_is_added() {
        let clean = finding_keys(&ncx_book(NCX_ROOT));
        assert_eq!(clean, []);
        let ws = ncx_book(&NCX_ROOT.replace(r#" version="2005-1""#, ""));
        let container = String::from_utf8(ws.raw("META-INF/container.xml").unwrap().to_vec())
            .unwrap()
            .replace(r#" version="1.0""#, "");
        let mut ws = with_entry(&ws, "META-INF/container.xml", container.as_bytes());
        let report = ws.detect().unwrap();
        let fixes: Vec<_> = plan(&report, &ws, crate::Goal::Valid)
            .into_iter()
            .filter(|f| f.fix_id == "fix.fixed_version_attribute")
            .collect();
        let rules: Vec<_> = fixes.iter().map(|f| f.addresses_rule).collect();
        assert_eq!(
            rules,
            [
                Some("ncx.schema_violation"),
                Some("ocf.container.schema_violation")
            ]
        );
        assert!(fixes.iter().all(|f| f.tier == Tier::AutoSafe));
        for f in fixes {
            f.apply(&mut ws);
        }
        assert!(
            ws.get_text("toc.ncx")
                .unwrap()
                .contains(r#"<ncx version="2005-1" xmlns="http://www.daisy.org/z3986/2005/ncx/">"#)
        );
        assert!(
            ws.get_text("META-INF/container.xml")
                .unwrap()
                .starts_with(r#"<container version="1.0" xmlns="#)
        );
        assert_eq!(finding_keys(&ws), clean);
    }

    /// The insertion point: after a prefixed root's name too; never on
    /// another root, another namespace, or a root that has a `version`.
    #[test]
    fn fixed_version_insert_at_reads_the_root_only() {
        let ns = FIXED_VERSIONS[0].1;
        let at = |t: &str| fixed_version_insert_at(t, ns, "ncx");
        assert_eq!(at(&format!(r#"<ncx xmlns="{ns}"/>"#)), Some(4));
        assert_eq!(at(&format!(r#"<n:ncx xmlns:n="{ns}"/>"#)), Some(6));
        assert_eq!(at(&format!("<ncx\nxmlns=\"{ns}\"/>")), Some(4));
        // With the NCX DOCTYPE, as NCX files usually carry.
        let doctype = r#"<!DOCTYPE ncx PUBLIC "-//NISO//DTD ncx 2005-1//EN" "http://www.daisy.org/z3986/2005/ncx-2005-1.dtd">"#;
        assert_eq!(
            at(&format!(r#"{doctype}<ncx xmlns="{ns}"/>"#)),
            Some(doctype.len() + 4)
        );
        assert_eq!(at(&format!(r#"<ncx xmlns="{ns}" version="x"/>"#)), None);
        assert_eq!(at(r#"<ncx xmlns="urn:other"/>"#), None);
        assert_eq!(at(&format!(r#"<nav xmlns="{ns}"/>"#)), None);
        assert_eq!(at("<ncx"), None);
    }

    /// Only `missing_attribute` `version` on the reported element is read.
    #[test]
    fn fixed_version_reads_only_its_finding() {
        let ws = ncx_book(&NCX_ROOT.replace(r#" version="2005-1""#, ""));
        let mut r = ws.detect().unwrap();
        assert_eq!(fixed_version_attributes(&r, &ws).len(), 1);
        for m in &mut r.messages {
            m.params = vec!["ncx".to_string(), "id".to_string()];
        }
        assert!(fixed_version_attributes(&r, &ws).is_empty());
        for m in &mut r.messages {
            m.params = vec!["ncx".to_string(), "version".to_string()];
            m.violation_kind = Some(ViolationKind::AttributeNotAllowed);
        }
        assert!(fixed_version_attributes(&r, &ws).is_empty());
    }

    /// `ws` written again by the zip crate: `mimetype` last, or first with an
    /// extra field, or followed by an empty directory.
    fn repacked(ws: &Workspace, how: &str) -> Workspace {
        use std::io::{Read, Write};
        let src = ws.serialize().unwrap();
        let mut a = zip::ZipArchive::new(std::io::Cursor::new(src)).unwrap();
        let mut entries = Vec::new();
        for i in 0..a.len() {
            let mut e = a.by_index(i).unwrap();
            let mut body = Vec::new();
            e.read_to_end(&mut body).unwrap();
            entries.push((e.name().unwrap().to_string(), body));
        }
        assert_eq!(entries[0].0, "mimetype");
        if how == "last" {
            entries.rotate_left(1);
        }
        let mut buf = Vec::new();
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
        for (name, body) in entries {
            let mut opts = zip::write::FullFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            if how == "extra" && name == "mimetype" {
                opts.add_extra_field(0x5455, [1u8, 0, 0, 0, 0], false)
                    .unwrap();
            }
            zip.start_file(name, opts).unwrap();
            zip.write_all(&body).unwrap();
        }
        if how == "directory" {
            zip.add_directory("fonts/", zip::write::SimpleFileOptions::default())
                .unwrap();
        }
        zip.finish().unwrap();
        Workspace::load(&buf).unwrap()
    }

    /// Five fixers whose other tests build their report by hand. Here the
    /// finding comes from the real detector, so a key epubveri renames fails
    /// this test instead of switching the fixer off.
    #[test]
    fn the_findings_read_by_key_are_the_ones_epubveri_sends() {
        let clean = ncx_book(NCX_ROOT);
        let ncx = clean.get_text("toc.ncx").unwrap();
        let wrong_uid = ncx.replace(r#"content="x""#, r#"content="y""#);
        assert_ne!(ncx, wrong_uid);
        for (ws, fix, id, rule, severity) in [
            (
                with_entry(&clean, "toc.ncx", wrong_uid.as_bytes()),
                "fix.ncx_dtb_uid",
                "NCX-001",
                NCX_UID_MISMATCH,
                Severity::Error,
            ),
            (
                ncx_book_opf("</metadata>", "<dc:date></dc:date></metadata>"),
                "fix.empty_dc_date",
                "OPF-054",
                DC_DATE_INVALID,
                Severity::Error,
            ),
            (
                repacked(&clean, "directory"),
                "fix.empty_directory",
                "PKG-014",
                EMPTY_DIRECTORY,
                Severity::Warning,
            ),
            (
                repacked(&clean, "last"),
                "fix.mimetype_packaging",
                "PKG-006",
                MIMETYPE_NOT_FIRST,
                Severity::Error,
            ),
            (
                repacked(&clean, "extra"),
                "fix.mimetype_packaging",
                "PKG-005",
                MIMETYPE_EXTRA_FIELD,
                Severity::Error,
            ),
        ] {
            let mut ws = ws;
            let report = ws.detect().unwrap();
            let fixes = plan(&report, &ws, crate::Goal::Valid);
            let got: Vec<_> = fixes
                .iter()
                .map(|f| {
                    (
                        f.fix_id,
                        f.addresses_id.as_str(),
                        f.addresses_rule,
                        f.addresses_severity,
                    )
                })
                .collect();
            assert_eq!(got, [(fix, id, Some(rule), severity)]);
            for f in fixes {
                f.apply(&mut ws);
            }
            assert_eq!(finding_keys(&ws), [], "{id}");
        }
    }

    // ---- fix.spine_toc -----------------------------------------------

    /// `ncx_book`'s OPF with `from` replaced by `to`.
    fn ncx_book_opf(from: &str, to: &str) -> Workspace {
        let ws = ncx_book(NCX_ROOT);
        let opf = String::from_utf8(ws.raw("content.opf").unwrap().to_vec()).unwrap();
        assert!(opf.contains(from), "{from}");
        with_entry(&ws, "content.opf", opf.replace(from, to).as_bytes())
    }

    /// Missing, naming no item, naming a non-NCX: each through `plan`, and
    /// the book ends as clean as with the right `toc`.
    #[test]
    fn the_spine_toc_is_pointed_at_the_one_ncx() {
        for (to, id) in [
            ("<spine>", "RSC-005"),
            (r#"<spine toc="nope">"#, "OPF-049"),
            (r#"<spine toc="c">"#, "OPF-050"),
        ] {
            let mut ws = ncx_book_opf(r#"<spine toc="ncx">"#, to);
            let report = ws.detect().unwrap();
            let fixes: Vec<_> = plan(&report, &ws, crate::Goal::Valid)
                .into_iter()
                .filter(|f| f.fix_id == "fix.spine_toc")
                .collect();
            assert_eq!(fixes.len(), 1, "{to}");
            assert_eq!(fixes[0].addresses_id, id, "{to}");
            assert_eq!(fixes[0].tier, Tier::ConfirmNeeded);
            fixes.into_iter().next().unwrap().apply(&mut ws);
            assert!(
                ws.get_text("content.opf")
                    .unwrap()
                    .contains(r#"<spine toc="ncx">"#),
                "{to}"
            );
            assert_eq!(finding_keys(&ws), [], "{to}");
        }
    }

    /// No NCX item, two of them, or a value through a character reference:
    /// nothing proposed.
    #[test]
    fn the_spine_toc_is_left_where_the_ncx_is_not_one() {
        assert!(spine_toc(&plain_book().detect().unwrap(), &plain_book()).is_empty());
        let two = ncx_book_opf(
            "<manifest>",
            r#"<manifest><item href="toc2.ncx" id="ncx2" media-type="application/x-dtbncx+xml"/>"#,
        );
        let two = ncx_book_opf_on(&two, r#"<spine toc="ncx">"#, "<spine>");
        assert!(spine_toc(&two.detect().unwrap(), &two).is_empty());
        let charref = ncx_book_opf(r#"<spine toc="ncx">"#, r#"<spine toc="&#99;">"#);
        let report = charref.detect().unwrap();
        assert!(report.messages.iter().any(|m| m.id == "OPF-050"));
        assert!(spine_toc(&report, &charref).is_empty());
        // Only the three findings, at the package document, are read.
        let ws = ncx_book_opf(r#"<spine toc="ncx">"#, "<spine>");
        let mut r = ws.detect().unwrap();
        for m in &mut r.messages {
            m.location = Some("c.xhtml".to_string());
        }
        assert!(spine_toc(&r, &ws).is_empty());
    }

    fn ncx_book_opf_on(ws: &Workspace, from: &str, to: &str) -> Workspace {
        let opf = String::from_utf8(ws.raw("content.opf").unwrap().to_vec()).unwrap();
        assert!(opf.contains(from), "{from}");
        with_entry(ws, "content.opf", opf.replace(from, to).as_bytes())
    }

    // ---- fix.reserved_manifest_item -----------------------------------

    /// `ws` with `item` first in its manifest.
    fn with_item(ws: &Workspace, item: &str) -> Workspace {
        ncx_book_opf_on(ws, "<manifest>", &format!("<manifest>{item}"))
    }

    /// An item for the package document (EPUB 2), for `mimetype` or for
    /// `container.xml` (EPUB 3, where those two are reported): dropped, and
    /// the book ends clean.
    #[test]
    fn a_reserved_file_item_is_dropped() {
        let epub2 = ncx_book(NCX_ROOT);
        let epub3 = fxl_book(FXL_VIEWPORT);
        for (book, item, id) in [
            (
                &epub2,
                r#"<item href="content.opf" id="opf" media-type="application/oebps-package+xml"/>"#,
                "OPF-099",
            ),
            (
                &epub3,
                r#"<item href="mimetype" id="mt" media-type="text/plain"/>"#,
                "SPEC-006",
            ),
            (
                &epub3,
                r#"<item href="META-INF/container.xml" id="cx" media-type="application/xml"/>"#,
                "PKG-025",
            ),
        ] {
            let mut ws = with_item(book, item);
            let report = ws.detect().unwrap();
            assert!(
                report.messages.iter().any(|m| m.id == id),
                "{id}: the fixture must carry it"
            );
            let fixes: Vec<_> = plan(&report, &ws, crate::Goal::Valid)
                .into_iter()
                .filter(|f| f.fix_id == "fix.reserved_manifest_item")
                .collect();
            assert_eq!(fixes.len(), 1, "{id}");
            assert_eq!(fixes[0].addresses_id, id);
            fixes.into_iter().next().unwrap().apply(&mut ws);
            assert!(!ws.get_text("content.opf").unwrap().contains(item), "{id}");
            assert_eq!(finding_keys(&ws), [], "{id}");
        }
    }

    /// Named by the spine, linked from a chapter, or sharing its id: left
    /// alone; and without the finding, nothing.
    #[test]
    fn a_reserved_file_item_in_use_is_kept() {
        let item = r#"<item href="META-INF/container.xml" id="cx" media-type="application/xml"/>"#;
        let base = with_item(&fxl_book(FXL_VIEWPORT), item);
        let named = ncx_book_opf_on(
            &base,
            "</spine>",
            r#"<itemref idref="cx" linear="no"/></spine>"#,
        );
        let dup = with_item(
            &base,
            r#"<item href="nav.xhtml" id="cx" media-type="application/xhtml+xml"/>"#,
        );
        let chapter = base.get_text("c.xhtml").unwrap().replace(
            "<p>one</p>",
            r#"<p><a href="META-INF/container.xml">one</a></p>"#,
        );
        let linked = with_entry(&base, "c.xhtml", chapter.as_bytes());
        for (why, ws) in [
            ("itemref", named),
            ("duplicate id", dup),
            ("linked", linked),
        ] {
            let report = ws.detect().unwrap();
            assert!(report.messages.iter().any(|m| m.id == "PKG-025"), "{why}");
            assert!(reserved_manifest_items(&report, &ws).is_empty(), "{why}");
        }
        let mut r = base.detect().unwrap();
        assert_eq!(reserved_manifest_items(&r, &base).len(), 1);
        r.messages.retain(|m| m.id != "PKG-025");
        assert!(reserved_manifest_items(&r, &base).is_empty());
    }

    /// The id is named by `refines="#id"` or in a list of ids: kept. Two
    /// `<spine>` elements: `toc` is not edited.
    #[test]
    fn reserved_item_drops_and_spine_toc_edit_read_every_reference() {
        let opf = |extra: &str| {
            format!(
                r#"<package xmlns="http://www.idpf.org/2007/opf"><metadata>{extra}</metadata><manifest><item id="cx" href="META-INF/x.xml" media-type="application/xml"/></manifest><spine/></package>"#
            )
        };
        let targets: BTreeSet<String> = ["META-INF/x.xml".to_string()].into();
        let drops = |t: &str| {
            reserved_item_drops(t, "content.opf", &targets)
                .unwrap()
                .len()
        };
        assert_eq!(drops(&opf("")), 1);
        assert_eq!(
            drops(&opf(r##"<meta refines="#cx" property="p">v</meta>"##)),
            0
        );
        assert_eq!(drops(&opf(r#"<x ids="a cx b"/>"#)), 0);
        let two = r#"<package><manifest><item id="n" href="t.ncx" media-type="application/x-dtbncx+xml"/></manifest><spine/><spine/></package>"#;
        assert!(spine_toc_edit(two).is_none());
        assert!(spine_toc_edit(&two.replace("<spine/><spine/>", "<spine/>")).is_some());
    }

    // ---- fix.modified_utc_designator ---------------------------------

    /// `fxl_book` with its `dcterms:modified` text replaced by `value`.
    fn modified_book(value: &str) -> Workspace {
        let ws = fxl_book(FXL_VIEWPORT);
        let opf = String::from_utf8(ws.raw("content.opf").unwrap().to_vec())
            .unwrap()
            .replace("2026-11-22T00:00:00Z", value);
        with_entry(&ws, "content.opf", opf.as_bytes())
    }

    /// `+00:00` becomes `Z`, through `plan`, and the book is clean.
    #[test]
    fn a_plus_zero_offset_is_written_as_z() {
        let mut ws = modified_book("2026-11-22T00:00:00+00:00");
        let report = ws.detect().unwrap();
        let fixes: Vec<_> = plan(&report, &ws, crate::Goal::Valid)
            .into_iter()
            .filter(|f| f.fix_id == "fix.modified_utc_designator")
            .collect();
        assert_eq!(fixes.len(), 1);
        fixes.into_iter().next().unwrap().apply(&mut ws);
        assert!(
            ws.get_text("content.opf")
                .unwrap()
                .contains(">2026-11-22T00:00:00Z<")
        );
        assert_eq!(finding_keys(&ws), []);
        // Padded text keeps its padding.
        let ws = modified_book(" 2026-11-22T00:00:00+00:00\n");
        let opf = ws.get_text("content.opf").unwrap();
        let span = modified_offset_span(&opf, "2026-11-22T00:00:00+00:00").unwrap();
        assert_eq!(&opf[span.start..span.end + 1], "+00:00\n");
    }

    /// Another offset, `-00:00`, fractional seconds, a character reference:
    /// reported, not proposed.
    #[test]
    fn another_modified_offset_is_left() {
        for v in [
            "2026-11-22T03:00:00+03:00",
            "2026-11-22T00:00:00-00:00",
            "2026-11-22T00:00:00.5+00:00",
            "2026-11-22T00:00:00&#43;00:00",
            "2026-11-22 00:00:00+00:00",
            "2026-11-2200:00:00+00:00x",
        ] {
            let ws = modified_book(v);
            let report = ws.detect().unwrap();
            assert!(
                report
                    .messages
                    .iter()
                    .any(|m| m.rule == Some("opf.metadata.invalid_dcterms_modified")),
                "{v}: the fixture must carry it"
            );
            assert!(modified_utc_designator(&report, &ws).is_empty(), "{v}");
        }
        // Two such elements; and only the `invalid_dcterms_modified` rule.
        let v = "2026-11-22T00:00:00+00:00";
        let meta = format!(r#"<meta property="dcterms:modified">{v}</meta>"#);
        let two = format!(r#"<package><metadata>{meta}{meta}</metadata></package>"#);
        assert!(modified_offset_span(&two, v).is_none());
        let ws = modified_book(v);
        let mut report = ws.detect().unwrap();
        assert_eq!(modified_utc_designator(&report, &ws).len(), 1);
        for m in &mut report.messages {
            m.rule = Some("opf.metadata.other");
        }
        assert!(modified_utc_designator(&report, &ws).is_empty());
        for (v, ok) in [
            ("2026-11-22T00:00:00+00:00", true),
            ("2026-11-22X00:00:00+00:00", false),
            ("2026/11-22T00:00:00+00:00", false),
            ("2026-11-22T00-00:00+00:00", false),
            ("2026-1a-22T00:00:00+00:00", false),
        ] {
            assert_eq!(is_modified_plus_zero(v), ok, "{v}");
        }
    }

    // ---- fix.language_tag_separator ----------------------------------

    /// `dc:language`, `xml:lang` and `hreflang` holding `en_US`: each through
    /// `plan`, `-` written, and the book clean.
    #[test]
    fn a_posix_locale_language_is_written_as_bcp47() {
        let epub3 = fxl_book(FXL_VIEWPORT);
        for (from, to) in [
            (
                "<dc:language>en</dc:language>",
                "<dc:language>en_US</dc:language>",
            ),
            (r#"<package xmlns="#, r#"<package xml:lang="en_US" xmlns="#),
            (
                "</metadata>",
                r#"<link rel="record" href="https://example.org/r" media-type="application/xml" hreflang="en_US"/></metadata>"#,
            ),
        ] {
            let base = ncx_book_opf_on(&epub3, from, from);
            let clean = finding_keys(&ncx_book_opf_on(&base, from, &to.replace("en_US", "en-US")));
            let mut ws = ncx_book_opf_on(&base, from, to);
            let report = ws.detect().unwrap();
            let fixes: Vec<_> = plan(&report, &ws, crate::Goal::Valid)
                .into_iter()
                .filter(|f| f.fix_id == "fix.language_tag_separator")
                .collect();
            assert_eq!(fixes.len(), 1, "{to}");
            fixes.into_iter().next().unwrap().apply(&mut ws);
            assert!(
                ws.get_text("content.opf")
                    .unwrap()
                    .contains(&to.replace("en_US", "en-US")),
                "{to}"
            );
            assert_eq!(finding_keys(&ws), clean, "{to}");
        }
    }

    /// The shape, a character reference, and the rule decide.
    #[test]
    fn another_language_tag_is_left() {
        for (tag, ok) in [
            ("en_US", true),
            ("es_419", true),
            ("ast_ES", true),
            ("en_US.UTF-8", false),
            ("en_us_x", false),
            ("e_US", false),
            ("en_U", false),
            ("en_41", false),
            ("zh_Hant", false),
            ("en-US", false),
            ("e1_US", false),
            ("en_1S", false),
            ("en_ABC", false),
        ] {
            assert_eq!(is_posix_language_region(tag), ok, "{tag}");
        }
        let opf = r#"<package xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:language>en&#95;US</dc:language></metadata></package>"#;
        assert!(language_separator_offsets(opf, "dc:language", "en_US").is_none());
        // Each slot reads its own places only: the same value elsewhere, or
        // another value there, is not edited.
        let busy = r#"<package xmlns="http://www.idpf.org/2007/opf" xmlns:x="urn:x" xml:lang="en_US" lang="en_US" x:lang="en_US"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:language>en_US</dc:language><dc:language>en_GB</dc:language><dc:title>en_US</dc:title><meta property="p">en_US</meta><link hreflang="en_US"/><link x:hreflang="en_US"/><link hreflang="en_GB"/><item hreflang="en_US"/><x:y xml:lang="en_GB"/></metadata></package>"#;
        for slot in ["dc:language", "xml:lang", "hreflang"] {
            assert_eq!(
                language_separator_offsets(busy, slot, "en_US").map(|o| o.len()),
                Some(1),
                "{slot}"
            );
        }
        let ws = ncx_book_opf_on(
            &fxl_book(FXL_VIEWPORT),
            "<dc:language>en</dc:language>",
            "<dc:language>en_US</dc:language>",
        );
        let report = ws.detect().unwrap();
        assert_eq!(language_tag_separator(&report, &ws).len(), 1);
        let gated = |edit: &dyn Fn(&mut epubveri::report::Message)| {
            let mut r = report.clone();
            r.messages.iter_mut().for_each(edit);
            language_tag_separator(&r, &ws).is_empty()
        };
        assert!(gated(&|m| m.rule = Some("opf.other")));
        assert!(gated(&|m| m.location = Some("c.xhtml".to_string())));
        assert!(gated(
            &|m| m.params = vec!["dc:language".to_string(), "en_US.UTF-8".to_string()]
        ));
        assert!(gated(
            &|m| m.params = vec!["dc:language".to_string(), "fr_FR".to_string()]
        ));
        // A value of another shape is in the OPF and reported: not proposed.
        let odd = ncx_book_opf_on(
            &fxl_book(FXL_VIEWPORT),
            "<dc:language>en</dc:language>",
            "<dc:language>en_US.UTF-8</dc:language>",
        );
        let r = odd.detect().unwrap();
        assert!(
            r.messages
                .iter()
                .any(|m| m.rule == Some("opf.language.invalid_tag"))
        );
        assert!(language_tag_separator(&r, &odd).is_empty());
    }

    // ---- fix.empty_directory -----------------------------------------

    /// A container with these directory entries and these files.
    fn with_dirs(dirs: &[&str], files: &[&str]) -> Workspace {
        use std::io::Write;
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            let opts = zip::write::SimpleFileOptions::default();
            zip.start_file("mimetype", opts).unwrap();
            zip.write_all(b"application/epub+zip").unwrap();
            for d in dirs {
                zip.add_directory(*d, opts).unwrap();
            }
            for f in files {
                zip.start_file(*f, opts).unwrap();
                zip.write_all(b"x").unwrap();
            }
            zip.finish().unwrap();
        }
        Workspace::load(&buf).unwrap()
    }

    fn pkg014(dirs: &[&str]) -> Report {
        let mut r = Report::default();
        for d in dirs {
            let mut m = fixture("PKG-014", EMPTY_DIRECTORY);
            m.severity = Severity::Warning;
            m.location = Some(d.to_string());
            r.messages.push(m);
        }
        r
    }

    /// The shelf's shape: two empty folders beside a full one. Both empty
    /// ones go in one proposal; the full one is never named.
    #[test]
    fn empty_directory_entries_are_dropped() {
        let ws = with_dirs(
            &["OEBPS/", "OEBPS/fonts/", "OEBPS/images/"],
            &["OEBPS/c.xhtml"],
        );
        let fixes = empty_directories(&pkg014(&["OEBPS/fonts/", "OEBPS/images/"]), &ws);
        assert_eq!(fixes.len(), 1);
        let paths: Vec<_> = fixes[0].preview.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, ["OEBPS/fonts/", "OEBPS/images/"]);
        assert_eq!(fixes[0].addresses_rule, Some(EMPTY_DIRECTORY));
        assert_eq!(fixes[0].addresses_severity, Severity::Warning);
    }

    /// A reported name that holds something is not empty, whatever the finding
    /// says; one that is not a directory entry at all is not ours either.
    #[test]
    fn a_directory_that_is_not_empty_is_left_alone() {
        let ws = with_dirs(
            &["OEBPS/", "OEBPS/fonts/"],
            &["OEBPS/fonts/f.ttf", "OEBPS/c.xhtml"],
        );
        assert!(empty_directories(&pkg014(&["OEBPS/fonts/"]), &ws).is_empty());
        assert!(empty_directories(&pkg014(&["OEBPS/nowhere/"]), &ws).is_empty());
    }

    /// Dropping `OEBPS/fonts/` would leave `OEBPS/` empty, a new finding nobody
    /// reported, so the whole proposal declines.
    #[test]
    fn a_drop_that_would_empty_its_parent_is_declined() {
        let ws = with_dirs(&["OEBPS/", "OEBPS/fonts/"], &["c.xhtml"]);
        assert!(empty_directories(&pkg014(&["OEBPS/fonts/"]), &ws).is_empty());
    }

    // ---- fix.empty_extra_identifier -----------------------------------

    /// `n` findings of the identifier rule, located at the package document.
    fn ident_findings(n: usize) -> Report {
        let mut r = Report::default();
        for _ in 0..n {
            let mut m = fixture("RSC-005", "opf.package.opf_identifier_not_empty");
            m.location = Some("OEBPS/package.opf".to_string());
            r.messages.push(m);
        }
        r
    }

    fn extra_ident_fix(opf: &str, findings: usize) -> Option<String> {
        let mut ws = container(&[("OEBPS/package.opf", opf)]);
        let fix = empty_extra_identifier(&ident_findings(findings), &ws)
            .into_iter()
            .next()?;
        fix.apply(&mut ws);
        ws.get_text("OEBPS/package.opf")
    }

    /// epublift's book: an empty anchor, an empty extra, two real identifiers.
    /// Only the extra goes; the anchor is the book's identity and stays.
    #[test]
    fn an_empty_extra_identifier_is_dropped_and_the_anchor_kept() {
        let opf = ident_package(
            "bookid",
            &[
                ("bookid", ""),
                ("", ""),
                ("", "urn:uuid:1"),
                ("", "9786054836680"),
            ],
        );
        let out = extra_ident_fix(&opf, 2).expect("must be proposed");
        assert_eq!(out.matches("<dc:identifier/>").count(), 0, "{out}");
        assert!(out.contains(r#"<dc:identifier id="bookid"/>"#), "{out}");
        assert!(out.contains("urn:uuid:1") && out.contains("9786054836680"));
    }

    /// With no real identifier left, deleting one would trade "empty" for
    /// "missing" — the argument that keeps identifiers out of the other fixer.
    #[test]
    fn the_last_identifiers_are_never_dropped() {
        let opf = ident_package("bookid", &[("bookid", ""), ("", "")]);
        assert!(extra_ident_fix(&opf, 2).is_none());
    }

    /// One finding for two empty elements: the detector and this fixer
    /// disagree about what is empty, so nothing is touched.
    #[test]
    fn a_count_mismatch_with_the_findings_declines() {
        let opf = ident_package("bookid", &[("bookid", ""), ("", ""), ("", "urn:uuid:1")]);
        assert!(extra_ident_fix(&opf, 1).is_none());
        assert!(extra_ident_fix(&opf, 3).is_none());
    }

    /// An empty identifier with an id of its own can be referred to, so it is
    /// not "nothing can point at it" and is left alone.
    #[test]
    fn an_empty_identifier_with_an_id_is_left_alone() {
        let opf = ident_package("bookid", &[("bookid", "urn:uuid:1"), ("other", "")]);
        assert!(extra_ident_fix(&opf, 1).is_none());
    }

    // ---- fix.package_version ----------------------------------------

    /// An OPF with `version` and `items` substituted, in the 2007 namespace
    /// unless `ns` says otherwise.
    fn version_ws(ns: &str, version_attr: &str, items: &str) -> Workspace {
        let opf = format!(
            r#"<?xml version="1.0" encoding="utf-8"?><package xmlns="{ns}" {version_attr} unique-identifier="i"><metadata/><manifest>{items}</manifest><spine/></package>"#
        );
        container(&[("content.opf", &opf)])
    }

    const NCX_ITEM: &str =
        r#"<item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>"#;
    const OPF_2007: &str = "http://www.idpf.org/2007/opf";

    fn version_report(v: &str) -> Report {
        let mut r = Report::default();
        let mut m = fixture("OPF-001", "opf.package.unrecognized_version");
        m.location = Some("content.opf".to_string());
        m.params = vec![v.to_string()];
        r.messages.push(m);
        r
    }

    /// The shelf's shape: EPUB namespace, an NCX, no nav — only 2.0 fits. The
    /// XML declaration's own `version="1.0"` is not the package's and stays.
    #[test]
    fn an_epub2_shaped_package_gets_version_2_0() {
        let mut ws = version_ws(OPF_2007, r#"version="1.0""#, NCX_ITEM);
        let fixes = package_version(&version_report("1.0"), &ws);
        assert_eq!(fixes.len(), 1);
        fixes.into_iter().next().unwrap().apply(&mut ws);
        let out = ws.get_text("content.opf").unwrap();
        assert!(out.starts_with(r#"<?xml version="1.0""#), "got: {out}");
        assert!(out.contains(r#"<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="i">"#), "got: {out}");
    }

    /// The quote character the file used is kept.
    #[test]
    fn a_single_quoted_version_stays_single_quoted() {
        let mut ws = version_ws(OPF_2007, "version='1.0'", NCX_ITEM);
        let fix = package_version(&version_report("1.0"), &ws)
            .into_iter()
            .next()
            .unwrap();
        fix.apply(&mut ws);
        assert!(
            ws.get_text("content.opf")
                .unwrap()
                .contains("version='2.0'")
        );
    }

    /// A navigation document makes 3.0 possible, so the version is a choice.
    #[test]
    fn a_package_with_a_nav_is_declined() {
        let items = format!(
            r#"{NCX_ITEM}<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>"#
        );
        let ws = version_ws(OPF_2007, r#"version="1.0""#, &items);
        assert!(package_version(&version_report("1.0"), &ws).is_empty());
    }

    /// No NCX: nothing in the book says which version it was written for.
    #[test]
    fn a_package_without_an_ncx_is_declined() {
        let ws = version_ws(OPF_2007, r#"version="1.0""#, "");
        assert!(package_version(&version_report("1.0"), &ws).is_empty());
    }

    /// An OEB 1.x package is a different format, not a mislabelled EPUB.
    #[test]
    fn a_package_outside_the_epub_namespace_is_declined() {
        let ws = version_ws(
            "http://openebook.org/namespaces/oeb-package/1.0/",
            r#"version="1.0""#,
            NCX_ITEM,
        );
        assert!(package_version(&version_report("1.0"), &ws).is_empty());
    }

    /// The file must hold the version the finding reported.
    #[test]
    fn a_version_other_than_the_reported_one_is_declined() {
        let ws = version_ws(OPF_2007, r#"version="1.1""#, NCX_ITEM);
        assert!(package_version(&version_report("1.0"), &ws).is_empty());
    }

    // ---- fix.adept_meta_value ---------------------------------------

    /// A content document whose `<head>` holds `metas` after its `<title>`.
    fn adept_ws(metas: &str) -> Workspace {
        let doc = format!(
            r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title>{metas}</head><body><p>x</p></body></html>"#
        );
        container(&[("OEBPS/ch1.xhtml", &doc)])
    }

    /// The finding epubveri makes for `value` on the `k`th `<meta>` in `<head>`.
    fn adept_finding(k: usize) -> epubveri::report::Message {
        epubveri::report::Message {
            element_path: Some(epubveri::xmlext::NodePath {
                path: format!("/h:html[1]/h:head[1]/h:meta[{k}]/@value"),
                namespaces: [("h".to_string(), "http://www.w3.org/1999/xhtml".to_string())]
                    .into_iter()
                    .collect(),
            }),
            ..schema(
                ViolationKind::AttributeNotAllowed,
                "attribute \"value\" not allowed here".to_string(),
                vec!["value".to_string()],
            )
        }
    }

    fn adept_report(ks: &[usize]) -> Report {
        let mut r = Report::default();
        r.messages.extend(ks.iter().map(|&k| adept_finding(k)));
        r
    }

    /// The repair: `value` becomes `content`, the name and the identifier stay
    /// byte for byte, and the element's other bytes do not move.
    #[test]
    fn an_adept_meta_gets_content_instead_of_value() {
        let mut ws = adept_ws(r#"<meta name="Adept.resource" value="urn:uuid:1234"/>"#);
        let fixes = adept_meta_value(&adept_report(&[1]), &ws);
        assert_eq!(fixes.len(), 1);
        fixes.into_iter().next().unwrap().apply(&mut ws);
        let out = ws.get_text("OEBPS/ch1.xhtml").unwrap();
        assert!(
            out.contains(r#"<meta name="Adept.resource" content="urn:uuid:1234"/>"#),
            "got: {out}"
        );
    }

    /// The node is found by its reported path, so the sibling index has to be
    /// counted the way epubveri counts it: among same-named siblings, 1-based.
    /// Here a non-ADEPT `<meta>` comes first and is not reported.
    #[test]
    fn only_the_reported_adept_meta_is_renamed() {
        let mut ws = adept_ws(
            r#"<meta name="Adept.resource" value="urn:uuid:a"/><meta name="Adept.resource" value="urn:uuid:b"/>"#,
        );
        let fixes = adept_meta_value(&adept_report(&[2]), &ws);
        fixes.into_iter().next().unwrap().apply(&mut ws);
        let out = ws.get_text("OEBPS/ch1.xhtml").unwrap();
        assert!(out.contains(r#"value="urn:uuid:a""#), "got: {out}");
        assert!(out.contains(r#"content="urn:uuid:b""#), "got: {out}");
    }

    /// Nothing reported, nothing touched — the element may be there and still
    /// not be ours to change.
    #[test]
    fn an_unreported_adept_meta_is_left_alone() {
        let ws = adept_ws(r#"<meta name="Adept.resource" value="urn:uuid:1234"/>"#);
        assert!(adept_meta_value(&adept_report(&[]), &ws).is_empty());
        // reported at a different position: still not this element
        assert!(adept_meta_value(&adept_report(&[2]), &ws).is_empty());
    }

    /// Another vocabulary's `value` is not ours to reinterpret.
    #[test]
    fn a_meta_with_another_name_is_declined() {
        let ws = adept_ws(r#"<meta name="something" value="x"/>"#);
        assert!(adept_meta_value(&adept_report(&[1]), &ws).is_empty());
    }

    /// Two values on one element: which one is right is a choice.
    #[test]
    fn an_adept_meta_that_already_has_content_is_declined() {
        let ws =
            adept_ws(r#"<meta name="Adept.resource" content="urn:uuid:a" value="urn:uuid:b"/>"#);
        assert!(adept_meta_value(&adept_report(&[1]), &ws).is_empty());
    }

    /// Every file of the book goes into one proposal, since the decision is the
    /// same in each.
    #[test]
    fn adept_metas_across_files_are_one_proposal() {
        let doc = |id: &str| {
            format!(
                r#"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title><meta name="Adept.resource" value="{id}"/></head><body/></html>"#
            )
        };
        let mut ws = container(&[
            ("OEBPS/ch1.xhtml", &doc("u1")),
            ("OEBPS/ch2.xhtml", &doc("u2")),
        ]);
        let mut report = adept_report(&[1]);
        let mut second = adept_finding(1);
        second.location = Some("OEBPS/ch2.xhtml".to_string());
        report.messages.push(second);
        let fixes = adept_meta_value(&report, &ws);
        assert_eq!(fixes.len(), 1);
        fixes.into_iter().next().unwrap().apply(&mut ws);
        assert!(
            ws.get_text("OEBPS/ch1.xhtml")
                .unwrap()
                .contains(r#"content="u1""#)
        );
        assert!(
            ws.get_text("OEBPS/ch2.xhtml")
                .unwrap()
                .contains(r#"content="u2""#)
        );
    }

    // ---- fix.fragment_wrong_path --------------------------------------

    const MOVED_FRAG_OPF: &str = r##"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="i">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="i">u</dc:identifier></metadata>
  <manifest>
    <item id="a" href="Text/a.xhtml" media-type="application/xhtml+xml"/>
    <item id="b" href="Text/b.xhtml" media-type="application/xhtml+xml"/>
    <item id="c" href="Text/c.xhtml" media-type="application/xhtml+xml"/>
    <item id="off" href="Text/off.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine><itemref idref="a"/><itemref idref="b"/><itemref idref="c"/></spine>
</package>"##;

    const MOVED_FRAG_CONTAINER: &str = r##"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"##;

    /// The fixture container. `bodies` names the body of any of five documents;
    /// anything left out gets an inert paragraph.
    ///
    /// The five are the guards made visible: **`a`** refers, **`b`** and **`c`**
    /// are ordinary spine documents (so an anchor in both is ambiguous for no
    /// other reason than being in both), **`off`** is a manifest item the spine
    /// leaves out, and **`nodecl`** is in the container and absent from the
    /// manifest. Each decline therefore has a document that triggers it and
    /// nothing else.
    fn frag_ws(bodies: &[(&str, &str)]) -> Workspace {
        let body_of = |n: &str| {
            bodies
                .iter()
                .find(|(k, _)| *k == n)
                .map(|(_, v)| *v)
                .unwrap_or("<p>inert</p>")
        };
        let doc = |body: &str| {
            format!(
                r##"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title></head><body>{body}</body></html>"##
            )
        };
        container(&[
            ("META-INF/container.xml", MOVED_FRAG_CONTAINER),
            ("content.opf", MOVED_FRAG_OPF),
            ("Text/a.xhtml", &doc(body_of("a"))),
            ("Text/b.xhtml", &doc(body_of("b"))),
            ("Text/c.xhtml", &doc(body_of("c"))),
            ("Text/off.xhtml", &doc(body_of("off"))),
            ("Text/nodecl.xhtml", &doc(body_of("nodecl"))),
        ])
    }

    fn frag_report(doc: &str, frags: &[&str]) -> Report {
        let mut r = Report::default();
        for f in frags {
            let mut m = fixture("RSC-012", "opf.content_document.dangling_fragment");
            m.location = Some(doc.to_string());
            m.params = vec![f.to_string(), "Text/a.xhtml".to_string()];
            r.messages.push(m);
        }
        r
    }

    fn frag_applied(ws: &mut Workspace, report: &Report, doc: &str) -> Option<String> {
        let fix = fragment_wrong_path(report, ws).into_iter().next()?;
        fix.apply(ws);
        ws.get_text(doc)
    }

    /// **The document the link names is missing from the container.** The
    /// anchor is defined exactly once, in a spine document, so every other
    /// guard passes: this one alone must decline it.
    #[test]
    fn a_link_into_a_missing_document_is_declined() {
        let ws = frag_ws(&[
            ("a", r##"<a href="gone.xhtml#moved">x</a>"##),
            ("b", r##"<p id="moved">y</p>"##),
        ]);
        let mut report = frag_report("Text/a.xhtml", &["moved"]);
        report.messages[0].params[1] = "Text/gone.xhtml".to_string();
        assert!(fragment_wrong_path(&report, &ws).is_empty());
        // and a finding with no target at all is not evidence the target exists
        report.messages[0].params.truncate(1);
        assert!(fragment_wrong_path(&report, &ws).is_empty());
    }

    /// The spine names `b` in NFC, the container holds it in NFD: it is still
    /// a spine document, so the guard that keeps links inside the reading
    /// order lets the repair through.
    #[test]
    fn a_spine_document_spelled_in_another_unicode_form_is_in_the_spine() {
        let opf = MOVED_FRAG_OPF.replace("Text/b.xhtml", &format!("Text/{BOLUM_NFC}.xhtml"));
        let html = |body: &str| {
            format!(
                r##"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title></head><body>{body}</body></html>"##
            )
        };
        let b = format!("Text/{BOLUM_NFD}.xhtml");
        let ws = container(&[
            ("META-INF/container.xml", MOVED_FRAG_CONTAINER),
            ("content.opf", opf.as_str()),
            ("Text/a.xhtml", &html(r##"<a href="#moved">x</a>"##)),
            (b.as_str(), &html(r##"<p id="moved">y</p>"##)),
        ]);
        assert!(!frag_declines(&ws, "moved"));
    }

    fn frag_declines(ws: &Workspace, frag: &str) -> bool {
        fragment_wrong_path(&frag_report("Text/a.xhtml", &[frag]), ws).is_empty()
    }

    /// The determinate case: the anchor is in exactly one other document, so the
    /// path is written in front of the fragment.
    #[test]
    fn a_moved_fragment_gets_the_path_of_the_document_that_defines_it() {
        let mut ws = frag_ws(&[
            ("a", r##"<a href="#moved">x</a>"##),
            ("b", r##"<p id="moved">y</p>"##),
        ]);
        let out = frag_applied(
            &mut ws,
            &frag_report("Text/a.xhtml", &["moved"]),
            "Text/a.xhtml",
        )
        .expect("a determinate moved fragment must be proposed");
        assert!(out.contains(r##"href="b.xhtml#moved""##), "got: {out}");
    }

    /// The anchor turns out to be in the referring document itself, which is
    /// what a bare `#fragment` says. Two of the shelf's twenty-two are this.
    #[test]
    fn a_fragment_whose_anchor_is_here_becomes_a_bare_fragment() {
        let mut ws = frag_ws(&[("a", r##"<a href="b.xhtml#here">x</a><p id="here">y</p>"##)]);
        let out = frag_applied(
            &mut ws,
            &frag_report("Text/a.xhtml", &["here"]),
            "Text/a.xhtml",
        )
        .expect("a same-document anchor must be proposed");
        assert!(out.contains(r##"href="#here""##), "got: {out}");
        assert!(!out.contains("b.xhtml#here"), "got: {out}");
    }

    /// **Every** occurrence is rewritten, not the first. The same footnote is
    /// routinely linked twice in one document, and leaving the second behind
    /// would leave the finding standing.
    #[test]
    fn every_occurrence_of_a_moved_fragment_is_rewritten() {
        let mut ws = frag_ws(&[
            ("a", r##"<a href="#moved">x</a><a href="#moved">again</a>"##),
            ("b", r##"<p id="moved">y</p>"##),
        ]);
        let out = frag_applied(
            &mut ws,
            &frag_report("Text/a.xhtml", &["moved"]),
            "Text/a.xhtml",
        )
        .expect("must be proposed");
        assert_eq!(
            out.matches(r##"href="b.xhtml#moved""##).count(),
            2,
            "got: {out}"
        );
        assert!(!out.contains(r##"href="#moved""##), "got: {out}");
    }

    /// Two documents define the anchor and **both are ordinary spine
    /// documents**, so uniqueness is the only thing that can decline it. The
    /// first version of this test used the out-of-spine document as the second
    /// definition, and passed with the uniqueness guard deleted.
    #[test]
    fn a_fragment_defined_twice_is_declined() {
        let ws = frag_ws(&[
            ("a", r##"<a href="#moved">x</a>"##),
            ("b", r##"<p id="moved">y</p>"##),
            ("c", r##"<p id="moved">z</p>"##),
        ]);
        assert!(frag_declines(&ws, "moved"));
    }

    /// The anchor is nowhere: only "drop the fragment" is available, and that
    /// loses the author's target.
    #[test]
    fn a_fragment_defined_nowhere_is_declined() {
        let ws = frag_ws(&[("a", r##"<a href="#gone">x</a>"##)]);
        assert!(frag_declines(&ws, "gone"));
    }

    /// The anchor lives in a manifest item the spine leaves out. Repointing
    /// there would clear this finding and author `hyperlink_target_not_in_spine`
    /// in its place — the `fix.content_properties` trade, one rule over.
    #[test]
    fn a_target_outside_the_reading_order_is_declined() {
        let ws = frag_ws(&[
            ("a", r##"<a href="#moved">x</a>"##),
            ("off", r##"<p id="moved">z</p>"##),
        ]);
        assert!(frag_declines(&ws, "moved"));
    }

    /// The anchor lives in a file the container holds and the manifest never
    /// declares. It is declined by the spine check, which is the point: an
    /// undeclared entry cannot be in the reading order, so one guard covers
    /// both faults and a second would be unreachable.
    #[test]
    fn a_target_the_manifest_does_not_declare_is_declined() {
        let ws = frag_ws(&[
            ("a", r##"<a href="#moved">x</a>"##),
            ("nodecl", r##"<p id="moved">z</p>"##),
        ]);
        assert!(frag_declines(&ws, "moved"));
    }

    /// The legacy `<a name>` anchor counts, as it does for the sibling fixers.
    #[test]
    fn a_legacy_name_anchor_is_a_home() {
        let mut ws = frag_ws(&[
            ("a", r##"<a href="#old">x</a>"##),
            ("b", r##"<a name="old">y</a>"##),
        ]);
        let out = frag_applied(
            &mut ws,
            &frag_report("Text/a.xhtml", &["old"]),
            "Text/a.xhtml",
        )
        .expect("a legacy name anchor must count as a definition");
        assert!(out.contains(r##"href="b.xhtml#old""##), "got: {out}");
    }

    /// An absolute URL carrying the same fragment is not this finding and is
    /// never rewritten.
    #[test]
    fn an_external_url_with_the_same_fragment_is_left_alone() {
        assert!(
            references_to_fragment(r##"<a href="https://x.example/p#moved">x</a>"##, "moved")
                .is_empty()
        );
        assert_eq!(
            references_to_fragment(r##"<a href="c.xhtml#moved">x</a>"##, "moved"),
            vec!["c.xhtml#moved".to_string()]
        );
    }

    /// A fragment is matched whole: `#note1` is not a reference to `#note`.
    #[test]
    fn a_fragment_is_matched_whole() {
        assert!(references_to_fragment(r##"<a href="c.xhtml#note1">x</a>"##, "note").is_empty());
    }

    /// The spine set is read through `idref`: a manifest item no `<itemref>`
    /// names is outside it, and so is a container entry the manifest never
    /// declared.
    #[test]
    fn the_spine_set_holds_only_documents_the_reading_order_names() {
        let spine = spine_paths(MOVED_FRAG_OPF, "");
        // declared, but no `<itemref>` names it
        assert!(!spine.contains("Text/off.xhtml"));
        // in the container, never declared — so it cannot reach the spine
        assert!(!spine.contains("Text/nodecl.xhtml"));
        assert!(spine.contains("Text/a.xhtml") && spine.contains("Text/b.xhtml"));
        // Held in NFC, so the caller can look up an entry spelled either way.
        let nfd = MOVED_FRAG_OPF.replace("Text/a.xhtml", &format!("Text/{BOLUM_NFD}.xhtml"));
        assert!(spine_paths(&nfd, "").contains(&format!("Text/{BOLUM_NFC}.xhtml")));
    }

    /// A container holding exactly the files given, so a cross-file rename can
    /// be exercised end to end rather than helper by helper.
    fn container(files: &[(&str, &str)]) -> Workspace {
        use std::io::Write;
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            let opts = zip::write::SimpleFileOptions::default();
            let stored = opts.compression_method(zip::CompressionMethod::Stored);
            zip.start_file("mimetype", stored).unwrap();
            zip.write_all(b"application/epub+zip").unwrap();
            for (name, body) in files {
                zip.start_file(*name, opts).unwrap();
                zip.write_all(body.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
        }
        Workspace::load(&buf).unwrap()
    }

    /// An EPUB 3 book whose manifest holds one stylesheet, `s.css`, with
    /// these bytes, and `extra` entries in the container only.
    fn css_book(css: &[u8], extra: &[(&str, &[u8])]) -> Workspace {
        css_book_version("3.0", css, extra)
    }

    /// [`css_book`] with the package's `version`, for rules epubveri reads
    /// differently in EPUB 2.
    fn css_book_version(version: &str, css: &[u8], extra: &[(&str, &[u8])]) -> Workspace {
        use std::io::Write;
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            let opts = zip::write::SimpleFileOptions::default();
            let stored = opts.compression_method(zip::CompressionMethod::Stored);
            zip.start_file("mimetype", stored).unwrap();
            zip.write_all(b"application/epub+zip").unwrap();
            let opf = format!(
                r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="{version}" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">x</dc:identifier></metadata>
  <manifest><item href="s.css" id="css" media-type="text/css"/></manifest>
  <spine/>
</package>"#
            );
            let mut files: Vec<(&str, &[u8])> = vec![
                (
                    "META-INF/container.xml",
                    br#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
                ),
                ("content.opf", opf.as_bytes()),
                ("s.css", css),
            ];
            files.extend_from_slice(extra);
            for (name, body) in files {
                zip.start_file(name, opts).unwrap();
                zip.write_all(body).unwrap();
            }
            zip.finish().unwrap();
        }
        Workspace::load(&buf).unwrap()
    }

    fn planned(ws: &Workspace, doc: &str, bad: &[&str]) -> Option<IdRenamePlan> {
        let values: BTreeSet<String> = bad.iter().map(|s| s.to_string()).collect();
        plan_id_renames(ws, doc, &values)
    }

    /// Apply a plan and return the resulting text of one file.
    fn applied(ws: &Workspace, plan: &IdRenamePlan, file: &str) -> String {
        let text = ws.get_text(file).unwrap();
        let edits = plan.edits.get(file).cloned().unwrap_or_default();
        apply_edits(&text, edits)
    }

    /// `ö` precomposed (NFC) and decomposed (NFD, as macOS writes it).
    const BOLUM_NFC: &str = "B\u{f6}l\u{fc}m";
    const BOLUM_NFD: &str = "Bo\u{308}lu\u{308}m";

    #[test]
    fn to_entry_finds_the_entry_under_nfc() {
        let nfd = format!("OEBPS/{BOLUM_NFD}.xhtml");
        let ws = container(&[(nfd.as_str(), "x")]);
        assert_eq!(to_entry(&ws, format!("OEBPS/{BOLUM_NFC}.xhtml")), nfd);
        assert_eq!(to_entry(&ws, nfd.clone()), nfd);
        assert_eq!(to_entry(&ws, "OEBPS/x.xhtml".into()), "OEBPS/x.xhtml");
    }

    /// Two entries equal under NFC: which one a link meant is not ours to say.
    #[test]
    fn to_entry_declines_two_spellings_of_one_name() {
        let (a, b) = (format!("{BOLUM_NFC}.xhtml"), format!("{BOLUM_NFD}.xhtml"));
        let ws = container(&[(a.as_str(), "x"), (b.as_str(), "y")]);
        let other = format!("{}.xhtml", "Bo\u{308}l\u{fc}m");
        assert_eq!(to_entry(&ws, other.clone()), other);
        assert_eq!(to_entry(&ws, a.clone()), a);
    }

    /// The link spells the document NFC, the entry is NFD: still the same
    /// document, so the reference moves with the anchor.
    #[test]
    fn a_reference_spelled_in_another_unicode_form_is_rewritten() {
        let doc = format!("{BOLUM_NFD}.xhtml");
        let link = format!(r##"<a href="{BOLUM_NFC}.xhtml#09">x</a>"##);
        let ws = container(&[
            (
                doc.as_str(),
                r#"<html><body><p id="09">x</p></body></html>"#,
            ),
            ("toc.xhtml", link.as_str()),
        ]);
        let plan = planned(&ws, &doc, &["09"]).expect("the link resolves to the doc");
        let out = applied(&ws, &plan, "toc.xhtml");
        assert!(out.contains("#id_09"), "{out}");
    }

    #[test]
    fn invalid_id_is_sanitized_and_its_own_fragment_moves_with_it() {
        let ws = container(&[(
            "ch1.xhtml",
            r##"<html><body><p id="09">x</p><a href="#09">back</a></body></html>"##,
        )]);
        let plan = planned(&ws, "ch1.xhtml", &["09"]).unwrap();
        assert_eq!(plan.renames, vec![("09".into(), "id_09".into())]);
        let out = applied(&ws, &plan, "ch1.xhtml");
        assert!(out.contains(r#"id="id_09""#));
        assert!(
            out.contains(r##"href="#id_09""##),
            "the link must follow the anchor: {out}"
        );
    }

    /// Every attribute that names an id without a `#` follows the rename, and
    /// in a list only that name changes.
    #[test]
    fn a_bare_name_reference_moves_with_the_id() {
        let plan_out = |body: &str| {
            let html = format!(r#"<html><body><p id="1a">x</p>{body}</body></html>"#);
            let ws = container(&[("c.xhtml", html.as_str())]);
            planned(&ws, "c.xhtml", &["1a"]).map(|p| applied(&ws, &p, "c.xhtml"))
        };
        let expect = |body: &str, want: &str| {
            let html = format!(r#"<html><body><p id="id_1a">x</p>{want}</body></html>"#);
            assert_eq!(plan_out(body), Some(html), "{body}");
        };
        for name in ID_ATTRS {
            let body = |v: &str| format!(r#"<label {name}="{v}"/>"#);
            expect(&body("1a"), &body("id_1a"));
            // One id, not a list: this names an id with a space in it.
            expect(&body("1a b"), &body("1a b"));
        }
        for name in ID_LIST_ATTRS {
            let body = |v: &str| format!("<output {name}='{v}'/>");
            expect(&body("1a"), &body("id_1a"));
            expect(&body("b  1a\n1ab 1a"), &body("b  id_1a\n1ab id_1a"));
        }
        // No reference: another element's `for`, another attribute, text.
        for same in [
            r#"<script for="1a"/>"#,
            r#"<i class="1a" title="1a" data-for="1a"/>"#,
            r#"<i xmlns:x="urn:x" x:headers="1a"/>"#,
            r#"<!-- headers="1a" --> headers="1a""#,
            r#"<map name="b"/>"#,
            r#"<a name="1a"/>"#,
        ] {
            expect(same, same);
        }
        // Declined: a spelling that is not the id's own, and an image map.
        assert_eq!(plan_out(r#"<td headers="1&#97;"/>"#), None);
        assert_eq!(plan_out(r##"<map name="1a"/><img usemap="#1a"/>"##), None);
    }

    /// The entity declarations injected to parse the document shift the spans.
    #[test]
    fn a_bare_name_reference_is_found_after_a_named_entity() {
        let html = "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\" \"http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd\">\n<html><body>&nbsp;<p id=\"1a\">x</p><td headers=\"1a\"/></body></html>";
        let ws = container(&[("c.xhtml", html)]);
        let plan = planned(&ws, "c.xhtml", &["1a"]).unwrap();
        assert_eq!(
            applied(&ws, &plan, "c.xhtml"),
            html.replace("\"1a\"", "\"id_1a\"")
        );
    }

    #[test]
    fn a_reference_from_another_document_is_rewritten() {
        let ws = container(&[
            ("ch1.xhtml", r#"<html><body><p id="09">x</p></body></html>"#),
            ("toc.ncx", r##"<ncx><content src="ch1.xhtml#09"/></ncx>"##),
        ]);
        let plan = planned(&ws, "ch1.xhtml", &["09"]).unwrap();
        assert!(applied(&ws, &plan, "toc.ncx").contains(r##"src="ch1.xhtml#id_09""##));
    }

    /// The measured hazard: six values on the shelf are carried by 6–12
    /// documents of one book, so a global `#value` rewrite would move links that
    /// mean a *different* document's identically-named id.
    #[test]
    fn an_identically_named_id_in_another_document_is_left_alone() {
        let ws = container(&[
            (
                "ch1.xhtml",
                r#"<html><body><p id="09">one</p></body></html>"#,
            ),
            (
                "ch2.xhtml",
                r##"<html><body><p id="09">two</p><a href="#09">its own</a></body></html>"##,
            ),
        ]);
        let plan = planned(&ws, "ch1.xhtml", &["09"]).unwrap();
        let ch2 = applied(&ws, &plan, "ch2.xhtml");
        assert!(
            ch2.contains(r##"href="#09""##) && ch2.contains(r#"id="09""#),
            "ch2's own anchor and its own link are untouched: {ch2}"
        );
    }

    #[test]
    fn a_reference_resolves_against_the_referring_files_directory() {
        let ws = container(&[
            (
                "OEBPS/text/ch1.xhtml",
                r#"<html><body><p id="09">x</p></body></html>"#,
            ),
            (
                "OEBPS/toc.ncx",
                r##"<ncx><content src="text/ch1.xhtml#09"/></ncx>"##,
            ),
            (
                "OEBPS/text/ch2.xhtml",
                r##"<html><body><a href="ch1.xhtml#09">x</a></body></html>"##,
            ),
        ]);
        let plan = planned(&ws, "OEBPS/text/ch1.xhtml", &["09"]).unwrap();
        assert!(applied(&ws, &plan, "OEBPS/toc.ncx").contains("#id_09"));
        assert!(applied(&ws, &plan, "OEBPS/text/ch2.xhtml").contains("#id_09"));
    }

    #[test]
    fn an_unclassifiable_fragment_declines_the_rename() {
        // `#09` in a stylesheet is an id selector we cannot rewrite with
        // confidence, so the id is not renamed at all.
        let ws = container(&[
            ("ch1.xhtml", r#"<html><body><p id="09">x</p></body></html>"#),
            ("style.css", "#09 { color: red }"),
        ]);
        assert!(planned(&ws, "ch1.xhtml", &["09"]).is_none());
    }

    /// The latent hole the text scan had: a selector it cannot see as `#09`.
    /// Each of these styles the element differently after a rename, so the
    /// id is declined, in a stylesheet and in a `<style>` element alike.
    #[test]
    fn a_selector_the_rename_would_change_declines_it() {
        for css in [
            "#\\30 9 { color: red }",
            "#\\30 \\39 { color: red }",
            "[id=\"09\"] { color: red }",
            "p[id^=\"0\"] { color: red }",
            "@media screen { :is(p, #\\30 9) { color: red } }",
            "#id_09 { color: red }",
            "[ID|=\"ID_09\"] { color: red }",
        ] {
            let ws = container(&[
                ("ch1.xhtml", r#"<html><body><p id="09">x</p></body></html>"#),
                ("style.css", css),
            ]);
            assert!(planned(&ws, "ch1.xhtml", &["09"]).is_none(), "{css}");
            let doc = format!(
                r#"<html><head><style>{css}</style></head><body><p id="09">x</p></body></html>"#
            );
            let ws = container(&[("ch1.xhtml", &doc)]);
            assert!(planned(&ws, "ch1.xhtml", &["09"]).is_none(), "inline {css}");
        }
    }

    /// One that matches both names or neither cannot change, and a rule a
    /// browser drops styles nothing: the rename goes ahead.
    #[test]
    fn a_selector_the_rename_cannot_change_leaves_it() {
        for css in [
            "[id] { color: red }",
            "[id*=\"9\"] { color: red }",
            "[id$=\"9\" s] { color: red }",
            "#ch1 { color: red }",
            "p::before.x, #\\30 9 { color: red }",
        ] {
            let ws = container(&[
                ("ch1.xhtml", r#"<html><body><p id="09">x</p></body></html>"#),
                ("style.css", css),
            ]);
            let plan = planned(&ws, "ch1.xhtml", &["09"]);
            assert!(plan.is_some_and(|p| p.renames[0].1 == "id_09"), "{css}");
        }
    }

    /// A stylesheet that does not decode losslessly cannot be read for its
    /// selectors, so nothing in the book is renamed.
    #[test]
    fn an_unreadable_stylesheet_declines_every_rename() {
        use std::io::Write;
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            let opts = zip::write::SimpleFileOptions::default();
            for (name, body) in [
                ("mimetype", &b"application/epub+zip"[..]),
                (
                    "ch1.xhtml",
                    br#"<html><body><p id="09">x</p></body></html>"#,
                ),
                ("style.css", b"p::before { content: \"\xff\" }"),
            ] {
                zip.start_file(name, opts).unwrap();
                zip.write_all(body).unwrap();
            }
            zip.finish().unwrap();
        }
        let ws = Workspace::load(&buf).unwrap();
        assert!(planned(&ws, "ch1.xhtml", &["09"]).is_none());
    }

    /// A `<style>` we cannot reach is a stylesheet we cannot read.
    #[test]
    fn an_unparseable_document_with_a_style_declines_every_rename() {
        let ws = container(&[
            ("ch1.xhtml", r#"<html><body><p id="09">x</p></body></html>"#),
            (
                "ch2.xhtml",
                "<html><head><style>p {}</style></head><body><p></html>",
            ),
        ]);
        assert!(planned(&ws, "ch1.xhtml", &["09"]).is_none());
        let ws = container(&[
            ("ch1.xhtml", r#"<html><body><p id="09">x</p></body></html>"#),
            ("ch2.xhtml", "<html><body><p></html>"),
        ]);
        assert!(
            planned(&ws, "ch1.xhtml", &["09"]).is_some(),
            "no <style>, no decline"
        );
    }

    #[test]
    fn id_selector_matching_follows_selectors_4() {
        use styloria::AttributeOperator as Op;
        let attr = |operator, value: &str| IdSelector::Attr {
            operator,
            value: value.to_string(),
            case: Some(true),
        };
        assert!(attr(Op::Includes, "b").matches("a b c", true));
        assert!(!attr(Op::Includes, "").matches("a  b", true));
        assert!(!attr(Op::Includes, "a b").matches("a b", true));
        assert!(attr(Op::DashMatch, "en").matches("en-US", true));
        assert!(!attr(Op::DashMatch, "en").matches("english", true));
        assert!(!attr(Op::Prefix, "").matches("x", true));
        assert!(!attr(Op::Suffix, "").matches("x", true));
        assert!(!attr(Op::Substring, "").matches("x", true));
        assert!(attr(Op::Equal, "X").matches("x", false));
        assert!(!attr(Op::Equal, "X").matches("x", true));
        // The flag decides when written; `#id` tries both readings.
        assert!(!attr(Op::Equal, "ID_09").tells_apart("09", "id_09"));
        assert!(IdSelector::Id("ID_09".into()).tells_apart("09", "id_09"));
    }

    /// `◰` is a name character before w3c/csswg-drafts#7129 and a delim after
    /// it, so these references hold in one reading only (`narrowed_ident`).
    /// They count: every engine today reads the old way, and renaming the id
    /// without the selector would break the rule there.
    #[test]
    fn a_reference_held_in_one_reading_counts() {
        let mut out = Vec::new();
        collect_id_selectors("#\u{25f0} { a: b }\n[id=\u{25f0}] { a: b }", &mut out);
        assert!(matches!(
            &out[..],
            [IdSelector::Id(a), IdSelector::Attr { value: b, .. }]
                if a == "\u{25f0}" && b == "\u{25f0}"
        ));
    }

    /// A cover image reliably contains the bytes `#1` somewhere. Scanning it
    /// cost ten repairable ids on a real book before this filter existed.
    #[test]
    fn binary_entries_are_not_scanned_for_references() {
        assert!(!can_reference_a_fragment("images/cover.jpeg"));
        assert!(can_reference_a_fragment("OEBPS/toc.ncx"));
        assert!(can_reference_a_fragment("Styles/main.CSS"));
    }

    #[test]
    fn a_longer_id_that_merely_starts_with_the_value_is_not_matched() {
        // `#09` must not be seen inside `#0912`, nor inside a CSS colour.
        assert_eq!(fragment_spans(r##"href="#0912""##, "09").len(), 0);
        assert_eq!(fragment_spans("color:#0099ff", "09").len(), 0);
        assert_eq!(fragment_spans(r##"href="#09""##, "09").len(), 1);
    }

    /// The shelf case (epublift, 2026-10-21): an EPUB 2 footnote mark with
    /// `id="k10 "`, and its back-link spelling the space `%20`. A reader decodes
    /// the fragment, so the link is a reference and must move.
    #[test]
    fn a_percent_encoded_reference_moves_with_the_rename() {
        let ws = container(&[
            (
                "Text/03.xhtml",
                r#"<html><body><a id="k10 " href="dipnotlar.xhtml#a10">10</a></body></html>"#,
            ),
            (
                "Text/dipnotlar.xhtml",
                r##"<html><body><a id="a10" href="../Text/03.xhtml#k10%20">10</a></body></html>"##,
            ),
        ]);
        let plan = planned(&ws, "Text/03.xhtml", &["k10 "]).unwrap();
        assert_eq!(plan.renames, vec![("k10 ".into(), "k10".into())]);
        let out = applied(&ws, &plan, "Text/dipnotlar.xhtml");
        assert!(out.contains(r##"href="../Text/03.xhtml#k10""##), "{out}");
    }

    #[test]
    fn every_escaped_spelling_of_the_id_is_a_reference() {
        for link in [
            r##"href="#09%C5%9F""##,
            r##"href="#09%c5%9f""##,
            r##"href="#%309%C5%9F""##,
        ] {
            let spans = fragment_spans(link, "09ş");
            assert_eq!(spans.len(), 1, "{link}");
            assert_eq!(&link[spans[0].1.clone()], &link[7..link.len() - 1]);
        }
        assert_eq!(fragment_spans(r##"href="#09%C5""##, "09ş").len(), 0);
    }

    /// `#k10%20` decodes to `k10 `: it never means an id `k10`.
    #[test]
    fn an_escaped_longer_id_is_not_matched() {
        assert_eq!(fragment_spans(r##"href="#k10%20""##, "k10").len(), 0);
        assert_eq!(fragment_spans(r##"href="#k10%20x""##, "k10 ").len(), 0);
    }

    #[test]
    fn an_id_holding_a_percent_sign_is_declined() {
        let ws = container(&[(
            "ch1.xhtml",
            r##"<html><body><p id="9%41">x</p><a href="#9%41">back</a></body></html>"##,
        )]);
        assert!(planned(&ws, "ch1.xhtml", &["9%41"]).is_none());
    }

    #[test]
    fn a_fragment_is_percent_decoded_as_the_url_standard_does() {
        assert_eq!(percent_decoded("k10%20").as_deref(), Some("k10 "));
        assert_eq!(percent_decoded("a%2").as_deref(), Some("a%2"));
        assert_eq!(percent_decoded("a%zz%4").as_deref(), Some("a%zz%4"));
        assert_eq!(percent_decoded("%C3"), None);
    }

    #[test]
    fn a_new_name_never_collides_with_an_existing_id() {
        let ws = container(&[(
            "ch1.xhtml",
            r#"<html><body><p id="09">x</p><p id="id_09">taken</p></body></html>"#,
        )]);
        let plan = planned(&ws, "ch1.xhtml", &["09"]).unwrap();
        assert_eq!(plan.renames[0].1, "id_09-2");
    }

    #[test]
    fn two_elements_sharing_the_invalid_id_are_declined() {
        // That is a duplicate-id defect, and which element a reference meant is
        // not ours to guess.
        let ws = container(&[(
            "ch1.xhtml",
            r#"<html><body><p id="09">a</p><p id="09">b</p></body></html>"#,
        )]);
        assert!(planned(&ws, "ch1.xhtml", &["09"]).is_none());
    }

    #[test]
    fn resolve_against_handles_dot_dot_and_decodes_like_the_validator() {
        assert_eq!(
            resolve_against("OEBPS/toc.ncx", "text/ch1.xhtml").as_deref(),
            Some("OEBPS/text/ch1.xhtml")
        );
        assert_eq!(
            resolve_against("OEBPS/text/ch2.xhtml", "../images/x.svg").as_deref(),
            Some("OEBPS/images/x.svg")
        );
        assert_eq!(
            resolve_against("a/b.xhtml", "c%20d.xhtml").as_deref(),
            Some("a/c d.xhtml")
        );
        // Split before decoding: an escaped `..` is a name, not a step up.
        assert_eq!(
            resolve_against("a/b.xhtml", "%2E%2E/x.xhtml").as_deref(),
            Some("a/../x.xhtml")
        );
        // Climbing out of the container is declined, not clamped.
        assert_eq!(resolve_against("a/b.xhtml", "../../x.xhtml"), None);
        // A leading `/` starts at the root, so one `..` from there escapes.
        assert_eq!(resolve_against("a/b/c.xhtml", "/../x.xhtml"), None);
        assert_eq!(
            resolve_against("a/b/c.xhtml", "/x.xhtml").as_deref(),
            Some("x.xhtml")
        );
        assert_eq!(
            resolve_against("a/b.xhtml", "../x.xhtml").as_deref(),
            Some("x.xhtml")
        );
    }

    /// One empty date, one malformed-but-real date, one valid one. The middle
    /// element is the point of the whole fixer: `OPF-054` reports it, and we
    /// still must not touch it.
    const DATE_OPF: &str = r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf">
    <dc:title>A Book</dc:title>
    <dc:date opf:event="publication">2019-10-31</dc:date>
    <dc:date opf:event="modification">March 2019</dc:date>
    <dc:date opf:event="creation"></dc:date>
  </metadata>
</package>"#;

    #[test]
    fn font_face_drops_the_rule_whose_only_source_is_missing() {
        let css = "body { color: black }\n\n@font-face {\n  font-family: \"Arial\";\n  src: url(../Fonts/arial.ttf);\n}\n\np { margin: 0 }";
        let urls = BTreeSet::from(["../Fonts/arial.ttf".to_string()]);
        let out = apply_edits(css, plan_font_face_drops(css, &urls).unwrap());
        assert!(!out.contains("@font-face"));
        assert!(out.contains("body { color: black }"));
        assert!(out.contains("p { margin: 0 }"));
    }

    #[test]
    fn font_face_leaves_a_rule_whose_font_is_present() {
        // Only the url epubveri reported is ours; a sibling rule stays.
        let css = "@font-face { src: url(a.ttf); }\n@font-face { src: url(b.ttf); }";
        let urls = BTreeSet::from(["b.ttf".to_string()]);
        let out = apply_edits(css, plan_font_face_drops(css, &urls).unwrap());
        assert!(out.contains("url(a.ttf)"));
        assert!(!out.contains("url(b.ttf)"));
    }

    #[test]
    fn font_face_declines_a_rule_with_a_second_source() {
        // The missing woff may sit beside a ttf that works; cutting one line is
        // editing CSS, not deleting a dead rule.
        let css = "@font-face { src: url(x.woff), url(x.ttf); }";
        let urls = BTreeSet::from(["x.woff".to_string()]);
        assert!(plan_font_face_drops(css, &urls).is_none());
    }

    fn missing_image(css: &str, url: &str) -> String {
        let urls = BTreeSet::from([url.to_string()]);
        plan_missing_images(css, &urls).map_or_else(|| css.to_string(), |e| apply_edits(css, e))
    }

    /// A missing image draws what `none` draws; only the url changes, and the
    /// rest of the shorthand, `!important` and the quotes' absence stay.
    #[test]
    fn missing_image_becomes_none() {
        assert_eq!(
            missing_image(
                "h3 {padding-bottom: 1em;background: url('../Images/underline.gif') no-repeat bottom center;}",
                "../Images/underline.gif"
            ),
            "h3 {padding-bottom: 1em;background: none no-repeat bottom center;}"
        );
        assert_eq!(
            missing_image("body { background-image: url(w.jpg) !important; }", "w.jpg"),
            "body { background-image: none !important; }"
        );
        assert_eq!(
            missing_image("li { LIST-STYLE-IMAGE: url(\"b.png\") }", "b.png"),
            "li { LIST-STYLE-IMAGE: none }"
        );
        assert_eq!(
            missing_image("@media screen { p { background: url(w.jpg) } }", "w.jpg"),
            "@media screen { p { background: none } }"
        );
        assert_eq!(
            missing_image("p { background: url(a\\26 b.png) }", "a&b.png"),
            "p { background: none }"
        );
    }

    /// Where `none` is not what a missing image draws, or not where the url
    /// stands, the url stays.
    #[test]
    fn missing_image_leaves_every_other_place_alone() {
        for css in [
            // `list-style: none` would set the type too.
            "li { list-style: url(w.jpg) square }",
            "p::before { content: url(w.jpg) }",
            "p { cursor: url(w.jpg), auto }",
            // In a function, `none` makes the declaration invalid.
            "p { background-image: image-set(url(w.jpg) 1x) }",
            // Where `src()` is not read, its declaration is dropped today;
            // `none` would revive it.
            "p { background-image: src(\"w.jpg\") }",
            // Not a style rule.
            "@page { background: url(w.jpg) }",
            // Another url.
            "p { background: url(my-w.jpg) }",
        ] {
            assert_eq!(missing_image(css, "w.jpg"), css);
        }
    }

    /// Through the real detector: reported, planned, gone after the repair. A
    /// file of that name elsewhere makes the url a stale path, not a dead one;
    /// a stylesheet that does not decode losslessly is not written.
    #[test]
    fn missing_image_clears_the_finding() {
        let rule = Some("css.url.missing_resource");
        let css = "body { background-image: url(img/w.jpg); }\np { margin: 0 }";
        let mut ws = css_book(css.as_bytes(), &[]);
        let report = ws.detect().unwrap();
        assert!(report.messages.iter().any(|m| m.rule == rule));
        let fixes = css_missing_image(&report, &ws);
        assert_eq!(fixes.len(), 1);
        (fixes.into_iter().next().unwrap().apply_fn)(&mut ws);
        assert_eq!(
            ws.get_text("s.css").unwrap(),
            "body { background-image: none; }\np { margin: 0 }"
        );
        assert!(!ws.detect().unwrap().messages.iter().any(|m| m.rule == rule));

        let ws = css_book(css.as_bytes(), &[("Images/w.jpg", b"\xff\xd8\xff")]);
        let report = ws.detect().unwrap();
        assert!(report.messages.iter().any(|m| m.rule == rule));
        assert!(css_missing_image(&report, &ws).is_empty());
        let ws = css_book(
            b"body { background-image: url(img/w%20x.jpg?v=1); }",
            &[("Images/w x.jpg", b"\xff\xd8\xff")],
        );
        let report = ws.detect().unwrap();
        assert!(report.messages.iter().any(|m| m.rule == rule));
        assert!(css_missing_image(&report, &ws).is_empty());

        let ws = css_book(
            b"p::before { content: \"\xff\" }\nbody { background-image: url(img/w.jpg); }",
            &[],
        );
        let report = ws.detect().unwrap();
        assert!(report.messages.iter().any(|m| m.rule == rule));
        assert!(css_missing_image(&report, &ws).is_empty());
    }

    #[test]
    fn unterminated_closes_the_last_rule_at_the_end() {
        let css = "body { color: black }\r\nh6{\r\n   text-align:center;\r\n";
        assert_eq!(close_open_blocks(css).as_deref(), Some("}"));
    }

    /// Every rule after an unclosed `@media` is inside it today, and stays
    /// there: the `}` goes where CSS already closes the block.
    #[test]
    fn unterminated_closes_every_open_block_where_css_does() {
        let media = "@media amzn-mobi {\n  h1 { font-size: xx-large; }\n  p { margin: 0 }\n";
        assert_eq!(close_open_blocks(media).as_deref(), Some("}"));
        let nested = "@media screen { p { margin: 0";
        assert_eq!(close_open_blocks(nested).as_deref(), Some("}}"));
    }

    /// The equivalence is styloria's: a `}` swallowed by a comment leaves the
    /// block open, and one taken into a string changes the CSS.
    #[test]
    fn unterminated_declines_where_the_brace_would_not_close_the_block() {
        for css in [
            "p { margin: 0; /* end",
            "p { content: \"x",
            "p[title { margin: 0 }",
            "p { margin: 0 }",
        ] {
            assert_eq!(close_open_blocks(css), None, "{css}");
        }
    }

    /// An open block can end in a `}` byte that a token it dropped holds.
    /// Only styloria's `Block::closed` sees these as open (the byte test we
    /// had before 0.21 called all five closed). Where the appended `}` closes
    /// the block it is proposed; where a token takes it in, it is declined.
    #[test]
    fn unterminated_reads_whether_the_block_closed_from_the_parser() {
        for css in [
            "p { \"}",
            "p { a: b; \"}",
            "p { a: b; [}",
            "p { url(}",
            "p { ; \\}",
        ] {
            assert_eq!(open_block_count(css), 1, "{css}");
        }
        assert_eq!(close_open_blocks("p { ; \\}").as_deref(), Some("}"));
        for css in ["p { \"}", "p { a: b; \"}", "p { a: b; [}", "p { url(}"] {
            assert_eq!(close_open_blocks(css), None, "{css}");
        }
    }

    /// Through the real detector (epubveri 0.46.0 reads `closed` too): the
    /// escaped-brace sheet is reported and closed, a string to the end of
    /// input is reported and declined. An EPUB 3 book; the EPUB 2 case is
    /// `unterminated_is_kept_in_epub2_where_the_open_block_holds_junk`.
    #[test]
    fn unterminated_agrees_with_the_detector_on_a_trailing_brace_byte() {
        let rule = Some("css.stylesheet.unterminated");
        let mut ws = css_book(b"p { ; \\}", &[]);
        let report = ws.detect().unwrap();
        assert!(report.messages.iter().any(|m| m.rule == rule));
        let fixes = css_unterminated(&report, &ws);
        assert_eq!(fixes.len(), 1);
        (fixes.into_iter().next().unwrap().apply_fn)(&mut ws);
        assert_eq!(ws.get_text("s.css").unwrap(), "p { ; \\}}");
        let after = ws.detect().unwrap();
        assert!(!after.messages.iter().any(|m| m.rule == rule));

        let ws = css_book(b"p { \"}", &[]);
        let report = ws.detect().unwrap();
        assert!(report.messages.iter().any(|m| m.rule == rule));
        assert!(css_unterminated(&report, &ws).is_empty());
    }

    /// EPUB 2, through `repair()`. Since epubveri 0.47.0 the junk before an
    /// open block's first rule is reported open and closed alike, so closing
    /// the block raises nothing and the fix is kept (0.46.0 reverted it). A
    /// rule the open block swallowed is still quiet until the block closes,
    /// and closing at the end nests it: that one is reverted, deliberately
    /// (docs/FIXERS.md, CSS-008).
    #[test]
    fn unterminated_is_kept_in_epub2_where_the_open_block_holds_junk() {
        let run = |css: &str| {
            let mut ws = css_book_version("2.0", css.as_bytes(), &[]);
            let r = crate::repair(
                &mut ws,
                crate::Goal::Valid,
                crate::Policy::AskEach,
                &mut crate::tests::ApproveAll,
            )
            .unwrap();
            let f = r
                .fixes
                .iter()
                .find(|f| f.fix_id == "fix.css_unterminated")
                .expect("proposed");
            (f.outcome, ws.get_text("s.css").unwrap())
        };
        for css in ["p { color: red; 12px; margin: 0", "p { ; \\}"] {
            assert_eq!(
                run(css),
                (crate::Outcome::Applied, format!("{css}}}")),
                "{css}"
            );
        }
        let swallowed = "h1 { color: red }\np { margin: 0;\nh2 { color: blue }";
        assert_eq!(
            run(swallowed),
            (crate::Outcome::Reverted, swallowed.to_string())
        );
    }

    #[test]
    fn unterminated_closes_an_inline_style() {
        let doc = "<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><style>p { margin: 0</style></head><body/></html>";
        let out = apply_edits(doc, plan_unterminated_file("a.xhtml", doc).unwrap());
        assert!(out.contains("<style>p { margin: 0}</style>"), "{out}");
    }

    /// Through the real detector: the finding is reported, planned, and gone
    /// after the repair, with every other byte of the stylesheet kept. A
    /// stylesheet that does not decode losslessly is declined, the finding
    /// still there.
    #[test]
    fn unterminated_clears_the_finding() {
        let book = |css: &[u8]| css_book(css, &[]);
        let rule = Some("css.stylesheet.unterminated");
        let css = "body { color: black }\n@media amzn-mobi {\n  p { margin: 0 }\n";
        let mut ws = book(css.as_bytes());
        let report = ws.detect().unwrap();
        // An EPUB 3 book: since epubveri 0.41.0 the finding is usage there,
        // and this fixer must keep firing on it (it filters by rule only).
        assert!(
            report
                .messages
                .iter()
                .any(|m| m.rule == rule && m.severity == Severity::Usage)
        );
        let fixes = css_unterminated(&report, &ws);
        assert_eq!(fixes.len(), 1);
        (fixes.into_iter().next().unwrap().apply_fn)(&mut ws);
        assert_eq!(ws.get_text("s.css").unwrap(), format!("{css}}}"));
        let after = ws.detect().unwrap();
        assert!(!after.messages.iter().any(|m| m.rule == rule));

        let ws = book(b"p::before { content: \"\xff\" }\n@media amzn-mobi {\n");
        let report = ws.detect().unwrap();
        assert!(report.messages.iter().any(|m| m.rule == rule));
        assert!(css_unterminated(&report, &ws).is_empty());
    }

    /// An `@font-face` left open by a string that runs to the end of input
    /// ends in a `}` byte; the byte test before styloria 0.21 called it
    /// closed and dropped it. It is open, so it is declined.
    #[test]
    fn font_face_declines_an_open_block_ending_in_a_brace_byte() {
        let urls = BTreeSet::from(["font.ttf".to_string()]);
        let open = "@font-face { src: url(font.ttf); \"}";
        assert!(plan_font_face_drops(open, &urls).is_none(), "{open}");
        let closed = "@font-face { src: url(font.ttf); }";
        assert!(plan_font_face_drops(closed, &urls).is_some(), "{closed}");
    }

    /// A substring match took the working `myfont.ttf` for the missing
    /// `font.ttf` and deleted both rules (epubveri, 2026-10-22).
    #[test]
    fn font_face_matches_the_reported_url_exactly() {
        let css = "@font-face { src: url(font.ttf); }\n@font-face { src: url(myfont.ttf); }\n@font-face { src: url(\"Fonts/font.ttf\"); }";
        let urls = BTreeSet::from(["font.ttf".to_string()]);
        let out = apply_edits(css, plan_font_face_drops(css, &urls).unwrap());
        assert!(!out.contains("url(font.ttf)"), "{out}");
        assert!(out.contains("url(myfont.ttf)"), "{out}");
        assert!(out.contains("Fonts/font.ttf"), "{out}");
    }

    /// `params[0]` is the url with its escapes resolved, as styloria reads it,
    /// so an escaped url is found, where the source text never matched.
    #[test]
    fn font_face_matches_an_escaped_url_by_its_value() {
        let urls = BTreeSet::from(["a&b.ttf".to_string()]);
        for css in [
            "@font-face { src: url(a\\26 b.ttf); }",
            "@font-face { src: url(\"a\\26 b.ttf\"); }",
        ] {
            let out = apply_edits(css, plan_font_face_drops(css, &urls).unwrap());
            assert!(!out.contains("@font-face"), "{css}: {out}");
        }
    }

    /// A `<bad-url-token>` refers to nothing (epubveri 0.41.0), so a rule
    /// whose source it is was not the finding, even where the text inside
    /// `url(…)` equals a url reported missing elsewhere. Until 0.40 that text,
    /// trimmed, was the url and this rule was deleted.
    #[test]
    fn font_face_declines_a_bad_url_even_where_its_text_was_reported() {
        let urls = BTreeSet::from(["a b.ttf".to_string()]);
        for css in [
            "@font-face { src: URL( a b.ttf\t); }",
            "@font-face { src: url(a b.ttf); }",
            "@font-face { src: \\75rl(a b.ttf); }",
        ] {
            assert!(plan_font_face_drops(css, &urls).is_none(), "{css}");
        }
        // styloria gives a bad url its source text: a quoted url elsewhere
        // whose value is that text must not reach this rule.
        let source = BTreeSet::from(["url(a b.ttf)".to_string()]);
        let bad = "@font-face { src: url(a b.ttf); }";
        assert!(plan_font_face_drops(bad, &source).is_none());
        let quoted = "@font-face { src: url(\"a b.ttf\"); }";
        assert_eq!(
            apply_edits(quoted, plan_font_face_drops(quoted, &urls).unwrap()),
            ""
        );
    }

    #[test]
    fn font_face_declines_when_the_braces_do_not_delimit_a_rule() {
        let unclosed = "@font-face { src: url(x.ttf);";
        let nested = "@font-face { src: url(x.ttf); a { b: c } }";
        let urls = BTreeSet::from(["x.ttf".to_string()]);
        assert!(plan_font_face_drops(unclosed, &urls).is_none());
        assert!(plan_font_face_drops(nested, &urls).is_none());
    }

    /// Since epubveri 0.41.0 an unquoted `url()` holding a space, a quote or
    /// a parenthesis is a `<bad-url-token>` that refers to nothing: no
    /// missing font is reported, and nothing is planned. Through the real
    /// detector, because the claim is about what it reports. (0.21 to 0.40
    /// read a target out of it as epubcheck does, and this fixer deleted the
    /// rule.)
    #[test]
    fn font_face_leaves_a_font_named_by_an_unquoted_bad_url() {
        for src in ["f/a b.ttf", "f/q'q.ttf", "f/p(p.ttf"] {
            let css =
                format!("@font-face {{ font-family: A; src: url({src}); }}\np {{ margin: 0 }}");
            let ws = container(&[
                (
                    "META-INF/container.xml",
                    r#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
                ),
                (
                    "content.opf",
                    r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">x</dc:identifier></metadata>
  <manifest><item href="s.css" id="css" media-type="text/css"/></manifest>
  <spine/>
</package>"#,
                ),
                ("s.css", &css),
            ]);
            let report = ws.detect().unwrap();
            assert!(
                !report
                    .messages
                    .iter()
                    .any(|m| m.rule == Some("css.font_face.missing_target")),
                "{src}: a bad url is reported missing again"
            );
            assert!(font_face_missing_target(&report, &ws).is_empty(), "{src}");
        }
    }

    /// The text matcher cut a rule at the first `}`, wherever it stood, and
    /// counted a `url(` in a comment as a second source. styloria reads the
    /// rule as CSS does.
    #[test]
    fn font_face_reads_comments_and_strings_as_css_does() {
        let urls = BTreeSet::from(["x.ttf".to_string()]);
        let brace = "@font-face { /* } */ font-family: \"a}b\"; src: url(x.ttf); }\np { a: b }";
        assert_eq!(
            apply_edits(brace, plan_font_face_drops(brace, &urls).unwrap()),
            "\np { a: b }"
        );
        let comment = "@font-face { src: url(x.ttf); /* was url(old.ttf) */ }";
        assert_eq!(
            apply_edits(comment, plan_font_face_drops(comment, &urls).unwrap()),
            ""
        );
    }

    #[test]
    fn font_face_finds_a_rule_inside_a_conditional_rule() {
        let css = "@media print {\n  @font-face { src: url(x.ttf); }\n  p { a: b }\n}";
        let urls = BTreeSet::from(["x.ttf".to_string()]);
        assert_eq!(
            apply_edits(css, plan_font_face_drops(css, &urls).unwrap()),
            "@media print {\n  p { a: b }\n}"
        );
    }

    /// Every url form counts as a source, not only `url(`: `src()` names a
    /// font too, and may be the one that loads.
    #[test]
    fn font_face_counts_every_url_form_as_a_source() {
        let css = "@font-face { src: url(x.ttf), src(\"y.ttf\"); }";
        let urls = BTreeSet::from(["x.ttf".to_string()]);
        assert!(plan_font_face_drops(css, &urls).is_none());
    }

    /// An inline `<style>` is parsed on its own and its spans mapped back to
    /// the document; one whose bytes are not its CSS text is left alone.
    #[test]
    fn font_face_drops_a_rule_in_an_inline_style() {
        let urls = BTreeSet::from(["x.ttf".to_string()]);
        let doc = "<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><style>\n@font-face { src: url(x.ttf); }\np { a: b }</style></head><body/></html>";
        let out = apply_edits(doc, plan_font_face_file("a.xhtml", doc, &urls).unwrap());
        assert_eq!(out, doc.replace("\n@font-face { src: url(x.ttf); }", ""));
        for inner in [
            "@font-face { src: url(x.ttf); } p::after { content: \"&amp;\" }",
            "<![CDATA[@font-face { src: url(x.ttf); }]]>",
            "@font-face { src: url(x.ttf); }<!-- c -->",
        ] {
            let doc = format!("<html><head><style>{inner}</style></head></html>");
            assert!(
                plan_font_face_file("a.xhtml", &doc, &urls).is_none(),
                "{inner}"
            );
        }
    }

    /// A Latin-1 stylesheet keeps its encoding through the deletion; one with
    /// a byte that does not decode is declined before anything is proposed.
    #[test]
    fn font_face_writes_a_stylesheet_back_in_its_own_encoding() {
        let book = |css: &[u8]| {
            use std::io::Write;
            let mut buf = Vec::new();
            {
                let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
                let opts = zip::write::SimpleFileOptions::default();
                for (name, body) in [
                    ("mimetype", &b"application/epub+zip"[..]),
                    (
                        "META-INF/container.xml",
                        br#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
                    ),
                    (
                        "content.opf",
                        br#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">x</dc:identifier></metadata>
  <manifest><item href="s.css" id="css" media-type="text/css"/></manifest>
  <spine/>
</package>"#,
                    ),
                    ("s.css", css),
                ] {
                    zip.start_file(name, opts).unwrap();
                    zip.write_all(body).unwrap();
                }
                zip.finish().unwrap();
            }
            Workspace::load(&buf).unwrap()
        };
        let latin1 = b"@charset \"iso-8859-1\";\n@font-face { src: url(x.ttf); }\np::before { content: \"\xe9\" }";
        let mut ws = book(latin1);
        let report = ws.detect().unwrap();
        let fixes = font_face_missing_target(&report, &ws);
        assert_eq!(fixes.len(), 1);
        (fixes.into_iter().next().unwrap().apply_fn)(&mut ws);
        let out = ws.detect().unwrap();
        assert!(
            !out.messages
                .iter()
                .any(|m| m.rule == Some("css.font_face.missing_target"))
        );
        let ws_bytes = ws.serialize().unwrap();
        let back = Workspace::load(&ws_bytes).unwrap();
        assert_eq!(
            back.get_text("s.css").unwrap(),
            "@charset \"iso-8859-1\";\np::before { content: \"\u{e9}\" }"
        );

        let lossy = b"@font-face { src: url(x.ttf); }\np::before { content: \"\xff\" }";
        let ws = book(lossy);
        let report = ws.detect().unwrap();
        assert!(
            report
                .messages
                .iter()
                .any(|m| m.rule == Some("css.font_face.missing_target")),
            "the finding is there, so the decline is ours"
        );
        assert!(font_face_missing_target(&report, &ws).is_empty());
    }

    // ---- fix.email_as_http_url -------------------------------------

    /// Applies the one proposal and returns the chapter, or `None` when the
    /// fixer declined. The fixture must carry the finding.
    fn email_fix(body: &str) -> Option<String> {
        let mut ws = url_book(body);
        let report = ws.detect().unwrap();
        assert!(
            report
                .messages
                .iter()
                .any(|m| m.rule == Some(MALFORMED_ABSOLUTE_URL_RULE)),
            "the fixture must carry the finding, or this test proves nothing"
        );
        let fix = email_as_http_url(&report, &ws).into_iter().next()?;
        assert_eq!(fix.tier, Tier::ConfirmNeeded);
        assert_eq!(fix.addresses_id, "RSC-020");
        fix.apply(&mut ws);
        assert!(
            !ws.detect()
                .unwrap()
                .messages
                .iter()
                .any(|m| m.rule == Some(MALFORMED_ABSOLUTE_URL_RULE)),
            "nothing left under the rule"
        );
        ws.get_text("c.xhtml")
    }

    /// The shelf's shape.
    #[test]
    fn an_email_written_as_a_web_address_becomes_mailto() {
        let out =
            email_fix(r#"<p><a class="x" href="http://ka%40kakitap.com">ka@kakitap.com</a></p>"#)
                .expect("proposed");
        assert!(
            out.contains(r#"<a class="x" href="mailto:ka@kakitap.com">ka@kakitap.com</a>"#),
            "{out}"
        );
    }

    #[test]
    fn an_email_link_may_hold_markup_and_whitespace_and_https() {
        let out = email_fix("<p><a href=\"HTTPS://a%40b.com\">\n <b>a@</b>b.com </a></p>")
            .expect("proposed");
        assert!(out.contains(r#"href="mailto:a@b.com""#), "{out}");
    }

    /// Only the reported link changes.
    #[test]
    fn an_email_fix_leaves_the_other_links_alone() {
        let out = email_fix(
            r#"<p><a href="http://a%40b.com">a@b.com</a><a href="http://c.com">c.com</a></p>"#,
        )
        .expect("proposed");
        assert!(out.contains(r#"<a href="http://c.com">c.com</a>"#), "{out}");
    }

    /// The text is the evidence: without it the address is a guess.
    #[test]
    fn an_email_link_whose_text_differs_is_declined() {
        for body in [
            r#"<p><a href="http://a%40b.com">write to us</a></p>"#,
            r#"<p><a href="http://a%40b.com"></a></p>"#,
            r#"<p><a href="http://a%40b.com">A@b.com</a></p>"#,
        ] {
            assert_eq!(email_fix(body), None, "{body}");
        }
    }

    /// The file spells the value with a character reference, so a span in the
    /// file is not the value epubveri reported.
    #[test]
    fn an_email_href_spelled_with_a_reference_is_declined() {
        assert_eq!(
            email_fix(r#"<p><a href="http://a%40b&#46;com">a@b.com</a></p>"#),
            None
        );
    }

    /// `^` is allowed in nothing here, and the detector says so of the result.
    #[test]
    fn an_email_the_detector_still_rejects_is_declined() {
        assert_eq!(
            email_fix(r#"<p><a href="http://a^b%40c.com">a^b@c.com</a></p>"#),
            None
        );
    }

    #[test]
    fn only_a_bare_encoded_address_reads_as_an_email() {
        assert_eq!(
            email_in_http_url("http://a%40b.com").as_deref(),
            Some("a@b.com")
        );
        assert_eq!(
            email_in_http_url("HtTpS://a%40b.com").as_deref(),
            Some("a@b.com")
        );
        for url in [
            "ftp://a%40b.com",
            "mailto:a%40b.com",
            "http://a%40b.com/",
            "http://a%40b.com?x",
            "http://a%40b.com#x",
            "http://a%40b.com:80",
            "http://%40b.com",
            "http://a%40",
            "http://a%40b%40c.com",
            "http://a%20x%40b.com",
            "http://a@x%40b.com",
            "http://a b%40c.com",
            "http://a\u{a0}b%40c.com",
            "http://a\\b%40c.com",
            "http://a.com",
        ] {
            assert_eq!(email_in_http_url(url), None, "{url}");
        }
    }

    // ---- fix.body_link_colors --------------------------------------

    /// Doitsu's chapter shape: `link`/`vlink` on `<body>`, and no link.
    const LINK_BODY: &str = r#"<body lang="EN-US" link="blue" vlink="purple" class="calibre"><p class="k">one</p></body>"#;
    /// The same, with one link in the document.
    const LINK_BODY_A: &str = r#"<body lang="EN-US" link="blue" vlink="purple" class="calibre"><p><a href="c.xhtml#x" class="k" id="y">one</a></p><p id="x">two</p></body>"#;

    /// The proposal for `ws`, after checking the fixture carries the finding.
    fn link_fix(ws: &Workspace) -> Option<ProposedFix> {
        let report = ws.detect().unwrap();
        assert!(
            report
                .messages
                .iter()
                .any(|m| m.rule == CLEAR && m.params.first().map(String::as_str) == Some("link")),
            "the fixture must carry the finding, or this test proves nothing"
        );
        body_link_colors(&report, ws).into_iter().next()
    }

    /// Applies the proposal and returns the chapter's text after it.
    fn apply_link_fix(mut ws: Workspace) -> String {
        let fix = link_fix(&ws).expect("proposed");
        assert_eq!(fix.tier, Tier::ConfirmNeeded);
        fix.apply(&mut ws);
        ws.get_text("c.xhtml").unwrap()
    }

    /// Case 2, through the real detector: no link, so the hint colours
    /// nothing. Both attributes and the space before each go, every other
    /// byte stays, and both findings are gone.
    #[test]
    fn link_colors_are_dropped_where_the_document_has_no_link() {
        let mut ws = br_book(b"p { margin: 0 }", "", LINK_BODY, &[]);
        let before = ws.get_text("c.xhtml").unwrap();
        let fix = link_fix(&ws).expect("proposed");
        assert_eq!(fix.tier, Tier::ConfirmNeeded);
        fix.apply(&mut ws);
        assert_eq!(
            ws.get_text("c.xhtml").unwrap(),
            before.replace(r#" link="blue" vlink="purple""#, "")
        );
        let after = ws.detect().unwrap();
        assert!(!after.messages.iter().any(|m| m.rule == CLEAR));
    }

    /// Case 3: author CSS certainly sets `color` on every link, so the hint
    /// never decides a link's colour.
    #[test]
    fn link_colors_are_dropped_where_css_colours_every_link() {
        for (css, body) in [
            (b"a { color: blue }" as &[u8], LINK_BODY_A.to_string()),
            (b".k { color: blue }", LINK_BODY_A.to_string()),
            (b"* { color: inherit }", LINK_BODY_A.to_string()),
            (b"@media all { a { color: red } }", LINK_BODY_A.to_string()),
            (b"a { all: unset }", LINK_BODY_A.to_string()),
            (
                b"p { margin: 0 }",
                LINK_BODY_A.replace(r#"class="k""#, r#"class="k" style="color: red""#),
            ),
        ] {
            let ws = br_book(css, "", &body, &[]);
            let text = apply_link_fix(ws);
            assert!(
                !text.contains("link=") && !text.contains("vlink="),
                "{}",
                String::from_utf8_lossy(css)
            );
        }
        // A sheet the document loads through `<style>`, or through a
        // `<link media="all">`, counts too.
        for head in [
            "<style type=\"text/css\">a { color: red }</style>",
            r#"<link rel="stylesheet" type="text/css" media=" ALL " href="u.css"/>"#,
        ] {
            let ws = br_book(b"", head, LINK_BODY_A, &[("u.css", b"a { color: red }")]);
            assert!(!apply_link_fix(ws).contains("vlink="), "{head}");
        }
        // What we cannot read can only add author declarations, which never
        // bring the hint back: it does not stop a `Yes`.
        for head in [
            r#"<link rel="stylesheet" type="text/css" href="https://example.com/u.css"/>"#,
            r#"<link rel="stylesheet" type="text/css" href="missing.css"/>"#,
        ] {
            let ws = br_book(b"a { color: red }", head, LINK_BODY_A, &[]);
            assert!(!apply_link_fix(ws).contains("vlink="), "{head}");
        }
        let ws = br_book(
            b"@import url(u.css);\na { color: red }",
            "",
            LINK_BODY_A,
            &[("u.css", b"p { margin: 0 }")],
        );
        assert!(!apply_link_fix(ws).contains("vlink="), "@import");
        let mut ws = br_book(b"a { color: red }", "", LINK_BODY_A, &[]);
        let text = ws.get_text("c.xhtml").unwrap().replacen(
            "<!DOCTYPE",
            "<?xml-stylesheet href=\"u.css\" type=\"text/css\"?>\n<!DOCTYPE",
            1,
        );
        ws.set_text("c.xhtml", text);
        assert!(!apply_link_fix(ws).contains("vlink="), "xml-stylesheet");
    }

    /// Case 3 does not hold: some link's `color` is not certainly set by the
    /// sheets this document loads.
    #[test]
    fn link_colors_are_kept_where_a_link_may_take_the_hint() {
        for css in [
            b"p { margin: 0 }" as &[u8],
            b"body { color: black }", // inherited only: the hint wins on `a`
            b"a:link:hover { color: blue }", // hover is not known
            b"a:hover { color: blue }",
            b"@media print { a { color: blue } }",
            b"a { colr: blue }",
            b"a { color: banana }",
            b"a { color: revert }",
            b"a { color: blue } \xff",
        ] {
            let ws = br_book(css, "", LINK_BODY_A, &[("u.css", b"a { color: red }")]);
            assert!(link_fix(&ws).is_none(), "{}", String::from_utf8_lossy(css));
        }
        // A sheet the reader may not apply is not counted; here it is the
        // only one that colours the link.
        for (head, why) in [
            (
                r#"<link rel="alternate stylesheet" type="text/css" href="u.css"/>"#,
                "alternate",
            ),
            (
                r#"<link rel="stylesheet" type="text/css" href="u.txt"/>"#,
                "not a stylesheet file",
            ),
            (
                r#"<link rel="stylesheet" type="text/css" href="u.css" title="x"/>"#,
                "titled, so switched off with another set",
            ),
            (
                "<style type=\"text/css\" title=\"x\">a { color: red }</style>",
                "titled <style>",
            ),
            (
                r#"<link rel="stylesheet" type="text/css" media="print" href="u.css"/>"#,
                "media",
            ),
            (
                r#"<link rel="next" type="text/css" href="u.css"/>"#,
                "not a stylesheet link",
            ),
            ("", "a sheet in the book the document does not load"),
        ] {
            let ws = br_book(
                b"",
                head,
                LINK_BODY_A,
                &[
                    ("u.css", b"a { color: red }"),
                    ("u.txt", b"a { color: red }"),
                ],
            );
            assert!(link_fix(&ws).is_none(), "{why}");
        }
    }

    /// Which of the `<body>`'s `link`, `vlink`, `alink` the fixer keeps,
    /// asked of `body_link_drops` directly, so one table covers every
    /// selector without a detector run per row.
    /// `link_colors_alink_is_dropped_through_the_detector` covers the path
    /// from the finding.
    fn link_attrs_left(css: &[u8], body: &str) -> Vec<&'static str> {
        let ws = br_book(css, "", body, &[]);
        let text = ws.get_text("c.xhtml").unwrap();
        let dropped: Vec<&str> = body_link_drops(&ws, "c.xhtml", &text, &BODY_LINK_ATTRS)
            .map(|(_, d)| d.into_iter().map(|(a, _)| a).collect())
            .unwrap_or_default();
        let tag = &body[..body.find('>').unwrap()];
        BODY_LINK_ATTRS
            .into_iter()
            .filter(|a| tag.contains(&format!(" {a}=")) && !dropped.contains(a))
            .collect()
    }

    /// Case 4: the CSS colours links by state. Each attribute is asked in
    /// the states its hint applies to: `link` unvisited, `vlink` visited,
    /// `alink` active, visited or not.
    #[test]
    fn link_colors_are_dropped_by_link_state() {
        let all = LINK_BODY_A.replace(r#"vlink="purple""#, r#"vlink="purple" alink="red""#);
        for (css, left) in [
            // Doitsu's table of contents: both classes on every link.
            (
                b".pcalibre:link { color: blue } .pcalibre1:visited { color: purple }" as &[u8],
                vec![],
            ),
            (b"a:link { color: blue }", vec!["vlink", "alink"]),
            (b"a:visited { color: blue }", vec!["link", "alink"]),
            (b"a:not(:visited) { color: blue }", vec!["vlink", "alink"]),
            (b":any-link { color: blue }", vec![]),
            (b"a:active { color: blue }", vec!["link", "vlink"]),
            (
                b"a:link:active { color: blue }",
                vec!["link", "vlink", "alink"],
            ),
            (b"a:link, a:visited { color: blue }", vec![]),
            (b"p a:link { color: blue }", vec!["vlink", "alink"]),
            (
                b"p:active a { color: blue }",
                vec!["link", "vlink", "alink"],
            ),
            (
                b"a:link:hover { color: blue }",
                vec!["link", "vlink", "alink"],
            ),
        ] {
            let body = all.replace(r#"class="k""#, r#"class="calibre1 pcalibre pcalibre1""#);
            assert_eq!(
                link_attrs_left(css, &body),
                left,
                "{}",
                String::from_utf8_lossy(css)
            );
        }
        // An element with no `href` is no link in any state, so
        // `:not(:any-link)` matches it.
        assert_eq!(
            link_attrs_left(b"p:not(:any-link) a { color: blue }", &all),
            Vec::<&str>::new()
        );
        // `:active` is only the link asked about: the link before it may
        // or may not be active.
        let two = all.replace(
            r#"<p><a href="c.xhtml#x" class="k" id="y">one</a></p>"#,
            r#"<p><a href="c.xhtml#x">one</a><a href="c.xhtml#x">two</a></p>"#,
        );
        assert_eq!(
            link_attrs_left(b"a:first-child, a:active + a { color: blue }", &two),
            vec!["link", "vlink", "alink"]
        );
        // Through the detector, Doitsu's shape loses both attributes.
        let ws = br_book(
            b".pcalibre:link { color: blue } .pcalibre1:visited { color: purple }",
            "",
            &LINK_BODY_A.replace(r#"class="k""#, r#"class="calibre1 pcalibre pcalibre1""#),
            &[],
        );
        let text = apply_link_fix(ws);
        assert!(!text.contains(" link=") && !text.contains("vlink="));
        // Off a link, `:link` matches nothing in any state: a rule for a
        // `<p>` does not colour the link.
        assert_eq!(
            link_attrs_left(b"p:link, p:visited, p:any-link { color: blue }", &all),
            vec!["link", "vlink", "alink"]
        );
        // An SVG `<a>` is a link too.
        let svg = LINK_BODY.replace(
            r#"<p class="k">one</p>"#,
            r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="1" height="1"><a xlink:href="#x"><rect width="1" height="1"/></a></svg>"##,
        );
        assert_eq!(
            link_attrs_left(b"a:link { color: blue }", &svg),
            vec!["vlink"]
        );
        // An `<area href>` is a link.
        let area = LINK_BODY.replace(
            r#"<p class="k">one</p>"#,
            r##"<map id="m" name="m"><area href="#x" alt="x" shape="default"/></map>"##,
        );
        assert_eq!(
            link_attrs_left(b"area:link { color: blue }", &area),
            vec!["vlink"]
        );
        // The state reaches the ancestors too: the inner link matches
        // `a:link a` only if the outer one is unvisited as well.
        let nested = LINK_BODY.replace(
            r#"<p class="k">one</p>"#,
            r##"<p><a href="#x"><span><a href="#y">in</a></span></a></p>"##,
        );
        assert_eq!(
            link_attrs_left(b"p > a:link, a:link a { color: blue }", &nested),
            vec!["vlink"]
        );
        // An element with `href` that no specification we know makes a link
        // is asked too, and its state is not known.
        let odd = LINK_BODY_A.replace(r#"<p id="x">"#, r##"<p id="x" href="#y">"##);
        assert_eq!(
            link_attrs_left(b"a:link, p:link { color: blue }", &odd),
            vec!["link", "vlink"]
        );
        assert_eq!(
            link_attrs_left(b"a:link, p { color: blue }", &odd),
            vec!["vlink"]
        );
        assert_eq!(
            link_attrs_left(b"a:link, p:not(:link) { color: blue }", &odd),
            vec!["link", "vlink"]
        );
        let odd_a = odd.replace(r#"vlink="purple""#, r#"vlink="purple" alink="red""#);
        assert_eq!(
            link_attrs_left(b"a:active, p:active { color: blue }", &odd_a),
            vec!["link", "vlink", "alink"]
        );
    }

    /// Since epubveri 0.49.0 `alink` is `htm.obsolete_attribute` too, so the
    /// proposal reaches it: with no link (case 2), and with CSS that colours
    /// the link in every active state (case 4), it goes with the other two
    /// and no finding is left. With CSS that colours only the active states,
    /// `alink` alone goes.
    #[test]
    fn link_colors_alink_is_dropped_through_the_detector() {
        let with_alink =
            |body: &str| body.replace(r#"vlink="purple""#, r#"vlink="purple" alink="red""#);
        let reported = |ws: &Workspace| -> Vec<String> {
            let mut v: Vec<String> = ws
                .detect()
                .unwrap()
                .messages
                .into_iter()
                .filter(|m| m.rule == CLEAR)
                .filter_map(|m| m.params.first().cloned())
                .collect();
            v.sort();
            v
        };

        let mut ws = br_book(b"p { margin: 0 }", "", &with_alink(LINK_BODY), &[]);
        assert_eq!(reported(&ws), ["alink", "link", "vlink"]);
        link_fix(&ws).expect("proposed").apply(&mut ws);
        assert!(!ws.get_text("c.xhtml").unwrap().contains("link="));
        assert!(reported(&ws).is_empty());

        let css: &[u8] = b"a:link, a:visited, a:active { color: blue }";
        let mut ws = br_book(css, "", &with_alink(LINK_BODY_A), &[]);
        link_fix(&ws).expect("proposed").apply(&mut ws);
        assert!(!ws.get_text("c.xhtml").unwrap().contains("link="));
        assert!(reported(&ws).is_empty());

        // CSS that colours only the active states: `alink` alone goes, and
        // `link` and `vlink` stay reported.
        let mut ws = br_book(
            b"a:active { color: blue }",
            "",
            &with_alink(LINK_BODY_A),
            &[],
        );
        link_fix(&ws).expect("proposed").apply(&mut ws);
        let text = ws.get_text("c.xhtml").unwrap();
        assert!(
            text.contains(r#"<body lang="EN-US" link="blue" vlink="purple" class="calibre">"#),
            "{text}"
        );
        assert_eq!(reported(&ws), ["link", "vlink"]);
        // An unvisited link may be active, so `:not(:active)` decides nothing
        // in the `link` and `vlink` states, and the active states are left
        // uncoloured: all three stay and nothing is proposed.
        let css: &[u8] = b"a:link:not(:active), a:visited:not(:active) { color: blue }";
        let ws = br_book(css, "", &with_alink(LINK_BODY_A), &[]);
        assert!(link_fix(&ws).is_none());
    }

    /// Case 2 does not read the CSS: with no link, a sheet case 3 would
    /// decline on does not matter.
    #[test]
    fn link_colors_without_a_link_ignore_an_unreadable_sheet() {
        let ws = br_book(b"a { color: blue } \xff", "", LINK_BODY, &[]);
        assert!(!apply_link_fix(ws).contains("vlink="));
    }

    /// A defective document with two `<body>` elements, and a `link`
    /// reported on another element than `<body>`, are declined.
    #[test]
    fn link_colors_are_kept_off_the_one_reported_body() {
        let two = format!("{LINK_BODY}{}", LINK_BODY.replace("one", "two"));
        let ws = br_book(b"p { margin: 0 }", "", &two, &[]);
        assert!(link_fix(&ws).is_none(), "two bodies");

        let body = LINK_BODY.replace(r#"<p class="k">"#, r#"<p class="k" link="red">"#);
        let ws = br_book(b"p { margin: 0 }", "", &body, &[]);
        let mut report = ws.detect().unwrap();
        report.messages.retain(|m| {
            m.element_path
                .as_ref()
                .and_then(svg_reported_path)
                .is_some_and(|p| p.contains("/h:p["))
        });
        assert!(!report.messages.is_empty(), "the <p link> must be reported");
        assert!(body_link_colors(&report, &ws).is_empty());
    }

    /// Case 2 counts as a link anything outside `<head>` that carries `href`
    /// or `xlink:href`, and a `<script>` declines the document.
    #[test]
    fn link_colors_are_kept_where_the_document_may_have_a_link() {
        let svg = |a: &str| {
            LINK_BODY.replace(
                r#"<p class="k">one</p>"#,
                &format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="1" height="1">{a}</svg>"#
                ),
            )
        };
        for (body, why) in [
            (LINK_BODY_A.to_string(), "an <a href>"),
            (
                svg(r##"<a xlink:href="#x"><rect width="1" height="1"/></a>"##),
                "an SVG <a xlink:href>",
            ),
            (
                LINK_BODY.replace(
                    "</p>",
                    "</p><script type=\"text/javascript\">var x = 1;</script>",
                ),
                "a <script>",
            ),
        ] {
            let ws = br_book(b"p { margin: 0 }", "", &body, &[]);
            assert!(link_fix(&ws).is_none(), "{why}");
        }
        // The `<link>` in `<head>` carries `href` and is not a link (every
        // fixture has one), and neither is a `<base href>`.
        let ws = br_book(b"", r#"<base href="c.xhtml"/>"#, LINK_BODY, &[]);
        assert!(link_fix(&ws).is_some());
    }

    /// Case 1: a value the legacy colour rules reject is never applied, so
    /// it goes even where a link would take a colour. Whitespace only is not
    /// counted.
    #[test]
    fn a_link_colour_that_is_not_a_colour_is_dropped() {
        for value in ["", " Transparent\t"] {
            let body = LINK_BODY_A.replace(r#"link="blue""#, &format!(r#"link="{value}""#));
            let ws = br_book(b"p { margin: 0 }", "", &body, &[]);
            let text = apply_link_fix(ws);
            assert!(!text.contains(" link="), "{value:?}");
            assert!(text.contains(r#" vlink="purple""#), "{value:?}");
        }
        let body = LINK_BODY_A.replace(r#"link="blue""#, r#"link="  ""#);
        let ws = br_book(b"p { margin: 0 }", "", &body, &[]);
        assert!(link_fix(&ws).is_none());
    }

    /// Only the attributes epubveri reported go.
    #[test]
    fn link_colors_drop_only_the_reported_attribute() {
        let mut ws = br_book(b"p { margin: 0 }", "", LINK_BODY, &[]);
        let mut report = ws.detect().unwrap();
        report
            .messages
            .retain(|m| m.params.first().map(String::as_str) != Some("vlink"));
        let fix = body_link_colors(&report, &ws).into_iter().next().unwrap();
        fix.apply(&mut ws);
        let text = ws.get_text("c.xhtml").unwrap();
        assert!(!text.contains(" link=") && text.contains(r#" vlink="purple""#));
        report.messages.retain(|m| m.rule != CLEAR);
        assert!(body_link_colors(&report, &ws).is_empty());
    }

    /// The apply finds `<body>` by name: content moved inside it by an
    /// earlier fix does not stop it, and an attribute already gone is left
    /// alone.
    #[test]
    fn link_colors_survive_an_earlier_fix_inside_the_body() {
        let mut ws = br_book(b"p { margin: 0 }", "", LINK_BODY, &[]);
        let fix = link_fix(&ws).unwrap();
        let moved = ws.get_text("c.xhtml").unwrap().replace(
            r#"<p class="k">one</p>"#,
            r#"<div><p class="k">one</p></div>"#,
        );
        ws.set_text("c.xhtml", moved.clone());
        fix.apply(&mut ws);
        assert_eq!(
            ws.get_text("c.xhtml").unwrap(),
            moved.replace(r#" link="blue" vlink="purple""#, "")
        );

        let mut ws = br_book(b"p { margin: 0 }", "", LINK_BODY, &[]);
        let fix = link_fix(&ws).unwrap();
        let gone = ws
            .get_text("c.xhtml")
            .unwrap()
            .replace(r#" link="blue" vlink="purple""#, "");
        ws.set_text("c.xhtml", gone.clone());
        fix.apply(&mut ws);
        assert_eq!(ws.get_text("c.xhtml").unwrap(), gone);
    }

    // ---- fix.css_direction_ltr -------------------------------------

    /// An EPUB 3 book with one stylesheet. `body` is the chapter's whole body
    /// element, `spine_attr` goes on `<spine>`.
    /// An EPUB 2 book with one chapter linking `s.css`, as old calibre writes
    /// it. `head` goes after the `<link>`; `extra` adds files to the container.
    fn br_book(css: &[u8], head: &str, body: &str, extra: &[(&str, &[u8])]) -> Workspace {
        use std::io::Write;
        let chapter = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd">
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title><link rel="stylesheet" type="text/css" href="s.css"/>{head}</head>{body}</html>"#
        );
        let opf = r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">x</dc:identifier><dc:title>t</dc:title><dc:language>en</dc:language></metadata>
  <manifest><item href="c.xhtml" id="c" media-type="application/xhtml+xml"/><item href="s.css" id="s" media-type="text/css"/></manifest>
  <spine><itemref idref="c"/></spine>
</package>"#;
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            let opts = zip::write::SimpleFileOptions::default();
            let stored = opts.compression_method(zip::CompressionMethod::Stored);
            zip.start_file("mimetype", stored).unwrap();
            zip.write_all(b"application/epub+zip").unwrap();
            let mut files: Vec<(&str, &[u8])> = vec![
                (
                    "META-INF/container.xml",
                    br#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
                ),
                ("content.opf", opf.as_bytes()),
                ("c.xhtml", chapter.as_bytes()),
                ("s.css", css),
            ];
            files.extend_from_slice(extra);
            for (name, body) in files {
                zip.start_file(name, opts).unwrap();
                zip.write_all(body).unwrap();
            }
            zip.finish().unwrap();
        }
        Workspace::load(&buf).unwrap()
    }

    const BR_BODY: &str = r#"<body class="calibre"><div><p>one</p><br clear="all" class="calibre5" id="calibre_pb_0"/><p>two</p></div></body>"#;
    const CLEAR: Option<&str> = Some("htm.obsolete_attribute");

    /// The proposal for `ws`, after checking the fixture carries the finding.
    fn br_clear_fix(ws: &Workspace) -> Option<ProposedFix> {
        let report = ws.detect().unwrap();
        assert!(
            report
                .messages
                .iter()
                .any(|m| m.rule == CLEAR && m.params.first().map(String::as_str) == Some("clear")),
            "the fixture must carry the finding, or this test proves nothing"
        );
        br_clear_without_float(&report, ws).into_iter().next()
    }

    /// The Doitsu book's shape, through the real detector: the attribute and
    /// the space before it go, every other byte stays, the finding is gone.
    #[test]
    fn br_clear_is_dropped_where_nothing_floats() {
        let mut ws = br_book(
            b".calibre5 { display: block } .x { float: none }",
            "",
            BR_BODY,
            &[],
        );
        let before = ws.get_text("c.xhtml").unwrap();
        let fix = br_clear_fix(&ws).expect("proposed");
        assert_eq!(fix.tier, Tier::ConfirmNeeded);
        fix.apply(&mut ws);
        assert_eq!(
            ws.get_text("c.xhtml").unwrap(),
            before.replace(r#"<br clear="all" class"#, r#"<br class"#)
        );
        let after = ws.detect().unwrap();
        assert!(!after.messages.iter().any(|m| m.rule == CLEAR));
    }

    /// Each line is a way for something in the book to float, or a file the
    /// check would have to read and cannot.
    #[test]
    fn br_clear_is_kept_where_the_book_may_float() {
        let plain = b".calibre5 { display: block }" as &[u8];
        let body_with = |el: &str| BR_BODY.replace("<p>two</p>", el);
        let img = r#"<img src="i.png" alt=""/>"#;
        for (css, head, body, why) in [
            (
                b"p { float: left }" as &[u8],
                "",
                BR_BODY.to_string(),
                "float",
            ),
            (b"p { FLOAT: Left }", "", BR_BODY.to_string(), "upper case"),
            (
                b"p { fl\\6f at: left }",
                "",
                BR_BODY.to_string(),
                "escaped name",
            ),
            (
                b"p { float: none !important; float: right }",
                "",
                BR_BODY.to_string(),
                "a second float",
            ),
            (
                b"@media screen { p { float: left } }",
                "",
                BR_BODY.to_string(),
                "in @media",
            ),
            (
                b"@import url(other.css);",
                "",
                BR_BODY.to_string(),
                "@import",
            ),
            (
                b"p::before { content: \"\xff\" }",
                "",
                BR_BODY.to_string(),
                "lossy sheet",
            ),
            (
                plain,
                "<style>p { float: left }</style>",
                BR_BODY.to_string(),
                "<style>",
            ),
            (
                plain,
                "",
                body_with(r#"<p style="float: right">two</p>"#),
                "style=",
            ),
            (
                plain,
                "",
                body_with(&img.replace("<img", r#"<img align="left""#)),
                "align=left",
            ),
            (
                plain,
                "",
                body_with(r#"<table align=" RIGHT "><tr><td>x</td></tr></table>"#),
                "align=right",
            ),
            (
                plain,
                r#"<link rel="stylesheet" href="https://example.org/s.css"/>"#,
                BR_BODY.to_string(),
                "remote <link>",
            ),
            (
                plain,
                r#"<link rel="stylesheet" href="//example.org/s.css"/>"#,
                BR_BODY.to_string(),
                "network-path <link>",
            ),
        ] {
            let ws = br_book(css, head, &body, &[("i.png", b"")]);
            assert!(br_clear_fix(&ws).is_none(), "{why}");
        }
        // A sheet the chapter does not link still counts.
        let ws = br_book(
            plain,
            "",
            BR_BODY,
            &[("unlinked.css", b"p { float: left }")],
        );
        assert!(br_clear_fix(&ws).is_none(), "unlinked sheet");
        // A remote sheet named by a processing instruction, and a document
        // that does not parse, in files of their own.
        let pi: &[u8] = b"<?xml version=\"1.0\"?>\n<?xml-stylesheet href=\"https://example.org/s.css\" type=\"text/css\"?>\n<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>t</title></head><body/></html>";
        let ws = br_book(plain, "", BR_BODY, &[("d.xhtml", pi)]);
        assert!(br_clear_fix(&ws).is_none(), "remote xml-stylesheet");
        let ws = br_book(plain, "", BR_BODY, &[("bad.xhtml", b"<html><body>")]);
        assert!(
            br_clear_fix(&ws).is_none(),
            "a document that does not parse"
        );
    }

    /// What does not float is not a reason to decline.
    #[test]
    fn br_clear_ignores_what_cannot_float() {
        for (css, head, body) in [
            (b"p { float: none }" as &[u8], "", BR_BODY.to_string()),
            (b"p { FLOAT : NONE }", "", BR_BODY.to_string()),
            (
                b"p { text-align: left } .float { color: red }",
                "",
                BR_BODY.to_string(),
            ),
            (
                b"",
                "",
                BR_BODY.replace("<p>two</p>", r#"<p align="center">two</p>"#),
            ),
            (
                b"",
                r#"<link rel="stylesheet" href="other.css"/>"#,
                BR_BODY.to_string(),
            ),
        ] {
            let ws = br_book(css, head, &body, &[]);
            assert!(
                br_clear_fix(&ws).is_some(),
                "{}",
                String::from_utf8_lossy(css)
            );
        }
    }

    /// Only the reported `<br>`, and only a `<br>`: a stale finding or one on
    /// another element deletes nothing.
    #[test]
    fn br_clear_drops_only_the_reported_br() {
        let mut ws = br_book(
            b"",
            "",
            r#"<body><br clear="all"/><br clear="left"/><p>x</p></body>"#,
            &[],
        );
        let mut report = ws.detect().unwrap();
        // Keep only the finding on the second <br>, as if epubveri stopped
        // reporting the first.
        report.messages.retain(|m| {
            m.rule != CLEAR
                || m.element_path
                    .as_ref()
                    .is_some_and(|p| p.path.ends_with("/h:br[2]/@clear"))
        });
        let before = ws.get_text("c.xhtml").unwrap();
        let fix = br_clear_without_float(&report, &ws)
            .into_iter()
            .next()
            .unwrap();
        fix.apply(&mut ws);
        assert_eq!(
            ws.get_text("c.xhtml").unwrap(),
            before.replace(r#"<br clear="left"/>"#, "<br/>")
        );
        let p = r#"<html xmlns="http://www.w3.org/1999/xhtml"><body><p clear="all">x</p></body></html>"#;
        assert!(br_clears(p).unwrap().is_empty());
    }

    /// A fix applied first moves the `<br>` (here: wrapped in a `<div>`, as
    /// `fix.bare_text_in_body` does), so its path no longer matches. The
    /// ordinal still does. One more `<br clear>` than planned, and the
    /// document is left alone.
    #[test]
    fn br_clear_survives_an_earlier_fix_moving_the_br() {
        let body = r#"<body><p>a</p><br clear="all"/><p>b</p><br clear="all"/></body>"#;
        let mut ws = br_book(b"", "", body, &[]);
        let fix = br_clear_fix(&ws).unwrap();
        let moved = ws.get_text("c.xhtml").unwrap().replace(
            body,
            &format!("<body><div>{}</div></body>", &body[6..body.len() - 7]),
        );
        ws.set_text("c.xhtml", moved.clone());
        fix.apply(&mut ws);
        assert_eq!(
            ws.get_text("c.xhtml").unwrap(),
            moved.replace(r#" clear="all""#, "")
        );

        let mut ws = br_book(b"", "", body, &[]);
        let fix = br_clear_fix(&ws).unwrap();
        let grown = ws
            .get_text("c.xhtml")
            .unwrap()
            .replace("<p>a</p>", r#"<p>a</p><br clear="all"/>"#);
        ws.set_text("c.xhtml", grown.clone());
        fix.apply(&mut ws);
        assert_eq!(ws.get_text("c.xhtml").unwrap(), grown);
    }

    #[test]
    fn remote_href_is_a_scheme_or_a_network_path() {
        for h in [
            "https://a/s.css",
            "HTTP://a",
            "file:///x",
            "//a/s.css",
            " http://a ",
        ] {
            assert!(is_remote_href(h), "{h}");
        }
        for h in [
            "s.css",
            "../Styles/s.css",
            "a%3Ab.css",
            "../Styles/a:b.css",
            "a b:c",
            "1http://x",
            "/abs.css",
            "",
        ] {
            assert!(!is_remote_href(h), "{h}");
        }
        assert!(pseudo_attr_is_remote_href("href=\"https://a/s.css\""));
        assert!(!pseudo_attr_is_remote_href("href=\"s.css\""));
        assert!(!pseudo_attr_is_remote_href("type=\"text/css\""));
    }

    fn direction_book(css: &str, body: &str, spine_attr: &str) -> Workspace {
        let chapter = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title><link rel="stylesheet" type="text/css" href="s.css"/></head>{body}</html>"#
        );
        let opf = format!(
            r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">x</dc:identifier><dc:title>t</dc:title><dc:language>en</dc:language><meta property="dcterms:modified">2026-01-01T00:00:00Z</meta></metadata>
  <manifest><item href="c.xhtml" id="c" media-type="application/xhtml+xml"/><item href="s.css" id="s" media-type="text/css"/></manifest>
  <spine {spine_attr}><itemref idref="c"/></spine>
</package>"#
        );
        container(&[
            (
                "META-INF/container.xml",
                r#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
            ),
            ("content.opf", &opf),
            ("c.xhtml", &chapter),
            ("s.css", css),
        ])
    }

    fn direction_fix(ws: &mut Workspace) -> bool {
        let report = ws.detect().unwrap();
        assert!(
            report.messages.iter().any(|m| m.id == "CSS-001"),
            "the fixture must carry the finding, or this test proves nothing"
        );
        match css_direction_ltr(&report, ws).into_iter().next() {
            Some(fix) => {
                assert_eq!(fix.tier, Tier::ConfirmNeeded);
                fix.apply(ws);
                true
            }
            None => false,
        }
    }

    /// The shelf's shape, and where the declaration sits in its rule.
    #[test]
    fn direction_ltr_is_deleted_from_a_stylesheet() {
        for (css, want) in [
            (
                ".a { color: red; direction: ltr; margin: 0 }",
                ".a { color: red; margin: 0 }",
            ),
            (
                ".a {\n  direction: LTR;\n  margin: 0\n}",
                ".a {\n  margin: 0\n}",
            ),
            (".a { margin: 0; direction: ltr }", ".a { margin: 0; }"),
            (".a { direction: ltr !important; }", ".a { }"),
            (".a { direction : ltr ; margin: 0 }", ".a { margin: 0 }"),
            (
                "@media print { .a { direction: ltr; } }",
                "@media print { .a { } }",
            ),
        ] {
            let mut ws = direction_book(css, r#"<body dir="ltr"><p>x</p></body>"#, "");
            assert!(direction_fix(&mut ws), "{css}");
            assert_eq!(ws.get_text("s.css").unwrap(), want);
            assert!(
                !ws.detect()
                    .unwrap()
                    .messages
                    .iter()
                    .any(|m| m.id == "CSS-001"),
                "{css}"
            );
        }
    }

    /// Each line is a way for a book to set another direction.
    #[test]
    fn direction_ltr_is_kept_where_the_book_may_set_another_direction() {
        let ltr = ".a { direction: ltr; }";
        let plain = "<body><p>x</p></body>";
        for (css, body, spine) in [
            (ltr, r#"<body dir="rtl"><p>x</p></body>"#, ""),
            (ltr, r#"<body><p dir="RTL">x</p></body>"#, ""),
            (ltr, r#"<body><p dir="auto">x</p></body>"#, ""),
            (ltr, "<body><p><bdi>x</bdi></p></body>", ""),
            (ltr, r#"<body><p style="direction: rtl">x</p></body>"#, ""),
            (
                ltr,
                r#"<body><p style="unicode-bidi: plaintext">x</p></body>"#,
                "",
            ),
            (
                ltr,
                r#"<body><svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"><text direction="rtl">x</text></svg></body>"#,
                "",
            ),
            (
                ltr,
                r#"<body><svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"><text unicode-bidi="embed">x</text></svg></body>"#,
                "",
            ),
            (".a { direction: ltr; } .b { direction: rtl; }", plain, ""),
            (".a { direction: ltr; unicode-bidi: embed; }", plain, ""),
            (
                "@media print { .b { direction: rtl; } } .a { direction: ltr; }",
                plain,
                "",
            ),
            (ltr, plain, r#"page-progression-direction="rtl""#),
        ] {
            let mut ws = direction_book(css, body, spine);
            assert!(!direction_fix(&mut ws), "{css} / {body} / {spine}");
            assert_eq!(ws.get_text("s.css").unwrap(), css);
        }
    }

    /// A value other than exactly `ltr` is not this fixer's: nothing moves.
    #[test]
    fn a_value_other_than_ltr_is_declined() {
        for value in ["inherit", "l\\74r"] {
            let css = format!(".a {{ direction: {value}; }}");
            let mut ws = direction_book(&css, "<body><p>x</p></body>", "");
            assert!(!direction_fix(&mut ws), "{css}");
        }
        // Since epubveri 0.48.0 a value the parsed sheet drops draws no
        // CSS-001 (epubveri#144), so the fixer never sees it.
        let ws = direction_book(
            ".a { direction: ltr /* c */ ltr; }",
            "<body><p>x</p></body>",
            "",
        );
        let report = ws.detect().unwrap();
        assert!(!report.messages.iter().any(|m| m.id == "CSS-001"));
        assert!(css_direction_ltr(&report, &ws).is_empty());
    }

    /// A `<style>` in the book is checked and repaired like a stylesheet.
    #[test]
    fn inline_style_is_repaired_and_checked() {
        let mut ws = direction_book("p { margin: 0 }", "<body><p>x</p></body>", "");
        let chapter = ws.get_text("c.xhtml").unwrap().replace(
            "<title>t</title>",
            "<title>t</title><style>.a { direction: ltr; }</style>",
        );
        ws.set_text("c.xhtml", chapter.clone());
        assert!(direction_fix(&mut ws));
        assert!(
            ws.get_text("c.xhtml")
                .unwrap()
                .contains("<style>.a { }</style>")
        );

        let mut ws = direction_book(".a { direction: ltr; }", "<body><p>x</p></body>", "");
        let chapter = ws.get_text("c.xhtml").unwrap().replace(
            "<title>t</title>",
            "<title>t</title><style>.b { direction: rtl; }</style>",
        );
        ws.set_text("c.xhtml", chapter);
        assert!(!direction_fix(&mut ws));
    }

    /// A `style` attribute stays reported, and is not a reason to touch more.
    #[test]
    fn direction_ltr_in_a_style_attribute_is_left() {
        let mut ws = direction_book(
            "p { margin: 0 }",
            r#"<body><p style="direction: ltr">x</p></body>"#,
            "",
        );
        assert!(!direction_fix(&mut ws));
    }

    /// A stylesheet that does not decode losslessly cannot be read for this.
    #[test]
    fn an_unreadable_stylesheet_declines_direction() {
        use std::io::Write;
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            let opts = zip::write::SimpleFileOptions::default();
            for (name, body) in [
                ("mimetype", &b"application/epub+zip"[..]),
                ("s.css", b"p::before { content: \"\xff\" }"),
            ] {
                zip.start_file(name, opts).unwrap();
                zip.write_all(body).unwrap();
            }
            zip.finish().unwrap();
        }
        assert!(book_may_set_direction(&Workspace::load(&buf).unwrap()));
    }

    /// A file the check cannot read declines the book.
    #[test]
    fn an_unreadable_document_declines_direction() {
        let ws = direction_book(".a { direction: ltr; }", "<body><p>x</p></body>", "");
        let mut names: Vec<(String, String)> = ws
            .names()
            .filter(|n| n.as_str() != "mimetype")
            .map(|n| (n.clone(), ws.get_text(n).unwrap()))
            .collect();
        names.push(("broken.xhtml".to_string(), "<html><body>".to_string()));
        let files: Vec<(&str, &str)> = names
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        assert!(book_may_set_direction(&container(&files)));
        assert!(!book_may_set_direction(&ws));
    }

    // ---- fix.content_url_spaces ------------------------------------

    /// An EPUB 2 book whose chapter holds `body`, with an image whose container
    /// name has a space (`i/a b.png`, declared encoded in the manifest). Built
    /// for the real detector, which the fixer asks about the result.
    fn url_book(body: &str) -> Workspace {
        let chapter = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd">
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:xlink="http://www.w3.org/1999/xlink"><head><title>t</title></head><body><div>{body}</div></body></html>"#
        );
        container(&[
            (
                "META-INF/container.xml",
                r#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
            ),
            (
                "content.opf",
                r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">x</dc:identifier><dc:title>t</dc:title><dc:language>en</dc:language></metadata>
  <manifest><item href="c.xhtml" id="c" media-type="application/xhtml+xml"/><item href="i/a%20b.png" id="i" media-type="image/png"/></manifest>
  <spine><itemref idref="c"/></spine>
</package>"#,
            ),
            ("c.xhtml", &chapter),
            ("i/a b.png", "\u{89}PNG\r\n\u{1a}\n"),
        ])
    }

    /// The reported values under the rule.
    fn malformed_url_findings(ws: &Workspace) -> Vec<String> {
        ws.detect()
            .unwrap()
            .messages
            .iter()
            .filter(|m| m.rule == Some(MALFORMED_RELATIVE_URL_RULE))
            .filter_map(|m| m.params.first().cloned())
            .collect()
    }

    /// Applies the one proposal and returns the chapter, or `None` when the
    /// fixer declined. The fixture must carry the finding.
    fn url_spaces_fix(body: &str) -> Option<String> {
        let mut ws = url_book(body);
        assert!(
            !malformed_url_findings(&ws).is_empty(),
            "the fixture must carry the finding, or this test proves nothing"
        );
        let fix = content_url_spaces(&ws.detect().unwrap(), &ws)
            .into_iter()
            .next()?;
        assert_eq!(fix.tier, Tier::AutoSafe);
        assert_eq!(fix.addresses_id, "RSC-020");
        fix.apply(&mut ws);
        assert!(
            malformed_url_findings(&ws).is_empty(),
            "nothing left under the rule"
        );
        ws.get_text("c.xhtml")
    }

    /// The shelf's shapes: an `<img src>` and a cover's `<svg:image xlink:href>`.
    #[test]
    fn a_space_in_an_image_reference_is_encoded() {
        let out = url_spaces_fix(r#"<img alt="a b" src="i/a b.png"/>"#).expect("proposed");
        assert!(
            out.contains(r#"<img alt="a b" src="i/a%20b.png"/>"#),
            "{out}"
        );
        let out = url_spaces_fix(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"><image width="1" height="1" xlink:href="i/a b.png"/></svg>"#,
        )
        .expect("proposed");
        assert!(out.contains(r#"xlink:href="i/a%20b.png""#), "{out}");
    }

    /// The URL standard strips edge spaces, so only the interior one is ours.
    #[test]
    fn only_interior_spaces_are_encoded() {
        assert_eq!(encode_interior_spaces(" a b c "), " a%20b%20c ");
        assert_eq!(encode_interior_spaces("\ta b\n"), "\ta%20b\n");
        assert_eq!(encode_interior_spaces("  "), "  ");
        assert_eq!(encode_interior_spaces("ab"), "ab");
    }

    /// A backslash after the space: the message names only the space, the
    /// trial still reports the encoded URL, and the edit would fix nothing.
    #[test]
    fn a_url_with_a_second_defect_is_declined() {
        assert!(url_spaces_fix(r#"<img alt="x" src="i/a b\c.png"/>"#).is_none());
    }

    /// `alt` and `src` both hold the value: which one is the URL is a guess.
    #[test]
    fn two_attributes_with_the_value_decline() {
        assert!(url_spaces_fix(r#"<img alt="i/a b.png" src="i/a b.png"/>"#).is_none());
    }

    /// The space is a character reference in the file: rewriting the value
    /// would respell it, not only encode it.
    #[test]
    fn a_value_spelled_with_a_reference_declines() {
        assert!(url_spaces_fix(r#"<img alt="x" src="i/a&#32;b.png"/>"#).is_none());
    }

    // ---- fix.svg_attribute_case ------------------------------------

    /// An EPUB 2 book whose one chapter has `svg` inside its `<body>`. Built
    /// for the real detector: the fixer asks it about the result, so a test
    /// with a hand-made report would never reach that guard.
    fn svg_book(svg: &str) -> Workspace {
        let chapter = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd">
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:xlink="http://www.w3.org/1999/xlink"><head><title>t</title></head><body><div>{svg}</div></body></html>"#
        );
        container(&[
            (
                "META-INF/container.xml",
                r#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
            ),
            (
                "content.opf",
                r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">x</dc:identifier><dc:title>t</dc:title><dc:language>en</dc:language></metadata>
  <manifest><item href="c.xhtml" id="c" media-type="application/xhtml+xml"/></manifest>
  <spine><itemref idref="c"/></spine>
</package>"#,
            ),
            ("c.xhtml", &chapter),
        ])
    }

    /// The `(attribute path)` of every finding under the SVG attribute rule.
    fn svg_attribute_findings(ws: &Workspace) -> Vec<String> {
        ws.detect()
            .unwrap()
            .messages
            .iter()
            .filter(|m| m.rule == Some(SVG_ATTRIBUTE_RULE))
            .filter_map(|m| Some(m.element_path.as_ref()?.path.clone()))
            .collect()
    }

    /// The shelf's shape: `viewbox` and `preserveaspectratio` on a cover's
    /// `<svg>`. Both renamed, values kept, and the detector has nothing left
    /// to say under the rule.
    #[test]
    fn a_lowercased_viewbox_gets_its_case_back() {
        let mut ws = svg_book(
            r#"<svg xmlns="http://www.w3.org/2000/svg" height="100%" preserveaspectratio="xMidYMid meet" viewbox="0 0 10 20" width="100%"><rect width="1" height="1"/></svg>"#,
        );
        assert_eq!(
            svg_attribute_findings(&ws).len(),
            2,
            "the fixture must carry both findings, or this test proves nothing"
        );
        let fixes = svg_attribute_case(&ws.detect().unwrap(), &ws);
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes[0].tier, Tier::AutoSafe);
        assert_eq!(fixes[0].addresses_id, "RSC-005");
        fixes.into_iter().next().unwrap().apply(&mut ws);
        let out = ws.get_text("c.xhtml").unwrap();
        assert!(
            out.contains(r#"preserveAspectRatio="xMidYMid meet" viewBox="0 0 10 20""#),
            "got: {out}"
        );
        assert!(svg_attribute_findings(&ws).is_empty());
    }

    /// The restored name is itself not allowed on `<rect>`: the rename would
    /// change the file and fix nothing, so the detector's answer on a trial
    /// copy declines it. The `<svg>` in the same document is still renamed.
    #[test]
    fn a_rename_the_detector_would_still_reject_is_declined() {
        let mut ws = svg_book(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewbox="0 0 10 20"><rect viewbox="0 0 1 1" width="1" height="1"/></svg>"#,
        );
        let before = svg_attribute_findings(&ws);
        assert!(
            before.iter().any(|p| p.ends_with("svg:rect[1]/@viewbox")),
            "the fixture must report the <rect>'s attribute: {before:?}"
        );
        let fixes = svg_attribute_case(&ws.detect().unwrap(), &ws);
        assert_eq!(fixes.len(), 1);
        fixes.into_iter().next().unwrap().apply(&mut ws);
        let out = ws.get_text("c.xhtml").unwrap();
        assert!(
            out.contains(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="#),
            "got: {out}"
        );
        assert!(out.contains(r#"<rect viewbox="0 0 1 1""#), "got: {out}");
    }

    /// When the trial declines every rename, nothing is proposed at all.
    #[test]
    fn nothing_is_proposed_when_every_rename_would_still_be_rejected() {
        let ws = svg_book(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><rect viewbox="0 0 1 1" width="1" height="1"/></svg>"#,
        );
        assert_eq!(svg_attribute_findings(&ws).len(), 1);
        assert!(svg_attribute_case(&ws.detect().unwrap(), &ws).is_empty());
    }

    /// Two values for one attribute: which one is right is a choice.
    #[test]
    fn an_svg_that_already_has_the_camel_case_name_is_declined() {
        let ws = svg_book(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1" viewbox="0 0 10 20"/>"#,
        );
        assert_eq!(svg_attribute_findings(&ws).len(), 1);
        assert!(svg_attribute_case(&ws.detect().unwrap(), &ws).is_empty());
    }

    /// A prefixed attribute with the same local name is someone else's: only
    /// the unprefixed one the detector reported is renamed.
    #[test]
    fn a_namespaced_attribute_with_a_table_name_is_left_alone() {
        let mut ws = svg_book(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:x="urn:x" x:viewbox="keep" viewbox="0 0 10 20"/>"#,
        );
        let fixes = svg_attribute_case(&ws.detect().unwrap(), &ws);
        assert_eq!(fixes.len(), 1);
        fixes.into_iter().next().unwrap().apply(&mut ws);
        let out = ws.get_text("c.xhtml").unwrap();
        assert!(
            out.contains(r#"x:viewbox="keep" viewBox="0 0 10 20""#),
            "got: {out}"
        );
    }

    /// epubveri reports a prefixed SVG under the document's own prefix
    /// (`/…/s:svg[1]/@viewbox`); the fixer reads the prefix through the
    /// path's `namespaces`, not by its spelling.
    #[test]
    fn a_lowercased_attribute_on_a_prefixed_svg_gets_its_case_back() {
        let mut ws = svg_book(
            r#"<s:svg xmlns:s="http://www.w3.org/2000/svg" viewbox="0 0 10 20"><s:rect width="1" height="1"/></s:svg>"#,
        );
        assert!(
            svg_attribute_findings(&ws)
                .iter()
                .any(|p| p.ends_with("/s:svg[1]/@viewbox")),
            "the fixture must be reported under its own prefix"
        );
        let fixes = svg_attribute_case(&ws.detect().unwrap(), &ws);
        assert_eq!(fixes.len(), 1);
        fixes.into_iter().next().unwrap().apply(&mut ws);
        let out = ws.get_text("c.xhtml").unwrap();
        assert!(out.contains(r#"viewBox="0 0 10 20""#), "got: {out}");
        assert!(svg_attribute_findings(&ws).is_empty());
    }

    /// `alt` on `<image>` is not a case problem and has no single repair.
    #[test]
    fn an_attribute_outside_the_table_is_declined() {
        let ws = svg_book(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><image alt="cover" width="1" height="1" xlink:href="c.jpg"/></svg>"#,
        );
        assert_eq!(svg_attribute_findings(&ws).len(), 1);
        assert!(svg_attribute_case(&ws.detect().unwrap(), &ws).is_empty());
    }

    /// Nothing reported, nothing touched: the attribute may be there and still
    /// not be ours to change.
    #[test]
    fn an_unreported_lowercased_attribute_is_left_alone() {
        let ws = svg_book(r#"<svg xmlns="http://www.w3.org/2000/svg" viewbox="0 0 10 20"/>"#);
        assert!(svg_attribute_case(&Report::default(), &ws).is_empty());
    }

    /// The table is the standard's: 58 rows, every first column the lowercase
    /// of its second, and no two rows sharing either spelling.
    #[test]
    fn the_svg_case_table_is_one_to_one_and_only_restores_case() {
        let lowers: BTreeSet<&str> = SVG_ATTRIBUTE_CASE.iter().map(|(l, _)| *l).collect();
        let camels: BTreeSet<&str> = SVG_ATTRIBUTE_CASE.iter().map(|(_, c)| *c).collect();
        assert_eq!(lowers.len(), 58);
        assert_eq!(camels.len(), 58);
        for (l, c) in SVG_ATTRIBUTE_CASE {
            assert_eq!(c.to_ascii_lowercase(), l);
            assert_ne!(c, l);
        }
    }

    // ---- fix.svg_element_case --------------------------------------

    /// The element path of every finding under the SVG element rule.
    fn svg_element_findings(ws: &Workspace) -> Vec<String> {
        ws.detect()
            .unwrap()
            .messages
            .iter()
            .filter(|m| m.rule == Some(SVG_ELEMENT_RULE))
            .filter_map(|m| Some(m.element_path.as_ref()?.path.clone()))
            .collect()
    }

    /// Apply one element-case fix, asserting there is exactly one.
    fn apply_svg_element_case(ws: &mut Workspace) {
        let fixes = svg_element_case(&ws.detect().unwrap(), ws);
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes[0].tier, Tier::AutoSafe);
        fixes.into_iter().next().unwrap().apply(ws);
    }

    /// The common shape: a gradient, a clip path and a text path, each renamed
    /// in both tags, attributes and content untouched, and nothing left to
    /// report under the rule.
    #[test]
    fn lowercased_svg_elements_get_their_case_back() {
        let mut ws = svg_book(
            r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"><defs><lineargradient id="g" x2="1"><stop offset="0"/></lineargradient ></defs><clippath id="c"><rect width="1" height="1"/></clippath><path id="p" d="M0 0L1 1"/><text><textpath xlink:href="#p">lineargradient&nbsp;</textpath></text></svg>"##,
        );
        assert_eq!(
            svg_element_findings(&ws).len(),
            3,
            "the fixture must carry all three findings, or this test proves nothing"
        );
        assert_eq!(
            svg_element_case(&ws.detect().unwrap(), &ws)[0].addresses_id,
            "RSC-005"
        );
        apply_svg_element_case(&mut ws);
        let out = ws.get_text("c.xhtml").unwrap();
        assert!(
            out.contains(r##"<defs><linearGradient id="g" x2="1"><stop offset="0"/></linearGradient ></defs><clipPath id="c"><rect width="1" height="1"/></clipPath>"##),
            "got: {out}"
        );
        assert!(
            out.contains(
                r##"<text><textPath xlink:href="#p">lineargradient&nbsp;</textPath></text>"##
            ),
            "the text content is not a name, and the entity stays: {out}"
        );
        assert!(svg_element_findings(&ws).is_empty());
    }

    /// A prefix stays; only the local name changes, in both tags. A
    /// self-closing element has one tag to rename.
    #[test]
    fn a_prefixed_or_self_closing_svg_element_keeps_its_form() {
        let mut ws = svg_book(
            r##"<s:svg xmlns:s="http://www.w3.org/2000/svg"><s:defs><s:lineargradient id="g"><s:stop offset="0"/></s:lineargradient></s:defs><s:clippath id="c"/></s:svg>"##,
        );
        assert_eq!(svg_element_findings(&ws).len(), 2);
        apply_svg_element_case(&mut ws);
        let out = ws.get_text("c.xhtml").unwrap();
        assert!(
            out.contains(r##"<s:linearGradient id="g"><s:stop offset="0"/></s:linearGradient></s:defs><s:clipPath id="c"/>"##),
            "got: {out}"
        );
        assert!(svg_element_findings(&ws).is_empty());
    }

    /// Nested renames: each element is found again in the trial copy by its
    /// offset, so a renamed parent does not hide its renamed child.
    #[test]
    fn nested_lowercased_svg_elements_are_all_renamed() {
        let mut ws = svg_book(
            r##"<svg xmlns="http://www.w3.org/2000/svg"><filter id="f"><femerge><femergenode in="SourceGraphic"/></femerge></filter></svg>"##,
        );
        assert_eq!(svg_element_findings(&ws).len(), 2);
        apply_svg_element_case(&mut ws);
        let out = ws.get_text("c.xhtml").unwrap();
        assert!(
            out.contains(r##"<feMerge><feMergeNode in="SourceGraphic"/></feMerge>"##),
            "got: {out}"
        );
        assert!(svg_element_findings(&ws).is_empty());
    }

    /// The element fixer runs after the attribute fixer, so a lowercased
    /// element's lowercased attribute is renamed too: applying the whole plan
    /// in order clears both rules. In the other order the attribute fixer
    /// would look for `lineargradient[1]/@gradientunits` and find nothing.
    #[test]
    fn a_lowercased_element_and_its_lowercased_attribute_are_both_restored() {
        let mut ws = svg_book(
            r##"<svg xmlns="http://www.w3.org/2000/svg"><defs><lineargradient id="g" gradientunits="userSpaceOnUse"><stop offset="0"/></lineargradient></defs></svg>"##,
        );
        assert_eq!(svg_element_findings(&ws).len(), 1);
        assert_eq!(svg_attribute_findings(&ws).len(), 1);
        let plan = plan(&ws.detect().unwrap(), &ws, Goal::Valid);
        let ids: Vec<&str> = plan.iter().map(|f| f.fix_id).collect();
        let at = |id| ids.iter().position(|f| *f == id).unwrap();
        assert!(at("fix.svg_attribute_case") < at("fix.svg_element_case"));
        for fix in plan {
            fix.apply(&mut ws);
        }
        let out = ws.get_text("c.xhtml").unwrap();
        assert!(
            out.contains(r##"<linearGradient id="g" gradientUnits="userSpaceOnUse">"##),
            "got: {out}"
        );
        assert!(svg_element_findings(&ws).is_empty());
        assert!(svg_attribute_findings(&ws).is_empty());
    }

    /// `feDropShadow` is SVG 2; EPUB 2's SVG 1.1 does not know it either way,
    /// so the detector still reports the restored name and the rename is
    /// declined. The gradient in the same document is still renamed.
    #[test]
    fn an_element_rename_the_detector_would_still_reject_is_declined() {
        let mut ws = svg_book(
            r##"<svg xmlns="http://www.w3.org/2000/svg"><defs><lineargradient id="g"/></defs><filter id="f"><fedropshadow dx="1"/></filter></svg>"##,
        );
        assert_eq!(svg_element_findings(&ws).len(), 2);
        apply_svg_element_case(&mut ws);
        let out = ws.get_text("c.xhtml").unwrap();
        assert!(out.contains("<linearGradient "), "got: {out}");
        assert!(out.contains("<fedropshadow "), "got: {out}");
    }

    /// A restored name is a known element, so the content model applies to it:
    /// `textPath` straight under `<svg>` is misplaced, a keyless finding that
    /// did not exist before. `repair()` would undo the rename, so it is not
    /// proposed.
    #[test]
    fn an_element_rename_that_raises_another_finding_is_declined() {
        let ws =
            svg_book(r##"<svg xmlns="http://www.w3.org/2000/svg"><textpath>a</textpath></svg>"##);
        assert_eq!(svg_element_findings(&ws).len(), 1);
        assert!(svg_element_case(&ws.detect().unwrap(), &ws).is_empty());
    }

    /// The rule fires on a real typo too, and a typo has no one spelling.
    #[test]
    fn an_svg_element_outside_the_table_is_declined() {
        let ws = svg_book(
            r##"<svg xmlns="http://www.w3.org/2000/svg"><rectt width="1" height="1"/></svg>"##,
        );
        assert_eq!(svg_element_findings(&ws).len(), 1);
        assert!(svg_element_case(&ws.detect().unwrap(), &ws).is_empty());
    }

    /// Only the element a finding names is renamed: with one of two findings
    /// taken out of the report, the other element stays as it is.
    #[test]
    fn only_the_reported_svg_element_is_renamed() {
        let mut ws = svg_book(
            r##"<svg xmlns="http://www.w3.org/2000/svg"><clippath id="a"/><clippath id="b"/></svg>"##,
        );
        let mut report = ws.detect().unwrap();
        let before = report.messages.len();
        report.messages.retain(|m| {
            m.element_path
                .as_ref()
                .is_none_or(|p| !p.path.ends_with("svg:clippath[2]"))
        });
        assert_eq!(report.messages.len(), before - 1);
        let fixes = svg_element_case(&report, &ws);
        assert_eq!(fixes.len(), 1);
        fixes.into_iter().next().unwrap().apply(&mut ws);
        let out = ws.get_text("c.xhtml").unwrap();
        assert!(
            out.contains(r##"<clipPath id="a"/><clippath id="b"/>"##),
            "got: {out}"
        );
    }

    /// Nothing reported, nothing touched.
    #[test]
    fn an_unreported_lowercased_element_is_left_alone() {
        let ws = svg_book(r##"<svg xmlns="http://www.w3.org/2000/svg"><clippath id="c"/></svg>"##);
        assert!(svg_element_case(&Report::default(), &ws).is_empty());
    }

    /// The table is the standard's: 37 rows, every first column the lowercase
    /// of its second, and no two rows sharing either spelling.
    #[test]
    fn the_svg_element_case_table_is_one_to_one_and_only_restores_case() {
        let lowers: BTreeSet<&str> = SVG_ELEMENT_CASE.iter().map(|(l, _)| *l).collect();
        let camels: BTreeSet<&str> = SVG_ELEMENT_CASE.iter().map(|(_, c)| *c).collect();
        assert_eq!(lowers.len(), 37);
        assert_eq!(camels.len(), 37);
        for (l, c) in SVG_ELEMENT_CASE {
            assert_eq!(c.to_ascii_lowercase(), l);
            assert_ne!(c, l);
        }
    }

    /// The tag-name locator: start and end tag, a prefix, whitespace before
    /// the end tag's `>`, a self-closing tag, and a start tag naming another
    /// element.
    #[test]
    fn tag_local_name_ranges_finds_both_tags() {
        let t = "<a:clippath id='x'>y</a:clippath >";
        assert_eq!(
            tag_local_name_ranges(t, 0..t.len(), "clippath"),
            Some(vec![3..11, 24..32])
        );
        let t = "<clippath/>";
        assert_eq!(
            tag_local_name_ranges(t, 0..t.len(), "clippath"),
            Some(vec![Range { start: 1, end: 9 }])
        );
        let t = "<clippathx>y</clippathx>";
        assert_eq!(tag_local_name_ranges(t, 0..t.len(), "clippath"), None);
    }

    // ---- fix.empty_title / fix.missing_title: the three sources ----------

    /// An EPUB 2 book whose package title is `dc_title` (no `<dc:title>` when
    /// `None`), whose one chapter has `<head>{head}</head>` and `body`, and whose
    /// NCX names the chapter `label` (no entry for it when `None`).
    fn title_book(
        dc_title: Option<&str>,
        head: &str,
        body: &str,
        label: Option<&str>,
    ) -> Workspace {
        title_book_v("2.0", dc_title, head, body, label)
    }

    /// [`title_book`] with the package `version` given: the detector reports an
    /// empty `<title>` on EPUB 3 only.
    fn title_book_v(
        version: &str,
        dc_title: Option<&str>,
        head: &str,
        body: &str,
        label: Option<&str>,
    ) -> Workspace {
        let dc = dc_title.map_or(String::new(), |t| format!("<dc:title>{t}</dc:title>"));
        let opf = format!(
            r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="{version}" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">x</dc:identifier>{dc}<dc:language>en</dc:language></metadata>
  <manifest><item href="toc.ncx" id="ncx" media-type="application/x-dtbncx+xml"/><item href="c.xhtml" id="c" media-type="application/xhtml+xml"/><item href="d.xhtml" id="d" media-type="application/xhtml+xml"/></manifest>
  <spine toc="ncx"><itemref idref="c"/><itemref idref="d"/></spine>
</package>"#
        );
        let (src, text) = match label {
            Some(l) => ("c.xhtml", l),
            None => ("d.xhtml", "Other"),
        };
        let ncx = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1"><head><meta name="dtb:uid" content="x"/></head><docTitle><text>t</text></docTitle>
<navMap><navPoint id="p1" playOrder="1"><navLabel><text>{text}</text></navLabel><content src="{src}"/></navPoint></navMap></ncx>"#
        );
        let chapter = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head>{head}</head><body>{body}</body></html>"#
        );
        let other = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Other</title></head><body><p>y</p></body></html>"#;
        container(&[
            (
                "META-INF/container.xml",
                r#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
            ),
            ("content.opf", &opf),
            ("toc.ncx", &ncx),
            ("c.xhtml", &chapter),
            ("d.xhtml", other),
        ])
    }

    /// Apply the one proposal `fixer` makes and return the chapter's text.
    fn titled(
        mut ws: Workspace,
        fixer: fn(&Report, &Workspace) -> Vec<ProposedFix>,
    ) -> (String, String) {
        let fixes = fixer(&ws.detect().unwrap(), &ws);
        assert_eq!(fixes.len(), 1, "expected exactly one proposal");
        assert_eq!(fixes[0].tier, Tier::ConfirmNeeded);
        let note = fixes[0].preview[0].note.clone();
        fixes.into_iter().next().unwrap().apply(&mut ws);
        (ws.get_text("c.xhtml").unwrap(), note)
    }

    #[test]
    fn an_empty_title_with_no_toc_entry_or_heading_takes_the_books_title() {
        let ws = title_book_v(
            "3.0",
            Some("The  Book"),
            "<title></title>",
            "<p>x</p>",
            None,
        );
        let (out, note) = titled(ws, empty_titles);
        assert!(out.contains("<title>The Book</title>"), "got: {out}");
        assert!(note.contains("the book's title"), "got: {note}");
    }

    #[test]
    fn an_empty_title_prefers_a_heading_to_the_books_title() {
        let ws = title_book_v(
            "3.0",
            Some("The Book"),
            "<title></title>",
            "<h1>Two</h1>",
            None,
        );
        let (out, _) = titled(ws, empty_titles);
        assert!(out.contains("<title>Two</title>"), "got: {out}");
    }

    #[test]
    fn an_empty_title_prefers_the_toc_label_to_the_books_title() {
        let ws = title_book_v(
            "3.0",
            Some("The Book"),
            "<title></title>",
            "<p>x</p>",
            Some("One"),
        );
        let (out, _) = titled(ws, empty_titles);
        assert!(out.contains("<title>One</title>"), "got: {out}");
    }

    #[test]
    fn an_empty_title_with_no_source_at_all_is_declined() {
        let ws = title_book_v("3.0", None, "<title></title>", "<p>x</p>", None);
        let report = ws.detect().unwrap();
        assert!(
            report
                .messages
                .iter()
                .any(|m| m.rule == Some("opf.content_document.empty_title")),
            "the fixture must carry the finding"
        );
        assert!(empty_titles(&report, &ws).is_empty());
    }

    #[test]
    fn the_books_title_skips_an_empty_dc_title() {
        let ws = title_book(
            Some("</dc:title><dc:title>  Second\n Title "),
            "<title></title>",
            "<p>x</p>",
            None,
        );
        assert_eq!(book_title(&ws).as_deref(), Some("Second Title"));
    }

    /// Extension metadata in another namespace may also be called `title`;
    /// only `dc:title` is the book's title.
    #[test]
    fn the_books_title_is_dc_title_not_another_title() {
        let ws = title_book(
            Some(r#"Real</dc:title><x:title xmlns:x="urn:x">Wrong</x:title><dc:title>Also"#),
            "<title></title>",
            "<p>x</p>",
            None,
        );
        assert_eq!(book_title(&ws).as_deref(), Some("Real"));
        let ws = title_book(
            Some(r#"</dc:title><x:title xmlns:x="urn:x">Wrong</x:title><dc:title>Real"#),
            "<title></title>",
            "<p>x</p>",
            None,
        );
        assert_eq!(book_title(&ws).as_deref(), Some("Real"));
    }

    /// The `["head", "title"]` findings the detector makes on the chapter.
    fn missing_title_findings(ws: &Workspace) -> usize {
        ws.detect()
            .unwrap()
            .messages
            .iter()
            .filter(|m| m.location.as_deref() == Some("c.xhtml") && m.params == ["head", "title"])
            .count()
    }

    /// The shelf's shape: a `<head>` of `<meta>`s and no `<title>`. One goes in
    /// first, and the detector has nothing left to say about it.
    #[test]
    fn a_head_with_no_title_gets_one_from_the_books_title() {
        let book = || {
            title_book(
                Some("A &amp; B"),
                r#"<meta name="Generator" content="x"/>"#,
                "<p>x</p>",
                None,
            )
        };
        assert_eq!(
            missing_title_findings(&book()),
            1,
            "the fixture must carry the finding"
        );
        let (out, note) = titled(book(), missing_titles);
        assert!(
            out.contains(
                r#"<head><title>A &amp; B</title><meta name="Generator" content="x"/></head>"#
            ),
            "got: {out}"
        );
        assert!(note.contains("the book's title"), "got: {note}");
        let mut ws = book();
        missing_titles(&ws.detect().unwrap(), &ws)
            .into_iter()
            .next()
            .unwrap()
            .apply(&mut ws);
        assert_eq!(missing_title_findings(&ws), 0);
    }

    #[test]
    fn a_head_with_no_title_prefers_the_toc_label() {
        let ws = title_book(
            Some("Book"),
            r#"<meta name="a" content="b"/>"#,
            "<h1>H</h1>",
            Some("One"),
        );
        let (out, _) = titled(ws, missing_titles);
        assert!(out.contains("<head><title>One</title>"), "got: {out}");
    }

    #[test]
    fn a_head_with_no_title_and_no_source_is_declined() {
        let ws = title_book(None, r#"<meta name="a" content="b"/>"#, "<p>x</p>", None);
        assert_eq!(missing_title_findings(&ws), 1);
        assert!(missing_titles(&ws.detect().unwrap(), &ws).is_empty());
    }

    /// EPUB 3 reports the same absence as the warning `RSC-017`; the same
    /// repair answers it, and the proposal says which finding it addresses.
    #[test]
    fn an_epub3_head_with_no_title_is_answered_too() {
        let book = || {
            title_book_v(
                "3.0",
                Some("Book"),
                r#"<meta name="a" content="b"/>"#,
                "<p>x</p>",
                None,
            )
        };
        let ws = book();
        let fixes = missing_titles(&ws.detect().unwrap(), &ws);
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes[0].addresses_id, "RSC-017");
        assert_eq!(
            fixes[0].addresses_rule,
            Some("opf.content_document.head_missing_title")
        );
        let (out, _) = titled(book(), missing_titles);
        assert!(out.contains("<head><title>Book</title>"), "got: {out}");
    }

    /// A stale finding: the `<head>` it names already has a `<title>`.
    #[test]
    fn a_head_that_already_has_a_title_is_left_alone() {
        let bare = title_book(
            Some("Book"),
            r#"<meta name="a" content="b"/>"#,
            "<p>x</p>",
            None,
        );
        let report = bare.detect().unwrap();
        let ws = title_book(Some("Book"), "<title>T</title>", "<p>x</p>", None);
        assert!(missing_titles(&report, &ws).is_empty());
    }

    /// Another incomplete `<head>` is not this finding.
    #[test]
    fn a_head_finding_naming_more_than_title_is_declined() {
        let ws = title_book(
            Some("Book"),
            r#"<meta name="a" content="b"/>"#,
            "<p>x</p>",
            None,
        );
        let mut report = ws.detect().unwrap();
        for m in &mut report.messages {
            if m.params == ["head", "title"] {
                m.params.push("base".to_string());
            }
        }
        assert!(missing_titles(&report, &ws).is_empty());
    }

    #[test]
    fn a_self_closing_head_is_declined() {
        let ws = title_book(Some("Book"), "", "<p>x</p>", None);
        let mut text = ws.get_text("c.xhtml").unwrap();
        text = text.replace("<head></head>", "<head/>");
        let mut ws = ws;
        ws.set_text("c.xhtml", text);
        assert_eq!(
            missing_title_findings(&ws),
            1,
            "the fixture must carry the finding"
        );
        assert!(missing_titles(&ws.detect().unwrap(), &ws).is_empty());
    }

    #[test]
    fn a_title_goes_after_a_start_tag_whose_attribute_holds_a_gt() {
        let doc = r#"<html xmlns="http://www.w3.org/1999/xhtml"><head profile="a>b"><meta name="a" content="b"/></head><body/></html>"#;
        let edit = plan_title_insert(doc, "T").unwrap();
        assert_eq!(
            apply_edits(doc, vec![edit]),
            r#"<html xmlns="http://www.w3.org/1999/xhtml"><head profile="a>b"><title>T</title><meta name="a" content="b"/></head><body/></html>"#
        );
    }

    // ---- fix.ncx_navpoint_id ------------------------------------------

    /// An EPUB 2 book with two chapters and an NCX whose `<navMap>` holds
    /// `nav_map`, for the real detector.
    fn navpoint_book(nav_map: &str) -> Workspace {
        let ncx = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">
  <head><meta name="dtb:uid" content="x"/></head>
  <docTitle><text>t</text></docTitle>
  <navMap>{nav_map}</navMap>
</ncx>"#
        );
        let chapter = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title></head><body><p>x</p></body></html>"#;
        container(&[
            (
                "META-INF/container.xml",
                r#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
            ),
            (
                "content.opf",
                r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">x</dc:identifier><dc:title>t</dc:title><dc:language>en</dc:language></metadata>
  <manifest><item href="toc.ncx" id="ncx" media-type="application/x-dtbncx+xml"/><item href="a.xhtml" id="a" media-type="application/xhtml+xml"/><item href="b.xhtml" id="b" media-type="application/xhtml+xml"/></manifest>
  <spine toc="ncx"><itemref idref="a"/><itemref idref="b"/></spine>
</package>"#,
            ),
            ("toc.ncx", &ncx),
            ("a.xhtml", chapter),
            ("b.xhtml", chapter),
        ])
    }

    fn np(attrs: &str, label: &str, src: &str, inner: &str) -> String {
        format!(
            r#"<navPoint{attrs}><navLabel><text>{label}</text></navLabel><content src="{src}"/>{inner}</navPoint>"#
        )
    }

    /// The `params` of every NCX schema finding the detector makes on the book.
    fn ncx_schema_findings(ws: &Workspace) -> Vec<Vec<String>> {
        ws.detect()
            .unwrap()
            .messages
            .iter()
            .filter(|m| m.rule == Some("ncx.schema_violation"))
            .map(|m| m.params.clone())
            .collect()
    }

    /// The shelf's shape, with one nested `navPoint`: each gets an id, nothing
    /// else moves, and the detector has no NCX schema finding left.
    #[test]
    fn a_navpoint_with_no_id_gets_one() {
        let map = np(
            r#" playOrder="1""#,
            "A",
            "a.xhtml",
            &np(r#" playOrder="2""#, "B", "b.xhtml", ""),
        );
        let mut ws = navpoint_book(&map);
        assert_eq!(
            ncx_schema_findings(&ws).len(),
            2,
            "the fixture must carry both findings, or this test proves nothing"
        );
        let fixes = ncx_navpoint_ids(&ws.detect().unwrap(), &ws);
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes[0].tier, Tier::ConfirmNeeded);
        fixes.into_iter().next().unwrap().apply(&mut ws);
        let out = ws.get_text("toc.ncx").unwrap();
        let want = np(
            r#" id="navPoint-1" playOrder="1""#,
            "A",
            "a.xhtml",
            &np(r#" id="navPoint-2" playOrder="2""#, "B", "b.xhtml", ""),
        );
        assert!(out.contains(&want), "got: {out}");
        assert!(ncx_schema_findings(&ws).is_empty());
    }

    /// The value we would mint is already taken: it is made unique instead.
    #[test]
    fn a_new_navpoint_id_avoids_an_existing_one() {
        let map = format!(
            "{}{}",
            np(r#" playOrder="1""#, "A", "a.xhtml", ""),
            np(r#" id="navPoint-1" playOrder="2""#, "B", "b.xhtml", ""),
        );
        let mut ws = navpoint_book(&map);
        let fixes = ncx_navpoint_ids(&ws.detect().unwrap(), &ws);
        fixes.into_iter().next().unwrap().apply(&mut ws);
        let out = ws.get_text("toc.ncx").unwrap();
        assert!(
            out.contains(r#"<navPoint id="navPoint-1-2" playOrder="1">"#),
            "got: {out}"
        );
        assert!(ncx_schema_findings(&ws).is_empty());
    }

    /// A finding that also names another missing attribute is a different
    /// defect: declined.
    #[test]
    fn a_navpoint_missing_more_than_id_is_declined() {
        let ws = navpoint_book(&np(r#" playOrder="1""#, "A", "a.xhtml", ""));
        let mut report = ws.detect().unwrap();
        let mut seen = 0;
        for m in &mut report.messages {
            if m.rule == Some("ncx.schema_violation") {
                m.params.push("class".to_string());
                seen += 1;
            }
        }
        assert_eq!(seen, 1, "the fixture must carry the finding");
        assert!(ncx_navpoint_ids(&report, &ws).is_empty());
    }

    /// A stale finding: the element it names already has an id.
    #[test]
    fn a_navpoint_that_already_has_an_id_is_left_alone() {
        let bare = navpoint_book(&np(r#" playOrder="1""#, "A", "a.xhtml", ""));
        let report = bare.detect().unwrap();
        let ws = navpoint_book(&np(r#" id="p1" playOrder="1""#, "A", "a.xhtml", ""));
        assert!(ncx_navpoint_ids(&report, &ws).is_empty());
    }

    /// Reported on one element, missing on two: only the reported one moves.
    #[test]
    fn only_the_reported_navpoint_gets_an_id() {
        let map = format!(
            "{}{}",
            np(r#" playOrder="1""#, "A", "a.xhtml", ""),
            np(r#" playOrder="2""#, "B", "b.xhtml", ""),
        );
        let mut ws = navpoint_book(&map);
        let mut report = ws.detect().unwrap();
        report.messages.retain(|m| {
            m.rule != Some("ncx.schema_violation")
                || m.element_path
                    .as_ref()
                    .is_some_and(|n| n.path.ends_with("navPoint[2]"))
        });
        let fixes = ncx_navpoint_ids(&report, &ws);
        fixes.into_iter().next().unwrap().apply(&mut ws);
        let out = ws.get_text("toc.ncx").unwrap();
        assert!(
            out.contains(r#"<navPoint playOrder="1">"#)
                && out.contains(r#"<navPoint id="navPoint-2" playOrder="2">"#),
            "got: {out}"
        );
    }

    /// epubveri keeps an authored prefix in the path, so an NCX-shaped file
    /// whose `ncx:` prefix is bound to another namespace yields the same path
    /// string. It is not an NCX element, so it is left alone.
    #[test]
    fn an_ncx_prefix_bound_to_another_namespace_is_left_alone() {
        let report = navpoint_book(&np(r#" playOrder="1""#, "A", "a.xhtml", ""))
            .detect()
            .unwrap();
        let mut ws = navpoint_book("");
        ws.set_text(
            "toc.ncx",
            r#"<ncx:ncx xmlns:ncx="urn:x"><ncx:navMap><ncx:navPoint playOrder="1"/></ncx:navMap></ncx:ncx>"#
                .to_string(),
        );
        assert!(ncx_navpoint_ids(&report, &ws).is_empty());
    }

    /// Nothing reported, nothing touched.
    #[test]
    fn an_unreported_navpoint_without_id_is_left_alone() {
        let ws = navpoint_book(&np(r#" playOrder="1""#, "A", "a.xhtml", ""));
        assert!(ncx_navpoint_ids(&Report::default(), &ws).is_empty());
    }

    // ---- fix.missing_script -------------------------------------------

    /// An EPUB 3 book whose chapter `c.xhtml` has `head_extra` in its `<head>`
    /// and `body` in its body, declared with `props` (if any), plus `extra`
    /// entries, for the real detector.
    fn script_book(
        props: Option<&str>,
        head_extra: &str,
        body: &str,
        extra: &[(&str, &str)],
    ) -> Workspace {
        let props = props
            .map(|p| format!(r#" properties="{p}""#))
            .unwrap_or_default();
        let opf = format!(
            r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">x</dc:identifier><dc:title>t</dc:title><dc:language>en</dc:language><meta property="dcterms:modified">2026-01-01T00:00:00Z</meta></metadata>
  <manifest><item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/><item href="c.xhtml" id="c" media-type="application/xhtml+xml"{props}/>{items}</manifest>
  <spine><itemref idref="c"/></spine>
</package>"#,
            items = extra
                .iter()
                .filter(|(n, _)| n.ends_with(".xhtml"))
                .map(|(n, _)| format!(
                    r#"<item href="{n}" id="x-{}" media-type="application/xhtml+xml"/>"#,
                    n.len()
                ))
                .collect::<String>()
        );
        let chapter = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title>
  {head_extra}
</head><body>{body}</body></html>"#
        );
        let mut files = vec![
            (
                "META-INF/container.xml",
                r#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
            ),
            ("content.opf", opf.as_str()),
            (
                "nav.xhtml",
                r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>n</title></head><body><nav epub:type="toc"><ol><li><a href="c.xhtml">c</a></li></ol></nav></body></html>"#,
            ),
            ("c.xhtml", chapter.as_str()),
        ];
        files.extend_from_slice(extra);
        container(&files)
    }

    const DEAD_SCRIPT: &str = r#"<script type="text/javascript" src="js/kobo.js"></script>"#;

    fn opf_item_c(ws: &Workspace) -> String {
        let opf = ws.get_text("content.opf").unwrap();
        let at = opf.find(r#"<item href="c.xhtml""#).unwrap();
        opf[at..at + opf[at..].find("/>").unwrap() + 2].to_string()
    }

    /// The shelf's shape, run through `repair()` with every fix approved:
    /// `fix.content_properties` declares `scripted` for the dead script, this
    /// fixer deletes the script and takes the token back out, and the book
    /// validates.
    #[test]
    fn a_dead_script_is_deleted_and_scripted_goes_with_it() {
        let mut ws = script_book(None, DEAD_SCRIPT, "<p>x</p>", &[]);
        let r0 = ws.detect().unwrap();
        assert!(
            r0.messages
                .iter()
                .any(|m| m.rule == Some(MISSING_RESOURCE_RULE))
        );
        assert!(
            r0.messages
                .iter()
                .any(|m| m.rule == Some("opf.content_document.property_used_undeclared")),
            "the fixture must carry the shelf's OPF-014 too"
        );
        let fixes = missing_scripts(&r0, &ws);
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes[0].tier, Tier::ConfirmNeeded);
        let r = crate::repair(
            &mut ws,
            crate::Goal::Valid,
            crate::Policy::AskEach,
            &mut crate::tests::ApproveAll,
        )
        .unwrap();
        assert!(r.fixes.iter().all(|f| f.outcome == crate::Outcome::Applied));
        assert!(!ws.get_text("c.xhtml").unwrap().contains("<script"));
        assert_eq!(
            opf_item_c(&ws),
            r#"<item href="c.xhtml" id="c" media-type="application/xhtml+xml"/>"#
        );
        let left: Vec<_> = ws
            .detect()
            .unwrap()
            .messages
            .into_iter()
            .map(|m| m.id)
            .collect();
        assert_eq!(left, [] as [&str; 0]);
    }

    /// A book that declares `scripted` beside another token keeps the other.
    #[test]
    fn a_declared_scripted_token_is_removed_and_the_others_kept() {
        let mut ws = script_book(Some("scripted svg"), DEAD_SCRIPT, "<p>x</p>", &[]);
        let fixes = missing_scripts(&ws.detect().unwrap(), &ws);
        assert_eq!(fixes.len(), 1);
        fixes.into_iter().next().unwrap().apply(&mut ws);
        assert!(
            opf_item_c(&ws).contains(r#"properties="svg""#),
            "{}",
            opf_item_c(&ws)
        );
    }

    /// Another script in the document still needs `scripted`: the dead one
    /// goes, the token stays. The detector says so, on a copy.
    #[test]
    fn scripted_stays_when_another_script_needs_it() {
        let mut ws = script_book(
            Some("scripted"),
            &format!("{DEAD_SCRIPT}<script>var a = 1;</script>"),
            "<p>x</p>",
            &[],
        );
        let fixes = missing_scripts(&ws.detect().unwrap(), &ws);
        assert_eq!(fixes.len(), 1);
        fixes.into_iter().next().unwrap().apply(&mut ws);
        let out = ws.get_text("c.xhtml").unwrap();
        assert!(
            !out.contains("kobo.js") && out.contains("var a = 1;"),
            "{out}"
        );
        assert!(opf_item_c(&ws).contains(r#"properties="scripted""#));
    }

    /// Code inside the element as well as a dead `src`: deleting it drops code.
    #[test]
    fn a_dead_script_with_inline_code_is_declined() {
        let ws = script_book(
            Some("scripted"),
            r#"<script src="js/kobo.js">var a = 1;</script>"#,
            "<p>x</p>",
            &[],
        );
        let r = ws.detect().unwrap();
        assert!(
            r.messages
                .iter()
                .any(|m| m.rule == Some(MISSING_RESOURCE_RULE))
        );
        assert!(missing_scripts(&r, &ws).is_empty());
    }

    /// The file is in the book under another path: the reference is stale, not
    /// dead, and repointing it is another fixer's.
    #[test]
    fn a_script_whose_file_is_elsewhere_in_the_book_is_declined() {
        let ws = script_book(
            Some("scripted"),
            DEAD_SCRIPT,
            "<p>x</p>",
            &[("Misc/kobo.js", "var k;")],
        );
        let r = ws.detect().unwrap();
        assert!(
            r.messages
                .iter()
                .any(|m| m.rule == Some(MISSING_RESOURCE_RULE))
        );
        assert!(missing_scripts(&r, &ws).is_empty());
    }

    /// Another document links to the script's `id`: deleting it would leave
    /// that link dangling, and the trial copy shows the rise.
    #[test]
    fn a_dead_script_another_document_links_to_is_declined() {
        let ws = script_book(
            Some("scripted"),
            r#"<script id="s" src="js/kobo.js"></script>"#,
            "<p>x</p>",
            &[(
                "d.xhtml",
                r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>d</title></head><body><p><a href="c.xhtml#s">s</a></p></body></html>"#,
            )],
        );
        let r = ws.detect().unwrap();
        assert!(
            r.messages
                .iter()
                .any(|m| m.rule == Some(MISSING_RESOURCE_RULE))
        );
        assert!(missing_scripts(&r, &ws).is_empty());
    }

    /// Only the reported script goes: a remote one beside it is not dead, and
    /// no finding names it.
    #[test]
    fn an_unreported_script_beside_a_dead_one_is_kept() {
        let mut ws = script_book(
            Some("scripted remote-resources"),
            &format!(r#"{DEAD_SCRIPT}<script src="https://example.com/a.js"></script>"#),
            "<p>x</p>",
            &[],
        );
        let fixes = missing_scripts(&ws.detect().unwrap(), &ws);
        assert_eq!(fixes.len(), 1);
        fixes.into_iter().next().unwrap().apply(&mut ws);
        let out = ws.get_text("c.xhtml").unwrap();
        assert!(
            !out.contains("kobo.js") && out.contains("example.com/a.js"),
            "{out}"
        );
    }

    /// No `scripted` token to remove means no edit at all, so the package is
    /// never rewritten for nothing.
    #[test]
    fn no_property_edit_when_the_token_is_absent() {
        let ws = script_book(Some("svg"), "", "<p>x</p>", &[]);
        let opf = ws.get_text("content.opf").unwrap();
        assert!(drop_property_edit(&ws, "content.opf", &opf, "c.xhtml", "scripted").is_none());
        assert!(drop_property_edit(&ws, "content.opf", &opf, "c.xhtml", "svg").is_some());
    }

    /// The rule covers every reference; an `<img>` is not a script.
    #[test]
    fn a_missing_image_is_not_a_dead_script() {
        let ws = script_book(None, "", r#"<p><img src="js/kobo.js" alt=""/></p>"#, &[]);
        let r = ws.detect().unwrap();
        assert!(
            r.messages
                .iter()
                .any(|m| m.rule == Some(MISSING_RESOURCE_RULE))
        );
        assert!(missing_scripts(&r, &ws).is_empty());
    }

    // ---- fix.html_media_type ------------------------------------------

    /// A book of `version` whose one chapter `c.html` is declared `mt` and holds
    /// `chapter`, for the real detector. An EPUB 3 book also gets a nav.
    fn html_mt_book(version: &str, mt: &str, chapter: &str) -> Workspace {
        let (nav_item, modified) = if version.starts_with('3') {
            (
                r#"<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>"#,
                r#"<meta property="dcterms:modified">2026-01-01T00:00:00Z</meta>"#,
            )
        } else {
            ("", "")
        };
        let opf = format!(
            r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="{version}" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">x</dc:identifier><dc:title>t</dc:title><dc:language>en</dc:language>{modified}</metadata>
  <manifest>{nav_item}<item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/><item href="c.html" id="c" media-type="{mt}"/></manifest>
  <spine toc="ncx"><itemref idref="c"/></spine>
</package>"#
        );
        container(&[
            (
                "META-INF/container.xml",
                r#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
            ),
            ("content.opf", &opf),
            (
                "toc.ncx",
                r#"<?xml version="1.0"?><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1"><head><meta name="dtb:uid" content="x"/></head><docTitle><text>t</text></docTitle><navMap><navPoint id="n1" playOrder="1"><navLabel><text>c</text></navLabel><content src="c.html"/></navPoint></navMap></ncx>"#,
            ),
            (
                "nav.xhtml",
                r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>n</title></head><body><nav epub:type="toc"><ol><li><a href="c.html">c</a></li></ol></nav></body></html>"#,
            ),
            ("c.html", chapter),
        ])
    }

    const XHTML_CHAPTER: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title></head><body><p>x</p></body></html>"#;

    fn count_id(ws: &Workspace, id: &str) -> usize {
        ws.detect()
            .unwrap()
            .messages
            .iter()
            .filter(|m| m.id == id)
            .count()
    }

    /// The EPUB 3 shape epublift's upgrade leaves: the spine item is declared
    /// `text/html`, the detector reports `OPF-043` at the itemref, and the one
    /// edit is the declaration.
    #[test]
    fn an_epub3_xhtml_file_declared_text_html_is_relabelled() {
        let mut ws = html_mt_book("3.0", "text/html", XHTML_CHAPTER);
        assert_eq!(
            count_id(&ws, "OPF-043"),
            1,
            "the fixture must carry the finding"
        );
        let fixes = html_media_type(&ws.detect().unwrap(), &ws);
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes[0].addresses_id, "OPF-043");
        assert_eq!(fixes[0].tier, Tier::ConfirmNeeded);
        let before = ws.get_text("content.opf").unwrap();
        fixes.into_iter().next().unwrap().apply(&mut ws);
        assert_eq!(
            ws.get_text("content.opf").unwrap(),
            before.replace(
                r#"id="c" media-type="text/html""#,
                r#"id="c" media-type="application/xhtml+xml""#
            )
        );
        assert_eq!(ws.get_text("c.html").unwrap(), XHTML_CHAPTER);
        assert_eq!(count_id(&ws, "OPF-043"), 0);
    }

    /// The EPUB 2 shape on the shelf: `OPF-035` at the manifest item.
    #[test]
    fn an_epub2_xhtml_file_declared_text_html_is_relabelled() {
        let mut ws = html_mt_book("2.0", "text/html", XHTML_CHAPTER);
        assert_eq!(
            count_id(&ws, "OPF-035"),
            1,
            "the fixture must carry the finding"
        );
        // The proposal names the finding's rule and its severity, a warning.
        let fixes = html_media_type(&ws.detect().unwrap(), &ws);
        assert_eq!(
            fixes[0].addresses_rule,
            Some("opf.manifest_item.text_html_media_type")
        );
        assert_eq!(fixes[0].addresses_severity, Severity::Warning);

        let fixes = html_media_type(&ws.detect().unwrap(), &ws);
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes[0].addresses_id, "OPF-035");
        fixes.into_iter().next().unwrap().apply(&mut ws);
        assert!(
            ws.get_text("content.opf")
                .unwrap()
                .contains(r#"id="c" media-type="application/xhtml+xml""#)
        );
        assert_eq!(count_id(&ws, "OPF-035"), 0);
    }

    /// The declaration is compared as epubveri compares it, XML whitespace
    /// trimmed: `" text/html "` draws the finding, so it is ours to relabel.
    #[test]
    fn a_text_html_declaration_with_surrounding_space_is_relabelled() {
        let ws = html_mt_book("2.0", " text/html ", XHTML_CHAPTER);
        assert_eq!(
            count_id(&ws, "OPF-035"),
            1,
            "the fixture must carry the finding"
        );
        assert_eq!(html_media_type(&ws.detect().unwrap(), &ws).len(), 1);
    }

    /// An XHTML 1.1 chapter using `&nbsp;` is XHTML: the DTD-entity step reads it.
    #[test]
    fn an_xhtml11_file_with_dtd_entities_is_xhtml() {
        let chapter = r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd">
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title></head><body><p>a&nbsp;b</p></body></html>"#;
        let ws = html_mt_book("2.0", "text/html", chapter);
        assert_eq!(html_media_type(&ws.detect().unwrap(), &ws).len(), 1);
    }

    /// Real HTML is not relabelled: an XML parser could not read it, and the
    /// warning would become a fatal. EPUB 2 reports `OPF-035` whatever the
    /// file holds, so the finding is there to decline.
    #[test]
    fn a_text_html_file_that_is_not_xml_is_declined() {
        let ws = html_mt_book("2.0", "text/html", "<html><body><p>x<br></body></html>");
        assert_eq!(
            count_id(&ws, "OPF-035"),
            1,
            "the fixture must carry the finding"
        );
        assert!(html_media_type(&ws.detect().unwrap(), &ws).is_empty());
    }

    /// Well-formed XML whose root is not XHTML `html` is not XHTML either.
    #[test]
    fn a_text_html_file_outside_the_xhtml_namespace_is_declined() {
        let ws = html_mt_book("2.0", "text/html", "<html><body><p>x</p></body></html>");
        assert_eq!(
            count_id(&ws, "OPF-035"),
            1,
            "the fixture must carry the finding"
        );
        assert!(html_media_type(&ws.detect().unwrap(), &ws).is_empty());
    }

    /// An XHTML-namespace root that is not `html` is a fragment, not a document.
    #[test]
    fn a_text_html_file_whose_root_is_not_html_is_declined() {
        let ws = html_mt_book(
            "2.0",
            "text/html",
            r#"<div xmlns="http://www.w3.org/1999/xhtml"><p>x</p></div>"#,
        );
        assert_eq!(
            count_id(&ws, "OPF-035"),
            1,
            "the fixture must carry the finding"
        );
        assert!(html_media_type(&ws.detect().unwrap(), &ws).is_empty());
    }

    /// `OPF-043` is raised for any non-content type in the spine; an image is
    /// not ours, even when the bytes happen to be XHTML.
    #[test]
    fn opf_043_on_an_item_not_declared_text_html_is_declined() {
        let ws = html_mt_book("3.0", "image/png", XHTML_CHAPTER);
        assert_eq!(
            count_id(&ws, "OPF-043"),
            1,
            "the fixture must carry the finding"
        );
        assert!(html_media_type(&ws.detect().unwrap(), &ws).is_empty());
    }

    /// Two manifest items with the one id: which the itemref means is not ours.
    #[test]
    fn a_text_html_item_whose_id_is_not_unique_is_declined() {
        let mut ws = html_mt_book("3.0", "text/html", XHTML_CHAPTER);
        let opf = ws.get_text("content.opf").unwrap().replace(
            "</manifest>",
            r#"<item href="d.html" id="c" media-type="text/html"/></manifest>"#,
        );
        ws.set_text("content.opf", opf);
        ws.set_text("d.html", XHTML_CHAPTER.to_string());
        let report = ws.detect().unwrap();
        assert!(report.messages.iter().any(|m| m.id == "OPF-043"));
        assert!(html_media_type(&report, &ws).is_empty());
    }

    /// The position names the element: a finding whose position is not an
    /// element of the kind it describes is declined, never re-anchored.
    #[test]
    fn a_finding_whose_position_names_another_element_is_declined() {
        let ws = html_mt_book("3.0", "text/html", XHTML_CHAPTER);
        let mut report = ws.detect().unwrap();
        let opf = ws.get_text("content.opf").unwrap();
        let doc = parse_xml(&opf).unwrap();
        // The `<item>` for the same file: right file, wrong element for OPF-043.
        let item = doc
            .descendants()
            .find(|n| n.tag_name().name() == "item" && n.attr_no_ns("id") == Some("c"))
            .unwrap();
        let at = doc.text_pos_at(item.range().start);
        let m = report
            .messages
            .iter_mut()
            .find(|m| m.id == "OPF-043")
            .unwrap();
        m.position = Some(epubveri::report::Position {
            line: at.row,
            column: at.col,
        });
        assert!(html_media_type(&report, &ws).is_empty());
    }

    // ---- fix.image_media_type -----------------------------------------

    /// A 1×1 greyscale PNG, whole enough that epubveri reads its dimensions.
    const PNG_1X1: [u8; 67] = [
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x00, 0x00, 0x00, 0x00, 0x3a,
        0x7e, 0x9b, 0x55, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x60,
        0x00, 0x00, 0x00, 0x02, 0x00, 0x01, 0x48, 0xaf, 0xa4, 0x71, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];

    /// [`html_mt_book`]'s valid book plus `images/a.<ext>`, holding `bytes` and
    /// declared `declared`, under `items` manifest entries.
    fn image_book(
        version: &str,
        declared: &str,
        ext: &str,
        bytes: &[u8],
        items: usize,
    ) -> Workspace {
        let mut ws = html_mt_book(version, "application/xhtml+xml", XHTML_CHAPTER);
        let opf = ws.get_text("content.opf").unwrap();
        let item: String = (0..items)
            .map(|i| {
                format!(r#"<item id="img{i}" href="images/a.{ext}" media-type="{declared}"/>"#)
            })
            .collect();
        ws.set_text(
            "content.opf",
            opf.replace("</manifest>", &format!("{item}</manifest>")),
        );
        ws.set_bytes(&format!("images/a.{ext}"), bytes.to_vec());
        ws
    }

    /// Sapiens on the shelf: `kolektif.jpg` holds a PNG and is declared
    /// `image/jpeg`. The declaration moves; the name keeps its extension.
    #[test]
    fn a_png_declared_jpeg_is_declared_png() {
        for version in ["2.0", "3.0"] {
            let mut ws = image_book(version, "image/jpeg", "jpg", &PNG_1X1, 1);
            assert_eq!(count_id(&ws, "OPF-029"), 1, "the fixture must carry it");
            let fixes = image_media_type(&ws.detect().unwrap(), &ws);
            assert_eq!(fixes.len(), 1, "{version}");
            assert_eq!(fixes[0].tier, Tier::ConfirmNeeded);
            fixes.into_iter().next().unwrap().apply(&mut ws);
            let opf = ws.get_text("content.opf").unwrap();
            assert!(
                opf.contains(r#"href="images/a.jpg" media-type="image/png""#),
                "{opf}"
            );
            assert_eq!(count_id(&ws, "OPF-029"), 0, "{version}");
            assert!(ws.names().any(|n| n == "images/a.jpg"));
        }
    }

    /// With a `.png` name the detector goes on to read the dimensions once the
    /// declaration agrees; a whole PNG has them, and nothing new is reported.
    #[test]
    fn a_relabelled_image_draws_no_new_finding() {
        let mut ws = image_book("3.0", "image/gif", "png", &PNG_1X1, 1);
        let before = ws.detect().unwrap().messages.len();
        let fixes = image_media_type(&ws.detect().unwrap(), &ws);
        fixes.into_iter().next().unwrap().apply(&mut ws);
        assert_eq!(ws.detect().unwrap().messages.len(), before - 1);
    }

    /// A TIFF or a WebP behind a core declaration needs converting.
    #[test]
    fn a_file_of_a_type_not_core_in_both_versions_declines() {
        let tiff = [b"II\x2a\x00".as_slice(), &[0u8; 64]].concat();
        let webp = [b"RIFF\x00\x00\x00\x00WEBP".as_slice(), &[0u8; 64]].concat();
        for (bytes, actual) in [(tiff, "image/tiff"), (webp, "image/webp")] {
            let ws = image_book("3.0", "image/png", "png", &bytes, 1);
            let report = ws.detect().unwrap();
            assert!(
                report
                    .messages
                    .iter()
                    .any(|m| m.rule == Some(DECLARED_MEDIA_TYPE_MISMATCH)
                        && m.params.get(1).map(String::as_str) == Some(actual)),
                "the fixture must carry {actual}"
            );
            assert!(image_media_type(&report, &ws).is_empty(), "{actual}");
        }
    }

    fn mismatch(path: &str, declared: &str, actual: &str) -> epubveri::report::Message {
        epubveri::report::Message {
            location: Some(path.to_string()),
            params: vec![declared.to_string(), actual.to_string()],
            ..fixture("OPF-029", DECLARED_MEDIA_TYPE_MISMATCH)
        }
    }

    fn report_of(messages: Vec<epubveri::report::Message>) -> Report {
        Report {
            messages,
            ..Default::default()
        }
    }

    /// A foreign declaration may carry a fallback chain written for it.
    #[test]
    fn a_declaration_that_is_not_core_raster_declines() {
        let ws = image_book("3.0", "image/bmp", "jpg", &PNG_1X1, 1);
        let r = report_of(vec![mismatch("images/a.jpg", "image/bmp", "image/png")]);
        assert!(image_media_type(&r, &ws).is_empty());
        let ws = image_book("3.0", "image/webp", "jpg", &PNG_1X1, 1);
        let r = report_of(vec![mismatch("images/a.jpg", "image/webp", "image/png")]);
        assert_eq!(
            image_media_type(&r, &ws).len(),
            1,
            "WebP is core as a declaration"
        );
    }

    #[test]
    fn two_items_for_one_image_decline() {
        let ws = image_book("3.0", "image/jpeg", "jpg", &PNG_1X1, 2);
        let r = report_of(vec![mismatch("images/a.jpg", "image/jpeg", "image/png")]);
        assert!(image_media_type(&r, &ws).is_empty());
    }

    /// The item no longer declares what the finding says it does.
    #[test]
    fn a_stale_finding_declines() {
        let ws = image_book("3.0", "image/gif", "jpg", &PNG_1X1, 1);
        let r = report_of(vec![mismatch("images/a.jpg", "image/jpeg", "image/png")]);
        assert!(image_media_type(&r, &ws).is_empty());
    }

    /// The finding names the container path; the item names it relative to
    /// the package document, percent-encoded.
    #[test]
    fn the_item_is_found_by_resolving_its_href() {
        let ws = container(&[
            (
                "META-INF/container.xml",
                r#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
            ),
            (
                "OEBPS/content.opf",
                r#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0"><manifest><item id="i" href="Images/a%20b.jpg" media-type="image/jpeg"/></manifest></package>"#,
            ),
        ]);
        let r = report_of(vec![mismatch(
            "OEBPS/Images/a b.jpg",
            "image/jpeg",
            "image/png",
        )]);
        assert_eq!(image_media_type(&r, &ws).len(), 1);
    }

    /// The same `[declared, actual]` shape under another rule is not ours.
    #[test]
    fn only_the_mismatch_rule_is_read() {
        let ws = image_book("3.0", "image/jpeg", "jpg", &PNG_1X1, 1);
        let m = epubveri::report::Message {
            rule: Some("opf.manifest_item.non_preferred_media_type"),
            ..mismatch("images/a.jpg", "image/jpeg", "image/png")
        };
        assert!(image_media_type(&report_of(vec![m]), &ws).is_empty());
    }

    #[test]
    fn a_finding_without_both_params_declines() {
        let ws = image_book("3.0", "image/jpeg", "jpg", &PNG_1X1, 1);
        let mut m = mismatch("images/a.jpg", "image/jpeg", "image/png");
        m.params.pop();
        assert!(image_media_type(&report_of(vec![m]), &ws).is_empty());
    }

    // ---- fix.nested_list_in_list -------------------------------------

    /// A valid book of `version` whose chapter has `head` extra in its head
    /// and `body` as its body, plus `css` as `s.css` when given.
    fn list_book(version: &str, head: &str, body: &str, css: Option<&str>) -> Workspace {
        let chapter = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title>{head}</head><body>{body}</body></html>"#
        );
        let mut ws = html_mt_book(version, "application/xhtml+xml", &chapter);
        if let Some(css) = css {
            ws.set_bytes("s.css", css.as_bytes().to_vec());
        }
        ws
    }

    /// The body after the one proposal is applied, or `None` if there was none.
    fn nested_moved(mut ws: Workspace) -> Option<String> {
        let mut fixes = nested_lists_in_lists(&ws.detect().unwrap(), &ws);
        assert!(fixes.len() <= 1);
        let fix = fixes.pop()?;
        assert_eq!(fix.tier, Tier::ConfirmNeeded);
        fix.apply(&mut ws);
        assert!(
            !ws.detect()
                .unwrap()
                .messages
                .iter()
                .any(|m| is_schema_violation(
                    m,
                    "opf.content_document.schema_violation",
                    ViolationKind::ElementNotAllowed
                )),
            "every misplaced list is nested"
        );
        let text = ws.get_text("c.html").unwrap();
        let body = &text[text.find("<body>").unwrap() + 6..text.find("</body>").unwrap()];
        Some(body.to_string())
    }

    const TOC: &str = r#"<ul><li><a href="c.html">A</a></li><ul><li>B</li></ul><li>C</li></ul>"#;

    /// [`TOC`] with the misplaced list last, so `li:last-child` moves too.
    const TOC_LAST: &str =
        r#"<ul><li><a href="c.html">A</a></li><li>C</li><ul><li>B</li></ul></ul>"#;

    /// The converter's table of contents, epublift's shape on 7 shelf books.
    #[test]
    fn a_list_after_an_item_nests_into_it() {
        for version in ["2.0", "3.0"] {
            assert_eq!(
                nested_moved(list_book(version, "", TOC, None)).as_deref(),
                Some(r#"<ul><li><a href="c.html">A</a><ul><li>B</li></ul></li><li>C</li></ul>"#),
                "{version}"
            );
        }
    }

    #[test]
    fn a_run_of_lists_goes_into_the_one_item_before_it() {
        let body = "<ol><li>A</li>\n<ul><li>B</li></ul>\n<ol><li>C</li></ol>\n<li>D</li></ol>";
        assert_eq!(
            nested_moved(list_book("3.0", "", body, None)).as_deref(),
            Some("<ol><li>A\n<ul><li>B</li></ul>\n<ol><li>C</li></ol></li>\n<li>D</li></ol>")
        );
    }

    /// One shelf book nests them three deep (`ul[3]/ul[1]/ul[1]`).
    #[test]
    fn misplaced_lists_inside_misplaced_lists_all_nest() {
        let body = "<ul><li>A</li><ul><li>B</li><ul><li>C</li></ul></ul></ul>";
        assert_eq!(
            nested_moved(list_book("3.0", "", body, None)).as_deref(),
            Some("<ul><li>A<ul><li>B<ul><li>C</li></ul></li></ul></li></ul>")
        );
    }

    #[test]
    fn a_list_with_no_item_before_it_declines() {
        for body in [
            "<ul><ul><li>B</li></ul><li>C</li></ul>",
            "<ul><li>A</li>x<ul><li>B</li></ul></ul>",
            "<ul><li>A</li><!-- c --><ul><li>B</li></ul></ul>",
            "<ul><li>A</li><p>x</p><ul><li>B</li></ul></ul>",
            "<ul><li/><ul><li>B</li></ul></ul>",
            "<p><ul><li>B</li></ul></p>",
            "<p><li>A</li><ul><li>B</li></ul></p>",
            r#"<ul><x:li xmlns:x="urn:x">A</x:li><ul><li>B</li></ul></ul>"#,
            r#"<ul><li>A</li><ul xmlns="http://www.w3.org/2000/svg"><li>B</li></ul></ul>"#,
        ] {
            assert_eq!(
                nested_moved(list_book("3.0", "", body, None)),
                None,
                "{body}"
            );
        }
    }

    /// A selector that matches the same elements either way leaves the move.
    #[test]
    fn css_the_move_cannot_change_leaves_it() {
        let css = "ul ul { margin: 0 } li { color: red } .x::before { content: 'x' } \
                   @media print { ol li { margin: 0 } } li:first-child {} [";
        assert!(nested_moved(list_book("3.0", "", TOC, Some(css))).is_some());
        // An item holding only text is not `:empty`, before or after.
        let body = "<ul><li>A</li><ul><li>B</li></ul></ul>";
        assert!(nested_moved(list_book("3.0", "", body, Some("li:empty {}"))).is_some());
    }

    /// Each of these matches some element of its body differently once the
    /// list moves (`:link` and `:hover` answer `Unknown`, which declines).
    #[test]
    fn css_that_tells_the_positions_apart_declines() {
        for (css, body) in [
            ("li > ul { margin: 0 }", TOC),
            ("ul > ul { margin: 0 }", TOC),
            ("li ul { margin: 0 }", TOC),
            ("li:nth-child(3) { color: red }", TOC),
            ("li + li { color: red }", TOC),
            ("ul + li { color: red }", TOC),
            ("li:last-child { color: red }", TOC_LAST),
            ("li:last-child::after { content: '' }", TOC_LAST),
            (
                "li:empty { color: red }",
                "<ul><li></li><ul><li>B</li></ul></ul>",
            ),
            ("@media screen { li > ul { margin: 0 } }", TOC),
            ("a:hover { color: red }", TOC),
            ("a:link { color: red }", TOC),
            (
                "@namespace h url(http://www.w3.org/1999/xhtml); h|li > h|ul {}",
                TOC,
            ),
            ("p { a { color: red } }", TOC),
        ] {
            assert!(
                nested_moved(list_book("3.0", "", body, None)).is_some(),
                "{body}"
            );
            assert_eq!(
                nested_moved(list_book("3.0", "", body, Some(css))),
                None,
                "{css}"
            );
        }
    }

    /// calibre writes `@namespace h "http://www.w3.org/1999/xhtml";` atop its
    /// sheets. The rule declares a prefix, so it is read, not declined.
    #[test]
    fn a_namespace_rule_is_read() {
        for css in [
            "@namespace h url(http://www.w3.org/1999/xhtml); .calibre { margin: 0 }",
            "@namespace h \"http://www.w3.org/1999/xhtml\"; h|p { margin: 0 }",
            // Unprefixed type selectors then match only SVG elements.
            "@namespace url(http://www.w3.org/2000/svg); li > ul { margin: 0 }",
            // A browser drops a list using a prefix the sheet never declares,
            // and one written after a style rule is out of place.
            "x|q, li > ul { margin: 0 }",
            "p {} @namespace x url(http://www.w3.org/1999/xhtml); x|li > x|ul {}",
        ] {
            assert!(
                nested_moved(list_book("3.0", "", TOC, Some(css))).is_some(),
                "{css}"
            );
        }
    }

    #[test]
    fn an_inline_style_is_read_too() {
        let style = "<style type=\"text/css\">li > ul { margin: 0 }</style>";
        assert_eq!(nested_moved(list_book("3.0", style, TOC, None)), None);
    }

    #[test]
    fn a_stylesheet_that_does_not_decode_declines() {
        let mut ws = list_book("3.0", "", TOC, None);
        ws.set_bytes(
            "s.css",
            b"@charset \"utf-8\"; p { content: '\xff' }".to_vec(),
        );
        assert_eq!(nested_moved(ws), None);
    }

    // ---- fix.wbr_epub2 -----------------------------------------------

    /// The body after the one proposal of `report` is applied, or `None` if
    /// there was none. Every `<wbr>` it deletes is cleared in the detector.
    fn wbr_deleted_by(mut ws: Workspace, report: &Report) -> Option<String> {
        let mut fixes = wbr_in_epub2(report, &ws);
        assert!(fixes.len() <= 1);
        let fix = fixes.pop()?;
        assert_eq!(fix.tier, Tier::ConfirmNeeded);
        let before = ws
            .detect()
            .unwrap()
            .messages
            .iter()
            .filter(|m| m.params.first().map(String::as_str) == Some("wbr"))
            .count();
        let n: usize = fix.title.split(' ').nth(1).unwrap().parse().unwrap();
        fix.apply(&mut ws);
        let after = ws
            .detect()
            .unwrap()
            .messages
            .iter()
            .filter(|m| m.params.first().map(String::as_str) == Some("wbr"))
            .count();
        assert_eq!(after, before - n, "each deleted <wbr> clears its finding");
        let text = ws
            .get_text("c.html")
            .or_else(|| ws.get_text("c.xhtml"))
            .unwrap();
        let open = text.find("<body").unwrap();
        let start = open + text[open..].find('>').unwrap() + 1;
        Some(text[start..text.find("</body>").unwrap()].to_string())
    }

    fn wbr_deleted(ws: Workspace) -> Option<String> {
        let report = ws.detect().unwrap();
        wbr_deleted_by(ws, &report)
    }

    /// JSWolf's shape (374799 #69) and the other spellings and places of an
    /// empty `<wbr>`: each goes, and nothing around it moves.
    #[test]
    fn a_wbr_in_epub2_is_deleted() {
        for (body, want) in [
            (
                "<p>www.example.<wbr/>com/very<wbr/>long</p>",
                "<p>www.example.com/verylong</p>",
            ),
            ("<p>a<wbr />b</p>", "<p>ab</p>"),
            ("<p>a<wbr></wbr>b</p>", "<p>ab</p>"),
            ("<p>a <wbr/> b</p>", "<p>a  b</p>"),
            ("<p>a<span><wbr/></span>b</p>", "<p>a<span></span>b</p>"),
            (
                "<h1>a<wbr/>b</h1><ul><li>c<wbr/>d</li></ul>",
                "<h1>ab</h1><ul><li>cd</li></ul>",
            ),
            ("<p>a</p><wbr/><p>b</p>", "<p>a</p><p>b</p>"),
            (
                r#"<p>a<h:wbr xmlns:h="http://www.w3.org/1999/xhtml"/>b</p>"#,
                "<p>ab</p>",
            ),
            ("<p>a&amp;<wbr/>b</p>", "<p>a&amp;b</p>"),
        ] {
            assert_eq!(
                wbr_deleted(list_book("2.0", "", body, None)).as_deref(),
                Some(want),
                "{body}"
            );
        }
    }

    /// In EPUB 3 a `<wbr>` is phrasing content; one the grammar reports is
    /// misplaced (here directly in a `<ul>`), which is another defect.
    #[test]
    fn a_reported_wbr_in_epub3_is_left() {
        let ws = list_book("3.0", "", "<ul><wbr/><li>a</li></ul>", None);
        assert!(
            ws.detect()
                .unwrap()
                .messages
                .iter()
                .any(|m| m.params.first().map(String::as_str) == Some("wbr")),
            "the detector reports it"
        );
        assert_eq!(wbr_deleted(ws), None);
    }

    #[test]
    fn a_wbr_with_an_attribute_or_a_child_is_left() {
        for body in [
            r#"<p>a<wbr class="k"/>b</p>"#,
            r#"<p>a<wbr id="w"/>b</p>"#,
            r#"<p>a<wbr xml:lang="en"/>b</p>"#,
            "<p>a<wbr>t</wbr>b</p>",
            "<p>a<wbr> </wbr>b</p>",
            "<p>a<wbr><!-- c --></wbr>b</p>",
            "<p>a<wbr><?pi x?></wbr>b</p>",
            "<p>a<wbr><span/></wbr>b</p>",
            r#"<p>a<o:wbr xmlns:o="urn:x"/>b</p>"#,
            r#"<p>a<wbr xmlns="http://www.w3.org/2000/svg"/>b</p>"#,
        ] {
            assert_eq!(
                wbr_deleted(list_book("2.0", "", body, None)),
                None,
                "{body}"
            );
        }
        // The empty one beside them still goes.
        assert_eq!(
            wbr_deleted(list_book(
                "2.0",
                "",
                r#"<p>a<wbr class="k"/>b<wbr/>c</p>"#,
                None
            ))
            .as_deref(),
            Some(r#"<p>a<wbr class="k"/>bc</p>"#)
        );
    }

    /// Under an XHTML 1.1 DOCTYPE, `&nbsp;` is declared only in the external
    /// DTD: the document is still read, and the edit lands on the original
    /// bytes, not the working copy's.
    #[test]
    fn a_wbr_beside_a_dtd_entity_is_deleted() {
        assert_eq!(
            wbr_deleted(dir_book("", "<p>a&nbsp;<wbr/>b</p>")).as_deref(),
            Some("<p>a&nbsp;b</p>")
        );
    }

    /// Another element the grammar does not allow, empty and attribute-less
    /// like a `<wbr>`, is not this fixer's.
    #[test]
    fn another_reported_element_is_left_by_wbr() {
        let ws = list_book("2.0", "", "<ul><li>a</li><ul/></ul>", None);
        assert!(
            ws.detect()
                .unwrap()
                .messages
                .iter()
                .any(|m| m.params.first().map(String::as_str) == Some("ul")),
            "the detector reports it"
        );
        assert_eq!(wbr_deleted(ws), None);
    }

    /// A fix applied first moves the `<wbr>` (wrapped in a `<div>`, as
    /// `fix.bare_text_in_body` does on a shelf book whose `<p>`s sit in a
    /// bare `<i>`), so its path no longer matches; the ordinal still does.
    /// One more `<wbr>` than planned, and the document is left alone.
    #[test]
    fn a_wbr_moved_by_an_earlier_fix_is_still_deleted() {
        let body = "<p>a</p><p>b<wbr/>c</p><p>d<wbr/>e</p>";
        let ws = list_book("2.0", "", body, None);
        // Only the first is reported, so the apply must pick by ordinal.
        let mut report = ws.detect().unwrap();
        report.messages.retain(|m| {
            m.element_path
                .as_ref()
                .and_then(svg_reported_path)
                .is_none_or(|p| !p.contains("h:p[3]"))
        });
        let fix = wbr_in_epub2(&report, &ws).pop().unwrap();
        let mut moved_ws = list_book("2.0", "", body, None);
        let moved = moved_ws
            .get_text("c.html")
            .unwrap()
            .replace(body, &format!("<div>{body}</div>"));
        moved_ws.set_text("c.html", moved.clone());
        fix.apply(&mut moved_ws);
        assert_eq!(
            moved_ws.get_text("c.html").unwrap(),
            moved.replacen("<wbr/>", "", 1)
        );

        let fix = wbr_in_epub2(&ws.detect().unwrap(), &ws).pop().unwrap();
        let mut grown_ws = list_book("2.0", "", body, None);
        let grown = grown_ws
            .get_text("c.html")
            .unwrap()
            .replace("<p>a</p>", "<p>a<wbr/></p>");
        grown_ws.set_text("c.html", grown.clone());
        fix.apply(&mut grown_ws);
        assert_eq!(grown_ws.get_text("c.html").unwrap(), grown);
    }

    /// Only the elements the detector names are deleted.
    #[test]
    fn an_unreported_wbr_is_left() {
        let ws = list_book("2.0", "", "<p>a<wbr/>b<wbr/>c</p>", None);
        let mut report = ws.detect().unwrap();
        report.messages.retain(|m| {
            m.element_path
                .as_ref()
                .and_then(svg_reported_path)
                .is_none_or(|p| !p.ends_with("wbr[2]"))
        });
        assert_eq!(
            wbr_deleted_by(ws, &report).as_deref(),
            Some("<p>ab<wbr/>c</p>")
        );
    }

    #[test]
    fn css_that_cannot_see_the_wbr_leaves_the_deletion() {
        let css = "p { margin: 0 } span span { color: red } .x::before { content: 'x' } \
                   p:empty { color: red } span + span {} @media print { p { margin: 0 } } \
                   p:hover { color: red } a:link, .pcalibre:visited { color: red } \
                   p:lang(en) {} :not(span) > p {} :root a:link {} [";
        for body in [
            "<p>a<wbr/>b</p>",
            "<p>a<span>b</span>c<wbr/>d</p>",
            r#"<p><a href="x.html">www.<wbr/>example.com</a></p>"#,
        ] {
            assert!(
                wbr_deleted(list_book("2.0", "", body, Some(css))).is_some(),
                "{body}"
            );
        }
        // calibre's namespace line, read as in `a_namespace_rule_is_read`.
        let calibre = "@namespace h \"http://www.w3.org/1999/xhtml\"; .calibre { margin: 0 }";
        assert!(wbr_deleted(list_book("2.0", "", "<p>a<wbr/>b</p>", Some(calibre))).is_some());
    }

    /// Each of these matches the `<wbr>` itself, or another element
    /// differently once it is gone (`:hover` answers `Unknown`).
    #[test]
    fn css_that_sees_the_wbr_declines() {
        const P: &str = "<p>a<wbr/>b</p>";
        for (css, body) in [
            ("* { margin: 0 }", P),
            ("p * { margin: 0 }", P),
            ("wbr::before { content: '-' }", P),
            ("@media screen { wbr { margin: 0 } }", P),
            ("p :not(span) { margin: 0 }", P),
            (
                "span + span { color: red }",
                "<p><span>a</span><wbr/><span>b</span></p>",
            ),
            (
                "span + i { color: red }",
                "<p><span>a</span><wbr/><i>b</i></p>",
            ),
            ("p:empty { color: red }", "<p><wbr/></p>"),
            (
                "span:first-child { color: red }",
                "<p><wbr/><span>a</span></p>",
            ),
            (
                "span:nth-child(2) { color: red }",
                "<p><wbr/><span>a</span></p>",
            ),
            ("*:hover { color: red }", P),
            ("p :lang(en) { margin: 0 }", P),
            (
                "@namespace h url(http://www.w3.org/1999/xhtml); h|wbr {}",
                P,
            ),
            (
                "span:hover + span { color: red }",
                "<p><span>a</span><wbr/><span>b</span></p>",
            ),
            (
                "span:hover:last-child { color: red }",
                "<p><span>a</span><wbr/></p>",
            ),
            ("p:-moz-only-whitespace { color: red }", P),
            (
                "span:not(:first-child) { color: red }",
                "<p><wbr/><span>a</span></p>",
            ),
            ("p { span { color: red } }", P),
        ] {
            assert!(
                wbr_deleted(list_book("2.0", "", body, None)).is_some(),
                "{body}"
            );
            assert_eq!(
                wbr_deleted(list_book("2.0", "", body, Some(css))),
                None,
                "{css}"
            );
        }
    }

    #[test]
    fn an_inline_style_is_read_for_wbr_too() {
        let style = "<style type=\"text/css\">* { margin: 0 }</style>";
        assert_eq!(
            wbr_deleted(list_book("2.0", style, "<p>a<wbr/>b</p>", None)),
            None
        );
    }

    #[test]
    fn a_stylesheet_that_does_not_decode_declines_wbr() {
        let mut ws = list_book("2.0", "", "<p>a<wbr/>b</p>", None);
        ws.set_bytes(
            "s.css",
            b"@charset \"utf-8\"; p { content: '\xff' }".to_vec(),
        );
        assert_eq!(wbr_deleted(ws), None);
    }

    // ---- fix.dir_case ------------------------------------------------

    /// An EPUB 2 book whose one chapter is `<body {body_attrs}>{inner}</body>`,
    /// for the real detector.
    fn dir_book(body_attrs: &str, inner: &str) -> Workspace {
        let chapter = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd">
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:x="urn:x"><head><title>t</title></head><body {body_attrs}>{inner}</body></html>"#
        );
        container(&[
            (
                "META-INF/container.xml",
                r#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
            ),
            (
                "content.opf",
                r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">x</dc:identifier><dc:title>t</dc:title><dc:language>en</dc:language></metadata>
  <manifest><item href="c.xhtml" id="c" media-type="application/xhtml+xml"/></manifest>
  <spine><itemref idref="c"/></spine>
</package>"#,
            ),
            ("c.xhtml", &chapter),
        ])
    }

    /// The `params` of every `dir` finding the detector makes on the book.
    fn dir_findings(ws: &Workspace) -> Vec<Vec<String>> {
        ws.detect()
            .unwrap()
            .messages
            .iter()
            .filter(|m| m.params.first().map(String::as_str) == Some("dir"))
            .map(|m| m.params.clone())
            .collect()
    }

    /// The shelf's shape, and an `RTL` deeper in the body: both lowercased,
    /// nothing else moved, and the detector has no `dir` finding left.
    #[test]
    fn an_uppercase_dir_is_lowercased() {
        let mut ws = dir_book(r#"dir="LTR" class="calibre""#, r#"<p dir="RTL">x</p>"#);
        assert_eq!(
            dir_findings(&ws).len(),
            2,
            "the fixture must carry both findings, or this test proves nothing"
        );
        let fixes = dir_case(&ws.detect().unwrap(), &ws);
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes[0].tier, Tier::AutoSafe);
        fixes.into_iter().next().unwrap().apply(&mut ws);
        let out = ws.get_text("c.xhtml").unwrap();
        assert!(
            out.contains(r#"<body dir="ltr" class="calibre"><p dir="rtl">x</p>"#),
            "got: {out}"
        );
        assert!(dir_findings(&ws).is_empty());
    }

    /// `auto` is EPUB 3 only, so `AUTO` on an EPUB 2 book has no single
    /// correction.
    #[test]
    fn an_uppercase_auto_is_declined() {
        let ws = dir_book(r#"dir="AUTO""#, "<p>x</p>");
        assert_eq!(
            dir_findings(&ws),
            vec![vec!["dir".to_string(), "AUTO".to_string()]]
        );
        assert!(dir_case(&ws.detect().unwrap(), &ws).is_empty());
    }

    /// The finding reports the parsed value; the file spells it with a
    /// character reference. Not the shape argued for, so it is left alone.
    #[test]
    fn a_dir_spelled_with_a_reference_is_declined() {
        let ws = dir_book(r#"dir="&#76;TR""#, "<p>x</p>");
        assert_eq!(
            dir_findings(&ws),
            vec![vec!["dir".to_string(), "LTR".to_string()]]
        );
        assert!(dir_case(&ws.detect().unwrap(), &ws).is_empty());
    }

    /// Only the unprefixed `dir` the detector reported is edited.
    #[test]
    fn a_namespaced_dir_beside_the_reported_one_is_left_alone() {
        let mut ws = dir_book(r#"x:dir="LTR" dir="LTR""#, "<p>x</p>");
        let fixes = dir_case(&ws.detect().unwrap(), &ws);
        assert_eq!(fixes.len(), 1);
        fixes.into_iter().next().unwrap().apply(&mut ws);
        let out = ws.get_text("c.xhtml").unwrap();
        assert!(out.contains(r#"x:dir="LTR" dir="ltr""#), "got: {out}");
    }

    /// Another attribute's invalid value on the same element is not a `dir`
    /// finding, even when it reads `LTR`: the reported path's `/@dir` is what
    /// selects. Here only the `xml:space` finding is kept in the report.
    #[test]
    fn another_attributes_invalid_value_is_not_taken_for_dir() {
        let ws = dir_book("", r#"<pre xml:space="LTR" dir="LTR">x</pre>"#);
        let mut report = ws.detect().unwrap();
        assert!(
            report
                .messages
                .iter()
                .any(
                    |m| m.params.first().map(String::as_str) == Some("xml:space")
                        && m.element_path
                            .as_ref()
                            .is_some_and(|n| n.path.ends_with("/@xml:space"))
                ),
            "the fixture must report xml:space with its own path"
        );
        report
            .messages
            .retain(|m| m.params.first().map(String::as_str) != Some("dir"));
        assert!(dir_case(&report, &ws).is_empty());
    }

    /// Nothing reported, nothing touched.
    #[test]
    fn an_unreported_uppercase_dir_is_left_alone() {
        let ws = dir_book(r#"dir="LTR""#, "<p>x</p>");
        assert!(dir_case(&Report::default(), &ws).is_empty());
    }

    /// Reported on one element, present on two: only the reported one moves.
    #[test]
    fn only_the_reported_dir_is_lowercased() {
        let mut ws = dir_book(r#"dir="LTR""#, r#"<p dir="RTL">x</p>"#);
        let mut report = ws.detect().unwrap();
        report.messages.retain(|m| {
            m.params.first().map(String::as_str) != Some("dir") || m.params[1] == "LTR"
        });
        let fixes = dir_case(&report, &ws);
        fixes.into_iter().next().unwrap().apply(&mut ws);
        let out = ws.get_text("c.xhtml").unwrap();
        assert!(
            out.contains(r#"<body dir="ltr"><p dir="RTL">"#),
            "got: {out}"
        );
    }

    #[test]
    fn font_face_ignores_a_matching_url_outside_a_font_face_rule() {
        let css = "body { background: url(../Fonts/arial.ttf) }";
        let urls = BTreeSet::from(["../Fonts/arial.ttf".to_string()]);
        assert!(plan_font_face_drops(css, &urls).is_none());
    }

    /// Shorthand: an OPF-090 finding on `content.opf`, with or without a target.
    fn cmt(declared: &str, preferred: Option<&str>) -> epubveri::report::Message {
        let mut params = vec![declared.to_string()];
        if let Some(p) = preferred {
            params.push(p.to_string());
        }
        epubveri::report::Message {
            severity: Severity::Usage,
            location: Some("OEBPS/content.opf".to_string()),
            params,
            ..fixture("OPF-090", "opf.manifest_item.non_preferred_media_type")
        }
    }

    fn renames(of: &[(&str, &str)]) -> BTreeMap<String, String> {
        of.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn media_type_renames_to_the_type_the_finding_names() {
        let opf = r#"<package xmlns="http://www.idpf.org/2007/opf"><manifest>
    <item id="f1" href="a.otf" media-type="application/vnd.ms-opentype"/>
    <item id="s1" href="s.js" media-type="text/javascript"/>
    <item id="c1" href="c.xhtml" media-type="application/xhtml+xml"/>
  </manifest></package>"#;
        let r = renames(&[
            ("application/vnd.ms-opentype", "font/otf"),
            ("text/javascript", "application/javascript"),
        ]);
        let out = apply_edits(opf, compute_media_type_edits(opf, &r).unwrap());
        assert!(out.contains(r#"media-type="font/otf""#));
        assert!(out.contains(r#"media-type="application/javascript""#));
        assert!(
            out.contains(r#"media-type="application/xhtml+xml""#),
            "a type no finding named is not touched"
        );
        assert!(!out.contains("vnd.ms-opentype"));
    }

    #[test]
    fn media_type_takes_the_sfnt_case_the_detector_decides() {
        // Repairable now, and only because epubveri answered it: 0.14.1 reads
        // the sfnt signature (only `font/otf` admits `OTTO`) on its own side of
        // the boundary. This crate still never opens the font.
        let opf = r#"<package xmlns="http://www.idpf.org/2007/opf"><manifest>
    <item id="f" href="a.font" media-type="application/font-sfnt"/>
  </manifest></package>"#;
        let r = renames(&[("application/font-sfnt", "font/otf")]);
        let out = apply_edits(opf, compute_media_type_edits(opf, &r).unwrap());
        assert!(out.contains(r#"media-type="font/otf""#));
    }

    #[test]
    fn media_type_declines_when_the_finding_names_no_type() {
        // `params` of length 1 is the detector refusing to name a target — an
        // `OTTO` font declared `application/x-font-ttf` is the shape. The old
        // table-driven fixer renamed it to `font/ttf` regardless.
        let report = Report {
            messages: vec![cmt("application/x-font-ttf", None)],
            ..Default::default()
        };
        assert!(media_type_renames(&report).is_empty());
    }

    #[test]
    fn media_type_declines_a_type_two_findings_disagree_about() {
        // One manifest, two `application/font-sfnt` items whose own bytes give
        // different right answers. This fixer renames per declared type, so it
        // cannot honour both and proposes neither.
        let report = Report {
            messages: vec![
                cmt("application/font-sfnt", Some("font/otf")),
                cmt("application/font-sfnt", Some("font/ttf")),
                cmt("text/javascript", Some("application/javascript")),
            ],
            ..Default::default()
        };
        let out = media_type_renames(&report);
        let file = out.get("OEBPS/content.opf").expect("the file is planned");
        assert_eq!(
            file.get("text/javascript").map(String::as_str),
            Some("application/javascript"),
            "the unambiguous type survives its neighbour's conflict"
        );
        assert!(!file.contains_key("application/font-sfnt"));
    }

    #[test]
    fn media_type_refuses_a_target_that_is_not_a_media_type() {
        // epubveri 0.13.x put the human hint `font/(ttf|otf)` in `params[1]`.
        // Writing it verbatim would author a defect of this fixer's own.
        let report = Report {
            messages: vec![cmt("application/font-sfnt", Some("font/(ttf|otf)"))],
            ..Default::default()
        };
        assert!(media_type_renames(&report).is_empty());
    }

    #[test]
    fn media_type_matches_past_a_parameter_and_drops_it_with_the_old_name() {
        let opf = r#"<package xmlns="http://www.idpf.org/2007/opf"><manifest>
    <item id="s" href="s.js" media-type="text/javascript; charset=utf-8"/>
  </manifest></package>"#;
        let r = renames(&[("text/javascript", "application/javascript")]);
        let out = apply_edits(opf, compute_media_type_edits(opf, &r).unwrap());
        assert!(out.contains(r#"media-type="application/javascript""#));
        assert!(
            !out.contains("charset=utf-8"),
            "the parameter belonged to the old name"
        );
    }

    #[test]
    fn media_type_groups_a_parameterised_declaration_with_its_base() {
        // `params[0]` is the declared type verbatim, parameter and all, so the
        // grouping key has to be the base type or one manifest's two spellings
        // of one type would never meet to be checked for conflict.
        let report = Report {
            messages: vec![
                cmt(
                    "text/javascript; charset=utf-8",
                    Some("application/javascript"),
                ),
                cmt("text/javascript", Some("application/javascript")),
            ],
            ..Default::default()
        };
        let out = media_type_renames(&report);
        assert_eq!(
            out["OEBPS/content.opf"].len(),
            1,
            "one declared type, not two"
        );
    }

    #[test]
    fn media_type_leaves_a_matching_string_outside_the_manifest_alone() {
        // Only <manifest> items declare resource types; a stray occurrence
        // elsewhere is not this fixer's business.
        let opf = r#"<package xmlns="http://www.idpf.org/2007/opf"><metadata>
    <meta name="note" content="text/javascript"/>
  </metadata><manifest/></package>"#;
        let r = renames(&[("text/javascript", "application/javascript")]);
        assert!(compute_media_type_edits(opf, &r).is_none());
    }

    #[test]
    fn empty_metadata_drops_both_shapes_and_keeps_what_speaks() {
        let opf = r#"<package xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:source/>
    <dc:coverage></dc:coverage>
    <dc:rights>© 2019</dc:rights>
  </metadata></package>"#;
        let out = apply_edits(opf, compute_empty_metadata_edits(opf).unwrap());
        assert!(
            !out.contains("dc:source"),
            "self-closing empty element dropped"
        );
        assert!(!out.contains("dc:coverage"), "empty pair dropped");
        assert!(
            out.contains("<dc:rights>© 2019</dc:rights>"),
            "a value is never touched"
        );
    }

    /// A NO-BREAK SPACE is not XML whitespace, so an element holding one is not
    /// empty — epubcheck 5.3.0 says so, and epubveri agreed from 0.13.7
    /// (`xmlext::is_xml_blank`, four false positives, two verdict-moving).
    ///
    /// **Upstream's fix does not reach this code and that is the point.** This
    /// fixer dispatches per *file* and then re-derives every droppable element
    /// itself, so a finding disappearing upstream does not stop the deletion:
    /// with the NBSP element beside a genuinely empty one, epubveri reports only
    /// the second and we used to drop both. Measured as a fixture, because no
    /// book on the 474-book shelf holds the shape.
    ///
    /// `dc:source` is asserted alongside on purpose — a predicate that called
    /// everything non-empty would pass the first assertion alone.
    #[test]
    fn empty_metadata_keeps_an_element_holding_only_a_no_break_space() {
        let opf = "<package xmlns=\"http://www.idpf.org/2007/opf\"><metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">
    <dc:source/>
    <dc:description>\u{a0}</dc:description>
  </metadata></package>";
        let out = apply_edits(opf, compute_empty_metadata_edits(opf).unwrap());
        assert!(
            out.contains("dc:description"),
            "a NO-BREAK SPACE is content epubcheck accepts, not emptiness"
        );
        assert!(
            !out.contains("dc:source"),
            "the genuinely empty one still goes"
        );
    }

    /// The sibling fixer reads the same predicate for the same reason.
    #[test]
    fn empty_dc_date_keeps_a_date_holding_only_a_no_break_space() {
        let opf = "<package xmlns=\"http://www.idpf.org/2007/opf\"><metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">
    <dc:date>\u{a0}</dc:date>
  </metadata></package>";
        assert!(
            compute_empty_dc_date_edits(opf).is_none(),
            "not empty, so there is nothing here to drop"
        );
    }

    /// The `<p>text</p>` Calibre writes into a `dc:description`: epubveri reads
    /// **direct text children** at this site and calls it empty; we read
    /// **descendants** and decline. That difference used to be an accident
    /// documented in a comment — upstream pointed out (2026-09-09) that it is
    /// now the only thing between the two behaviours, so it is pinned here.
    #[test]
    fn empty_metadata_declines_an_element_whose_text_sits_in_a_child() {
        let opf = r#"<package xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:source/>
    <dc:description><p>real prose</p></dc:description>
  </metadata></package>"#;
        let out = apply_edits(opf, compute_empty_metadata_edits(opf).unwrap());
        assert!(
            out.contains("real prose"),
            "epubveri reports this one empty; deleting it would delete the author's text"
        );
        assert!(!out.contains("dc:source"));
    }

    #[test]
    fn empty_metadata_never_drops_a_required_element() {
        // epubveri excludes these, so this can only fire if that list moves —
        // which is exactly why the guard is here.
        let opf = r#"<package xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title/>
    <dc:identifier/>
    <dc:language/>
  </metadata></package>"#;
        assert!(
            compute_empty_metadata_edits(opf).is_none(),
            "deleting an empty required element trades 'empty' for 'missing'"
        );
    }

    #[test]
    fn empty_metadata_leaves_dc_date_to_its_own_fixer() {
        let opf = r#"<package xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:date/>
  </metadata></package>"#;
        assert!(
            compute_empty_metadata_edits(opf).is_none(),
            "two fixers proposing on one element would be two edits to one range"
        );
    }

    #[test]
    fn empty_metadata_declines_when_a_meta_refines_the_element() {
        let opf = r##"<package xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:source id="src"/>
    <meta refines="#src" property="role">aut</meta>
  </metadata></package>"##;
        assert!(
            compute_empty_metadata_edits(opf).is_none(),
            "dropping the target would orphan the refinement"
        );
    }

    #[test]
    fn empty_metadata_ignores_a_lookalike_in_another_namespace() {
        let opf = r#"<package xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:x="http://example.invalid/">
    <x:source/>
  </metadata></package>"#;
        assert!(
            compute_empty_metadata_edits(opf).is_none(),
            "only Dublin Core elements are ours; the namespace is what decides"
        );
    }

    #[test]
    fn empty_metadata_leaves_no_blank_line_behind() {
        let opf = "<package xmlns=\"http://www.idpf.org/2007/opf\"><metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n    <dc:source/>\n    <dc:rights>x</dc:rights>\n  </metadata></package>";
        let out = apply_edits(opf, compute_empty_metadata_edits(opf).unwrap());
        assert!(
            !out.contains("\n\n"),
            "the whitespace before the element goes with it"
        );
    }

    // ---- fix.empty_metadata_element on EPUB 3 -------------------------

    /// One finding per name, of `rule`, located at the package document — the
    /// shape epubveri emits (`params[0]` = the qualified name).
    fn dc_findings(id: &'static str, rule: &'static str, names: &[&str]) -> Report {
        let mut r = Report::default();
        for name in names {
            let mut m = fixture(id, rule);
            m.location = Some("OEBPS/package.opf".to_string());
            m.params = vec![name.to_string()];
            r.messages.push(m);
        }
        r
    }

    fn epub3_dc(names: &[&str]) -> Report {
        dc_findings("RSC-005", "opf.package.dc_value_not_empty", names)
    }

    fn dc_package(metadata: &str) -> String {
        format!(
            r#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>T</dc:title>{metadata}
  </metadata></package>"#
        )
    }

    /// Applies the one proposal, or `None` when the fixer declined.
    fn empty_metadata_fix(report: &Report, opf: &str) -> Option<(String, String)> {
        let mut ws = container(&[("OEBPS/package.opf", opf)]);
        let fix = empty_metadata_element(report, &ws).into_iter().next()?;
        let addresses = fix.addresses_id.clone();
        fix.apply(&mut ws);
        Some((addresses, ws.get_text("OEBPS/package.opf")?))
    }

    /// epublift's upgrade output: the same empty elements that were `OPF-072`
    /// on EPUB 2 are an error on EPUB 3, and an empty date goes too — on EPUB 3
    /// no other fixer drops it.
    #[test]
    fn on_epub3_the_reported_elements_go_and_the_date_with_them() {
        let opf =
            dc_package("\n    <dc:rights/>\n    <dc:date></dc:date>\n    <dc:source>s</dc:source>");
        let (addresses, out) =
            empty_metadata_fix(&epub3_dc(&["dc:rights", "dc:date"]), &opf).expect("proposed");
        assert_eq!(addresses, "RSC-005");
        assert!(
            !out.contains("dc:rights") && !out.contains("dc:date"),
            "{out}"
        );
        assert!(out.contains("<dc:source>s</dc:source>"), "{out}");
    }

    /// On EPUB 2 the date still belongs to `fix.empty_dc_date`: the rule picks
    /// the set, not the element.
    #[test]
    fn on_epub2_the_date_is_still_left_to_its_own_fixer() {
        let opf = dc_package("\n    <dc:source/>\n    <dc:date/>");
        let report = dc_findings("OPF-072", "opf.metadata.empty_element", &["dc:source"]);
        let (addresses, out) = empty_metadata_fix(&report, &opf).expect("proposed");
        assert_eq!(addresses, "OPF-072");
        assert!(!out.contains("dc:source"), "{out}");
        assert!(out.contains("<dc:date/>"), "{out}");
    }

    /// epubveri reports one empty `dc:source` and the file holds two: the two
    /// disagree about what is empty, so nothing is dropped.
    #[test]
    fn on_epub3_a_drop_nobody_reported_declines_the_proposal() {
        let opf = dc_package("\n    <dc:source/>\n    <dc:source/>");
        assert!(empty_metadata_fix(&epub3_dc(&["dc:source"]), &opf).is_none());
        assert!(
            empty_metadata_fix(&epub3_dc(&["dc:source", "dc:source"]), &opf).is_some(),
            "with both reported it proposes, so the decline above is the guard's"
        );
    }

    #[test]
    fn on_epub3_the_required_three_are_never_dropped() {
        let opf = dc_package(
            "\n    <dc:identifier/>\n    <dc:language/>\n    <dc:title/>\n    <dc:rights/>",
        );
        let (_, out) = empty_metadata_fix(&epub3_dc(&["dc:rights"]), &opf).expect("proposed");
        assert!(!out.contains("dc:rights"), "{out}");
        for kept in ["<dc:identifier/>", "<dc:language/>", "<dc:title/>"] {
            assert!(out.contains(kept), "{kept} must stay: {out}");
        }
    }

    /// Live on EPUB 3, where epublift's upgrade writes `<meta refines>` for
    /// `opf:role`: the refined creator stays, the unrefined rights goes.
    #[test]
    fn on_epub3_a_refined_element_stays() {
        let opf = dc_package(
            "\n    <dc:creator id=\"cre\"/>\n    <meta refines=\"#cre\" property=\"role\">aut</meta>\n    <dc:rights/>",
        );
        let (_, out) =
            empty_metadata_fix(&epub3_dc(&["dc:creator", "dc:rights"]), &opf).expect("proposed");
        assert!(out.contains(r#"<dc:creator id="cre"/>"#), "{out}");
        assert!(!out.contains("dc:rights"), "{out}");
    }

    #[test]
    fn empty_dc_date_drops_only_the_empty_one() {
        let edits = compute_empty_dc_date_edits(DATE_OPF).unwrap();
        assert_eq!(edits.len(), 1, "exactly one <dc:date> is empty");
        let out = apply_edits(DATE_OPF, edits);
        assert!(
            !out.contains("creation"),
            "the empty element is gone, attributes and all"
        );
        assert!(
            out.contains("March 2019"),
            "a malformed but real date is authored information — never dropped"
        );
        assert!(out.contains("2019-10-31"), "the valid date is untouched");
    }

    #[test]
    fn empty_dc_date_declines_a_whitespace_only_value_is_still_empty() {
        let opf = DATE_OPF.replace(
            "<dc:date opf:event=\"creation\"></dc:date>",
            "<dc:date>\n   \n  </dc:date>",
        );
        let edits = compute_empty_dc_date_edits(&opf).unwrap();
        assert_eq!(edits.len(), 1, "whitespace is not a date");
    }

    #[test]
    fn empty_dc_date_declines_when_every_date_carries_a_value() {
        let opf = DATE_OPF.replace("<dc:date opf:event=\"creation\"></dc:date>", "");
        assert!(
            compute_empty_dc_date_edits(&opf).is_none(),
            "nothing empty — decline rather than propose a no-op"
        );
    }

    /// The finding can be real (a malformed date) while the fix declines. The
    /// finding then survives the repair, which is the honest outcome.
    #[test]
    fn empty_dc_date_declines_a_book_whose_only_defect_is_a_malformed_date() {
        let opf = DATE_OPF
            .replace("<dc:date opf:event=\"creation\"></dc:date>", "")
            .replace("2019-10-31", "2022-09-08)");
        assert!(compute_empty_dc_date_edits(&opf).is_none());
    }

    #[test]
    fn empty_dc_date_declines_when_a_meta_refines_the_element() {
        let opf = DATE_OPF.replace(
            "<dc:date opf:event=\"creation\"></dc:date>",
            "<dc:date id=\"d1\"></dc:date>\n    <meta refines=\"#d1\" property=\"x\">y</meta>",
        );
        assert!(
            compute_empty_dc_date_edits(&opf).is_none(),
            "dropping it would orphan the refinement"
        );
    }

    #[test]
    fn empty_dc_date_leaves_no_blank_line_behind() {
        let edits = compute_empty_dc_date_edits(DATE_OPF).unwrap();
        let out = apply_edits(DATE_OPF, edits);
        assert!(
            !out.contains("\n\n"),
            "the whitespace that preceded the element goes with it: {out}"
        );
    }

    #[test]
    fn guide_dangling_drops_only_the_missing_reference() {
        let hrefs = BTreeSet::from(["gone.html".to_string()]);
        let (edits, dropped_guide, n) = compute_guide_dangling_edits(GUIDE_OPF, &hrefs).unwrap();
        assert!(!dropped_guide);
        assert_eq!(n, 1);
        let out = apply_edits(GUIDE_OPF, edits);
        assert!(!out.contains("gone.html"));
        assert!(out.contains("cover.xhtml") && out.contains("ch1.xhtml"));
    }

    #[test]
    fn guide_dangling_drops_the_whole_guide_when_all_references_are_missing() {
        // Every reference's href is flagged.
        let hrefs = BTreeSet::from([
            "cover.xhtml".to_string(),
            "gone.html".to_string(),
            "ch1.xhtml".to_string(),
        ]);
        let (edits, dropped_guide, _) = compute_guide_dangling_edits(GUIDE_OPF, &hrefs).unwrap();
        assert!(
            dropped_guide,
            "an empty guide is invalid — drop the element"
        );
        let out = apply_edits(GUIDE_OPF, edits);
        assert!(!out.contains("<guide"), "the guide element is gone");
    }

    #[test]
    fn guide_dangling_declines_when_no_reference_matches() {
        let hrefs = BTreeSet::from(["nowhere.xhtml".to_string()]);
        assert!(compute_guide_dangling_edits(GUIDE_OPF, &hrefs).is_none());
    }

    #[test]
    fn guide_duplicate_keeps_first_of_each_identical_pair() {
        // The two type="cover" href="cover.xhtml" are duplicates; the two
        // type="text" have DIFFERENT hrefs and are not.
        let edits = compute_guide_duplicate_edits(GUIDE_OPF).unwrap();
        assert_eq!(edits.len(), 1, "only the repeated cover is a duplicate");
        let out = apply_edits(GUIDE_OPF, edits);
        assert_eq!(out.matches("type=\"cover\"").count(), 1);
        assert_eq!(
            out.matches("type=\"text\"").count(),
            2,
            "different hrefs are not duplicates"
        );
    }

    #[test]
    fn guide_duplicate_declines_when_nothing_repeats() {
        let opf = r#"<package><guide><reference type="cover" href="c.xhtml"/><reference type="text" href="t.xhtml"/></guide></package>"#;
        assert!(compute_guide_duplicate_edits(opf).is_none());
    }

    /// A guide with one reference carrying a fragment, in an OPF that sits in a
    /// subdirectory — so the test also pins the `params[1]` resolution.
    const FRAG_OPF: &str = r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0">
  <guide>
    <reference type="toc" title="Contents" href="Text/ch1.html#filepos16691"/>
    <reference type="cover" title="Cover" href="Text/cover.xhtml"/>
  </guide>
</package>"#;

    fn flagged(pairs: &[(&str, &str)]) -> BTreeSet<(String, String)> {
        pairs
            .iter()
            .map(|(f, t)| (f.to_string(), t.to_string()))
            .collect()
    }

    #[test]
    fn guide_fragment_is_dropped_and_the_path_is_kept() {
        let f = flagged(&[("filepos16691", "OEBPS/Text/ch1.html")]);
        let rewrites = compute_guide_fragment_edits(FRAG_OPF, "OEBPS/content.opf", &f).unwrap();
        assert_eq!(rewrites.len(), 1);
        assert_eq!(rewrites[0].0, "Text/ch1.html#filepos16691");
        assert_eq!(rewrites[0].1, "Text/ch1.html");

        let out = apply_edits(FRAG_OPF, rewrites.into_iter().map(|(_, _, e)| e).collect());
        assert!(out.contains(r#"href="Text/ch1.html""#));
        assert!(!out.contains("filepos16691"), "the fragment is gone: {out}");
        // The rest of the reference — and the rest of the guide — is untouched.
        assert!(out.contains(r#"type="toc" title="Contents""#));
        assert!(out.contains(r#"href="Text/cover.xhtml""#));
    }

    #[test]
    fn guide_fragment_declines_when_the_target_does_not_match() {
        // Right fragment, wrong document: this finding is about another book's
        // reference, so nothing here is touched.
        let f = flagged(&[("filepos16691", "OEBPS/Text/elsewhere.html")]);
        assert!(compute_guide_fragment_edits(FRAG_OPF, "OEBPS/content.opf", &f).is_none());
    }

    #[test]
    fn guide_fragment_declines_when_the_fragment_does_not_match() {
        let f = flagged(&[("other", "OEBPS/Text/ch1.html")]);
        assert!(compute_guide_fragment_edits(FRAG_OPF, "OEBPS/content.opf", &f).is_none());
    }

    #[test]
    fn guide_fragment_declines_rather_than_creating_a_duplicate_reference() {
        // Dropping the fragment would make this reference identical to the
        // second one — clearing an RSC-012 by creating an RSC-017.
        let opf = FRAG_OPF.replace(
            r#"<reference type="cover" title="Cover" href="Text/cover.xhtml"/>"#,
            r#"<reference type="toc" title="Contents" href="Text/ch1.html"/>"#,
        );
        let f = flagged(&[("filepos16691", "OEBPS/Text/ch1.html")]);
        assert!(
            compute_guide_fragment_edits(&opf, "OEBPS/content.opf", &f).is_none(),
            "the repair would introduce a duplicate guide reference"
        );
    }

    #[test]
    fn guide_fragment_declines_a_pair_that_would_collide_with_each_other() {
        // Two flagged references that would become identical: both are left
        // alone rather than silently merged.
        let opf = FRAG_OPF.replace(
            r#"<reference type="cover" title="Cover" href="Text/cover.xhtml"/>"#,
            r#"<reference type="toc" title="Contents" href="Text/ch1.html#filepos99"/>"#,
        );
        let f = flagged(&[
            ("filepos16691", "OEBPS/Text/ch1.html"),
            ("filepos99", "OEBPS/Text/ch1.html"),
        ]);
        assert!(compute_guide_fragment_edits(&opf, "OEBPS/content.opf", &f).is_none());
    }

    #[test]
    fn guide_fragment_repairs_the_others_when_one_collides() {
        // One flagged reference collides; a second, on a different document,
        // does not — and is still repaired.
        let opf = FRAG_OPF.replace(
            r#"<reference type="cover" title="Cover" href="Text/cover.xhtml"/>"#,
            r#"<reference type="toc" title="Contents" href="Text/ch1.html"/>
    <reference type="text" title="Start" href="Text/ch2.html#nope"/>"#,
        );
        let f = flagged(&[
            ("filepos16691", "OEBPS/Text/ch1.html"),
            ("nope", "OEBPS/Text/ch2.html"),
        ]);
        let rewrites = compute_guide_fragment_edits(&opf, "OEBPS/content.opf", &f).unwrap();
        assert_eq!(rewrites.len(), 1, "only the non-colliding one is repaired");
        assert_eq!(rewrites[0].1, "Text/ch2.html");
    }

    #[test]
    fn guide_fragment_leaves_a_fragmentless_reference_alone() {
        // A reference with no `#` can never be this defect, whatever is flagged.
        let opf =
            r#"<package><guide><reference type="toc" href="Text/ch1.html"/></guide></package>"#;
        let f = flagged(&[("filepos16691", "Text/ch1.html")]);
        assert!(compute_guide_fragment_edits(opf, "content.opf", &f).is_none());
    }

    #[test]
    fn play_order_renumbers_duplicates_by_document_order() {
        let ncx = r#"<navMap><navPoint playOrder="1"><navPoint playOrder="1"/></navPoint><navPoint playOrder="1"/></navMap>"#;
        let (out, n) = renumber_play_order(ncx);
        assert_eq!(n, 3);
        // Document order: outer=1, its child=2, next sibling=3.
        assert_eq!(
            out,
            r#"<navMap><navPoint playOrder="1"><navPoint playOrder="2"/></navPoint><navPoint playOrder="3"/></navMap>"#
        );
    }

    #[test]
    fn play_order_leaves_a_document_with_none_unchanged() {
        let t = "<navMap><navPoint id=\"a\"/></navMap>";
        let (out, n) = renumber_play_order(t);
        assert_eq!(n, 0);
        assert_eq!(out, t);
    }

    #[test]
    fn play_order_handles_single_quotes() {
        // One root, because the renumbering now parses the NCX rather than
        // scanning it — see `an_ncx_that_will_not_parse_is_declined`.
        let (out, n) = renumber_play_order("<navMap><x playOrder='5'/><y playOrder='5'/></navMap>");
        assert_eq!(n, 2);
        assert_eq!(out, "<navMap><x playOrder='1'/><y playOrder='2'/></navMap>");
    }

    /// Elements naming the same target must carry the *same* playOrder — one
    /// position reached by two routes. The old scan numbered by file position and
    /// would have created `ncx.play_order.target_mismatch` here.
    #[test]
    fn play_order_gives_one_target_one_number() {
        let ncx = r#"<navMap><navPoint playOrder="9"><content src="a.xhtml"/></navPoint><navPoint playOrder="4"><content src="b.xhtml"/></navPoint><navPoint playOrder="7"><content src="a.xhtml"/></navPoint></navMap>"#;
        let (out, n) = renumber_play_order(ncx);
        assert_eq!(n, 3);
        assert_eq!(
            out,
            r#"<navMap><navPoint playOrder="1"><content src="a.xhtml"/></navPoint><navPoint playOrder="2"><content src="b.xhtml"/></navPoint><navPoint playOrder="1"><content src="a.xhtml"/></navPoint></navMap>"#,
            "a.xhtml keeps the number it was first given; numbering stays dense"
        );
    }

    /// Dense from 1, so a gap cannot survive the renumbering either.
    #[test]
    fn play_order_closes_gaps() {
        let ncx = r#"<navMap><navPoint playOrder="1"><content src="a.xhtml"/></navPoint><navPoint playOrder="17"><content src="b.xhtml"/></navPoint></navMap>"#;
        let (out, _) = renumber_play_order(ncx);
        assert!(out.contains(r#"playOrder="2""#), "{out}");
    }

    /// The real shape from the shelf: an NCX at the container root pointing into
    /// a directory the file does not live in, while exactly one entry carries the
    /// basename.
    fn ncx_repoint_ws() -> Workspace {
        container(&[
            (
                "toc.ncx",
                r#"<ncx><navMap><navPoint id="n1" playOrder="1"><navLabel><text>T</text></navLabel><content src="OEBPS/Text/titlepage.xhtml"/></navPoint></navMap></ncx>"#,
            ),
            ("titlepage.xhtml", "<html><body><p>t</p></body></html>"),
            (
                "OEBPS/Text/Section0001.xhtml",
                "<html><body><p>s</p></body></html>",
            ),
        ])
    }

    fn ncx_missing_resource(ncx: &str, raw: &str) -> Report {
        let mut report = Report::default();
        report.messages = vec![epubveri::report::Message {
            location: Some(ncx.to_string()),
            params: vec![raw.to_string()],
            ..fixture("RSC-007", "opf.ncx.content_src_missing_resource")
        }];
        report
    }

    #[test]
    fn an_ncx_src_is_repointed_when_one_entry_carries_the_name() {
        let ws = ncx_repoint_ws();
        let fixes = ncx_src_wrong_path(
            &ncx_missing_resource("toc.ncx", "OEBPS/Text/titlepage.xhtml"),
            &ws,
        );
        assert_eq!(fixes.len(), 1, "one proposal for the NCX");
        assert!(
            fixes[0].preview[0].note.contains("→ titlepage.xhtml"),
            "repointed relative to the NCX: {}",
            fixes[0].preview[0].note
        );
    }

    /// The guard that carries the whole family: two entries with the same
    /// basename make the target a guess.
    #[test]
    fn an_ambiguous_basename_is_never_repointed() {
        let ws = container(&[
            (
                "toc.ncx",
                r#"<ncx><navMap><navPoint><content src="gone/page.xhtml"/></navPoint></navMap></ncx>"#,
            ),
            ("a/page.xhtml", "<html/>"),
            ("b/page.xhtml", "<html/>"),
        ]);
        assert!(
            ncx_src_wrong_path(&ncx_missing_resource("toc.ncx", "gone/page.xhtml"), &ws).is_empty(),
            "two candidates: which one it meant is a guess"
        );
    }

    /// The overwhelming majority of this rule's findings on the shelf: the file
    /// is simply not in the book, so there is nothing to repair toward.
    #[test]
    fn an_absent_file_leaves_the_navigation_alone() {
        let ws = ncx_repoint_ws();
        assert!(
            ncx_src_wrong_path(&ncx_missing_resource("toc.ncx", "Text/main-1.xhtml"), &ws)
                .is_empty()
        );
    }

    /// Clearing RSC-007 by creating a dangling RSC-012 is not a repair.
    ///
    /// **The NCX must carry the fragment too, or this test passes for the wrong
    /// reason** — verified by deleting the fragment guard and watching it stay
    /// green. With a fragment-less `src` in the file, `quoted_attr_span` fails to
    /// match the reported value and the fixer declines before the guard is ever
    /// consulted.
    #[test]
    fn a_fragment_the_target_lacks_declines_the_repoint() {
        let ws = container(&[
            (
                "toc.ncx",
                r#"<ncx><navMap><navPoint><content src="OEBPS/Text/titlepage.xhtml#nope"/></navPoint></navMap></ncx>"#,
            ),
            (
                "titlepage.xhtml",
                "<html><body><p id=\"real\">t</p></body></html>",
            ),
        ]);
        assert!(
            ncx_src_wrong_path(
                &ncx_missing_resource("toc.ncx", "OEBPS/Text/titlepage.xhtml#nope"),
                &ws
            )
            .is_empty(),
            "the chosen target does not define that anchor"
        );
    }

    /// The control for the test above: the same shape with an anchor the target
    /// *does* define is repaired, so the decline above is the fragment check
    /// rather than the fixer being unable to see a fragment at all.
    #[test]
    fn a_fragment_the_target_defines_is_carried_across() {
        let ws = container(&[
            (
                "toc.ncx",
                r#"<ncx><navMap><navPoint><content src="OEBPS/Text/titlepage.xhtml#real"/></navPoint></navMap></ncx>"#,
            ),
            (
                "titlepage.xhtml",
                "<html><body><p id=\"real\">t</p></body></html>",
            ),
        ]);
        let fixes = ncx_src_wrong_path(
            &ncx_missing_resource("toc.ncx", "OEBPS/Text/titlepage.xhtml#real"),
            &ws,
        );
        assert_eq!(fixes.len(), 1);
        assert!(
            fixes[0].preview[0].note.contains("→ titlepage.xhtml#real"),
            "the fragment survives the repoint: {}",
            fixes[0].preview[0].note
        );
    }

    fn lang_pairs(pairs: &[(&str, &str)]) -> BTreeSet<(String, String)> {
        pairs
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    const LANG_DOC: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml" lang="tr" xml:lang=""><body><p>x</p></body></html>"#;

    #[test]
    fn an_empty_xml_lang_is_filled_from_lang() {
        let edits = plan_lang_agreement_edits(LANG_DOC, &lang_pairs(&[("tr", "")]));
        let out = apply_edits(LANG_DOC, edits);
        assert!(out.contains(r#"xml:lang="tr""#), "{out}");
        assert!(
            out.contains(r#"lang="tr""#),
            "the populated side is untouched"
        );
    }

    #[test]
    fn an_empty_lang_is_filled_from_xml_lang() {
        let doc = r#"<html lang="" xml:lang="de"><body/></html>"#;
        let out = apply_edits(
            doc,
            plan_lang_agreement_edits(doc, &lang_pairs(&[("", "de")])),
        );
        assert!(out.contains(r#"lang="de""#), "{out}");
        assert!(
            out.contains(r#"xml:lang="de""#),
            "the populated side is untouched"
        );
    }

    /// The decline that carries this fixer: two populated values are two claims
    /// about what language the text is in, and choosing is editorial. No shelf
    /// book has the shape, so this test is the only thing holding the branch.
    #[test]
    fn two_populated_values_are_left_to_a_human() {
        let doc = r#"<html lang="en" xml:lang="fr"><body/></html>"#;
        assert!(
            plan_lang_agreement_edits(doc, &lang_pairs(&[("en", "fr")])).is_empty(),
            "neither value may be overwritten by the other"
        );
    }

    /// `set_attr_value` searches for `lang=`, and `xml:lang=` contains it. The
    /// boundary check is what keeps the two apart; without it, filling `lang`
    /// would rewrite the wrong attribute.
    ///
    /// **`xml:lang` is written first here on purpose.** With `lang=""` first, the
    /// naive search happens to land on the right attribute and the test passes
    /// against a broken boundary check — verified by mutating `is_attr_boundary`
    /// to always return true. Only this order discriminates.
    #[test]
    fn filling_lang_does_not_hit_xml_lang() {
        let doc = r#"<html xml:lang="de" lang=""><body/></html>"#;
        let out = apply_edits(
            doc,
            plan_lang_agreement_edits(doc, &lang_pairs(&[("", "de")])),
        );
        assert!(
            out.contains(r#"xml:lang="de""#),
            "xml:lang keeps its own value and its prefix: {out}"
        );
        assert!(
            out.contains(r#" lang="de""#),
            "the bare lang is the one filled: {out}"
        );
        assert_eq!(
            out.matches("de").count(),
            2,
            "no third value appeared: {out}"
        );
    }

    /// epubveri reports the pair untrimmed, so a padded value is matched and
    /// then declined: neither copying nor trimming makes the two agree cleanly.
    #[test]
    fn a_padded_value_is_matched_as_written_and_declined() {
        let doc = r#"<html lang="" xml:lang=" de"><body/></html>"#;
        assert!(plan_lang_agreement_edits(doc, &lang_pairs(&[("", " de")])).is_empty());
        let doc = r#"<html lang=" " xml:lang="de"><body/></html>"#;
        assert!(plan_lang_agreement_edits(doc, &lang_pairs(&[(" ", "de")])).is_empty());
    }

    #[test]
    fn a_pair_no_finding_named_is_left_alone() {
        // Only what epubveri reported is repaired — the fixer never sweeps the
        // document for other disagreeing elements.
        assert!(plan_lang_agreement_edits(LANG_DOC, &lang_pairs(&[("en", "")])).is_empty());
    }

    #[test]
    fn a_document_that_will_not_parse_declines_the_lang_fix() {
        assert!(
            plan_lang_agreement_edits("<html lang=\"tr\"", &lang_pairs(&[("tr", "")])).is_empty()
        );
    }

    /// The repair level: a sequence that never reaches 1 gets an origin.
    #[test]
    fn play_order_gives_the_sequence_an_origin() {
        let ncx = r#"<navMap><navPoint playOrder="0"><content src="a.xhtml"/></navPoint></navMap>"#;
        let (out, n) = renumber_play_order(ncx);
        assert_eq!(n, 1);
        assert!(out.contains(r#"playOrder="1""#), "{out}");
    }

    /// The dispatch level, which is where the fault actually was. `no_origin`
    /// can be a book's *only* playOrder fault — epubveri compares the origin as a
    /// string and the gaps numerically — so a book reporting nothing else got no
    /// proposal at all, while the repair below it had always been correct. Two
    /// shelf books were in that state.
    #[test]
    fn no_origin_alone_is_enough_to_propose_a_renumbering() {
        let ws = container(&[(
            "toc.ncx",
            r#"<navMap><navPoint playOrder="0"><content src="a.xhtml"/></navPoint></navMap>"#,
        )]);
        let mut report = Report::default();
        report.messages = vec![epubveri::report::Message {
            location: Some("toc.ncx".to_string()),
            params: vec!["0".to_string()],
            ..fixture("RSC-005", "ncx.play_order.no_origin")
        }];
        assert_eq!(
            ncx_play_order(&report, &ws).len(),
            1,
            "the missing origin is a fault on its own"
        );
    }

    #[test]
    fn an_ncx_that_will_not_parse_is_declined() {
        let (out, n) = renumber_play_order("<navMap><navPoint playOrder=\"1\">");
        assert_eq!(n, 0, "nothing is rewritten in a document we cannot read");
        assert_eq!(out, "<navMap><navPoint playOrder=\"1\">");
    }

    #[test]
    fn duplicate_id_keeps_first_and_renames_the_rest() {
        let t = r#"<a id="dup"/><b id="dup"/><c id="dup"/>"#;
        let out =
            rename_later_id_occurrences(t, "dup", &["dup-2".to_string(), "dup-3".to_string()]);
        assert_eq!(out, r#"<a id="dup"/><b id="dup-2"/><c id="dup-3"/>"#);
    }

    #[test]
    fn duplicate_id_does_not_match_a_longer_attribute_or_value() {
        // `xid="dup"` (not an id attr) and `id="duplicate"` (different value) untouched.
        let t = r#"<a xid="dup"/><b id="dup"/><c id="duplicate"/><d id="dup"/>"#;
        let out = rename_later_id_occurrences(t, "dup", &["dup-2".to_string()]);
        assert_eq!(
            out,
            r#"<a xid="dup"/><b id="dup"/><c id="duplicate"/><d id="dup-2"/>"#
        );
    }

    #[test]
    fn duplicate_id_new_values_avoid_existing_ids() {
        // If `dup-2` already exists, make_unique must skip to `dup-3`.
        let mut used: HashSet<String> = ["dup".into(), "dup-2".into()].into_iter().collect();
        let new = make_unique("dup".to_string(), &used);
        used.insert(new.clone());
        assert_eq!(new, "dup-3");
    }

    #[test]
    fn doctype_span_stops_at_the_declaration_not_a_body_bracket() {
        // A footnote [1] in the body must not extend the DOCTYPE (the bracket-bug lesson).
        let t = "<!DOCTYPE html PUBLIC \"x\" \"y\">\n<html><body><p>note [1]</p></body></html>";
        let span = doctype_span(t).expect("span");
        assert_eq!(&t[span], "<!DOCTYPE html PUBLIC \"x\" \"y\">");
    }

    #[test]
    fn doctype_span_includes_a_real_internal_subset() {
        let t = "<!DOCTYPE html [ <!ENTITY nbsp \"&#160;\"> ]>\n<html/>";
        let span = doctype_span(t).expect("span");
        assert!(
            t[span].ends_with("]>"),
            "the subset is part of the declaration"
        );
    }

    #[test]
    fn epub3_obsolete_reduces_to_html5_doctype() {
        let t = "<?xml version=\"1.0\"?>\n<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\" \"http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd\">\n<html/>";
        let span = doctype_span(t).unwrap();
        let out = format!("{}<!DOCTYPE html>{}", &t[..span.start], &t[span.end..]);
        assert!(out.contains("<!DOCTYPE html>\n<html/>"));
        assert!(!out.contains("PUBLIC"));
    }

    #[test]
    fn malformed_xhtml11_is_recognized_when_it_names_1_1() {
        // Missing a slash — clearly intends 1.1, not the exact recognized string.
        assert!(is_malformed_xhtml11(
            "<!DOCTYPE html PUBLIC \"-//W3C/DTD XHTML 1.1//EN\" \"http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd\">"
        ));
    }

    #[test]
    fn xhtml_1_0_is_not_treated_as_malformed_1_1() {
        // The corpus case: XHTML 1.0 Strict is a DIFFERENT DTD — must be declined.
        assert!(!is_malformed_xhtml11(
            "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Strict//EN\" \"http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd\">"
        ));
    }

    #[test]
    fn bare_html5_doctype_in_epub2_is_declined() {
        assert!(!is_malformed_xhtml11("<!DOCTYPE html>"));
    }

    #[test]
    fn exact_xhtml11_identifier_is_not_flagged_as_malformed() {
        // If it already carries the recognized string, there's nothing to canonicalize.
        assert!(!is_malformed_xhtml11(
            "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\" \"http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd\">"
        ));
    }

    #[test]
    fn malformed_xhtml11_with_internal_subset_is_declined() {
        // Canonicalizing would drop the subset's declarations.
        assert!(!is_malformed_xhtml11(
            "<!DOCTYPE html PUBLIC \"-//W3C/DTD XHTML 1.1//EN\" \"x\" [ <!ENTITY foo \"bar\"> ]>"
        ));
    }

    #[test]
    fn missing_semicolon_maps_a_known_entity_to_its_character() {
        let out = replace_unterminated_entity("a&nbsp b", "nbsp", "\u{00A0}");
        assert_eq!(out, "a\u{00A0} b");
    }

    #[test]
    fn missing_semicolon_leaves_a_correct_reference_alone() {
        // The terminated `&nbsp;` must not be touched when repairing `&nbsp`.
        let out = replace_unterminated_entity("x&nbsp;y&nbsp z", "nbsp", "\u{00A0}");
        assert_eq!(out, "x&nbsp;y\u{00A0} z");
    }

    #[test]
    fn missing_semicolon_does_not_touch_a_longer_entity_name() {
        // `&notin;` starts with `not` but is a different, complete entity.
        let out = replace_unterminated_entity("p&notin;q", "not", "\u{00AC}");
        assert_eq!(out, "p&notin;q");
    }

    #[test]
    fn missing_semicolon_repairs_at_end_of_text() {
        let out = replace_unterminated_entity("ends with&nbsp", "nbsp", "\u{00A0}");
        assert_eq!(out, "ends with\u{00A0}");
    }

    #[test]
    fn missing_semicolon_repairs_every_unterminated_occurrence() {
        let out = replace_unterminated_entity("&nbsp and&nbsp and &nbsp!", "nbsp", "\u{00A0}");
        assert_eq!(out, "\u{00A0} and\u{00A0} and \u{00A0}!");
    }

    #[test]
    fn predefined_entity_is_closed_not_substituted() {
        // `&amp` denotes `&`; substituting would re-introduce a bare delimiter,
        // so the repair is to add the missing `;`.
        assert_eq!(
            missing_semicolon_replacement("amp").as_deref(),
            Some("&amp;")
        );
        let out = replace_unterminated_entity("Tom &amp Jerry", "amp", "&amp;");
        assert_eq!(out, "Tom &amp; Jerry");
    }

    #[test]
    fn mapped_entity_replacement_is_the_character() {
        assert_eq!(missing_semicolon_replacement("mdash").as_deref(), Some("—"));
    }

    /// `&emsp;` is outside the 117 names the table once held: *On Küçük Zenci*
    /// after epublift's upgrade carried 12 of them, fatal, and none was mapped.
    #[test]
    fn an_entity_from_the_whole_xhtml_table_is_mapped() {
        let doc = "<html xmlns=\"http://www.w3.org/1999/xhtml\"><body><p>a&emsp;b&emsp;c</p></body></html>";
        let mut ws = container(&[("OEBPS/ch.xhtml", doc)]);
        let mut m = fixture("RSC-016", "htm.entity.undeclared");
        m.severity = Severity::Fatal;
        m.location = Some("OEBPS/ch.xhtml".to_string());
        m.params = vec!["emsp".to_string()];
        let mut report = Report::default();
        report.messages.push(m.clone());
        report.messages.push(m);
        let fix = html_entities(&report, &ws)
            .into_iter()
            .next()
            .expect("proposed");
        fix.apply(&mut ws);
        assert_eq!(
            ws.get_text("OEBPS/ch.xhtml").unwrap(),
            doc.replace("&emsp;", "\u{2003}")
        );
        assert_eq!(
            missing_semicolon_replacement("emsp").as_deref(),
            Some("\u{2003}")
        );
    }

    /// An HTML5-only name is not an XHTML DTD entity: never guessed.
    #[test]
    fn an_html5_only_entity_is_declined() {
        let doc =
            "<html xmlns=\"http://www.w3.org/1999/xhtml\"><body><p>a&NewLine;b</p></body></html>";
        let ws = container(&[("OEBPS/ch.xhtml", doc)]);
        let mut m = fixture("RSC-016", "htm.entity.undeclared");
        m.location = Some("OEBPS/ch.xhtml".to_string());
        m.params = vec!["NewLine".to_string()];
        let mut report = Report::default();
        report.messages.push(m);
        assert!(html_entities(&report, &ws).is_empty());
        assert_eq!(missing_semicolon_replacement("NewLine"), None);
    }

    /// Our own parser declares from the same table, so a structural fixer can
    /// read an EPUB 2 document that uses one of the newer names.
    #[test]
    fn prepared_doc_declares_an_entity_from_the_whole_table() {
        let doc = NBSP_DOC.replace("&mdash;", "&emsp;");
        assert!(
            parse_xml(&doc).is_none(),
            "precondition: raw doc does not parse"
        );
        let prepared = prepare_content_doc(&doc);
        assert!(prepared.parse().is_some(), "{}", prepared.working);
    }

    #[test]
    fn unrecognized_name_is_declined() {
        // Not in the table and not predefined — never guessed.
        assert!(missing_semicolon_replacement("Jerry").is_none());
    }

    /// A spine that lists `ch1` twice — the Kindle→EPUB conversion artifact.
    const DUPE_OPF: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="uid">
  <manifest>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="ch2" href="ch2.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
    <itemref idref="ch2"/>
    <itemref idref="ch1"/>
  </spine>
</package>"#;

    #[test]
    fn duplicate_itemref_keeps_the_first_and_drops_the_repeat() {
        let edits = compute_duplicate_itemref_edits(DUPE_OPF, "ch1").expect("fix");
        assert_eq!(edits.len(), 1);
        let out = apply_edits(DUPE_OPF, edits);
        // The kept entry is the FIRST: ch1 must still precede ch2.
        let ch1 = out.find("idref=\"ch1\"").expect("ch1 survives");
        let ch2 = out.find("idref=\"ch2\"").expect("ch2 untouched");
        assert!(ch1 < ch2, "the first occurrence is the one kept");
        assert_eq!(out.matches("idref=\"ch1\"").count(), 1, "no repeat left");
    }

    #[test]
    fn duplicate_itemref_declines_a_stale_finding() {
        assert!(compute_duplicate_itemref_edits(DUPE_OPF, "ch2").is_none());
    }

    /// An absent `linear` means `yes`, so these two entries really are the same
    /// entry and the repeat may go.
    #[test]
    fn duplicate_itemref_treats_absent_linear_as_yes() {
        let opf = DUPE_OPF.replace(
            "<itemref idref=\"ch1\"/>\n    <itemref idref=\"ch2\"/>",
            "<itemref idref=\"ch1\" linear=\"yes\"/>\n    <itemref idref=\"ch2\"/>",
        );
        assert!(
            compute_duplicate_itemref_edits(&opf, "ch1").is_some(),
            "linear=\"yes\" and an absent linear are the same entry"
        );
    }

    /// One linear, one not, is an authored intent — not a duplicate to delete.
    #[test]
    fn duplicate_itemref_declines_when_linear_disagrees() {
        let opf = DUPE_OPF.replace(
            "<itemref idref=\"ch1\"/>\n  </spine>",
            "<itemref idref=\"ch1\" linear=\"no\"/>\n  </spine>",
        );
        assert!(
            compute_duplicate_itemref_edits(&opf, "ch1").is_none(),
            "in the reading order AND reachable out-of-line is deliberate"
        );
    }

    /// Dropping an itemref a `<meta refines>` points at would orphan metadata —
    /// a finding epubsana would have created itself.
    #[test]
    fn duplicate_itemref_declines_when_the_repeat_is_refined() {
        let opf = DUPE_OPF
            .replace(
                "<itemref idref=\"ch1\"/>\n  </spine>",
                "<itemref idref=\"ch1\" id=\"sp1\"/>\n  </spine>",
            )
            .replace(
                "<manifest>",
                "<metadata><meta refines=\"#sp1\" property=\"x\">v</meta></metadata>\n  <manifest>",
            );
        assert!(compute_duplicate_itemref_edits(&opf, "ch1").is_none());
    }

    /// Isolates the guard above: it is the `<meta refines>` that declines the
    /// fix, not the mere presence of an `id`. An unreferenced id is just a label
    /// on a repeat, and the repeat still goes.
    #[test]
    fn duplicate_itemref_with_an_unreferenced_id_is_still_dropped() {
        let opf = DUPE_OPF.replace(
            "<itemref idref=\"ch1\"/>\n  </spine>",
            "<itemref idref=\"ch1\" id=\"sp1\"/>\n  </spine>",
        );
        assert!(compute_duplicate_itemref_edits(&opf, "ch1").is_some());
    }

    #[test]
    fn linear_is_normalized_not_compared_raw() {
        let doc = parse_xml(DUPE_OPF).expect("parse");
        let irs = spine_itemrefs(&doc);
        assert_eq!(linear_of(&irs[0]), "yes", "absent linear defaults to yes");
    }

    /// A package with one dangling item (`gone`), one live chapter, and a cover
    /// meta naming a live image — enough to exercise the cascade and its guards.
    const OPF: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="uid">
  <metadata>
    <meta name="cover" content="cover-img"/>
  </metadata>
  <manifest>
    <item id="cover-img" href="cover.jpg" media-type="image/jpeg"/>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="gone" href="gone.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
    <itemref idref="gone"/>
  </spine>
</package>"#;

    fn dropping(opf: &str, id: &str) -> String {
        let (edits, _, _) = compute_dangling_item_edits(opf, id).expect("fix");
        apply_edits(opf, edits)
    }

    /// Sorted and unique, so the list reads as a set and a duplicate entry (the
    /// likely shape of a bad merge) fails rather than hides.
    #[test]
    fn handled_rules_is_a_sorted_set() {
        let rules = handled_rules();
        let mut sorted = rules.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(rules, sorted.as_slice());
    }

    /// A report carrying one `RSC-001` per named manifest id — the only part of
    /// a real report the dangling fixers read.
    /// A container whose package declares `version`, holding one stylesheet the
    /// finding names — the shape `fix.content_properties` acts on.
    fn properties_ws(version: &str) -> Workspace {
        let opf = format!(
            r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="{version}" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">x</dc:identifier></metadata>
  <manifest><item href="s.css" id="css" media-type="text/css"/></manifest>
  <spine toc="ncx"/>
</package>"#
        );
        container(&[
            (
                "META-INF/container.xml",
                r#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
            ),
            ("content.opf", &opf),
            ("s.css", "@font-face{src:url(res:///system/fonts/a.ttf)}"),
        ])
    }

    fn undeclared_property(doc: &str, prop: &str) -> Report {
        let mut report = Report::default();
        report.messages = vec![epubveri::report::Message {
            location: Some(doc.to_string()),
            params: vec![prop.to_string()],
            ..fixture("OPF-014", "opf.content_document.property_used_undeclared")
        }];
        report
    }

    #[test]
    fn properties_are_declared_on_an_epub3_package() {
        let ws = properties_ws("3.0");
        let fixes = content_properties(&undeclared_property("s.css", "remote-resources"), &ws);
        assert_eq!(fixes.len(), 1, "EPUB 3 is where the attribute belongs");
    }

    /// The existing list is split as epubcheck splits it, on XML whitespace
    /// only, so a token holding a no-break space is carried over as written
    /// rather than broken in two.
    #[test]
    fn a_manifest_href_in_another_unicode_form_finds_its_item() {
        let mut ws = properties_ws("3.0");
        let opf = ws
            .get_text("content.opf")
            .unwrap()
            .replace("href=\"s.css\"", &format!("href=\"{BOLUM_NFC}.css\""));
        ws.set_text("content.opf", opf);
        let doc = format!("{BOLUM_NFD}.css");
        ws.set_text(&doc, "x".into());
        let props = BTreeSet::from(["remote-resources".to_string()]);
        assert!(compute_properties_edit(&ws, "content.opf", &doc, &props).is_some());
    }

    #[test]
    fn an_existing_token_with_a_no_break_space_is_kept_whole() {
        let mut ws = properties_ws("3.0");
        let opf = ws
            .get_text("content.opf")
            .unwrap()
            .replace("id=\"css\"", "id=\"css\" properties=\"a\u{a0}b\"");
        ws.set_text("content.opf", opf);
        let props = BTreeSet::from(["remote-resources".to_string()]);
        let (_, before, after) =
            compute_properties_edit(&ws, "content.opf", "s.css", &props).unwrap();
        assert_eq!(before.as_deref(), Some("a\u{a0}b"));
        assert_eq!(after, "a\u{a0}b remote-resources");
    }

    /// The shelf's only regression on 2026-08-20: adding an EPUB 3 attribute to
    /// an EPUB 2 package cleared the OPF-014 and produced an RSC-005 in its
    /// place. `properties` does not exist in OPS 2.0.1, so there is no edit that
    /// repairs this book — declining is the whole repair.
    #[test]
    fn an_epub2_package_has_nowhere_to_declare_a_property() {
        let ws = properties_ws("2.0");
        let fixes = content_properties(&undeclared_property("s.css", "remote-resources"), &ws);
        assert!(fixes.is_empty(), "EPUB 2 has no properties attribute");
    }

    #[test]
    fn version_is_read_from_the_package_not_the_xml_declaration() {
        // The XML declaration's own `version="1.0"` sits above the package
        // element and must not be what the guard reads.
        let opf = r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0"/>"#;
        assert!(!is_epub2_package(opf));
        assert!(is_epub2_package(
            r#"<package xmlns="http://www.idpf.org/2007/opf" version="2.0"/>"#
        ));
        // A package we cannot read is not treated as EPUB 2 — declining there
        // would remove a repair on a guess.
        assert!(!is_epub2_package("<package/>"));
        assert!(!is_epub2_package("not xml at all"));
    }

    // Two navPoints naming the SAME document, which is the shape that matters:
    // the worst book on the shelf names one document from 28 of them.
    const SPACED_NCX: &str = r#"<?xml version="1.0"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">
  <navMap>
    <navPoint id="n1" playOrder="1"><navLabel><text>One</text></navLabel><content src="a b.xhtml"/></navPoint>
    <navPoint id="n2" playOrder="1"><navLabel><text>Two</text></navLabel><content src="a b.xhtml"/></navPoint>
    <navPoint id="n3" playOrder="2"><navLabel><text>Three</text></navLabel><content src="a b.xhtml#s2"/></navPoint>
    <navPoint id="n4" playOrder="3"><navLabel><text>Four</text></navLabel><content src="clean.xhtml"/></navPoint>
  </navMap>
</ncx>"#;

    fn encoded_ncx(srcs: &[&str]) -> String {
        let values: BTreeSet<String> = srcs.iter().map(|s| s.to_string()).collect();
        let edits = plan_src_encoding(SPACED_NCX, &values);
        apply_edits(SPACED_NCX, edits)
    }

    /// The worst book on the shelf names one document from 28 navPoints, so
    /// editing the first match only would leave 27 findings behind.
    #[test]
    fn every_content_element_carrying_the_value_is_encoded() {
        let out = encoded_ncx(&["a b.xhtml"]);
        // Both navPoints naming the document are edited. Editing only the first
        // match would leave 27 findings behind on the shelf's worst book, and the
        // count is what catches that — a `contains` check passes either way.
        assert_eq!(
            out.matches(r#"src="a%20b.xhtml""#).count(),
            2,
            "every element carrying the value, not the first"
        );
        assert!(
            !out.contains(r#"src="a b.xhtml""#),
            "no raw spelling survives"
        );
        // A src that merely shares a prefix is a different value and a different
        // finding, so it is left for its own report.
        assert!(
            out.contains(r#"src="a b.xhtml#s2""#),
            "the fragment-bearing src was not reported, so it is left alone"
        );
    }

    #[test]
    fn a_src_with_a_fragment_is_encoded_when_it_is_the_reported_value() {
        let out = encoded_ncx(&["a b.xhtml#s2"]);
        assert!(
            out.contains(r#"src="a%20b.xhtml#s2""#),
            "the fragment is preserved"
        );
        assert!(
            out.contains(r#"src="a b.xhtml""#),
            "the other src is untouched"
        );
    }

    #[test]
    fn a_src_without_spaces_is_never_touched() {
        assert!(plan_src_encoding(SPACED_NCX, &["clean.xhtml".to_string()].into()).is_empty());
    }

    #[test]
    fn an_unreported_src_is_left_alone() {
        // Only what epubveri flagged is encoded — the fixer never goes looking
        // for other spaces it could fix.
        let out = encoded_ncx(&["nothing here.xhtml"]);
        assert_eq!(out, SPACED_NCX, "no finding named it, so nothing changes");
    }

    #[test]
    fn an_unparseable_ncx_declines() {
        assert!(plan_src_encoding("<ncx><navMap>", &["a b.xhtml".to_string()].into()).is_empty());
    }

    fn report_with_dangling(ids: &[&str]) -> Report {
        let mut report = Report::default();
        report.messages = ids
            .iter()
            .map(|id| epubveri::report::Message {
                params: vec![id.to_string(), format!("{id}.xhtml")],
                ..fixture("RSC-001", "opf.manifest_item.missing_resource")
            })
            .collect();
        report
    }

    #[test]
    fn dangling_item_drops_the_item_and_cascades_into_the_spine() {
        let (_, spine_drops, cover_meta) = compute_dangling_item_edits(OPF, "gone").expect("fix");
        assert_eq!(spine_drops, 1, "the itemref naming it goes too");
        assert!(!cover_meta, "it is not the declared cover");

        let out = dropping(OPF, "gone");
        assert!(!out.contains("id=\"gone\""), "item dropped");
        assert!(
            !out.contains("idref=\"gone\""),
            "the OPF-049 we would have created is dropped in the same edit"
        );
        assert!(out.contains("id=\"ch1\"") && out.contains("idref=\"ch1\""));
    }

    #[test]
    fn dangling_cover_item_takes_its_cover_meta_with_it() {
        let (_, spine_drops, cover_meta) =
            compute_dangling_item_edits(OPF, "cover-img").expect("fix");
        assert_eq!(spine_drops, 0, "an image is not in the spine");
        assert!(cover_meta, "the meta that named it points at a hole now");

        let out = dropping(OPF, "cover-img");
        assert!(
            !out.contains("name=\"cover\""),
            "the dangling cover meta goes"
        );
        assert!(out.contains("id=\"ch1\""), "nothing else is touched");
    }

    /// A book shaped like the one that produced the shelf's only regression:
    /// `cover.jpg` is absent, the manifest declares it, and `cover.xhtml` links
    /// to it. Both halves are asserted together on purpose — a guard that
    /// declines everything would pass the first assertion alone, and the pair is
    /// what shows the decline is caused by the reference and nothing else.
    #[test]
    fn a_dangling_item_something_still_links_to_is_declined() {
        const CONTAINER: &str = r#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container:1.0"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
        const PKG: &str = r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><manifest><item id="cover-img" href="images/cover.jpg" media-type="image/jpeg"/><item id="cov" href="cover.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="cov"/></spine></package>"#;

        let report = {
            let mut r = report_with_dangling(&[]);
            r.messages.push(epubveri::report::Message {
                params: vec!["cover-img".to_string(), "images/cover.jpg".to_string()],
                ..fixture("RSC-001", "opf.manifest_item.missing_resource")
            });
            r
        };

        let linking = container(&[
            ("META-INF/container.xml", CONTAINER),
            ("OEBPS/content.opf", PKG),
            (
                "OEBPS/cover.xhtml",
                r#"<html><body><img src="images/cover.jpg" alt=""/></body></html>"#,
            ),
        ]);
        assert!(
            manifest_dangling_items(&report, &linking).is_empty(),
            "dropping the item would move RSC-001 to RSC-007, not clear it"
        );

        let orphan = container(&[
            ("META-INF/container.xml", CONTAINER),
            ("OEBPS/content.opf", PKG),
            (
                "OEBPS/cover.xhtml",
                r#"<html><body><p>no cover</p></body></html>"#,
            ),
        ]);
        assert_eq!(
            manifest_dangling_items(&report, &orphan).len(),
            1,
            "with nothing pointing at it the declaration is simply false, and droppable"
        );
    }

    /// The reference is resolved against the *referring* document's directory,
    /// so a link that climbs out of a subdirectory is still seen.
    #[test]
    fn a_reference_is_resolved_from_the_document_that_makes_it() {
        let ws = container(&[
            ("OEBPS/Text/ch1.xhtml", r#"<img src="../Images/x.png"/>"#),
            ("OEBPS/Images/other.png", "x"),
        ]);
        assert!(any_entry_references(&ws, "OEBPS/Images/x.png", "none"));
        assert!(!any_entry_references(&ws, "OEBPS/Text/x.png", "none"));
    }

    /// The manifest and the link spell the missing file in different Unicode
    /// forms, raw or escaped: still the same file, so still a reference.
    #[test]
    fn a_reference_in_another_unicode_form_is_still_a_reference() {
        let raw = format!(r#"<img src="images/{BOLUM_NFD}.png"/>"#);
        let escaped = r#"<img src="images/Bo%CC%88lu%CC%88m.png"/>"#;
        let target = format!("OEBPS/images/{BOLUM_NFC}.png");
        let ws = container(&[("OEBPS/a.xhtml", raw.as_str())]);
        assert!(any_entry_references(&ws, &target, "none"));
        let ws = container(&[("OEBPS/a.xhtml", escaped)]);
        assert!(any_entry_references(&ws, &target, "none"));
    }

    /// A link that percent-escapes the name still points at the entry: the guard
    /// must see it, or dropping the declaration trades RSC-001 for RSC-007.
    #[test]
    fn an_escaped_reference_is_still_a_reference() {
        let ws = container(&[
            ("OEBPS/a.xhtml", r#"<img src="images/my%20pic.jpg"/>"#),
            (
                "OEBPS/b.xhtml",
                r#"<img src="images/B%c3%b6l%c3%bcm.png"/>"#,
            ),
            ("OEBPS/c.xhtml", r#"<img src="images/Şekil%201.png"/>"#),
        ]);
        assert!(any_entry_references(
            &ws,
            "OEBPS/images/Şekil 1.png",
            "none"
        ));
        assert!(any_entry_references(&ws, "OEBPS/images/my pic.jpg", "none"));
        assert!(any_entry_references(&ws, "OEBPS/images/Bölüm.png", "none"));
        assert!(!any_entry_references(
            &ws,
            "OEBPS/images/my pic.png",
            "none"
        ));
    }

    /// The package document is excluded: its own manifest entry is what is being
    /// dropped, so letting it answer would veto every deletion.
    #[test]
    fn the_package_documents_own_declaration_does_not_count_as_a_reference() {
        let ws = container(&[("OEBPS/content.opf", r#"<item id="a" href="images/x.png"/>"#)]);
        assert!(any_entry_references(&ws, "OEBPS/images/x.png", "none"));
        assert!(!any_entry_references(
            &ws,
            "OEBPS/images/x.png",
            "OEBPS/content.opf"
        ));
    }

    /// The name appearing in prose, in a comment, or in a longer string is not a
    /// reference. The scan bounds itself to a whole quoted attribute value.
    #[test]
    fn a_bare_mention_of_the_filename_is_not_a_reference() {
        for body in [
            "<p>the file cover.jpg is missing</p>",
            "<!-- cover.jpg was here -->",
            r#"<p title="see cover.jpg for details">x</p>"#,
        ] {
            let ws = container(&[("OEBPS/a.xhtml", body)]);
            assert!(
                !any_entry_references(&ws, "OEBPS/cover.jpg", "none"),
                "not a reference: {body}"
            );
        }
    }

    /// A remote URL that happens to end in the same name names no container
    /// entry, and a fragment or query after the path does not hide one.
    #[test]
    fn a_remote_url_is_not_a_container_reference_but_a_query_does_not_hide_one() {
        let remote = container(&[(
            "OEBPS/a.xhtml",
            r#"<img src="https://example.com/images/x.png"/>"#,
        )]);
        assert!(!any_entry_references(&remote, "OEBPS/images/x.png", "none"));

        let queried = container(&[("OEBPS/a.xhtml", r#"<img src="images/x.png?v=2"/>"#)]);
        assert!(any_entry_references(&queried, "OEBPS/images/x.png", "none"));
    }

    #[test]
    fn dangling_item_declines_when_no_item_carries_the_id() {
        assert!(compute_dangling_item_edits(OPF, "no-such-id").is_none());
    }

    /// A book shaped like *Kutadgu Bilig*: two manifest items share `id`, one
    /// naming a font the container holds and one naming a font it does not.
    /// A first-match lookup deleted the present one, left the `RSC-001`
    /// standing and authored an `OPF-003`.
    ///
    /// The three assertions go together on purpose. The decline alone would
    /// pass with a guard that refuses everything; the second shows a unique id
    /// still works, and the third pins what the damage actually was — the
    /// surviving text still declares the resource that exists.
    #[test]
    fn a_duplicated_manifest_id_is_declined_rather_than_guessed() {
        let opf = OPF.replace(
            r#"<item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>"#,
            r#"<item id="dup" href="present.ttf" media-type="application/x-font-truetype"/>
    <item id="dup" href="absent.ttf" media-type="application/x-font-truetype"/>"#,
        );
        assert!(
            compute_dangling_item_edits(&opf, "dup").is_none(),
            "two items carry the id — which one the finding meant is not ours to guess"
        );
        assert!(
            compute_dangling_item_edits(&opf, "gone").is_some(),
            "an id that is still unique is unaffected by the guard"
        );
        assert!(
            dropping(&opf, "gone").contains(r#"href="present.ttf""#),
            "the resource the container really holds keeps its declaration"
        );
    }

    /// `<spine page-map="...">` names the dangling item. Dropping it cleared
    /// `RSC-001` and produced `OPF-063` on a real book — the nav guard's trade,
    /// at an attribute `spine_itemrefs` cannot see. `toc` is the same shape and
    /// is guarded on that argument, not on a measurement.
    #[test]
    fn a_spine_attribute_naming_the_dangling_item_declines_it() {
        for attr in ["page-map", "toc"] {
            let opf = OPF.replace("<spine>", &format!(r#"<spine {attr}="gone">"#));
            let doc = parse_xml(&opf).expect("parses");
            assert_eq!(
                spine_id_attr_refs(&doc),
                BTreeSet::from(["gone".to_string()]),
                "{attr} holds a manifest id and must be read as a reference"
            );

            const CONTAINER: &str = r#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container:1.0"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
            let ws = container(&[
                ("META-INF/container.xml", CONTAINER),
                ("OEBPS/content.opf", &opf),
            ]);
            let report = report_with_dangling(&["gone"]);
            assert!(
                manifest_dangling_items(&report, &ws).is_empty(),
                "{attr} would be left naming an id that no longer exists"
            );
        }
    }

    /// The guard reads those two attributes and not every attribute on
    /// `<spine>`: `id` is the element's own and names nothing in the manifest.
    #[test]
    fn other_spine_attributes_do_not_hold_back_a_deletion() {
        let opf = OPF.replace("<spine>", r#"<spine id="gone" toc="ncx">"#);
        let doc = parse_xml(&opf).expect("parses");
        assert_eq!(
            spine_id_attr_refs(&doc),
            BTreeSet::from(["ncx".to_string()]),
            "the spine's own id is not a manifest reference"
        );
    }

    /// A dangling item that is also the navigation document: dropping it would
    /// clear `RSC-001` and hand the book `opf.package.missing_nav_document`
    /// instead. Measured on a real book — the shelf's only self-inflicted
    /// finding — and the reason the fixer declines rather than trades.
    #[test]
    fn a_dangling_nav_item_is_declined() {
        let opf = OPF.replace(
            "<item id=\"gone\" href=\"gone.xhtml\"",
            "<item id=\"gone\" properties=\"nav\" href=\"gone.xhtml\"",
        );
        assert_eq!(nav_item_ids(&opf), BTreeSet::from(["gone".to_string()]));

        let report = report_with_dangling(&["gone"]);
        assert!(
            dangling_item_ids(&report, &opf, "content.opf", &container(&[])).is_empty(),
            "a declined deletion must not count against the spine guard either"
        );
    }

    /// `properties` is a token list. Neither a different property nor one that
    /// merely contains the letters makes an item the navigation document.
    #[test]
    fn nav_is_matched_as_a_token_not_a_substring() {
        // A no-break space does not split the list (epubveri 0.23, as in
        // epubcheck): `nav\u{a0}` is one unknown token, not `nav`.
        for props in [
            "mathml",
            "navigation",
            "scripted mathml",
            "nav\u{a0}",
            "mathml\u{a0}nav",
        ] {
            let opf = OPF.replace(
                "<item id=\"gone\" href=\"gone.xhtml\"",
                &format!("<item id=\"gone\" properties=\"{props}\" href=\"gone.xhtml\""),
            );
            assert!(
                nav_item_ids(&opf).is_empty(),
                "properties=\"{props}\" is not a navigation document"
            );
            let report = report_with_dangling(&["gone"]);
            assert_eq!(
                dangling_item_ids(&report, &opf, "content.opf", &container(&[])),
                BTreeSet::from(["gone"]),
                "so it is still droppable"
            );
        }
    }

    #[test]
    fn a_special_scheme_without_slashes_is_recognized_by_its_spelling() {
        for url in [
            "https:x", "https:/x", "HTTPS:x", " https:x", "http:x", "ftp:x", "ws:x", "wss:x",
            "file:x", "https:",
        ] {
            assert!(is_special_scheme_without_slashes(url), "{url}");
        }
        for url in [
            "https://x",
            " https://x",
            "file:///x",
            "x.png",
            "a/b:c.png",
            "mailto:x",
            "urn:x",
            "httpsx:y",
            "#https:x",
        ] {
            assert!(!is_special_scheme_without_slashes(url), "{url}");
        }
    }

    /// The manifest item named by the only itemref carries `href`; `extra` adds
    /// more manifest items, and `c1.xhtml`/`c2.xhtml` are in the container.
    fn fragment_book(href: &str, extra: &str) -> (Workspace, Report) {
        let opf = format!(
            r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><manifest><item id="a" href="c1.xhtml" media-type="application/xhtml+xml"/><item id="b" href="{href}" media-type="application/xhtml+xml"/>{extra}</manifest><spine><itemref idref="a"/><itemref idref="b"/></spine></package>"#
        );
        let ws = container(&[
            (
                "META-INF/container.xml",
                r#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container:1.0"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
            ),
            ("content.opf", opf.as_str()),
            ("c1.xhtml", "<html/>"),
            ("c2.xhtml", "<html/>"),
        ]);
        let mut report = Report::default();
        report.messages = vec![epubveri::report::Message {
            params: vec!["b".to_string(), href.to_string()],
            ..fixture("RSC-001", "opf.manifest_item.missing_resource")
        }];
        (ws, report)
    }

    /// `c2.xhtml#here` names no file, but the file is there. With a second item
    /// declaring it, no count rises when the spine entry goes, so rollback
    /// would keep a book that has lost a chapter from its reading order.
    #[test]
    fn a_fragment_href_whose_file_exists_is_declined() {
        let (ws, report) = fragment_book(
            "c2.xhtml#here",
            r#"<item id="bare" href="c2.xhtml" media-type="application/xhtml+xml"/>"#,
        );
        assert!(manifest_dangling_items(&report, &ws).is_empty());
    }

    /// macOS-made containers hold NFD names, and hrefs are usually NFC.
    #[test]
    fn a_fragment_href_finds_its_file_whatever_the_normalization() {
        let ws = container(&[("OEBPS/ce\u{301}.xhtml", "<html/>")]);
        assert!(dangling_href_is_declined(
            "c\u{e9}.xhtml#a",
            "OEBPS/content.opf",
            &ws
        ));
    }

    #[test]
    fn a_fragment_href_whose_file_is_absent_is_still_dropped() {
        let (ws, report) = fragment_book("gone.xhtml#a", "");
        assert_eq!(manifest_dangling_items(&report, &ws).len(), 1);
    }

    /// The spine guard counts only what would be proposed, as it does for nav.
    #[test]
    fn a_declined_dangling_href_does_not_count_against_the_spine_guard() {
        let (ws, report) = fragment_book("c2.xhtml#here", "");
        let opf = ws.get_text("content.opf").unwrap();
        assert!(dangling_item_ids(&report, &opf, "content.opf", &ws).is_empty());
        let (ws, report) = fragment_book("gone.xhtml#a", "");
        let opf = ws.get_text("content.opf").unwrap();
        assert_eq!(
            dangling_item_ids(&report, &opf, "content.opf", &ws),
            BTreeSet::from(["b"])
        );
    }

    #[test]
    fn a_dangling_item_in_a_special_scheme_without_slashes_is_declined() {
        let (ws, report) = fragment_book("https:gone.xhtml", "");
        assert!(manifest_dangling_items(&report, &ws).is_empty());
        let opf = ws.get_text("content.opf").unwrap();
        assert!(dangling_item_ids(&report, &opf, "content.opf", &ws).is_empty());
    }

    #[test]
    fn a_missing_image_in_a_special_scheme_without_slashes_is_declined() {
        let ws = css_book(b"p { background-image: url(https:x.png); }", &[]);
        let report = ws.detect().unwrap();
        assert!(
            report
                .messages
                .iter()
                .any(|m| m.rule == Some("css.url.missing_resource"))
        );
        assert!(css_missing_image(&report, &ws).is_empty());
    }

    #[test]
    fn a_missing_font_in_a_special_scheme_without_slashes_is_declined() {
        let ws = css_book(
            b"@font-face { font-family: f; src: url(https:no.ttf); }",
            &[],
        );
        let report = ws.detect().unwrap();
        assert!(
            report
                .messages
                .iter()
                .any(|m| m.rule == Some("css.font_face.missing_target"))
        );
        assert!(font_face_missing_target(&report, &ws).is_empty());
    }

    #[test]
    fn a_guide_fragment_in_a_special_scheme_without_slashes_is_declined() {
        let opf = FRAG_OPF.replace(
            "Text/ch1.html#filepos16691",
            "https:Text/ch1.html#filepos16691",
        );
        let f = flagged(&[(
            "filepos16691",
            resolve(
                &dir_of("OEBPS/content.opf"),
                "https:Text/ch1.html#filepos16691",
            )
            .as_str(),
        )]);
        assert!(compute_guide_fragment_edits(&opf, "OEBPS/content.opf", &f).is_none());
    }

    /// It keeps its place in the guide: a reference we decline is not dangling
    /// for the "does the whole guide go?" question either.
    #[test]
    fn a_guide_reference_in_a_special_scheme_without_slashes_is_left_in_place() {
        let opf = GUIDE_OPF.replace("cover.xhtml", "https:cover.xhtml");
        let ws = container(&[("content.opf", opf.as_str())]);
        let message = |href: &str| epubveri::report::Message {
            params: vec![href.to_string()],
            location: Some("content.opf".to_string()),
            ..fixture("RSC-007", "opf.guide.reference_missing_resource")
        };
        let mut report = Report {
            messages: vec![message("https:cover.xhtml")],
            ..Report::default()
        };
        assert!(guide_dangling_references(&report, &ws).is_empty());

        report.messages.push(message("gone.html"));
        let fixes = guide_dangling_references(&report, &ws);
        assert_eq!(fixes.len(), 1);
        assert!(!fixes[0].title.contains("https:"), "{}", fixes[0].title);
    }

    #[test]
    fn spine_survives_when_a_live_itemref_remains() {
        let dangling = BTreeSet::from(["gone"]);
        assert!(spine_survives_dangling_drops(OPF, &dangling));
    }

    /// The guard is per book, not per fix, and this is why: two dangling items
    /// with one spine entry each each pass an individual check and empty the
    /// spine together.
    #[test]
    fn spine_does_not_survive_when_every_entry_is_dangling() {
        let opf = OPF.replace("<itemref idref=\"ch1\"/>", "<itemref idref=\"gone2\"/>");
        let dangling = BTreeSet::from(["gone", "gone2"]);
        assert!(
            !spine_survives_dangling_drops(&opf, &dangling),
            "a spine-less EPUB is not a repaired book — decline instead"
        );
    }

    /// An itemref naming nothing at all also dies, so it counts against survival
    /// even though a *different* fixer drops it.
    #[test]
    fn spine_survival_counts_pre_existing_dangling_itemrefs_too() {
        let opf = OPF.replace("<itemref idref=\"ch1\"/>", "<itemref idref=\"never\"/>");
        assert!(!spine_survives_dangling_drops(
            &opf,
            &BTreeSet::from(["gone"])
        ));
    }

    #[test]
    fn dangling_itemref_drops_only_its_own_entry() {
        let opf = OPF.replace("<itemref idref=\"gone\"/>", "<itemref idref=\"never\"/>");
        let edits = compute_dangling_itemref_edits(&opf, "never").expect("fix");
        assert_eq!(edits.len(), 1);
        let out = apply_edits(&opf, edits);
        assert!(!out.contains("idref=\"never\""));
        assert!(
            out.contains("idref=\"ch1\""),
            "the reading order keeps its place"
        );
    }

    #[test]
    fn dangling_itemref_declines_when_no_entry_carries_the_idref() {
        assert!(compute_dangling_itemref_edits(OPF, "no-such-id").is_none());
    }

    /// The two fixers never contend for the same `<itemref>` — the cascade only
    /// touches idrefs whose item exists at plan time, the OPF-049 fixer only
    /// idrefs already absent from the manifest. Plan-once is sound because the
    /// sets are disjoint, not because we got lucky.
    #[test]
    fn the_two_dangling_fixers_touch_disjoint_itemrefs() {
        let opf = OPF.replace(
            "<itemref idref=\"ch1\"/>",
            "<itemref idref=\"ch1\"/>\n    <itemref idref=\"never\"/>",
        );
        let (cascade, _, _) = compute_dangling_item_edits(&opf, "gone").expect("fix");
        let standalone = compute_dangling_itemref_edits(&opf, "never").expect("fix");
        for a in &cascade {
            for b in &standalone {
                assert!(
                    a.range.end <= b.range.start || b.range.end <= a.range.start,
                    "the two fixers' edits must never overlap"
                );
            }
        }
    }

    // ── fix.manifest_item_restore ───────────────────────────────────────────

    const RESTORE_NAV: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>Nav</title></head>
<body><nav epub:type="toc"><ol><li><a href="t/c1.xhtml">One</a></li></ol></nav></body></html>"#;

    fn restore_chapter(body: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Chapter</title></head><body>{body}</body></html>"#
        )
    }

    /// An EPUB 3 book shaped like the one reported on MobileRead: the spine
    /// lists `c1` then `idref`, the manifest lists only `c1` and the nav, and
    /// `extra` entries sit in the container unlisted. `metadata_extra` goes
    /// into `<metadata>`.
    fn restore_book(idref: &str, metadata_extra: &str, extra: &[(&str, &str)]) -> Workspace {
        let opf = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<package version="3.0" unique-identifier="BookId" xmlns="http://www.idpf.org/2007/opf">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="BookId">urn:uuid:11111111-2222-3333-4444-555555555555</dc:identifier>
    <dc:title>t</dc:title>
    <dc:language>en</dc:language>
    <meta property="dcterms:modified">2026-11-29T00:00:00Z</meta>{metadata_extra}
  </metadata>
  <manifest>
    <item id="c1" href="t/c1.xhtml" media-type="application/xhtml+xml"/>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
  </manifest>
  <spine>
    <itemref idref="c1"/>
    <itemref idref="{idref}"/>
  </spine>
</package>"#
        );
        let chapter = restore_chapter("<p>one</p>");
        let mut files: Vec<(&str, &str)> = vec![
            ("META-INF/container.xml", CONTAINER_XML),
            ("content.opf", &opf),
            ("nav.xhtml", RESTORE_NAV),
            ("t/c1.xhtml", &chapter),
        ];
        files.extend_from_slice(extra);
        container(&files)
    }

    const CONTAINER_XML: &str = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;

    /// The idrefs this book offers for a restore before any trial.
    fn candidate_idrefs(ws: &Workspace) -> Vec<String> {
        let report = ws.detect().unwrap();
        let opf = ws.get_text("content.opf").unwrap();
        let idrefs: BTreeSet<String> = report
            .messages
            .iter()
            .filter(|m| m.rule == Some("opf.spine.itemref_idref_not_in_manifest"))
            .filter_map(|m| m.params.first().cloned())
            .collect();
        restore_candidates(&report, ws, "content.opf", &opf, &idrefs)
            .into_keys()
            .collect()
    }

    /// The fix ids `spine_dangling_itemrefs` proposes for this book.
    fn spine_fix_ids(ws: &Workspace) -> Vec<&'static str> {
        let report = ws.detect().unwrap();
        spine_dangling_itemrefs(&report, ws)
            .iter()
            .map(|f| f.fix_id)
            .collect()
    }

    /// The reported shape: the restore is proposed, the drop is not, and
    /// applying it leaves the book valid.
    #[test]
    fn a_dangling_itemref_whose_file_is_in_the_book_is_restored() {
        let c2 = restore_chapter("<p>two</p>");
        let mut ws = restore_book("c2.xhtml", "", &[("t/c2.xhtml", &c2)]);
        assert_eq!(spine_fix_ids(&ws), ["fix.manifest_item_restore"]);
        assert_eq!(candidate_idrefs(&ws), ["c2.xhtml"]);
        assert!(ws.detect().unwrap().errors() > 0);

        struct All;
        impl crate::Confirmer for All {
            fn decide(&mut self, _: &ProposedFix) -> crate::Decision {
                crate::Decision::Approve
            }
        }
        let run = crate::repair(
            &mut ws,
            crate::Goal::Valid,
            crate::Policy::AskEach,
            &mut All,
        )
        .unwrap();
        assert_eq!(run.errors_after, 0);
        assert_eq!(run.fatals_after, 0);
        let opf = ws.get_text("content.opf").unwrap();
        assert!(opf.contains(
            "    <item id=\"c1\" href=\"t/c1.xhtml\" media-type=\"application/xhtml+xml\"/>\n    \
             <item id=\"c2.xhtml\" href=\"t/c2.xhtml\" media-type=\"application/xhtml+xml\"/>\n"
        ));
        assert!(
            opf.contains("<itemref idref=\"c2.xhtml\"/>"),
            "the spine is untouched"
        );
    }

    /// Nothing unlisted: today's drop, unchanged.
    #[test]
    fn with_no_unlisted_file_the_itemref_is_dropped() {
        let ws = restore_book("c2.xhtml", "", &[]);
        assert_eq!(spine_fix_ids(&ws), ["fix.spine_dangling_itemref"]);
    }

    #[test]
    fn two_unlisted_files_with_the_name_decline_the_restore() {
        let c2 = restore_chapter("<p>two</p>");
        let ws = restore_book("c2.xhtml", "", &[("t/c2.xhtml", &c2), ("u/c2.xhtml", &c2)]);
        assert_eq!(spine_fix_ids(&ws), ["fix.spine_dangling_itemref"]);
        assert!(
            candidate_idrefs(&ws).is_empty(),
            "declined before the trial"
        );
    }

    /// `idref="c2"` and a file `c2.xhtml`: a stem match, declined in this version.
    #[test]
    fn a_name_without_its_extension_is_not_a_match() {
        let c2 = restore_chapter("<p>two</p>");
        let ws = restore_book("c2", "", &[("t/c2.xhtml", &c2)]);
        assert_eq!(spine_fix_ids(&ws), ["fix.spine_dangling_itemref"]);
        assert!(
            candidate_idrefs(&ws).is_empty(),
            "declined before the trial"
        );
    }

    /// XHTML bytes under a `.txt` name, so only the extension declines it.
    #[test]
    fn a_file_that_is_not_a_content_document_is_not_restored() {
        let c2 = restore_chapter("<p>two</p>");
        let ws = restore_book("c2.txt", "", &[("t/c2.txt", &c2)]);
        assert_eq!(spine_fix_ids(&ws), ["fix.spine_dangling_itemref"]);
        assert!(
            candidate_idrefs(&ws).is_empty(),
            "declined before the trial"
        );
    }

    #[test]
    fn a_file_that_does_not_parse_is_not_restored() {
        let ws = restore_book(
            "c2.xhtml",
            "",
            &[("t/c2.xhtml", "<html><body><p>two</body>")],
        );
        assert_eq!(spine_fix_ids(&ws), ["fix.spine_dangling_itemref"]);
        assert!(
            candidate_idrefs(&ws).is_empty(),
            "declined before the trial"
        );
    }

    /// `Bölüm2.xhtml` is a valid NCName, but its href would need encoding.
    #[test]
    fn a_non_ascii_name_is_not_restored() {
        let c2 = restore_chapter("<p>two</p>");
        let ws = restore_book("Bölüm2.xhtml", "", &[("t/Bölüm2.xhtml", &c2)]);
        assert_eq!(spine_fix_ids(&ws), ["fix.spine_dangling_itemref"]);
        assert!(
            candidate_idrefs(&ws).is_empty(),
            "declined before the trial"
        );
    }

    #[test]
    fn a_directory_with_a_space_is_not_restored() {
        let c2 = restore_chapter("<p>two</p>");
        let ws = restore_book("c2.xhtml", "", &[("my text/c2.xhtml", &c2)]);
        assert_eq!(spine_fix_ids(&ws), ["fix.spine_dangling_itemref"]);
        assert!(
            candidate_idrefs(&ws).is_empty(),
            "declined before the trial"
        );
    }

    /// Another element already carries the idref as an `id`: restoring would
    /// author a duplicate.
    #[test]
    fn an_idref_already_used_as_an_id_is_not_restored() {
        let c2 = restore_chapter("<p>two</p>");
        let ws = restore_book(
            "c2.xhtml",
            "\n    <dc:creator id=\"c2.xhtml\">A</dc:creator>",
            &[("t/c2.xhtml", &c2)],
        );
        assert_eq!(spine_fix_ids(&ws), ["fix.spine_dangling_itemref"]);
        assert!(
            candidate_idrefs(&ws).is_empty(),
            "declined before the trial"
        );
    }

    /// `2.xhtml` is the file's name but cannot be an id.
    #[test]
    fn an_idref_that_is_not_an_ncname_is_not_restored() {
        let c2 = restore_chapter("<p>two</p>");
        let ws = restore_book("2.xhtml", "", &[("t/2.xhtml", &c2)]);
        assert_eq!(spine_fix_ids(&ws), ["fix.spine_dangling_itemref"]);
        assert!(
            candidate_idrefs(&ws).is_empty(),
            "declined before the trial"
        );
    }

    /// A scripted chapter needs `properties="scripted"`, which the restore does
    /// not write: the trial sees the new finding and declines.
    #[test]
    fn a_restore_the_trial_finds_worse_is_declined() {
        let c2 = restore_chapter("<p>two</p><script>var a = 1;</script>");
        let ws = restore_book("c2.xhtml", "", &[("t/c2.xhtml", &c2)]);
        assert_eq!(spine_fix_ids(&ws), ["fix.spine_dangling_itemref"]);
        assert_eq!(
            candidate_idrefs(&ws),
            ["c2.xhtml"],
            "only the trial declines it"
        );
    }

    #[test]
    fn a_manifest_with_no_item_restores_nothing() {
        let c2 = restore_chapter("<p>two</p>");
        let ws = restore_book("c2.xhtml", "", &[("t/c2.xhtml", &c2)]);
        let report = ws.detect().unwrap();
        let opf = ws
            .get_text("content.opf")
            .unwrap()
            .replace(
                "<item id=\"c1\" href=\"t/c1.xhtml\" media-type=\"application/xhtml+xml\"/>",
                "",
            )
            .replace(
                "<item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>",
                "",
            );
        let idrefs = BTreeSet::from(["c2.xhtml".to_string()]);
        assert!(restorable_idrefs(&report, &ws, "content.opf", &opf, &idrefs).is_empty());
        assert_eq!(
            restorable_idrefs(
                &report,
                &ws,
                "content.opf",
                &ws.get_text("content.opf").unwrap(),
                &idrefs
            )
            .len(),
            1,
            "the same book with its items restores"
        );
    }

    #[test]
    fn href_from_package_walks_up_and_down() {
        assert_eq!(href_from_package("content.opf", "t/c.xhtml"), "t/c.xhtml");
        assert_eq!(
            href_from_package("OEBPS/content.opf", "OEBPS/Text/c.xhtml"),
            "Text/c.xhtml"
        );
        assert_eq!(
            href_from_package("OEBPS/content.opf", "Text/c.xhtml"),
            "../Text/c.xhtml"
        );
        assert_eq!(
            href_from_package("a/b/content.opf", "a/c/x.xhtml"),
            "../c/x.xhtml"
        );
    }

    fn restore_of(href: &str) -> Restore {
        Restore {
            entry: href.to_string(),
            href: href.to_string(),
        }
    }

    /// The first itemref has no earlier neighbour: the item goes before the one
    /// the next itemref names.
    #[test]
    fn a_restored_first_chapter_goes_before_the_next_ones_item() {
        let opf = "<package xmlns=\"http://www.idpf.org/2007/opf\"><manifest>\n  <item id=\"b\" href=\"b.xhtml\" media-type=\"application/xhtml+xml\"/>\n</manifest><spine><itemref idref=\"a.xhtml\"/><itemref idref=\"b\"/></spine></package>";
        let out = apply_edits(
            opf,
            restore_edits(opf, "a.xhtml", &restore_of("a.xhtml")).unwrap(),
        );
        assert!(out.contains(
            "\n  <item id=\"a.xhtml\" href=\"a.xhtml\" media-type=\"application/xhtml+xml\"/>\n  <item id=\"b\""
        ));
    }

    /// A prefixed package gets a prefixed item, and a one-line manifest no
    /// line break.
    #[test]
    fn a_restored_item_takes_its_neighbours_spelling() {
        let opf = "<opf:package xmlns:opf=\"http://www.idpf.org/2007/opf\"><opf:manifest><opf:item id=\"a\" href=\"a.xhtml\" media-type=\"application/xhtml+xml\"/></opf:manifest><opf:spine><opf:itemref idref=\"a\"/><opf:itemref idref=\"b.xhtml\"/></opf:spine></opf:package>";
        let out = apply_edits(
            opf,
            restore_edits(opf, "b.xhtml", &restore_of("b.xhtml")).unwrap(),
        );
        assert!(out.contains(
            "media-type=\"application/xhtml+xml\"/><opf:item id=\"b.xhtml\" href=\"b.xhtml\" media-type=\"application/xhtml+xml\"/></opf:manifest>"
        ));
    }

    /// Applied twice (a replay), the second call adds nothing.
    #[test]
    fn a_restore_does_not_add_the_item_twice() {
        let opf = "<package xmlns=\"http://www.idpf.org/2007/opf\"><manifest><item id=\"a.xhtml\" href=\"a.xhtml\" media-type=\"application/xhtml+xml\"/></manifest><spine><itemref idref=\"a.xhtml\"/></spine></package>";
        assert!(restore_edits(opf, "a.xhtml", &restore_of("a.xhtml")).is_none());
    }

    #[test]
    fn sanitize_leading_digit_uuid_gets_prefix() {
        assert_eq!(
            sanitize_ncname("51100e1e-b21d-4d41").as_deref(),
            Some("id_51100e1e-b21d-4d41")
        );
    }

    #[test]
    fn sanitize_brace_guid_strips_then_prefixes() {
        assert_eq!(
            sanitize_ncname("{0F5794B8-CFD9-448B}").as_deref(),
            Some("id_0F5794B8-CFD9-448B")
        );
    }

    #[test]
    fn sanitize_colon_stripped_keeps_letter_start() {
        assert_eq!(sanitize_ncname("np:1").as_deref(), Some("np1"));
    }

    #[test]
    fn sanitize_already_valid_is_unchanged() {
        assert_eq!(sanitize_ncname("chapter1").as_deref(), Some("chapter1"));
    }

    #[test]
    fn sanitize_keeps_name_chars_alphanumeric_would_drop() {
        // U+00B7 is an XML 1.0 extender and U+0301 a combining mark: both are
        // name characters, so a valid id must come back byte for byte.
        assert_eq!(sanitize_ncname("a\u{b7}b").as_deref(), Some("a\u{b7}b"));
        assert_eq!(sanitize_ncname("s\u{327}ik").as_deref(), Some("s\u{327}ik"));
    }

    #[test]
    fn sanitize_drops_letters_outside_the_xml_1_0_tables() {
        // U+0870 (Arabic, Unicode 14) is alphabetic but in no XML 1.0 table:
        // `is_alphanumeric` kept it and wrote an id the validator rejects.
        let out = sanitize_ncname("n\u{870}1").unwrap();
        assert_eq!(out, "n1");
        assert!(is_ncname(&out));
        // U+0903 is alphabetic to Rust but a combining mark to XML 1.0: it may
        // follow a letter, never start a name, so it earns the prefix.
        assert_eq!(sanitize_ncname("\u{903}x").as_deref(), Some("id_\u{903}x"));
    }

    #[test]
    fn sanitize_declines_when_nothing_usable() {
        assert_eq!(sanitize_ncname("{}"), None);
        assert_eq!(sanitize_ncname(":"), None);
    }

    #[test]
    fn make_unique_suffixes_on_collision() {
        let mut used = HashSet::new();
        used.insert("id_x".to_string());
        assert_eq!(make_unique("id_x".to_string(), &used), "id_x-2");
    }

    #[test]
    fn attr_occurrences_ignores_data_id() {
        let text = r#"<a data-id="5abc" id="5abc"/>"#;
        assert_eq!(attr_occurrences(text, "5abc"), 1);
    }

    #[test]
    fn replace_id_attr_preserves_quotes_and_spares_data_id() {
        let text = r#"<a data-id="5abc" id="5abc"/>"#;
        let out = replace_id_attr(text, "5abc", "id_5abc").unwrap();
        assert_eq!(out, r#"<a data-id="5abc" id="id_5abc"/>"#);
    }

    #[test]
    fn replace_id_attr_single_quotes() {
        let text = "<navPoint id='5abc'>";
        let out = replace_id_attr(text, "5abc", "id_5abc").unwrap();
        assert_eq!(out, "<navPoint id='id_5abc'>");
    }

    #[test]
    fn set_attr_value_rewrites_only_that_attribute() {
        let item = r#"<item id="c1" href="Text/ch 1.xhtml" media-type="application/xhtml+xml"/>"#;
        let out = set_attr_value(item, "href", "Text/ch%201.xhtml").unwrap();
        assert_eq!(
            out,
            r#"<item id="c1" href="Text/ch%201.xhtml" media-type="application/xhtml+xml"/>"#
        );
    }

    #[test]
    fn set_attr_value_ignores_a_name_that_only_ends_with_the_attribute() {
        // `xlink:href=` must not be mistaken for `href=`.
        let el = r#"<item xlink:href="a b.xhtml" href="c d.xhtml"/>"#;
        let out = set_attr_value(el, "href", "c%20d.xhtml").unwrap();
        assert_eq!(out, r#"<item xlink:href="a b.xhtml" href="c%20d.xhtml"/>"#);
    }

    #[test]
    fn insert_attr_adds_before_the_closing_bracket() {
        let item = r#"<item id="c1" href="c1.xhtml"/>"#;
        assert_eq!(
            insert_attr(item, "properties", "scripted").unwrap(),
            r#"<item id="c1" href="c1.xhtml" properties="scripted"/>"#
        );
    }

    #[test]
    fn dir_of_gives_resolve_its_base() {
        // `resolve` is epubveri's; what is ours is the base we hand it.
        let base = dir_of("OEBPS/Text/ch1.xhtml");
        assert_eq!(base, "OEBPS/Text");
        assert_eq!(
            resolve(&base, "../Styles/../Text/ch1.xhtml#p3"),
            "OEBPS/Text/ch1.xhtml"
        );
        assert_eq!(
            resolve(&dir_of("OEBPS/content.opf"), "Text/ch%201.xhtml"),
            "OEBPS/Text/ch 1.xhtml"
        );
        assert_eq!(resolve(&dir_of("content.opf"), "toc.ncx"), "toc.ncx");
    }

    #[test]
    fn title_fill_replaces_an_empty_title_and_escapes_the_text() {
        let doc = "<html><head><title></title></head><body/></html>";
        let edit = plan_title_fill(doc, "Tom & Jerry <1>").unwrap();
        assert_eq!(
            apply_edits(doc, vec![edit]),
            "<html><head><title>Tom &amp; Jerry &lt;1&gt;</title></head><body/></html>"
        );
    }

    #[test]
    fn title_fill_declines_when_the_title_already_has_text() {
        // Never overwrite real content, even if a stale finding says otherwise.
        let doc = "<html><head><title>Chapter 1</title></head><body/></html>";
        assert!(plan_title_fill(doc, "Something Else").is_none());
    }

    /// A `<title>` whose whole content is a NO-BREAK SPACE. epubcheck 5.3.0
    /// accepts it and epubveri stopped reporting it at 0.13.7 — the
    /// **error-severity** one of that release's four sites. This fixer's verb
    /// is overwrite rather than delete, so the old `trim()` predicate meant
    /// replacing a character the author typed with a title taken from the
    /// table of contents.
    ///
    /// The ordinary-space case is asserted with it: that one *is* empty to both
    /// tools, so a predicate that had simply stopped filling anything would
    /// pass the first assertion alone.
    #[test]
    fn title_fill_declines_a_title_holding_only_a_no_break_space() {
        let nbsp = "<html><head><title>\u{a0}</title></head><body/></html>";
        assert!(
            plan_title_fill(nbsp, "Chapter One").is_none(),
            "not empty — overwriting it would delete a rendered character"
        );
        let spaces = "<html><head><title>   </title></head><body/></html>";
        assert!(
            plan_title_fill(spaces, "Chapter One").is_some(),
            "XML whitespace still counts as empty"
        );
    }

    #[test]
    fn first_heading_is_collapsed_to_one_line() {
        let doc = "<html><body><h2>\n  Bölüm\n  Bir\n</h2></body></html>";
        assert_eq!(first_heading_text(doc).as_deref(), Some("Bölüm Bir"));
    }

    #[test]
    fn first_heading_declines_on_a_decorative_heading() {
        // A heading holding only an image names nothing — decline, don't invent.
        let doc = r#"<html><body><h1><img src="t.jpg"/></h1></body></html>"#;
        assert_eq!(first_heading_text(doc), None);
    }

    fn normalize(text: &str) -> Option<String> {
        plan_encoding_normalization(text).map(|edits| apply_edits(text, edits))
    }

    #[test]
    fn declared_charset_extracts_token() {
        assert_eq!(
            declared_charset("text/html; charset=utf-8").as_deref(),
            Some("utf-8")
        );
        assert_eq!(
            declared_charset("http://www.w3.org/1999/xhtml; charset=utf-8").as_deref(),
            Some("utf-8")
        );
        assert_eq!(declared_charset("text/html").as_deref(), None);
    }

    #[test]
    fn rewrites_bogus_http_equiv_to_charset_meta() {
        let doc = r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title><meta content="http://www.w3.org/1999/xhtml; charset=utf-8" http-equiv="Content-Type"/></head><body/></html>"#;
        let out = normalize(doc).unwrap();
        assert!(out.contains(r#"<meta charset="utf-8"/>"#));
        assert!(!out.to_ascii_lowercase().contains("http-equiv"));
    }

    #[test]
    fn collapses_two_encoding_metas_into_one() {
        let doc = r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><meta content="http://www.w3.org/1999/xhtml; charset=utf-8" http-equiv="Content-Type"/><meta content="text/html;charset=utf-8" http-equiv="content-type"/></head><body/></html>"#;
        let out = normalize(doc).unwrap();
        assert_eq!(out.matches(r#"<meta charset="utf-8"/>"#).count(), 1);
        assert!(!out.to_ascii_lowercase().contains("http-equiv"));
    }

    #[test]
    fn keeps_existing_charset_meta_and_drops_http_equiv() {
        let doc = r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><meta charset="utf-8"/><meta content="text/html;charset=utf-8" http-equiv="Content-Type"/></head><body/></html>"#;
        let out = normalize(doc).unwrap();
        assert_eq!(out.matches(r#"<meta charset="utf-8"/>"#).count(), 1);
        assert!(!out.to_ascii_lowercase().contains("http-equiv"));
    }

    #[test]
    fn declines_non_utf8_charset() {
        let doc = r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><meta content="text/html; charset=iso-8859-1" http-equiv="Content-Type"/></head><body/></html>"#;
        assert!(plan_encoding_normalization(doc).is_none());
    }

    #[test]
    fn declines_unparseable_document() {
        assert!(plan_encoding_normalization("<html><head><meta http-equiv=Content-Type").is_none());
    }

    #[test]
    fn opf_path_read_from_container() {
        let c = r#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
        assert_eq!(
            opf_path_from_container(c).as_deref(),
            Some("OEBPS/content.opf")
        );
    }

    #[test]
    fn unique_id_resolves_the_referenced_identifier() {
        let opf = r#"<package xmlns="http://www.idpf.org/2007/opf" unique-identifier="pub-id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="other">wrong</dc:identifier><dc:identifier id="pub-id">urn:uuid:ABC</dc:identifier></metadata></package>"#;
        assert_eq!(unique_id_from_opf(opf).as_deref(), Some("urn:uuid:ABC"));
    }

    /// epubcheck trims as Java does — XML whitespace only — so a no-break space
    /// is part of the identifier, and the `id` side is trimmed while
    /// `unique-identifier` is read as written.
    #[test]
    fn unique_id_trims_xml_whitespace_only() {
        let opf = "<package xmlns=\"http://www.idpf.org/2007/opf\" unique-identifier=\"pub-id\">\
                   <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\
                   <dc:identifier id=\" pub-id \"> urn:x\u{a0}</dc:identifier></metadata></package>";
        assert_eq!(unique_id_from_opf(opf).as_deref(), Some("urn:x\u{a0}"));
        let padded = opf.replace(
            "unique-identifier=\"pub-id\"",
            "unique-identifier=\"pub-id \"",
        );
        assert_eq!(unique_id_from_opf(&padded), None, "names no identifier");
        let nbsp_id = opf.replace("id=\" pub-id \"", "id=\"pub-id\u{a0}\"");
        assert_eq!(
            unique_id_from_opf(&nbsp_id),
            None,
            "a no-break space is kept"
        );
    }

    #[test]
    fn a_dtb_uid_differing_only_by_a_no_break_space_is_rewritten() {
        let container_xml = "<container><rootfiles><rootfile full-path=\"OEBPS/package.opf\"/></rootfiles></container>";
        let opf = "<package unique-identifier=\"pub-id\"><metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\
                   <dc:identifier id=\"pub-id\">urn:x</dc:identifier></metadata></package>";
        let ncx = "<ncx><head><meta name=\"dtb:uid\" content=\"urn:x\u{a0}\"/></head></ncx>";
        let ws = container(&[
            ("META-INF/container.xml", container_xml),
            ("OEBPS/package.opf", opf),
            ("OEBPS/toc.ncx", ncx),
        ]);
        let (_, old, new) = compute_dtb_uid_edit(&ws, "OEBPS/toc.ncx").expect("NCX-001 is real");
        assert_eq!((old.as_str(), new.as_str()), ("urn:x\u{a0}", "urn:x"));
        // And the package_identifier sync reads the same way.
        assert_eq!(ncx_uid_syncs(&ws, "urn:x").len(), 1);
    }

    #[test]
    fn find_dtb_uid_reads_current_content() {
        let ncx = r#"<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/"><head><meta name="dtb:uid" content="OLD-UID"/></head></ncx>"#;
        let (_, old) = find_dtb_uid_meta(ncx).unwrap();
        assert_eq!(old, "OLD-UID");
    }

    #[test]
    fn set_content_attr_swaps_value_and_keeps_other_attrs() {
        let el = r#"<meta name="dtb:uid" content="OLD" scheme="uuid"/>"#;
        let out = set_content_attr(el, "NEW").unwrap();
        assert_eq!(out, r#"<meta name="dtb:uid" content="NEW" scheme="uuid"/>"#);
    }

    #[test]
    fn set_content_attr_single_quotes() {
        let el = "<meta name='dtb:uid' content='OLD'/>";
        assert_eq!(
            set_content_attr(el, "NEW").as_deref(),
            Some("<meta name='dtb:uid' content='NEW'/>")
        );
    }

    /// Apply the wrapping the way the fixer does, so these tests exercise the
    /// real planner rather than a paraphrase of it.
    fn wrap_body_text(doc: &str) -> Option<String> {
        let spans = plan_body_text_wrapping(doc)?;
        let edits = spans
            .into_iter()
            .map(|r| MetaEdit {
                replacement: format!("<div>{}</div>", &doc[r.clone()]),
                range: r,
            })
            .collect();
        Some(apply_edits(doc, edits))
    }

    /// A `schema_violation` message, the way the grammar emits it: the message
    /// names the containing element and `params[0]` repeats it.
    ///
    /// The `kind` is required rather than defaulted, and that is deliberate —
    /// see [`schema`].
    fn schema_violation(kind: ViolationKind, text: &str, param: &str) -> epubveri::report::Message {
        schema(kind, text.to_string(), vec![param.to_string()])
    }

    /// An `element "X" is not allowed here` message, with the expected set the
    /// grammar lists after it.
    fn element_violation(element: &str, expected: &[&str]) -> epubveri::report::Message {
        let mut params = vec![element.to_string()];
        params.extend(expected.iter().map(|s| s.to_string()));
        schema(
            ViolationKind::ElementNotAllowed,
            format!("element \"{element}\" is not allowed here; expected one of …"),
            params,
        )
    }

    /// `element "X" has incomplete content` — the same defect as stray text,
    /// reported from the other end. Its own constructor rather than an
    /// `element_violation` with the text overwritten, because overwriting the
    /// text would leave the kind describing a different fault.
    fn incomplete_content(element: &str) -> epubveri::report::Message {
        schema(
            ViolationKind::IncompleteContent,
            format!("element \"{element}\" has incomplete content"),
            vec![element.to_string()],
        )
    }

    #[test]
    fn an_inline_element_the_grammar_wants_wrapped_is_matched() {
        assert!(is_misplaced_inline_element(&element_violation(
            "a",
            &["blockquote", "div", "p"]
        )));
        assert!(is_misplaced_inline_element(&element_violation(
            "br",
            &["div", "p"]
        )));
    }

    /// The decline that carries the most weight: XHTML 1.1 has no `figure`, so a
    /// `<div>` around one would move the violation rather than clear it.
    #[test]
    fn an_element_xhtml11_does_not_have_is_not_matched() {
        for el in ["figure", "figcaption", "section", "center", "li"] {
            assert!(
                !is_misplaced_inline_element(&element_violation(el, &["div", "p"])),
                "{el} must not be wrapped"
            );
        }
    }

    #[test]
    fn an_inline_element_is_not_matched_when_div_is_not_expected() {
        // Then the grammar objects to something other than block-level
        // placement, and a wrapper is not the repair.
        assert!(!is_misplaced_inline_element(&element_violation(
            "a",
            &["em", "strong"]
        )));
    }

    #[test]
    fn stray_text_in_a_blockquote_is_wrapped() {
        let doc = "<html><body><blockquote>quoted words</blockquote></body></html>";
        let out = wrap_body_text(doc).unwrap();
        assert!(
            out.contains("<blockquote><div>quoted words</div></blockquote>"),
            "{out}"
        );
    }

    /// The two containers must not fight: a `<blockquote>` is a block element,
    /// so it ends a run in `<body>`, and its own children are walked separately.
    #[test]
    fn a_blockquote_ends_the_body_run_and_is_walked_itself() {
        let doc = "<html><body>loose <blockquote>quoted</blockquote></body></html>";
        let out = wrap_body_text(doc).unwrap();
        assert!(out.contains("<div>loose</div>"), "the body run: {out}");
        assert!(
            out.contains("<blockquote><div>quoted</div></blockquote>"),
            "and the blockquote's own run: {out}"
        );
        assert_eq!(out.matches("<div>").count(), 2, "two runs, not one: {out}");
    }

    #[test]
    fn a_nested_blockquote_is_walked_too() {
        let doc =
            "<html><body><blockquote><blockquote>inner</blockquote></blockquote></body></html>";
        let out = wrap_body_text(doc).unwrap();
        assert_eq!(out.matches("<div>").count(), 1);
        assert!(
            out.contains("<blockquote><div>inner</div></blockquote>"),
            "{out}"
        );
    }

    /// `<ol>` wants an `<li>` and `<head>` wants a `<title>` — wrappers that
    /// assert what the content is. Only containers admitting a neutral `<div>`
    /// are in scope.
    #[test]
    fn a_container_that_needs_an_asserting_wrapper_is_not_touched() {
        let doc = "<html><body><ol>stray</ol></body></html>";
        let out = wrap_body_text(doc).unwrap();
        assert!(out.contains("<ol>stray</ol>"), "left alone: {out}");
        assert!(!WRAPPABLE_CONTAINERS.contains(&"ol"));
        assert!(!WRAPPABLE_CONTAINERS.contains(&"head"));
    }

    #[test]
    fn the_incomplete_content_message_triggers_only_for_wrappable_containers() {
        // The same defect, reported from the other end.
        for c in ["body", "blockquote"] {
            assert!(
                is_incomplete_container(&incomplete_content(c)),
                "{c} must trigger"
            );
        }
        for c in ["ol", "ul", "head"] {
            assert!(
                !is_incomplete_container(&incomplete_content(c)),
                "{c} must not"
            );
        }
    }

    #[test]
    fn text_and_an_inline_element_become_one_div() {
        let doc = "<html><body>\n  text <a href=\"x\">link</a>\n</body></html>";
        let out = wrap_body_text(doc).unwrap();
        assert!(
            out.contains("<div>text <a href=\"x\">link</a></div>"),
            "one run, one block: {out}"
        );
        assert_eq!(out.matches("<div>").count(), 1);
    }

    #[test]
    fn a_block_element_ends_the_run() {
        let doc =
            "<html><body><a href=\"x\">one</a><p>block</p><a href=\"y\">two</a></body></html>";
        let out = wrap_body_text(doc).unwrap();
        assert_eq!(out.matches("<div>").count(), 2, "two runs: {out}");
        assert!(out.contains("<p>block</p>"), "the block is untouched");
    }

    #[test]
    fn an_unknown_element_ends_the_run_and_is_left_alone() {
        let doc =
            "<html><body><a href=\"x\">one</a><figure><img src=\"i\"/></figure></body></html>";
        let out = wrap_body_text(doc).unwrap();
        assert_eq!(out.matches("<div>").count(), 1);
        assert!(
            out.contains("<figure><img src=\"i\"/></figure>"),
            "the figure is not wrapped: {out}"
        );
    }

    #[test]
    fn whitespace_inside_a_run_is_kept_and_around_it_is_left_outside() {
        let doc = "<html><body>\n\n  <a href=\"x\">one</a>  <b>two</b>\n\n</body></html>";
        let out = wrap_body_text(doc).unwrap();
        assert!(
            out.contains("\n\n  <div><a href=\"x\">one</a>  <b>two</b></div>\n\n"),
            "the run's own spacing survives, the surrounding indentation stays put: {out:?}"
        );
    }

    /// The finding this fixer used to have to itself now arrives inside
    /// `schema_violation`, so the match has to be narrow in two directions at
    /// once: the right kind of violation, and a container we can repair.
    #[test]
    fn only_stray_text_in_body_is_matched() {
        assert!(is_stray_text_in_body(&schema_violation(
            ViolationKind::StrayText,
            "stray text is not allowed directly in \"body\"; wrap it in an element",
            "body",
        )));

        // Right kind, wrong container: an <li> is the correct wrapper inside an
        // <ol>, and that asserts the text is a list item — a judgement.
        assert!(!is_stray_text_in_body(&schema_violation(
            ViolationKind::StrayText,
            "stray text is not allowed directly in \"ol\"; wrap it in an element",
            "ol",
        )));

        // Right container, wrong kind — the param alone would have matched.
        assert!(!is_stray_text_in_body(&schema_violation(
            ViolationKind::ElementNotAllowed,
            "element \"body\" is not allowed here",
            "body",
        )));

        // A sibling rule that is not a schema violation at all.
        let mut other = schema_violation(
            ViolationKind::StrayText,
            "stray text is not allowed directly in \"body\"; wrap it in an element",
            "body",
        );
        other.rule = Some("opf.content_document.empty_title");
        assert!(!is_stray_text_in_body(&other));
    }

    #[test]
    fn bare_text_is_wrapped_and_surrounding_whitespace_stays_put() {
        let doc = "<html><body>\n\n\nBiRiNCi BÖLÜM\n<p>x</p></body></html>";
        assert_eq!(
            wrap_body_text(doc).unwrap(),
            "<html><body>\n\n\n<div>BiRiNCi BÖLÜM</div>\n<p>x</p></body></html>"
        );
    }

    /// A no-break space is text to the grammar (epubveri 0.22, epubcheck). A
    /// commercial book ends every line `Stefan\u{a0}Zweig\u{a0}<p…>`; trimming
    /// it with Rust's `trim` left the trailing one outside the `<div>` as a new
    /// stray-text finding, ~2,100 of them in that book. A run of them alone is
    /// stray text too, and is wrapped like any other.
    #[test]
    fn a_no_break_space_is_text_and_stays_inside_the_wrapper() {
        let doc = "<html><body>\nStefan\u{a0}Zweig\u{a0}<p>x</p>\n\u{a0}\n<p>y</p></body></html>";
        assert_eq!(
            wrap_body_text(doc).unwrap(),
            "<html><body>\n<div>Stefan\u{a0}Zweig\u{a0}</div><p>x</p>\n<div>\u{a0}</div>\n<p>y</p></body></html>"
        );
    }

    /// The one that matters: `<body>` holds 7594 whitespace-only text nodes to
    /// 54 real ones on the corpus. Wrapping them would add thousands of empty
    /// `<div>`s per book.
    #[test]
    fn whitespace_between_elements_is_never_wrapped() {
        let doc = "<html><body>\n  <p>a</p>\n\n  <p>b</p>\n</body></html>";
        assert!(plan_body_text_wrapping(doc).unwrap().is_empty());
        assert_eq!(wrap_body_text(doc).unwrap(), doc);
    }

    /// `range()` is the source span but `text()` is decoded — measuring the trim
    /// against the decoded form would slice at the wrong offset here.
    #[test]
    fn entity_references_keep_their_source_width_and_survive_verbatim() {
        let doc = "<html><body>\n a &amp; b \n<p>x</p></body></html>";
        assert_eq!(
            wrap_body_text(doc).unwrap(),
            "<html><body>\n <div>a &amp; b</div> \n<p>x</p></body></html>"
        );
    }

    #[test]
    fn several_runs_in_one_body_are_all_wrapped() {
        let doc = "<html><body>one<p>x</p>two<p>y</p>three</body></html>";
        assert_eq!(
            wrap_body_text(doc).unwrap(),
            "<html><body><div>one</div><p>x</p><div>two</div><p>y</p><div>three</div></body></html>"
        );
    }

    #[test]
    fn text_nested_inside_a_block_is_not_our_business() {
        let doc = "<html><body><p>already wrapped</p></body></html>";
        assert!(plan_body_text_wrapping(doc).unwrap().is_empty());
    }

    #[test]
    fn a_document_without_a_body_declines() {
        assert!(plan_body_text_wrapping("<html><head/></html>").is_none());
    }

    #[test]
    fn a_document_that_does_not_parse_declines() {
        assert!(plan_body_text_wrapping("<html><body>unclosed").is_none());
    }

    // --- fix.anchor_name -------------------------------------------------

    fn drop_anchor_names(doc: &str) -> Option<String> {
        let spans = plan_anchor_name_drops(doc)?;
        let edits = spans
            .into_iter()
            .map(|range| MetaEdit {
                range,
                replacement: String::new(),
            })
            .collect();
        Some(apply_edits(doc, edits))
    }

    /// The shelf's shape, all 162 of them: the `id` already carries the value,
    /// so the `name` is a duplicate declaration and the fragment still resolves.
    #[test]
    fn a_redundant_anchor_name_is_dropped_with_its_whitespace() {
        let doc = r#"<html><body><a href="x.xhtml#f1" id="f1" name="f1">1</a></body></html>"#;
        assert_eq!(
            drop_anchor_names(doc).unwrap(),
            r#"<html><body><a href="x.xhtml#f1" id="f1">1</a></body></html>"#
        );
    }

    /// No `id` to fall back on: renaming `name` → `id` would have to prove the
    /// value is an NCName and unique, so the fixer leaves it for a human.
    #[test]
    fn an_anchor_name_without_an_id_is_declined() {
        let doc = r#"<html><body><a name="f1">1</a></body></html>"#;
        assert!(plan_anchor_name_drops(doc).unwrap().is_empty());
    }

    /// Two different values: dropping `name` breaks any `#fragment` targeting
    /// it, and an element cannot carry two ids.
    #[test]
    fn an_anchor_whose_id_and_name_differ_is_declined() {
        let doc = r#"<html><body><a id="a1" name="f1">1</a></body></html>"#;
        assert!(plan_anchor_name_drops(doc).unwrap().is_empty());
    }

    /// `name` is obsolete on `<a>`; on a form control it is the control's
    /// name and carries the submitted data. The fixer is `<a>`-only.
    #[test]
    fn a_name_on_another_element_is_never_touched() {
        let doc = r#"<html><body><input id="q" name="q"/></body></html>"#;
        assert!(plan_anchor_name_drops(doc).unwrap().is_empty());
    }

    #[test]
    fn several_anchors_in_one_document_are_all_dropped() {
        let doc = r#"<html><body><a id="a" name="a">1</a><a id="b" name="b">2</a></body></html>"#;
        assert_eq!(
            drop_anchor_names(doc).unwrap(),
            r#"<html><body><a id="a">1</a><a id="b">2</a></body></html>"#
        );
    }

    /// Attributes spread over lines: the deletion takes the run of whitespace
    /// in front of the attribute, so the tag reads as if it were never written.
    #[test]
    fn a_multiline_tag_keeps_its_shape() {
        let doc = "<html><body><a\n  id=\"f\"\n  name=\"f\">1</a></body></html>";
        assert_eq!(
            drop_anchor_names(doc).unwrap(),
            "<html><body><a\n  id=\"f\">1</a></body></html>"
        );
    }

    // --- fix.empty_lang --------------------------------------------------

    /// Apply the fixer with no book language available — the delete branch,
    /// which is what every pre-existing test below exercises.
    fn drop_empty_langs(doc: &str) -> Option<String> {
        Some(apply_edits(doc, plan_empty_lang_edits(doc, None)?))
    }

    /// Apply it with a book language, i.e. the filling branch on the root.
    fn fill_empty_langs(doc: &str, lang: &str) -> Option<String> {
        Some(apply_edits(doc, plan_empty_lang_edits(doc, Some(lang))?))
    }

    /// The shelf's whole population: an empty pair on the root element, with a
    /// book that declares one language. Both are filled, both keep their
    /// spelling, and the document ends up stating the language the book states.
    #[test]
    fn a_root_lang_is_filled_from_the_book_not_deleted() {
        let doc = r#"<html lang="" xml:lang=""><body>x</body></html>"#;
        assert_eq!(
            fill_empty_langs(doc, "tr").unwrap(),
            r#"<html lang="tr" xml:lang="tr"><body>x</body></html>"#
        );
    }

    /// Single quotes survive: only the value between them changes.
    #[test]
    fn filling_keeps_the_original_quote_character() {
        let doc = "<html lang=''><body>x</body></html>";
        assert_eq!(
            fill_empty_langs(doc, "en").unwrap(),
            "<html lang='en'><body>x</body></html>"
        );
    }

    /// Off the root there is an ancestor to inherit from, and an empty tag may
    /// have meant "not the book's language" — so it is deleted, never filled.
    #[test]
    fn a_non_root_empty_lang_is_still_deleted_even_with_a_book_language() {
        let doc = r#"<html lang="tr"><body><span lang="">x</span></body></html>"#;
        assert_eq!(
            fill_empty_langs(doc, "tr").unwrap(),
            r#"<html lang="tr"><body><span>x</span></body></html>"#
        );
    }

    /// With no usable book language the root falls back to the old behaviour.
    #[test]
    fn without_a_book_language_the_root_is_deleted_as_before() {
        let doc = r#"<html lang=""><body>x</body></html>"#;
        assert_eq!(
            drop_empty_langs(doc).unwrap(),
            r#"<html><body>x</body></html>"#
        );
    }

    #[test]
    fn a_language_tag_is_recognised_but_a_language_name_is_not() {
        assert!(is_language_tag("tr"));
        assert!(is_language_tag("en-US"));
        assert!(is_language_tag("zh-Hant-TW"));
        // The two shapes the corpus actually produces, both rejected.
        assert!(
            !is_language_tag("en_US"),
            "an underscore is not a separator"
        );
        assert!(!is_language_tag("turkish"), "a language name is not a tag");
        assert!(!is_language_tag(""), "and neither is nothing");
        assert!(
            !is_language_tag("e"),
            "a one-letter primary subtag is not one"
        );
    }

    /// The shelf's shape: both spellings on the same element, both empty.
    #[test]
    fn both_spellings_of_an_empty_lang_are_deleted() {
        let doc = r#"<html><body><p lang="" xml:lang="">x</p></body></html>"#;
        assert_eq!(
            drop_empty_langs(doc).unwrap(),
            "<html><body><p>x</p></body></html>"
        );
    }

    /// A malformed tag is a different defect: repairing it means guessing which
    /// language was meant, which is exactly what epubsana refuses to do.
    #[test]
    fn a_non_empty_language_tag_is_never_touched() {
        for doc in [
            r#"<html><body><p lang="en_US">x</p></body></html>"#,
            r#"<html><body><p lang="tr" xml:lang="tr">x</p></body></html>"#,
        ] {
            assert!(
                plan_empty_lang_edits(doc, None).unwrap().is_empty(),
                "{doc}"
            );
        }
    }

    /// Only the empty one goes, even when its sibling on the same element is a
    /// perfectly good tag.
    #[test]
    fn a_mixed_pair_loses_only_the_empty_half() {
        let doc = r#"<html><body><p lang="" xml:lang="tr">x</p></body></html>"#;
        assert_eq!(
            drop_empty_langs(doc).unwrap(),
            r#"<html><body><p xml:lang="tr">x</p></body></html>"#
        );
    }

    /// The finding decides, not the fixer's own reading of the document: a
    /// malformed value and a non-`lang` attribute must both fail the match.
    #[test]
    fn only_an_empty_lang_finding_is_matched() {
        let empty = |attr: &str, value: &str| {
            schema(
                ViolationKind::InvalidAttributeValue,
                format!("value of attribute \"{attr}\" is invalid: \"{value}\""),
                vec![attr.to_string(), value.to_string()],
            )
        };
        assert!(is_empty_lang(&empty("lang", "")));
        assert!(is_empty_lang(&empty("xml:lang", "")));
        assert!(!is_empty_lang(&empty("lang", "en_US")));
        // The cross-file one: renaming an id means moving every href="#…" that
        // targets it. Determinate in principle, not a local edit, not this fixer.
        assert!(!is_empty_lang(&empty("id", "06")));
    }

    /// Dropping an element takes the line break and indentation before it,
    /// but a no-break space there is text, and stays.
    #[test]
    fn a_dropped_element_takes_its_indent_but_not_a_no_break_space() {
        let text = "<a/>\n  <b/>";
        assert_eq!(with_leading_whitespace(text, 7..11), 4..11);
        let text = "<a/>\u{a0}\n <b/>";
        assert_eq!(with_leading_whitespace(text, 8..12), 6..12);
    }

    #[test]
    fn whitespace_only_span_is_none_but_real_text_is_trimmed() {
        assert_eq!(trimmed_span(0..3, "   "), None);
        assert_eq!(trimmed_span(10..17, "\n abc \n"), Some(12..15));
        assert_eq!(trimmed_span(0..2, "\u{a0}"), Some(0..2));
        assert_eq!(trimmed_span(0..5, " a\u{a0} "), Some(1..4));
    }
}
