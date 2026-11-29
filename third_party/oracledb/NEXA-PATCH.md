# oracledb 26.0.0-beta.4 - nexa-sql patched copy

This directory is a copy of the `oracledb` crate, version 26.0.0-beta.4, as published on crates.io
(licence: UPL-1.0 OR Apache-2.0 - see `LICENSE.txt` and `NOTICE.txt`). The workspace uses it through
`[patch.crates-io]` in the root `Cargo.toml`.

## Why

`OracleNumber::from_str` stored the trailing zeros of an integer as digits, and the encoder then wrote a
trailing zero base-100 digit: 100 went to the server as `c2 02 01` instead of the canonical `c2 02`.
Oracle compares NUMBER values byte by byte, so such a bound value did not match the stored value in
`WHERE id = :p`, and a value stored through such a bind was not equal to the same number written as a
literal (nexa-sql T-531, found 2026-11-29).

Upstream fixed the parser in 26.0.0-beta.6, but that version no longer exposes the time zone offset of
`TIMESTAMP WITH TIME ZONE` values, which nexa-sql shows and binds. So the fix is applied here to
beta.4 instead of upgrading.

## What changed (search for "nexa-sql patch")

- `src/ora_type/number.rs`
  - `FromStr`: zeros before the decimal point / at the end of an integer are not stored as digits
    (the same logic as upstream beta.6).
  - `ToBuf`: trailing zero digits are trimmed before encoding, whatever built the value.
  - tests `nexa_patch_tests`: wire bytes checked against Oracle `DUMP()` output.
- `src/ora_type/timestamp.rs` (T-534): a `TIMESTAMP WITH TIME ZONE` value stored with a time zone *region*
  no longer panics on fetch (upstream `todo!()`); it is returned as UTC (+00:00).
- `src/lib.rs`: the `guide` module no longer includes `doc/*.md` (the guide is not vendored).
- `Cargo.toml`: `[[bin]]`, `[[example]]` and `[[test]]` targets removed; `src/bin`, `examples`, `tests`
  and `doc` are not vendored.

## Upgrading

When moving to a newer upstream version, check that the number encoding is canonical (run the
`nexa_patch_tests` cases against it) and that time zone offsets are still available, then drop this copy.
