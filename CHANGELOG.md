# Changelog

All notable changes to `epubsana` (and the `epubsana-wasm` bindings, which track
the same version) are documented here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.0.0/).
epubsana is pre-1.0, so breaking changes land as minor-version bumps (`0.x.0`),
per [Cargo's SemVer compatibility
rules](https://doc.rust-lang.org/cargo/reference/semver.html).

## [0.54.0] - 2026-12-20

### Changed

- epubveri 0.61.0 is the floor (and styloria 0.26.0, zip 9.10.0). It brings
  new findings, most of them EPUB 2 rules from OPF and OPS 2.0.1
  (SPEC-010 to SPEC-017), and reports a CSS2 `@font-face` descriptor outside
  OPS's list as an error. On the shelf and on epub-test-books v0.16.0, plan,
  outcomes and repaired bytes are unchanged; only findings move.

### Added

- `fix.ncx_dtb_uid_missing` (AutoSafe): an EPUB 2 NCX whose `<head>` has no
  `dtb:uid` meta (SPEC-016, `ncx.uid.missing`) gets one holding the package's
  unique identifier. Existing metas stay, a `name="uid"` meta with another
  value included. Declined when the package identifier is empty.
- `fix.rootfile_path_absolute` (AutoSafe): a `container.xml` rootfile
  `full-path` starting with `/` (RSC-026, `ocf.rootfile.path_absolute`) loses
  that `/`, which names the same file.
- `fix.css2_font_face_panose` (ConfirmNeeded): deletes `panose-1` from
  `@font-face` in an EPUB 2 style sheet (SPEC-012,
  `css.css2.font_face_descriptor`). No other descriptor is taken.
- `fix.guide_empty` (AutoSafe): deletes an EPUB 2 `<guide>` with no
  `<reference>` in it (RSC-005, `opf.package.schema_violation`).
- `fix.css2_invalid_value` (ConfirmNeeded): deletes a declaration whose value
  no CSS level has, so every reader drops it already: `font-style: bold`,
  `text-align: align-left`, `font-size: normal`, `text-indent: left` and their
  kin (CSS-008, `css.css2.value`).
- `fix.package_identifier_from_ncx` (ConfirmNeeded): a package with no
  `<dc:identifier>` (RSC-005, `opf.metadata.missing_identifier`) gets the one
  its NCX `dtb:uid` holds, under the id the package names.

On the shelf and epub-test-books v0.16.0 (2026-12-20), the six new fixes
change 76 books, none reverted, and no other finding rises. The 7 shelf books
that 0.53.0 made valid but epubveri 0.61.0 no longer passes end valid again,
and 27 more end valid.

### Fixed

- `fix.entity_missing_semicolon` no longer rewrites a name inside a comment,
  a processing instruction or a CDATA section, where it is text, not a
  reference. Before, `<![CDATA[&copy 2020]]>` became `©` whenever `&copy`
  was also reported in the file's text.

## [0.53.0] - 2026-12-18

### Changed

- epubveri 0.59.0 is the floor (and roxmltree 0.21.3). Five malformed-XML
  shapes that 0.58.0 called valid are now fatal: character references to a
  surrogate or above U+10FFFF, and a processing instruction whose target is
  `xml` in any case. No fix acts on them. On the shelf and on epub-test-books
  v0.14.0, findings, plan and outcomes are otherwise unchanged.
- Entries a fix rewrote or added are now compressed at deflate level 9, the
  level epublift packs books at, instead of 6. Entries no fix touched are still
  copied as they are.
- `scripts/preflight.sh` now runs `repair`, every fix approved, over the
  latest epub-test-books release and fails on a worse verdict, a new U+FFFD or
  a character that disappears (`examples/test_books.rs`).

### Fixed

- `fix.entity_missing_semicolon` no longer changes a link. Inside an attribute
  value, a name without its `;` is now repaired as an HTML parser reads it
  there: `href="…?id=7&lang=en"` becomes `…?id=7&amp;lang=en`, where it used to
  become `…?id=7〈=en` (`lang` is U+2329 in the XHTML 1 entity set). A legacy
  name that HTML still reads without `;` (`&copy`, `&nbsp`, …) and that is not
  followed by `=` is still replaced by its character. Text content is repaired
  as before. A file whose tags cannot be bounded is declined. Reported in
  ePubLift/epublift#81 (#11); epub-test-books sets #955 and #958 are its tests.

## [0.52.0] - 2026-12-10

### Added

- `fix.border_current_color` (AutoSafe) deletes `currentColor` from a border
  shorthand in an EPUB 2 style sheet: `border-top: currentColor none 0`
  becomes `border-top: none 0`. EPUB 2 style sheets are CSS2, which has no
  such keyword, and a border shorthand that leaves its colour out already
  takes the text colour, in CSS2 and CSS3 alike. So the rendering does not
  change. It declines `border-color: currentColor`, `outline`, and a value
  that would still not be CSS2 after the deletion.
- Four more repairs for EPUB 2 style sheets that go beyond CSS2, each writing
  the same thing in CSS2's terms:
  - `fix.css2_pseudo_element` (AutoSafe) writes `::before`, `::after`,
    `::first-line` and `::first-letter` with one colon. Every reader takes
    the one-colon form as the same pseudo-element.
  - `fix.css2_keyword` (AutoSafe) writes `grey` as `gray` (the same colour)
    and `overflow: unset` as `overflow: visible` (its initial value).
  - `fix.css2_charset_quotes` (AutoSafe) quotes `@charset utf-8;`, where the
    file is UTF-8 and so is every document of the book.
  - `fix.css2_unused_namespace` (ConfirmNeeded) deletes an `@namespace` rule
    whose prefix nothing in the style sheet names, such as calibre's
    `@namespace h`. It changes nothing a reader sees, but it deletes CSS, so
    it asks first.

### Changed

- epubveri 0.58.0 is the new floor. It reports what an EPUB 2 style sheet
  holds beyond CSS2 as an error (CSS-008, under twelve `css.css2.*` rule
  keys), so some EPUB 2 books that ended valid no longer do. No fixer reads
  these findings yet, and repairs do not change.

## [0.51.0] - 2026-12-09

### Added

- `fix.stray_end_tag` (AutoSafe) deletes an end tag that closes no element,
  such as the second `</div>` in `<div><p>One</p></div></div>`. The document
  is not well-formed XML, so a strict reader shows an error or the document cut
  short. Deleting the end tag changes no element and no text. It is deleted only
  where an HTML parser drops the same tag, so the result is also what the Sigil
  and calibre editors would build. A document with more than one such end tag
  is repaired in one step. It declines when anything earlier makes the two
  parsers differ, for example a self-closed `<div class="empty"/>` before the end
  tag (HTML leaves that div open). It also declines `</p>`, `</br>`, headings,
  table elements and formatting elements such as `</i>`. Reported by
  VirInvictus on #10; tested on sets epub-test-books built for it.

### Changed

- epubveri 0.57.0 and styloria 0.25.0 are the new floors. epubveri now tells
  which XML error each `*.malformed_xml` finding is (`Message.xml_error`); no
  fixer reads it yet, and repairs do not change.
- serde 1.0.230 (1.0.229 was yanked) and serde_json 1.0.157 (RUSTSEC-2026-0649,
  -0650, -0659; epubsana only writes JSON, it never parses it) in the lock.

## [0.50.0] - 2026-12-05

### Added

Three repairs for what a book gains when it is upgraded from EPUB 2 to EPUB 3
(epublift's note of 2026-12-04):

- `fix.is_attribute` deletes an `is` attribute whose value cannot be a custom
  element name, such as `is="s16"`. Such a name can never be defined, so the
  attribute never takes effect. It declines a book whose CSS reads the
  attribute and a document with a script. Applied without a question under
  `--auto-safe`.
- `fix.xsi_schema_location` deletes `xsi:schemaLocation`, a hint for XML Schema
  validators that no reader uses, in a namespace EPUB 3 reserves. Applied
  without a question under `--auto-safe`.
- `fix.url_host_trailing_dot` deletes the dot that ends a web link's host,
  usually the sentence's full stop (`http://www.example.org.`). The host is the
  same without it. It asks first.

### Changed

- epubsana is licensed under AGPL-3.0-only alone. Versions up to 0.49.0 were
  also offered under a commercial licence; that offer has ended, and those
  versions keep the terms they were released under. `LICENSE-COMMERCIAL.md` is
  gone from the repository, the release archives and the npm package.
- Pull requests are welcome under AGPL-3.0-only. Contributors keep their
  copyright and sign nothing (`CONTRIBUTING.md`).
- Requires epubveri 0.56.0 and styloria 0.24. Neither changes a repair: on the
  books we measure on, the findings, the fixes and the repaired files are the
  same as with epubveri 0.55.0.
- `fix.email_as_http_url` also takes an address written as a user name before
  the host, `http://info@example.com`, which EPUB 3 reports, when the link's text
  is that address. A browser opens such a link as the web site, so the proposal
  says so before it asks.
- `fix.css_direction_ltr` also deletes `direction: inherit`, `initial` and
  `unset`, which are `ltr` in a book where nothing sets another direction, and
  repairs a `style` attribute as well as a stylesheet. An attribute left empty
  stays as `style=""`.
- `fix.content_url_spaces` also percent-encodes the characters a URL does not
  allow in the path of a link or image reference, such as the brackets in
  `<a href="notes[1].htm">`. The encoded URL names the same file. A fragment,
  a query, a backslash and a `%` that starts no escape are left as they are.
  Reported by VirInvictus on #10.

## [0.49.0] - 2026-12-04

### Added

- `fix.link_target` deletes `target` from a link in an EPUB 2 book, where the
  attribute does not exist, and from an `<a>` with no `href` in EPUB 3, where it
  does nothing. The address and the text stay. A reader built on a browser may
  have opened the link in a new window and will now open it as it opens any
  other link, so it asks first. It declines a book whose CSS reads the
  attribute.
- `fix.text_nfc` writes EPUB 2 text in Unicode Normalization Form C, which EPUB 2
  requires: a `u` followed by a separate mark becomes `ü`. Unicode defines the
  two as the same text, so it is applied without a question under
  `--auto-safe`. It changes text, metadata and attributes that hold text, and
  declines a file where a file name, link, id or class would have to change, or
  where a character would be replaced by one that can look different.

epubveri reports these findings since 0.54.0, which epubsana took in 0.48.0.

### Fixed

- A fix that edited a chapter, or another markup file, holding a byte that is
  not UTF-8 replaced that byte with U+FFFD: `café` with its `é` in Latin-1 came
  back as `caf�`. The `RSC-028` error about the byte went away with it, so
  the report looked better. It happened in a file that declares UTF-8 and is
  not, and in one that declares another encoding when you declined the
  conversion to UTF-8 and approved another fix. Each such byte is now written
  back as it was, and `RSC-028` stays. A title or an identifier that holds such
  a byte is not copied. Affected: 0.1.0 to 0.48.0. If you repaired a book that
  had an `RSC-028` error, look for `�` in it, and repair the original again.

## [0.48.0] - 2026-12-04

### Fixed

- `fix.content_document_invalid_id` left behind the references that name an id
  without a `#`. Renaming `<th id="1a">` to `id_1a` kept `headers="1a"` on the
  table's cells, so a screen reader could no longer tell which header a cell
  belongs to, and no validator finding showed it. `headers`, a label's `for`,
  `aria-labelledby`, `aria-describedby` and the other HTML and WAI-ARIA
  attributes of that kind are now renamed in the same edit. An id that is also
  the `name` of an image map is left alone, since `usemap` follows the name.
  Affected: 0.7.0 to 0.47.0, in a book where you approved this fix. Found
  through the repair list of
  [bindery-cli](https://github.com/VirInvictus/bindery-cli)
  ([#10](https://github.com/veripublica/epubsana/issues/10)).

### Changed

- **epubveri 0.55.0** (was 0.51.1). It checks more of HTML, XHTML 1.1 and the
  EPUB specifications, so a book that ended valid before may now end with errors
  that were always in it. The two new ones most likely to be met in an EPUB 2
  book are a `target` attribute on a link and text that is not in Unicode
  Normalization Form C. epubsana does not repair either yet. On 574 real books
  the proposed fixes, their outcomes and the repaired files are the same as with
  0.47.0. See epubveri's
  [changelog](https://github.com/veripublica/epubveri/blob/main/CHANGELOG.md).
- Every proposal now names the `rule` of the finding it repairs. epubveri gave
  the last findings without one a key, so in the JSON report `rule` is now set
  for `NCX-001`, `CSS-001`, `CSS-004`, `HTM-046`, `OPF-035`, `OPF-043`,
  `OPF-050`, `OPF-054`, `OPF-099`, `SPEC-006`, `PKG-005`, `PKG-006`, `PKG-014`
  and `PKG-025`.
- A manifest item whose `href` is only a query or a fragment (`href="?x"`) is no
  longer dropped. epubveri now reports it as naming the package document, not as
  a missing file.

## [0.47.0] - 2026-11-29

### Added

- `fix.wbr_epub2` deletes a `<wbr>` from an EPUB 2 document. EPUB 2's XHTML
  1.1 has no such element, so each one is an error there; in EPUB 3 it is
  allowed and left alone. It holds no text, so deleting it leaves the text
  exactly as written. Writing a zero-width space instead would add a
  character, which search, copy and text-to-speech would read. What is lost is
  a place where a reader that honours `<wbr>` may wrap a long word or URL, so
  it asks first. It declines a `<wbr>` with an attribute or any content, and a
  document whose stylesheets could see the deletion. The case came from a
  reader on MobileRead.

### Changed

- `fix.nested_list_in_list` now reads a stylesheet's `@namespace` rules
  instead of declining the document, so it also reaches books whose
  stylesheets calibre wrote. No book we measure changes.

## [0.46.1] - 2026-11-29

### Changed

- Built with epubveri 0.51.2, zip 9.9.0, zlib-rs 0.6.9, crc32fast 1.5.6 and
  constant_time_eq 0.6.2 (the lock only; the epubveri floor stays 0.51.1).
  Proposals, outcomes and repaired files are unchanged on the books we
  measure.

## [0.46.0] - 2026-11-29

### Added

- `fix.manifest_item_restore` puts a lost manifest item back. When a spine
  `<itemref>` names an id no manifest item has (`Section0003.xhtml`), and the
  book still holds exactly one unlisted content document with that file name
  (`t/Section0003.xhtml`), it adds the item instead of dropping the itemref,
  so the chapter returns where the spine places it. An editor that lost one
  `<item>` while rewriting the OPF leaves books like this; the case came from
  a Sigil user on MobileRead. It asks first, and declines whenever the file
  name matches more than one file, or the restored book, tried on a copy,
  draws a finding it did not have before.

## [0.45.1] - 2026-11-29

### Fixed

- The wasm bindings' report (`Session.report()` and `Session.repair()`) now
  carry `data.rationale`, as the CLI's `--format json` has since 0.44.0; it
  was missing from the browser's copy of the envelope. A test now compares the
  browser's report with the CLI's JSON, field for field, so the two cannot
  drift apart again.

## [0.45.0] - 2026-11-29

### Changed

- **epubveri 0.51.1** (was 0.50.0), with styloria 0.23.2 (was 0.23.1). An
  `@import` that comes after a style rule is ignored by CSS, so epubveri no
  longer reports its missing target; no fixer acted on that finding. Nothing
  else a fixer reads changes: on the books we measure on, every proposal,
  outcome and repaired file is identical to 0.44.0's.
- The crate manifest no longer sets `homepage`, which only repeated
  `repository`; crates.io links the repository as before. The wasm package
  keeps it, for npm.

## [0.44.0] - 2026-11-22

### Added

- `--format json` carries each fix's rationale as `data.rationale`: why the
  repair is safe and what to check before approving it, the text the confirm
  prompt and `-v` show. A plugin that asks the reader can show it.

### Changed

- **The minimum supported Rust version is now 1.95** (was 1.88), in the
  library and the wasm bindings. The veripublica crates now share one
  minimum, so a single toolchain builds all of them; zip 9.8.1 needs 1.89 on
  its own.
- **epubveri 0.50.0** (was 0.49.0), with styloria 0.23.1 and zip 9.8.1 (was
  9.7.0), which fixes the file-header length checks when reading a ZIP.
  epubveri 0.50.0 accepts HTML's customizable `select` in EPUB 3. No rule a
  fixer reads changes: on the books we measure on, every finding, proposal,
  outcome and repaired file is identical to 0.43.0's.

## [0.43.0] - 2026-11-22

### Added

- `fix.body_link_colors` drops the presentational `link`, `vlink` and `alink`
  attributes from `<body>` (`<body link="blue" vlink="purple">`, written by
  older calibre and Word conversions) where they colour nothing. Each only
  sets the colour of the document's links. So it does nothing in a document
  with no link, with a value that is not a colour, or where the book's own CSS
  already colours every link. CSS that colours links by state counts for
  the states each attribute colours: `link` the unvisited links, `vlink` the
  visited ones, `alink` the active ones. So `a:link { color: blue }` lets
  `link` go and keeps `vlink`.
- `fix.mimetype_packaging` also stores a `mimetype` entry that is first but
  compressed (`PKG-007`, `ocf.mimetype.not_stored_uncompressed`). As before,
  no byte of any entry changes.
- `fix.mimetype_content` writes the `mimetype` entry as exactly
  `application/epub+zip` when it holds that media type with a leading BOM,
  surrounding whitespace or other letter case (`PKG-007`,
  `ocf.mimetype.wrong_content`). Another value, such as `application/epub`,
  is left alone.
- `fix.viewport_name_case` lowercases the `name` of a fixed-layout
  document's viewport tag written in another letter case
  (`<meta name="Viewport">`, `HTM-046`). HTML already reads it as the
  viewport tag; EPUB 3.3 requires exactly `viewport`.
- `fix.charset_label` rewrites a legacy encoding label in a stylesheet or
  XML file (`CSS-004`, `RSC-028`) as `UTF-8` when every byte is ASCII, and
  a `<meta>` naming the same encoding with it.
- `fix.charset_transcode` transcodes such a file to UTF-8 when its
  non-ASCII bytes are single-byte text that is not UTF-8, and asks first:
  the proposal quotes the decoded words, so a reader can tell whether the
  declaration was right. Bytes in 0x80–0x9F are accepted only under a
  Windows code page's own name (`windows-1252`), not under `ISO-8859-1`.
- `fix.fixed_version_attribute` adds the one allowed `version` to an NCX's
  `<ncx>` (`2005-1`) or to `container.xml`'s `<container>` (`1.0`).
- `fix.spine_toc` points the spine's `toc` at the book's one NCX when it is
  missing or names something else, and asks first.
- `fix.reserved_manifest_item` drops a manifest item for the package
  document, `mimetype` or a file in `META-INF/`, where nothing names it.
- `fix.modified_utc_designator` writes a `dcterms:modified` that ends in
  `+00:00` with `Z`.
- `fix.language_tag_separator` writes a POSIX locale language tag in the
  package document (`en_US`) as BCP 47 (`en-US`), and asks first.

### Changed

- epubveri 0.49.0 and styloria 0.23. A `direction` declaration the parsed
  style sheet drops no longer draws CSS-001, so `fix.css_direction_ltr` no
  longer sees it. `alink`, `text`, `bgcolor` and `background` are now reported
  as `htm.obsolete_attribute`, like `link` and `vlink`, so
  `fix.body_link_colors` now receives `alink`. It still leaves `text`,
  `bgcolor` and `background` alone.

### Fixed

- `docs/USAGE.md` lists `fix.css_unterminated`.

## [0.42.0] - 2026-11-18

### Added

- `fix.br_clear_without_float` drops the presentational `clear` attribute
  from `<br>` (`<br clear="all"/>`, written by older calibre on page breaks)
  when nothing in the book can float. `clear` only positions a line against
  floating boxes. Without one, a reader that ignores the attribute and one
  that applies it show the same page. A book with any float, `@import`,
  left- or right-aligned element, or remote stylesheet is left alone. On the
  562-book shelf it clears 35 findings in 6 books, and all 6 then have no
  error left.

### Changed

- Moves to epubveri 0.47.0 and styloria 0.21.
  - A valid EPUB 2 `ops:switch` is no longer reported as an error.
  - A stylesheet block left open by a string, an escaped `}`, a `[` or a
    `url(` that runs to the end of the sheet is now reported as unterminated.
    `fix.css_unterminated` now reads whether a block closed from styloria's
    parser, as epubveri does. Of these shapes it proposes closing only the
    escaped `}`, where an appended `}` closes the block.
    `fix.font_face_missing_target` no longer deletes such an open
    `@font-face`.
  - In EPUB 2, a malformed declaration inside a block that is never closed
    is now reported, as it is in EPUB 3 and once the block is closed. So
    `fix.css_unterminated` is no longer rolled back on such a stylesheet.
    Where the open block swallowed a whole rule, closing it at the end still
    leaves that rule nested, and the repair is still rolled back. Moving the
    `}` before that rule would change what a reader shows, so epubsana does
    not.
  - On the 562-book shelf, these moves change no finding, proposal, outcome
    or repaired byte.
- `Cargo.lock` moves to zip 9.7.0 (the requirement stays 9.5.1).

## [0.41.0] - 2026-11-13

### Changed

- Moves to epubveri 0.43.0 and styloria 0.20.
  - In EPUB 3, a CSS parse error is now usage, not an error, so it no longer
    makes a book invalid. `fix.css_unterminated` still closes an unterminated
    block there. EPUB 2 is unchanged.
  - `fix.font_face_missing_target` no longer deletes an `@font-face` whose
    source is an unquoted url holding a space, a quote or a parenthesis
    (`url(a b.ttf)`). Such a url is malformed and names no file, so it is not
    reported missing.
  - On the 562-book shelf, every finding, proposal, outcome and repaired byte
    is unchanged.

## [0.40.0] - 2026-11-11

### Changed

- Moves to epubveri 0.40.1, whose verdict follows the EPUB specification rather
  than epubcheck. A book epubcheck accepts can now be reported invalid, and a
  repaired book can keep errors it did not show before: for example, manifest
  items outside the package namespace, images without `alt`, and non-core
  resources without a fallback. On the 562-book shelf, every proposal, outcome
  and repaired byte is unchanged. 19 books report more errors, and 6 that used
  to end valid after repair no longer do.
- Moves to zip 9.5.1.

## [0.39.0] - 2026-11-04

### Added

- `fix.email_as_http_url` (`RSC-020`, ConfirmNeeded): a link written as
  `http://name%40domain` whose text is exactly `name@domain` becomes
  `mailto:name@domain`.
- `fix.css_direction_ltr` (`CSS-001`, ConfirmNeeded): deletes `direction: ltr` from a
  stylesheet or `<style>` in an EPUB 3 book, where EPUB 3.3 does not allow the
  property, unless anything in the book can set another text direction. An EPUB 2
  book never reports this, so it mostly reaches books upgraded to EPUB 3.

## [0.38.0] - 2026-11-04

### Security

- Moves to zip 9.3.0, which carries reader security fixes no advisory lists yet,
  and to epubveri 0.37.1, which requires it. Their severity is not known. On the
  562-book shelf, every book still opens, and the count of each finding, every
  proposal and outcome, and the repaired bytes are unchanged.

### Changed

- Moves to roxmltree 0.21.2, which parses element content without recursing per
  level, and to wasm-bindgen 0.2.130.
- A debug build no longer needs `[profile.dev.package.roxmltree]`, so the
  manifest drops it.

## [0.37.0] - 2026-11-03

### Changed

- Moves to epubveri 0.36.0 and styloria 0.18. On the 562-book shelf, the count
  of each finding, every proposal and outcome, and the repaired bytes are
  unchanged. epubveri reports new wording for CSS-007 on 28 of those books.
- Moves to epubveri 0.37.0 and styloria 0.19. On the 562-book shelf, the count
  of each finding, every proposal and outcome, and the repaired bytes are
  unchanged. epubveri's new CSS value checks run only under its `--advisory`,
  and epubsana does not ask for them, so it neither reports nor repairs them.
- A book whose central directory draws `PKG-027` (an entry comment that is not
  UTF-8, for example) is now fatal in epubveri. epubsana proposes nothing for it
  and leaves its contents as they were.
- The demo page uses family-web template v8: its family nav lists imagoverto
  and paginaverto even when the page is offline.

### Fixed

- `fix.manifest_dangling_item` no longer drops an item whose href has a fragment
  when the file is in the book. epubveri 0.36.0 reports `c2.xhtml#here` as
  missing, as epubcheck does. When another item also declared the file, dropping it
  could silently take a chapter out of the reading order.
  This guards against what the new floor would have caused; no released version
  did it. The finding stays in the report.
- `fix.manifest_dangling_item`, `fix.guide_dangling_reference`,
  `fix.guide_dangling_fragment`, `fix.font_face_missing_target` and
  `fix.css_missing_image` decline a url in a special scheme without `//`
  (`https:x`). epubcheck reads it as a path in the container, but a reading system
  may read it as remote, so there is no one correct repair. No released version
  acted on this shape either.

## [0.36.0] - 2026-10-28

epubsana now writes EPUB containers itself, so a book nothing touched comes
back byte-identical. Also the move to epubveri 0.35.0, with styloria 0.17 and
zip 9.1.3.

### Changed

- **Our own container writer.** An entry no fix touched is copied as it
  arrived: its data, its local header and its central-directory record, extra
  fields included. Only the local header's offset changes. Entry order is kept
  in the file and in the central directory, and so is the archive comment. An
  entry a fix rewrote keeps its header fields (time, extra fields, comment,
  attributes); only CRC and sizes follow the new data. Bytes outside every
  entry (before the first, between two, after the end record) are not written.
  - Before, `zip`'s writer derived both headers. Every written book lost its
    local-header extra fields, and zip 9.1.3 would also have rewritten the
    version fields of stored entries and copied some extra fields from one
    header into the other.
  - Measured on our 562-book shelf (2026-10-28): every book, written without
    a fix, is byte-identical to its input. Findings, plans and fix outcomes
    are identical to 0.35.0's in all 562 books.
  - Since local extra fields are now kept, a `mimetype` entry's extra field
    (`PKG-005`) is no longer cleared as a side effect when other fixes are
    applied and `fix.mimetype_packaging` is declined. The after-report shows
    it, as it is in the file.
- **epubveri 0.35.0** (was 0.33.0), **styloria 0.17** (was 0.16) and **zip
  9.1.3** (was 9.0.4). zip 9.0.4 carries three advisories about reading
  archives (GHSA-m665-v7pm-7grj, GHSA-gmfj-vffv-32pw, GHSA-wjr6-mhvj-cjvm).
  epubveri 0.35.0 reads a damaged ZIP as epubcheck's Java reader does.
- An id rename now counts a selector that names the id only under the CSS
  Syntax reading before w3c/csswg-drafts#7129 (`#◰`) as naming it, since every
  engine reads it that way today.
- A stylesheet labelled with the `replacement` encoding (`iso-2022-kr` and
  four others) is read as UTF-8, as epubveri and epubcheck read it.
- The demo page uses family-web template v7 (no visible change).

## [0.35.0] - 2026-10-23

Two new CSS fixers, a fix to the font-face fixer that epubveri found in our
code, and the move to epubveri 0.33.0 with styloria 0.16. 53 fixers.

### Added

- **`fix.css_unterminated`** (`CSS-008`, ConfirmNeeded): a stylesheet whose
  `{` is never closed gets one `}` per open block appended at the end. CSS
  already closes open blocks there, so the stylesheet means the same thing
  and readers see nothing new. The `}` goes where readers close the block
  today, not where the author may have meant to close it. If the file ends
  inside a comment or a string, the `}` would be swallowed, so the fixer
  declines. It also works on inline `<style>` elements.
  On our shelf: both such books, one finding each. In one of them, an
  unclosed `@media` keeps the rest of the file inside it, as readers already
  read it.
- **`fix.css_missing_image`** (`RSC-007`, ConfirmNeeded): an image named in
  `background`, `background-image` or `list-style-image` that is not in the
  book becomes `none`. CSS draws an image that cannot load exactly as it
  draws `none`, so readers see nothing new. Deleting the declaration would
  let another rule's image apply instead.
  - Only a url that stands on its own in one of those properties is changed.
    A url inside `image-set()`, `content`, `cursor` or the `list-style`
    shorthand is left alone.
  - A file with the same name elsewhere in the book means the path is
    probably stale rather than dead, and that is left alone too.

  On our shelf: all 3 such books, one finding each. One of them, *Ruhlar
  Evi*, now has no finding left. 53 fixers.

### Changed

- **epubveri 0.33.0 and styloria 0.16** are the new floors. epubveri's output
  is unchanged for us. The CSS key we read, `css.font_face.missing_target`,
  is now pinned by a test on epubveri's side, so it cannot change without
  our agreement. On our shelf, the per-book findings, plan, fix outcomes and
  repaired bytes are identical to 0.34.0's.

### Fixed

- **`fix.font_face_missing_target` matches the reported url exactly.** It
  matched the url's source text as a substring, so with a missing
  `font.ttf` and a working `myfont.ttf` in the same stylesheet, it would
  have deleted both `@font-face` rules. An escaped url (`url(a\26 b.ttf)`)
  never matched, so its rule was left in place. The url is now compared by
  value, with escapes resolved, as epubveri reports it. Found by epubveri
  in our code. On our shelf, neither case occurs: all 27 proposals in 18
  books are unchanged.

## [0.34.0] - 2026-10-22

Two new fixers, both suggested by epublift from what is left on our shelf
after their pipeline, and a fix to the invalid-id rename, also reported by
them. 51 fixers. epublift tested this release before it shipped: after their
EPUB 3 upgrade, 8 more books of our shelf come out valid, and none got worse.

### Added

- **`fix.nested_list_in_list`** (`RSC-005`, ConfirmNeeded): a `<ul>` or
  `<ol>` sitting directly in its parent list, right after an `<li>`, is moved
  into that `<li>`. This is how a converter writes a nested table of
  contents, and a list may hold only `<li>`. The edit moves the item's own
  end tag past the list, so nothing is added or deleted. The book's own CSS is
  checked rather than assumed: styloria matches every selector of every
  stylesheet, and of the document's `<style>`, against the document before
  and after, and one selector that would match any element differently (`li
  > ul`, `li:last-child`), or that cannot be decided (`:hover`), declines
  the document. A list with no `<li>` before it, or with text or a comment
  between, is left alone. On our shelf: all 19 such lists, in 8 books.
  After `repair -y`, 4 of the 8 are valid. 3 more hold only presentational
  attributes that epublift's EPUB 3 upgrade converts.
- **`fix.image_media_type`** (`OPF-029`, ConfirmNeeded): an image declared as
  one core image type that holds another (a PNG declared `image/jpeg`) is
  declared as the type the file holds. A reading system shows the bytes, so
  the declaration is what is wrong; the file and its name are not changed. A
  file of a type that is not core in both EPUB versions (TIFF, BMP, WebP)
  needs converting and is left alone. On our shelf: the one such book,
  whose only other error is a presentational attribute.

### Fixed

- **`fix.content_document_invalid_id` moves a percent-encoded link with the
  id it renames.** A reading system decodes a fragment before matching it, so
  `href="03.xhtml#k10%20"` points at `id="k10 "`. The rename to `k10` used to
  leave that link pointing at the old value, and the book kept one error. Now
  every escaped spelling of the old id is found, and the link is rewritten to
  the new id. An escaped fragment is also no longer mistaken for a link to a
  shorter id (`#k10%20` for `k10`). An id that itself holds a `%` is declined.
  Reported by epublift: one book of our shelf, once upgraded to EPUB 3,
  which now repairs to valid.

## [0.33.0] - 2026-10-21

The `epubveri` floor moves to 0.31.0, and styloria, the family's CSS
parser, becomes a direct dependency. Stylesheets are now read and written in
their own encoding, and two fixers read CSS with a parser instead of by
text. Still 49 fixers.

### Changed

- **`epubveri` 0.31.0** (was 0.30.0), which moves to styloria 0.15. A
  `url()` nested in another function (`image-set(url(a.png) 1x)`) no longer
  draws an error, since epubcheck never reads it. `url( "a.png" )` is now
  read as a url. Stylesheets decode as CSS Syntax 3 says. On the 562 books
  of our shelf, every book's findings, proposals, outcomes and repaired
  output are identical to 0.30.0's.
- **Stylesheets keep their encoding.** A `.css` entry is now decoded as
  epubveri decodes it (a byte order mark, then a byte-exact `@charset`, then
  UTF-8) and written back in that encoding, with its byte order mark if it
  had one. Before, a fix to a Latin-1 stylesheet would have rewritten it as
  UTF-8 with U+FFFD in place of its Latin-1 characters. A stylesheet holding a
  byte that does not decode is never written: fixers decline it.
- **`fix.font_face_missing_target` reads the stylesheet as CSS** (styloria).
  A `}` in a comment or a string no longer ends the rule early, a `url(` in a
  comment no longer counts as a second font source, and `src()` now does
  count as one. A `@font-face` inside `@media` is found too. In an inline
  `<style>`, the rule is deleted only when the element holds plain text. All
  27 proposals on our shelf are unchanged.

### Fixed

- **`fix.content_document_invalid_id` no longer renames an id that a
  stylesheet selects in a way it could not see.** It declined an id written
  as `#09` in CSS, but not the same id escaped (`#\30 9`) or matched by an
  attribute selector (`[id="09"]`, `[id^="0"]`). It also did not check
  whether a selector matched the new name. Renaming past any of these
  silently changed what the stylesheet styled. Every stylesheet and
  `<style>` element is now parsed, and the id is declined when a selector
  would match the old name and not the new one, or the other way round.
  None of our shelf's 878 stylesheets has such a selector.

## [0.32.0] - 2026-10-18

The `epubveri` floor moves to 0.30.0. No fixer changes (49 in all).

### Changed

- **`epubveri` 0.30.0** (was 0.29.1), which moves to styloria 0.13. More
  invalid CSS selectors are now reported as errors (CSS-008), the four
  shapes epubcheck also reports: `[a=x i s]`, `:not(. a)`, `:has(. a)` and an
  empty `:not()`. epubsana does not repair selectors, so these findings are
  reported and left alone. On the 562 books of our shelf, every book's
  findings, proposals, outcomes and repaired output are identical to
  0.31.0's.

## [0.31.0] - 2026-10-17

`zip` moves to 9 and the `epubveri` floor to 0.29.1. No fixer changes (49
in all). The WASM package moves to wasm-bindgen 0.2.129, as epubveri's did;
its types are unchanged.

### Changed

- **`zip` 9.0.4** (was 8.6). Every `zip` below 9.0.0 fails `cargo audit`
  (RUSTSEC-2026-0367, -0368, -0369). All three advisories are in
  `extract`, which epubsana never calls.
- **A book with a wrong CRC, or an entry longer than its header says, now
  loads.** epubcheck reads both; so does epubveri. zip 9 refuses both, and
  zip 8 already refused a wrong CRC, so such a book failed with "cannot
  read". Stored and deflated entries are now inflated from their raw bytes,
  as epubveri does; an encrypted entry or another compression method is
  still refused. No book on our shelf has either shape; 16 of epubveri's
  wrong-CRC probe books now load.
- **A written book keeps each untouched entry's file attributes.** An entry
  no fix changed is still copied with its compressed bytes, CRC, method and
  time, and still without extra fields. What changes is that zip 9 now copies
  the entry's external attributes and host system from the original; zip 8
  rewrote them. On the 256 books our shelf run writes, the attributes of
  10,993 entries now match the original where 0.30.0's did not. Data, CRC,
  method and time are identical to 0.30.0's output for every entry.
- **`epubveri` 0.29.1** (was 0.28.0). A `mimetype` with the right contents
  that is compressed rather than stored is no longer an error by default,
  because epubcheck does not check it (epubveri NEXT-016, advisory only), so
  `--goal valid` can now be met on such a book. An entry that cannot be
  inflated is now reported (PKG-008), and a wrong CRC alone is no longer a
  finding. On the 562 books on our shelf, every book's result is identical
  to 0.30.0's.
- **The npm package: `tsify` 0.5.8 and wasm-bindgen 0.2.129** (were 0.5.6
  and 0.2.126). `plan`, `repair` and `report` now return their results as
  tsify's `Ts<T>`; the attribute used before is deprecated because it leaks
  memory. What a caller sees:
  - The `.d.ts` declares the same types. Its doc comments no longer show
    backslashes before quotes and apostrophes.
  - `plan()` can now throw a JavaScript error if its result cannot be
    converted, as `repair` and `report` already could. No plan can actually
    fail to convert.
  - The `.wasm` exports the same functions. The glue's import functions are
    renamed (`__wbindgen_cast_*` is now `__wbindgen_generic_*`, and the
    `__wbg_*` hashes change), so a hand-written loader that builds its import
    object by name must follow. A loader that passes the glue module whole
    needs no change.
- Other compatible dependency updates.

## [0.30.0] - 2026-10-16

Three new fixers (49 in all); `fix.nested_anchor` now repairs EPUB 3 books
too, and both entity fixers know every XHTML 1.x entity. The `epubveri` floor
is unchanged (0.28.0), and so is the WASM package's wasm-bindgen glue
(0.2.126).

### Changed

- **`fix.html_entities` and `fix.entity_missing_semicolon` now know every
  XHTML 1.x entity.** The table was a curated subset of 117 names; it is now the
  full three DTD entity sets (`HTMLlat1`, `HTMLsymbol`, `HTMLspecial`), read
  from epubveri's `htm::xhtml_entity`, the table epubveri itself reads EPUB 2
  documents with. A book that used one of the other 131 names (`&emsp;`, say) in
  a document with no DTD to declare it stayed unopenable. Names outside those
  sets are still left untouched. The structural fixers that read an EPUB 2
  document by declaring its entities use the same table. On the 562 books on
  our shelf as they are, no output changes; after an EPUB 2 → 3 upgrade by
  epublift, one book carried 12 fatal `&emsp;` findings, which are now cleared.
- **`entities::lookup` returns a `char`** (was `&'static str`), and
  `entities::TABLE` is removed: the table is epubveri's.

### Added

- **`fix.content_url_spaces`: a raw space in a content document's URL**
  (`RSC-020`, `opf.content_document.malformed_relative_url`), the third
  sibling of the manifest and NCX space fixers. `<img src="Screen Shot 1.png">`
  becomes `Screen%20Shot%201.png`, which names the very same file; no file is
  renamed. Only interior spaces are encoded, and only in the one attribute of
  the reported element whose value is the reported one. Each encoding is first
  tried on a copy of the book, and one the validator would still reject (the
  URL had a second defect besides the space) is not proposed.
  On our shelf (562 books, 2026-10-16): 6 findings in 3 books, all repaired, and
  one of the books now validates. After an EPUB 2 → 3 upgrade by epublift
  (cli-v4.0.0) there are 135 in 7 books — 129 of them in the `nav.xhtml` the
  upgrade writes — all repaired, with no other finding rising and none of the
  edits reverted; for 5 of those books it was the last error.
- **`fix.nested_anchor` now repairs EPUB 3 books too.** In an EPUB 3 document
  an `<a>` inside an `<a>` is reported as `RSC-005` /
  `opf.content_document.no_interactive_in_a__a`, and the fixer only listened
  for the EPUB 2 rule. It now answers both, under the same fix id. The repair
  and its refusals are unchanged: an outer `<a>` that carries only an `id` is
  unwrapped and the `id` moves to its single child. The EPUB 3 rule also
  reports an `<a>` inside a `<button>`; that is not repaired. Measured on our
  shelf after an EPUB 2 → 3 upgrade by epublift (cli-v4.0.0, 562 books,
  2026-10-16): 10 books carried 111 of these errors and all 111 are now
  repaired, with no other finding rising and none of the edits reverted. Three
  of those books now validate. On the 562 books as they are, this changes no
  output.
- **`fix.html_media_type`: an XHTML file declared `text/html`** (`OPF-035`, a
  warning in EPUB 2; `OPF-043`, an error in EPUB 3). The declaration becomes
  `application/xhtml+xml`; the file is not changed. It is proposed only when
  the file parses as XML and its root is XHTML `html`; real HTML is left alone.
  ConfirmNeeded. epubveri never fully checks a file declared `text/html`: in
  EPUB 3 it does not open it, and in EPUB 2 it checks the file's references but
  not its ids. So after this fix the book's count can go up, with defects that
  were always in it, and `repair()` keeps the fix and reports them as revealed,
  as it does for a corrected package version. Run epubsana again on the output
  to repair the ones it can.
  Measured on our shelf (562 books, 2026-10-16): 126 files in 5 books, all
  relabelled. Four books lose an error besides the warning (`RSC-032`), and one
  of them, *Ölümün Sonu*, now validates. One book, *Karanlık Orman*, shows 2
  duplicate ids and an undefined NCX fragment that were always in it. After an
  EPUB 2 → 3 upgrade by epublift (cli-v4.0.0) the same 126 files are `OPF-043`
  errors, all cleared; the first run reveals 223 findings, among them 126 empty
  titles and 91 broken references in one book. A second run brings *Ölümün
  Sonu* from 30 errors to valid. No other edit was reverted.
- **`fix.missing_script`: a `<script src>` whose file is not in the book**
  (`RSC-007`, `opf.content_document.reference_missing_resource`). The element
  is deleted, and `scripted` is removed from its manifest item when nothing
  else in the document needs it, which epubveri decides on a copy of the book.
  This also takes back a `scripted` that `fix.content_properties` declared for
  the same dead script. ConfirmNeeded: on our shelf these are Kobo `kobo.js`
  references, and whether a Kobo device supplies that file itself is not known.
  A script with code inside, one whose file is in the book under another path,
  and a deletion after which any finding rises are declined.
  Measured on our shelf (562 books, 2026-10-16): 4 books, one dead `kobo.js`
  each; it was each book's last error after repair, and all 4 now validate.
  After an EPUB 2 → 3 upgrade by epublift the same 4 books validate, with no
  other finding rising and no edit reverted.

### Fixed

- **A character reference no longer hides the named entities after
  it.** To read an EPUB 2 document whose DTD entities it cannot resolve, epubsana
  declares the names the document uses; the scan for them stopped at the first
  `&` that did not open a name (`&#160;`), so a later `&nbsp;` was
  never declared and every structural fixer declined the document.
  No book on our shelf (24,620 documents, 2026-10-16) mixes a character
  reference with a DTD-only named entity, so this changes no output there; the
  repair is argued and unit-tested, not observed on a book.
## [0.29.0] - 2026-10-16

### Added

- **`fix.empty_metadata_element` now repairs EPUB 3 books too.** An empty
  Dublin Core element (`<dc:rights/>`, `<dc:source></dc:source>`, …) is a
  usage note in an EPUB 2 package but an error in an EPUB 3 one
  (`RSC-005`, `opf.package.dc_value_not_empty`), and the fixer only listened
  for the EPUB 2 rule. It now drops the element on both, under the same fix id,
  so a caller that already approves it gets the EPUB 3 repair with no change.
  On EPUB 3 it also drops an empty `dc:date`: there the date is optional and no
  other fixer drops it. It still never drops `dc:title`, `dc:identifier` or
  `dc:language`, still leaves alone an element a `<meta refines>` points at, and
  on EPUB 3 drops only elements epubveri reported. Measured on the 562 books on
  our shelf after an EPUB 2 → 3 upgrade by epublift: 59 books carried the error,
  212 findings, and all 212 were cleared with no other finding rising. Reported
  by epublift.

## [0.28.0] - 2026-10-15

### Added

- **`fix.svg_element_case` (AutoSafe): an SVG element whose name lost its
  case.** A tool that treats XHTML as HTML writes `lineargradient`,
  `clippath` or `textpath` for the camelCase SVG element names, and an XML
  reading system does not know them, so a cover can lose its gradient or
  clipping path. The fixer renames each reported element, in its start and end
  tag, to the spelling in the HTML standard's own *adjust SVG tag names* table
  (37 rows), which is what an HTML parser reads. It declines a name the table
  does not list, which is how a real typo arrives. Like `fix.svg_attribute_case`
  it tries every rename on a copy of the book first. It drops a rename the
  validator still reports, and every rename in a document where the trial
  raises any other finding: a restored element is checked where it stands, so
  `<svg><textpath>` becomes a misplaced `textPath`. Verified on test books
  only; none of the 562 books on our shelf has the shape.

### Changed

- **Requires epubveri 0.28.0.** It gives a lowercased SVG element name the rule
  key the new fixer acts on, and checks MathML attribute names as epubcheck
  does, so a book with MathML that epubcheck rejects no longer passes as valid
  after repair.

### Fixed

- **`fix.svg_attribute_case` now repairs an SVG written with a prefix**
  (`<s:svg viewbox="…">`). The validator reports such an element under the
  document's own prefix, and the fixer compared that prefix by its spelling,
  so it declined the attribute without saying so. It now reads what the prefix
  means.

## [0.27.0] - 2026-10-14

### Added

- **`fix.ncx_navpoint_id` (ConfirmNeeded): an NCX `navPoint` with no `id`.**
  The NCX grammar requires an `id` on every `navPoint`. A hand-built NCX can
  leave them all out. The fixer gives each reported `navPoint` a new id,
  unique in the NCX (`navPoint-1`, `navPoint-2`, …). Nothing can refer to an
  id that did not exist, and NCX ids are labels rather than link targets, so
  no reference changes. It declines a finding that names another missing
  attribute besides `id`.
- **`fix.missing_title` (ConfirmNeeded): a `<head>` with no `<title>`.** Word
  processors and calibre's split files often leave the `<title>` out
  altogether. The fixer adds one as the first child of `<head>`, with text from
  the same sources as `fix.empty_title`, in the same order. It answers EPUB 2's
  grammar error and EPUB 3's `RSC-017` warning alike.

### Changed

- **`fix.empty_title` falls back to the book's title.** When neither the table
  of contents nor a heading names a document, the empty `<title>` is now filled
  with the book's own title (its first non-empty `dc:title`). Before, it was
  declined. The table-of-contents label and the heading still come first. A
  `<title>` is document metadata, not text a reader sees in the chapter, and the
  proposal still shows the text before it goes in. Thanks to JSWolf on
  MobileRead for the argument.
- **Requires epubveri 0.27.0.** The validator now checks the encoding of
  every XML file in the book, not only the package document, as epubcheck
  does. A chapter declared as Latin-1, or a UTF-16 SVG, no longer passes as
  valid after repair. A package document declaring an encoding epubcheck's
  parser accepts (Shift_JIS, windows-1254, …) is no longer a fatal error
  that hid the rest of the book. epubsana does not repair encodings yet. On
  the 562-book test shelf, the dependency change alone leaves every proposal
  and every result after repair as it was.
- **`--format json` now prints an envelope when the input cannot be
  processed.** An unreadable file, a file that is not an EPUB, or a repaired
  copy that cannot be written now gives an envelope whose input has
  `status: "error"` and an `error` string, with exit `2`. This is what
  conventions FORMATS §1 asks for, and what epubveri already does. Before, these
  runs printed nothing on stdout. When epubsana cannot run at all, there is
  still no envelope, as before: a usage error, contradictory options, an output
  that is the input or already exists, a prompt it cannot ask, or an `--apply`
  selector that matches nothing. A plugin that reads stdout on exit `2` now
  gets JSON for the first kind.

## [0.26.0] - 2026-10-14

### Added

- **`fix.svg_attribute_case` (AutoSafe): an SVG attribute whose name lost its
  case.** A tool that treats XHTML as HTML writes `viewbox` for `viewBox`
  and `preserveaspectratio` for `preserveAspectRatio`. An XML reading system
  ignores those names, so a cover can lose its scaling. The fixer renames each
  one to the spelling given by the HTML standard's own *adjust SVG attributes*
  table, and changes nothing else. It dispatches on epubveri 0.26.0's new
  `svg.attributes.attribute_not_allowed` rule. It declines a name the table
  does not list, an element that already has the camelCase name, and any
  rename the validator would still report, which it checks on a copy of the
  book before proposing.
- **`fix.dir_case` (AutoSafe): a `dir` value in capitals.** calibre writes
  `<body dir="LTR">`. A browser reads it as `ltr`, but the XHTML grammar
  accepts only lowercase. The fixer lowercases `LTR` and `RTL` and changes
  nothing else. Any other value is left alone, including `AUTO`, which only
  EPUB 3 allows.

### Changed

- **Requires epubveri 0.26.0.** On EPUB 2 books the validator now checks
  `<style>`, `<script>`, `<meta>` and `<base>` against XHTML 1.1's own
  attribute lists, as epubcheck does, so a book with, for example,
  `<style class="…">` or a `<style>` without `type` is no longer reported
  valid after repair. epubsana does not repair these yet; such a book now ends
  `--goal valid` with exit `1`. On the 544-book test shelf the dependency
  change alone leaves every proposal and every result after repair as it was
  under 0.24.0.
- **Conforms to veripublica conventions v0.7.** The json envelope's
  `convention` key is now `"0.7"`, and `--help` says so. Nothing epubsana
  emits changed: its long option names are its own, and every fix item's
  `code` already follows v0.7's `code` rule.

## [0.25.0] - 2026-10-08

### Changed

- **Requires epubveri 0.24.0**, and uses its resolver and its XML name test
  in place of our own copies. A link is now resolved exactly as the validator
  resolves it: an escaped `/` or `..` (`%2F`, `%2E%2E`) stays part of a file
  name, and surrounding URL whitespace is ignored. A renamed id keeps every
  character XML allows in a name (`·`, combining marks) and drops the newer
  Unicode letters the validator does not accept, so a repair can no longer
  write an id that is itself invalid. Across the 544-book test shelf, every proposal and
  every result after repair is the same as under 0.23.0; no book there has
  one of these shapes.
- `LICENSING-FAQ.md` now also covers kepubverto.

### Fixed

- **The package identifier is read the way epubcheck reads it.** The `dtb:uid`
  and package-identifier repairs trimmed values with Rust's `trim`, which also
  removes a no-break space; epubcheck keeps it. A `dtb:uid` differing only by
  one was left unrepaired, and an identifier ending in one was copied into the
  NCX without it, which changed the file and fixed nothing.
  `fix.package_identifier` now also declines when the `unique-identifier`
  value could not itself be a valid `id`. No book on the test shelf has either
  shape.
- **A dangling manifest entry is no longer dropped while a percent-escaped link
  still points at it.** The check that looks for links to the missing file
  skipped a `%` in the manifest `href` and did not find `my%20pic.jpg`.
- **A link and a file name in different Unicode forms now match.** macOS
  writes `ö` as `o` plus a combining mark; a table of contents, manifest or
  link may spell the same name precomposed. epubcheck treats the two as one
  file, and the fixers that look up the document a link names now do too.
  One test-shelf book has a decomposed name, spelled the same way on both
  sides, so nothing on the shelf changed.
- **An invalid id is no longer left alone just because a link to it is
  percent-escaped.** The link's path is decoded only to find its target; the
  rename still rewrites the fragment alone.

## [0.24.0] - 2026-10-08

### Fixed

- **A link whose `%` was followed by a non-ASCII letter crashed the run.**
  Decoding `%Bölüm.xhtml` or `x%aé.xhtml` in a table of contents or manifest
  sliced the text inside a multi-byte character and panicked, so the whole book
  failed to repair. Such an escape is now left as written, like any other
  invalid one, and `%+1` is no longer decoded as a character. Reported by
  epubveri, which found it by reading the code; no book on the test shelf has
  the shape.
- **Wrapping stray text in `<div>` no longer leaves a no-break space outside
  the wrapper.** `fix.bare_text_in_body` treated a no-break space as
  whitespace, so a line ending in one was wrapped without it. epubcheck, and
  now epubveri, read a no-break space as text, so each one left behind was a
  new error. In one test-shelf book that was about 2,100 errors after repair.
  The same correction applies when a fix removes an element (a no-break space
  before it is kept) and when it reads or extends a `properties` list.

### Changed

- **Requires epubveri 0.23.0**, which judges XML names and whitespace with
  epubcheck's own tables. An EPUB 2 id spelled with a combining mark, as macOS
  writes a Turkish `ş`, is valid and is no longer proposed for renaming. Across the 544-book
  test shelf, every book ends up with the same findings after repair as under
  0.21.0.

## [0.23.0] - 2026-10-02

### Changed

- **Requires epubveri 0.21.0**, which reads an unquoted CSS `url()` the way
  epubcheck does and reports two CSS errors epubcheck reports (a rule inside
  `@font-face`, a value holding a `{ }` block). A `@font-face` whose only
  source is an unquoted url with a space, a quote or a parenthesis in it, and
  whose font is missing, is now dropped by `fix.font_face_missing_target` like
  any other missing font; before, it was reported only as a CSS syntax error
  and nothing was proposed. Every fix proposed across the 544-book test shelf
  is identical under both versions.

## [0.22.0] - 2026-10-01

### Fixed

- **A book whose only error was in its `mimetype` header was called valid.**
  epubsana validated the book as it would write it rather than as it is on
  disk, and its ZIP writer drops the optional extra field from every entry's
  header. So a `mimetype` entry carrying one (`PKG-005`) never appeared in the
  report: three books on the test shelf were reported valid, with exit status 0,
  while the file was not. The report before repair now checks the book exactly
  as it arrived. Found by epublift.

### Added

- **`PKG-005` is now repaired** by `fix.mimetype_packaging`, the fix that
  already moves `mimetype` to the front: the entry is written again with a
  header that has no extra field. Its content does not change.
- **`fix.empty_directory`** (`PKG-014`): an empty directory entry in the ZIP,
  such as `OEBPS/fonts/` left behind with nothing in it, is left out of the
  archive. It declines when that would leave another directory empty. Three
  books on the test shelf.
- **`fix.empty_extra_identifier`**: an empty `<dc:identifier>` with no `id` is
  dropped when the book keeps a real identifier. The empty identifier the
  package names as its unique identifier is never touched, because choosing the
  book's identity is the author's decision. One book on the test shelf.

Together these make three more books on the test shelf valid, and none of the
three changes introduces a new finding on any book.

### Changed

- The docs now say plainly that the ZIP writer does not carry the optional
  extra field in each entry's header (extended timestamps and permissions,
  mostly). Entry contents, names, order, compression and date and time are
  unchanged, as before.

## [0.21.0] - 2026-10-01

### Changed

- **Requires epubveri 0.20.0**, which reports an image whose header stops
  before its width and height (PKG-021), as epubcheck does. epubsana does not
  repair it: the missing bytes are the picture itself. No fixer changed, and
  every fix proposed across the 544-book test shelf is identical under both
  versions.

## [0.20.0] - 2026-09-30

### Changed

- **The browser version now repairs exactly as the command line does.** It
  collects the fixes you approve and runs the same repair function, so a fix
  that makes the book worse is undone and shown as reverted, and a fix you did
  not approve is shown as skipped. The same book with the same approvals now
  comes back byte for byte identical from the browser and from the CLI. Until
  now the browser applied each fix the moment it was approved and never checked
  the result. Asked for by epublift, whose web repair will run on it.
- **Breaking, `@veripublica/epubsana-wasm`:** `Session.apply(index)` and
  `Session.apply_auto_safe()` are removed. `Session.repair(approved, goal)`
  replaces them. It takes the approved fix indices and returns the report.
  `Session.revealed()` returns how many findings a fix let the validator see
  for the first time. The summary gains `reverted`, a fix gains
  `reverted_for`, and `outcome` can now be `"skipped"` and `"reverted"`.
- The demo page is rebuilt around this: tick the fixes, press Repair, and each
  fix shows what became of it.

### Fixed

- **Demo:** after one book had been checked, its verdict stayed on screen when
  another book was loaded. The shared stylesheet gave the verdict a `display`
  value that overrode the `hidden` attribute.

## [0.19.0] - 2026-09-30

### Added

- **`fix.adept_meta_value`**: repairs the `<meta name="Adept.resource"
  value="…">` that Adobe's DRM tooling writes into every chapter. `<meta>` has
  no `value` attribute, so each one is an error. The attribute is renamed to
  `content`, which keeps the identifier exactly as it was. All affected files in
  a book are one proposal. On the 544-book test shelf it applies to 11 books
  and introduces no new finding.
- **`fix.package_version`**: sets a package `version` that is not an EPUB
  version (on real books, `1.0`) to `2.0`, when the package is in the EPUB
  namespace and declares an NCX and no navigation document. A book with such a
  version has never been validated: epubveri and epubcheck both stop at that
  one finding. After the fix it is checked for the first time, and it may show
  defects that were always in it. On the test shelf six books carry it; after
  the fix and a second run, four of them are valid.
- `ChangeReport::revealed`: how many findings a run accepted as revealed rather
  than authored. When it is non-zero, the CLI ends its report with a note that
  the findings were always in the book and that a second run can repair some of
  them.

### Changed

- **A fix that lets validation start is not undone for what it reveals.** This
  was already the rule for a fix that clears a fatal. It now also covers a fix
  that clears an unrecognised package version, after which the book is
  validated for the first time.
- **Requires epubveri 0.19.1**, which counts and places link findings as
  epubcheck does, and no longer reports a missing navigation target twice when
  the manifest already declares it. The bump itself changed no fixer: every fix
  proposed across the 544-book test shelf was identical under both versions.

### Fixed

- **`fix.fragment_wrong_path` no longer repoints a link whose document is
  missing.** epubveri 0.19 also reports a `#fragment` into a document the
  manifest declares but the book does not contain. The fixer would have sent
  such a link to the one other document that happens to define the same id,
  which is a guess when the real problem is the missing file. It now leaves
  those links alone. No book on the test shelf has this shape, so no proposal
  changed.

## [0.18.0] - 2026-09-25

### Changed

- **Requires epubveri 0.18**, which checks EDUPUB, Dictionaries, Indexes,
  collections and ARIA roles as epubcheck does, and stops reporting four
  findings epubcheck never reported. No fixer changed. Every fix proposed
  across the 474-book test shelf is identical under both versions, and none of
  the new rules fires on any book in it.

## [0.17.2] - 2026-09-24

### Changed

- **Built against epubveri 0.17.5**, which validates about 2.5 times faster
  with the same reports. The required version is unchanged (`0.17.4`), so this
  only moves the version the published binaries are built with. Every fix
  proposed across the 474-book test shelf is identical under both versions.

## [0.17.1] - 2026-09-23

### Security

- **A hostile document can no longer exhaust memory or crash epubsana.** Some
  fixers parse container documents themselves, including documents epubveri has
  already refused. One of them reads every content document for its table of
  contents labels. A 1.8 KB EPUB whose entities expanded to gigabytes used 5 GB,
  and one with 500,000 nested elements aborted the process on a stack overflow.
  Every parse is now checked with `epubveri::xmlguard::check` first, and a
  refused document is left alone. That check limits nesting depth, entity
  expansion, attributes per element and elements per document. On the 474-book
  test shelf no real document is refused, and every proposed fix is unchanged.
- **A zip bomb can no longer exhaust memory.** epubsana held every entry of the
  container in memory before epubveri saw the book, with no limit, so a 1 MB
  EPUB of compressed zeros used 1.1 GB. A book with an entry that inflates past
  64 MiB, or that inflates past 256 MiB in total, is now refused whole with a
  message naming the limit. It is never loaded in part, because a fixer that
  looks for references across the book would read a missing entry as "nothing
  refers to it". The largest entry on the test shelf is 21.8 MB and the largest
  book 86.5 MB. Reported as the existing `Error::Io` (kind `InvalidData`), so
  no API change. The limits are public as `workspace::MAX_ENTRY_BYTES` and
  `MAX_BOOK_BYTES`.
- **The library and the CLI forbid `unsafe` code.** There was none; a repairer
  that parses hostile input has no reason to grow any, and now it cannot
  without a compile error. (The WASM crate is excluded: `wasm-bindgen` generates
  unsafe code of its own.)
- **Release binaries now carry `SHA256SUMS.txt` and a signed build provenance
  attestation**, checkable with `gh attestation verify`. `SECURITY.md` says how
  to verify a download and how to report a vulnerability privately.
- **The release pipeline is pinned.** Every GitHub Action in every workflow now
  runs a fixed commit rather than a moving tag or branch, and the dependency
  lockfile is audited against the RustSec database on every push and weekly.
- **A mutation fuzzer runs in CI.** Two defective books are corrupted 3,000
  times each and repaired with every fix approved; any panic fails the build.
  Across 12,000 books it found nothing. A byte-slicing bug put into a fixer on
  purpose is found within 600 books, so a quiet run means something.
- The WASM bindings moved from `tsify-next`, which RustSec lists as unmaintained
  (RUSTSEC-2025-0048), to `tsify`. The generated JavaScript and TypeScript are
  byte-identical.

### Changed

- The minimum epubveri is now 0.17.4. 0.17.3 is the first release carrying
  all four of those limits, and 0.17.4 changes only epubveri's README.
- **Install instructions now lead with the pre-built binaries** attached to every
  release. On Windows, `cargo install` needs Microsoft's linker (*Build Tools for
  Visual Studio*) and otherwise stops with ``linker `link.exe` not found``. The
  README and `docs/USAGE.md` now say so, and recommend `cargo install --locked`.
- The README named conventions v0.4; the CLI has conformed to v0.6 since 0.17.0.
  The WASM package's README no longer claims behaviour identical to the CLI: the
  browser does not yet undo a fix that made the book worse.

## [0.17.0] - 2026-09-23

### Added

- **A fix that makes the book worse is now undone during the run**
  ([#7](https://github.com/veripublica/epubsana/issues/7)). After applying the
  approved fixes, epubsana re-validates the book; if any kind of finding now
  occurs more often than before (at any severity), it finds the fix responsible,
  undoes it, keeps every other fix, and reports that fix as **reverted**. The
  caller approved it and the tool overruled, so it is never reported as
  skipped. The finding it was meant to repair stays unrepaired.
  - A fix that makes an unreadable document readable (for example, by
    clearing an undeclared entity) is not undone for the findings that then
    appear: they were already in the book, the validator simply could not see
    them, and they can surface in other documents too (a broken link into the
    one that now opens). A later fix that raises the same kind of finding
    further is still undone. The trade-off: a problem such a fix genuinely
    introduced would be accepted along with them.
  - This catches only defects epubveri recognises; re-validation uses the same
    detector that approved the fix.
  - The in-browser demo (`epubsana-wasm`) applies fixes one at a time as they
    are clicked and does not undo them yet.
  - On a 474-book test library no fix is reverted and the result is
    unchanged.
- **In `--format json`, such a fix carries `"outcome": "reverted"`**, the fourth
  outcome value added by veripublica conventions v0.6, and the summary gains a
  `reverted` count, so `applied + skipped + proposed + reverted` equals the
  number of items. Plugins that switch on `outcome` should handle the new
  value.
- `Outcome::Reverted`, `ChangeReport::reverted()` and
  `ReportedFix::reverted_for` (the finding that rose) in the library.
- **`Workspace` keeps an undo history.** `Workspace::checkpoint()` marks a
  position and `Workspace::seek()` moves back to it (or forward again); after
  seeking back, the workspace writes out exactly the bytes it would have written
  at the checkpoint.

### Changed

- **epubveri floor raised to 0.17**, which adds the `reverted` outcome to the
  shared envelope types. Nothing else about detection changed: on the 474-book
  test library the result is identical to 0.16.0. Because epubveri's types are
  part of epubsana's public API, this makes the release a minor.
- **The json envelope's `convention` key is now `"0.6"`**, and `--help` says
  "Conforms to veripublica conventions v0.6".
- `Error` gains a `Nondeterministic` variant: if re-planning after a revert
  does not reproduce the plan the caller approved, the run stops with nothing
  applied.

## [0.16.0] - 2026-09-22

### Changed

- **epubveri floor raised to 0.16** (from 0.14), bringing epubcheck 5.4.0
  parity (0.15.x) and `aria-*` attribute value checks (0.16.0). No source
  change and no change to what epubsana proposes: on a 474-book test library
  the plan is identical before and after, and no repair introduces a finding.
  - Users running with usage messages (`-u`) will see new epubveri findings
    that epubsana does not repair — chiefly `OBS-001` for features EPUB 3.4
    marks as outdated (an NCX or `<guide>` in an EPUB 3 book, `-epub-` CSS
    prefixes). They are usage-level and change no verdict.
  - New invalid `aria-*` values are reported but deliberately not repaired: a
    wrong `aria-hidden` value might have meant either of two opposites, and
    removing the attribute exposes content the author hid from assistive
    technology.
  - Because epubveri's types are part of epubsana's public API, this floor
    change makes the next release a minor.

## [0.15.0] - 2026-09-12

### Added

- **`fix.fragment_wrong_path` — a link whose `#fragment` is real but has moved
  to another document** (`RSC-012` / `opf.content_document.dangling_fragment`,
  ConfirmNeeded). If exactly one document in the book defines that anchor, the
  path is written in front of the fragment, relative to the referring document;
  where the anchor turns out to be in the referring document itself, the link
  becomes a plain same-document `#fragment`.

  On real books this is an editor splitting a file at a page break and leaving a
  footnote link and its return link as bare fragments pointing into the wrong
  half. Third member of the family beside `fix.reference_wrong_path` and
  `fix.ncx_src_wrong_path`, sharing their machinery and their discipline:
  exactly one answer, or decline.

  It declines an anchor defined in several documents (which one the link meant
  is a guess), an anchor defined nowhere (only "drop the fragment" is available,
  and that loses the author's target), a target outside the reading order, and a
  reference not visible as a whole quoted attribute value.


- **`--format json`'s `summary` reports every counter it has a concept of.**
  Seven fields appear: `proposed`, and `warnings_before`/`warnings_after`,
  `infos_before`/`infos_after`, `usages_before`/`usages_after`.

  Under `--dry-run` the summary used to say `applied: 0, skipped: 0` while every
  item carried `"outcome": "proposed"` — so the summary and the items disagreed
  about the size of the run, and a consumer asking the summary how many fixes
  there were got zero while two sat in `items`. Every number was true and the
  document misled. The identity a consumer may now rely on is
  `applied + skipped + proposed == items.len()`.

  The severity counters are the same defect one field over. Three fixers here
  dispatch on `usage` or `warning` findings, so a run can clear real work while
  `errors_before`/`errors_after` do not move at all — and the summary described
  that as no change whatsoever. `reverted` stays absent rather than zero: a build
  that cannot revert has no concept of the value, and `0` would claim no revert
  happened where the truth is that none could.

  The wasm binding's `Summary` gains the same seven fields, its `skipped`
  remaining zero because the browser never declines.

### Changed

- **The envelope claims convention `0.5`.** The stability key is an assertion
  about this crate, not about its detector: it moves when epubsana implements a
  convention release, and the seven counters above are that release.

- **`fix.non_preferred_media_type` takes the replacement from the finding
  instead of from a table of its own.** epubveri has named the preferred media
  type in `params[1]` since 0.12.3; this crate went on consulting a five-row
  table written before that existed, which made it a second answer to a question
  the detector was already answering.

  It closes a hole the table could not see. Where epubveri declines to name a
  replacement — because the resource's own signature rules the candidate out, an
  `OTTO` (CFF) font declared `application/x-font-ttf` being the shape — a
  table-driven fixer renamed it anyway. No book on the 474-book shelf carries
  that shape (121 `application/vnd.ms-opentype` + 285 `application/x-font-ttf`
  declarations, none contradicted by its own bytes), so this closes a hole
  rather than repairing damage.

  Two declines are new and deliberate: a finding that names no replacement, and
  two findings about one declared type that name **different** replacements —
  which epubveri 0.14.1 can now legitimately produce for
  `application/font-sfnt`, because it answers that row from each file's own
  signature. The fix renames per declared type across a manifest, so it cannot
  honour both and proposes neither.

- **`application/font-sfnt` is now repaired where the detector decides it.** It
  was declined outright because SFNT is the container TrueType and OpenType
  share and EPUB 3.3 lists the spelling on *both* rows — the name cannot say
  which the file is. epubveri 0.14.1 answers it from the font's own signature
  (only `font/otf` admits `OTTO`), on its side of the boundary, where deciding
  what the defect is belongs. This crate still never opens a font. Zero books on
  the shelf carry the spelling, so nothing here moves today.

- **The envelope states epubsana's own convention version.** epubveri 0.13.x
  hard-coded its own key into every envelope built through
  `Envelope::for_tool`, so this crate's `--format json` was claiming *epubveri's*
  convention version; it happened to be right, both being `v0.4`. 0.14.0 made
  the key a required parameter. epubsana claims **`"0.4"`** and will move it
  when it implements v0.5.0, not when its dependency does. No output changes.

### Dependencies

- **epubveri floor raised to `0.14`** (from `0.13.7`) — a capability floor: the
  `params` contract the OPF-090 fixer now reads (an absent `params[1]` meaning
  *decline*, and only a real media type ever appearing in it) does not exist
  below it. Measured across the boundary on 474 books: the whole-shelf plan
  digest and the entire regression audit are byte-identical — 194 books planned,
  2,337 proposals, errors 40,584 → 15,719, 73 books fully valid, zero
  regressions at any severity.

### Documentation

- **`fix.navdoc_empty_nav`'s safety argument was overstated in 0.14.0 and is
  corrected.** That entry says the finding cannot say which `<ol>` it means. Only
  `params` cannot: `navdoc.ol.empty` is emitted with an `element_path`, which on
  every shelf book names the exact node. The fixer does not read it — a choice,
  not an absence.

  What actually makes its file dispatch safe is a **subset property**: for a
  typed `<nav>` whose single element child is an `<ol>`, epubveri always reaches
  the check that reports an empty list, so every node this fixer selects is one
  epubveri reported. No code changed and no behaviour was wrong; the reasoning
  was, and it is the reasoning a future session would rely on.

## [0.14.0] - 2026-09-09

**Minor rather than patch, and the reason is the dependency again.** epubveri
types are in this crate's public API — `ChangeReport::before` is an
`epubveri::report::Report` and `fixers::plan` takes one — so moving the floor
from `^0.13.2` to `^0.13.7` breaks a library consumer even though the CLI looks
unchanged. Same reasoning as 0.10.0, 0.12.0 and 0.13.0, each of which carried a
detector floor. This one goes further than tracking: it consumes
`epubveri::xmlext::is_xml_blank`, so the floor is load-bearing at compile time.

**Two bad repairs that shipped in 0.13.0 are fixed here**, both found by
whole-shelf audit rather than by any test, and both in fixers that looked
finished.

### Added

- **`fix.navdoc_empty_nav` — an optional `<nav>` in the navigation document
  whose `<ol>` holds no `<li>`** (`RSC-005` / `navdoc.ol.empty`, error). The
  whole `<nav>` is deleted, not just the list: leaving the `<nav>` behind
  produces `navdoc.nav.missing_ol` and `navdoc.nav.not_flat` in its place. A
  `landmarks` or `page-list` nav is optional, and one whose list is empty states
  nothing.

  **The finding cannot say which `<ol>` it means** — `params` is empty, and
  epubsana never reads a finding's position — so the fixer re-derives the target
  from the document. Four shapes emit the identical message and only one is
  repairable, so it declines the `toc` nav (deleting it would author
  `navdoc.document.missing_toc`), a list nested inside an `<li>`, a nav carrying
  a heading, and any subtree holding an `id` that a fragment link could name. A
  `<nav>` with no `epub:type` is never touched at all: its content model is
  unrestricted, so the detector reports nothing about it. Each decline is an
  answer the detector gave to a fixture, and each is pinned by a
  mutation-checked test.

  Measured on 474 books: **3 proposals on 3 books, exactly the finding count**,
  three errors cleared, nothing authored at any severity, and **one book becomes
  fully valid** (72 → 73). All three books are one producer's output, so the
  shape is not known to generalise.

### Fixed

- **`fix.manifest_dangling_item` no longer deletes the wrong item when two share
  an `id`.** One book on the 474-book shelf declares two `<item id="added2">` —
  one naming the missing font the finding is about, one naming a font the
  container really holds. The lookup took the first match and deleted the
  *present* one: the reported `RSC-001` never moved, an `OPF-003` was authored,
  and a real resource lost its only manifest declaration. The fixer now declines
  when the id is not unique, because `<itemref idref>` and
  `<meta name="cover" content>` are ambiguous on exactly the same book.

  **The error count went down while the book got worse** — deleting one of the
  two items cleared both `duplicate id "added2"` errors as a side effect — which
  is why only `regression_audit`, which watches for findings that did not exist
  before, could see it.

- **`fix.manifest_dangling_item` no longer drops an item named by a `<spine>`
  attribute.** `toc` (the NCX) and `page-map` (Adobe's extension) both hold a
  manifest id and neither is an `<itemref>`, so the spine walk the fixer's other
  checks use cannot see them. Dropping the item named by
  `<spine page-map="_page_map_">` cleared `RSC-001` and authored `OPF-063` in its
  place — the same trade the navigation-document guard already refuses. `toc` is
  guarded on the argument that it is the same shape; no shelf book has a dangling
  NCX item.

  Both defects are live in 0.13.0 on crates.io. Together the guards cost exactly
  **two of the fixer's eight whole-shelf proposals** — the plan digest over 474
  books loses those two lines and nothing else — and take `regression_audit` back
  to introducing nothing at any severity.

- **Four sites no longer treat a NO-BREAK SPACE as emptiness.** `str::trim`
  strips Unicode whitespace, so an element whose entire content is `&#160;`
  looked empty. epubcheck 5.3.0 does not agree, and epubveri stopped agreeing at
  0.13.7. Two of the four sites *delete* on that judgement
  (`fix.empty_metadata_element`, `fix.empty_dc_date`), one decides whether to
  **overwrite** a `<title>` (`fix.empty_title`), and one decides whether to
  unwrap a nested anchor — where the argument is not epubcheck parity but simply
  that an NBSP is a space a reader can see.

  **The upstream fix does not cover this, which is the part worth knowing.**
  `fix.empty_metadata_element` dispatches per *file* and then re-derives every
  droppable element itself, so a finding disappearing upstream does not stop the
  deletion: with an NBSP-only `<dc:description>` beside a genuinely empty
  `<dc:source>`, epubveri reports only the second and epubsana dropped both.

  All four now read `epubveri::xmlext::is_xml_blank`, rather than a local copy,
  so the family has one spelling for "is this element empty". Verified by
  fixture, because no book on the 474-book shelf holds the shape — the
  whole-shelf plan digest is byte-identical across the change.

### Changed

- **The epubveri floor is `0.13.7`** (from `0.13.2`, five upstream releases).
  Through 0.13.6 this was tracking only: no source change was needed, and both
  the whole-shelf plan digest and the whole `rule_census` are **byte-identical**
  across that boundary — none of the eleven false positives 0.13.3 closed had a
  population on this shelf. **0.13.7 is a correctness floor**, and the first that
  is also an API floor: the NBSP predicate above is consumed from it.

## [0.13.0] - 2026-09-02

**Minor rather than patch, and the reason is the dependency.** epubveri types are
in this crate's public API — `ChangeReport::before` is an `epubveri::report::Report`
and `fixers::plan` takes one — so moving the floor from `^0.11` to `^0.13` is a
breaking change for a library consumer, whatever it looks like from the CLI. Same
reasoning as 0.10.0 and 0.12.0, both of which carried a detector floor for the
same reason.

### Fixed

- **`fix.manifest_dangling_item` no longer drops a manifest item that something
  in the book still links to.** The absent `cover.jpg` was reported once against
  the manifest (`RSC-001`); dropping the declaration reported the same absent
  file again against the reference that named it (`RSC-007`), leaving the book's
  error count **6 before and 6 after** — a trade, not a repair, and the kind an
  instrument watching totals calls a success. It is the shelf's only regression
  and the same class as the nav-document one this fixer already guards against.

  Found by the corpus rather than by a test: the shelf grew 385 → 444 books and
  one of the new ones has the shape. `docs/FIXERS.md` records that an earlier
  session ran exactly this check **by hand** — grepping every content document,
  the NCX and the OPF — on a 171-book corpus where it happened to pass; the guard
  is that check made permanent.

  It costs one of the fixer's seven whole-shelf proposals and nothing else: the
  plan digest over 444 books loses that single line, and `regression_audit` goes
  back to introducing nothing at any severity.

### Changed

- **The epubveri floor moves to `0.13.2`** (from `0.11.0`), covering eight
  upstream releases. **No source change**; 225 + 22 tests green before the
  manifest was touched, and the whole-shelf plan digest is **byte-identical**
  across the boundary — 444 books, 180 planned, 2,315 digest lines, same
  `--apply` indices, tiers and preview notes (`plan_ab.rs`, `426e3dc9…`). All 36
  rule slugs this crate dispatches on exist verbatim at 0.13.2, and 0.13.0's one
  breaking library change (`rng::ElementFault::MissingAttribute` gaining a
  payload) misses a consumer that reads `violation_kind` and never `rng::`.

  **This is a tracking move, not a new floor class.** Nothing below 0.13.2 is
  required by a fixer. What it buys is the numbers epubsana *prints*: those are
  the detector's, and below 0.13.2 they are inflated on EPUB 2 books — upstream
  issue #94 stopped blaming the children of an element the grammar defines
  nowhere, which removes 1,878 shelf-wide errors from
  `opf.content_document.schema_violation` (41,140 → 39,262). On the 180 books
  this crate can propose for, the before/after pair moves 38,684 → 16,306 to
  **37,986 → 15,572**; every recorded total from a previous run is incomparable
  across this boundary rather than improved or regressed.

  Three populations moved and none reaches an edit, each checked rather than
  assumed: `opf.package.schema_violation` gains two EPUB 2 books carrying
  `prefix`, which `fix.epub3_attr_in_epub2_package` **sees and declines** — it
  accepts exactly two shapes, and `prefix` is authored information EPUB 2 has
  nowhere to put; `opf.content_document.duplicate_id` gains 36 findings at
  positions previously silent (76 → 112) in the same 7 books, which
  `fix.content_document_duplicate_id` groups per id, so its 16 proposals do not
  move; and `opf.manifest_item.filename_contains_space` was renamed
  `ocf.filename.contains_space`, a key this crate does not dispatch on.

## [0.12.0] - 2026-08-22

### Added

- **A 35th fixer: `fix.ncx_src_wrong_path`** (`RSC-007` /
  `opf.ncx.content_src_missing_resource`, ConfirmNeeded). A `<navPoint>`'s
  `<content src>` names a file that is not at that path, but the container still
  holds it under the same name. When **exactly one** entry carries that basename,
  the path is rewritten to point at it, relative to the NCX; a fragment, if
  present, is carried across and must already exist in the target.

  It is the NCX member of a family repaired at four other sites — the content
  document, the `<guide>`, the manifest item and `@font-face` — and it **shares
  the target decision with `fix.reference_wrong_path`** rather than re-deriving
  it, so the guards cannot drift between the two. `css.url.missing_resource` is
  the one member still open.

  **This rule was closed as unrepairable and re-opened by the corpus.** Probed on
  2026-08-12 across 157 books, all seven findings pointed at files simply absent
  from the book: nothing to repair toward. At 385 books there are 46 findings in
  5 books and exactly one has the determinate shape — a Calibre book whose NCX
  says `OEBPS/Text/titlepage.xhtml` while the file sits at the container root.
  The same reopening happened to `opf.content_document.reference_missing_resource`
  on 2026-08-07. A closure is a statement about the books you had.

- **A 34th fixer: `fix.lang_xmllang_mismatch`** (`RSC-005` /
  `opf.content_document.lang_xmllang_mismatch`, AutoSafe). One element carries
  both `lang` and `xml:lang` and they disagree; when exactly one of them is
  **empty**, the other's value is written into it.

  An empty attribute states no language — HTML reads `lang=""` as *unknown*,
  which is the absence of a claim rather than a competing one — so filling it
  from its populated sibling destroys nothing and makes the element say once what
  it already said. The book's declared language does not change.

  **It declines when both values are populated, and that is the whole judgement
  in it.** `lang="en"` against `xml:lang="fr"` is two real claims about what
  language the text is in, and picking one is editorial. The shelf has no such
  book, so that branch is carried by argument and a unit test rather than by
  evidence — worth knowing if one ever turns up.

  EPUB 3 only, upstream: epubcheck asserts the agreement in `epub-xhtml-30.sch`
  and XHTML 1.1 declares the two attributes independently, so the rule never
  fires on EPUB 2 and no version read is needed here. On the 375-book shelf: 4
  findings in 1 book, all `lang="tr"` against an empty `xml:lang`.

- **`fix.ncx_play_order` now also answers `ncx.play_order.no_origin`**, closing
  the fourth and last of epubveri's `playOrder` rules. The repair did not change:
  a 1-based dense renumbering starts at 1 by construction, so the fault had always
  been covered — the fixer simply never *ran* on a book whose only fault was the
  missing origin, because that rule was absent from its dispatch list. Two shelf
  books were in exactly that state, each a single `<navPoint>` carrying
  `playOrder="0"`, and each got no proposal at all.

  Nothing in the code or its tests could show this: the repair logic was right and
  every test supplied one of the other three rules. **When a family's repair is one
  function, audit the dispatch list against the detector's rule list rather than
  against the repair.** Note also that epubveri compares the origin as a string
  (per the Schematron) while gaps compare numerically, so a padded
  `playOrder="01"` draws `no_origin` alone and would have gone unrepaired too.

- **A 33rd fixer: `fix.ncx_content_src_spaces`** (`RSC-020` /
  `opf.ncx.content_src_unencoded_space`, AutoSafe). Percent-encodes a raw space
  in a `<navPoint>`'s `<content src>`, the NCX sibling of the manifest-href fixer
  that has shipped since 0.5.0. Same argument, same edit: a `src` is a URL, a raw
  space is not a legal URL character, and `%20` resolves back to exactly the same
  container entry. The file is not renamed.

  **Encoding only the manifest left such a book invalid**, and until epubveri
  0.9.26 nobody could see it — the NCX references were not reported, so the older
  fix looked complete. It was never complete; it was unobserved. epubveri
  measured all three states against epubcheck 5.3.0: both references raw is
  invalid in both tools, manifest-only encoded is *still* invalid, both encoded is
  valid in both.

  One document is usually named by many navigation points — 28 of them in the
  worst book on the shelf — so the fix is planned once per NCX and encodes every
  element carrying a flagged value. On the 375-book shelf: 3 books, 65 findings,
  all cleared, one book newly valid, no regressions.

  `PKG-006` survives the fix and should: it is a *warning* about the space in the
  ZIP entry name itself, and the book's verdict is valid with it present.

- **`ChangeReport::before` — the detection report the run started from.** It was
  computed, reduced to `fatals_before`/`errors_before`, and dropped. Keeping it
  is the first step toward telling the two halves of `No fixes to propose.`
  apart: *a human repairs this in an editor* and *nobody should repair this
  automatically* are opposite claims, and the second is the stronger thing this
  tool can say.

  No output changes yet. A test pins the retained report and the printed counts
  to the same detection so the two cannot drift, and the plan over the 385-book
  shelf is unchanged.

  One limit is documented on the field rather than discovered later: there is no
  link from a fix back to the findings it cleared — a fixer groups many findings
  into one proposal — so the residue cannot be computed exactly from this yet,
  and matching on `(id, rule)` would be an approximation, not the answer.

- **`data.index` in the WASM report.** `Session.report()` claims to return the
  machine envelope's `inputs[i]` shape, and one field was missing from it: the
  fix's 1-based plan position, which is the selector `epubsana --apply` accepts.
  A report saved from the browser is now the same document a plugin gets from
  the CLI.

  Note the two indices are different numbers on purpose. `Plan.fixes[].index` is
  0-based — it indexes the array JS holds and is what `Session.apply` takes —
  while `data.index` is 1-based because the CLI selector is. Both are documented
  at each other.

### Changed

- **The six fixers that reach into `schema_violation` no longer match English
  prose.** They dispatch on `violation_kind` through one helper,
  `is_schema_violation(m, rule, kind)`, instead of on `text.starts_with(…)`.
  That rule is a whole RELAX NG grammar rather than a family, so a fixer has to
  say which *kind* of violation it repairs; until epubveri 0.10.0 the only way
  to say it was to read the message.

  The old matching failed safe — a reworded message made a fixer go quiet rather
  than edit the wrong node — but the wording moved twice in two weeks and each
  move was a silent loss of coverage nothing here could detect.

  No behaviour change, measured rather than assumed: the plan over the 385-book
  shelf is byte-identical, and those six sites carry roughly half of its 2,156
  proposals, so a kind that was not being read would have emptied it. One site
  did get stricter — the misplaced-inline-element predicate matched `element "`,
  which is three kinds, and is now `ElementNotAllowed` alone; nothing on the
  shelf depended on the looser reading.

- **The `epubveri` floor moves to 0.11.0.** 0.10.0 is what epubsana actually
  needs — it carries `violation_kind` — but a caret on `0.10.0` stops before
  0.11.0, so leaving it there would strand library consumers on a line epubveri
  had already left the same day. 0.11.0's change is entirely in its CLI (`-u` now
  gates `--format json` and `--format ids`); `validate_bytes` still returns every
  finding at every severity. Verified rather than trusted: the schema-violation
  census is byte-identical across the two, and so is the plan.

- **What 0.10.0 brought, and why it is the capability floor.** `report::Message`
  gained `violation_kind`, the machine token for which of six kinds a schema
  violation is. The floor is a *capability* one: epubsana now
  carries the only mechanical check that a seventh kind was ever added
  (`ViolationKind::ALL`, asserted by name in a test), and below 0.10.0 that
  check cannot compile. See `veripublica/epubveri#85` for the agreed contract.

  Measured before the bump against the unreleased build and again after release,
  on 385 books: the plan is **byte-identical** — 152 books planned, 2,156
  proposals, the same `--apply` indices, tiers and previews — while 11,334
  finding positions moved underneath (0.10.0 reports an attribute fault at the
  attribute rather than at its element). epubsana reads no position anywhere.

  Whole-shelf audit on 0.10.0: errors in touched books 38,157 → 16,180, all
  findings at every severity 39,939 → 17,734, 57 books become fully valid,
  **zero regressions**.

- **The `epubveri` floor moved to 0.9.26** earlier in this cycle, which is where
  `opf.ncx.content_src_unencoded_space` is born. Below it the new fixer is not
  wrong but silent, and a silent half-repair returns a book that is still invalid
  — an outcome a user cannot tell apart from "epubsana could not help".
  `Cargo.toml` carries the full reasoning, including why this floor is a
  completeness one rather than the usual correctness one.

### Fixed

- **A rustdoc gate in CI, and the defect it caught on arrival.** Nothing ran
  `cargo doc`, and a public doc comment linked to a private item — shipped in the
  previous release. `RUSTDOCFLAGS="-D warnings" cargo doc` is a CI step now. The
  tip came from epubveri, which had found six of its own the same way.

- **`VERSION`'s `.dirty` flag no longer goes stale.** `build.rs` re-bakes when
  `.git/HEAD`, `.git/index` or the branch ref changes, but asked
  `git status --porcelain`, which also counts *untracked* files — and creating or
  deleting one touches none of those. The corpus-audit examples are copied into
  `examples/` to run and deleted afterwards, so every binary built in between
  baked `.dirty` and kept it long after the tree was clean. It now asks
  `--untracked-files=no`, the same question the watch list answers. Tracked and
  staged changes still flag.

- **`fix.content_properties` no longer writes an EPUB 3 attribute into an EPUB 2
  package.** `properties` does not exist in OPS 2.0.1, so on a `version="2.0"`
  book the fix cleared the reported `OPF-014` and produced
  `attribute "properties" is not allowed here` in its place — an error the book
  did not have before. The fixer now declines on such a package outright: there
  is no edit that repairs the book, so declining is the repair.

  Found by the whole-shelf regression audit after moving to epubveri 0.9.26, not
  by any test. The chain begins upstream: epubveri 0.9.20 widened its remote-URL
  predicate to match epubcheck (any scheme but `data:` and `file:`), which made
  Calibre's `url(res:///system/fonts/…)` a remote reference and raised `OPF-014`
  on the stylesheet. On the 375-book shelf the rule fires in 6 books, 5 of them
  EPUB 3 and correct; the one EPUB 2 book was the shelf's only regression. Its
  error count was unchanged by the repair — a real finding was being traded for
  an authored one.

  Two fixers here were undoing each other: `fix.epub3_attr_in_epub2_package`
  exists to *remove* exactly the attribute this one was adding, and neither read
  the package version. A package whose `version` cannot be read is not treated as
  EPUB 2, so an unparseable package loses no repair.

## [0.11.0] - 2026-08-13

### Added

- **A 32nd fixer: `fix.font_face_missing_target`** (`RSC-007` /
  `css.font_face.missing_target`, ConfirmNeeded). Deletes a `@font-face` rule
  whose font file is not in the book. The font cannot load and never could, so
  text using that family already falls back to a substitute — removing a rule
  that never applied changes nothing a reader sees.

  **The first fixer to touch CSS, and no CSS parser was added.** It finds an
  at-rule's braces and nothing more; the crate still runs on five dependencies.
  This does not open the rest of the `css.*` family, which is open-ended in a way
  this member is not.

  **Declines a rule holding more than one `url(`** — a second source may be
  present and working, and choosing between them would be editing a stylesheet
  rather than deleting a dead rule. That objection is what kept this unbuilt;
  measuring answered it, since every affected rule on the shelf holds exactly one
  source. Also declines a rule whose braces do not delimit it.

  Error severity, so unlike the last two fixers this one moves the validity line:
  **one book on the shelf goes fully valid.** Deleting the rule also clears the
  `css.font_face.leaks_container_root` errors and `css.font_face.declared`
  notices attached to the same declarations.

### Changed

- **`fix.empty_lang` now fills the root `<html>` language instead of deleting
  it.** An empty `lang=""` / `xml:lang=""` on the root element is set to the
  book's own `<dc:language>` — the original spelling and quote character are
  kept. Off the root, the attribute is still deleted so the element inherits from
  its parent.

  Suggested by Doitsu on MobileRead, and the corpus decided it: **all 447 empty
  language attributes on the 157-book shelf sit on `<html>`**, where there is no
  ancestor to inherit from — so deleting left a document declaring no language at
  all. The value is read out of the book, never invented, the same way
  `fix.empty_title` reads a title out of the book's own table of contents.

  Falls back to deleting when the package declares no `<dc:language>`, more than
  one, an empty one, or a value that is not a well-formed language tag
  (`en_US`, `turkish`).

## [0.10.0] - 2026-08-13

### Added

- **`--apply <LIST>`: apply exactly the fixes you name, and nothing else.**
  Selectors are 1-based plan indices, fix ids such as `fix.html_entities`, or a
  mix; anything numeric is always an index. The mode asks nothing and is refused
  alongside `--dry-run`, `--yes` and `--auto-safe`, which would each decide
  differently.

  This is what an editor plugin needs. Until now the only non-interactive mode
  was `--yes`, which approves *everything* — so a host application could show a
  user the plan and then had no way to act on the subset they picked. Pair
  `--dry-run` with `--apply` and the asking happens in the host's own interface,
  with epubsana still applying only what was approved.

- **`data.index` on every `fix` item in `--format json`** — the selector to feed
  back to `--apply`, so the round trip does not depend on counting items.

- **Every edit now names the file it touches.** `data.changes` entries carry a
  `path` alongside the description, so the set of files a run modified is
  readable straight out of the report — no opening the repaired EPUB and
  comparing it against the original.

- The human report now numbers each fix (`[1]`, `[2]`, …), matching those
  indices.

- **A 30th fixer: `fix.empty_metadata_element`** (`OPF-072` /
  `opf.metadata.empty_element`, ConfirmNeeded). Drops empty optional Dublin Core
  elements — `dc:coverage`, `dc:source`, `dc:rights` and the rest — from an
  EPUB 2 package document. An empty element states nothing, and every element the
  rule can reach is optional, so its absence is valid.

  `dc:title`, `dc:identifier` and `dc:language` are never dropped (deleting an
  empty required element would trade "empty" for "missing"), `dc:date` is left to
  `fix.empty_dc_date`, and an element a `<meta refines="#id">` points at is left
  alone so the refinement is not orphaned.

  **This changes no verdict.** `OPF-072` is usage severity, so no book becomes
  valid because of it; what it removes is noise from an epubcheck report.

- **A 31st fixer: `fix.non_preferred_media_type`** (`OPF-090` /
  `opf.manifest_item.non_preferred_media_type`, ConfirmNeeded). Renames a
  manifest item's `media-type` from a superseded Core Media Type name to the
  current one — `application/vnd.ms-opentype` → `font/otf`, `text/javascript` →
  `application/javascript`, and three others. Both names denote the same format,
  so this renames a declaration and asserts nothing new about the file.

  **`application/font-sfnt` is declined** and stays declined: SFNT is the
  container TrueType and OpenType share, so the name cannot say which the file
  is, and deciding would mean reading the font's own bytes.

  **This changes no verdict either.** `OPF-090` is usage severity.

### Changed

- **`data.changes` in `--format json` is now an array of objects, not of
  strings.** Each entry was a bare description; it is now
  `{"path": "...", "note": "..."}`, where `note` is the previous string
  unchanged.

  This is a breaking change for anything reading those strings, taken
  deliberately rather than adding a second parallel field: epubsana is pre-1.0,
  `data` is tool-owned by the shared format spec, and carrying two ways to say
  the same thing forever is worse than one break now. Reading `.note` restores
  the old value.

  The path was always there — `Change` has carried it since the beginning and the
  JSON emitter discarded it. Doitsu identified this on MobileRead while writing a
  Sigil plugin, having had to open the repaired file and diff every entry to find
  out what had changed.

  The WASM `Session` API is unaffected: its `preview` already carried `path`. Its
  `Report` items now match the CLI's JSON, as they were always meant to.

### Notes

- **Planning is deterministic, and `--apply` now depends on it**: the same input
  and the same epubveri version produce the same fixes in the same order, which
  is what makes an index from one run meaningful in the next.
- A selector matching nothing fails the run and writes no file, rather than
  applying whichever selectors did match.
- A fix spanning several files produces one `changes` entry per file, so `path`
  also answers "what would this touch" under `--dry-run`, before anything is
  applied.
- `fix.mimetype_packaging` reports `"path": "mimetype"` while that entry's *bytes*
  stay identical — only its position and compression change. A consumer copying
  changed files back cannot reproduce that fix from the path alone.

## [0.9.1] - 2026-08-11

### Added

- **A fixer for a `<guide>` reference whose fragment resolves to nothing**
  (`RSC-012` / `opf.guide.reference_fragment_not_defined`, a rule new in epubveri
  0.9.16). The reference names a document that exists and parses, at a `#fragment`
  that document does not define — on the shelf, a `filepos…` anchor left behind by
  a MOBI conversion, pointing into a split file that holds no ids at all.

  The fragment is dropped and the path kept:

      <reference type="toc" href="Text/ch1.html#filepos16691"/>
      →
      <reference type="toc" href="Text/ch1.html"/>

  This changes no behaviour, which is the argument for it: a fragment resolving to
  no `id` already opens the document and lands at the top, exactly where the
  fragment-less href lands, so the edit writes down what the book already does.
  The author's real choice — *which* document is the landmark — is untouched.
  Dropping the whole reference, as the two sibling guide fixers do, would have
  thrown away working navigation; repointing the fragment at some other `id` would
  have been inventing.

  It declines when dropping the fragment would make the reference identical in
  `(type, href)` to another one in the same guide — that would clear an `RSC-012`
  by creating an `RSC-017` (`duplicate_reference`), leaving the book no better.
  The check runs over the whole post-edit guide, so two flagged references that
  would collide with *each other* are both declined rather than silently merged.

  This completes the `opf.guide` family for the second time: it was closed at two
  rules on 2026-07-18, and epubveri 0.9.16 added a third. A family is closed
  against the rules that exist, not for good.

- **A 30th fixer: `fix.empty_metadata_element`** (`OPF-072` /
  `opf.metadata.empty_element`, ConfirmNeeded). Drops empty optional Dublin Core
  elements — `dc:coverage`, `dc:source`, `dc:rights` and the rest — from an
  EPUB 2 package document. An empty element states nothing, and every element the
  rule can reach is optional, so its absence is valid.

  `dc:title`, `dc:identifier` and `dc:language` are never dropped (deleting an
  empty required element would trade "empty" for "missing"), `dc:date` is left to
  `fix.empty_dc_date`, and an element a `<meta refines="#id">` points at is left
  alone so the refinement is not orphaned.

  **This changes no verdict.** `OPF-072` is usage severity, so no book becomes
  valid because of it; what it removes is noise from an epubcheck report.

- **A 31st fixer: `fix.non_preferred_media_type`** (`OPF-090` /
  `opf.manifest_item.non_preferred_media_type`, ConfirmNeeded). Renames a
  manifest item's `media-type` from a superseded Core Media Type name to the
  current one — `application/vnd.ms-opentype` → `font/otf`, `text/javascript` →
  `application/javascript`, and three others. Both names denote the same format,
  so this renames a declaration and asserts nothing new about the file.

  **`application/font-sfnt` is declined** and stays declined: SFNT is the
  container TrueType and OpenType share, so the name cannot say which the file
  is, and deciding would mean reading the font's own bytes.

  **This changes no verdict either.** `OPF-090` is usage severity.

### Changed

- **The `epubveri` floor moves `0.9.7` → `0.9.16`**, for the same kind of reason
  the 0.9.7 floor exists. Below 0.9.16, a package in the OEBPS 1.2
  (`openebook.org`) namespace was judged by EPUB 2's rules and drew six invented
  errors, one of them from a package grammar bound to the OPF namespace — which is
  exactly what `fix.epub3_attr_in_epub2_package` dispatches on. On such a book that
  fixer could have proposed deleting attributes from a package that was correct.

  Unlike the `empty_title` case that set the previous floor, this one is **argued
  rather than measured**: the corpus holds no OEBPS 1.2 book, so there is nothing
  to reproduce it on.

  Measured across the bump on 146 books, nothing else moved: the whole-shelf
  regression audit is byte-identical between 0.9.14 and 0.9.16, and the full rule
  census differs by exactly one row — the new guide-fragment rule, 1 finding in 1
  book. epubveri 0.9.16 also lengthened two message texts; the three fixers that
  match `opf.content_document.schema_violation` by message shape match a prefix,
  so they are unaffected.

## [0.9.0] - 2026-08-09

Twenty-four fixers to **twenty-eight**, plus the widest single extension this
project has made. On the shared shelf — 125 books, epubveri 0.9.14 — errors fall
**13,141 → 4,027** over the 28 books epubsana touches, **six** books reach fully
valid, and both whole-shelf instruments report **nothing introduced anywhere**.

Two things in here were found by the instruments rather than by reading code, and
both are the reason those instruments exist. The `<blockquote>` extension came
from a shape census that showed stray text is reported in exactly two containers
on 125 books. The identity fixer's first cut cleared `OPF-030` and produced three
new `NCX-001`s — an edit that was correct while the *book* got worse, which no
unit test can see.

One was found the other way, by reading epubveri's source: the `playOrder`
renumbering was target-blind and could have *created* the mismatch it now
repairs, on a book shape the corpus does not contain.


### Added

- **A fixer for an anchor target wrapped around a link**
  (`htm.epub2_dom.nested_anchor`). On the shelf every case is one shape — a
  footnote reference whose **outer** `<a>` carries no `href`:

      <a id="bookmark1"><sup><a href="#footnote1">1</a></sup></a>

  That outer element is not a link but an **anchor target**, the legacy way of
  naming a position from before every element could hold an `id`. It is unwrapped
  and the `id` moves to its single child, so `#bookmark1` still resolves, to an
  element at the same place in the same rendered line.

  Declines when the outer anchor has an `href` (a real link, and which of two
  nested links to keep is not ours to decide), when it carries any attribute
  besides `id`, when the child already has one, or when it wraps more than that
  one child. 6 findings in one book, all repaired, nothing introduced.

- **A fixer for a package whose declared identifier points at nothing usable**
  (`opf.package.unique_identifier_unresolved` + `opf.package.opf_identifier_not_empty`).
  Two rules, one defect at two stages, hitting disjoint sets of five books each:
  either no `<dc:identifier>` carries the id `unique-identifier` names, or the one
  that does is empty. The declared id is attached to the book's single real
  identifier, and any leftover empty element is dropped.

  **It invents nothing.** The value was already in the book, written by its
  producer; the id was already in the package, written in the attribute. The
  repair only attaches one to the other — the same principle as `empty_title`
  moving a TOC label the author wrote.

  **The whole-shelf audit earned its keep here.** The first cut cleared `OPF-030`
  and produced **three new `NCX-001`s**: making the package identifier resolvable
  is what first lets epubveri compare the NCX's `dtb:uid` against it, so the
  repair *unmasked* a pre-existing mismatch. No unit test could have caught that —
  the edit was correct and the book ended up worse. The `dtb:uid` now syncs in the
  same proposal, on the pattern `fix.manifest_dangling_item` already set.

  **Measured: 10 findings across 10 books, 3 repaired and 7 declined** — and the
  declines are the point. Four books carry both a UUID and an ISBN with no `id` on
  either, where which identity is canonical is an editorial decision; two carry no
  `<dc:identifier>` at all, where the repair would have to generate one. With the
  NCX syncs the run clears 8 findings and introduces nothing.

- **A 30th fixer: `fix.empty_metadata_element`** (`OPF-072` /
  `opf.metadata.empty_element`, ConfirmNeeded). Drops empty optional Dublin Core
  elements — `dc:coverage`, `dc:source`, `dc:rights` and the rest — from an
  EPUB 2 package document. An empty element states nothing, and every element the
  rule can reach is optional, so its absence is valid.

  `dc:title`, `dc:identifier` and `dc:language` are never dropped (deleting an
  empty required element would trade "empty" for "missing"), `dc:date` is left to
  `fix.empty_dc_date`, and an element a `<meta refines="#id">` points at is left
  alone so the refinement is not orphaned.

  **This changes no verdict.** `OPF-072` is usage severity, so no book becomes
  valid because of it; what it removes is noise from an epubcheck report.

- **A 31st fixer: `fix.non_preferred_media_type`** (`OPF-090` /
  `opf.manifest_item.non_preferred_media_type`, ConfirmNeeded). Renames a
  manifest item's `media-type` from a superseded Core Media Type name to the
  current one — `application/vnd.ms-opentype` → `font/otf`, `text/javascript` →
  `application/javascript`, and three others. Both names denote the same format,
  so this renames a declaration and asserts nothing new about the file.

  **`application/font-sfnt` is declined** and stays declined: SFNT is the
  container TrueType and OpenType share, so the name cannot say which the file
  is, and deciding would mean reading the font's own bytes.

  **This changes no verdict either.** `OPF-090` is usage severity.

### Changed

- **`fix.ncx_play_order` now repairs all three `playOrder` faults, and no longer
  risks creating one.** epubveri reports `duplicate` (different targets sharing a
  number), `target_mismatch` (one target reached by different numbers) and `gap`
  separately, and they interlock — satisfying one naively breaks another. The
  fixer now reassigns the whole NCX as the format defines: 1-based, dense, in
  document order, with elements naming the same target sharing the first number
  that target was given.

  The previous version numbered by position in the file — unique and dense, but
  **target-blind**, so on a book whose navigation reaches one position by two
  routes it would have *created* `target_mismatch`. No shelf book had that shape,
  so no audit could have shown it; the defect surfaced from reading epubveri's own
  rule, which skips a repeated number when all its holders name the same target.
  A corpus cannot find that class of defect; the detector's source can.

  The renumbering now **parses** the NCX rather than scanning it for
  `playOrder=`, since a target cannot be read off a string — so an NCX that will
  not parse is declined rather than rewritten, consistent with the other
  structural fixers.

  **Measured:** 8 `target_mismatch` and 1 `gap` cleared on top of the 14
  `duplicate`, nothing introduced, and **one more book reaches fully valid**.

- **The body-level wrapper now also works inside `<blockquote>` — the single
  largest lever this project has found.** XHTML 1.1 requires block content in
  `<blockquote>` exactly as it does in `<body>`, and the 10 EPUB 2 books added on
  2026-08-08 carry 2,508 stray-text and 3,009 incomplete-content findings there.

  **The two messages are one defect seen from opposite ends**, which is why both
  now trigger the fixer: a `<blockquote>` holding only text is *stray text is not
  allowed directly in "blockquote"* **and** *element "blockquote" has incomplete
  content*, because its model needs at least one block child. One wrap clears
  whichever fired — verified on real books before a line was written: one file
  went `{incomplete 53, stray 54, span 1}` → `{}`, another
  `{incomplete 96, span 98, img 7}` → `{img 7}`, the inline elements clearing as
  part of the run.

  **The container set is now a principle rather than a name:** the containers
  whose XHTML 1.1 model requires block content and admits `<div>` — `body` and
  `blockquote`. `<ol>`/`<ul>` want an `<li>` and `<head>` a `<title>`, wrappers
  that assert what the content *is*, so they stay declined. On the 125-book shelf
  that rule is not a compromise but the whole population: stray text is reported
  in exactly those two containers and nowhere else.

  **Measured:** findings cleared through `schema_violation` go **1,273 →
  8,624**, total cleared 1,745 → **9,096**, books touched 25 → 26, and both
  whole-shelf instruments still report **nothing introduced anywhere**.

  Honest ceiling: this does *not* clear all 3,009 incomplete-content findings,
  any more than it clears all 403 on `<body>` (it clears 2 of those). The rest
  are containers whose only children are `<figure>`/`<section>` — elements XHTML
  1.1 does not have — where the repair would be renaming, which epubsana
  deliberately does not do.

- **Tracks `epubveri` 0.9.14.** Zero source change; `styloria` 0.8 → 0.9 comes
  along transitively. Upstream's own figure verified from here: the only
  `(id, rule)` pair that moved is `CSS-008 / css.stylesheet.invalid_selector`,
  **0 → 21** in one book, and the shelf run confirms it passes straight through —
  errors before **13087 → 13108** and after **3991 → 4012**, the same +21 on both
  sides, because no fixer of ours consumes it. Everything else identical, zero
  regressions.

  Two upstream items worth recording even though they move nothing here:

  - **`RSC-010` gained its fallback clause**, the defect diagnosed from this side
    on 2026-08-08 (a nav/NCX link to a non-Content-Document is legal when the
    manifest declares a fallback chain reaching one). No shelf book has the
    shape; the IDPF `haruko-jpeg` sample that prompted it loses its three errors.
  - **epubcheck's JSON and XML reports cap identical messages at 25**
    (`CheckMessage.java`, `MAX_LOCATIONS`), with the "N additional locations"
    line commented out — so a consumer sees a truncated list with no indication
    anything was dropped. epubsana runs no second oracle, so nothing here is
    affected, but any cross-tool count taken from epubcheck's JSON is
    incomparable above 25 per message. Recorded so it is never quoted by
    accident.

- **Tracks `epubveri` 0.9.12** (from 0.9.9). Zero source change again; the shelf
  grew to **125 books** the same day. Re-measured: errors **6376 → 4631** over
  the 25 books epubsana touches, **5** books reach fully valid, **nothing
  introduced** by either whole-shelf instrument. Every fixer's proposal count is
  unchanged, which is the answer to upstream's heads-up: 0.9.12 adds **171**
  `element "img" is missing a required attribute` findings across 10 books, and
  none of them reaches a fixer of ours.

- **`handled_rules()` now lists `ncx.uid.package_identifier_mismatch` and
  `ocf.mimetype.not_first_entry`.** Both sites were rule-less when their fixers
  were written, so those fixers dispatch on the bare `NCX-001` / `PKG-006` id;
  epubveri 0.9.11 named them. The dispatch is unchanged — our floor is 0.9.7,
  where the slugs do not exist — but a census reading this list would otherwise
  have filed two rules we *do* fix under "no fixer at all", which is exactly the
  mislabelling the list exists to prevent.

### Not built, deliberately

- **`<img>` with no `alt` (171 findings / 10 books, the widest-spread shape on
  the shelf) is a decline, and upstream predicted it would be.** XHTML 1.1 makes
  `alt` required where HTML5 does not, so this is one of the few places EPUB 2 is
  the stricter version. There is no determinate repair: `alt=""` is correct for a
  decorative image and wrong for a meaningful one, and nothing in the finding —
  or in the book — says which. Supplying either would be inventing content, which
  is the line `empty_title` already draws. Recorded in `docs/COVERAGE.md` rather
  than left to be re-derived.

## [0.8.0] - 2026-08-07

Two fixers, twenty-five to **twenty-six**, and the epubveri 0.9.9 bump. Measured
on the shared shelf — which grew to **115 books** the same week — errors fall
**6220 → 4475** over the 25 books epubsana touches, **5** books reach fully
valid, and both whole-shelf instruments report **nothing introduced anywhere**.

The release's own lesson is in the second fixer: `reference_missing_resource` was
investigated on 2026-08-06, found to be nine unrepairable bare hostnames, and
written off as human-only. The shelf grew, the new books carried a different
shape entirely, and a fixer shipped for it a day later with the detector
unchanged. **A rule closed as unrepairable is closed for that corpus, not for
good** — recorded in `docs/COVERAGE.md` with the habit it argues for.


### Added

- **A fixer for a reference whose path is stale but whose target is still in the
  book** (`opf.content_document.reference_missing_resource`) — and the reason it
  exists is that **a rule closed as unrepairable is not closed for good.** On
  2026-08-06 all nine findings on the 94-book shelf were scheme-less bare
  hostnames or placeholder junk, so this rule was written off as human-only. The
  shelf grew to 115 books and brought a different shape entirely: a real internal
  link left behind by a restructured book —

      1/Bolum013.xhtml links to  ../Text/DiPNOTLAR.xhtml#a8
      the file actually lives at 1/DiPNOTLAR.xhtml

  The path portion is repointed at the entry that carries the name, expressed
  relative to the referring document, and the **fragment is carried across
  untouched**. It is determinate because exactly one container entry has that
  basename, so the target is not chosen from a set.

  **The fragment does double duty.** Repointing could have traded this finding for
  a dangling `RSC-012`, so the fragment must already exist in the chosen target
  before anything is proposed — and that check is also evidence, since a
  same-named file that merely happened to be elsewhere would not carry `#a8`. All
  24 repairable cases pass it, and the shelf run introduces no `RSC-012`.

  Declined: a basename matching nothing (the file is genuinely absent) or several
  entries, an external URL, a bare hostname, placeholder junk, a percent-encoded
  path, and a reference not visible as a quoted attribute value.

  **Measured:** 36 findings across 8 books, of which **24 in 3 books** are the
  repairable shape and clear completely.

- **A fixer for a duplicate `id` in a content document**
  (`opf.content_document.duplicate_id`). The first occurrence in document order
  keeps the id; every later one is renamed to a unique value.

  **No reference is rewritten, and the reason is the fixer's whole argument.**
  Content-document ids *are* reference targets — unlike the NCX ids of the
  sibling fixer — so "rename and touch nothing else" needed justifying rather
  than asserting. It holds because a fragment into a document with a duplicated
  id already resolves to the **first** element in tree order carrying it, which
  is what every conforming processor does and what a reader has been seeing.
  Keeping the first therefore leaves every `#fragment` pointing at exactly the
  element it already pointed at; renaming the first and moving references would
  be the riskier repair for no gain.

  Disjoint from the invalid-id fixer by construction: that one renames an id it
  can prove occurs exactly once and declines a duplicated one, because which
  element a reference meant would then be a guess. Where a value is both
  duplicated and not a valid NCName, the new names are built from the sanitized
  stem, so the repair cannot manufacture more invalid names than it found.

  **Measured:** 53 findings across 21 distinct ids in **one** book, ids repeating
  two to four times each, and **none of them referenced anywhere in its book** —
  so the reasoning carries this fixer, not the corpus. All 53 clear; both
  whole-shelf instruments report nothing introduced.

- **A 30th fixer: `fix.empty_metadata_element`** (`OPF-072` /
  `opf.metadata.empty_element`, ConfirmNeeded). Drops empty optional Dublin Core
  elements — `dc:coverage`, `dc:source`, `dc:rights` and the rest — from an
  EPUB 2 package document. An empty element states nothing, and every element the
  rule can reach is optional, so its absence is valid.

  `dc:title`, `dc:identifier` and `dc:language` are never dropped (deleting an
  empty required element would trade "empty" for "missing"), `dc:date` is left to
  `fix.empty_dc_date`, and an element a `<meta refines="#id">` points at is left
  alone so the refinement is not orphaned.

  **This changes no verdict.** `OPF-072` is usage severity, so no book becomes
  valid because of it; what it removes is noise from an epubcheck report.

- **A 31st fixer: `fix.non_preferred_media_type`** (`OPF-090` /
  `opf.manifest_item.non_preferred_media_type`, ConfirmNeeded). Renames a
  manifest item's `media-type` from a superseded Core Media Type name to the
  current one — `application/vnd.ms-opentype` → `font/otf`, `text/javascript` →
  `application/javascript`, and three others. Both names denote the same format,
  so this renames a declaration and asserts nothing new about the file.

  **`application/font-sfnt` is declined** and stays declined: SFNT is the
  container TrueType and OpenType share, so the name cannot say which the file
  is, and deciding would mean reading the font's own bytes.

  **This changes no verdict either.** `OPF-090` is usage severity.

### Changed

- **Tracks `epubveri` 0.9.9** (from 0.9.7). Two releases, **zero source change**,
  all tests green — the `rule`/`params` contract held again. Re-measured on the
  shared shelf, which grew the same week: **115 books** (was 94), errors
  **6220 → 4552** over the 25 books epubsana touches, **5** books taken from
  invalid to fully valid, **1,668** findings cleared, and **nothing introduced**
  by either whole-shelf instrument. Two fixers fired on real books for the first
  time — `fix.manifest_dangling_item` and `fix.mimetype_packaging` — because the
  new books exercise them, not because anything changed here.

  The dependency floor stays at `0.9.7`, per the tracking policy: it is a
  *correctness* floor, and nothing in 0.9.8/0.9.9 makes an older detector cause
  epubsana to repair something wrongly. The caret picks the newer one up anyway.

  What moved upstream, and what it meant here:

  - **epubveri #66 landed in full, ARIA included.** EPUB 2 documents no longer
    accept 195 global attributes — event handlers, RDFa, microdata, ITS, and now
    `role` plus all 47 `aria-*`. This is the tightening epubsana cited on
    2026-08-06 as one of three reasons **not** to build an
    HTML5-element-downgrade fixer. The forecast is now fact: that surface would
    today include stripping ARIA from books where it was retrofitted for
    accessibility. The decision stands, and is recorded with its evidence in
    `docs/COVERAGE.md`.
  - **New lettered message IDs** (`OPF-004a`–`f`, `OPF-007a`–`c`, `RSC-006b`,
    `RSC-007w`, `HTM_060a`/`b`). Audited: **every rule epubsana consumes still
    maps to exactly one id on the shelf**, so no fixer publishes a wrong code.
    Worth keeping in view, because 23 of 24 fixers assert their `addresses_id`
    rather than inheriting it from the finding — correct today, and the reason
    the spine-duplicate fixer is the one exception is that its condition really
    does arrive under two ids.
  - **`RSC-026` now fires on any reference that escapes the container root**, not
    only manifest hrefs, and is *additive* with the missing-resource rules. On the
    shelf that is one book, 8 findings, all `css.font_face.leaks_container_root`
    — a stylesheet at the container root asking for `url(../Fonts/…)`. No fixer
    of ours is keyed on it and none collides with it.
  - Smaller upstream corrections that change what a repairer sees but ask nothing
    of it: an obsolete attribute is no longer reported twice, `RSC-025` no longer
    fires on EPUB 2 at all, an empty `dc:identifier` no longer cascades into three
    extra findings, and `epub:trigger` is accepted.

## [0.7.0] - 2026-08-06

Four fixers' worth of new repair — three added and one widened, twenty-one to
**twenty-four** — chosen by measuring the shelf rather than by working down a
list. On the 94 shared books, error-severity findings fall **4677 → 3366**, one
more book reaches fully valid, and both whole-shelf instruments (`regression_audit`
and the round-trip check, which compares ID sets as well as counts) report
**nothing introduced anywhere**.

Two of them are the first of their kind here: one edits more than a single file,
and one deletes on an `AutoSafe` tier because it verifies the redundancy first.
As much of the work went into what these decline — a malformed date, an
identically-named id in another document, an element XHTML 1.1 does not have —
and each entry below says so, because that is the part a repairer is judged on.

This is also the first release the tag-triggered automation publishes end to end,
and it carries the `LICENSE-COMMERCIAL.md` packaging fix that npm 0.6.0 shipped
without.


- **A 30th fixer: `fix.empty_metadata_element`** (`OPF-072` /
  `opf.metadata.empty_element`, ConfirmNeeded). Drops empty optional Dublin Core
  elements — `dc:coverage`, `dc:source`, `dc:rights` and the rest — from an
  EPUB 2 package document. An empty element states nothing, and every element the
  rule can reach is optional, so its absence is valid.

  `dc:title`, `dc:identifier` and `dc:language` are never dropped (deleting an
  empty required element would trade "empty" for "missing"), `dc:date` is left to
  `fix.empty_dc_date`, and an element a `<meta refines="#id">` points at is left
  alone so the refinement is not orphaned.

  **This changes no verdict.** `OPF-072` is usage severity, so no book becomes
  valid because of it; what it removes is noise from an epubcheck report.

- **A 31st fixer: `fix.non_preferred_media_type`** (`OPF-090` /
  `opf.manifest_item.non_preferred_media_type`, ConfirmNeeded). Renames a
  manifest item's `media-type` from a superseded Core Media Type name to the
  current one — `application/vnd.ms-opentype` → `font/otf`, `text/javascript` →
  `application/javascript`, and three others. Both names denote the same format,
  so this renames a declaration and asserts nothing new about the file.

  **`application/font-sfnt` is declined** and stays declined: SFNT is the
  container TrueType and OpenType share, so the name cannot say which the file
  is, and deciding would mean reading the font's own bytes.

  **This changes no verdict either.** `OPF-090` is usage severity.

### Changed

- **`fix.bare_text_in_body` now owns all non-block content in `<body>`, not just
  text.** XHTML 1.1 wants block-level content there, and a converter leaves inline
  *elements* behind as readily as text: the 94-book shelf holds 281 stray `<a>`,
  92 `<br>`, and a handful of `<img>`/`<span>`/`<sup>`/`<sub>` sitting directly in
  `<body>`, reported as `element "a" is not allowed here; expected one of …
  "div" …`. The detector's own `params` name `div` at that position, so the
  wrapper this fixer already used is the one the grammar asks for.

  It wraps each **maximal run** — text and inline elements together, in document
  order — in a single `<div>`. That grouping is the point rather than a detail:
  of 244 runs on the shelf, **116 mix text and elements**, so wrapping text alone
  would have split one rendered line into two blocks, and two fixers each owning
  half a run would have collided, the second silently finding nothing to do while
  the report claimed it applied.

  **What it refuses is the larger half.** `figure` (151 findings), `section`
  (92), `figcaption` (90), `center` and a stray `li` arrive through the same
  message at the same position, and a `<div>` around one would *not* clear it —
  XHTML 1.1 does not have the element at all, so the violation would move rather
  than go away. Repairing those means renaming them, which is a different
  operation and a different argument. They end the run and are left alone.

  The `fix_id` is unchanged even though the name is now narrower than the
  behaviour: it is a published identifier `epublift` reads out of our JSON.

  **Measured:** findings cleared on the shelf rise by **380**, books receiving at
  least one proposal go 15 → **18**, and both whole-shelf instruments still report
  nothing introduced anywhere.

### Added

- **A fixer for an EPUB 3 attribute on an EPUB 2 package document**
  (`opf.package.schema_violation`) — the third of the family, and the one whose
  value is in what it refuses to do. All four findings on the shelf turn out to
  assert nothing the book does not already say, so each is deleted **only after
  that redundancy is verified in that book**: a `properties="cover-image"` whose
  cover is also declared by `<meta name="cover">` on the same item, and a
  `page-progression-direction="ltr"`, which is the default everywhere.

  Any other `properties` token (`nav`, `mathml`, …) declines — EPUB 2 has no
  equivalent declaration, so dropping one would discard a real claim rather than
  a repeat. So does a `cover-image` with no matching or a mismatched
  `<meta name="cover">`, where the attribute is the *only* cover declaration, and
  so does `page-progression-direction="rtl"`: a right-to-left reading order is
  authored information EPUB 2 has nowhere to put, which is a reason to leave the
  book alone rather than erase it.

  `AutoSafe`, unusually for a deletion, because the redundancy is checked before
  the fix is proposed rather than assumed from the shape.

  **Measured:** 4 findings across 4 books, all cleared — the rule goes to zero on
  the shelf, with nothing introduced. The declines cost nothing here because no
  shelf book carries the shapes they guard against; they are written from the
  specification, not from the corpus.

- **A fixer for an `id` that is not a valid XML NCName** — and the first one that
  edits more than one file at a time. All 312 findings on the 94-book shelf are
  one defect: an id that starts with a digit. Each is sanitized to the nearest
  valid, unique name, exactly as the NCX fixer does.

  **The reason it took a cross-file design** is that unlike NCX ids, these are
  reference targets: 191 of the 312 are pointed at, 181 times from the NCX, 150
  from other content documents. So every reference moves with the id it names —
  fragments inside the document, links from other documents, the NCX's
  `<content src="…#…"/>` — in the same edit you approve once. A rename that left
  a reference behind would trade this finding for a dangling fragment.

  References are **resolved**, never globally replaced: the path part of the
  attribute value is resolved against the referring file's own directory, and
  rewritten only when it lands on this document. That is not caution for its own
  sake — six values on the shelf are carried by 6–12 *different documents of the
  same book*, so a global rewrite would move links meaning another document's
  identically-named id.

  Anything that cannot be classified — a `#value` in a stylesheet selector, in
  script, or in prose — makes the fixer decline that id rather than guess.

  **Measured:** 312 findings across 5 books, and after the repair all five hold
  **zero** invalid ids. One more book reaches fully valid, and both whole-shelf
  instruments (`regression_audit`, and the round-trip check at the ID-set level)
  report nothing introduced anywhere.

- **A fixer for an empty `<dc:date>`** (`OPF-054`), the last of the four defects
  `epublift` handed over ([#5](https://github.com/veripublica/epubsana/issues/5)).
  An element with no content states no date, and `dc:date` is optional, so it is
  dropped.

  **What it does not do is the point of it.** epubveri's check is not "is the
  date empty" but "is it a valid W3C-DTF date", so the same id and the same
  message also cover `2022-09-08)` and `March 2019` — malformed values that still
  carry a date the author wrote. Those are **declined**: dropping one would
  destroy information the book has, and repairing one means guessing which
  characters are stray. The finding survives the repair, which is the honest
  outcome. An empty element whose `id` a `<meta refines>` targets is declined too.

  The claim to make for this fixer is therefore *"removes an empty `dc:date`,
  leaves a malformed one alone"* — not *"repairs `OPF-054`"*.

  Worth recording for anyone reading the id: `OPF-054` is **EPUB 2 only**. On
  EPUB 3 the identical condition is `OPF-053` at *Warning*, which never moves the
  validity line — the same version-scoped id split as the duplicate spine
  itemref, cutting the other way.

  **Zero occurrences on the 94-book shelf**, and zero on the earlier 171-book
  corpus: verified by injection end to end (an empty date takes a book from 1
  error to fully valid; a malformed one is left untouched with its finding
  intact), and its guards are covered by unit tests rather than by real books.
  The shelf's one nearby specimen is an `OPF-053` reading `2022-09-08)` — the
  declining case, on the id this fixer does not act on.

## [0.6.0] - 2026-08-05

Tracks `epubveri` from 0.5.15 to **0.9.7**, which corrects a false positive
epubsana had been repairing, and closes the only regression epubsana introduced
on the shared shelf.

- **A 30th fixer: `fix.empty_metadata_element`** (`OPF-072` /
  `opf.metadata.empty_element`, ConfirmNeeded). Drops empty optional Dublin Core
  elements — `dc:coverage`, `dc:source`, `dc:rights` and the rest — from an
  EPUB 2 package document. An empty element states nothing, and every element the
  rule can reach is optional, so its absence is valid.

  `dc:title`, `dc:identifier` and `dc:language` are never dropped (deleting an
  empty required element would trade "empty" for "missing"), `dc:date` is left to
  `fix.empty_dc_date`, and an element a `<meta refines="#id">` points at is left
  alone so the refinement is not orphaned.

  **This changes no verdict.** `OPF-072` is usage severity, so no book becomes
  valid because of it; what it removes is noise from an epubcheck report.

- **A 31st fixer: `fix.non_preferred_media_type`** (`OPF-090` /
  `opf.manifest_item.non_preferred_media_type`, ConfirmNeeded). Renames a
  manifest item's `media-type` from a superseded Core Media Type name to the
  current one — `application/vnd.ms-opentype` → `font/otf`, `text/javascript` →
  `application/javascript`, and three others. Both names denote the same format,
  so this renames a declaration and asserts nothing new about the file.

  **`application/font-sfnt` is declined** and stays declined: SFNT is the
  container TrueType and OpenType share, so the name cannot say which the file
  is, and deciding would mean reading the font's own bytes.

  **This changes no verdict either.** `OPF-090` is usage severity.

### Changed

- **`epubveri` 0.9.7 is now the minimum, and the reason is correctness.**
  `opf.content_document.empty_title` was an EPUB 3 rule firing on EPUB 2 books
  (XHTML 1.1 types `<title>` as `<text/>`, which RELAX NG matches on empty; the
  non-empty assertion exists only in `epub-xhtml-30.sch`). While epubsana ran
  against the 0.5 line, `fix.empty_title` therefore filled `<title>` elements in
  books that were already valid. Measured on the 94-book shared shelf, epubsana's
  code unchanged and only the detector moving: **606 proposals → 3** (the three
  remaining are one EPUB 3 book, where the rule is right), and books receiving
  any proposal at all fall from 23 to 13. Upstream counts 8 books going INVALID →
  VALID for this cause alone.

  No epubsana code was wrong and no epubsana test could have caught it: a
  repairer inherits its detector's false positives whole. The bump itself needed
  no source change — the 0.8.0 `Options` API break does not reach this crate.

- **The bare-text fixer follows its finding to a new home.** epubveri removed
  `htm.epub2_dom.bare_text_in_body` in the 0.9 line because it duplicated the
  RELAX NG grammar; the same defect now arrives as
  `opf.content_document.schema_violation` with the message *stray text is not
  allowed directly in "body"*. `fix.bare_text_in_body` matches that shape
  (message prefix **and** `params[0] == "body"`, since one rule now spans a whole
  grammar) and is otherwise unchanged. Stray text in any other container —
  an `<ol>`, say — is **declined**: the correct wrapper there is an `<li>`, which
  asserts the text is a list item, and that is a judgement rather than a
  determinate repair. On the shelf the fixer clears **289 findings across 17
  documents**; without the re-target it would silently have done nothing.

### Added

- **Two fixers, from the families epubveri's 0.9 work newly exposed** (nineteen →
  twenty-one). Both were specified in `docs/FIXERS.md` before being coded, and
  both are one *message shape* wide rather than one rule wide — the unit that
  replaces "family" now that so much detection lives in the grammar.

  - `htm.obsolete_attribute`, the legacy `<a name>` anchor (`fix.anchor_name`,
    **AutoSafe**) — `name` on `<a>` predates `id` and XHTML 1.1 removed it. Where
    the element already carries an `id` with the **identical** value the anchor is
    declared the modern way too, so the `name` is a duplicate declaration and
    every `#fragment` targeting it resolves through the `id`. Dropping it loses
    nothing, which is what makes this the rare deletion that is AutoSafe.
    Declines an anchor with **no** `id` (renaming `name` → `id` would have to
    prove the value is an NCName *and* unique — it can manufacture a finding), one
    whose `id` differs (dropping breaks the fragment; an element cannot carry two
    ids), and every other attribute in the family, `<br clear>` included: its
    presentational intent has no single markup equivalent.

  - An empty `lang` / `xml:lang` (`fix.empty_lang`, **ConfirmNeeded**) — EPUB 2's
    grammar types them as a language tag and `""` is not one. The attribute is
    deleted. It is deliberately not AutoSafe: an element that declared
    "undetermined" will now inherit its parent's language, and a reading system
    acts on that (hyphenation, text-to-speech, CJK font selection). XHTML 1.1 has
    no valid spelling for "undetermined", so the choice is between an invalid
    document and inheritance — a decision about the book. A **malformed** tag
    (`lang="en_US"`) is declined: repairing it means guessing.

  On the 94-book shelf the two clear **exactly the 442 findings they target**
  (162 + 280) and no others, take one more book to fully valid, and introduce
  nothing. Both are single-book shapes on this shelf, which shows the repair is
  right for that shape rather than that the shape is common — the declines above
  are what makes that an acceptable basis to ship on.

- **`fixers::handled_rules()`** — every epubveri `rule` some fixer knows how to
  address. "Knows how to" is not "will": a listed rule may still be declined on
  any given book, and the distinction is the point. A rule *missing* from the
  list is a coverage gap; a listed rule that proposes nothing is a decision, and
  reading a plan's output cannot tell the two apart — a fixer that declines
  everywhere looks exactly like a fixer that does not exist. An embedder deciding
  whether to route a book through epubsana at all can now ask without running a
  plan.

### Fixed

- **`fix.manifest_dangling_item` no longer drops the navigation document.** A
  dangling manifest item carrying `properties="nav"` was dropped like any other,
  which cleared `RSC-001` and produced `opf.package.missing_nav_document` in its
  place — a book no more valid than before, and now without a table of contents.
  It declines instead, on the same principle as the existing spine guard: a
  repair that trades one error for another is not a repair. The `nav` token is
  matched, not the substring, and a declined item is also removed from the shared
  spine guard's arithmetic (that guard counts deletions that could happen, and
  this one no longer can).

  This was epubsana's own defect, live since 0.4.0 and present under both the old
  and the new detector. It was the **only** finding epubsana introduced anywhere
  on the 94-book shelf; with the guard in place the shelf run introduces nothing.

## [0.5.0] - 2026-07-18

Ten new fixers (nine → nineteen), tracking `epubveri` through 0.5.15, and the
structural fixers now read the EPUB 2 `&nbsp;` documents they previously couldn't.
Four whole error families are now handled end to end — entities, doctypes, NCX
internal consistency, and the EPUB 2 `<guide>`.

- **A 30th fixer: `fix.empty_metadata_element`** (`OPF-072` /
  `opf.metadata.empty_element`, ConfirmNeeded). Drops empty optional Dublin Core
  elements — `dc:coverage`, `dc:source`, `dc:rights` and the rest — from an
  EPUB 2 package document. An empty element states nothing, and every element the
  rule can reach is optional, so its absence is valid.

  `dc:title`, `dc:identifier` and `dc:language` are never dropped (deleting an
  empty required element would trade "empty" for "missing"), `dc:date` is left to
  `fix.empty_dc_date`, and an element a `<meta refines="#id">` points at is left
  alone so the refinement is not orphaned.

  **This changes no verdict.** `OPF-072` is usage severity, so no book becomes
  valid because of it; what it removes is noise from an epubcheck report.

- **A 31st fixer: `fix.non_preferred_media_type`** (`OPF-090` /
  `opf.manifest_item.non_preferred_media_type`, ConfirmNeeded). Renames a
  manifest item's `media-type` from a superseded Core Media Type name to the
  current one — `application/vnd.ms-opentype` → `font/otf`, `text/javascript` →
  `application/javascript`, and three others. Both names denote the same format,
  so this renames a declaration and asserts nothing new about the file.

  **`application/font-sfnt` is declined** and stays declined: SFNT is the
  container TrueType and OpenType share, so the name cannot say which the file
  is, and deciding would mean reading the font's own bytes.

  **This changes no verdict either.** `OPF-090` is usage severity.

### Changed

- **Structural fixers now read EPUB 2 content documents that use DTD-only entities**
  (`&nbsp;` under an XHTML 1.1 DOCTYPE). roxmltree doesn't fetch the external DTD, so
  these documents didn't parse and every structural fixer silently declined them —
  the same reach gap epubveri closed in its issue #23. epubsana now declares the
  named entities the document uses in the DOCTYPE's internal subset in a working
  copy, parses that, and maps node byte ranges back to the original text it edits;
  the declarations never appear in the output, and the injection is bounded by the
  DOCTYPE (not a body `[1]`). Effect on the corpus: `fix.empty_title` proposals rise
  from 2153 to **2286** (+133) — the previously-unreadable documents that carry a
  title source now get one; the rest parse but are declined for having none. Also
  benefits `content_type_meta` and `bare_text_in_body`. Zero new regressions.

### Added

- **Two fixers completing the EPUB 2 `<guide>` family:**
  - `opf.guide.reference_missing_resource` (`RSC-007`, `fix.guide_dangling_reference`,
    ConfirmNeeded) — a `<guide>` reference whose `href` resolves to no resource in
    the container (on the corpus, a wrong extension like `rica.html` beside
    `rica.xhtml`) is dropped: it names a landmark no reader can reach and nothing
    records what file it meant. If dropping leaves the `<guide>` empty — invalid, and
    the element is optional — the `<guide>` is dropped too. Matches on the reported
    `href`; paths are not re-resolved. Dropping the reference also clears the
    co-emitted `OPF-031` ("not declared in the manifest").
  - `opf.guide.duplicate_reference` (`RSC-017`, `fix.guide_duplicate_reference`,
    ConfirmNeeded) — two or more references sharing the same `type` **and** `href`;
    the first is kept and the redundant repeats dropped. References with the same
    `type` but different `href` are not duplicates and are left alone.

  On the corpus this clears every occurrence in the affected books (missing-resource
  5 books, duplicate 1 book), and the `OPF-031` side effect too, with zero
  regressions. This closes the `opf.guide` family.

- **Two fixers completing the NCX internal-consistency family** (`RSC-005`):
  - `ncx.ids.duplicate_id` (`fix.ncx_duplicate_id`, ConfirmNeeded) — two or more NCX
    elements share an `id`. The first keeps it; each later duplicate is renamed to a
    unique value. NCX ids are not IDREF targets anywhere in an EPUB, so no reference
    is rewritten. Disjoint from the NCName fixer by construction (that one touches
    only ids occurring exactly once; a duplicate occurs more than once).
  - `ncx.play_order.duplicate` (`fix.ncx_play_order`, ConfirmNeeded) — navigation
    elements repeat a `playOrder`. Every `playOrder` is renumbered to its 1-based
    document-order position (the canonical assignment), making the values unique.
    `playOrder` is only a hint; the reading order a system follows is the spine,
    untouched.

  With the existing NCName and `dtb:uid` fixers, this **handles the NCX
  internal-consistency family end to end**: the one remaining member,
  `ncx.page_target.invalid_type`, is deliberately **declined** — a bad `@type`
  (`front`/`normal`/`special`) has no determinate replacement, and guessing the page
  category would be inventing. On the corpus both new fixers clear every occurrence
  in the two affected books (`duplicate_id` 3→0, `play_order` 3→0 each), zero
  regressions.

- **Two fixers for an obsolete or unrecognized DOCTYPE** (`HTM-004`), closing out
  the `htm.doctype` family:
  - `htm.doctype.epub3_obsolete_public_id` (`fix.doctype_html5`, AutoSafe) — an
    EPUB 3 document's DOCTYPE carrying a PUBLIC identifier is reduced to HTML5's
    only legal form, `<!DOCTYPE html>`. Declines a DOCTYPE with an internal subset,
    whose `[ … ]` declarations HTML5 can't carry.
  - `htm.doctype.epub2_unrecognized_public_id` (`fix.doctype_xhtml11`,
    ConfirmNeeded) — an EPUB 2 DOCTYPE whose identifier is a **malformed XHTML 1.1**
    id (names 1.1 / the `xhtml11.dtd` but mistypes the exact string) is canonicalized
    to the recognized form. **Declines a document declaring a genuinely different DTD**
    (XHTML 1.0, a bare `<!DOCTYPE html>`, OEB): relabeling it to 1.1 would assert a
    content model epubsana can't verify and risks trading the finding for
    content-model errors. On the corpus the one affected book (XHTML 1.0 Strict, 77×)
    is declined, correctly.

  Both are surgical on the DOCTYPE only and bound it by its own closing `>` (never a
  body `[1]`), the lesson of the upstream bracket bug. The `htm.doctype` family is
  now handled end to end — every finding gets a repair or a principled decline —
  though not "every occurrence rewritten"; the decline is the "never guess" rule at
  work. See `docs/COVERAGE.md`.

- **A fixer for an entity reference missing its closing `;`**
  (`RSC-016` / `htm.entity.missing_semicolon`, *fatal*) — `&nbsp` for `&nbsp;`.
  A recognized name is replaced by the character it denotes (well-formed with or
  without a DTD); one of the XML-predefined five (`&amp` …), whose character is
  the bare delimiter itself, is closed with the missing `;` instead. The match is
  boundary-checked, so a correct `&nbsp;` and a longer entity that merely starts
  with the name are never touched; an unrecognized name is declined.

  This **completes the `htm.entity` family** — the first error family epubsana
  covers end to end: every entity defect epubveri reports (undeclared, and now
  unterminated) has a repair. See `docs/COVERAGE.md` for the family map this
  closure is measured against.

- **Two fixers for dangling references in the package document**, contributed as
  requirements by `epublift`, which carried its own repair for them
  ([#4](https://github.com/veripublica/epubsana/issues/4),
  [#3](https://github.com/veripublica/epubsana/issues/3)):
  - `RSC-001` / `opf.manifest_item.missing_resource` — a manifest `<item>`
    declaring a resource the container doesn't hold. The declaration is dropped
    **together with every reference that named it**: the spine `<itemref>`s it
    would otherwise orphan, and a legacy `<meta name="cover">` pointing at it.
    Those travel in a single proposal rather than separate ones, because
    approving the item drop and declining the spine drop would leave you with an
    `OPF-049` epubsana created itself.
  - `OPF-049` / `opf.spine.itemref_idref_not_in_manifest` — a spine `<itemref>`
    naming a manifest id that does not exist. Dropped; every other entry keeps
    its place in the reading order.

  Both are `ConfirmNeeded` — they are deletions that can shorten the reading
  order or remove a cover declaration, and epubsana does not delete visible
  structure unattended. Both decline rather than repair when the deletions would
  leave `<spine>` with no children: a spine-less EPUB is not a repaired book.

  On the 171-book corpus this clears every `RSC-001` (3 findings in 2 books) and
  takes both books from invalid to **fully valid** — 26 → 28 books that epubsana
  brings all the way to valid. No book gains a finding.

- **A fixer for a duplicated spine entry** — the same manifest item listed twice,
  so a chapter appears twice in the reading order
  ([#2](https://github.com/veripublica/epubsana/issues/2)). The first occurrence
  is kept and the repeats dropped: the repeat carries no information the first
  doesn't, and the first is where the document belongs in the sequence.

  epubveri reports this condition under **two ids** — `OPF-034` in EPUB 2,
  `RSC-005` in EPUB 3 — with one shared `rule`, so the fixer keys on the `rule`
  and inherits the id from the finding. A fixer written against `OPF-034` alone
  would have done nothing on every EPUB 3 book.

  Declines rather than guessing when the duplicate's `linear` disagrees with the
  first's (the book means "in the reading order *and* reachable out-of-line",
  which is deliberate), or when a repeat carries an `id` that a `<meta refines>`
  targets. Not present in the reference corpus, which contains no Kindle→EPUB
  conversions — it lands on `epublift`'s reproduction of it in the wild.

- **A 30th fixer: `fix.empty_metadata_element`** (`OPF-072` /
  `opf.metadata.empty_element`, ConfirmNeeded). Drops empty optional Dublin Core
  elements — `dc:coverage`, `dc:source`, `dc:rights` and the rest — from an
  EPUB 2 package document. An empty element states nothing, and every element the
  rule can reach is optional, so its absence is valid.

  `dc:title`, `dc:identifier` and `dc:language` are never dropped (deleting an
  empty required element would trade "empty" for "missing"), `dc:date` is left to
  `fix.empty_dc_date`, and an element a `<meta refines="#id">` points at is left
  alone so the refinement is not orphaned.

  **This changes no verdict.** `OPF-072` is usage severity, so no book becomes
  valid because of it; what it removes is noise from an epubcheck report.

- **A 31st fixer: `fix.non_preferred_media_type`** (`OPF-090` /
  `opf.manifest_item.non_preferred_media_type`, ConfirmNeeded). Renames a
  manifest item's `media-type` from a superseded Core Media Type name to the
  current one — `application/vnd.ms-opentype` → `font/otf`, `text/javascript` →
  `application/javascript`, and three others. Both names denote the same format,
  so this renames a declaration and asserts nothing new about the file.

  **`application/font-sfnt` is declined** and stays declined: SFNT is the
  container TrueType and OpenType share, so the name cannot say which the file
  is, and deciding would mean reading the font's own bytes.

  **This changes no verdict either.** `OPF-090` is usage severity.

### Changed

- **Track `epubveri` 0.5.15** (from 0.5.9). No source change across the whole span
  — the `rule`/`params` contract held every bump; the effects are behavioural.
  - [epubveri#23](https://github.com/veripublica/epubveri/issues/23) (0.5.12): EPUB 2
    documents with DTD-declared entities (`&nbsp;` under an XHTML 1.1 DOCTYPE) now
    parse, so a class of false `RSC-012` "fragment not defined" findings is gone.
    `RSC-012` drops from 1247 to 172 — the 172 are the genuinely dangling fragments,
    the ~1075 removed were the detector failing to read a valid document and calling
    its ids absent. `empty_title` findings rise +157 as the same documents become
    readable.
  - [epubveri#25](https://github.com/veripublica/epubveri/issues/25) (0.5.12): a
    regression in 0.5.10/0.5.11 that turned any EPUB 2 document with a `[` in its
    body (a footnote marker) into a false fatal — 78 across 11 corpus books on
    0.5.11, zero on 0.5.12.
  - **Content-model validation** (0.5.13 EPUB 2, 0.5.15 EPUB 3): EPUB 2 books are
    now checked against XHTML 1.1 + OPS 2.0.1 instead of HTML5, and EPUB 3 nesting /
    IDREF rules are enforced. This is verdict-changing: `opf.content_document.schema_violation`
    rises from 16 to **32 books**, and new `RSC-005` sub-codes appear
    (`htm.epub2_dom.nested_anchor`, `htm.epub2_dom.html5_only_element`). epubsana
    does not yet repair these classes.

  Net on the 171-book corpus: **25** books brought all the way to valid (was 30 on
  0.5.12), still **zero regressions**. The drop is not lost coverage — every fixer
  fires identically; it is the content model finding real defects epubsana does not
  yet fix. Measured: **14 books are now blocked from fully-valid *only* by a new
  content-model finding**, which is the ROI case for a content-model fixer.

  The manifest floor is now `epubveri = "0.5.15"` — earlier versions either misreport
  (`RSC-012` on 0.5.9, the #25 fatal on 0.5.10/0.5.11) or predate content-model parity.

## [0.4.0] - 2026-07-16

Two new fixers, and the writer stops quietly rewriting your container.

**Why this is `0.4.0` and not `0.3.3`:** `serialize()`'s output changes for every
book. Entries are no longer decompressed and recompressed, so a repaired file's
bytes differ from what 0.3.x produced, and packaging — including a `mimetype`
entry that violates OCF — is now preserved rather than normalized on the way out.
Anything downstream that relied on writing output to quietly correct packaging
must now approve `fix.mimetype_packaging` instead. No API was removed.

### Added

- **A ninth fixer: `RSC-005` / `htm.epub2_dom.bare_text_in_body`**
  (`fix.bare_text_in_body`, ConfirmNeeded). Wraps text sitting directly inside an
  EPUB 2 `<body>` — which XHTML 1.1 forbids, since it wants block-level content
  there — in a `<div>`, one proposal per document. The text itself is not
  altered, and the wrapper goes around its non-whitespace span only, so the
  document's existing line breaks and indentation stay exactly where they were.

  `<div>` rather than `<p>` on purpose: it claims nothing about what the text
  *is* (in the corpus it is chapter titles and converter leftovers alike), and it
  reproduces the anonymous block a reading system already lays bare text out in,
  so nothing moves on the page. That choice of default is what makes this
  ConfirmNeeded rather than AutoSafe.

  **Whitespace-only text nodes are never wrapped.** They are the line breaks
  between sibling elements, epubveri does not report them, and across the six
  affected corpus books `<body>` holds **7,594** of them against **54** real
  ones — a fixer that wrapped them all would add thousands of empty `<div>`s per
  book. Corpus, every fix approved: 12 proposals over 6 books clear all 54
  findings, **5 more books become fully valid** (21 → 26), no regressions.

- **An eighth fixer: `PKG-006` — `mimetype` is not the first entry**
  (`fix.mimetype_packaging`, AutoSafe). Re-emits the `mimetype` entry first and
  stored uncompressed, as OCF requires so a reading system can identify the file
  from its opening bytes. It is the first fixer that touches **no content at
  all** — not one byte of any entry, `mimetype` included; only that entry's
  position and compression method change, and OCF allows exactly one answer for
  each. Declines when there is no `mimetype` entry to move: inventing one would
  assert what the file *is* rather than repair how it is packaged. Dispatches on
  the bare `id` (like `NCX-001`), which `PKG-006` can carry alone — it says one
  thing and its subject is the container itself, so nothing needs
  disambiguating.

  This is the repair the writer used to perform invisibly (see below). The
  round-trip is now honest end to end: on the corpus the same **2 books of 171**
  are repaired as before, but as a proposal you can see, approve, or decline.

### Fixed

- **Untouched entries are no longer decompressed and recompressed.** The writer
  rebuilt every entry from scratch, so writing any output re-deflated the whole
  container: measured across a 171-book corpus, **not one book** survived a
  no-op load-and-write unchanged — 166 grew, 13 had entries silently switch
  compression method, and `META-INF/` directory entries were dropped outright.
  The original archive is now retained and any entry a fix did not rewrite is
  raw-copied: same compressed bytes, method, timestamp, order, directories
  included. An entry a fix *does* rewrite keeps the compression method the
  original used, rather than defaulting to deflate.
- **The container is no longer normalized behind your back.** `serialize()`
  always re-emitted `mimetype` first and stored, which repaired `PKG-005` /
  `PKG-007` as a side effect of writing *any* output — with no fix item, no
  proposal and no approval. That directly contradicted the crate's own "no
  mutation without an approved fix" guarantee. Packaging is now preserved
  exactly as it arrived; a book whose `mimetype` violates OCF keeps saying so
  until a fix proposes otherwise. On the corpus this affects **2 books of 171**
  (the other 169 already package `mimetype` correctly), whose real packaging
  defect epubveri now reports instead of epubsana quietly laundering it.

- **A 30th fixer: `fix.empty_metadata_element`** (`OPF-072` /
  `opf.metadata.empty_element`, ConfirmNeeded). Drops empty optional Dublin Core
  elements — `dc:coverage`, `dc:source`, `dc:rights` and the rest — from an
  EPUB 2 package document. An empty element states nothing, and every element the
  rule can reach is optional, so its absence is valid.

  `dc:title`, `dc:identifier` and `dc:language` are never dropped (deleting an
  empty required element would trade "empty" for "missing"), `dc:date` is left to
  `fix.empty_dc_date`, and an element a `<meta refines="#id">` points at is left
  alone so the refinement is not orphaned.

  **This changes no verdict.** `OPF-072` is usage severity, so no book becomes
  valid because of it; what it removes is noise from an epubcheck report.

- **A 31st fixer: `fix.non_preferred_media_type`** (`OPF-090` /
  `opf.manifest_item.non_preferred_media_type`, ConfirmNeeded). Renames a
  manifest item's `media-type` from a superseded Core Media Type name to the
  current one — `application/vnd.ms-opentype` → `font/otf`, `text/javascript` →
  `application/javascript`, and three others. Both names denote the same format,
  so this renames a declaration and asserts nothing new about the file.

  **`application/font-sfnt` is declined** and stays declined: SFNT is the
  container TrueType and OpenType share, so the name cannot say which the file
  is, and deciding would mean reading the font's own bytes.

  **This changes no verdict either.** `OPF-090` is usage severity.

### Changed

- **`docs/USAGE.md`'s safety guarantees now state what is actually true.** They
  claimed "every other byte of the container round-trips unchanged" — false for
  every book measured. A repaired container is *not* byte-identical to its
  input: the zip writer derives local headers rather than copying them (the
  version-needed field and general-purpose hint bits come out as its own, ~180
  bytes per book). Every byte of every entry's *data* is preserved, which is the
  guarantee that was meant, and nothing semantic is lost — bit 11, the UTF-8
  entry-name flag, is re-derived from the name.

## [0.3.2] - 2026-07-16

Tracks `epubveri` 0.5.9. No epubsana source changed — the fixers key on the
stable `rule` contract, which held — but the upstream detection fix removes a
whole class of proposal epubsana should never have made, so it ships as its own
release. Re-audited on the 171-book corpus with every fix approved: **no
regressions** (no finding appears that was not there before), errors 4078 →
1206, 21 books become fully valid.

- **A 30th fixer: `fix.empty_metadata_element`** (`OPF-072` /
  `opf.metadata.empty_element`, ConfirmNeeded). Drops empty optional Dublin Core
  elements — `dc:coverage`, `dc:source`, `dc:rights` and the rest — from an
  EPUB 2 package document. An empty element states nothing, and every element the
  rule can reach is optional, so its absence is valid.

  `dc:title`, `dc:identifier` and `dc:language` are never dropped (deleting an
  empty required element would trade "empty" for "missing"), `dc:date` is left to
  `fix.empty_dc_date`, and an element a `<meta refines="#id">` points at is left
  alone so the refinement is not orphaned.

  **This changes no verdict.** `OPF-072` is usage severity, so no book becomes
  valid because of it; what it removes is noise from an epubcheck report.

- **A 31st fixer: `fix.non_preferred_media_type`** (`OPF-090` /
  `opf.manifest_item.non_preferred_media_type`, ConfirmNeeded). Renames a
  manifest item's `media-type` from a superseded Core Media Type name to the
  current one — `application/vnd.ms-opentype` → `font/otf`, `text/javascript` →
  `application/javascript`, and three others. Both names denote the same format,
  so this renames a declaration and asserts nothing new about the file.

  **`application/font-sfnt` is declined** and stays declined: SFNT is the
  container TrueType and OpenType share, so the name cannot say which the file
  is, and deciding would mean reading the font's own bytes.

  **This changes no verdict either.** `OPF-090` is usage severity.

### Changed

- **`epubveri` 0.5.9 → `content_type_meta` no longer fires on EPUB 2.** Upstream
  fixed a false positive: the rule requiring `<meta http-equiv="Content-Type">`
  to read exactly `text/html; charset=utf-8` is an HTML5 rule and applies to
  **EPUB 3** only. EPUB 2 content is XHTML 1.1, where
  `content="application/xhtml+xml; charset=utf-8"` is the correct form. Because
  epubsana's `content_type_meta` fixer keys on that finding, it was proposing to
  rewrite those valid EPUB 2 declarations into the HTML5
  `<meta charset="utf-8"/>` form — a form XHTML 1.1 does not want. Those
  proposals are now gone: on the 171-book corpus the fixer drops from **18 books
  / 845 proposals to zero**, and books reporting errors fall from 128 to 125.
  Every activation it had was a false positive. The fixer is unchanged and still
  correct for EPUB 3; this corpus simply contains no EPUB 3 book that needs it.
  Repair burden correctly removed, not lost coverage.
- **`RSC-011` findings now anchor at the source `<a>` element** rather than the
  OPF package root, and carry a `data.element_path` in JSON. epubsana has no
  `RSC-011` fixer today, so there is no behavior change — but a future one would
  have been blocked by the old location, the same way `OPF-073` still is.

## [0.3.1] - 2026-07-15

Tracks `epubveri` 0.5.8. No epubsana source changed — the fixers key on the
stable `rule`/`params` contract, which held — but one upstream detection fix is
user-visible, so it ships as its own release.

- **A 30th fixer: `fix.empty_metadata_element`** (`OPF-072` /
  `opf.metadata.empty_element`, ConfirmNeeded). Drops empty optional Dublin Core
  elements — `dc:coverage`, `dc:source`, `dc:rights` and the rest — from an
  EPUB 2 package document. An empty element states nothing, and every element the
  rule can reach is optional, so its absence is valid.

  `dc:title`, `dc:identifier` and `dc:language` are never dropped (deleting an
  empty required element would trade "empty" for "missing"), `dc:date` is left to
  `fix.empty_dc_date`, and an element a `<meta refines="#id">` points at is left
  alone so the refinement is not orphaned.

  **This changes no verdict.** `OPF-072` is usage severity, so no book becomes
  valid because of it; what it removes is noise from an epubcheck report.

- **A 31st fixer: `fix.non_preferred_media_type`** (`OPF-090` /
  `opf.manifest_item.non_preferred_media_type`, ConfirmNeeded). Renames a
  manifest item's `media-type` from a superseded Core Media Type name to the
  current one — `application/vnd.ms-opentype` → `font/otf`, `text/javascript` →
  `application/javascript`, and three others. Both names denote the same format,
  so this renames a declaration and asserts nothing new about the file.

  **`application/font-sfnt` is declined** and stays declined: SFNT is the
  container TrueType and OpenType share, so the name cannot say which the file
  is, and deciding would mean reading the font's own bytes.

  **This changes no verdict either.** `OPF-090` is usage severity.

### Changed

- **`epubveri` 0.5.7 → 0.5.8.** Two upstream detection changes flow through
  without any epubsana code change:
  - epubveri no longer reports the ~250 DTD-declared HTML named entities
    (`&nbsp;`, `&eacute;`, `&copy;`, …) as undeclared (`RSC-016`) in **EPUB 2**,
    where the DOCTYPE's DTD does declare them — it was a false positive. epubsana
    therefore stops proposing to convert those entities in EPUB 2 books: they
    were never broken, so this is repair burden correctly removed, not lost
    coverage. Genuinely undeclared entities still report, and **EPUB 3** (which
    wants numeric character references) is unchanged. Expect fewer
    `html_entities` proposals on EPUB 2 books.
  - `RSC-005` content-model findings now carry the offending element's name in
    `params` (previously empty). No behavior change here — epubsana's `RSC-005`
    consumer keys on the NCX-NCName rule, not the content-model one — but the
    forthcoming content-model fixer gets the element name for free.

## [0.3.0] - 2026-07-15

Adds three corpus-chosen fixers and realigns the foundation to the epubveri
family (edition 2024, `zip` 8.x, `roxmltree` 0.21).

### Added — three fixers, chosen from a census of the real corpus

- **`RSC-005` / `opf.content_document.empty_title`** *(ConfirmNeeded)* — fills an
  empty `<title></title>`. This is the **most widespread defect in the corpus**:
  more books carry it than carry undeclared entities. The text is never invented
  — it is the label the book's **own table of contents** gives that document
  (NCX `navLabel`, or the nav document's `<a>` text), or failing that the
  document's **own first heading**. When the book names the document nowhere, the
  fixer declines and the finding stays reported; it deliberately does *not* fall
  back to the book's `dc:title`, because stamping the book's name onto every
  chapter is a guess about intent, not a repair.
- **`RSC-020` / `opf.manifest_item.unencoded_space_in_href`** *(AutoSafe)* —
  percent-encodes a raw space in a manifest `href`. The file keeps its name; only
  the URL is spelled legally, and `%20` resolves to the very same entry.
- **`OPF-014` / `opf.content_document.property_used_undeclared`** *(AutoSafe)* —
  declares a property the content document demonstrably uses (`scripted`, `svg`,
  `remote-resources`, `switch`) on its manifest item. epubveri proved the usage,
  so the declaration is not a guess: the manifest is made to tell the truth about
  a document that is not itself modified.

- **A 30th fixer: `fix.empty_metadata_element`** (`OPF-072` /
  `opf.metadata.empty_element`, ConfirmNeeded). Drops empty optional Dublin Core
  elements — `dc:coverage`, `dc:source`, `dc:rights` and the rest — from an
  EPUB 2 package document. An empty element states nothing, and every element the
  rule can reach is optional, so its absence is valid.

  `dc:title`, `dc:identifier` and `dc:language` are never dropped (deleting an
  empty required element would trade "empty" for "missing"), `dc:date` is left to
  `fix.empty_dc_date`, and an element a `<meta refines="#id">` points at is left
  alone so the refinement is not orphaned.

  **This changes no verdict.** `OPF-072` is usage severity, so no book becomes
  valid because of it; what it removes is noise from an epubcheck report.

- **A 31st fixer: `fix.non_preferred_media_type`** (`OPF-090` /
  `opf.manifest_item.non_preferred_media_type`, ConfirmNeeded). Renames a
  manifest item's `media-type` from a superseded Core Media Type name to the
  current one — `application/vnd.ms-opentype` → `font/otf`, `text/javascript` →
  `application/javascript`, and three others. Both names denote the same format,
  so this renames a declaration and asserts nothing new about the file.

  **`application/font-sfnt` is declined** and stays declined: SFNT is the
  container TrueType and OpenType share, so the name cannot say which the file
  is, and deciding would mean reading the font's own bytes.

  **This changes no verdict either.** `OPF-090` is usage severity.

### Changed — foundation aligned with the epubveri family

- **`epubveri` 0.5.3 → 0.5.7**, which is itself edition-2024 / MSRV-1.88, so the
  crate follows: **edition 2021 → 2024** and **`rust-version = 1.88`**. No source
  change was needed to compile on the new edition.
- **`zip` 2.x → 8.6** (a `zlib-rs` deflate backend). The family shares one `zip`
  major because epubsana re-emits the containers epubveri reads. **Repaired
  files' bytes change as a result** — same content, and output is still
  byte-for-byte deterministic.
- **`roxmltree` 0.20 → 0.21**, which now matches attributes by local name and
  ignores namespace. A local `NodeExt::attr_no_ns` restores the exact,
  no-namespace lookups the fixers rely on, so `attribute("id")` never also
  matches `xml:id`.

### Verified

Across the corpus (171 books), applying every proposed fix introduces **no new
defect**, and the proposal set is **byte-identical between the 0.5.3 and 0.5.7
stacks** — the foundation bump changed nothing about what epubsana proposes or
applies. Some findings do appear afterwards that were not reported before: they
are *unmasked*, not caused — a document that was not well-formed could not be
schema-checked at all, so clearing its entities lets epubveri see, for the first
time, defects that were always there. Each traces to a file that was fatal before
the repair.

The known plan-once ceiling is measured: fixes are planned from the original
report, so a defect that only becomes visible *after* an earlier fix is not
proposed in the same run. A second pass proposes further fixes across a handful of
books (though it changes no book's overall verdict).

## [0.2.1] - 2026-07-13

### Fixed

- **The `epubveri` version requirement was too low, and 0.2.0 shipped with it.**
  `Cargo.toml` declared `epubveri = "0.5"` while the code needs **0.5.3** — the
  release where the envelope types became reusable (`Envelope::for_tool`,
  `Item::fix`). Against 0.5.0–0.5.2 epubsana does not compile, so a consumer
  whose lockfile held an earlier 0.5.x got a compile error out of a released
  crate. The requirement is now `epubveri = "0.5.3"`.

  Nothing else changed: same behaviour, same API, same output. If your build of
  0.2.0 worked, it resolved epubveri to 0.5.3 already.

- **A 30th fixer: `fix.empty_metadata_element`** (`OPF-072` /
  `opf.metadata.empty_element`, ConfirmNeeded). Drops empty optional Dublin Core
  elements — `dc:coverage`, `dc:source`, `dc:rights` and the rest — from an
  EPUB 2 package document. An empty element states nothing, and every element the
  rule can reach is optional, so its absence is valid.

  `dc:title`, `dc:identifier` and `dc:language` are never dropped (deleting an
  empty required element would trade "empty" for "missing"), `dc:date` is left to
  `fix.empty_dc_date`, and an element a `<meta refines="#id">` points at is left
  alone so the refinement is not orphaned.

  **This changes no verdict.** `OPF-072` is usage severity, so no book becomes
  valid because of it; what it removes is noise from an epubcheck report.

- **A 31st fixer: `fix.non_preferred_media_type`** (`OPF-090` /
  `opf.manifest_item.non_preferred_media_type`, ConfirmNeeded). Renames a
  manifest item's `media-type` from a superseded Core Media Type name to the
  current one — `application/vnd.ms-opentype` → `font/otf`, `text/javascript` →
  `application/javascript`, and three others. Both names denote the same format,
  so this renames a declaration and asserts nothing new about the file.

  **`application/font-sfnt` is declined** and stays declined: SFNT is the
  container TrueType and OpenType share, so the name cannot say which the file
  is, and deciding would mean reading the font's own bytes.

  **This changes no verdict either.** `OPF-090` is usage severity.

### Changed

- CI now builds against the **declared minimum** epubveri, so the promise a
  version requirement makes — *"this crate builds against anything from here
  up"* — is checked rather than assumed. That is the bug above, caught by a
  machine next time.

## [0.2.0] - 2026-07-13

Adopts **[veripublica conventions v0.4](https://github.com/veripublica/conventions)**
and **epubveri 0.5.3**. Breaking, on purpose: the severity vocabulary grew from
three values to five, and a `fatal` is no longer folded into an `error` — which
changes what "valid" means, and it changes it for the better.

**The trap this release closes:** epubsana's flagship fixer clears *undeclared
HTML entities*, and epubveri 0.5.3 correctly reports those as **fatal** (a document
that is not well-formed XML does not open). Every count epubsana printed came
from `errors()`, which no longer counts fatals. Left alone, a book with 774 fatal
entity references would have reported `0 error(s)` and been called **valid**.
Fatals are now counted, stated first, and gate the verdict.

- **A 30th fixer: `fix.empty_metadata_element`** (`OPF-072` /
  `opf.metadata.empty_element`, ConfirmNeeded). Drops empty optional Dublin Core
  elements — `dc:coverage`, `dc:source`, `dc:rights` and the rest — from an
  EPUB 2 package document. An empty element states nothing, and every element the
  rule can reach is optional, so its absence is valid.

  `dc:title`, `dc:identifier` and `dc:language` are never dropped (deleting an
  empty required element would trade "empty" for "missing"), `dc:date` is left to
  `fix.empty_dc_date`, and an element a `<meta refines="#id">` points at is left
  alone so the refinement is not orphaned.

  **This changes no verdict.** `OPF-072` is usage severity, so no book becomes
  valid because of it; what it removes is noise from an epubcheck report.

- **A 31st fixer: `fix.non_preferred_media_type`** (`OPF-090` /
  `opf.manifest_item.non_preferred_media_type`, ConfirmNeeded). Renames a
  manifest item's `media-type` from a superseded Core Media Type name to the
  current one — `application/vnd.ms-opentype` → `font/otf`, `text/javascript` →
  `application/javascript`, and three others. Both names denote the same format,
  so this renames a declaration and asserts nothing new about the file.

  **`application/font-sfnt` is declined** and stays declined: SFNT is the
  container TrueType and OpenType share, so the name cannot say which the file
  is, and deciding would mean reading the font's own bytes.

  **This changes no verdict either.** `OPF-090` is usage severity.

### Changed — breaking

- **Positional paths are gone.** `-i/--input` is the only input form; a bare word
  is a usage error that names the flag it should have been (`use -i book.epub`).
  A second `-i` is a usage error too — epubsana is a transformer, and a
  transformer repairs one book at a time, rather than silently keeping the last.
- **`--yes` gained its short form `-y`**, and the argument grammar is now the
  family's, ported from epubveri: `--name=value`, attached `-ivalue`, bundled
  booleans (`-yfv`), POSIX value semantics (`-iv` means `-i v`), and a value
  token that is never re-parsed as an option (`-i -q.epub` names that file).
  A repeated single-valued option (`--format x --format y`) is a usage error:
  two answers to one question, and the tool does not guess.
- **Counts are reported as `N fatal(s), N error(s)`,** fatals first and always.
- **Exit `0` now means "the run's goal was met"** — see below.
- **`ChangeReport` is restructured:** one `fixes` list, each entry carrying its
  `Outcome` (`Applied` / `Skipped` / `Proposed`), plus `fatals_before`/
  `fatals_after`, `goal`, and `goal_met`. (The old `applied`/`skipped` split
  remains available as iterators.)
- **`ProposedFix::addresses_rule` is `Option<&'static str>`** (was
  `Option<String>`): a fixer dispatches on a compile-time rule, and the shared
  envelope's `rule` field is `&'static str`, so it now passes straight through.
- **`epubsana-wasm`:** `Session.state()` → `Session.plan()`, and
  `Session.errors_after()` → `Session.report(goal)`, which re-validates and
  returns the machine envelope's `inputs[i]` shape.

### Added

- **`--goal` now decides what counts as success.** `valid` (the default) is the
  verifier's own threshold — no fatal- and no error-severity findings remain — so
  epubsana's `0` means what epubveri's `0` means, by construction. `openable` is
  the explicitly-requested lesser goal the convention allows: **no fatals
  remain**, the book opens. Under it, exit `0` can coexist with errors in the
  report; the exit code answers the question the invocation asked, and the goal
  is always printed beside the verdict. "No fatals" is not a proxy for openable —
  a fatal *is* the class of defect that stops an EPUB from being processed at all
  (unreadable ZIP, missing `container.xml` or OPF, XHTML that is not well-formed,
  an unterminated entity reference).
- **`--format json`** — the shared veripublica machine envelope
  ([FORMATS.md](https://github.com/veripublica/conventions/blob/main/FORMATS.md)):
  exactly one JSON object on stdout, the same shape epubveri emits. Every `fix`
  item carries **`outcome`** (`applied` / `skipped` / `proposed`) — a
  confirm-each-step run routinely applies one fix and declines the next, and a
  report that cannot say which is not a report of what changed — and a
  **`severity` inherited** from the finding it addresses, never a judgement about
  the fix itself. A usage error produces no envelope.

  The skeleton is **not epubsana's**: `epubsana::envelope` builds on
  [`epubveri::envelope`](https://docs.rs/epubveri)'s reference types (epubveri
  0.5.3, veripublica/epubveri#14), which are generic over the two slots
  FORMATS.md §2 leaves to each tool. epubsana supplies only those two — its
  `summary` vocabulary and its item `data` — so there is exactly **one copy of
  the envelope in the family**, and `Item::fix` makes an item without an
  `outcome` unconstructible.
- **`-f, --force`, and the file-safety rules.** An existing output file is no
  longer silently overwritten: epubsana refuses (exit `2`, naming the path and
  the way through) until `-f` is given. `-f` never lifts the output-equals-input
  refusal, and `-y` is not permission to overwrite files.
- **An unanswerable prompt stops the run.** When stdin is not a terminal and
  fixes need approval, epubsana exits `2` naming `--yes` or `--dry-run`, rather
  than silently assuming "no" and returning an exit code that looks ordinary.
- **`epubsana::VERSION`** — the version with git build metadata
  (`+<short-hash>[.dirty]`), printed identically by `-V`, the json envelope's
  `tool_version`, and the wasm binding's `version()`. A crates.io build (no
  `.git`) falls back silently to the plain SemVer.
- **Browser demo:** adopts the shared
  [family-web](https://github.com/veripublica/family-web) template v3 — theme
  toggle, the family footer nav, and the five-severity colors. Each fix card now
  shows two independent facts side by side: its **tier** (how much judgement it
  needs) and the **severity** of the defect it clears. A goal selector re-checks
  the repaired book against `valid` or `openable`, with epubveri as the judge.

## [0.1.0] - 2026-07-09

Initial release. A pure-Rust EPUB repairer — the fixer half of the
[epubveri](https://github.com/veripublica/epubveri) (detect) → epubsana (repair)
pair. It turns the safely-fixable defects epubveri reports into edits you approve
one at a time, applies the approved ones, and reports exactly what changed. It
never guesses, and it preserves — byte-for-byte — everything it doesn't touch.

### Added

- **Fix contract core** — `Workspace` → detect → propose → confirm → apply →
  report, kept UI-agnostic so every frontend shares one engine and behaviour
  never diverges. Nothing mutates without an approved fix; the run is
  independently re-validated for the before/after counts.
- **Four fixers** (each only proposes an edit when a safe, content-preserving one
  exists; see [`docs/FIXERS.md`](docs/FIXERS.md)):
  - `RSC-016` / `htm.entity.undeclared` — replace undeclared HTML named entities
    (`&nbsp;`, `&mdash;`, …) with the exact character each denotes. *(AutoSafe)*
  - `RSC-005` / `ncx.ids.invalid_ncname` — sanitize an invalid NCX `id` to a
    valid, unique XML NCName. *(ConfirmNeeded)*
  - `RSC-005` / `opf.content_document.invalid_content_type_meta` — normalize a
    content document's encoding declaration to the EPUB 3.3 / HTML5
    `<meta charset="utf-8">`. *(ConfirmNeeded)*
  - `NCX-001` — sync the NCX `dtb:uid` to the package's unique identifier.
    *(ConfirmNeeded)*
- **CLI** conforming to the [veripublica CLI
  convention](https://github.com/veripublica/conventions) v1: `-i/--input`,
  `-o/--output` defaulting to `<name>_fixed.epub` (never in place), `--dry-run`,
  `--yes`, `--auto-safe`, `--goal`, and exit codes `0` (valid) / `1` (errors
  remain) / `2` (could not run).
- **`epubsana-wasm`** — WebAssembly bindings (a stateful `Session` mirroring the
  confirm-each-step contract) and a client-side [demo](https://veripublica.github.io/epubsana/)
  that repairs an EPUB entirely in the browser, with no upload. Published to npm
  as [`@veripublica/epubsana-wasm`](https://www.npmjs.com/package/@veripublica/epubsana-wasm).
- **Docs** — [`docs/USAGE.md`](docs/USAGE.md) (user guide) and
  [`docs/FIXERS.md`](docs/FIXERS.md) (the per-finding fix catalogue: what each
  fix changes, why it's safe, and when it declines).

How much a given library improves varies — epubsana clears what it can *safely*
and leaves the rest reported, untouched.

[0.2.1]: https://github.com/veripublica/epubsana/releases/tag/v0.2.1
[0.2.0]: https://github.com/veripublica/epubsana/releases/tag/v0.2.0
[0.1.0]: https://github.com/veripublica/epubsana/releases/tag/v0.1.0
