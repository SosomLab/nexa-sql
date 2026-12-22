//! 적대 입력 시험(12-22 · 사용자 "기본적인 오류 전체 점검") — 글을 받는 공개 순수 함수 전부에 한글 · 이모지 · 길이가 바뀌는 대소문자 ·
//! 결합 문자 · 비 ASCII 공백을 끼운 글을 넣어 **패닉하지 않는지만** 본다(결과 값은 보지 않는다 = 기능 시험은 각 크레이트 몫).
//!
//! 배경 = 파일 이름 `새 쿼리.sql`에서 `t[..6]`(문자 경계가 아닌 바이트 위치)이 패닉해 저장 중 앱이 종료됐다. 그런 자리는 ASCII 글로만
//! 시험하면 드러나지 않는다 — 여기서 한꺼번에 덮는다. 정적 감사 = `scripts/panic-audit.sh`(이 시험은 그 감사가 못 보는 "변수 위치 자르기"의 동적 짝).
//! 호출 목록은 공개 함수 서명에서 기계적으로 뽑았다(글 · 방언 · 위치 · 불리언만 받는 것) — 새 함수는 해당 묶음에 한 줄을 더한다.
#![allow(clippy::let_unit_value)] // 반환이 `()`인 함수도 같은 꼴로 부른다(생성한 호출 목록).

use nsql_core::Dialect;
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};

include!("common/hostile_corpus.rs");

const DIALECTS: [Dialect; 5] = [
    Dialect::Oracle,
    Dialect::Mssql,
    Dialect::Postgres,
    Dialect::Mysql,
    Dialect::Sqlite,
];

type Fails = BTreeMap<&'static str, String>;

thread_local! {
    /// 함수별 누적 시간 — 느려지면 `HOSTILE_TIME=1 … -- --nocapture`로 위 10개를 본다.
    static TIMES: std::cell::RefCell<BTreeMap<&'static str, std::time::Duration>> = const { std::cell::RefCell::new(BTreeMap::new()) };
}

/// 한 번 부른다 — 패닉하면 함수 이름별로 첫 입력만 적는다(끝까지 돌고 한꺼번에 보고).
fn t(fails: &mut Fails, name: &'static str, input: &str, call: impl FnOnce()) {
    // 잡을 수 없는 중단(abort · 외부 예외)이 나면 어느 호출인지 모른다 → `HOSTILE_TRACE=1`이면 부르기 전에 이름 · 입력을 찍는다.
    if std::env::var_os("HOSTILE_TRACE").is_some() {
        eprintln!("{name} <- {input:?}");
    }
    let t0 = std::time::Instant::now();
    if !fails.contains_key(name) && catch_unwind(AssertUnwindSafe(call)).is_err() {
        fails.insert(name, input.to_string());
    }
    TIMES.with(|m| *m.borrow_mut().entry(name).or_default() += t0.elapsed());
}

#[rustfmt::skip]
fn text_calls(f: &mut Fails, s: &str, o: &str, b: bool) {
    let _ = (o, b);
    t(f, "nsql_script::bind::extract_binds", s, || { let _ = nsql_script::bind::extract_binds(s); });
    t(f, "nsql_script::bind::expr_is_plain", s, || { let _ = nsql_script::bind::expr_is_plain(s); });
    t(f, "nsql_script::bind::is_plain_bind_assign", s, || { let _ = nsql_script::bind::is_plain_bind_assign(s); });
    t(f, "nsql_script::bind::upper_binds", s, || { let _ = nsql_script::bind::upper_binds(s); });
    t(f, "nsql_script::bind::unify_sqlite_markers", s, || { let _ = nsql_script::bind::unify_sqlite_markers(s); });
    t(f, "nsql_script::call::call_shape", s, || { let _ = nsql_script::call::call_shape(s); });
    t(f, "nsql_script::call::tsql_call_shape", s, || { let _ = nsql_script::call::tsql_call_shape(s); });
    t(f, "nsql_script::command::is_command_start", s, || { let _ = nsql_script::command::is_command_start(s); });
    t(f, "nsql_script::command::print_text_hint", s, || { let _ = nsql_script::command::print_text_hint(b, s); });
    t(f, "nsql_script::command::parse_command", s, || { let _ = nsql_script::command::parse_command(s); });
    t(f, "nsql_script::command::parse_literal", s, || { let _ = nsql_script::command::parse_literal(s); });
    t(f, "nsql_script::command::parse_spool", s, || { let _ = nsql_script::command::parse_spool(s); });
    t(f, "nsql_script::connect::parse_on_off", s, || { let _ = nsql_script::connect::parse_on_off(s); });
    t(f, "nsql_script::connect::is_drive_or_unc_path", s, || { let _ = nsql_script::connect::is_drive_or_unc_path(s); });
    t(f, "nsql_script::connect::file_path_scheme", s, || { let _ = nsql_script::connect::file_path_scheme(s); });
    t(f, "nsql_script::connect::percent_decode", s, || { let _ = nsql_script::connect::percent_decode(s); });
    t(f, "nsql_script::connect::odbc_endpoint", s, || { let _ = nsql_script::connect::odbc_endpoint(s); });
    t(f, "nsql_script::dialect::needs_declare_prepend", s, || { let _ = nsql_script::dialect::needs_declare_prepend(s); });
    t(f, "nsql_script::dialect::rewrite_select_into_alias", s, || { let _ = nsql_script::dialect::rewrite_select_into_alias(s); });
    t(f, "nsql_script::dialect::rewrite_select_into_tsql", s, || { let _ = nsql_script::dialect::rewrite_select_into_tsql(s); });
    t(f, "nsql_script::engine::local_assign", s, || { let _ = nsql_script::engine::local_assign(s); });
    t(f, "nsql_script::engine::local_select_into", s, || { let _ = nsql_script::engine::local_select_into(s); });
    t(f, "nsql_script::errsuspect::near_token", s, || { let _ = nsql_script::errsuspect::near_token(s); });
    t(f, "nsql_script::errsuspect::osa_distance", s, || { let _ = nsql_script::errsuspect::osa_distance(s, o); });
    t(f, "nsql_script::grammar::for_name", s, || { let _ = nsql_script::grammar::for_name(s); });
    t(f, "nsql_script::inputs::macro_refs", s, || { let _ = nsql_script::inputs::macro_refs(s, '한'); });
    t(f, "nsql_script::intel::statement_tables", s, || { let _ = nsql_script::intel::statement_tables(s); });
    t(f, "nsql_script::intel::match_positions", s, || { let _ = nsql_script::intel::match_positions(s, o); });
    t(f, "nsql_script::intel::apply_case", s, || { let _ = nsql_script::intel::apply_case(s, o, o); });
    t(f, "nsql_script::lexer::classify", s, || { let _ = nsql_script::lexer::classify(s); });
    t(f, "nsql_script::split::split_script", s, || { let _ = nsql_script::split::split_script(s); });
    t(f, "nsql_script::split::classify_sql", s, || { let _ = nsql_script::split::classify_sql(s); });
    t(f, "nsql_script::vars::norm", s, || { let _ = nsql_script::vars::norm(s); });
    t(f, "nsql_script::varsfile::macros_from_script", s, || { let _ = nsql_script::varsfile::macros_from_script(s); });
    t(f, "nsql_format::layout::op_kind", s, || { let _ = nsql_format::layout::op_kind(s); });
    t(f, "nsql_format::lexer::lex", s, || { let _ = nsql_format::lexer::lex(s); });
    t(f, "nsql_format::is_keyword", s, || { let _ = nsql_format::is_keyword(s); });
    t(f, "nsql_catalog::find::like_pattern", s, || { let _ = nsql_catalog::find::like_pattern(s); });
    t(f, "nsql_catalog::find::kind_of", s, || { let _ = nsql_catalog::find::kind_of(s); });
    t(f, "nsql_catalog::gen::bind_names", s, || { let _ = nsql_catalog::gen::bind_names(s); });
    t(f, "nsql_catalog::gen::plsql_terminate", s, || { let _ = nsql_catalog::gen::plsql_terminate(s); });
    t(f, "nsql_catalog::gen::index_already_in", s, || { let _ = nsql_catalog::gen::index_already_in(s, o); });
    t(f, "nsql_catalog::is_mariadb", s, || { let _ = nsql_catalog::is_mariadb(s); });
    t(f, "nsql_catalog::odbc_schema_label", s, || { let _ = nsql_catalog::odbc_schema_label(s); });
    t(f, "nsql_catalog::odbc_schema_arg", s, || { let _ = nsql_catalog::odbc_schema_arg(s); });
    t(f, "nsql_catalog::use_db_name", s, || { let _ = nsql_catalog::use_db_name(s); });
    t(f, "nsql_catalog::sqlite_table_flags", s, || { let _ = nsql_catalog::sqlite_table_flags(s); });
    t(f, "nsql_catalog::mysql_auto_increment", s, || { let _ = nsql_catalog::mysql_auto_increment(s); });
    t(f, "nsql_catalog::fmt_type", s, || { let _ = nsql_catalog::fmt_type(s, o, o, o); });
    t(f, "nsql_catalog::normalize_plsql_header", s, || { let _ = nsql_catalog::normalize_plsql_header(s, o, b); });
    t(f, "nsql_catalog::qualify_on_table", s, || { let _ = nsql_catalog::qualify_on_table(s, o, o); });
    t(f, "nsql_catalog::qualify_exec_function", s, || { let _ = nsql_catalog::qualify_exec_function(s, o, o); });
    t(f, "nsql_catalog::qualify_tsql_header", s, || { let _ = nsql_catalog::qualify_tsql_header(s, o); });
    t(f, "nsql_catalog::qualify_mysql_header", s, || { let _ = nsql_catalog::qualify_mysql_header(s, o); });
    t(f, "nsql_catalog::parse_create_header", s, || { let _ = nsql_catalog::parse_create_header(s); });
    t(f, "nsql_catalog::tree::linked_catalogs_sql", s, || { let _ = nsql_catalog::tree::linked_catalogs_sql(s); });
    t(f, "nsql_catalog::tree::linked_tables_sql", s, || { let _ = nsql_catalog::tree::linked_tables_sql(s, o); });
    t(f, "nsql_catalog::tree::four_part_name", s, || { let _ = nsql_catalog::tree::four_part_name(s, o, o, o); });
    t(f, "nsql_ddl::rebuild::mentions", s, || { let _ = nsql_ddl::rebuild::mentions(s, o); });
    t(f, "nsql_seq::parse", s, || { let _ = nsql_seq::parse(s); });
    t(f, "nsql_core::alias::cased", s, || { let _ = nsql_core::alias::cased(s, b); });
    t(f, "nsql_core::dberr::odbc_sqlstate", s, || { let _ = nsql_core::dberr::odbc_sqlstate(s); });
    t(f, "nsql_core::filterq::is_structured", s, || { let _ = nsql_core::filterq::is_structured(s); });
    t(f, "nsql_core::filterq::parse", s, || { let _ = nsql_core::filterq::parse(s); });
    t(f, "nsql_core::filterq::parse_size", s, || { let _ = nsql_core::filterq::parse_size(s); });
    t(f, "nsql_core::hangul::has_hangul", s, || { let _ = nsql_core::hangul::has_hangul(s); });
    t(f, "nsql_core::hangul::decompose", s, || { let _ = nsql_core::hangul::decompose(s, b); });
    t(f, "nsql_core::is_locking_read", s, || { let _ = nsql_core::is_locking_read(s); });
    t(f, "nsql_core::first_keyword", s, || { let _ = nsql_core::first_keyword(s); });
    t(f, "nsql_core::plsql_error_position", s, || { let _ = nsql_core::plsql_error_position(s, o); });
    t(f, "nsql_core::unclosed_token_position", s, || { let _ = nsql_core::unclosed_token_position(s); });
    t(f, "nsql_io::infer::classify", s, || { let _ = nsql_io::infer::classify(s); });
    t(f, "nsql_io::jsonl::parse_object", s, || { let _ = nsql_io::jsonl::parse_object(s); });
    t(f, "nsql_io::paging::has_order_by", s, || { let _ = nsql_io::paging::has_order_by(s); });
    t(f, "nsql_io::read::canonical_encoding", s, || { let _ = nsql_io::read::canonical_encoding(s); });
    t(f, "nsql_io::read::sniff_delim", s, || { let _ = nsql_io::read::sniff_delim(s); });
    t(f, "nsql_io::sqlgen::guess_table", s, || { let _ = nsql_io::sqlgen::guess_table(s); });
    t(f, "nsql_ext::check::id_ok", s, || { let _ = nsql_ext::check::id_ok(s); });
    t(f, "nsql_ext::check::version_ok", s, || { let _ = nsql_ext::check::version_ok(s); });
    t(f, "nsql_ext::meta::meta_digest", s, || { let _ = nsql_ext::meta::meta_digest(s); });
    t(f, "nsql_ext::meta::parse_index", s, || { let _ = nsql_ext::meta::parse_index(s); });
    t(f, "nsql_ext::meta::parse_meta", s, || { let _ = nsql_ext::meta::parse_meta(s); });
    t(f, "nsql_ext::meta::json_str", s, || { let _ = nsql_ext::meta::json_str(s); });
    t(f, "nsql_ext::pack::set_index_row_sha", s, || { let _ = nsql_ext::pack::set_index_row_sha(s, o, o); });
    t(f, "nsql_ext::sig::parse_public_key_file", s, || { let _ = nsql_ext::sig::parse_public_key_file(s); });
    t(f, "nsql_ext::sig::parse_sig", s, || { let _ = nsql_ext::sig::parse_sig(s); });
    t(f, "nsql_run::bulk::coerce", s, || { let _ = nsql_run::bulk::coerce(s, o, b); });
    t(f, "nsql_run::bulk::classify_type", s, || { let _ = nsql_run::bulk::classify_type(s); });
    t(f, "nsql_run::bulk::norm_name", s, || { let _ = nsql_run::bulk::norm_name(s); });
    t(f, "nsql_run::is_commit_sql", s, || { let _ = nsql_run::is_commit_sql(s); });
    t(f, "nsql_run::dml_without_where", s, || { let _ = nsql_run::dml_without_where(s); });
    t(f, "nsql_run::input_value", s, || { let _ = nsql_run::input_value(s); });
    t(f, "nsql_run::whole_item", s, || { let _ = nsql_run::whole_item(s); });
    t(f, "nsql_run::message_level", s, || { let _ = nsql_run::message_level(s); });
    t(f, "nsql_run::live::pipe_block", s, || { let _ = nsql_run::live::pipe_block(s); });
    t(f, "nsql_run::live::pipe_lines", s, || { let _ = nsql_run::live::pipe_lines(s); });
    t(f, "nsql_run::meta::l3_key_hit", s, || { let _ = nsql_run::meta::l3_key_hit(s, Some(o), Some(o)); });
    t(f, "nsql_settings::canonical_key", s, || { let _ = nsql_settings::canonical_key(s); });
    t(f, "nsql_settings::alias_scale", s, || { let _ = nsql_settings::alias_scale(s); });
    t(f, "nsql_settings::scroll_speed_params", s, || { let _ = nsql_settings::scroll_speed_params(s); });
    t(f, "nsql_settings::entry", s, || { let _ = nsql_settings::entry(s); });
    t(f, "nsql_settings::ext_use_key", s, || { let _ = nsql_settings::ext_use_key(s); });
    t(f, "nsql_settings::project_allowed", s, || { let _ = nsql_settings::project_allowed(s); });
    t(f, "nsql_settings::perf::boost_value", s, || { let _ = nsql_settings::perf::boost_value(s); });
    t(f, "nsql_settings::perf::binding", s, || { let _ = nsql_settings::perf::binding(s); });
    t(f, "nsql_settings::projvars::var_name_ok", s, || { let _ = nsql_settings::projvars::var_name_ok(s); });
    t(f, "nsql_settings::projvars::var_text_ok", s, || { let _ = nsql_settings::projvars::var_text_ok(s); });
    t(f, "nsql_settings::projvars::pc_paths_vars", s, || { let _ = nsql_settings::projvars::pc_paths_vars(s, o); });
    t(f, "nsql_settings::projvars::pc_paths_get", s, || { let _ = nsql_settings::projvars::pc_paths_get(s, o, o); });
    t(f, "nsql_settings::projvars::pc_paths_remove", s, || { let _ = nsql_settings::projvars::pc_paths_remove(s, o, o); });
    t(f, "nsql_json::parse", s, || { let _ = nsql_json::parse(s); });
    t(f, "nsql_net::parse_url", s, || { let _ = nsql_net::parse_url(s); });
    t(f, "nsql_log::parse_detail_layers", s, || { let _ = nsql_log::parse_detail_layers(s); });
    t(f, "nsql_log::formatter", s, || { let _ = nsql_log::formatter(s); });
    t(f, "nsql_bookmarks::dice", s, || { let _ = nsql_bookmarks::dice(s, o); });
    t(f, "nexa_fs::icontheme::parse_index", s, || { let _ = nexa_fs::icontheme::parse_index(s); });
    t(f, "nexa_fs::icontheme::parse_user_dirs", s, || { let _ = nexa_fs::icontheme::parse_user_dirs(s, std::path::Path::new(s)); });
    t(f, "nexa_fs::icontheme::parse_desktop_entry", s, || { let _ = nexa_fs::icontheme::parse_desktop_entry(s); });
    t(f, "nexa_fs::icontheme::named_icon_file", s, || { let _ = nexa_fs::icontheme::named_icon_file(s, 3); });
    t(f, "nexa_fs::natural_cmp", s, || { let _ = nexa_fs::natural_cmp(s, o); });
    t(f, "nexa_fs::parse_user_dirs", s, || { let _ = nexa_fs::parse_user_dirs(s, std::path::Path::new(s), o); });
    t(f, "nexa_fs::shell::icon_for_kind", s, || { let _ = nexa_fs::shell::icon_for_kind(s, b, b); });
    t(f, "nexa_fs::shell::kind_name", s, || { let _ = nexa_fs::shell::kind_name(s, b); });
    t(f, "nexa_fs::shell::resolve_alias", s, || { let _ = nexa_fs::shell::resolve_alias(s); });
    t(f, "nexa_fs::shell::known_folder", s, || { let _ = nexa_fs::shell::known_folder(s); });
    t(f, "nexa_ctl::avatar::initials", s, || { let _ = nexa_ctl::avatar::initials(s); });
    t(f, "nexa_ctl::merge3::line_edits", s, || { let _ = nexa_ctl::merge3::line_edits(s, o); });
    t(f, "nexa_ctl::merge3::merge3", s, || { let _ = nexa_ctl::merge3::merge3(s, o, o); });
    t(f, "nexa_ctl::natural::cmp_natural", s, || { let _ = nexa_ctl::natural::cmp_natural(s, o, b); });
    t(f, "nexa_ctl::natural::cmp_ci", s, || { let _ = nexa_ctl::natural::cmp_ci(s, o); });
    t(f, "nexa_ctl::natural::cmp_names", s, || { let _ = nexa_ctl::natural::cmp_names(s, o); });
    t(f, "nexa_ctl::theme::color_from_hex", s, || { let _ = nexa_ctl::theme::color_from_hex(s); });
    t(f, "nexa_ctl::controls::colorpanel::rgba_from_hex", s, || { let _ = nexa_ctl::controls::colorpanel::rgba_from_hex(s); });
    t(f, "nexa_ctl::controls::control_size_mult_from_code", s, || { let _ = nexa_ctl::controls::control_size_mult_from_code(s); });
    t(f, "nexa_ctl::controls::palette::fuzzy_score", s, || { let _ = nexa_ctl::controls::palette::fuzzy_score(s, o); });
    t(f, "nexa_ctl::controls::svgicon::svg_glyph", s, || { let _ = nexa_ctl::controls::svgicon::svg_glyph(s); });
    t(f, "nexa_ctl::controls::textbox::indent_code_mask", s, || { let _ = nexa_ctl::controls::textbox::indent_code_mask(s); });
    t(f, "nexa_ctl::controls::textbox::line_hash", s, || { let _ = nexa_ctl::controls::textbox::line_hash(s); });
    t(f, "nexa_ctl::gridedit::datetime::parse_tz", s, || { let _ = nexa_ctl::gridedit::datetime::parse_tz(s); });
    t(f, "nexa_ctl::gridedit::datetime::offset_of", s, || { let _ = nexa_ctl::gridedit::datetime::offset_of(s); });
    t(f, "nexa_ctl::gridedit::datetime::parse_date", s, || { let _ = nexa_ctl::gridedit::datetime::parse_date(s); });
    t(f, "nexa_ctl::gridedit::datetime::parse_time", s, || { let _ = nexa_ctl::gridedit::datetime::parse_time(s); });
    t(f, "nexa_ctl::gridedit::keymap::action_for_command", s, || { let _ = nexa_ctl::gridedit::keymap::action_for_command(s); });
    t(f, "nexa_ctl::gridedit::paste::parse_matrix", s, || { let _ = nexa_ctl::gridedit::paste::parse_matrix(s); });
    t(f, "nexa_gfx::svg::parse", s, || { let _ = nexa_gfx::svg::parse(s); });
    t(f, "nexa_gfx::text::has_invisible_code", s, || { let _ = nexa_gfx::text::has_invisible_code(s); });
}

#[rustfmt::skip]
fn dialect_calls(f: &mut Fails, s: &str, o: &str, d: Dialect, b: bool) {
    let _ = (o, b);
    t(f, "nsql_script::builtins::package", s, || { let _ = nsql_script::builtins::package(Some(d), s); });
    t(f, "nsql_script::builtins::system_members", s, || { let _ = nsql_script::builtins::system_members(Some(d), s); });
    t(f, "nsql_script::builtins::signature", s, || { let _ = nsql_script::builtins::signature(Some(d), s); });
    t(f, "nsql_script::builtins::proc_params", s, || { let _ = nsql_script::builtins::proc_params(Some(d), s); });
    t(f, "nsql_script::command::explain_script", s, || { let _ = nsql_script::command::explain_script(d, s); });
    t(f, "nsql_script::dialect::wrap_exec", s, || { let _ = nsql_script::dialect::wrap_exec(d, s); });
    t(f, "nsql_script::split::split_script_in", s, || { let _ = nsql_script::split::split_script_in(s, Some(d)); });
    t(f, "nsql_script::split::classify_sql_in", s, || { let _ = nsql_script::split::classify_sql_in(s, Some(d)); });
    t(f, "nsql_catalog::kinds_for_server", s, || { let _ = nsql_catalog::kinds_for_server(d, s); });
    t(f, "nsql_catalog::quote_ident", s, || { let _ = nsql_catalog::quote_ident(d, s); });
    t(f, "nsql_catalog::qualified", s, || { let _ = nsql_catalog::qualified(d, s, o); });
    t(f, "nsql_catalog::context_switch_name", s, || { let _ = nsql_catalog::context_switch_name(d, s); });
    t(f, "nsql_catalog::partition_bound", s, || { let _ = nsql_catalog::partition_bound(d, s, o); });
    t(f, "nsql_catalog::select_template", s, || { let _ = nsql_catalog::select_template(d, s, o); });
    t(f, "nsql_catalog::select_template_q", s, || { let _ = nsql_catalog::select_template_q(d, s); });
    t(f, "nsql_core::ddl::ddl_target", s, || { let _ = nsql_core::ddl::ddl_target(s, d); });
    t(f, "nsql_core::is_statement_start", s, || { let _ = nsql_core::is_statement_start(d, s); });
    t(f, "nsql_core::is_query_head", s, || { let _ = nsql_core::is_query_head(d, s); });
    t(f, "nsql_core::reserved::is_reserved", s, || { let _ = nsql_core::reserved::is_reserved(d, s); });
    t(f, "nsql_io::paging::derivable", s, || { let _ = nsql_io::paging::derivable(d, s); });
    t(f, "nsql_io::paging::count_sql", s, || { let _ = nsql_io::paging::count_sql(d, s); });
    t(f, "nsql_io::sqlgen::split_table", s, || { let _ = nsql_io::sqlgen::split_table(d, s); });
    t(f, "nsql_run::bulk::fold_ident", s, || { let _ = nsql_run::bulk::fold_ident(d, s); });
    t(f, "nsql_run::message_level_in", s, || { let _ = nsql_run::message_level_in(Some(d), s); });
}

#[rustfmt::skip]
fn pos_calls(f: &mut Fails, s: &str, o: &str, p: usize, d: Dialect, b: bool) {
    let _ = (o, d, b);
    t(f, "nsql_script::intel::context_at", s, || { let _ = nsql_script::intel::context_at(s, p, Some(d)); });
    t(f, "nsql_script::intel::context_at_flat", s, || { let _ = nsql_script::intel::context_at_flat(s, p, Some(d)); });
    t(f, "nsql_script::intel::alias_follows_at", s, || { let _ = nsql_script::intel::alias_follows_at(s, p, Some(d)); });
    t(f, "nsql_script::intel::inner_statement_span", s, || { let _ = nsql_script::intel::inner_statement_span(s, p); });
    t(f, "nsql_script::split::statement_at", s, || { let _ = nsql_script::split::statement_at(s, p); });
    t(f, "nsql_script::split::statement_at_in", s, || { let _ = nsql_script::split::statement_at_in(s, p, Some(d)); });
    t(f, "nsql_format::layout::display_width", s, || { let _ = nsql_format::layout::display_width(s, p); });
    t(f, "nsql_core::char_index_of_byte", s, || { let _ = nsql_core::char_index_of_byte(s, p); });
    t(f, "nsql_core::char_index_of_line", s, || { let _ = nsql_core::char_index_of_line(s, p); });
    t(f, "nsql_io::infer::column_ident", s, || { let _ = nsql_io::infer::column_ident(s, p); });
    t(f, "nsql_io::paging::page_sql", s, || { let _ = nsql_io::paging::page_sql(d, s, p, p); });
    t(f, "nsql_io::paging::page_sql_opts", s, || { let _ = nsql_io::paging::page_sql_opts(d, s, p, p, b); });
    t(f, "nsql_run::txlog::one_line", s, || { let _ = nsql_run::txlog::one_line(s, p); });
}

/// 서명이 기계 추출 범위 밖인 것(열거형 인자 등) — 손으로 더한다.
fn extra_calls(f: &mut Fails, s: &str, o: &str) {
    use nsql_script::intel::{score, MatchMode};
    for m in [MatchMode::Prefix, MatchMode::Contains, MatchMode::Fuzzy] {
        t(f, "nsql_script::intel::score", s, || {
            let _ = score(s, o, m);
            let _ = score(o, s, m);
        });
    }
}

#[test]
fn hostile_text_does_not_panic() {
    let corpus = corpus();
    let mut fails = Fails::new();
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {})); // 잡는 패닉의 글을 찍지 않는다(아래에서 모아 보고).
    for (i, s) in corpus.iter().enumerate() {
        let o = &corpus[(i * 7 + 3) % corpus.len()];
        // 불리언 · 방언은 입력마다 돌려 가며 하나씩(전부 곱하면 분 단위 — 끼운 자리가 촘촘해 한 바퀴로 고루 닿는다).
        let (b, d) = (
            i % 2 == 0,
            DIALECTS[(i + i / HOSTILE.len()) % DIALECTS.len()],
        );
        text_calls(&mut fails, s, o, b);
        dialect_calls(&mut fails, s, o, d, b);
        extra_calls(&mut fails, s, o);
        // 위치를 받는 함수(문맥 분석 = 한 번에 수백 µs)는 입력 셋 중 하나에만 · 위치는 처음 · 끝 · 24글자마다 · 끝의 두 글자.
        if i % 3 == 0 {
            let n_chars = s.chars().count();
            for (n, (p, _)) in s.char_indices().chain([(s.len(), ' ')]).enumerate() {
                if n % 24 == 0 || n + 2 >= n_chars {
                    pos_calls(&mut fails, s, o, p, d, n % 2 == 0);
                }
            }
        }
    }
    std::panic::set_hook(prev);
    if std::env::var_os("HOSTILE_TIME").is_some() {
        TIMES.with(|m| {
            let mut v: Vec<_> = m.borrow().iter().map(|(k, d)| (*d, *k)).collect();
            v.sort_by(|a, b| b.cmp(a));
            for (d, k) in v.iter().take(10) {
                eprintln!("{:>8.2}s {k}", d.as_secs_f64());
            }
        });
    }
    let report: Vec<String> = fails
        .iter()
        .map(|(f, input)| format!("{f} <- {input:?}"))
        .collect();
    assert!(
        fails.is_empty(),
        "패닉한 함수 {} · (함수 <- 첫 입력)\n{}",
        fails.len(),
        report.join("\n")
    );
}
