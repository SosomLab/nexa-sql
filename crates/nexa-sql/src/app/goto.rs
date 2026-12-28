//! App — Goto Anything(Ctrl+P · 사용자 10-07 "VS Code식 접두 · 열린 파일 → 최근 → 프로젝트 폴더 퍼지 · `이름:줄`").
//!
//! 팔레트 부품(`palette.rs`)이 접두를 풀고(`parse_goto`), 여기는 **원천**을 준다 — 파일 목록(열린 탭 · 최근 파일 · 프로젝트
//! 폴더 파일 = `parwalk` 병렬 열거 · 캐시 60초) · 명령 목록(`palette_commands`) · 현재 파일 심볼(`goto_symbol_items`) ·
//! 현재 파일 줄(`%` 빠른 검색) · 도움말(`?`). 선택 처리 = `goto_pick`(`file.path:` · `help:` · `#L줄` 꼬리).

use crate::*;
use std::sync::atomic::Ordering;

/// `%` 빠른 검색이 보는 최대 줄 수(큰 파일 모드는 아예 비움).
const GOTO_DOC_LINES_MAX: usize = 50_000;
/// `#` 심볼 목록 상한(열린 탭 전부의 합 · 넘으면 뒤 탭은 빠진다).
const GOTO_WSYMS_MAX: usize = 50_000;

/// 제외 폴더 설정 키.
pub(crate) const EXCLUDE_KEY: &str = "project.exclude";
/// "제외 없음"을 뜻하는 설정값(빈 값은 기본 목록이라 따로 둔다 · 편집 창에서 전부 지우면 이 값).
pub(crate) const EXCLUDE_NONE: &str = "-";

/// 설정값 → 제외 폴더 이름 목록(쉼표 · 다듬기 · 빈 값 = 기본 목록 · `-` = 없음) — 열거·편집 창이 같은 풀이를 쓴다.
pub(crate) fn exclude_names(value: &str) -> Vec<String> {
    let v = value.trim();
    if v == EXCLUDE_NONE {
        return Vec::new();
    }
    let src = if v.is_empty() {
        nsql_settings::default_of(EXCLUDE_KEY).unwrap_or("")
    } else {
        v
    };
    src.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != EXCLUDE_NONE)
        .map(str::to_string)
        .collect()
}

/// 편집 창 어댑터(자유 항목 · 사용자 10-07): 블록 = 이름 · 저장 = 쉼표 목록(기본과 같으면 빈 값 · 비면 `-`).
pub(crate) fn exclude_blocks(value: &str) -> Vec<nexa_ctl::order::OrderBlock> {
    exclude_names(value)
        .into_iter()
        .map(|n| (n, true, Vec::new()))
        .collect()
}

pub(crate) fn exclude_setting(blocks: &[nexa_ctl::order::OrderBlock]) -> String {
    let names: Vec<&str> = blocks.iter().map(|b| b.0.as_str()).collect();
    if names.is_empty() {
        return EXCLUDE_NONE.to_string();
    }
    let joined = names.join(",");
    let default = exclude_names("");
    if names == default.iter().map(String::as_str).collect::<Vec<_>>() {
        String::new()
    } else {
        joined
    }
}

fn exclude_label(_block: &str, _item: Option<&str>) -> Msg {
    // 자유 항목 모드는 이름을 그대로 그린다 — 라벨 fn은 형식상.
    Msg::LblProjectExclude
}

pub(crate) fn exclude_spec() -> crate::order_win::OrderSpec {
    crate::order_win::OrderSpec {
        key: EXCLUDE_KEY,
        title: Msg::WinProjectExclude,
        blocks: exclude_blocks,
        to_setting: exclude_setting,
        label: exclude_label,
        locked: &[],
        child_move: false,
        free: true,
    }
}

/// `?` 도움말 항목 — (id = `help:<접두>` · 라벨) · Enter = 그 접두를 입력란에.
pub(crate) fn goto_help_items() -> Vec<(String, String)> {
    // 비례폭 글꼴이라 열 맞춤 대신 `예시  -  설명` · 예시는 SQL 맥락(협업 V1 bin34 관찰).
    let row = |prefix: &str, m: Msg| (format!("help:{prefix}"), format!("{prefix}  -  {}", t(m)));
    // 설명 줄(접두 아님 · Enter = 아무 일 없음 · id `info:`).
    let info = |k: &str, m: Msg| (format!("info:{k}"), format!("·  {}", t(m)));
    vec![
        row("emp", Msg::PalHelpFile),
        row("sql/emp", Msg::PalHelpPath),
        row("emp.sql:12", Msg::PalHelpFileLine),
        row(">", Msg::PalHelpCmd),
        row(":12", Msg::PalHelpLine),
        row("@select", Msg::PalHelpSym),
        row("@:", Msg::PalHelpSymKind),
        row("#emp", Msg::PalHelpWorkspaceSym),
        row("%where", Msg::PalHelpQuick),
        row("?", Msg::PalHelpHelp),
        // ★ 검색 방식 상세(사용자 10-07 "사용 가능한 모든 방식/기호").
        info("fuzzy", Msg::PalHelpFuzzy),
        info("words", Msg::PalHelpWords),
        info("rank", Msg::PalHelpRank),
        info("scope", Msg::PalHelpScope),
        info("limit", Msg::PalHelpLimit),
        info("keys", Msg::PalHelpKeys),
    ]
}

impl App {
    /// Ctrl+P — 원천을 모아 팔레트를 Goto 모드로 연다 · 프로젝트 폴더 파일은 캐시(없거나 묵으면 뒤에서 열거해 도착하는 대로 보탬).
    pub(crate) fn open_goto_anything(&mut self, prefill: &str) {
        // 계측(`NSQL_TRACE_PALETTE=1`): 여는 순간의 단계별 µs 한 줄.
        let trace = crate::palette::trace_palette();
        let t0 = Instant::now();
        let mut marks: Vec<(&str, u128)> = Vec::new();
        let mut mark = |what: &'static str| {
            if trace {
                marks.push((what, t0.elapsed().as_micros()));
            }
        };
        self.goto_refresh_files();
        mark("refresh");
        // ★ T-559: 열거가 끝난 목록이면 프로젝트 파일은 준비해 둔 공유 목록을 쓴다 → 여기서는 머리(열린 탭 · 최근)만 만든다.
        let shared = self.goto_shared_ok();
        let files = if shared {
            self.goto_fixed_items().0
        } else {
            self.goto_file_items()
        };
        mark("files");
        self.goto_sent = self.goto_files.len();
        self.goto_last_push = Instant::now();
        let cmds = self.palette_commands();
        mark("cmds");
        // ★ `@` 심볼은 그 모드에 들어갈 때 채운다(T-559 b · 큰 문서의 아웃라인 첫 계산 ≈250 ms가 여는 순간을 잡지 않게 · `goto_syms_pump`).
        let syms: Vec<(String, String)> = Vec::new();
        mark("syms");
        // ★ `%` 빠른 검색의 문서 줄은 그 모드에 들어갈 때 채운다(지연 로딩 · `goto_lines_pump`).
        let lines: Vec<String> = Vec::new();
        mark("lines");
        let n = (files.len(), cmds.len(), syms.len(), lines.len());
        self.palette
            .open_goto(files, cmds, syms, lines, goto_help_items(), prefill);
        self.palette.defer_doc_lines();
        self.palette.defer_syms();
        if shared {
            self.goto_files_to_palette();
        }
        mark("open");
        if trace {
            let line: Vec<String> = marks.iter().map(|(k, v)| format!("{k} {v}")).collect();
            eprintln!(
                "[palette] open files={} cmds={} syms={} lines={} · {} (us cumulative)",
                n.0,
                n.1,
                n.2,
                n.3,
                line.join(" · ")
            );
        }
        self.palette.set_scanning(self.goto_walk.is_some());
        self.palette.set_files_note(&self.goto_files_note());
        self.ime_refresh();
        self.redraw();
    }

    /// 파일 항목 = ① 열린 탭(`tab:<id>` · ✓ 활성 · `*` 미저장) ② 최근 파일(`file.recent:<i>`) ③ 프로젝트 폴더 파일(`file.path:<i>` ·
    /// 라벨 = 이름 · 폴더 기준 상대 경로) — 순위 가산은 팔레트가 id 접두로 준다.
    fn goto_file_items(&self) -> Vec<(String, String)> {
        let (mut cmds, seen) = self.goto_fixed_items();
        cmds.extend(self.goto_project_items(0, &seen));
        cmds
    }

    /// 준비해 둔 공유 목록을 쓸 수 있는가(T-559): 설정이 켜져 있고 열거 중이 아니다(열거 중에는 목록이 자라므로 종전 길 = 덧붙이기).
    fn goto_shared_ok(&self) -> bool {
        self.goto_walk.is_none() && self.settings.int("project.goto_cache_secs") > 0
    }

    /// ★ 팔레트의 파일 목록을 지금 상태로(T-559) — 공유할 수 있으면 머리 + 공유 꼬리 + 감춤 번호, 아니면 통째로(종전).
    fn goto_files_to_palette(&mut self) {
        if !self.goto_shared_ok() {
            let files = self.goto_file_items();
            self.palette.set_files(files);
            return;
        }
        let (fixed, seen) = self.goto_fixed_items();
        let tail = self.goto_proj_src();
        // 머리와 겹치는 프로젝트 파일은 감춘다(같은 파일은 한 번만). 판정 = 종전과 같은 **경로 비교**(`PathBuf` 같음 — 글자 그대로는
        //   다를 수 있다: 폴더 감시가 다시 읽은 경로의 표기 · V1 goto-files c4) · 파일 이름이 같은 후보만 비교해 파일 수만큼의
        //   경로 해시를 피한다(겹칠 수 있는 것은 열린 탭 · 최근 몇 개뿐).
        let hidden: Vec<u32> = if seen.is_empty() {
            Vec::new()
        } else {
            let names: std::collections::HashSet<&std::ffi::OsStr> =
                seen.iter().filter_map(|p| p.file_name()).collect();
            self.goto_files
                .iter()
                .enumerate()
                .filter(|(_, p)| {
                    p.file_name().is_some_and(|n| names.contains(n)) && seen.contains(*p)
                })
                .filter_map(|(i, _)| u32::try_from(i).ok())
                .collect()
        };
        self.palette.set_files_shared(fixed, tail, hidden);
    }

    /// 팔레트용 프로젝트 파일 목록(전 파일 · 번호 = `goto_files` 위치) — 세대와 길이가 같으면 준비해 둔 것을 그대로.
    fn goto_proj_src(&mut self) -> std::rc::Rc<crate::palette::Src> {
        let key = (self.goto_gen, self.goto_files.len());
        if let Some((g, n, src, used)) = self.goto_proj_cache.as_mut() {
            if (*g, *n) == key {
                *used = Instant::now();
                return src.clone();
            }
        }
        let items = self.goto_project_items(0, &std::collections::HashSet::new());
        let src = std::rc::Rc::new(crate::palette::Src::from_items(items, false));
        self.goto_proj_cache = Some((key.0, key.1, src.clone(), Instant::now()));
        src
    }

    /// 준비해 둔 목록을 놓는다(틱 · 평소 = 비교 하나): 설정이 꺼졌거나, 팔레트가 닫힌 채 `project.goto_cache_secs`가 지났다.
    pub(crate) fn goto_proj_cache_pump(&mut self) {
        let Some((_, _, _, used)) = self.goto_proj_cache.as_ref() else {
            return;
        };
        let secs = self.settings.int("project.goto_cache_secs").max(0) as u64;
        if secs == 0 || (!self.palette.is_open() && used.elapsed().as_secs() >= secs) {
            self.goto_proj_cache = None;
        }
    }

    /// 열린 탭·최근 파일 항목 + 그 경로 집합(프로젝트 파일 중복 제거용).
    fn goto_fixed_items(&self) -> (Vec<(String, String)>, std::collections::HashSet<PathBuf>) {
        let mut cmds: Vec<(String, String)> = Vec::new();
        // 같은 파일은 한 번만(열린 탭 > 최근 > 프로젝트 · 협업 V1 bin33 ① "열린 탭이 최근에 한 번 더").
        let mut seen: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
        for (id, title, path, dirty, active) in self.editors.tab_entries() {
            if let Some(p) = &path {
                seen.insert(p.clone());
            }
            let mark = if dirty { "*" } else { "" };
            let where_ = path
                .as_deref()
                .map(nexa_fs::path::display)
                .unwrap_or_else(|| t(Msg::PalUntitled).to_string());
            let act = if active { "✓ " } else { "" };
            // ★ 접속 표시(T-96): 그 탭이 쓰는 세션이 접속 중이면 이름(프로필 · 없으면 접속 설명)을 끝에 — 공유 세션이면 여러 탭에
            //   같은 이름이 보인다(전용 세션 · 개별 모드에서 갈린다) · 미접속 탭은 표시 없음.
            let conn = self
                .sess_by_id(self.sess_id_for_tab(id))
                .filter(|s| s.connected && !s.closing)
                .map(|s| {
                    if s.profile.is_empty() {
                        s.desc.as_str()
                    } else {
                        s.profile.as_str()
                    }
                });
            cmds.push((
                format!("tab:{id}"),
                goto_tab_label(act, &title, mark, &where_, conn),
            ));
        }
        for (i, p) in self.recent_files().iter().enumerate() {
            if !seen.insert(p.clone()) {
                continue;
            }
            let name = p
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            // 라벨 = `최근 파일: 이름  —  폴더`(협업 V1 bin33 ② = 이름이 두 번 보임).
            // `display`는 프로젝트 폴더 기준 상대 — 폴더 루트 자체면 빈 글이 되므로 그때는 절대 경로(협업 V1 bin34).
            let dir = p
                .parent()
                .map(|d| {
                    let s = nexa_fs::path::display(d);
                    if s.is_empty() {
                        d.to_string_lossy().into_owned()
                    } else {
                        s
                    }
                })
                .unwrap_or_default();
            cmds.push((
                format!("file.recent:{i}"),
                format!("{}: {name}  -  {dir}", t(Msg::LblFileRecent)),
            ));
        }
        (cmds, seen)
    }

    /// 프로젝트 폴더 파일 항목 — `from`번째부터(열거가 도착하는 대로 **새 것만** 라벨을 만든다 · 재생성 0 · 사용자 10-07 "멈춤").
    fn goto_project_items(
        &self,
        from: usize,
        seen: &std::collections::HashSet<PathBuf>,
    ) -> Vec<(String, String)> {
        let roots = &self.goto_files_key;
        let n = self.goto_files.len().saturating_sub(from);
        let mut cmds: Vec<(String, String)> = Vec::with_capacity(n);
        // ★ 빠른 길(12-05 — 열 때마다 파일 수만 개의 라벨을 만든다): 폴더 · 경로가 UTF-8이면 글자 비교로 상대 경로를 자르고 라벨을
        //   한 번에 조립한다(경로 구성 요소 순회 · 중간 `String` 여럿 없음). 꼴은 느린 길과 같다(시험 `project_labels_fast_equals_slow`).
        let root_strs: Vec<Option<(&str, &str)>> = roots
            .iter()
            .map(|r| {
                let s = r.to_str()?;
                let leaf = r.file_name()?.to_str()?;
                Some((s.trim_end_matches(['/', '\\']), leaf))
            })
            .collect();
        let multi = roots.len() > 1;
        let check_seen = !seen.is_empty();
        for (i, p) in self.goto_files.iter().enumerate().skip(from) {
            if check_seen && seen.contains(p) {
                continue;
            }
            let label = p
                .to_str()
                .and_then(|ps| fast_project_label(ps, &root_strs, multi))
                .unwrap_or_else(|| slow_project_label(p, roots));
            cmds.push((format!("file.path:{i}"), label));
        }
        cmds
    }

    /// 프로젝트 폴더 파일 캐시 — 폴더 목록이 바뀌었거나 60초가 지났으면 `parwalk`로 다시 열거(백그라운드 · 도착은 `goto_walk_tick`).
    pub(crate) fn goto_refresh_files(&mut self) {
        let folders = self.project.folders.clone();
        if folders.is_empty() {
            self.goto_files.clear();
            self.goto_lower.clear();
            self.goto_files_key.clear();
            self.goto_gen = self.goto_gen.wrapping_add(1);
            self.goto_files_at = None;
            self.goto_walk = None;
            return;
        }
        // ★ 왜 다시 읽는가(사용자 10-07 "실제 변경이 있을 때만 · 이유를 플래시로"): 폴더 구성 변경 → 무효화(이유는 무효화한 쪽이 적음 ·
        //   없으면 첫 읽기) → TTL(**폴더 감시가 없을 때만** · 감시가 켜져 있으면 사건이 원천이라 주기로는 안 돈다).
        let ttl = self.settings.int("project.index_ttl_secs").max(0) as u64;
        let reason: Option<String> = if self.goto_files_key != folders {
            Some(t(Msg::ProjReidxReasonFolders).to_string())
        } else if self.goto_files_at.is_none() {
            Some(
                self.goto_reidx_reason
                    .take()
                    .unwrap_or_else(|| t(Msg::ProjReidxReasonFirst).to_string()),
            )
        } else if self.dir_watch.is_none()
            && self
                .goto_files_at
                .is_some_and(|t0| ttl == 0 || t0.elapsed().as_secs() >= ttl)
        {
            Some(tf(Msg::ProjReidxReasonTtl, &[&ttl.to_string()]))
        } else {
            None
        };
        let Some(reason) = reason else {
            return;
        };
        if self.goto_walk.is_some() {
            return;
        }
        self.goto_reidx_reason = None;
        // 재열거 알림 = 패널이 보이면 늘(종전 = 필터 글이 있을 때만 → 필터가 비면 안 보였다 · 사용자 10-07).
        if self.project_panel.is_visible() {
            let hold = self.settings.int("ui.flash_hold_ms").clamp(0, 30_000) as u64;
            let fade = self.settings.int("ui.flash_ms").clamp(200, 30_000) as u64;
            self.project_panel
                .flash(tf(Msg::ProjReidx, &[&reason]), hold, fade);
        }
        // ★ 옛 목록이 있으면 **비우지 않고** 새 버퍼에 모아 끝날 때 교체한다(사용자 10-07 "실제 파일이 있는데 안 나옴" = 재열거 동안
        //   목록이 비던 결함 · 협업 105 ①). 첫 열거(옛 목록 없음)만 도착하는 대로 바로 보탠다.
        self.goto_into_new = !self.goto_files.is_empty();
        self.goto_files_new.clear();
        self.goto_lower_new.clear();
        self.goto_capped = false;
        self.goto_files_key = folders.clone();
        // 라벨은 폴더 구성에 달렸다(상대 경로의 기준) → 준비해 둔 목록은 낡았다.
        self.goto_gen = self.goto_gen.wrapping_add(1);
        let opts = parwalk::ListOpts {
            show_hidden: self.settings.flag("file.show_hidden"),
            show_dot: self.settings.flag("file.show_dot"),
            // 제외 폴더(설정 `project.exclude` · 쉼표 구분 · D-259 기본 `.git,.svn,.hg,node_modules,target,.nsql` · `-` = 없음).
            skip_dirs: exclude_names(self.settings.get(EXCLUDE_KEY).unwrap_or("")),
            // ★ T-290(216차): 루트 최상위 `.gitignore` 간이 해석(설정 `project.gitignore` · 기본 on).
            gitignore: self.settings.flag("project.gitignore"),
        };
        let threads = self.settings.int("project.scan_threads").clamp(0, 16) as usize;
        self.goto_walk = Some(parwalk::spawn(folders, opts, threads));
    }

    /// ★ 폴더 변경 감시 동기화(T-293 · 틱마다 열쇠 비교 하나): 설정 `project.watch` · 프로젝트 폴더 · 제외 이름 · 디바운스가 바뀌면 감시를
    /// 다시 시작(없애거나) — 백엔드가 없는 OS(지금 Linux · Windows·macOS는 nexa-fs 백엔드)는 시작하지 않고 TTL로 폴백(상태줄 안내 1회).
    pub(crate) fn dir_watch_sync(&mut self) {
        let on = self.settings.flag("project.watch");
        let folders = self.project.folders.clone();
        let excl = exclude_names(self.settings.get(EXCLUDE_KEY).unwrap_or(""));
        let debounce = self
            .settings
            .int("project.watch_debounce_ms")
            .clamp(50, 5000) as u64;
        if !on || folders.is_empty() {
            if self.dir_watch.is_some() {
                self.dir_watch = None;
                self.dir_watch_key = (Vec::new(), Vec::new(), 0);
            }
            return;
        }
        let key = (folders, excl, debounce);
        if self.dir_watch.is_some() && key == self.dir_watch_key {
            return;
        }
        self.dir_watch_key = key.clone();
        if !nexa_fs::dirwatch::DirWatch::supported() {
            self.dir_watch = None;
            if !self.dir_watch_told {
                self.dir_watch_told = true;
                self.sess.status = t(Msg::StDirWatchUnsupported).into();
            }
            return;
        }
        self.dir_watch = nexa_fs::dirwatch::DirWatch::spawn(
            &key.0,
            nexa_fs::dirwatch::DirWatchOpts {
                exclude_names: key.1,
                debounce_ms: key.2,
            },
        );
    }

    /// ★ 감시 사건 수거(틱): 바뀐 폴더만 다시 읽어 색인을 **증분** 갱신(그 폴더의 직접 자식 교체) + 프로젝트 트리 새로 고침 ·
    /// 넘침/루트 소실 = 색인 낡음(다음 열기 때 재열거) + 트리 새로 고침 · 돌려주는 값 = 다시 그릴 것.
    pub(crate) fn dir_watch_pump(&mut self) -> bool {
        self.dir_watch_sync();
        let mut events = Vec::new();
        if let Some(w) = &self.dir_watch {
            while let Some(e) = w.try_recv() {
                events.push(e);
                if events.len() > 64 {
                    break;
                }
            }
        }
        if events.is_empty() {
            return false;
        }
        let mut full = false;
        let mut dirs: Vec<PathBuf> = Vec::new();
        for e in events {
            match e {
                nexa_fs::dirwatch::DirEvent::Changed(ds) => dirs.extend(ds),
                nexa_fs::dirwatch::DirEvent::Overflow(_) => full = true,
                nexa_fs::dirwatch::DirEvent::RootGone(r) => {
                    full = true;
                    self.sess.status = tf(Msg::StDirWatchRootGone, &[&r.display().to_string()]);
                }
            }
        }
        // 실제로 바뀐 폴더(색인 증분 ∪ 트리 구조) — 플래시 이름 재료.
        let mut noted: Vec<PathBuf> = Vec::new();
        if full || self.goto_into_new || self.goto_walk.is_some() {
            // 재열거 중이거나 놓친 게 있으면 통째로(이중 버퍼라 목록은 그동안 유지).
            let why = if full {
                t(Msg::ProjReidxReasonOverflow).to_string()
            } else {
                tf(
                    Msg::ProjReidxReasonWatch,
                    &[&dirs
                        .first()
                        .and_then(|d| d.file_name())
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()],
                )
            };
            self.goto_index_invalidate_because(why);
        } else if self.goto_files_at.is_some() {
            // 목록이 **실제로 바뀐** 폴더만(감시는 열기·속성·같은 이름 덮어쓰기에도 사건을 보낸다 — 협업 bin62 ⓐⓑ "변경 없는데 반영 알림").
            for d in &dirs {
                if self.goto_index_update_dir(d) && !noted.contains(d) {
                    noted.push(d.clone());
                }
            }
            if !noted.is_empty() && self.palette.is_open() && self.palette.goto_mode() {
                self.goto_files_to_palette();
                self.goto_sent = self.goto_files.len();
            }
        }
        // 트리는 **구조가 바뀐 폴더가 있을 때만** 다시 만든다(수정만 있는 저장 = 그대로 · 사용자 10-07 "깜빡임").
        if self.project_panel.is_visible() {
            let sh = self.settings.flag("file.show_hidden");
            let sd = self.settings.flag("file.show_dot");
            for d in &dirs {
                if self.project_panel.dir_children_differ(d, sh, sd) && !noted.contains(d) {
                    noted.push(d.clone());
                }
            }
            if full || !noted.is_empty() {
                self.project_panel.refresh();
            }
            // ★ 실제로 바뀐 폴더(색인 ∪ 트리)가 있으면 "폴더 변경 반영: …"(사용자 10-07 "동작과 이유" · 필터 글 유무와 무관 —
            //   종전 = 색인 모드에서만 알려 필터가 비면 트리가 바뀌어도 조용했다).
            if !noted.is_empty() {
                let names: Vec<String> = noted
                    .iter()
                    .filter_map(|d| d.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .take(3)
                    .collect();
                let hold = self.settings.int("ui.flash_hold_ms").clamp(0, 30_000) as u64;
                let fade = self.settings.int("ui.flash_ms").clamp(200, 30_000) as u64;
                self.project_panel.flash(
                    tf(Msg::ProjReidxApplied, &[&names.join(", ")]),
                    hold,
                    fade,
                );
            }
        }
        true
    }

    /// 색인에서 `dir`의 직접 자식 파일을 다시 읽어 교체(T-293 ⑤ · 숨김/점 규칙 = 열거와 같음). 돌려주는 값 = **목록이 바뀌었나**
    /// (같은 파일들이면 거짓 — 수정만 있는 저장·속성 변경은 알리지 않는다 · 협업 bin62 ⓐⓑ).
    fn goto_index_update_dir(&mut self, dir: &Path) -> bool {
        let show_hidden = self.settings.flag("file.show_hidden");
        let show_dot = self.settings.flag("file.show_dot");
        let Ok(entries) = nexa_fs::list_opts(dir, show_hidden, show_dot) else {
            // 폴더가 사라졌다 = 그 아래 전부 제거.
            let keep: Vec<bool> = self
                .goto_files
                .iter()
                .map(|p| !p.starts_with(dir))
                .collect();
            let removed = keep.iter().any(|k| !k);
            self.goto_gen = self.goto_gen.wrapping_add(1);
            let mut k = keep.iter();
            self.goto_files.retain(|_| *k.next().unwrap_or(&true));
            let mut k2 = keep.iter();
            self.goto_lower.retain(|_| *k2.next().unwrap_or(&true));
            return removed;
        };
        let now: std::collections::BTreeSet<&Path> = entries
            .iter()
            .filter(|e| !e.is_dir)
            .map(|e| e.path.as_path())
            .collect();
        let have: std::collections::BTreeSet<&Path> = self
            .goto_files
            .iter()
            .filter(|p| p.parent() == Some(dir))
            .map(PathBuf::as_path)
            .collect();
        if now == have {
            return false;
        }
        let keep: Vec<bool> = self
            .goto_files
            .iter()
            .map(|p| p.parent() != Some(dir))
            .collect();
        self.goto_gen = self.goto_gen.wrapping_add(1);
        let mut k = keep.iter();
        self.goto_files.retain(|_| *k.next().unwrap_or(&true));
        let mut k2 = keep.iter();
        self.goto_lower.retain(|_| *k2.next().unwrap_or(&true));
        for e in entries {
            if !e.is_dir {
                self.goto_lower.push(e.name.to_lowercase());
                self.goto_files.push(e.path);
            }
        }
        true
    }

    /// 파일 색인을 낡음으로(T-299 ① · 사용자 10-07 "색인을 써도 최근 변경이 보여야"): 앱이 아는 변경(새 파일 저장 · 제외 규칙 변경 ·
    /// 폴더 변경) 직후 호출 — 다음 Ctrl+P/필터 열기 때 재열거(이중 버퍼라 옛 목록은 그동안 그대로 보인다).
    /// 이유를 적으며 낡음으로(사용자 10-07 "실제 변경 때만 · 이유를 보여라") — 다음 재열거 시작 때 탐색기 상단 플래시에 보인다.
    /// (이유 없는 무효화는 없앴다 — 모든 호출자가 이유를 적는다.)
    pub(crate) fn goto_index_invalidate_because(&mut self, reason: String) {
        self.goto_reidx_reason = Some(reason);
        self.goto_files_at = None;
    }

    /// 열거 결과 수거(틱) — 파일만 모으고(`project.scan_max` 0 = 무제한) 팔레트가 Goto 모드로 열려 있으면 목록을 바꾼다. 돌려주는 값 = 다시 그릴 것.
    pub(crate) fn goto_walk_tick(&mut self) -> bool {
        let Some((rx, cancel)) = self.goto_walk.as_ref() else {
            return false;
        };
        let max = self.settings.int("project.scan_max").max(0) as usize;
        let mut changed = false;
        let mut done = false;
        let mut capped = false;
        let into_new = self.goto_into_new;
        // ★ 시간 예산으로 수거(틱당 4ms) — 종전 "64메시지"는 틱 빈도에 묶여 큰 트리(target/ 수십만 파일)에서 10초 넘게 "읽는 중"이었다
        //   (협업 V1 bin38 실측 · 디스크가 아니라 수거가 병목).
        let t0 = Instant::now();
        loop {
            if t0.elapsed() >= Duration::from_millis(4) {
                break;
            }
            match rx.try_recv() {
                Ok(parwalk::DirMsg::Dir { entries, .. }) => {
                    if let Ok(es) = entries {
                        // 파일 경로 + 이름 소문자 캐시(프로젝트 탐색기 필터 색인 모드가 할당 0으로 거른다 · 10-07).
                        let (dst, dl) = if into_new {
                            (&mut self.goto_files_new, &mut self.goto_lower_new)
                        } else {
                            (&mut self.goto_files, &mut self.goto_lower)
                        };
                        for e in es {
                            if !e.is_dir {
                                dl.push(e.name.to_lowercase());
                                dst.push(e.path);
                                changed = true;
                                if max > 0 && dst.len() >= max {
                                    capped = true;
                                    break;
                                }
                            }
                        }
                    }
                    if capped {
                        break;
                    }
                }
                Ok(parwalk::DirMsg::Done { .. }) => {
                    done = true;
                    break;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    done = true;
                    break;
                }
            }
        }
        if capped {
            cancel.store(true, Ordering::Relaxed);
            done = true;
            self.goto_capped = true;
        }
        if done {
            // 정렬하지 않는다 — 항목 id가 `file.path:<번호>`(목록 위치)라 순서가 곧 열쇠.
            self.goto_walk = None;
            self.goto_files_at = Some(Instant::now());
            // 혜성 끝 → 완료 플래시(팔레트가 열려 있을 때만 의미).
            self.palette.set_scanning(false);
            if into_new {
                // 재열거 끝 = 새 목록으로 **교체**하고 팔레트 목록을 통째로 다시(인덱스가 바뀌므로 덧붙이기 아님).
                self.goto_files = std::mem::take(&mut self.goto_files_new);
                self.goto_lower = std::mem::take(&mut self.goto_lower_new);
                self.goto_gen = self.goto_gen.wrapping_add(1);
                self.goto_into_new = false;
                self.goto_sent = self.goto_files.len();
                self.goto_last_push = Instant::now();
                if self.palette.is_open() && self.palette.goto_mode() {
                    self.goto_files_to_palette();
                    self.palette.set_files_note(&self.goto_files_note());
                    return true;
                }
                return changed;
            }
        }
        if into_new {
            // 새 버퍼에 모으는 중 — 옛 목록을 그대로 둔다.
            return false;
        }
        // 팔레트가 Goto로 열려 있으면 **새 파일만** 라벨을 만들어 덧붙인다 · 100ms 스로틀(끝났으면 바로 · 사용자 10-07 "멈춤").
        let pending = self.goto_files.len() > self.goto_sent;
        if pending
            && (done || self.goto_last_push.elapsed() >= Duration::from_millis(100))
            && self.palette.is_open()
            && self.palette.goto_mode()
        {
            let (_, seen) = self.goto_fixed_items();
            let items = self.goto_project_items(self.goto_sent, &seen);
            self.goto_sent = self.goto_files.len();
            self.goto_last_push = Instant::now();
            self.palette.append_files(items);
            self.palette.set_files_note(&self.goto_files_note());
            return true;
        }
        changed && done
    }

    /// 파일 목록 안내(팔레트 목록 끝 흐린 줄 · 덤프): 상한에 닿았으면 알린다 — "있는 파일이 안 나오는" 것을 조용히 두지 않는다.
    fn goto_files_note(&self) -> String {
        if self.goto_capped {
            tf(
                Msg::PalFilesCapped,
                &[&self.goto_files.len().to_string(), "project.scan_max"],
            )
        } else if self.goto_walk.is_some() {
            tf(Msg::PalFilesScanning, &[&self.goto_files.len().to_string()])
        } else {
            String::new()
        }
    }

    /// 현재 탭의 심볼(팔레트 항목 · `wsym:<탭 id>:<byte>` · 부적합·큰 파일 = 빈 목록) — Goto Symbol · Goto Anything `@` 공용.
    pub(crate) fn goto_symbol_items(&mut self) -> Vec<(String, String)> {
        let i = self.editors.active();
        if self.intel_unsuitable(i, false).is_some() {
            return Vec::new();
        }
        let tab = self.editors.tab_id(i);
        let rev = self.editors.cur().rev();
        let dialect = Some(self.sess.dialect);
        // ★ 문서 글은 아웃라인 캐시가 묵었을 때만 읽는다(12-05 — 종전 = 열 때마다 문서 통째 복사 + 아웃라인 복제).
        let editors = &self.editors;
        let ol = self
            .intel
            .outline_for(tab, rev, &|| editors.cur().text(), dialect);
        // ★ 아웃라인 패널과 같은 종류 토글(T-422 · `outline.show_*`) — 문장은 켰을 때만 · 숨은 조상은 건너뛴 유효 깊이로 들여쓴다.
        let cfg = self.outline_panel.cfg();
        crate::outline_panel::visible_tree(&cfg, ol)
            .into_iter()
            .map(|v| {
                let s = &ol.symbols[v.idx];
                let indent = "  ".repeat(v.depth as usize);
                // 종류 라벨 + 부가(타입·값) — 부가가 종류와 같으면 한 번만(V1 10-25 결함 ② "cte · cte").
                let detail = if s.detail.is_empty() || s.detail == s.kind.label() {
                    s.kind.label().to_string()
                } else {
                    format!("{} · {}", s.kind.label(), s.detail)
                };
                (
                    // ★ 탭 id를 함께(`wsym:` = `#` 모드와 같은 길 · T-579): 목록이 뜬 채 탭을 바꾼 뒤 고르면 종전엔
                    //   **다른 탭의 본문**에 이 바이트 자리를 썼다 → 목록을 만든 탭으로 돌아가 그 자리로 간다.
                    format!("wsym:{tab}:{}", s.byte),
                    format!("{indent}{}  -  {detail}  :{}", s.name, s.line),
                )
            })
            .collect()
    }

    /// `@` 모드가 현재 파일 심볼을 기다리면 채운다(T-559 b · 호스트 틱 · 평소 = 깃발 하나 읽기).
    pub(crate) fn goto_syms_pump(&mut self) {
        if self.palette.take_want_syms() {
            let items = self.goto_symbol_items();
            self.palette.set_syms(items);
            self.redraw();
        }
    }

    /// ★ `#` 모드가 심볼을 기다리면 채운다(T-286 · 호스트 틱 · 평소 = 깃발 하나 읽기).
    pub(crate) fn goto_wsyms_pump(&mut self) {
        if self.palette.take_want_wsyms() {
            let items = self.goto_workspace_symbol_items();
            self.palette.set_wsyms(items);
            self.redraw();
        }
    }

    /// 열린 SQL 탭 전부의 심볼(팔레트 항목 `wsym:<탭 id>:<byte>` · 라벨 = `이름  -  종류 · 탭 제목:줄`). 아웃라인은 탭별 캐시
    /// (`Intel::outline_for` · 세대가 같으면 재계산 0)라 본문은 캐시가 묵은 탭만 읽는다. 뷰 탭 · 큰 파일 · SQL이 아닌 탭은 건너뛴다 ·
    /// **열지 않은 파일은 읽지 않는다**(디스크 I/O 0 · 61 §1-8 지연 로딩). 종류 토글은 `@`와 같다(`outline.show_*`).
    fn goto_workspace_symbol_items(&mut self) -> Vec<(String, String)> {
        let dialect = Some(self.sess.dialect);
        let cfg = self.outline_panel.cfg();
        let mut out: Vec<(String, String)> = Vec::new();
        for i in 0..self.editors.tab_count() {
            if out.len() >= GOTO_WSYMS_MAX {
                break;
            }
            if self.editors.is_view_tab(i)
                || self.editors.is_large(i)
                || self.editors.syntax_name_of(i) != "SQL"
            {
                continue;
            }
            let Some(tb) = self.editors.tab_box(i) else {
                continue;
            };
            let tab = self.editors.tab_id(i);
            let title = self.editors.title_of(i);
            let ol = self
                .intel
                .outline_for(tab, tb.rev(), &|| tb.text(), dialect);
            for v in crate::outline_panel::visible_tree(&cfg, ol) {
                if out.len() >= GOTO_WSYMS_MAX {
                    break;
                }
                let s = &ol.symbols[v.idx];
                let detail = if s.detail.is_empty() || s.detail == s.kind.label() {
                    s.kind.label().to_string()
                } else {
                    format!("{} · {}", s.kind.label(), s.detail)
                };
                out.push((
                    format!("wsym:{tab}:{}", s.byte),
                    format!("{}  -  {detail} · {title}:{}", s.name, s.line),
                ));
            }
        }
        out
    }

    /// `#` 심볼 선택(`wsym:<탭 id>:<byte>`) — 그 탭으로 가서 그 자리에 캐럿.
    pub(crate) fn goto_workspace_symbol(&mut self, id: &str) {
        let Some((tab, byte)) = id.split_once(':') else {
            return;
        };
        let (Ok(tab), Ok(byte)) = (tab.parse::<u64>(), byte.parse::<usize>()) else {
            return;
        };
        if self.editors.index_of_id(tab).is_none() {
            return;
        }
        self.editors.switch_to_id(tab);
        self.set_focus(Focus::Editor);
        self.layout();
        self.goto_byte(byte);
    }

    /// `%` 모드가 문서 줄을 기다리면 채운다(호스트 틱 · 평소 = 깃발 하나 읽기).
    pub(crate) fn goto_lines_pump(&mut self) {
        if self.palette.take_want_lines() {
            let lines = self.goto_doc_lines();
            self.palette.set_doc_lines(lines);
            self.redraw();
        }
    }

    /// `%` 빠른 검색의 원천 = 현재 파일 줄(상한 · 큰 파일 모드는 비움).
    fn goto_doc_lines(&mut self) -> Vec<String> {
        let i = self.editors.active();
        if self.intel_unsuitable(i, false).is_some() {
            return Vec::new();
        }
        self.ed_mut()
            .text()
            .lines()
            .take(GOTO_DOC_LINES_MAX)
            .map(str::to_string)
            .collect()
    }

    /// Goto 선택 처리 — `…#L<n>`(파일 연 뒤 그 줄) · `file.path:<i>` · `help:<접두>`. 돌려주는 값 = 처리했다.
    pub(crate) fn goto_pick(&mut self, id: &str) -> bool {
        if let Some((base, n)) = id.rsplit_once("#L") {
            if let Ok(n) = n.parse::<usize>() {
                self.menu_action(base);
                if n > 0 {
                    self.ed_mut().goto_line(n);
                    self.set_focus(Focus::Editor);
                    self.redraw();
                }
                return true;
            }
        }
        if let Some(rest) = id.strip_prefix("file.path:") {
            if let Some(p) = rest
                .parse::<usize>()
                .ok()
                .and_then(|i| self.goto_files.get(i).cloned())
            {
                self.open_file(&p);
            }
            return true;
        }
        if let Some(prefix) = id.strip_prefix("help:") {
            // 도움말 항목 = 그 접두를 입력란에(팔레트는 그대로 열려 있다).
            let p = prefix.to_string();
            self.palette.set_query(&p);
            self.redraw();
            return true;
        }
        if id.starts_with("info:") {
            // 설명 줄 = 아무 일 없음(팔레트 유지).
            return true;
        }
        false
    }
}

/// 프로젝트 파일 라벨 `이름  -  상대 경로`(폴더가 여럿이면 폴더 이름부터) — 종전 꼴 그대로(느린 길 · UTF-8이 아닌 경로 등).
fn slow_project_label(p: &Path, roots: &[PathBuf]) -> String {
    let name = p
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    // 상대 경로 = 그 파일이 속한 프로젝트 폴더 기준(여러 폴더면 폴더 이름부터).
    let rel = roots
        .iter()
        .find_map(|r| p.strip_prefix(r).ok().map(|rel| (r, rel)))
        .map(|(r, rel)| {
            let root = r
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let rel = rel.to_string_lossy().replace('\\', "/");
            if roots.len() > 1 {
                format!("{root}/{rel}")
            } else {
                rel
            }
        })
        .unwrap_or_else(|| nexa_fs::path::display(p));
    format!("{name}  -  {rel}")
}

/// [`slow_project_label`]과 같은 글을 글자 비교로(해당 폴더를 못 찾거나 애매한 꼴이면 `None` → 느린 길). `roots` = (폴더 글 · 폴더 이름).
fn fast_project_label(ps: &str, roots: &[Option<(&str, &str)>], multi: bool) -> Option<String> {
    let sep = |c: char| c == '/' || c == '\\';
    for r in roots {
        // UTF-8이 아닌 폴더가 하나라도 앞에 있으면 순서를 보장할 수 없다 → 느린 길.
        let (root, leaf) = (*r)?;
        if root.is_empty() {
            return None;
        }
        let Some(rest) = ps.strip_prefix(root) else {
            continue;
        };
        // 폴더 이름의 경계에서 끊겨야 한다(`/a/bc`는 `/a/b` 아래가 아니다).
        let rel = rest.strip_prefix(sep)?;
        // 겹친 구분자 · `.`/`..` 구성 요소가 있으면 경로 정규화가 달라질 수 있다 → 느린 길.
        if rel.is_empty()
            || rel
                .split(sep)
                .any(|c| c.is_empty() || c == "." || c == "..")
        {
            return None;
        }
        let name = rel.rsplit(sep).next()?;
        let mut out = String::with_capacity(name.len() + 5 + leaf.len() + 1 + rel.len());
        out.push_str(name);
        out.push_str("  -  ");
        if multi {
            out.push_str(leaf);
            out.push('/');
        }
        if rel.contains('\\') {
            out.extend(rel.chars().map(|c| if c == '\\' { '/' } else { c }));
        } else {
            out.push_str(rel);
        }
        return Some(out);
    }
    None
}

/// Goto 목록의 열린 탭 줄 — `[✓ ]제목[*]  -  경로[  [접속]]`(T-96 · 접속 이름이 비면 붙이지 않는다).
fn goto_tab_label(act: &str, title: &str, mark: &str, where_: &str, conn: Option<&str>) -> String {
    let mut s = format!("{act}{title}{mark}  -  {where_}");
    if let Some(c) = conn.map(str::trim).filter(|c| !c.is_empty()) {
        s.push_str("  [");
        s.push_str(c);
        s.push(']');
    }
    s
}

#[cfg(test)]
mod label_tests {
    use super::{fast_project_label, slow_project_label};
    use std::path::PathBuf;

    /// T-96: 열린 탭 줄 끝의 접속 표시 — 이름이 있으면 `  [이름]` · 없거나 비면 종전 글 그대로.
    #[test]
    fn goto_tab_label_appends_connection_name() {
        use super::goto_tab_label;
        assert_eq!(
            goto_tab_label("✓ ", "a.sql", "*", "src/a.sql", None),
            "✓ a.sql*  -  src/a.sql"
        );
        assert_eq!(
            goto_tab_label("", "a.sql", "", "src/a.sql", Some("APPDB_DEV")),
            "a.sql  -  src/a.sql  [APPDB_DEV]"
        );
        assert_eq!(
            goto_tab_label("", "a.sql", "", "src/a.sql", Some("  ")),
            "a.sql  -  src/a.sql"
        );
    }

    /// ★ 12-05 성능 수정의 회귀 방지: 빠른 길이 내는 라벨 = 느린 길의 라벨(빠른 길이 `None`이면 느린 길을 쓰므로 그 경우는 통과).
    #[test]
    fn project_labels_fast_equals_slow() {
        let root_sets: [&[&str]; 3] = [&["/w/proj"], &["/w/proj", "/w/lib"], &["/w/a", "/w/a/b"]];
        let files = [
            "/w/proj/a.sql",
            "/w/proj/sql/deep/x_1.sql",
            "/w/lib/b.sql",
            "/w/projx/a.sql",
            "/w/a/b/c.sql",
            "/w/a/c.sql",
            "/w/proj/한글/주문.sql",
            "/w/proj//dup.sql",
            "/w/proj/./dot.sql",
            "/elsewhere/z.sql",
            "/w/proj",
        ];
        for roots in root_sets {
            let rp: Vec<PathBuf> = roots.iter().map(PathBuf::from).collect();
            let rs: Vec<Option<(&str, &str)>> = rp
                .iter()
                .map(|r| Some((r.to_str()?, r.file_name()?.to_str()?)))
                .collect();
            for f in files {
                if let Some(fast) = fast_project_label(f, &rs, rp.len() > 1) {
                    assert_eq!(
                        fast,
                        slow_project_label(&PathBuf::from(f), &rp),
                        "{f} in {roots:?}"
                    );
                }
            }
            // 흔한 꼴은 실제로 빠른 길을 탄다(늘 `None`이면 시험이 빈 껍데기다).
            assert!(
                fast_project_label(&format!("{}/x/y.sql", roots[0]), &rs, rp.len() > 1).is_some()
            );
        }
    }
}
