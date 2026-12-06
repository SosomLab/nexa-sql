//! ★ Claude Code CLI 호스팅(docs/110 §5 · headless 프로토콜): `claude -p --output-format stream-json --input-format stream-json
//! --include-partial-messages --verbose …`의 **줄 단위 JSON**을 [`AiEvent`]로 바꾼다. 순수 함수 — 자식 프로세스 관리는 `host.rs`.

use super::{jget, jstr, AiEvent, Usage};
use nsql_settings::json::{parse as json_parse, Json};

/// ★ CLI 내장 도구 중 막는 것(사용자 12-07 "CLI 모드 내장 파일 도구도 막아줘"): 파일을 읽고 쓰는 도구와 셸. 파일 작업은 앱 도구
/// (`read_file` · `write_file` · `edit_file` · `list_files` · `search_files`)로만 간다 — 기준 폴더 제한 · 미저장 탭 보호 · 승인 카드 ·
/// 대화의 파일 링크가 거기에 있다. 내장 도구는 앱 프로세스의 작업 폴더에서 돌고 그 보호를 하나도 거치지 않는다.
/// 웹 도구(WebSearch · WebFetch)와 앱 MCP 도구는 그대로다.
pub(crate) const DENIED_BUILTIN_TOOLS: &str =
    "Read,Write,Edit,MultiEdit,NotebookEdit,Glob,Grep,Bash,BashOutput,KillShell";

/// 실행 인자(110 §5 · §7): `--bare`(사용자 홈 훅·MCP 무시) · 내장 파일 도구 · 셸은 막는다([`DENIED_BUILTIN_TOOLS`]) · 권한 모드 ·
/// MCP 설정(있으면) · 재개.
pub(crate) fn args(
    model: &str,
    effort: &str,
    permission_mode: &str,
    mcp_config: Option<&str>,
    resume: Option<&str>,
    bare: bool,
    system_prompt: &str,
) -> Vec<String> {
    let mut a: Vec<String> = vec![
        "-p".into(),
        "--output-format".into(),
        "stream-json".into(),
        "--input-format".into(),
        "stream-json".into(),
        "--include-partial-messages".into(),
        "--verbose".into(),
        "--model".into(),
        model.to_string(),
        "--permission-mode".into(),
        permission_mode.to_string(),
        // 목록은 쉼표로 이은 인자 하나(옵션이 여러 값을 받으므로 뒤 인자를 삼키지 않게).
        "--disallowedTools".into(),
        DENIED_BUILTIN_TOOLS.into(),
    ];
    if bare {
        a.push("--bare".into());
    }
    if !effort.is_empty() {
        a.push("--effort".into());
        a.push(effort.to_string());
    }
    if let Some(m) = mcp_config {
        a.push("--mcp-config".into());
        a.push(m.to_string());
        // ★ 사용자 PC의 다른 MCP 서버는 올리지 않는다(11-11 실기: 그 서버들만 올라오고 nexa가 빠져 승인 도구를 못 찾음).
        a.push("--strict-mcp-config".into());
        // 권한 프롬프트 = 우리 MCP 승인 도구(앱 확인 창).
        a.push("--permission-prompt-tool".into());
        a.push(super::bridge::approve_tool_name());
    }
    if let Some(r) = resume {
        a.push("--resume".into());
        a.push(r.to_string());
    }
    if !system_prompt.is_empty() {
        a.push("--append-system-prompt".into());
        a.push(system_prompt.to_string());
    }
    a
}

/// stdin으로 보내는 사용자 턴 한 줄(stream-json 입력 · 텍스트 + 이미지 블록).
pub(crate) fn user_turn_line(text: &str, images: &[(String, Vec<u8>)]) -> String {
    let mut content: Vec<Json> = Vec::new();
    for (media, bytes) in images {
        content.push(Json::Obj(vec![
            ("type".into(), Json::Str("image".into())),
            (
                "source".into(),
                Json::Obj(vec![
                    ("type".into(), Json::Str("base64".into())),
                    ("media_type".into(), Json::Str(media.clone())),
                    ("data".into(), Json::Str(base64(bytes))),
                ]),
            ),
        ]));
    }
    content.push(Json::Obj(vec![
        ("type".into(), Json::Str("text".into())),
        ("text".into(), Json::Str(text.to_string())),
    ]));
    let msg = Json::Obj(vec![
        ("type".into(), Json::Str("user".into())),
        (
            "message".into(),
            Json::Obj(vec![
                ("role".into(), Json::Str("user".into())),
                ("content".into(), Json::Arr(content)),
            ]),
        ),
    ]);
    nsql_settings::json::dump(&msg)
}

/// ★ 턴 도중에 넣는 사용자 줄(11-15 실측 · CLI 2.1.316): 보통 턴 줄에 `uuid`를 붙인다 → CLI가 그 값을 `command_lifecycle`
/// 사건의 `command_uuid`로 돌려준다(queued → started → completed). 글만(이미지 없음).
pub(crate) fn steer_line(text: &str, key: &str) -> String {
    let line = user_turn_line(text, &[]);
    let head = line.strip_suffix('}').unwrap_or(&line);
    format!(
        "{head},\"uuid\":{}}}",
        nsql_settings::json::dump(&Json::Str(key.to_string()))
    )
}

/// `command_lifecycle` 줄 → 넣은 줄이 읽히기 시작했다(`started`)만 사건으로(queued·completed는 쓰지 않는다).
fn lifecycle_event(v: &Json) -> Option<AiEvent> {
    (jstr(v, "state") == "started").then(|| AiEvent::SteerState {
        key: jstr(v, "command_uuid"),
        started: true,
    })
}

/// stdout 한 줄 → 이벤트들(한 줄이 여러 이벤트가 될 수 있다 · 모르는 줄은 비움).
pub(crate) fn parse_line(line: &str) -> Vec<AiEvent> {
    let line = line.trim();
    if line.is_empty() {
        return Vec::new();
    }
    let Ok(v) = json_parse(line) else {
        return Vec::new();
    };
    let ty = jstr(&v, "type");
    let mut out = Vec::new();
    match ty.as_str() {
        "command_lifecycle" => out.extend(lifecycle_event(&v)),
        "system" => {
            let sub = jstr(&v, "subtype");
            match sub.as_str() {
                "init" => {
                    let sid = jstr(&v, "session_id");
                    let tools = match jget(&v, "tools") {
                        Some(Json::Arr(a)) => a.len(),
                        _ => 0,
                    };
                    let mcp = match jget(&v, "mcp_servers") {
                        Some(Json::Arr(a)) => a
                            .iter()
                            .map(|s| format!("{}:{}", jstr(s, "name"), jstr(s, "status")))
                            .collect::<Vec<_>>()
                            .join(" "),
                        _ => String::new(),
                    };
                    out.push(AiEvent::Started {
                        cli_session: (!sid.is_empty()).then_some(sid),
                        note: format!("model={} tools={tools} mcp=[{mcp}]", jstr(&v, "model")),
                    });
                }
                "api_retry" => out.push(AiEvent::Note(format!(
                    "retry {}/{} in {} ms ({})",
                    jstr(&v, "attempt"),
                    jstr(&v, "max_retries"),
                    jstr(&v, "retry_delay_ms"),
                    jstr(&v, "error")
                ))),
                "permission_denied" => out.push(AiEvent::Note(format!(
                    "permission denied: {}",
                    jstr(&v, "tool_name")
                ))),
                _ => {}
            }
        }
        "stream_event" => {
            if let Some(ev) = jget(&v, "event") {
                let et = jstr(ev, "type");
                if et == "content_block_delta" {
                    if let Some(d) = jget(ev, "delta") {
                        if jstr(d, "type") == "text_delta" {
                            out.push(AiEvent::TextDelta(jstr(d, "text")));
                        }
                    }
                } else if et == "message_delta" {
                    if let Some(u) = jget(ev, "usage") {
                        out.push(AiEvent::Usage(usage_of(u)));
                    }
                }
            }
        }
        "assistant" => {
            // 완성된 블록 — 도구 호출만 꺼낸다(글은 stream_event가 이미 흘렸다).
            if let Some(Json::Arr(blocks)) = jget(&v, "message").and_then(|m| jget(m, "content")) {
                for b in blocks {
                    if jstr(b, "type") == "tool_use" {
                        out.push(AiEvent::ToolCall {
                            id: jstr(b, "id"),
                            name: jstr(b, "name"),
                            input: jget(b, "input")
                                .map(nsql_settings::json::dump)
                                .unwrap_or_default(),
                        });
                    }
                }
            }
        }
        "user" => {
            if let Some(Json::Arr(blocks)) = jget(&v, "message").and_then(|m| jget(m, "content")) {
                for b in blocks {
                    if jstr(b, "type") == "tool_result" {
                        let content = match jget(b, "content") {
                            Some(Json::Str(s)) => s.clone(),
                            Some(Json::Arr(a)) => a
                                .iter()
                                .map(|c| jstr(c, "text"))
                                .filter(|t| !t.is_empty())
                                .collect::<Vec<_>>()
                                .join("\n"),
                            _ => String::new(),
                        };
                        let is_err = matches!(jget(b, "is_error"), Some(Json::Bool(true)));
                        out.push(AiEvent::ToolResult {
                            id: jstr(b, "tool_use_id"),
                            name: String::new(),
                            output: content,
                            ok: !is_err,
                        });
                    }
                }
            }
        }
        "result" => {
            let ms = match jget(&v, "duration_ms") {
                Some(Json::Num(n)) => *n as u64,
                _ => 0,
            };
            if let Some(u) = jget(&v, "usage") {
                let mut usage = usage_of(u);
                if let Some(Json::Num(c)) = jget(&v, "total_cost_usd") {
                    usage.cost_usd = *c;
                }
                // result의 usage는 턴 합계라 델타가 아니다 — 호출자가 "합계로 바꾸기"로 다룬다(Done 앞에 Usage 하나).
                out.push(AiEvent::Usage(usage));
            }
            let sub = jstr(&v, "subtype");
            if sub.starts_with("error") || matches!(jget(&v, "is_error"), Some(Json::Bool(true))) {
                out.push(AiEvent::Error(jstr(&v, "result")));
            }
            out.push(AiEvent::Done {
                stop: if sub.is_empty() { "end".into() } else { sub },
                ms,
            });
        }
        _ => {}
    }
    out
}

pub(crate) fn usage_of(u: &Json) -> Usage {
    let n = |k: &str| match jget(u, k) {
        Some(Json::Num(n)) => *n as u64,
        _ => 0,
    };
    Usage {
        input: n("input_tokens"),
        output: n("output_tokens"),
        cache_read: n("cache_read_input_tokens"),
        cache_write: n("cache_creation_input_tokens"),
        cost_usd: 0.0,
    }
}

/// base64(표준 · 패딩) — 외부 crate 0.
pub(crate) fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_init_delta_tool_result() {
        let init = r#"{"type":"system","subtype":"init","session_id":"s1","model":"claude-opus-5-5","tools":["Read"],"mcp_servers":[{"name":"nexa","status":"connected"}]}"#;
        let ev = parse_line(init);
        assert!(
            matches!(&ev[0], AiEvent::Started { cli_session: Some(s), note } if s == "s1" && note.contains("mcp=[nexa:connected]"))
        );
        let delta = r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Hi"}}}"#;
        assert!(matches!(&parse_line(delta)[0], AiEvent::TextDelta(t) if t == "Hi"));
        let tool = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"mcp__nexa-sql__run_query","input":{"sql":"select 1"}}]}}"#;
        assert!(
            matches!(&parse_line(tool)[0], AiEvent::ToolCall { id, name, input } if id == "t1" && name.ends_with("run_query") && input.contains("select 1"))
        );
        let res = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"1 row","is_error":false}]}}"#;
        assert!(
            matches!(&parse_line(res)[0], AiEvent::ToolResult { id, ok: true, output, .. } if id == "t1" && output == "1 row")
        );
        let done = r#"{"type":"result","subtype":"success","duration_ms":1234,"total_cost_usd":0.01,"usage":{"input_tokens":10,"output_tokens":5,"cache_read_input_tokens":3},"result":"ok"}"#;
        let ev = parse_line(done);
        assert!(
            matches!(&ev[0], AiEvent::Usage(u) if u.input == 10 && u.cache_read == 3 && (u.cost_usd - 0.01).abs() < 1e-9)
        );
        assert!(matches!(&ev[1], AiEvent::Done { stop, ms: 1234 } if stop == "success"));
        assert!(parse_line("garbage").is_empty());
    }

    #[test]
    fn args_and_turn_line() {
        let a = args(
            "claude-opus-5-5",
            "high",
            "default",
            Some("{}"),
            Some("s1"),
            true,
            "You help with SQL",
        );
        let s = a.join(" ");
        assert!(s.contains("-p --output-format stream-json --input-format stream-json"));
        // 내장 파일 도구 · 셸은 늘 막는다(MCP 설정이 없어도) · 목록은 인자 하나.
        assert!(
            s.contains("--disallowedTools Read,Write,Edit,MultiEdit,NotebookEdit,Glob,Grep,Bash")
        );
        let bare_min = args("m", "", "default", None, None, false, "");
        let at = bare_min
            .iter()
            .position(|x| x == "--disallowedTools")
            .expect("deny flag");
        assert_eq!(bare_min[at + 1], DENIED_BUILTIN_TOOLS);
        assert!(!DENIED_BUILTIN_TOOLS.contains(' ') && !DENIED_BUILTIN_TOOLS.contains("mcp__"));
        assert!(
            s.contains("--bare")
                && s.contains("--resume s1")
                && s.contains("--permission-prompt-tool mcp__nexa-sql__approve")
        );
        let line = user_turn_line("hello", &[("image/png".into(), vec![1, 2, 3])]);
        assert!(
            line.contains("\"type\":\"user\"")
                && line.contains("\"image\"")
                && line.contains("AQID")
        );
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
    }

    /// 턴 도중 넣는 줄(11-15 실측): 보통 턴 줄 + `uuid` · `command_lifecycle`은 `started`만 사건이 된다.
    #[test]
    fn steer_line_carries_uuid_and_lifecycle_started_is_an_event() {
        let line = steer_line(
            "also say \"BANANA\"",
            "11111111-2222-4333-8444-555555555555",
        );
        let v = nsql_settings::json::parse(&line).expect("json");
        assert_eq!(jstr(&v, "type"), "user");
        assert_eq!(jstr(&v, "uuid"), "11111111-2222-4333-8444-555555555555");
        assert!(line.contains("BANANA"), "{line}");
        let lc = |state: &str| {
            parse_line(&format!(
                r#"{{"type":"command_lifecycle","command_uuid":"k1","state":"{state}","uuid":"x","session_id":"s"}}"#
            ))
        };
        assert!(lc("queued").is_empty());
        assert!(lc("completed").is_empty());
        match lc("started").as_slice() {
            [AiEvent::SteerState { key, started: true }] => assert_eq!(key, "k1"),
            other => panic!("{other:?}"),
        }
    }
}
