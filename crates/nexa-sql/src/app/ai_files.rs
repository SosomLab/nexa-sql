//! App — AI 파일 도구(사용자 12-06 · 순수 부분 = `ai/files.rs`): `read_file` · `write_file` · `edit_file`을 **탭 · 포커스를
//! 건드리지 않고** 디스크에서 처리하고, 만들거나 고친 파일을 대화에 링크 줄(`Kind::File`)로 남긴다.
//!
//! - 설정 `ai.edit_in_tabs`(기본 끔): 끔 = 여기의 백그라운드 I/O · SQL이 아닌 파일은 AI가 탭으로 열거나 탭에서 고치지 못한다 ·
//!   켬 = 종전처럼 `open_file` + `edit_editor`로 탭에서 고친다(쓰기 파일 도구는 거절).
//! - 기준 폴더(모드별): 프로젝트 = 프로젝트 파일이 있는 폴더 · 폴더 = 그 폴더 · 파일 = 지금 파일이 실제로 있는 폴더
//!   (저장 안 된 문서뿐이면 없음 = 쓰지 않는다).
//! - 탭 보호: 미저장 변경이 있는 탭의 파일은 덮어쓰지 않는다 · 깨끗한 탭은 외부 변경 감시(`ext_check`)가 사용자 설정
//!   (`file.external_change`)대로 따라가게 한다.

use crate::ai::files as aif;
use crate::ai::{ChatMsg, Kind, ToolReply};
use crate::*;
use nsql_i18n::area::AiFilesMsg;
use nsql_settings::json::Json;
use std::path::{Path, PathBuf};

/// 파일 모드의 기준 폴더 — 지금 탭의 파일(실제로 있는 것) 폴더 · 없으면 기동 때 받은 파일 중 있는 첫 파일의 폴더.
fn file_mode_base(active: Option<&Path>, args: &[PathBuf]) -> Option<PathBuf> {
    active
        .into_iter()
        .chain(args.iter().map(PathBuf::as_path))
        .find(|p| p.is_file())
        .and_then(|p| p.parent().map(Path::to_path_buf))
}

impl App {
    /// "직접 편집 탭에서 수정"(설정 `ai.edit_in_tabs`)이 켜져 있는가.
    pub(crate) fn ai_edit_in_tabs(&self) -> bool {
        self.settings.flag("ai.edit_in_tabs")
    }

    /// 파일 도구의 모드 이름과 기준 폴더.
    pub(crate) fn ai_file_base(&self) -> (&'static str, Option<PathBuf>) {
        match project::WorkMode::of(self.project.path.as_deref(), self.arg_folder.as_deref()) {
            project::WorkMode::Project(p) => ("project", p.parent().map(Path::to_path_buf)),
            project::WorkMode::Folder(d) => ("folder", Some(d)),
            project::WorkMode::File => (
                "file",
                file_mode_base(self.editors.active_path().as_deref(), &self.arg_files),
            ),
        }
    }

    /// 시스템 프롬프트의 파일 작업 절(지금 모드 · 기준 폴더 · 설정).
    pub(crate) fn ai_files_prompt(&self) -> String {
        let (mode, base) = self.ai_file_base();
        let base = base.map(|b| b.display().to_string());
        ai::tools::files_prompt(mode, base.as_deref(), self.ai_edit_in_tabs())
    }

    /// 도구 인자의 경로 → (기준 폴더 · 절대 경로).
    fn ai_file_path(&self, raw: &str) -> Result<(PathBuf, PathBuf), String> {
        let (_, base) = self.ai_file_base();
        let Some(base) = base else {
            return Err("there is no base folder: the active document is not saved to a file. Ask the user to save it, or to open a folder or project, then try again".into());
        };
        let path = aif::resolve(&base, raw)?;
        Ok((base, path))
    }

    /// 탭에서 고치는 도구가 "끔" 상태에서 SQL이 아닌 파일을 건드리려는가 — 그러면 거절 글(파일 도구로 안내).
    /// `open_file`은 인자의 경로 · 편집 도구는 지금 탭의 파일 · `run_command`는 파일을 만들고 여는 명령을 본다.
    pub(crate) fn ai_tab_tool_block(&self, name: &str, arg: &str) -> Option<String> {
        if self.ai_edit_in_tabs() {
            return None;
        }
        let off = "the setting 'Edit files in editor tabs' (ai.edit_in_tabs) is off";
        match name {
            "open_file" => (!aif::is_sql_path(Path::new(arg.trim()))).then(|| {
                format!("{off}: files other than SQL are not opened in tabs. Use read_file to read it and edit_file / write_file to change it - the user opens files from the links in the chat")
            }),
            "edit_editor" | "set_editor_text" => {
                // 채팅 탭이 활성이면 대상은 SQL 편집기(새 탭 포함)라 막지 않는다.
                let p = (!self.ai_view_active())
                    .then(|| self.editors.active_path())
                    .flatten()?;
                (arg != "new_tab" && !aif::is_sql_path(&p)).then(|| {
                    format!("{off}: the active tab is not a SQL file ({}). Change it on disk with edit_file / write_file instead of editing the tab", p.display())
                })
            }
            "run_command" => {
                matches!(arg.trim(), "file.new" | "file.open" | "file.save_as").then(|| {
                    format!("{off}: do not create, open or save files through tabs. Use write_file / edit_file / read_file - they work in the background and the chat shows the user a link")
                })
            }
            _ => None,
        }
    }

    /// 승인 카드의 "무엇을" 한 줄(파일 도구).
    pub(crate) fn ai_file_card(&self, name: &str, raw_path: &str) -> Option<String> {
        let shown = match self.ai_file_path(raw_path) {
            Ok((base, p)) => {
                let rel = aif::rel_text(&base, &p);
                let exists = p.is_file();
                return Some(tf(
                    match (name, exists) {
                        ("write_file", false) => AiFilesMsg::DoFileCreate.msg(),
                        ("write_file", true) => AiFilesMsg::DoFileOverwrite.msg(),
                        ("edit_file", _) => AiFilesMsg::DoFileEdit.msg(),
                        _ => return None,
                    },
                    &[&rel],
                ));
            }
            Err(_) => raw_path.trim().to_string(),
        };
        match name {
            "write_file" => Some(tf(AiFilesMsg::DoFileCreate.msg(), &[&shown])),
            "edit_file" => Some(tf(AiFilesMsg::DoFileEdit.msg(), &[&shown])),
            _ => None,
        }
    }

    /// ★ 승인 카드의 변경 미리보기(파일 도구 · 12-07): 디스크의 지금 글과 쓰려는 글의 전후 줄 — 편집기 도구의 미리보기와 같은 꼴
    /// (`ai.diff_context` 줄 문맥 · 0 = 끔). 새 파일은 전부가 더해지는 줄이다. 읽을 수 없으면 None(실행 때 오류로 알린다).
    pub(crate) fn ai_file_preview(&self, tool: &str, input: &str, ctx: usize) -> Option<String> {
        let v = nsql_settings::json::parse(input).ok()?;
        let g = |k: &str| ai::jstr(&v, k);
        let (_, path) = self.ai_file_path(&g("path")).ok()?;
        let cur = if path.is_file() {
            let bytes = std::fs::read(&path).ok()?;
            if bytes.len() as u64 > aif::FILE_MAX {
                return None;
            }
            aif::decode(&bytes).ok()?.0.replace("\r\n", "\n")
        } else {
            String::new()
        };
        let new = match tool {
            "write_file" => g("text").replace("\r\n", "\n"),
            "edit_file" => {
                let all = !matches!(g("replace_all").as_str(), "false" | "0" | "");
                aif::plan_edit(&cur, &g("old_text"), &g("new_text"), all)
                    .ok()?
                    .0
            }
            _ => return None,
        };
        let head = self.ai_file_card(tool, &g("path"))?;
        let body = ai::diff::preview(&cur, &new, ctx, 80);
        if body.is_empty() {
            return Some(format!("{head}\n{}", t(Msg::AiPreviewSame)));
        }
        Some(format!("{head}\n{}", ai::redact(&body)))
    }

    /// 승인 카드 전에 알 수 있는 실패(파일 도구) — 경로 범위 · 설정 · 미저장 탭 · 대상 없음.
    pub(crate) fn ai_file_precheck(&self, name: &str, v: &Json) -> Option<String> {
        let g = |k: &str| ai::jstr(v, k);
        if matches!(name, "write_file" | "edit_file") && self.ai_edit_in_tabs() {
            return Some("the setting 'Edit files in editor tabs' (ai.edit_in_tabs) is on: open the file with open_file and change it in the tab (edit_editor / set_editor_text)".into());
        }
        let (_, path) = match self.ai_file_path(&g("path")) {
            Ok(x) => x,
            Err(e) => return Some(e),
        };
        match name {
            "read_file" | "edit_file" if !path.is_file() => {
                Some(format!("not a file: {} (use list_files)", path.display()))
            }
            "write_file" if path.is_dir() => Some(format!("{} is a folder", path.display())),
            "write_file" | "edit_file" => self.ai_file_tab_dirty(&path),
            _ => None,
        }
    }

    /// 그 파일이 미저장 변경이 있는 탭에 열려 있으면 거절 글(사용자의 편집을 덮어쓰지 않는다).
    fn ai_file_tab_dirty(&self, path: &Path) -> Option<String> {
        let i = self.editors.path_tab(path)?;
        self.editors.is_dirty(i).then(|| {
            format!("{} is open in an editor tab with unsaved changes - it was not changed. Ask the user to save or discard those changes first", path.display())
        })
    }

    /// 파일 도구 실행(`ai_exec_tool`에서 부른다) — 탭 · 포커스 · 활성 문서는 그대로다.
    pub(crate) fn ai_file_tool(&mut self, name: &str, v: &Json) -> ToolReply {
        let g = |k: &str| ai::jstr(v, k);
        let gi = |k: &str| match ai::jget(v, k) {
            Some(Json::Num(n)) => (*n).max(0.0) as usize,
            Some(Json::Str(s)) => s.trim().parse().unwrap_or(0),
            _ => 0,
        };
        let r = match name {
            "read_file" => self.ai_file_read(&g("path"), gi("from_line"), gi("to_line")),
            "write_file" => self.ai_file_write(&g("path"), &g("text")),
            "edit_file" => {
                let all = matches!(
                    ai::jget(v, "replace_all"),
                    Some(Json::Bool(true)) | Some(Json::Str(_))
                ) && !matches!(g("replace_all").as_str(), "false" | "0" | "");
                self.ai_file_edit(&g("path"), &g("old_text"), &g("new_text"), all)
            }
            _ => Err(format!("unknown file tool {name}")),
        };
        match r {
            Ok(output) => ToolReply { output, ok: true },
            Err(output) => ToolReply { output, ok: false },
        }
    }

    fn ai_file_read(&self, raw: &str, from: usize, to: usize) -> Result<String, String> {
        let (base, path) = self.ai_file_path(raw)?;
        let meta = std::fs::metadata(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        if !meta.is_file() {
            return Err(format!("not a file: {}", path.display()));
        }
        if meta.len() > aif::FILE_MAX {
            return Err(format!(
                "{} is {} bytes (limit {}) - too large for read_file; use search_files to find the part you need",
                path.display(),
                meta.len(),
                aif::FILE_MAX
            ));
        }
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let (text, _) = aif::decode(&bytes)?;
        let text = text.replace("\r\n", "\n");
        let (body, total) = aif::slice_lines(&text, from, to)?;
        let note = if self
            .editors
            .path_tab(&path)
            .is_some_and(|i| self.editors.is_dirty(i))
        {
            " · open in a tab with unsaved changes (this is the saved copy on disk)"
        } else {
            ""
        };
        Ok(format!(
            "{} · {total} line(s){note}\n{body}",
            aif::rel_text(&base, &path)
        ))
    }

    fn ai_file_write(&mut self, raw: &str, text: &str) -> Result<String, String> {
        if self.ai_edit_in_tabs() {
            return Err("ai.edit_in_tabs is on: use open_file and edit the tab".into());
        }
        let (base, path) = self.ai_file_path(raw)?;
        if text.len() > aif::WRITE_MAX {
            return Err(format!(
                "text is {} bytes (limit {}) - split it into several files",
                text.len(),
                aif::WRITE_MAX
            ));
        }
        if path.is_dir() {
            return Err(format!("{} is a folder", path.display()));
        }
        if let Some(e) = self.ai_file_tab_dirty(&path) {
            return Err(e);
        }
        // 있던 파일이면 그 줄 끝 · BOM을 따른다(글이 아니던 파일은 덮어쓰지 않는다).
        let existed = path.is_file();
        let (crlf, bom) = if existed {
            let old = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let (old_text, bom) = aif::decode(&old)
                .map_err(|e| format!("{}: {e} - it was not overwritten", path.display()))?;
            (old_text.contains("\r\n"), bom)
        } else {
            (false, false)
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        std::fs::write(&path, aif::encode(text, crlf, bom))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let rel = aif::rel_text(&base, &path);
        self.ai_file_changed(&path, &rel, !existed);
        Ok(format!(
            "{} {rel} ({} line(s)) - the chat shows the user a link to it",
            if existed { "replaced" } else { "created" },
            text.split('\n').count()
        ))
    }

    fn ai_file_edit(
        &mut self,
        raw: &str,
        old: &str,
        new: &str,
        all: bool,
    ) -> Result<String, String> {
        if self.ai_edit_in_tabs() {
            return Err("ai.edit_in_tabs is on: use open_file and edit the tab".into());
        }
        let (base, path) = self.ai_file_path(raw)?;
        if !path.is_file() {
            return Err(format!(
                "not a file: {} (use write_file to create it)",
                path.display()
            ));
        }
        if let Some(e) = self.ai_file_tab_dirty(&path) {
            return Err(e);
        }
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        if bytes.len() as u64 > aif::FILE_MAX {
            return Err(format!("{} is too large for edit_file", path.display()));
        }
        let (text, bom) = aif::decode(&bytes)?;
        let crlf = text.contains("\r\n");
        let (next, n) = aif::plan_edit(&text, old, new, all)?;
        std::fs::write(&path, aif::encode(&next, crlf, bom))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let rel = aif::rel_text(&base, &path);
        self.ai_file_changed(&path, &rel, false);
        Ok(format!(
            "changed {rel} ({n} place(s)) - the chat shows the user a link to it"
        ))
    }

    /// 쓰기 뒤 처리: 대화에 링크 줄 하나(같은 턴에 같은 파일이면 다시 넣지 않는다) · 그 파일이 열려 있는 깨끗한 탭은
    /// 외부 변경 감시가 따라가게 한 번 깨운다.
    fn ai_file_changed(&mut self, path: &Path, rel: &str, created: bool) {
        let abs = path.display().to_string();
        let dup = self.ai_run_mut().is_some_and(|s| {
            s.messages
                .iter()
                .rev()
                .take_while(|m| m.kind != Kind::User)
                .any(|m| matches!(m.kind, Kind::File { .. }) && m.text == abs)
        });
        if !dup {
            let mut m = ChatMsg::new(Kind::File { created }, abs);
            m.attachments = vec![rel.to_string()];
            self.ai_push(m);
        }
        if self.editors.path_tab(path).is_some() {
            self.ext_check(true);
        }
        self.redraw();
    }

    /// 대화의 파일 링크를 눌렀다 → 편집 탭으로 연다(이미 열려 있으면 그 탭으로).
    pub(crate) fn ai_open_file_link(&mut self, path: &str) {
        let p = PathBuf::from(path);
        if !p.is_file() {
            self.sess.status = tf(AiFilesMsg::FileMissing.msg(), &[path]);
            self.redraw();
            return;
        }
        self.project_open_req(crate::project_panel::OpenReq {
            path: p,
            permanent: true,
        });
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn file_mode_base_uses_the_folder_of_an_existing_file() {
        let d = std::env::temp_dir().join(format!("nsql-aibase-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub")).unwrap();
        let real = d.join("sub").join("q.sql");
        std::fs::write(&real, "select 1").unwrap();
        let ghost = d.join("nope.sql");
        // 지금 탭의 파일이 있으면 그 폴더.
        assert_eq!(file_mode_base(Some(&real), &[]), Some(d.join("sub")));
        // 지금 탭이 없는 파일(지워졌거나 저장 전)이면 기동 인자 중 실제로 있는 첫 파일.
        assert_eq!(
            file_mode_base(Some(&ghost), &[ghost.clone(), real]),
            Some(d.join("sub"))
        );
        // 아무것도 없으면 기준 폴더 없음(= 쓰지 않는다).
        assert_eq!(file_mode_base(None, &[ghost]), None);
        let _ = std::fs::remove_dir_all(&d);
    }
}
