//! 적대 입력 시험 — 본체 안의 글 함수(12-22 · 짝 = `tests/hostile_text.rs` · 말뭉치 공용 · 설명은 그쪽 머리말).
//! 패닉하지 않는지만 본다. 호출 목록은 서명에서 기계적으로 뽑았다(파일 · 네트워크 · 전역 상태를 건드리는 것은 뺐다).
#![allow(clippy::let_unit_value)] // 반환이 `()`인 함수도 같은 꼴로 부른다(생성한 호출 목록).

use nsql_core::Dialect;
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};

include!("../tests/common/hostile_corpus.rs");

const DIALECTS: [Dialect; 5] = [
    Dialect::Oracle,
    Dialect::Mssql,
    Dialect::Postgres,
    Dialect::Mysql,
    Dialect::Sqlite,
];

type Fails = BTreeMap<&'static str, String>;

fn t(fails: &mut Fails, name: &'static str, input: &str, call: impl FnOnce()) {
    if std::env::var_os("HOSTILE_TRACE").is_some() {
        eprintln!("{name} <- {input:?}");
    }
    if !fails.contains_key(name) && catch_unwind(AssertUnwindSafe(call)).is_err() {
        fails.insert(name, input.to_string());
    }
}

#[rustfmt::skip]
fn calls(f: &mut Fails, s: &str, o: &str, p: usize, d: Dialect, b: bool) {
    let _ = (o, p, d, b);
    t(f, "clipboard::cf_html", s, || { let _ = crate::clipboard::cf_html(s); });
    t(f, "colors_win::is_color_list_key", s, || { let _ = crate::colors_win::is_color_list_key(s); });
    t(f, "dbms_icons::pick", s, || { let _ = crate::dbms_icons::pick(Some(d), s); });
    t(f, "enc::spec", s, || { let _ = crate::enc::spec(s); });
    t(f, "enc::short", s, || { let _ = crate::enc::short(s); });
    t(f, "enc::label", s, || { let _ = crate::enc::label(s); });
    t(f, "enc::decode", s, || { let _ = crate::enc::decode(s.as_bytes(), s); });
    t(f, "enc::encode", s, || { let _ = crate::enc::encode(s, o); });
    t(f, "eol::detect", s, || { let _ = crate::eol::detect(s); });
    t(f, "eol::default_eol", s, || { let _ = crate::eol::default_eol(s); });
    t(f, "explorer::watermark_sql", s, || { let _ = crate::explorer::watermark_sql(d, s); });
    t(f, "explorer::blockers_sql", s, || { let _ = crate::explorer::blockers_sql(d, s); });
    t(f, "explorer::missing_name", s, || { let _ = crate::explorer::missing_name(s); });
    t(f, "gitstat::parse_ab", s, || { let _ = crate::gitstat::parse_ab(s); });
    t(f, "gridedit_sql::analyze", s, || { let _ = crate::gridedit_sql::analyze(s); });
    t(f, "gridedit_sql::same_stmt", s, || { let _ = crate::gridedit_sql::same_stmt(s, o); });
    t(f, "gridedit_sql::blob_label", s, || { let _ = crate::gridedit_sql::blob_label(s, p); });
    t(f, "gridedit_sql::tz_wrap", s, || { let _ = crate::gridedit_sql::tz_wrap(d, s); });
    t(f, "gridedit_sql::expand_exponent", s, || { let _ = crate::gridedit_sql::expand_exponent(s); });
    t(f, "history::content_hash", s, || { let _ = crate::history::content_hash(s); });
    t(f, "history::entry_of_name", s, || { let _ = crate::history::entry_of_name(s); });
    t(f, "identq::quote", s, || { let _ = crate::identq::quote(d, s, b); });
    t(f, "identq::qualified", s, || { let _ = crate::identq::qualified(d, s, o, b); });
    t(f, "identq::select_template", s, || { let _ = crate::identq::select_template(d, s, o, b); });
    t(f, "identq::needs_quote", s, || { let _ = crate::identq::needs_quote(d, s); });
    t(f, "keymap::setting_key", s, || { let _ = crate::keymap::setting_key(s); });
    t(f, "keymap::tip_from", s, || { let _ = crate::keymap::tip_from(s, Some(o)); });
    t(f, "keymap::tip_with", s, || { let _ = crate::keymap::tip_with(s, o); });
    t(f, "keymap::label_of", s, || { let _ = crate::keymap::label_of(s); });
    t(f, "keymap::repeatable", s, || { let _ = crate::keymap::repeatable(s); });
    t(f, "keymap_file::strip_comments", s, || { let _ = crate::keymap_file::strip_comments(s); });
    t(f, "keymap_file::parse", s, || { let _ = crate::keymap_file::parse(s); });
    t(f, "keymap_file::sublime_alias", s, || { let _ = crate::keymap_file::sublime_alias(s); });
    t(f, "keymap_file::selector_matches", s, || { let _ = crate::keymap_file::selector_matches(s, o); });
    t(f, "keys_win::group_key", s, || { let _ = crate::keys_win::group_key(s); });
    t(f, "keys_win::group_label", s, || { let _ = crate::keys_win::group_label(s); });
    t(f, "menu_icons::icon_for", s, || { let _ = crate::menu_icons::icon_for(s); });
    t(f, "order_win::without_shortcut", s, || { let _ = crate::order_win::without_shortcut(s); });
    t(f, "palette::parse_goto", s, || { let _ = crate::palette::parse_goto(s); });
    t(f, "profvars_win::bad_name_note", s, || { let _ = crate::profvars_win::bad_name_note(s); });
    t(f, "results::numbered_index", s, || { let _ = crate::results::numbered_index(s); });
    t(f, "results::title_from_sql", s, || { let _ = crate::results::title_from_sql(Some(o), s); });
    t(f, "results::switch_to_result", s, || { let _ = crate::results::switch_to_result(b, s); });
    t(f, "rx::compile", s, || { let _ = crate::rx::compile(s, b, b, b); });
    t(f, "rx::char_to_byte", s, || { let _ = crate::rx::char_to_byte(s, p); });
    t(f, "search_panel::where_names_scope", s, || { let _ = crate::search_panel::where_names_scope(s); });
    t(f, "sessions::connect_intent", s, || { let _ = crate::sessions::connect_intent(s); });
    t(f, "sessions::strip_first_connect", s, || { let _ = crate::sessions::strip_first_connect(s); });
    t(f, "sessions::statements_before_connect", s, || { let _ = crate::sessions::statements_before_connect(s); });
    t(f, "sessions::alters_session_state", s, || { let _ = crate::sessions::alters_session_state(s); });
    t(f, "sessions::insert_target", s, || { let _ = crate::sessions::insert_target(s); });
    t(f, "sessions::path_file_name", s, || { let _ = crate::sessions::path_file_name(s); });
    t(f, "sessions::short_dir", s, || { let _ = crate::sessions::short_dir(s, Some(o), p); });
    t(f, "sessions::status_conn_desc", s, || { let _ = crate::sessions::status_conn_desc(b, s); });
    t(f, "sessions::is_dml_sql", s, || { let _ = crate::sessions::is_dml_sql(s); });
    t(f, "sessions::user_tx_end", s, || { let _ = crate::sessions::user_tx_end(s); });
    t(f, "sessions::is_client_only", s, || { let _ = crate::sessions::is_client_only(s); });
    t(f, "sessions::is_conntype_cmd", s, || { let _ = crate::sessions::is_conntype_cmd(s); });
    t(f, "sessions::is_context_switch", s, || { let _ = crate::sessions::is_context_switch(s); });
    t(f, "sessions::use_sql", s, || { let _ = crate::sessions::use_sql(d, s); });
    t(f, "settings_hint::site_at", s, || { let _ = crate::settings_hint::site_at(s, p); });
    t(f, "settings_hint::keymap_site_at", s, || { let _ = crate::settings_hint::keymap_site_at(s, p); });
    t(f, "statusbar::label", s, || { let _ = crate::statusbar::label(s, Some(o)); });
    t(f, "statusbar::blocks", s, || { let _ = crate::statusbar::blocks(s); });
    t(f, "statusbar::area_commands", s, || { let _ = crate::statusbar::area_commands(s); });
    t(f, "statusbar::visible_ids", s, || { let _ = crate::statusbar::visible_ids(s); });
    t(f, "theme::is_syntax_color_key", s, || { let _ = crate::theme::is_syntax_color_key(s); });
    t(f, "wingeom::parse_size", s, || { let _ = crate::wingeom::parse_size(s); });
    t(f, "wingeom::parse_pos", s, || { let _ = crate::wingeom::parse_pos(s); });
    t(f, "app::ai::sql_dml_without_where", s, || { let _ = crate::app::ai::sql_dml_without_where(s); });
    t(f, "app::compare::compare_target", s, || { let _ = crate::app::compare::compare_target(s, d, Some(o)); });
    t(f, "app::export::formats_ordered", s, || { let _ = crate::app::export::formats_ordered(s); });
    t(f, "app::find::auto_scope_on", s, || { let _ = crate::app::find::auto_scope_on(s, b); });
    t(f, "app::goto::exclude_names", s, || { let _ = crate::app::goto::exclude_names(s); });
    t(f, "app::goto::exclude_blocks", s, || { let _ = crate::app::goto::exclude_blocks(s); });
    t(f, "app::objbackup::looks_missing", s, || { let _ = crate::app::objbackup::looks_missing(s); });
    t(f, "app::objlink::schema_visible", s, || { let _ = crate::app::objlink::schema_visible(s, Some(o), Some(o), Some(o)); });
    t(f, "app::tabobj::strip_leading_comments", s, || { let _ = crate::app::tabobj::strip_leading_comments(s); });
    t(f, "app::tabobj::first_ddl_target", s, || { let _ = crate::app::tabobj::first_ddl_target(s, Some(d)); });
    t(f, "app::tbledit::applied_script", s, || { let _ = crate::app::tbledit::applied_script(s, o, p, p, b, b, o); });
    t(f, "extensions::manager::version_newer", s, || { let _ = crate::extensions::manager::version_newer(s, o); });
    t(f, "extensions::deco_from_json", s, || { let _ = crate::extensions::deco_from_json(s); });
    t(f, "extensions::key_matches", s, || { let _ = crate::extensions::key_matches(s, o); });
    t(f, "extensions::wasm::effect_from_json", s, || { let _ = crate::extensions::wasm::effect_from_json(s); });
    t(f, "extensions::wasm::transform_out_from_json", s, || { let _ = crate::extensions::wasm::transform_out_from_json(s); });
    t(f, "ai::bridge::tool_short_name", s, || { let _ = crate::ai::bridge::tool_short_name(s); });
    t(f, "ai::claude_cli::steer_line", s, || { let _ = crate::ai::claude_cli::steer_line(s, o); });
    t(f, "ai::claude_cli::parse_line", s, || { let _ = crate::ai::claude_cli::parse_line(s); });
    t(f, "ai::diff::preview", s, || { let _ = crate::ai::diff::preview(s, o, p, p); });
    t(f, "ai::diff::line_refs", s, || { let _ = crate::ai::diff::line_refs(s); });
    t(f, "ai::files::encode", s, || { let _ = crate::ai::files::encode(s, b, b); });
    t(f, "ai::files::slice_lines", s, || { let _ = crate::ai::files::slice_lines(s, p, p); });
    t(f, "ai::files::plan_edit", s, || { let _ = crate::ai::files::plan_edit(s, o, o, b); });
    t(f, "ai::guard::classify_sql", s, || { let _ = crate::ai::guard::classify_sql(s, Some(d)); });
    t(f, "ai::guard::is_protection_setting", s, || { let _ = crate::ai::guard::is_protection_setting(s); });
    t(f, "ai::guard::is_protection_command", s, || { let _ = crate::ai::guard::is_protection_command(s); });
    t(f, "ai::guard::is_disconnect_command", s, || { let _ = crate::ai::guard::is_disconnect_command(s); });
    t(f, "ai::guard::classify_tool", s, || { let _ = crate::ai::guard::classify_tool(s, b, o, Some(d)); });
    t(f, "ai::guard::impact_count_sql", s, || { let _ = crate::ai::guard::impact_count_sql(s, Some(d)); });
    t(f, "ai::guard::summarize", s, || { let _ = crate::ai::guard::summarize(s, Some(d)); });
    t(f, "ai::guard::is_empty_probe", s, || { let _ = crate::ai::guard::is_empty_probe(s); });
    t(f, "ai::guard::is_bind_assign", s, || { let _ = crate::ai::guard::is_bind_assign(s); });
    t(f, "ai::guard::parse_count", s, || { let _ = crate::ai::guard::parse_count(s); });
    t(f, "ai::hooks::last_sql_block", s, || { let _ = crate::ai::hooks::last_sql_block(s); });
    t(f, "ai::search::name_score", s, || { let _ = crate::ai::search::name_score(s, o); });
    t(f, "ai::search::parse_query", s, || { let _ = crate::ai::search::parse_query(s); });
    t(f, "ai::tools::convert_case", s, || { let _ = crate::ai::tools::convert_case(s, o); });
    t(f, "ai::view::tool_brief", s, || { let _ = crate::ai::view::tool_brief(s, o); });
    t(f, "ai::wif::challenge_of", s, || { let _ = crate::ai::wif::challenge_of(s); });
    t(f, "ai::wif::url_encode", s, || { let _ = crate::ai::wif::url_encode(s); });
    t(f, "ai::wif::url_decode", s, || { let _ = crate::ai::wif::url_decode(s); });
    t(f, "ai::wif::query_params", s, || { let _ = crate::ai::wif::query_params(s); });
    t(f, "ai::wif::auth_url", s, || { let _ = crate::ai::wif::auth_url(s, o, o, o, o, o); });
    t(f, "ai::wif::parse_callback", s, || { let _ = crate::ai::wif::parse_callback(s); });
    t(f, "sessions::is_bind_assign_exec", s, || { let _ = crate::sessions::is_bind_assign_exec(s); });
    t(f, "app::ai::sql_is_readonly", s, || { let _ = crate::app::ai::sql_is_readonly(s); });
}

#[test]
fn hostile_text_does_not_panic() {
    let corpus = corpus();
    let mut fails = Fails::new();
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {})); // 잡는 패닉의 글을 찍지 않는다(아래에서 모아 보고).
    for (i, s) in corpus.iter().enumerate() {
        let o = &corpus[(i * 7 + 3) % corpus.len()];
        let d = DIALECTS[(i + i / HOSTILE.len()) % DIALECTS.len()];
        // 위치 인자 = 처음 · 끝 · 가운데 글자 경계를 돌려 가며.
        let mid = s
            .char_indices()
            .nth(s.chars().count() / 2)
            .map_or(0, |(p, _)| p);
        calls(&mut fails, s, o, [0, s.len(), mid][i % 3], d, i % 2 == 0);
    }
    std::panic::set_hook(prev);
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
