//! **메타 저장소 한 벌**(docs/47 · T-57 ①) — 탐색기 트리 · 자동 완성 · hover 툴팁 · 팔레트 · CLI가 **같은 데이터**를 읽는다.
//!
//! - 이름은 [`Interner`]로 인터닝(`Sym`) · 소문자 키를 함께 둔다(대소문자 무시 조회 · 표시는 원문).
//! - 객체 목록은 **버킷(스키마 × 종류)** 단위로 채우고 갱신한다(점증 수집 · 디프 · 부분 서비스 = `Coverage`).
//! - 조회: 정확 = 해시 O(1) · 접두 = 버킷/전역 **소문자 정렬 배열 + `partition_point`** O(log n + k).
//! - 읽기는 [`MetaStore::snapshot`]이 돌려주는 `Arc<Snapshot>`에서(락 0 · 갱신은 새 스냅샷 교체 · 버킷은 `Arc` 구조 공유).
//! - UI·드라이버 무의존 — 카탈로그 결과(`ObjEntry`/`ColEntry`)를 호스트가 넣는다. 47 §3-1 유니버설 모델(채울 수 없는 값 = `None`).

use nsql_catalog::ObjectKind;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// 인터닝된 이름(원문 보존).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Sym(pub u32);

/// 이름 인터너 — 원문 + 소문자 키. 같은 원문은 같은 `Sym`.
#[derive(Debug, Default, Clone)]
pub struct Interner {
    names: Vec<Arc<str>>,
    lower: Vec<Arc<str>>,
    by_name: HashMap<Arc<str>, Sym>,
}

impl Interner {
    pub fn intern(&mut self, s: &str) -> Sym {
        if let Some(&id) = self.by_name.get(s) {
            return id;
        }
        let id = Sym(self.names.len() as u32);
        let a: Arc<str> = Arc::from(s);
        self.names.push(a.clone());
        self.lower.push(Arc::from(s.to_lowercase().as_str()));
        self.by_name.insert(a, id);
        id
    }
    #[must_use]
    pub fn get(&self, s: Sym) -> &str {
        &self.names[s.0 as usize]
    }
    #[must_use]
    pub fn lower(&self, s: Sym) -> &str {
        &self.lower[s.0 as usize]
    }
    /// 원문 → 이미 인터닝된 Sym(없으면 None · 읽기 전용 조회용).
    #[must_use]
    pub fn find(&self, s: &str) -> Option<Sym> {
        self.by_name.get(s).copied()
    }
    /// 소문자 키 Sym(원문이 이미 소문자면 그 Sym) — `exact`/`by_name`의 키.
    pub fn intern_lower(&mut self, s: Sym) -> Sym {
        let lower = self.lower[s.0 as usize].clone();
        if *lower == *self.names[s.0 as usize] {
            return s;
        }
        self.intern(&lower)
    }
    /// 읽기 전용 소문자 키(인터닝돼 있어야 함 · 아니면 원문 Sym).
    #[must_use]
    pub fn lower_key(&self, s: Sym) -> Sym {
        self.find(self.lower(s)).unwrap_or(s)
    }
    #[must_use]
    pub fn len(&self) -> usize {
        self.names.len()
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }
    /// 대략 바이트(문자열 2벌 + 표).
    #[must_use]
    pub fn approx_bytes(&self) -> usize {
        self.names.iter().map(|n| n.len() * 2 + 48).sum::<usize>() + self.by_name.len() * 24
    }
}

/// 객체 상태(47 §3-1 · 모르면 `Unknown`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ObjStatus {
    #[default]
    Unknown,
    Valid,
    Invalid,
}

/// 객체 하나(유니버설 상위집합 · 47 §3-1) — 채울 수 없는 항목은 `None`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjEntry {
    pub schema: Sym,
    pub name: Sym,
    pub kind: ObjectKind,
    pub status: ObjStatus,
    /// 수정 시각(epoch 초 · 없으면 None).
    pub modified: Option<u64>,
    pub comment: Option<Sym>,
    /// 부가(PG 오버로드 서명 · 시노님 대상 등).
    pub extra: Option<Sym>,
}

/// 컬럼 하나.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColEntry {
    pub name: Sym,
    pub data_type: Sym,
    pub nullable: Option<bool>,
    pub position: u16,
    pub default: Option<Sym>,
    pub comment: Option<Sym>,
    /// PK · FK · UQ 비트.
    pub key: u8,
}

pub const KEY_PK: u8 = 1;
pub const KEY_FK: u8 = 2;
pub const KEY_UQ: u8 = 4;

/// 테이블 상세(제약·인덱스 — 완성 상세 카드·객체 정보 · 09-24). 종류 = `P`/`U`/`R`/`C`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyEntry {
    pub name: Sym,
    pub kind: char,
    pub cols: Vec<Sym>,
    pub ref_table: Option<Sym>,
    /// FK가 가리키는 컬럼들(`cols`와 같은 순서 · 비면 모름 → PK 순서 폴백 · T-178 10-06).
    pub ref_cols: Vec<Sym>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexEntry {
    pub name: Sym,
    pub unique: bool,
    pub cols: Vec<Sym>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableDetail {
    pub keys: Vec<KeyEntry>,
    pub indexes: Vec<IndexEntry>,
    /// 테이블 코멘트(Description · 09-24).
    pub comment: Option<Sym>,
    /// 컬럼 코멘트(이름 심볼, 코멘트 심볼).
    pub col_comments: Vec<(Sym, Sym)>,
}

/// ★ 루틴 인자 하나(T-317 10-08 · `EXEC proc |` 완성): 이름(SQL Server = `@이름`) · 부가(타입·모드 — 카탈로그 `SubItem.detail` 그대로).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArgEntry {
    pub name: Sym,
    pub detail: Sym,
}

/// 루틴 인자 채움 상태(필요할 때 한 번 · 백그라운드 메타 세션).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum ArgState {
    #[default]
    Unknown,
    Loading,
    Loaded(Arc<Vec<ArgEntry>>),
}

/// 테이블 상세 채움 상태(컬럼과 별개 — 필요할 때 한 번).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum DetailState {
    #[default]
    Unknown,
    Loading,
    Loaded {
        at: u64,
        detail: Arc<TableDetail>,
    },
}

/// 카탈로그 → 상세 입력.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewDetail {
    /// (이름, 종류, 컬럼들, 참조 테이블, 참조 컬럼들).
    #[allow(clippy::type_complexity)]
    pub keys: Vec<(String, char, Vec<String>, Option<String>, Vec<String>)>,
    pub indexes: Vec<(String, bool, Vec<String>)>,
    pub comment: Option<String>,
    pub col_comments: Vec<(String, String)>,
}

/// 버킷(스키마 × 종류)의 채움 상태 — 부분 서비스의 근거.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Coverage {
    Missing,
    Loading,
    Loaded {
        at: u64,
        n: usize,
    },
    /// ★ 낡음(79 §3 · 명시 갱신 뒤): 목록은 살아 있어 소비자는 `Loaded`처럼 쓰고, 다음 요청 때 다시 읽는다(깜빡임 0).
    Stale {
        at: u64,
        n: usize,
    },
    /// ★ L1 이름 층(85 §2): 이름 인덱스가 채운 이름만(상태·부가 없음) — 소비자(완성·검색)는 `Loaded`처럼 후보를 내고,
    /// 상태가 필요한 곳(카드·트리)이 L2 승격(`upgrading`)을 청한다. 빈 버킷도 `n = 0`으로 남는다(부정 캐시 = 다시 묻지 않음).
    Names {
        at: u64,
        n: usize,
        upgrading: bool,
    },
    Error {
        message: String,
        at: u64,
    },
}

impl Coverage {
    /// 후보를 낼 수 있는 상태(목록이 있다) — Loaded · Stale · Names.
    #[must_use]
    pub fn has_list(&self) -> bool {
        matches!(
            self,
            Coverage::Loaded { .. } | Coverage::Stale { .. } | Coverage::Names { .. }
        )
    }
}

/// 버킷 — 객체 id 목록은 **소문자 이름 정렬**(접두 이진 탐색).
#[derive(Clone, Debug)]
pub struct Bucket {
    pub schema: Sym,
    pub kind: ObjectKind,
    pub coverage: Coverage,
    pub objs: Vec<ObjId>,
}

/// 스냅샷 안 객체 인덱스.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ObjId(pub u32);

/// 객체 하나의 컬럼 코멘트 그대로(컬럼 심볼, 코멘트 심볼 · NULL = None).
pub type ColComments = Arc<Vec<(Sym, Option<Sym>)>>;
/// 객체의 코멘트 묶음(테이블 코멘트, [(컬럼, 코멘트)]) — 값은 문자열로 풀어서.
pub type CommentsOf = (Option<String>, Vec<(String, Option<String>)>);

/// ★ 스키마 단위 코멘트 지도(T-348 · 10-15): 객체 id가 아니라 **(스키마, 소문자 이름)** 으로 보관해 L1 이름 등재 **순서와 무관**하게 답한다
/// (종전 = 등재된 객체에만 붙이고 "완료"로 표시 → 뒤에 등재된 객체는 코멘트를 영영 못 받음). 이름이 나중에 등재되면 `load_names_x`가
/// 여기서 꺼내 `ObjEntry.comment`/`col_comments`에도 붙인다(완성 카드·Ctrl 링크 툴팁 = `o.comment` 소비자).
#[derive(Clone, Debug, Default)]
pub struct SchemaComments {
    /// 소문자 테이블 이름 → 코멘트(None = NULL).
    pub tables: HashMap<Sym, Option<Sym>>,
    /// 소문자 테이블 이름 → [(컬럼, 코멘트)].
    pub cols: HashMap<Sym, ColComments>,
}

/// 컬럼 채움 상태.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ColState {
    Unknown,
    Loading,
    Loaded { at: u64, cols: Arc<Vec<ColEntry>> },
    Error(String),
}

/// 읽기 전용 스냅샷 — 갱신은 새 스냅샷으로 교체(버킷·컬럼은 `Arc` 공유 · 바뀐 것만 새로).
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub stamp: u64,
    pub current_schema: Option<Sym>,
    pub schemas: Vec<Sym>,
    pub objs: Vec<ObjEntry>,
    pub cols: Vec<ColState>,
    /// 테이블 상세(제약·인덱스) — 요청한 것만(09-24).
    pub details: HashMap<ObjId, DetailState>,
    /// 루틴 인자(T-317) — `EXEC proc |` 완성이 요청하고 한 번 채운다.
    pub args: HashMap<ObjId, ArgState>,
    /// ★ 컬럼 코멘트 그대로(86 §5 · L2 워머가 스키마 단위로 채움): 객체 → [(컬럼, 코멘트 · NULL = None)].
    pub col_comments: HashMap<ObjId, ColComments>,
    /// 코멘트를 읽어 둔 스키마(여기 있으면 "코멘트 없음"도 알고 있음 = NULL).
    pub comment_schemas: std::collections::HashSet<Sym>,
    /// ★ 스키마별 코멘트 지도(T-348 · 이름 등재와 무관한 원천 · `comment_schemas`와 함께 채움).
    pub schema_comments: HashMap<Sym, Arc<SchemaComments>>,
    pub buckets: HashMap<(Sym, ObjectKind), Arc<Bucket>>,
    /// (스키마, 소문자 이름) → 객체(같은 이름이 종류별로 있으면 첫 것 · 종류 지정 조회는 버킷으로).
    exact: HashMap<(Sym, Sym), ObjId>,
    /// 전 스키마 소문자 이름 정렬(스키마 모를 때 접두) — ★ **지연 계산**(85 §6 · 09-25 프레임 끊김): 버킷이 바뀔 때 비우고
    /// `prefix_any`가 처음 부를 때 만든다(L1이 스키마 30개를 채우는 동안 20k 정렬을 30번 하지 않게).
    by_name: OnceLock<Vec<(Sym, ObjId)>>,
}

/// 메타 저장소 — 쓰기는 이 구조체, 읽기는 [`MetaStore::snapshot`].
#[derive(Debug, Default)]
pub struct MetaStore {
    pub names: Interner,
    snap: Arc<Snapshot>,
    /// 컬럼 LRU(스키마별 마지막 사용 스탬프 · 메모리 상한 초과 시 오래된 스키마 컬럼부터 내림).
    col_used: HashMap<Sym, u64>,
    max_bytes: usize,
}

/// 접두 조회 결과 한 줄.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub id: ObjId,
    pub schema: Sym,
    pub name: Sym,
    pub kind: ObjectKind,
}

impl MetaStore {
    #[must_use]
    pub fn new(max_bytes: usize) -> Self {
        MetaStore {
            names: Interner::default(),
            snap: Arc::new(Snapshot::default()),
            col_used: HashMap::new(),
            max_bytes: max_bytes.max(1 << 20),
        }
    }

    /// 현재 스냅샷(락 없음 · 소비자는 이것만 읽는다).
    #[must_use]
    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.snap.clone()
    }

    fn edit(&mut self) -> Snapshot {
        // ★ 독점이면 복제 0(133차 Linux 10-20): 종전 `(*self.snap).clone()`은 갱신마다 스냅숏 전체(objs · cols · exact · buckets …)를
        //   복제했다 — APPDB(DBA 전수 ≈ 수만 객체)에서 L2 컬럼 워머 응답 하나(테이블 한 개 컬럼)마다 UI 스레드 수 ms(협업 B 측정 =
        //   응답당 ≈12 ms의 큰 몫). 읽는 쪽은 `snapshot()`으로 `Arc`를 잠깐 쥐므로 보통은 독점 → `make_mut`가 복제하지 않고,
        //   누가 쥐고 있을 때만 종전처럼 복제한다(불변 스냅숏 규약 그대로). `take`로 꺼내 두는 동안 `self.snap`은 빈 기본값 —
        //   `edit` → `commit` 사이에 `snapshot()`을 부르는 길은 없다(쓰기 함수는 `self.names`만 쓴다).
        let mut s = std::mem::take(Arc::make_mut(&mut self.snap));
        s.stamp += 1;
        s
    }

    fn commit(&mut self, s: Snapshot) {
        self.snap = Arc::new(s);
    }

    /// 스키마 목록 + 현재 스키마.
    pub fn set_schemas(&mut self, schemas: &[String], current: Option<&str>) {
        let mut s = self.edit();
        s.schemas = schemas.iter().map(|n| self.names.intern(n)).collect();
        s.schemas
            .sort_by(|a, b| self.names.lower(*a).cmp(self.names.lower(*b)));
        s.current_schema = current.map(|c| self.names.intern(c));
        self.commit(s);
    }

    /// 버킷을 "불러오는 중"으로(부분 서비스 표시).
    pub fn mark_loading(&mut self, schema: &str, kind: ObjectKind) {
        let sc = self.names.intern(schema);
        let mut s = self.edit();
        let b = s.buckets.entry((sc, kind)).or_insert_with(|| {
            Arc::new(Bucket {
                schema: sc,
                kind,
                coverage: Coverage::Missing,
                objs: Vec::new(),
            })
        });
        match b.coverage {
            Coverage::Loaded { .. } => {}
            // L1 이름 층은 승격 중에도 후보를 계속 낸다(깜빡임 0).
            Coverage::Names { at, n, .. } => {
                let mut nb = (**b).clone();
                nb.coverage = Coverage::Names {
                    at,
                    n,
                    upgrading: true,
                };
                *b = Arc::new(nb);
            }
            _ => {
                let mut nb = (**b).clone();
                nb.coverage = Coverage::Loading;
                *b = Arc::new(nb);
            }
        }
        self.commit(s);
    }

    /// ★ 디프 짝짓기(T-184 M1) — 새 항목(`(이름, 소문자 이름, 부가)` · 응답 순서)마다 물려받을 옛 id(`None` = 새 id).
    /// 종전 = 소문자 이름 하나에 id 하나라, 같은 소문자 이름의 객체 둘(PG 오버로드 = 부가가 다름 · 대소문자만 다른 이름)이 다시
    /// 읽을 때 한 id 로 합쳐졌다(버킷에 같은 id 두 번 · 첫 오버로드 소실).
    /// 규칙(결정적 · 같은 버킷 = 같은 종류 안에서만): ① (정확한 이름, 부가)가 같은 옛 id ② 남은 항목은 같은 소문자 이름의 아직 안 쓴
    /// 옛 id 를 오름차순으로(정확한 이름이 같은 것 먼저 — L1 의 부가 없는 객체가 L2 에서 부가를 얻어도 id 유지) ③ 없으면 새 id.
    /// 한 옛 id 는 한 번만 쓰인다 → 버킷에 같은 id 가 두 번 들어가지 않는다.
    fn match_old(
        names: &mut Interner,
        objs: &[ObjEntry],
        old: &[ObjId],
        items: &[(Sym, Sym, Option<Sym>)],
    ) -> Vec<Option<ObjId>> {
        let mut sorted: Vec<ObjId> = old.to_vec();
        sorted.sort_by_key(|i| i.0);
        sorted.dedup();
        let mut by_lower: HashMap<Sym, Vec<(ObjId, bool)>> = HashMap::with_capacity(sorted.len());
        for id in sorted {
            let n = objs[id.0 as usize].name;
            by_lower
                .entry(names.intern_lower(n))
                .or_default()
                .push((id, false));
        }
        let mut out: Vec<Option<ObjId>> = vec![None; items.len()];
        for pass in 0..3 {
            for (j, (name, lower, extra)) in items.iter().enumerate() {
                if out[j].is_some() {
                    continue;
                }
                let Some(cands) = by_lower.get_mut(lower) else {
                    continue;
                };
                let hit = cands.iter_mut().find(|(id, used)| {
                    let o = &objs[id.0 as usize];
                    !*used
                        && match pass {
                            0 => o.name == *name && o.extra == *extra,
                            1 => o.name == *name,
                            _ => true,
                        }
                });
                if let Some((id, used)) = hit {
                    *used = true;
                    out[j] = Some(*id);
                }
            }
        }
        out
    }

    /// 버킷 불변식(M1): 한 버킷에 같은 id 가 두 번 없다.
    fn bucket_ids_unique(objs: &[ObjId]) -> bool {
        let mut seen = std::collections::HashSet::with_capacity(objs.len());
        objs.iter().all(|i| seen.insert(*i))
    }

    /// ★ L1 이름 층 채움(85 §2): 스키마 하나의 (종류, 이름) 전부를 **한 번의 편집**으로 — `kinds`의 모든 종류에 버킷을 만들고
    /// (없는 종류 = 빈 버킷 `Names{n:0}` = 부정 캐시), 이미 `Loaded`/`Stale`/`Loading`인 버킷은 건드리지 않는다(내려가지 않음).
    /// 같은 이름의 기존 객체는 id를 유지(컬럼 그대로). 반환 = 새로 만든 객체 수.
    pub fn load_names(
        &mut self,
        schema: &str,
        kinds: &[ObjectKind],
        names: &[(ObjectKind, String)],
        at: u64,
    ) -> usize {
        let with_extra: Vec<(ObjectKind, String, String)> = names
            .iter()
            .map(|(k, n)| (*k, n.clone(), String::new()))
            .collect();
        self.load_names_x(schema, kinds, &with_extra, at)
    }

    /// ★ 부가까지 실어 올리는 L1(10-02 ㉜ · SQL Server 테이블 반환 함수 코드 — 빈 문자열 = 없음).
    pub fn load_names_x(
        &mut self,
        schema: &str,
        kinds: &[ObjectKind],
        names: &[(ObjectKind, String, String)],
        at: u64,
    ) -> usize {
        let sc = self.names.intern(schema);
        let mut s = self.edit();
        let mut added = 0usize;
        for &kind in kinds {
            let keep = s.buckets.get(&(sc, kind)).is_some_and(|b| {
                matches!(
                    b.coverage,
                    Coverage::Loaded { .. } | Coverage::Stale { .. } | Coverage::Loading
                )
            });
            if keep {
                continue;
            }
            let old: Vec<ObjId> = s
                .buckets
                .get(&(sc, kind))
                .map(|b| b.objs.clone())
                .unwrap_or_default();
            let items: Vec<(Sym, Sym, Option<Sym>)> = names
                .iter()
                .filter(|(k, _, _)| *k == kind)
                .map(|(_, n, x)| {
                    let name = self.names.intern(n);
                    let extra = (!x.is_empty()).then(|| self.names.intern(x));
                    (name, self.names.intern_lower(name), extra)
                })
                .collect();
            let matched = Self::match_old(&mut self.names, &s.objs, &old, &items);
            let mut objs: Vec<ObjId> = Vec::with_capacity(items.len());
            let mut seen: std::collections::HashSet<ObjId> = std::collections::HashSet::new();
            for (&(name, _, extra), m) in items.iter().zip(matched) {
                let id = match m {
                    Some(id) => id,
                    None => {
                        added += 1;
                        let id = ObjId(s.objs.len() as u32);
                        s.objs.push(ObjEntry {
                            schema: sc,
                            name,
                            kind,
                            status: ObjStatus::Unknown,
                            modified: None,
                            comment: None,
                            extra,
                        });
                        s.cols.push(ColState::Unknown);
                        id
                    }
                };
                seen.insert(id);
                objs.push(id);
            }
            debug_assert!(Self::bucket_ids_unique(&objs));
            for id in &old {
                if !seen.contains(id) {
                    let key = self.names.lower_key(s.objs[id.0 as usize].name);
                    if s.exact.get(&(sc, key)) == Some(id) {
                        s.exact.remove(&(sc, key));
                    }
                }
            }
            {
                let names = &self.names;
                let objs_ref = &s.objs;
                objs.sort_by(|a, b| {
                    names
                        .lower(objs_ref[a.0 as usize].name)
                        .cmp(names.lower(objs_ref[b.0 as usize].name))
                });
            }
            for id in &objs {
                let lower = self.names.lower_key(s.objs[id.0 as usize].name);
                s.exact.entry((sc, lower)).or_insert(*id);
            }
            s.buckets.insert(
                (sc, kind),
                Arc::new(Bucket {
                    schema: sc,
                    kind,
                    coverage: Coverage::Names {
                        at,
                        n: objs.len(),
                        upgrading: false,
                    },
                    objs,
                }),
            );
        }
        // ★ T-348: 코멘트 지도가 먼저 와 있던 스키마면 지금 등재한 객체에 붙인다.
        if let Some(map) = s.schema_comments.get(&sc).cloned() {
            Self::apply_schema_comments(&self.names, &mut s, sc, &map);
        }
        // 전역 이름 정렬은 지연(다음 `prefix_any`가 만든다).
        s.by_name = OnceLock::new();
        self.commit(s);
        added
    }

    /// ★ 스키마 전체 코멘트 채움(86 §5 · L2): 테이블 코멘트 → `ObjEntry.comment`(관계 전부 · NULL = None) · 컬럼 코멘트 → `col_comments` ·
    /// 스키마를 `comment_schemas`에 표시(없음도 앎). 이름이 목록에 없는 테이블은 건너뛴다.
    pub fn set_schema_comments(
        &mut self,
        schema: &str,
        tables: &[(String, Option<String>)],
        cols: &[(String, String, Option<String>)],
    ) {
        // ★ T-348(10-15): 스키마 이름이 아직 등재되지 않았어도(L1 전) 받는다 — 지도에 먼저 담고, 등재된 객체에는 지금 붙인다.
        let sc = self.names.intern(schema);
        let mut map = SchemaComments::default();
        for (t, c) in tables {
            let sym = self.names.intern(t);
            let key = self.names.intern_lower(sym);
            let cm = c.as_deref().map(|c| self.names.intern(c));
            map.tables.insert(key, cm);
        }
        let mut by_table: HashMap<Sym, Vec<(Sym, Option<Sym>)>> = HashMap::new();
        for (t, c, cm) in cols {
            let sym = self.names.intern(t);
            let key = self.names.intern_lower(sym);
            let col = self.names.intern(c);
            let cm = cm.as_deref().map(|x| self.names.intern(x));
            by_table.entry(key).or_default().push((col, cm));
        }
        for (k, v) in by_table {
            map.cols.insert(k, Arc::new(v));
        }
        let map = Arc::new(map);
        let mut s = self.edit();
        Self::apply_schema_comments(&self.names, &mut s, sc, &map);
        s.schema_comments.insert(sc, map);
        s.comment_schemas.insert(sc);
        self.commit(s);
    }

    /// ★ 테이블 한 개의 코멘트(10-21 · 134차 win): 탐색기 상세 패널이 테이블 단위로 받은 것을 스키마 지도에 **그 항목만** 넣고(스키마
    /// "다 읽음" 표시는 하지 않음) 등재된 객체에 붙인다 — hover 카드·완성 카드·상세 패널이 같은 원천을 본다(종전 = 패널만 알고
    /// 메타는 몰라 "탐색기엔 설명이 있는데 카드엔 (설명 없음)").
    pub fn set_object_comments(
        &mut self,
        schema: &str,
        table: &str,
        comment: Option<&str>,
        cols: &[(String, Option<String>)],
    ) {
        let sc = self.names.intern(schema);
        let sym = self.names.intern(table);
        let key = self.names.intern_lower(sym);
        let cm = comment.map(|c| self.names.intern(c));
        let v: Vec<(Sym, Option<Sym>)> = cols
            .iter()
            .map(|(c, x)| {
                let col = self.names.intern(c);
                (col, x.as_deref().map(|x| self.names.intern(x)))
            })
            .collect();
        let mut s = self.edit();
        let mut map = s
            .schema_comments
            .get(&sc)
            .map(|m| (**m).clone())
            .unwrap_or_default();
        map.tables.insert(key, cm);
        map.cols.insert(key, Arc::new(v));
        let map = Arc::new(map);
        Self::apply_schema_comments(&self.names, &mut s, sc, &map);
        s.schema_comments.insert(sc, map);
        self.commit(s);
    }

    /// ★ 코멘트 잊기(10-21 · 메타 갱신·계층형 새로 고침·DDL `COMMENT ON` 뒤): `schema` None = 전부 · Some = 그 스키마 · `table` Some =
    /// 그 테이블 항목만(스키마 "다 읽음" 표시는 유지 → 다음 조회가 테이블 단위로 다시 읽는다 = 지연). 반환 = 지운 스키마 수(테이블
    /// 단위 = 항목이 있었으면 1). `edit`는 스냅숏을 꺼내 가므로 어느 길이든 `commit`한다.
    pub fn forget_comments(&mut self, schema: Option<&str>, table: Option<&str>) -> usize {
        let want = schema.and_then(|s| self.names.find(s));
        if schema.is_some() && want.is_none() {
            return 0;
        }
        let tkey = table.and_then(|t| self.names.find(&t.to_lowercase()));
        if table.is_some() && tkey.is_none() {
            return 0;
        }
        let mut s = self.edit();
        let n = match (want, tkey) {
            (Some(sc), Some(tk)) => {
                let had = s
                    .schema_comments
                    .get(&sc)
                    .is_some_and(|m| m.tables.contains_key(&tk) || m.cols.contains_key(&tk));
                if had {
                    let mut m2 = (**s.schema_comments.get(&sc).expect("had")).clone();
                    m2.tables.remove(&tk);
                    m2.cols.remove(&tk);
                    s.schema_comments.insert(sc, Arc::new(m2));
                }
                let ids: Vec<ObjId> = s
                    .buckets
                    .values()
                    .filter(|b| b.schema == sc && b.kind.is_relation())
                    .flat_map(|b| b.objs.iter().copied())
                    .filter(|id| self.names.lower_key(s.objs[id.0 as usize].name) == tk)
                    .collect();
                for id in ids {
                    s.objs[id.0 as usize].comment = None;
                    s.col_comments.remove(&id);
                }
                usize::from(had)
            }
            (want, None) => {
                let scs: Vec<Sym> = s
                    .schema_comments
                    .keys()
                    .copied()
                    .chain(s.comment_schemas.iter().copied())
                    .filter(|sc| want.is_none_or(|w| w == *sc))
                    .collect::<std::collections::HashSet<_>>()
                    .into_iter()
                    .collect();
                for sc in &scs {
                    s.schema_comments.remove(sc);
                    s.comment_schemas.remove(sc);
                }
                if !scs.is_empty() {
                    let ids: Vec<ObjId> = s
                        .buckets
                        .values()
                        .filter(|b| b.kind.is_relation() && scs.contains(&b.schema))
                        .flat_map(|b| b.objs.iter().copied())
                        .collect();
                    for id in ids {
                        s.objs[id.0 as usize].comment = None;
                        s.col_comments.remove(&id);
                    }
                }
                scs.len()
            }
            (None, Some(_)) => 0,
        };
        self.commit(s);
        n
    }

    /// 지도의 코멘트를 **등재된** 관계 객체에 붙인다(`set_schema_comments` 때 + `load_names_x`가 이름을 새로 등재할 때 · T-348).
    fn apply_schema_comments(names: &Interner, s: &mut Snapshot, sc: Sym, map: &SchemaComments) {
        let ids: Vec<ObjId> = s
            .buckets
            .values()
            .filter(|b| b.schema == sc && b.kind.is_relation())
            .flat_map(|b| b.objs.iter().copied())
            .collect();
        for id in ids {
            let lower = names.lower_key(s.objs[id.0 as usize].name);
            if let Some(cm) = map.tables.get(&lower) {
                s.objs[id.0 as usize].comment = *cm;
            }
            if let Some(v) = map.cols.get(&lower) {
                s.col_comments.insert(id, Arc::clone(v));
            }
        }
    }

    /// 스키마의 코멘트를 읽어 두었는가.
    #[must_use]
    pub fn has_schema_comments(&self, schema: &str) -> bool {
        self.names
            .find(schema)
            .is_some_and(|sc| self.snap.comment_schemas.contains(&sc))
    }

    /// 객체(관계)의 코멘트 그대로 — 스키마를 읽어 둔 경우만 Some((테이블 코멘트, 컬럼 코멘트)).
    #[must_use]
    pub fn comments_of(&self, schema: &str, table: &str) -> Option<CommentsOf> {
        let sc = self.names.find(schema)?;
        // ★ T-348: 지도가 있으면 등재 여부와 무관하게 답한다(소문자 이름 Sym은 `set_schema_comments`가 심어 둠) · ★ 10-21 = 스키마를 다
        //   읽기 전이라도 테이블 단위로 받아 둔 항목(`set_object_comments`)은 답한다 — 없는 항목은 None(테이블 단위 재조회).
        if let Some(map) = self.snap.schema_comments.get(&sc) {
            let lower = self.names.find(&table.to_lowercase())?;
            let tc = map
                .tables
                .get(&lower)?
                .map(|c| self.names.get(c).to_string());
            let cols = map
                .cols
                .get(&lower)
                .map(|v| {
                    v.iter()
                        .map(|(c, cm)| {
                            (
                                self.names.get(*c).to_string(),
                                cm.map(|x| self.names.get(x).to_string()),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            return Some((tc, cols));
        }
        if !self.snap.comment_schemas.contains(&sc) {
            return None;
        }
        let id = self.snap.lookup(&self.names, Some(schema), table)?;
        let o = self.snap.objs.get(id.0 as usize)?;
        let tc = o.comment.map(|c| self.names.get(c).to_string());
        let cols = self
            .snap
            .col_comments
            .get(&id)
            .map(|v| {
                v.iter()
                    .map(|(c, cm)| {
                        (
                            self.names.get(*c).to_string(),
                            cm.map(|x| self.names.get(x).to_string()),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some((tc, cols))
    }

    /// ★ L3 회수(85 §4 · "불필요시 최대한 빠르게"): 상세(제약·인덱스)는 `detail_ttl`을 넘긴 것과 `detail_max`를 넘는 오래된 것부터 ·
    /// 컬럼은 현재 스키마(`keep`) 밖에서 `cols_ttl`을 넘긴 것을 `Unknown`으로(목록은 그대로 · 다음 요청 때 다시). 반환 = (상세, 컬럼) 비운 수.
    pub fn reclaim(
        &mut self,
        now: u64,
        keep: Option<Sym>,
        detail_max: usize,
        detail_ttl: u64,
        cols_ttl: u64,
    ) -> (usize, usize) {
        let snap = &self.snap;
        let mut loaded: Vec<(ObjId, u64)> = snap
            .details
            .iter()
            .filter_map(|(id, d)| match d {
                DetailState::Loaded { at, .. } => Some((*id, *at)),
                _ => None,
            })
            .collect();
        loaded.sort_by_key(|(_, at)| *at);
        let mut drop_details: Vec<ObjId> = loaded
            .iter()
            .filter(|(_, at)| detail_ttl > 0 && now.saturating_sub(*at) > detail_ttl)
            .map(|(id, _)| *id)
            .collect();
        let remaining = loaded.len().saturating_sub(drop_details.len());
        if detail_max > 0 && remaining > detail_max {
            let survivors: Vec<ObjId> = loaded
                .iter()
                .filter(|(id, _)| !drop_details.contains(id))
                .map(|(id, _)| *id)
                .collect();
            let extra = survivors.len() - detail_max;
            drop_details.extend(survivors.into_iter().take(extra));
        }
        let drop_cols: Vec<usize> = if cols_ttl == 0 {
            Vec::new()
        } else {
            snap.cols
                .iter()
                .enumerate()
                .filter(|(i, c)| {
                    matches!(c, ColState::Loaded { at, .. } if now.saturating_sub(*at) > cols_ttl)
                        && keep.is_none_or(|k| snap.objs[*i].schema != k)
                })
                .map(|(i, _)| i)
                .collect()
        };
        if drop_details.is_empty() && drop_cols.is_empty() {
            return (0, 0);
        }
        let mut s = self.edit();
        for id in &drop_details {
            s.details.remove(id);
        }
        for i in &drop_cols {
            s.cols[*i] = ColState::Unknown;
        }
        self.commit(s);
        (drop_details.len(), drop_cols.len())
    }

    /// 버킷 오류.
    pub fn mark_error(&mut self, schema: &str, kind: ObjectKind, message: &str, at: u64) {
        let sc = self.names.intern(schema);
        let mut s = self.edit();
        let b = s.buckets.entry((sc, kind)).or_insert_with(|| {
            Arc::new(Bucket {
                schema: sc,
                kind,
                coverage: Coverage::Missing,
                objs: Vec::new(),
            })
        });
        let mut nb = (**b).clone();
        nb.coverage = Coverage::Error {
            message: message.to_string(),
            at,
        };
        *b = Arc::new(nb);
        self.commit(s);
    }

    /// ★ 버킷 채우기/갱신 = **디프**(47 §5): 같은 이름은 `ObjId`를 유지(컬럼 그대로) · 수정 시각·상태·코멘트가 바뀐 것만 교체
    /// (수정 시각이 바뀐 테이블은 컬럼을 `Unknown`으로) · 없어진 것은 버킷에서 뺀다(tombstone · 컴팩션은 `compact`).
    /// 반환 = (추가, 변경, 삭제) 수.
    /// ★ 11-09(사용자 "hover 카드엔 (no description) · 패널엔 코멘트"): 목록(`items`)에 코멘트가 없으면(탐색기 목록 질의 = 항상 None)
    ///   **스키마 코멘트 지도의 값을 물려받는다** — 종전 = 항목을 통째 교체해 L2가 붙여 둔 `comment`를 None으로 되돌렸고, `comment_known`은
    ///   지도에 항목이 있어 true라 상세(L3)도 안 청해 카드가 영영 비었다(패널은 지도를 직접 읽어 정상 = 두 경로가 갈림).
    pub fn load_bucket(
        &mut self,
        schema: &str,
        kind: ObjectKind,
        items: &[NewObj],
        at: u64,
    ) -> (usize, usize, usize) {
        let sc = self.names.intern(schema);
        let mut s = self.edit();
        let map = s.schema_comments.get(&sc).cloned();
        let old: Vec<ObjId> = s
            .buckets
            .get(&(sc, kind))
            .map(|b| b.objs.clone())
            .unwrap_or_default();
        let syms: Vec<(Sym, Sym, Option<Sym>)> = items
            .iter()
            .map(|it| {
                let name = self.names.intern(&it.name);
                let extra = it.extra.as_deref().map(|c| self.names.intern(c));
                (name, self.names.intern_lower(name), extra)
            })
            .collect();
        let matched = Self::match_old(&mut self.names, &s.objs, &old, &syms);
        let (mut added, mut changed, mut removed) = (0usize, 0usize, 0usize);
        let mut objs: Vec<ObjId> = Vec::with_capacity(items.len());
        let mut seen: std::collections::HashSet<ObjId> = std::collections::HashSet::new();
        for ((it, &(name, lower, extra)), m) in items.iter().zip(&syms).zip(matched) {
            let entry = ObjEntry {
                schema: sc,
                name,
                kind,
                status: it.status,
                modified: it.modified,
                comment: it
                    .comment
                    .as_deref()
                    .map(|c| self.names.intern(c))
                    .or_else(|| {
                        map.as_ref()
                            .and_then(|m| m.tables.get(&lower).copied().flatten())
                    }),
                extra,
            };
            debug_assert_eq!(kind, entry.kind);
            let id = match m {
                Some(id) => {
                    let cur = &s.objs[id.0 as usize];
                    if *cur != entry {
                        changed += 1;
                        let modified_changed = cur.modified != entry.modified;
                        s.objs[id.0 as usize] = entry;
                        if modified_changed {
                            s.cols[id.0 as usize] = ColState::Unknown;
                        }
                    }
                    id
                }
                None => {
                    added += 1;
                    let id = ObjId(s.objs.len() as u32);
                    s.objs.push(entry);
                    s.cols.push(ColState::Unknown);
                    id
                }
            };
            seen.insert(id);
            objs.push(id);
        }
        debug_assert!(Self::bucket_ids_unique(&objs));
        // 삭제분 = 짝지어지지 않은 옛 id. 정확 조회는 그 id 를 가리킬 때만 지운다(같은 소문자 이름의 다른 객체가 남아 있을 수 있다 ·
        //   아래에서 남은 것 가운데 첫째로 다시 채운다).
        for id in &old {
            if !seen.contains(id) {
                removed += 1;
                let key = self.names.lower_key(s.objs[id.0 as usize].name);
                if s.exact.get(&(sc, key)) == Some(id) {
                    s.exact.remove(&(sc, key));
                }
            }
        }
        // 소문자 정렬(접두 이진 탐색).
        {
            let names = &self.names;
            let objs_ref = &s.objs;
            objs.sort_by(|a, b| {
                names
                    .lower(objs_ref[a.0 as usize].name)
                    .cmp(names.lower(objs_ref[b.0 as usize].name))
            });
        }
        for id in &objs {
            let lower = self.names.lower_key(s.objs[id.0 as usize].name);
            s.exact.entry((sc, lower)).or_insert(*id);
        }
        // 새로 등재된 관계의 컬럼 코멘트도 지도에서(기존 id는 이미 붙어 있다 · 11-09).
        if let Some(m) = &map {
            if kind.is_relation() {
                for id in &objs {
                    if s.col_comments.contains_key(id) {
                        continue;
                    }
                    let lower = self.names.lower_key(s.objs[id.0 as usize].name);
                    if let Some(v) = m.cols.get(&lower) {
                        s.col_comments.insert(*id, Arc::clone(v));
                    }
                }
            }
        }
        s.buckets.insert(
            (sc, kind),
            Arc::new(Bucket {
                schema: sc,
                kind,
                coverage: Coverage::Loaded { at, n: objs.len() },
                objs,
            }),
        );
        // 전역 이름 정렬은 지연(다음 `prefix_any`가 만든다).
        s.by_name = OnceLock::new();
        self.commit(s);
        (added, changed, removed)
    }

    /// 컬럼 채우기(테이블 하나).
    pub fn set_columns(&mut self, id: ObjId, cols: &[NewCol], at: u64) {
        let mut s = self.edit();
        // ★ T-178 마감(11-04): 상세(제약)가 먼저 와 있으면 컬럼 키 비트(PK/FK/UQ)를 여기서 입힌다 — 종전에는 `meta_set_columns`가 0으로
        //   넣고 아무도 채우지 않아 완성 팝업 표식·Import 사전 판정이 메타만으로는 PK를 몰랐다(상세는 `set_detail`이 전파).
        let keys: Option<Arc<TableDetail>> = match s.details.get(&id) {
            Some(DetailState::Loaded { detail, .. }) => Some(detail.clone()),
            _ => None,
        };
        if let Some(slot) = s.cols.get_mut(id.0 as usize) {
            let list: Vec<ColEntry> = cols
                .iter()
                .map(|c| {
                    let name = self.names.intern(&c.name);
                    ColEntry {
                        name,
                        data_type: self.names.intern(&c.data_type),
                        nullable: c.nullable,
                        position: c.position,
                        default: c.default.as_deref().map(|d| self.names.intern(d)),
                        comment: c.comment.as_deref().map(|d| self.names.intern(d)),
                        key: c.key | keys.as_ref().map_or(0, |d| key_bits_for(&d.keys, name)),
                    }
                })
                .collect();
            *slot = ColState::Loaded {
                at,
                cols: Arc::new(list),
            };
            let schema = s.objs[id.0 as usize].schema;
            self.col_used.insert(schema, at);
        }
        self.commit(s);
        self.evict_if_needed(at);
    }

    /// 테이블 상세 채우기(제약·인덱스).
    pub fn set_detail(&mut self, id: ObjId, d: &NewDetail, at: u64) {
        let mut s = self.edit();
        let keys: Vec<KeyEntry> = d
            .keys
            .iter()
            .map(|(n, k, cols, rf, rc)| KeyEntry {
                name: self.names.intern(n),
                kind: *k,
                cols: cols.iter().map(|c| self.names.intern(c)).collect(),
                ref_table: rf.as_deref().map(|r| self.names.intern(r)),
                ref_cols: rc.iter().map(|c| self.names.intern(c)).collect(),
            })
            .collect();
        let indexes = d
            .indexes
            .iter()
            .map(|(n, u, cols)| IndexEntry {
                name: self.names.intern(n),
                unique: *u,
                cols: cols.iter().map(|c| self.names.intern(c)).collect(),
            })
            .collect();
        let comment = d.comment.as_deref().map(|c| self.names.intern(c));
        let col_comments = d
            .col_comments
            .iter()
            .map(|(n, c)| (self.names.intern(n), self.names.intern(c)))
            .collect();
        // ★ T-178 마감(11-04): 이미 적재된 컬럼에 키 비트 전파(바뀐 것이 있을 때만 새 Arc · 스냅숏 공유 규칙 그대로).
        if let Some(ColState::Loaded { at: cat, cols }) = s.cols.get(id.0 as usize) {
            if let Some(new) = with_key_bits(cols, &keys) {
                let cat = *cat;
                s.cols[id.0 as usize] = ColState::Loaded { at: cat, cols: new };
            }
        }
        s.details.insert(
            id,
            DetailState::Loaded {
                at,
                detail: Arc::new(TableDetail {
                    keys,
                    indexes,
                    comment,
                    col_comments,
                }),
            },
        );
        self.commit(s);
    }

    /// 루틴 인자 적재 중 표시(T-317).
    pub fn mark_args_loading(&mut self, id: ObjId) {
        let mut s = self.edit();
        if !matches!(s.args.get(&id), Some(ArgState::Loaded(_))) {
            s.args.insert(id, ArgState::Loading);
        }
        self.commit(s);
    }

    /// 루틴 인자 채움(이름 · 부가)(T-317).
    pub fn set_args(&mut self, id: ObjId, list: &[(String, String)]) {
        let entries: Vec<ArgEntry> = list
            .iter()
            .map(|(n, d)| ArgEntry {
                name: self.names.intern(n),
                detail: self.names.intern(d),
            })
            .collect();
        let mut s = self.edit();
        s.args.insert(id, ArgState::Loaded(Arc::new(entries)));
        self.commit(s);
    }

    /// 루틴 인자 되돌리기(실패 → 다음 요청 때 다시).
    pub fn reset_args(&mut self, id: ObjId) {
        let mut s = self.edit();
        s.args.remove(&id);
        self.commit(s);
    }

    pub fn mark_detail_loading(&mut self, id: ObjId) {
        let mut s = self.edit();
        if !matches!(s.details.get(&id), Some(DetailState::Loaded { .. })) {
            s.details.insert(id, DetailState::Loading);
        }
        self.commit(s);
    }

    /// 상세 되돌리기(실패 · 컬럼이 바뀜 → 다음 요청 때 다시).
    pub fn reset_detail(&mut self, id: ObjId) {
        let mut s = self.edit();
        s.details.remove(&id);
        self.commit(s);
    }

    /// 컬럼 상태 되돌리기(요청 실패 · 다음 요청 때 다시).
    pub fn reset_columns(&mut self, id: ObjId) {
        let mut s = self.edit();
        if let Some(slot) = s.cols.get_mut(id.0 as usize) {
            if matches!(slot, ColState::Loading) {
                *slot = ColState::Unknown;
            }
        }
        self.commit(s);
    }

    pub fn mark_columns_loading(&mut self, id: ObjId) {
        let mut s = self.edit();
        if let Some(slot) = s.cols.get_mut(id.0 as usize) {
            if !matches!(slot, ColState::Loaded { .. }) {
                *slot = ColState::Loading;
            }
        }
        self.commit(s);
    }

    /// 메모리 상한(47 §3): 넘치면 가장 오래 안 쓴 스키마의 컬럼부터 내린다(객체 목록은 유지).
    fn evict_if_needed(&mut self, now: u64) {
        let _ = now;
        while self.approx_bytes() > self.max_bytes {
            let Some((&victim, _)) = self.col_used.iter().min_by_key(|(_, &t)| t) else {
                break;
            };
            let mut s = self.edit();
            let mut dropped = 0;
            for (i, o) in s.objs.iter().enumerate() {
                if o.schema == victim && matches!(s.cols[i], ColState::Loaded { .. }) {
                    s.cols[i] = ColState::Unknown;
                    dropped += 1;
                }
            }
            self.commit(s);
            self.col_used.remove(&victim);
            if dropped == 0 {
                break;
            }
        }
    }

    /// 대략 메모리(바이트).
    #[must_use]
    pub fn approx_bytes(&self) -> usize {
        let s = &self.snap;
        let cols: usize = s
            .cols
            .iter()
            .map(|c| match c {
                ColState::Loaded { cols, .. } => cols.len() * 32,
                _ => 0,
            })
            .sum();
        let details: usize = s
            .details
            .values()
            .map(|d| match d {
                DetailState::Loaded { detail, .. } => {
                    64 + detail.keys.len() * 48
                        + detail.indexes.len() * 40
                        + detail.col_comments.len() * 16
                }
                _ => 8,
            })
            .sum();
        self.names.approx_bytes()
            + s.objs.len() * 40
            + cols
            + details
            + s.by_name.get().map_or(0, Vec::len) * 12
            + s.exact.len() * 24
            + s.schema_comments
                .values()
                .map(|m| m.tables.len() * 24 + m.cols.values().map(|v| v.len() * 16).sum::<usize>())
                .sum::<usize>()
    }

    /// 층별 대략 메모리(85 §5 · 메모리 창): (L1 이름·목록, L2 컬럼, L3 상세) 바이트.
    #[must_use]
    pub fn layer_bytes(&self) -> (usize, usize, usize) {
        let s = &self.snap;
        let l2: usize = s
            .cols
            .iter()
            .map(|c| match c {
                ColState::Loaded { cols, .. } => cols.len() * 32,
                _ => 0,
            })
            .sum();
        let l3: usize = s
            .details
            .values()
            .map(|d| match d {
                DetailState::Loaded { detail, .. } => {
                    64 + detail.keys.len() * 48
                        + detail.indexes.len() * 40
                        + detail.col_comments.len() * 16
                }
                _ => 8,
            })
            .sum();
        let l1 = self.names.approx_bytes()
            + s.objs.len() * 40
            + s.by_name.get().map_or(0, Vec::len) * 12
            + s.exact.len() * 24;
        (l1, l2, l3)
    }

    /// ★ 버킷 해제(미사용 판정 즉시 회수 · 사용자 09-23): 그 (스키마, 종류)의 객체 목록·정확 조회 열쇠·전역 이름 정렬·컬럼을
    /// 버리고 버킷을 없앤다(커버리지 = `Missing` · 다음 요청 때 다시 읽는다). 객체 행 자체는 id 안정성 때문에 남긴다(행당 40 B ·
    /// 컬럼이 무거운 쪽이고 그것은 비운다). 반환 = 실제로 비웠는가.
    pub fn drop_bucket(&mut self, schema: &str, kind: ObjectKind) -> bool {
        let Some(sc) = self.names.find(schema) else {
            return false;
        };
        let Some(b) = self.snap.buckets.get(&(sc, kind)).cloned() else {
            return false;
        };
        let mut s = self.edit();
        for id in &b.objs {
            let key = self.names.lower_key(s.objs[id.0 as usize].name);
            if s.exact.get(&(sc, key)) == Some(id) {
                s.exact.remove(&(sc, key));
            }
            s.cols[id.0 as usize] = ColState::Unknown;
            s.details.remove(id);
        }
        s.buckets.remove(&(sc, kind));
        s.by_name = OnceLock::new();
        self.commit(s);
        true
    }

    /// ★ 명시 갱신(79 §3 · T-187): `schema`(None = 전부)의 `Loaded` 버킷을 `Stale`로 — 목록은 살아 있어 완성은 후보를 내고,
    /// 다음 요청(`request_objects`)이 다시 읽는다. 반환 = 표시한 버킷 수.
    pub fn mark_stale(&mut self, schema: Option<&str>) -> usize {
        let want = schema.and_then(|s| self.names.find(s));
        if schema.is_some() && want.is_none() {
            return 0;
        }
        let mut s = self.edit();
        let mut n = 0;
        for ((sc, _), b) in s.buckets.iter_mut() {
            if want.is_some_and(|w| w != *sc) {
                continue;
            }
            if let Coverage::Loaded { at, n: cnt } = b.coverage {
                let mut nb = (**b).clone();
                nb.coverage = Coverage::Stale { at, n: cnt };
                *b = Arc::new(nb);
                n += 1;
            }
        }
        self.commit(s);
        n
    }

    /// ★ 명시 갱신: `schema`(None = 전부) 객체의 컬럼·상세를 `Unknown`으로(목록은 유지 · 다음 요청 때 다시). 반환 = 비운 객체 수.
    pub fn mark_columns_unknown(&mut self, schema: Option<&str>) -> usize {
        let want = schema.and_then(|s| self.names.find(s));
        if schema.is_some() && want.is_none() {
            return 0;
        }
        let mut s = self.edit();
        let mut n = 0;
        for i in 0..s.cols.len() {
            let sc = s.objs[i].schema;
            if want.is_some_and(|w| w != sc) {
                continue;
            }
            if matches!(s.cols[i], ColState::Loaded { .. }) {
                s.cols[i] = ColState::Unknown;
                s.details.remove(&ObjId(i as u32));
                n += 1;
            }
        }
        self.commit(s);
        n
    }

    /// ★ 보관용 정규화(T-275 D3 · DB 전환 때 떠나는 DB 의 저장소를 보관함에 넣기 직전): 되돌아왔을 때 **목록은 즉시**
    /// 쓰이고 나머지는 다시 읽히게 만든다. `mark_stale` 만으로는 모자라다 — 컬럼 · 상세 · 인자 · 코멘트에는 낡음 상태가
    /// 없어 옛 값이 남고, 보관 순간 `Loading` 이던 것은 응답이 전환 세대로 버려져 영영 "불러오는 중"이 되며, `Error` 는
    /// 다시 청하는 조건에 없다. 규칙: `Loaded`/`Stale` → `Stale` · 목록을 든 `Loading`(갱신 중이던 것) → `Stale` ·
    /// 빈 `Loading`/`Error` → `Missing` · `Names{upgrading}` → `Names` · 컬럼 · 상세 · 인자 · 코멘트 = 전부 비움.
    /// 반환 = 목록이 남은 버킷 수.
    pub fn park(&mut self) -> usize {
        let mut s = self.edit();
        let mut kept = 0;
        for b in s.buckets.values_mut() {
            let cov = match &b.coverage {
                Coverage::Loaded { at, n } | Coverage::Stale { at, n } => {
                    Coverage::Stale { at: *at, n: *n }
                }
                Coverage::Names { at, n, .. } => Coverage::Names {
                    at: *at,
                    n: *n,
                    upgrading: false,
                },
                Coverage::Loading if !b.objs.is_empty() => Coverage::Stale {
                    at: 0,
                    n: b.objs.len(),
                },
                Coverage::Loading | Coverage::Error { .. } | Coverage::Missing => Coverage::Missing,
            };
            if cov.has_list() {
                kept += 1;
            }
            if cov != b.coverage {
                let mut nb = (**b).clone();
                nb.coverage = cov;
                *b = Arc::new(nb);
            }
        }
        s.cols.fill(ColState::Unknown);
        s.details.clear();
        s.args.clear();
        s.col_comments.clear();
        s.comment_schemas.clear();
        s.schema_comments.clear();
        self.commit(s);
        self.col_used.clear();
        kept
    }

    /// 같은 상한의 빈 저장소(T-275 D3 · 통째 교체용 — `mem::take` 는 상한 0 인 저장소를 남겨 컬럼이 바로 내려간다).
    #[must_use]
    pub fn new_like(&self) -> MetaStore {
        MetaStore::new(self.max_bytes)
    }

    /// ★ 객체 **하나**의 컬럼·상세를 `Unknown`으로(테이블 새로 고침 · 10-21 사용자 "테이블 새로 고침 때 그 테이블 메타도 갱신") — 스키마
    /// 전체(`mark_columns_unknown`)와 달리 다른 객체는 건드리지 않는다. 코멘트는 [`Self::forget_comments`]가. 반환 = 비운 것이 있었는가.
    pub fn mark_object_unknown(&mut self, id: ObjId) -> bool {
        let mut s = self.edit();
        let i = id.0 as usize;
        let had = i < s.cols.len()
            && (matches!(s.cols[i], ColState::Loaded { .. }) || s.details.contains_key(&id));
        if i < s.cols.len() {
            s.cols[i] = ColState::Unknown;
        }
        s.details.remove(&id);
        self.commit(s);
        had
    }

    /// 상한 변경.
    pub fn set_max_bytes(&mut self, n: usize) {
        self.max_bytes = n.max(1 << 20);
        self.evict_if_needed(0);
    }

    /// 전부 비움(접속 해제).
    pub fn clear(&mut self) {
        self.names = Interner::default();
        self.snap = Arc::new(Snapshot::default());
        self.col_used.clear();
    }
}

/// 카탈로그 → 저장소 입력(호스트가 `nsql_catalog::ObjectInfo`에서 변환).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewObj {
    pub name: String,
    pub status: ObjStatus,
    pub modified: Option<u64>,
    pub comment: Option<String>,
    pub extra: Option<String>,
}

/// 제약 목록 → 컬럼 하나의 키 비트(`P` = PK · `R` = FK · `U` = UQ · 그 밖 = 0 · 여러 제약이면 합).
#[must_use]
pub fn key_bits_for(keys: &[KeyEntry], col: Sym) -> u8 {
    keys.iter()
        .filter(|k| k.cols.contains(&col))
        .fold(0u8, |b, k| {
            b | match k.kind {
                'P' => KEY_PK,
                'R' => KEY_FK,
                'U' => KEY_UQ,
                _ => 0,
            }
        })
}

/// 컬럼 목록에 제약의 키 비트를 입힌 새 목록 — 하나도 안 바뀌면 `None`(Arc 공유 유지).
fn with_key_bits(cols: &Arc<Vec<ColEntry>>, keys: &[KeyEntry]) -> Option<Arc<Vec<ColEntry>>> {
    let mut changed = false;
    let list: Vec<ColEntry> = cols
        .iter()
        .map(|c| {
            let key = c.key | key_bits_for(keys, c.name);
            if key != c.key {
                changed = true;
            }
            ColEntry { key, ..c.clone() }
        })
        .collect();
    changed.then(|| Arc::new(list))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewCol {
    pub name: String,
    pub data_type: String,
    pub nullable: Option<bool>,
    pub position: u16,
    pub default: Option<String>,
    pub comment: Option<String>,
    pub key: u8,
}

impl Snapshot {
    /// 정확 조회(대소문자 무시) — `schema`가 None이면 현재 스키마 → 전 스키마 순.
    #[must_use]
    pub fn lookup(&self, names: &Interner, schema: Option<&str>, name: &str) -> Option<ObjId> {
        let lname = name.to_lowercase();
        // O(1): 소문자 키 Sym이 인터닝돼 있지 않으면 그런 이름은 없다.
        let lkey = names.find(&lname)?;
        let find_in = |sc: Sym| -> Option<ObjId> { self.exact.get(&(sc, lkey)).copied() };
        match schema {
            Some(sc) => {
                let lsc = sc.to_lowercase();
                // 접속 스키마 목록에 없는 버킷(사전 `$dict` · 09-24 "ALL_TABLES 컬럼이 안 온다")도 인터닝된 이름으로 찾는다.
                let sym = self
                    .schemas
                    .iter()
                    .copied()
                    .find(|s| names.lower(*s) == lsc)
                    .or_else(|| names.find(sc))?;
                find_in(sym)
            }
            None => {
                if let Some(cur) = self.current_schema {
                    if let Some(id) = find_in(cur) {
                        return Some(id);
                    }
                }
                // 전 스키마: 정렬 배열 이진 탐색.
                let by_name = self.by_name_sorted(names);
                let i = by_name.partition_point(|(s, _)| names.lower(*s) < lname.as_str());
                by_name
                    .get(i)
                    .filter(|(s, _)| names.lower(*s) == lname)
                    .map(|(_, id)| *id)
            }
        }
    }

    /// ★ **이름 풀이 규칙대로**(사용자 09-30 · ORA-00942인데 링크가 정상으로 보이던 결함): 스키마가 없는 이름은 **현재 스키마**와
    /// `PUBLIC`(공용 시노님)에서만 찾는다 — 다른 스키마에만 있는 이름은 서버가 못 푸는 이름이므로 `None`. 현재 스키마를 아직 모르면
    /// (접속 직후) [`Snapshot::lookup`]의 전 스키마 조회로 폴백한다(모름 = 가정하지 않고 넓게).
    #[must_use]
    pub fn lookup_resolvable(
        &self,
        names: &Interner,
        schema: Option<&str>,
        name: &str,
    ) -> Option<ObjId> {
        self.lookup_resolvable_from(names, schema, None, name)
    }

    /// [`Snapshot::lookup_resolvable`] + **호출자의 현재 스키마**(`cur` · 탭 세션의 접속 스키마 — 같은 서버의 두 연결(APPDB·EDU01)이
    /// 한 메타를 공유할 때 스냅숏의 현재 스키마는 첫 연결의 것이라 틀린다 · 사용자 09-30). `cur` = None이면 스냅숏 값 · 그것도 없으면
    /// **없음**(전 스키마 폴백 없음).
    pub fn lookup_resolvable_from(
        &self,
        names: &Interner,
        schema: Option<&str>,
        cur: Option<&str>,
        name: &str,
    ) -> Option<ObjId> {
        if schema.is_some() {
            return self.lookup(names, schema, name);
        }
        let cur_sym = match cur {
            Some(c) => {
                let lc = c.to_lowercase();
                self.schemas
                    .iter()
                    .copied()
                    .find(|s| names.lower(*s) == lc)
                    .or_else(|| names.find(&lc))
            }
            None => self.current_schema,
        };
        // ★ 현재 스키마를 모르면 **없음**(전 스키마 폴백 금지 · 사용자 09-30 "판단 기준은 엄격하게" — 스키마 생략 = 현재 스키마 뜻).
        let cur = cur_sym?;
        let lkey = names.find(&name.to_lowercase())?;
        if let Some(id) = self.exact.get(&(cur, lkey)).copied() {
            return Some(id);
        }
        self.schemas
            .iter()
            .copied()
            .find(|s| names.lower(*s) == "public")
            .and_then(|pub_sym| self.exact.get(&(pub_sym, lkey)).copied())
    }

    /// ★ **후보 조회**(T-180 ⑦): 스키마 없이 쓴 이름이 현재 스키마에서 안 풀릴 때, **접속 스키마 전부**에서 같은 이름을 모은다
    /// (스키마 순서 · 종류 무관 · 대소문자 무시). 자동 폴백이 아니라 사용자가 고르는 후보 목록용(엄격 판정 유지 · 사용자 09-30).
    #[must_use]
    pub fn lookup_any_schema(&self, names: &Interner, name: &str) -> Vec<ObjId> {
        let Some(lkey) = names.find(&name.to_lowercase()) else {
            return Vec::new();
        };
        self.schemas
            .iter()
            .filter_map(|s| self.exact.get(&(*s, lkey)).copied())
            .collect()
    }

    /// 접두 조회(버킷 · 대소문자 무시 · `limit`) — O(log n + k).
    #[must_use]
    pub fn prefix(
        &self,
        names: &Interner,
        schema: Sym,
        kind: ObjectKind,
        prefix: &str,
        limit: usize,
    ) -> Vec<Hit> {
        let p = prefix.to_lowercase();
        let Some(b) = self.buckets.get(&(schema, kind)) else {
            return Vec::new();
        };
        let lo = b
            .objs
            .partition_point(|id| names.lower(self.objs[id.0 as usize].name) < p.as_str());
        b.objs[lo..]
            .iter()
            .take_while(|id| names.lower(self.objs[id.0 as usize].name).starts_with(&p))
            .take(limit)
            .map(|id| {
                let o = &self.objs[id.0 as usize];
                Hit {
                    id: *id,
                    schema: o.schema,
                    name: o.name,
                    kind: o.kind,
                }
            })
            .collect()
    }

    /// 전 스키마 접두 조회(스키마를 모를 때).
    #[must_use]
    /// 전 스키마 소문자 이름 정렬(지연 · 처음 부를 때 한 번 · 85 §6).
    fn by_name_sorted(&self, names: &Interner) -> &Vec<(Sym, ObjId)> {
        self.by_name.get_or_init(|| {
            let mut v: Vec<(Sym, ObjId)> = self
                .buckets
                .values()
                .flat_map(|b| b.objs.iter().copied())
                .map(|id| (names.lower_key(self.objs[id.0 as usize].name), id))
                .collect();
            v.sort_by(|a, b| names.get(a.0).cmp(names.get(b.0)));
            v
        })
    }

    pub fn prefix_any(&self, names: &Interner, prefix: &str, limit: usize) -> Vec<Hit> {
        let p = prefix.to_lowercase();
        let by_name = self.by_name_sorted(names);
        let lo = by_name.partition_point(|(s, _)| names.lower(*s) < p.as_str());
        by_name[lo..]
            .iter()
            .take_while(|(s, _)| names.lower(*s).starts_with(&p))
            .take(limit)
            .map(|(_, id)| {
                let o = &self.objs[id.0 as usize];
                Hit {
                    id: *id,
                    schema: o.schema,
                    name: o.name,
                    kind: o.kind,
                }
            })
            .collect()
    }

    /// 테이블 상세 상태(없으면 Unknown).
    #[must_use]
    pub fn detail(&self, id: ObjId) -> DetailState {
        self.details.get(&id).cloned().unwrap_or_default()
    }

    /// 루틴 인자 상태(T-317).
    pub fn args(&self, id: ObjId) -> ArgState {
        self.args.get(&id).cloned().unwrap_or_default()
    }

    /// 컬럼(없으면 상태만).
    #[must_use]
    pub fn columns(&self, id: ObjId) -> &ColState {
        self.cols.get(id.0 as usize).unwrap_or(&ColState::Unknown)
    }

    /// 컬럼 접두(대소문자 무시).
    #[must_use]
    pub fn column_prefix<'a>(
        &'a self,
        names: &'a Interner,
        id: ObjId,
        prefix: &str,
        limit: usize,
    ) -> Vec<&'a ColEntry> {
        let p = prefix.to_lowercase();
        match self.columns(id) {
            ColState::Loaded { cols, .. } => cols
                .iter()
                .filter(|c| names.lower(c.name).starts_with(&p))
                .take(limit)
                .collect(),
            _ => Vec::new(),
        }
    }

    #[must_use]
    pub fn coverage(&self, schema: Sym, kind: ObjectKind) -> Coverage {
        self.buckets
            .get(&(schema, kind))
            .map_or(Coverage::Missing, |b| b.coverage.clone())
    }

    #[must_use]
    pub fn object(&self, id: ObjId) -> Option<&ObjEntry> {
        self.objs.get(id.0 as usize)
    }

    /// ★ 객체의 테이블 코멘트(11-09): `ObjEntry.comment` → 없으면 **스키마 코멘트 지도**(상세 패널 `comments_of`와 같은 원천). hover 카드·
    ///   완성 카드는 이것을 본다 — 어느 길이 `comment`를 비워도(`load_bucket` 교체 등) 지도에 있으면 보인다. None = 모르거나 NULL.
    #[must_use]
    pub fn comment_of(&self, names: &Interner, id: ObjId) -> Option<Sym> {
        let o = self.objs.get(id.0 as usize)?;
        if o.comment.is_some() {
            return o.comment;
        }
        let key = names.lower_key(o.name);
        self.schema_comments
            .get(&o.schema)
            .and_then(|m| m.tables.get(&key).copied().flatten())
    }

    /// ★ 테이블 코멘트를 "알고 있는가"(값이 있거나 스키마 지도에 그 항목이 있음 = NULL도 앎 · 10-21) — Ctrl 링크 선적재가 상세(L3)를
    /// 청할지 판단(종전 = 컬럼 코멘트 유무로 판정 → 워머가 컬럼만 채운 테이블은 상세를 영영 안 청해 카드가 "(설명 없음)").
    #[must_use]
    pub fn comment_known(&self, names: &Interner, id: ObjId) -> bool {
        let Some(o) = self.objs.get(id.0 as usize) else {
            return false;
        };
        if o.comment.is_some() {
            return true;
        }
        let key = names.lower_key(o.name);
        self.schema_comments
            .get(&o.schema)
            .is_some_and(|m| m.tables.contains_key(&key))
    }
}

/// ★ T-227(218차 · 11-01): L3 **표시용 상세 캐시** — 탐색기 상세 패널의 렌더된 섹션(nsql-catalog `DetailSection`) 같은 "열쇠 → 값" 캐시의
///   공통 부품(85 §4 · 79 소유 규칙 = 메타 회수 원장 한 곳). 열쇠 = `DetailTarget::key`(`o:스키마.이름:종류` · `c:스키마.테이블.컬럼` · `i:…`) ·
///   `used` = 마지막 조회 시각(초) · `dirty` = 새로 고침 범위에 들어 다음 조회에 다시 읽어야 함(보이는 건 즉시 · 도착하면 교체) ·
///   `bytes` = 메모리 창 집계. 종전 `Explorer.detail_cache`(HashMap + 세 함수)를 이리로 옮김 — 탐색기는 타입을 붙인 인스턴스만 쥔다
///   (`MetaStore`는 타입 무관이라 형제 부품 · 같은 유휴 틱 `reclaim_meta`에서 함께 회수).
#[derive(Debug, Clone)]
pub struct L3Entry<T> {
    pub value: T,
    /// 마지막 조회 시각(초 · `MetaStore`의 `at`과 같은 시계).
    pub used: u64,
    pub bytes: usize,
    /// 새로 고침 범위에 들어 다음 조회에 다시 읽어야 한다(보이는 건 캐시 · 도착하면 교체).
    pub dirty: bool,
}

#[derive(Debug, Clone)]
pub struct L3Cache<T> {
    map: HashMap<String, L3Entry<T>>,
}

impl<T> Default for L3Cache<T> {
    fn default() -> Self {
        L3Cache {
            map: HashMap::new(),
        }
    }
}

impl<T> L3Cache<T> {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 넣기(같은 열쇠 = 교체 · dirty 해제).
    pub fn insert(&mut self, key: String, value: T, bytes: usize, now: u64) {
        self.map.insert(
            key,
            L3Entry {
                value,
                used: now,
                bytes,
                dirty: false,
            },
        );
    }

    /// 조회(= 사용 시각 갱신) · `stale` = dirty 또는 TTL(초) 지남 → 호출자는 보이는 건 그대로 쓰고 다시 읽어 교체한다.
    pub fn get(&mut self, key: &str, now: u64, ttl_secs: u64) -> Option<(&T, bool)> {
        let e = self.map.get_mut(key)?;
        let stale = e.dirty || now.saturating_sub(e.used) > ttl_secs;
        e.used = now;
        Some((&e.value, stale))
    }

    /// 범위 무효화(스키마 없음 = 전부 · 스키마 = 그 스키마 · 객체 = 그 객체와 하위/컬럼 · 판정 = [`l3_key_hit`]) · 반환 = 표시한 수.
    pub fn invalidate(&mut self, schema: Option<&str>, name: Option<&str>) -> usize {
        let mut n = 0;
        for (k, e) in &mut self.map {
            if l3_key_hit(k, schema, name) {
                e.dirty = true;
                n += 1;
            }
        }
        n
    }

    /// 회수(85 §4 · 유휴 틱): TTL 지난 미사용 항목 제거 · 개수 상한은 오래된 것부터 · 반환 = 비운 수.
    pub fn reclaim(&mut self, now: u64, ttl_secs: u64, max: usize) -> usize {
        let before = self.map.len();
        self.map
            .retain(|_, e| now.saturating_sub(e.used) <= ttl_secs);
        let max = max.max(1);
        if self.map.len() > max {
            let mut by_age: Vec<(u64, String)> =
                self.map.iter().map(|(k, e)| (e.used, k.clone())).collect();
            by_age.sort();
            for (_, k) in by_age.into_iter().take(self.map.len() - max) {
                self.map.remove(&k);
            }
        }
        before - self.map.len()
    }

    pub fn clear(&mut self) {
        self.map.clear();
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// 메모리 창 집계(값 크기 합).
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.map.values().map(|e| e.bytes).sum()
    }
}

/// 상세 캐시 열쇠(`o:스키마.이름:종류` · `c:스키마.테이블.컬럼` · `i:…`)가 무효화 범위에 드는가(순수 · 종전 탐색기 `detail_key_hit`).
#[must_use]
pub fn l3_key_hit(key: &str, schema: Option<&str>, name: Option<&str>) -> bool {
    let body = key.get(2..).unwrap_or("");
    match (schema, name) {
        (None, _) => true,
        (Some(sc), None) => body.starts_with(&format!("{sc}.")),
        (Some(sc), Some(n)) => {
            body.starts_with(&format!("{sc}.{n}:")) || body.starts_with(&format!("{sc}.{n}."))
        }
    }
}

#[cfg(test)]
mod l3_tests {
    use super::{l3_key_hit, L3Cache};

    /// 무효화 범위(09-26 · 탐색기에서 옮김): 전부 · 스키마 · 객체(하위/컬럼 포함) — 이름이 접두사인 다른 객체는 아님.
    #[test]
    fn key_hit_scope() {
        let o = "o:APPDB.EMP:Table";
        let c = "c:APPDB.EMP.NAME";
        let i = "i:APPDB.EMP:Indexes:EMP_PK";
        let other = "o:APPDB.EMP2:Table";
        let other_schema = "o:HR.EMP:Table";
        for k in [o, c, i, other, other_schema] {
            assert!(l3_key_hit(k, None, None));
        }
        assert!(l3_key_hit(o, Some("APPDB"), None));
        assert!(!l3_key_hit(other_schema, Some("APPDB"), None));
        assert!(l3_key_hit(o, Some("APPDB"), Some("EMP")));
        assert!(l3_key_hit(c, Some("APPDB"), Some("EMP")));
        assert!(l3_key_hit(i, Some("APPDB"), Some("EMP")));
        assert!(
            !l3_key_hit(other, Some("APPDB"), Some("EMP")),
            "EMP2는 EMP가 아니다"
        );
        assert!(!l3_key_hit(other_schema, Some("APPDB"), Some("EMP")));
        assert!(!l3_key_hit("x", Some("A"), None));
    }

    /// 조회 = 사용 시각 갱신 · stale = TTL 지남 또는 dirty(무효화 범위) · 다시 넣으면 dirty 해제 · bytes 집계.
    #[test]
    fn get_stale_dirty_and_bytes() {
        let mut c: L3Cache<&str> = L3Cache::new();
        c.insert("o:A.T:Table".into(), "t", 10, 100);
        c.insert("c:A.T.X".into(), "x", 5, 100);
        assert_eq!(c.len(), 2);
        assert_eq!(c.bytes(), 15);
        assert_eq!(c.get("o:A.T:Table", 150, 300), Some((&"t", false)));
        assert_eq!(
            c.get("o:A.T:Table", 500, 300),
            Some((&"t", true)),
            "TTL 300 지남(마지막 150)"
        );
        assert_eq!(
            c.get("o:A.T:Table", 510, 300),
            Some((&"t", false)),
            "조회가 사용 시각을 갱신했다"
        );
        assert_eq!(c.invalidate(Some("A"), Some("T")), 2, "객체 + 컬럼");
        assert_eq!(c.get("c:A.T.X", 511, 300), Some((&"x", true)));
        c.insert("c:A.T.X".into(), "x2", 6, 512);
        assert_eq!(c.get("c:A.T.X", 513, 300), Some((&"x2", false)));
        assert!(c.get("none", 0, 1).is_none());
        c.clear();
        assert!(c.is_empty());
    }

    /// 회수 = TTL 지난 것 제거 뒤 개수 상한(오래된 것부터) · 상한 0은 1로.
    #[test]
    fn reclaim_ttl_then_max() {
        let mut c: L3Cache<u8> = L3Cache::new();
        for (i, used) in [(1u8, 10u64), (2, 20), (3, 30), (4, 40)] {
            c.insert(format!("o:A.T{i}:Table"), i, 1, used);
        }
        assert_eq!(
            c.reclaim(100, 85, 10),
            1,
            "used 10만 TTL 85 밖(100-10=90 > 85 · 100-20=80은 안)"
        );
        assert_eq!(c.len(), 3);
        assert_eq!(c.reclaim(100, 1000, 2), 1, "상한 2 = 가장 오래된 T2 제거");
        assert!(c.get("o:A.T2:Table", 100, 1000).is_none());
        assert!(c.get("o:A.T4:Table", 100, 1000).is_some());
        assert_eq!(c.reclaim(100, 1000, 0), 1, "상한 0 = 1로 본다");
        assert_eq!(c.len(), 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ★ 이름 풀이(사용자 09-30): 스키마 없는 이름은 호출자의 현재 스키마 → PUBLIC 순 · 다른 스키마에만 있으면 None(전 스키마 폴백 없음)
    /// · 현재 스키마를 모르면(cur None · 스냅숏도 None) 없음(폴백 금지).
    #[test]
    fn lookup_resolvable_uses_caller_schema() {
        let mut m = MetaStore::new(1 << 20);
        m.set_schemas(
            &["APPDB".into(), "EDU01".into(), "PUBLIC".into()],
            Some("APPDB"),
        );
        m.load_bucket("EDU01", ObjectKind::Table, &[obj("TRX_DEMAND", 1)], 1);
        m.load_bucket("APPDB", ObjectKind::Table, &[obj("TB_PLAN", 1)], 1);
        m.load_bucket("PUBLIC", ObjectKind::Synonym, &[obj("DUAL", 1)], 1);
        let s = m.snapshot();
        let n = &m.names;
        assert!(s
            .lookup_resolvable_from(n, None, Some("EDU01"), "trx_demand")
            .is_some());
        assert!(
            s.lookup_resolvable_from(n, None, Some("APPDB"), "trx_demand")
                .is_none(),
            "다른 스키마 = 없음"
        );
        assert!(
            s.lookup_resolvable_from(n, None, None, "trx_demand")
                .is_none(),
            "스냅숏 현재(APPDB)"
        );
        assert!(
            s.lookup_resolvable_from(n, None, Some("APPDB"), "dual")
                .is_some(),
            "PUBLIC 시노님"
        );
        assert!(
            s.lookup_resolvable_from(n, Some("EDU01"), Some("APPDB"), "trx_demand")
                .is_some(),
            "명시 스키마"
        );
        let mut m2 = MetaStore::new(1 << 20);
        m2.set_schemas(&["EDU01".into()], None);
        m2.load_bucket("EDU01", ObjectKind::Table, &[obj("TRX_DEMAND", 1)], 1);
        assert!(
            m2.snapshot()
                .lookup_resolvable_from(&m2.names, None, None, "trx_demand")
                .is_none(),
            "현재 스키마 미상 = 없음(전 스키마 폴백 금지)"
        );
    }

    /// ★ 명시 갱신(79 §3 · T-187): `mark_stale`는 Loaded → Stale(목록·접두 조회는 그대로) · `mark_columns_unknown`은 컬럼·상세를 비움 ·
    /// T-180 ⑦ 후보 조회 — 스키마 없는 이름은 현재 스키마에서만 풀리고(엄격) · 후보는 접속 스키마 전부에서 모은다(종류 무관 · 대소문자 무시).
    #[test]
    fn candidates_across_schemas_without_fallback() {
        let mut m = MetaStore::new(1 << 20);
        m.set_schemas(&["hr".into(), "fin".into(), "ops".into()], Some("hr"));
        m.load_bucket("hr", ObjectKind::Table, &[obj("EMP", 1)], 1);
        m.load_bucket(
            "fin",
            ObjectKind::Table,
            &[obj("ACCT", 1), obj("LEDGER", 1)],
            1,
        );
        m.load_bucket("ops", ObjectKind::View, &[obj("ACCT", 1)], 1);
        let s = m.snapshot();
        // 현재 스키마(hr)에 없는 ACCT = 못 푼다(폴백 없음).
        assert_eq!(
            s.lookup_resolvable_from(&m.names, None, Some("hr"), "acct"),
            None
        );
        // 후보 = fin.ACCT(테이블) · ops.ACCT(뷰) — 스키마 순서.
        let c = s.lookup_any_schema(&m.names, "Acct");
        let got: Vec<(String, ObjectKind)> = c
            .iter()
            .filter_map(|id| s.object(*id))
            .map(|o| (m.names.get(o.schema).to_string(), o.kind))
            .collect();
        assert_eq!(
            got,
            vec![
                ("fin".to_string(), ObjectKind::Table),
                ("ops".to_string(), ObjectKind::View)
            ]
        );
        assert!(s.lookup_any_schema(&m.names, "nothing").is_empty());
    }

    /// 스키마를 주면 그 스키마만 · 모르는 스키마 = 0.
    #[test]
    fn mark_stale_and_columns_unknown_keep_lists() {
        let mut m = MetaStore::new(1 << 20);
        m.set_schemas(&["hr".into(), "fin".into()], Some("hr"));
        m.load_bucket("hr", ObjectKind::Table, &[obj("EMP", 1)], 1);
        m.load_bucket("fin", ObjectKind::Table, &[obj("ACCT", 1)], 1);
        let emp = m
            .snapshot()
            .lookup(&m.names, Some("hr"), "EMP")
            .expect("emp");
        m.set_columns(
            emp,
            &[NewCol {
                name: "EMPNO".into(),
                data_type: "NUMBER".into(),
                ..Default::default()
            }],
            1,
        );
        assert_eq!(m.mark_stale(Some("nope")), 0);
        assert_eq!(m.mark_stale(Some("hr")), 1, "hr 버킷 하나");
        let s = m.snapshot();
        let hr = m.names.find("hr").expect("hr");
        let fin = m.names.find("fin").expect("fin");
        assert!(matches!(
            s.coverage(hr, ObjectKind::Table),
            Coverage::Stale { n: 1, .. }
        ));
        assert!(matches!(
            s.coverage(fin, ObjectKind::Table),
            Coverage::Loaded { .. }
        ));
        assert_eq!(
            s.prefix(&m.names, hr, ObjectKind::Table, "e", 10).len(),
            1,
            "목록은 그대로"
        );
        assert!(matches!(s.columns(emp), ColState::Loaded { .. }));
        assert_eq!(m.mark_columns_unknown(Some("fin")), 0, "fin은 컬럼 없음");
        assert_eq!(m.mark_columns_unknown(None), 1);
        assert!(matches!(m.snapshot().columns(emp), ColState::Unknown));
        // 다시 읽으면 Loaded로.
        m.mark_loading("hr", ObjectKind::Table);
        m.load_bucket("hr", ObjectKind::Table, &[obj("EMP", 1)], 2);
        assert!(matches!(
            m.snapshot().coverage(hr, ObjectKind::Table),
            Coverage::Loaded { .. }
        ));
    }

    /// T-275 D3: 보관용 정규화 — 목록은 남고(Stale) 다시 읽히지 않을 상태(읽는 중 · 오류 · 컬럼)는 남지 않는다.
    #[test]
    fn park_keeps_lists_and_drops_states_that_would_never_reload() {
        let mut m = MetaStore::new(1 << 20);
        m.set_schemas(&["dbo".into()], Some("dbo"));
        m.load_bucket("dbo", ObjectKind::Table, &[obj("T1", 1)], 1);
        m.load_bucket("dbo", ObjectKind::View, &[obj("V1", 1)], 1);
        // 뷰 = 갱신 중(목록을 든 Loading) · 프로시저 = 처음 읽는 중(빈 Loading).
        m.mark_stale(Some("dbo"));
        m.mark_loading("dbo", ObjectKind::View);
        m.mark_loading("dbo", ObjectKind::Procedure);
        let t1 = m
            .snapshot()
            .lookup(&m.names, Some("dbo"), "T1")
            .expect("t1");
        let v1 = m
            .snapshot()
            .lookup(&m.names, Some("dbo"), "V1")
            .expect("v1");
        m.set_columns(
            t1,
            &[NewCol {
                name: "ID".into(),
                data_type: "int".into(),
                ..Default::default()
            }],
            1,
        );
        m.mark_columns_loading(v1);
        assert_eq!(m.park(), 2, "목록이 남은 버킷 = 테이블 · 뷰");
        let s = m.snapshot();
        let dbo = m.names.find("dbo").expect("dbo");
        assert!(matches!(
            s.coverage(dbo, ObjectKind::Table),
            Coverage::Stale { n: 1, .. }
        ));
        assert!(matches!(
            s.coverage(dbo, ObjectKind::View),
            Coverage::Stale { n: 1, .. }
        ));
        assert!(matches!(
            s.coverage(dbo, ObjectKind::Procedure),
            Coverage::Missing
        ));
        assert!(matches!(s.columns(t1), ColState::Unknown));
        assert!(matches!(s.columns(v1), ColState::Unknown));
        assert_eq!(s.prefix(&m.names, dbo, ObjectKind::Table, "t", 10).len(), 1);
        // 상한은 물려받는다(통째 교체용).
        assert_eq!(m.new_like().max_bytes, m.max_bytes);
    }

    fn obj(name: &str, modified: u64) -> NewObj {
        NewObj {
            name: name.into(),
            modified: Some(modified),
            ..NewObj::default()
        }
    }

    /// M1(T-184): 같은 소문자 이름의 객체 둘(오버로드 = extra 가 다름 · 대소문자만 다른 이름)은 다시 읽어도 둘 다 살아 있어야 한다.
    #[test]
    fn same_lower_name_objects_survive_reload() {
        let ov = |name: &str, ex: Option<&str>| NewObj {
            name: name.into(),
            extra: ex.map(str::to_string),
            ..NewObj::default()
        };
        let cases: [(&str, Vec<NewObj>); 2] = [
            (
                "overload",
                vec![ov("f", Some("(integer)")), ov("f", Some("(text)"))],
            ),
            ("case", vec![ov("Emp", None), ov("EMP", None)]),
        ];
        for (what, items) in cases {
            let mut m = MetaStore::new(64 << 20);
            m.set_schemas(&["public".into()], Some("public"));
            let sc = m.snapshot().schemas[0];
            let mut first: Vec<ObjId> = Vec::new();
            for round in 0..3u64 {
                m.load_bucket("public", ObjectKind::Function, &items, 10 + round);
                let s = m.snapshot();
                let b = &s.buckets[&(sc, ObjectKind::Function)];
                let mut ids = b.objs.clone();
                ids.sort_by_key(|i| i.0);
                ids.dedup();
                assert_eq!(ids.len(), 2, "{what} round {round}: 버킷의 id {:?}", b.objs);
                let mut got: Vec<(String, Option<String>)> = b
                    .objs
                    .iter()
                    .map(|i| {
                        let o = s.object(*i).unwrap();
                        (
                            m.names.get(o.name).to_string(),
                            o.extra.map(|e| m.names.get(e).to_string()),
                        )
                    })
                    .collect();
                got.sort();
                let mut want: Vec<(String, Option<String>)> = items
                    .iter()
                    .map(|i| (i.name.clone(), i.extra.clone()))
                    .collect();
                want.sort();
                assert_eq!(got, want, "{what} round {round}");
                if round == 0 {
                    first = ids;
                } else {
                    assert_eq!(ids, first, "{what} round {round}: id 가 바뀌었다");
                }
            }
        }
    }

    /// M1 난수 대조(단순 모델 = 입력 목록 그대로): L1 → L2 → L2 … 300회 — 매번 버킷의 (이름, 부가) 다중집합 = 입력 ·
    /// 같은 id 두 번 없음 · 살아 있는 id 는 한 버킷에만 · 입력이 직전과 같으면 id 배정도 같고 변경 0.
    #[test]
    fn diff_matches_simple_model_random() {
        let pool = ["f", "F", "g", "Emp", "EMP", "h"];
        let extras = [None, Some("(a)"), Some("(b)"), Some("(c)")];
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut rnd = |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        let mut m = MetaStore::new(64 << 20);
        m.set_schemas(&["public".into()], Some("public"));
        let sc = m.snapshot().schemas[0];
        let kind = ObjectKind::Function;
        let mut prev: Option<(Vec<NewObj>, Vec<ObjId>)> = None;
        for round in 0..300u64 {
            let same = prev.is_some() && rnd(4) == 0;
            let items: Vec<NewObj> = if same {
                prev.as_ref().unwrap().0.clone()
            } else {
                let mut v = Vec::new();
                for name in pool {
                    let n = rnd(4) as usize; // 0~3 오버로드
                    let start = rnd(4) as usize;
                    for k in 0..n {
                        v.push(NewObj {
                            name: name.into(),
                            extra: extras[(start + k) % 4].map(str::to_string),
                            ..NewObj::default()
                        });
                    }
                }
                v.sort_by(|a, b| {
                    (a.name.to_lowercase(), &a.extra).cmp(&(b.name.to_lowercase(), &b.extra))
                });
                v
            };
            let l1 = round == 0;
            let changed = if l1 {
                let names: Vec<(ObjectKind, String, String)> = items
                    .iter()
                    .map(|i| (kind, i.name.clone(), i.extra.clone().unwrap_or_default()))
                    .collect();
                m.load_names_x("public", &[kind, ObjectKind::Table], &names, 1);
                0
            } else {
                m.load_bucket("public", kind, &items, 10 + round).1
            };
            let s = m.snapshot();
            let b = &s.buckets[&(sc, kind)];
            assert!(MetaStore::bucket_ids_unique(&b.objs), "round {round}");
            let mut all: Vec<u32> = s
                .buckets
                .values()
                .flat_map(|b| b.objs.iter().map(|i| i.0))
                .collect();
            let total = all.len();
            all.sort_unstable();
            all.dedup();
            assert_eq!(all.len(), total, "round {round}: id 가 두 버킷에");
            let mut got: Vec<(String, Option<String>)> = b
                .objs
                .iter()
                .map(|i| {
                    let o = s.object(*i).unwrap();
                    (
                        m.names.get(o.name).to_string(),
                        o.extra.map(|e| m.names.get(e).to_string()),
                    )
                })
                .collect();
            got.sort();
            let mut want: Vec<(String, Option<String>)> = items
                .iter()
                .map(|i| (i.name.clone(), i.extra.clone()))
                .collect();
            want.sort();
            assert_eq!(got, want, "round {round}");
            if same && !l1 && round > 1 {
                assert_eq!(
                    b.objs,
                    prev.as_ref().unwrap().1,
                    "round {round}: 같은 입력인데 id 배정이 달라졌다"
                );
                assert_eq!(changed, 0, "round {round}");
            }
            prev = Some((items, b.objs.clone()));
        }
    }

    /// M1: L2 로 읽은 버킷(오버로드 둘)은 L1 이름 층을 다시 읽어도 줄지 않는다(L1 은 Loaded 버킷을 건드리지 않는다).
    #[test]
    fn names_reload_does_not_shrink_loaded_overloads() {
        let mut m = MetaStore::new(64 << 20);
        m.set_schemas(&["public".into()], Some("public"));
        let sc = m.snapshot().schemas[0];
        let ov = |ex: &str| NewObj {
            name: "f".into(),
            extra: Some(ex.into()),
            ..NewObj::default()
        };
        m.load_bucket("public", ObjectKind::Function, &[ov("(a)"), ov("(b)")], 5);
        let before = m.snapshot().buckets[&(sc, ObjectKind::Function)]
            .objs
            .clone();
        m.load_names(
            "public",
            &[ObjectKind::Function],
            &[(ObjectKind::Function, "f".into())],
            6,
        );
        assert_eq!(
            m.snapshot().buckets[&(sc, ObjectKind::Function)].objs,
            before
        );
    }

    /// 버킷 채움 → 접두/정확 조회 → 디프(변경·추가·삭제 · ObjId 유지 · 수정 시각 바뀌면 컬럼 Unknown).
    #[test]
    fn bucket_lookup_prefix_and_diff_keeps_ids() {
        let mut m = MetaStore::new(64 << 20);
        m.set_schemas(&["HR".into(), "SALES".into()], Some("HR"));
        let hr = m.snapshot().schemas[0];
        let items = vec![
            obj("EMP", 1),
            obj("Dept", 1),
            obj("emp_hist", 1),
            obj("JOBS", 1),
        ];
        let (a, c, r) = m.load_bucket("HR", ObjectKind::Table, &items, 10);
        assert_eq!((a, c, r), (4, 0, 0));
        let s = m.snapshot();
        let hits = s.prefix(&m.names, hr, ObjectKind::Table, "em", 10);
        let names: Vec<&str> = hits.iter().map(|h| m.names.get(h.name)).collect();
        assert_eq!(names, vec!["EMP", "emp_hist"], "소문자 정렬 · 접두");
        let id = s.lookup(&m.names, None, "dept").expect("현재 스키마에서");
        assert_eq!(m.names.get(s.object(id).unwrap().name), "Dept");
        assert!(s.lookup(&m.names, Some("hr"), "jobs").is_some());
        assert!(s.lookup(&m.names, Some("SALES"), "EMP").is_none());
        // 컬럼
        m.set_columns(
            id,
            &[
                NewCol {
                    name: "DEPT_ID".into(),
                    data_type: "NUMBER".into(),
                    position: 1,
                    key: KEY_PK,
                    ..NewCol::default()
                },
                NewCol {
                    name: "DNAME".into(),
                    data_type: "VARCHAR2".into(),
                    position: 2,
                    ..NewCol::default()
                },
            ],
            11,
        );
        let s = m.snapshot();
        assert_eq!(s.column_prefix(&m.names, id, "d", 10).len(), 2);
        assert_eq!(s.column_prefix(&m.names, id, "dn", 10).len(), 1);
        // 디프: Dept 수정(컬럼 Unknown) · JOBS 삭제 · NEW 추가 · EMP 그대로(id 유지)
        let emp_id = s.lookup(&m.names, Some("HR"), "EMP").unwrap();
        let items2 = vec![
            obj("EMP", 1),
            obj("Dept", 2),
            obj("emp_hist", 1),
            obj("NEW_T", 1),
        ];
        let (a, c, r) = m.load_bucket("HR", ObjectKind::Table, &items2, 20);
        assert_eq!((a, c, r), (1, 1, 1));
        let s = m.snapshot();
        assert_eq!(
            s.lookup(&m.names, Some("HR"), "EMP"),
            Some(emp_id),
            "ObjId 유지"
        );
        assert!(
            matches!(s.columns(id), ColState::Unknown),
            "수정 시각 바뀜 → 컬럼 Unknown"
        );
        assert!(s.lookup(&m.names, Some("HR"), "JOBS").is_none(), "삭제");
        assert!(matches!(
            s.coverage(hr, ObjectKind::Table),
            Coverage::Loaded { n: 4, .. }
        ));
        // 전 스키마 접두
        m.load_bucket("SALES", ObjectKind::View, &[obj("EMP_V", 1)], 21);
        let s = m.snapshot();
        let any = s.prefix_any(&m.names, "emp", 10);
        assert_eq!(any.len(), 3, "EMP · emp_hist · EMP_V");
        // 부분 서비스 표시
        m.mark_loading("SALES", ObjectKind::Table);
        assert_eq!(
            m.snapshot()
                .coverage(m.snapshot().schemas[1], ObjectKind::Table),
            Coverage::Loading
        );
    }

    /// 메모리 상한: 오래 안 쓴 스키마 컬럼부터 내린다(객체 목록 유지).
    #[test]
    fn eviction_drops_old_schema_columns_first() {
        let mut m = MetaStore::new(1 << 20);
        m.set_schemas(&["A".into(), "B".into()], Some("A"));
        m.load_bucket("A", ObjectKind::Table, &[obj("T1", 1)], 1);
        m.load_bucket("B", ObjectKind::Table, &[obj("T2", 1)], 1);
        let s = m.snapshot();
        let t1 = s.lookup(&m.names, Some("A"), "T1").unwrap();
        let t2 = s.lookup(&m.names, Some("B"), "T2").unwrap();
        let cols: Vec<NewCol> = (0..2000)
            .map(|i| NewCol {
                name: format!("C{i}"),
                data_type: "INT".into(),
                position: i as u16,
                ..NewCol::default()
            })
            .collect();
        m.set_columns(t1, &cols, 1);
        m.set_columns(t2, &cols, 2);
        m.set_max_bytes(1 << 20); // 낮은 상한 → 오래된 A부터
        let s = m.snapshot();
        assert!(
            matches!(s.columns(t1), ColState::Unknown)
                || matches!(s.columns(t2), ColState::Loaded { .. })
        );
        assert!(
            s.object(t1).is_some() && s.object(t2).is_some(),
            "객체 목록은 유지"
        );
    }

    /// 버킷 해제(미사용 즉시 회수 · 09-23): 목록·정확 조회·전역 정렬·컬럼이 비고 커버리지는 Missing · 다른 버킷은 그대로.
    #[test]
    fn drop_bucket_clears_index_and_columns_but_keeps_others() {
        let mut m = MetaStore::new(1 << 24);
        m.set_schemas(&["A".into(), "B".into()], Some("A"));
        m.load_bucket(
            "A",
            ObjectKind::Table,
            &[NewObj {
                name: "T1".into(),
                ..Default::default()
            }],
            1,
        );
        m.load_bucket(
            "B",
            ObjectKind::Table,
            &[NewObj {
                name: "T2".into(),
                ..Default::default()
            }],
            1,
        );
        let id = m.snapshot().lookup(&m.names, Some("B"), "t2").unwrap();
        m.set_columns(
            id,
            &[NewCol {
                name: "C".into(),
                ..Default::default()
            }],
            1,
        );
        assert!(m.drop_bucket("B", ObjectKind::Table));
        let s = m.snapshot();
        assert!(matches!(
            s.coverage(m.names.find("B").unwrap(), ObjectKind::Table),
            Coverage::Missing
        ));
        assert!(s.lookup(&m.names, Some("B"), "T2").is_none());
        assert!(matches!(s.columns(id), ColState::Unknown));
        assert!(s
            .prefix_any(&m.names, "t", 10)
            .iter()
            .all(|h| m.names.get(h.name) != "T2"));
        assert!(
            s.lookup(&m.names, Some("A"), "T1").is_some(),
            "다른 버킷은 그대로"
        );
        assert!(
            !m.drop_bucket("B", ObjectKind::Table),
            "두 번째는 비울 것이 없다"
        );
        assert!(!m.drop_bucket("ZZ", ObjectKind::Table));
    }

    /// 스키마 목록에 없는 버킷(사전 `$dict`)도 스키마를 지정한 조회로 찾는다(09-24 `ALL_TABLES` 컬럼 요청 누락의 원인).
    #[test]
    fn lookup_finds_objects_in_buckets_outside_schema_list() {
        let mut m = MetaStore::new(1 << 24);
        m.set_schemas(&["APPDB".into()], Some("APPDB"));
        m.load_bucket(
            "$dict",
            ObjectKind::View,
            &[NewObj {
                name: "ALL_TABLES".into(),
                ..Default::default()
            }],
            1,
        );
        let s = m.snapshot();
        assert!(s.lookup(&m.names, Some("$dict"), "all_tables").is_some());
        assert!(s.lookup(&m.names, Some("APPDB"), "ALL_TABLES").is_none());
        assert!(
            s.lookup(&m.names, None, "ALL_TABLES").is_some(),
            "전 스키마 조회에도 든다"
        );
    }
}

#[cfg(test)]
mod layer_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn kinds() -> Vec<ObjectKind> {
        vec![ObjectKind::Table, ObjectKind::View]
    }

    /// L1: 이름만으로 버킷(빈 종류도 `Names{n:0}`) · 소비자는 `has_list` · L2 승격(`load_bucket`)은 같은 이름의 id를 유지 ·
    /// 이미 Loaded인 버킷은 L1이 내리지 않는다.
    #[test]
    fn names_layer_then_upgrade_keeps_ids() {
        let mut m = MetaStore::new(1 << 20);
        let names = vec![
            (ObjectKind::Table, "EMP".to_string()),
            (ObjectKind::Table, "DEPT".to_string()),
        ];
        assert_eq!(m.load_names("HR", &kinds(), &names, 10), 2);
        let snap = m.snapshot();
        let hr = m.names.find("HR").unwrap();
        assert!(snap.coverage(hr, ObjectKind::Table).has_list());
        assert!(
            matches!(
                snap.coverage(hr, ObjectKind::View),
                Coverage::Names { n: 0, .. }
            ),
            "빈 종류 = 부정 캐시"
        );
        let emp = snap.lookup(&m.names, Some("HR"), "emp").unwrap();
        // 승격 중에도 목록은 산다.
        m.mark_loading("HR", ObjectKind::Table);
        assert!(matches!(
            m.snapshot().coverage(hr, ObjectKind::Table),
            Coverage::Names {
                upgrading: true,
                ..
            }
        ));
        let objs = vec![
            NewObj {
                name: "EMP".into(),
                status: ObjStatus::Valid,
                ..Default::default()
            },
            NewObj {
                name: "DEPT".into(),
                status: ObjStatus::Valid,
                ..Default::default()
            },
            NewObj {
                name: "NEW_T".into(),
                status: ObjStatus::Valid,
                ..Default::default()
            },
        ];
        let (added, _, removed) = m.load_bucket("HR", ObjectKind::Table, &objs, 20);
        assert_eq!((added, removed), (1, 0));
        let snap = m.snapshot();
        assert_eq!(
            snap.lookup(&m.names, Some("HR"), "emp"),
            Some(emp),
            "id 유지"
        );
        assert!(matches!(
            snap.coverage(hr, ObjectKind::Table),
            Coverage::Loaded { n: 3, .. }
        ));
        // L1을 다시 채워도 Loaded는 그대로.
        m.load_names("HR", &kinds(), &names, 30);
        assert!(matches!(
            m.snapshot().coverage(hr, ObjectKind::Table),
            Coverage::Loaded { n: 3, .. }
        ));
    }

    /// ★ T-178 마감(11-04): 컬럼 키 비트는 상세(제약)에서 — 컬럼 먼저·상세 나중 / 상세 먼저·컬럼 나중 모두 PK·FK·UQ 표식 · 바뀐 것 없으면 Arc 공유.
    #[test]
    fn column_key_bits_follow_table_detail_in_both_orders() {
        let mut m = MetaStore::new(1 << 20);
        let t = |n: &str| NewObj {
            name: n.into(),
            ..Default::default()
        };
        m.load_bucket("HR", ObjectKind::Table, &[t("EMP"), t("DEPT")], 1);
        let snap = m.snapshot();
        let emp = snap.lookup(&m.names, Some("HR"), "EMP").unwrap();
        let dept = snap.lookup(&m.names, Some("HR"), "DEPT").unwrap();
        let col = |n: &str| NewCol {
            name: n.into(),
            data_type: "INT".into(),
            ..Default::default()
        };
        let detail = NewDetail {
            keys: vec![
                ("PK_EMP".into(), 'P', vec!["ID".into()], None, vec![]),
                (
                    "FK_EMP_DEPT".into(),
                    'R',
                    vec!["DEPT_ID".into()],
                    Some("DEPT".into()),
                    vec!["ID".into()],
                ),
                ("UQ_EMP_MAIL".into(), 'U', vec!["MAIL".into()], None, vec![]),
            ],
            ..Default::default()
        };
        // 컬럼 먼저 → 상세 나중.
        m.set_columns(
            emp,
            &[col("ID"), col("DEPT_ID"), col("MAIL"), col("NAME")],
            10,
        );
        let before = match &m.snapshot().cols[emp.0 as usize] {
            ColState::Loaded { cols, .. } => cols.clone(),
            _ => panic!(),
        };
        assert!(before.iter().all(|c| c.key == 0));
        m.set_detail(emp, &detail, 11);
        let after = match &m.snapshot().cols[emp.0 as usize] {
            ColState::Loaded { cols, at } => {
                assert_eq!(*at, 10, "컬럼 시각은 그대로");
                cols.clone()
            }
            _ => panic!(),
        };
        let bits: Vec<u8> = after.iter().map(|c| c.key).collect();
        assert_eq!(bits, vec![KEY_PK, KEY_FK, KEY_UQ, 0]);
        // 상세 먼저 → 컬럼 나중(DEPT).
        m.set_detail(
            dept,
            &NewDetail {
                keys: vec![("PK_DEPT".into(), 'P', vec!["ID".into()], None, vec![])],
                ..Default::default()
            },
            12,
        );
        m.set_columns(dept, &[col("ID"), col("NAME")], 13);
        let d: Vec<u8> = match &m.snapshot().cols[dept.0 as usize] {
            ColState::Loaded { cols, .. } => cols.iter().map(|c| c.key).collect(),
            _ => panic!(),
        };
        assert_eq!(d, vec![KEY_PK, 0]);
        // 같은 상세를 다시 넣어도 컬럼 Arc는 그대로(바뀐 것 없음).
        let arc_before = match &m.snapshot().cols[emp.0 as usize] {
            ColState::Loaded { cols, .. } => Arc::as_ptr(cols),
            _ => panic!(),
        };
        m.set_detail(emp, &detail, 14);
        let arc_after = match &m.snapshot().cols[emp.0 as usize] {
            ColState::Loaded { cols, .. } => Arc::as_ptr(cols),
            _ => panic!(),
        };
        assert_eq!(arc_before, arc_after);
        let keys_vec: Vec<KeyEntry> = Vec::new();
        assert_eq!(key_bits_for(&keys_vec, Sym(0)), 0);
    }

    /// L3 회수: 상세는 TTL·상한(오래된 것부터) · 컬럼은 현재 스키마 밖 + TTL.
    #[test]
    fn reclaim_details_by_ttl_and_cap_and_cold_columns() {
        let mut m = MetaStore::new(1 << 20);
        let t = |n: &str| NewObj {
            name: n.into(),
            ..Default::default()
        };
        m.load_bucket("HR", ObjectKind::Table, &[t("A"), t("B"), t("C")], 1);
        m.load_bucket("SALES", ObjectKind::Table, &[t("S1")], 1);
        let snap = m.snapshot();
        let ids: Vec<ObjId> = ["A", "B", "C"]
            .iter()
            .map(|n| snap.lookup(&m.names, Some("HR"), n).unwrap())
            .collect();
        let s1 = snap.lookup(&m.names, Some("SALES"), "S1").unwrap();
        let col = NewCol {
            name: "X".into(),
            data_type: "INT".into(),
            ..Default::default()
        };
        for (i, id) in ids.iter().enumerate() {
            m.set_detail(*id, &NewDetail::default(), 100 + i as u64 * 10);
            m.set_columns(*id, std::slice::from_ref(&col), 100);
        }
        m.set_columns(s1, std::slice::from_ref(&col), 100);
        let hr = m.names.find("HR");
        // TTL 25 → at 100·110 만료(now 140) · 상한 1 → 남은 120 중 하나만 → 셋 다? 아니: 만료 둘 + 상한 안 = 셋 중 둘 비움.
        let (d, c) = m.reclaim(140, hr, 1, 25, 30);
        assert_eq!(d, 2, "TTL 만료 둘 · 남은 하나는 상한 1 안");
        assert_eq!(c, 1, "현재 스키마(HR) 컬럼은 남고 SALES만 비움");
        assert!(matches!(m.snapshot().columns(s1), ColState::Unknown));
        assert!(matches!(
            m.snapshot().columns(ids[0]),
            ColState::Loaded { .. }
        ));
        // 상한만(TTL 0) → 남은 상세 1개는 상한 1 안 → 0.
        assert_eq!(m.reclaim(1000, None, 1, 0, 0), (0, 0));
    }

    /// ★ 10-21(사용자 "테이블 새로 고침 때 그 테이블 메타도 갱신"): 객체 하나만 컬럼·상세 Unknown · 다른 객체는 그대로 · 두 번째 = false.
    #[test]
    fn mark_object_unknown_touches_one_object_only() {
        let mut m = MetaStore::new(1 << 20);
        m.set_schemas(&["HR".into()], Some("HR"));
        m.load_names(
            "HR",
            &[ObjectKind::Table],
            &[
                (ObjectKind::Table, "EMP".into()),
                (ObjectKind::Table, "DEPT".into()),
            ],
            1,
        );
        let s = m.snapshot();
        let emp = s.lookup(&m.names, Some("HR"), "EMP").unwrap();
        let dept = s.lookup(&m.names, Some("HR"), "DEPT").unwrap();
        let col = |n: &str| NewCol {
            name: n.into(),
            data_type: "NUMBER".into(),
            ..Default::default()
        };
        m.set_columns(emp, &[col("EMPNO")], 1);
        m.set_columns(dept, &[col("DEPTNO")], 1);
        assert!(m.mark_object_unknown(emp));
        let s = m.snapshot();
        assert!(matches!(s.columns(emp), ColState::Unknown));
        assert!(
            matches!(s.columns(dept), ColState::Loaded { .. }),
            "다른 객체는 그대로"
        );
        assert!(!m.mark_object_unknown(emp), "이미 비어 있음");
        assert!(!m.mark_object_unknown(ObjId(999)), "없는 id = 안전");
    }

    /// ★ 10-21(134차 win · 사용자 "탐색기 상세엔 설명이 있는데 hover 카드엔 없음"): 테이블 단위로 받은 코멘트도 메타에 들어가고(카드가 본다) ·
    /// 스키마 "다 읽음" 표시는 건드리지 않으며 · 잊기(갱신·`COMMENT ON`)는 테이블/스키마/전체 범위로 지운다.
    #[test]
    fn object_comments_feed_meta_and_forget_scopes() {
        let mut m = MetaStore::new(1 << 20);
        m.set_schemas(&["HR".into()], Some("HR"));
        m.load_names(
            "HR",
            &[ObjectKind::Table],
            &[
                (ObjectKind::Table, "EMP".into()),
                (ObjectKind::Table, "DEPT".into()),
            ],
            1,
        );
        let s = m.snapshot();
        let emp = s.lookup(&m.names, Some("HR"), "EMP").unwrap();
        let dept = s.lookup(&m.names, Some("HR"), "DEPT").unwrap();
        assert!(!s.comment_known(&m.names, emp), "아직 모름");
        // 1) 테이블 단위 등재 → 객체·지도 둘 다 · 스키마 완료 표시는 없음 · 지도 조회는 그 항목만 답한다.
        m.set_object_comments(
            "HR",
            "EMP",
            Some("사원"),
            &[("ID".into(), Some("사번".into()))],
        );
        let s = m.snapshot();
        assert_eq!(
            s.objs[emp.0 as usize]
                .comment
                .map(|c| m.names.get(c).to_string()),
            Some("사원".to_string())
        );
        assert!(s.comment_known(&m.names, emp));
        assert!(
            !m.has_schema_comments("HR"),
            "테이블 단위는 스키마 완료가 아니다"
        );
        assert_eq!(
            m.comments_of("HR", "emp"),
            Some((
                Some("사원".to_string()),
                vec![("ID".to_string(), Some("사번".to_string()))]
            ))
        );
        assert!(
            m.comments_of("HR", "DEPT").is_none(),
            "안 받은 테이블 = 테이블 단위 재조회"
        );
        // NULL 코멘트도 '앎'.
        m.set_object_comments("HR", "DEPT", None, &[]);
        assert!(m.snapshot().comment_known(&m.names, dept));
        // 2) 테이블 단위 잊기 = 그 항목만.
        assert_eq!(m.forget_comments(Some("HR"), Some("emp")), 1);
        let s = m.snapshot();
        assert!(!s.comment_known(&m.names, emp));
        assert!(s.comment_known(&m.names, dept), "다른 테이블은 그대로");
        assert_eq!(m.forget_comments(Some("HR"), Some("NOPE")), 0);
        assert_eq!(m.snapshot().stamp, s.stamp, "모르는 이름 = 스냅숏 그대로");
        // 3) 스키마 완료 뒤 전체 잊기 = 완료 표시·지도·객체 코멘트 전부.
        m.set_schema_comments("HR", &[("EMP".into(), Some("사원".into()))], &[]);
        assert!(m.has_schema_comments("HR"));
        assert!(m.snapshot().comment_known(&m.names, emp));
        assert_eq!(m.forget_comments(None, None), 1);
        assert!(!m.has_schema_comments("HR"));
        assert!(!m.snapshot().comment_known(&m.names, emp));
        assert!(m.comments_of("HR", "EMP").is_none());
        assert_eq!(m.forget_comments(Some("ZZ"), None), 0, "모르는 스키마 = 0");
        assert!(
            m.snapshot().lookup(&m.names, Some("HR"), "EMP").is_some(),
            "이름 등재는 그대로"
        );
    }

    /// ★ T-348(10-15): 코멘트가 L1 이름보다 **먼저** 와도 버리지 않고, 뒤에 등재된 객체에 붙는다(종전 = 조용히 버림 + "완료" 표시).
    #[test]
    fn schema_comments_survive_names_arriving_later() {
        let mut m = MetaStore::new(1 << 20);
        m.set_schemas(&["HR".into()], Some("HR"));
        // 1) 이름 등재 전에 코멘트가 온다.
        m.set_schema_comments(
            "HR",
            &[("EMP".into(), Some("사원".into())), ("DEPT".into(), None)],
            &[("EMP".into(), "ID".into(), Some("사번".into()))],
        );
        assert!(m.has_schema_comments("HR"));
        let (tc, cols) = m.comments_of("HR", "emp").expect("지도만으로 답한다");
        assert_eq!(tc.as_deref(), Some("사원"));
        assert_eq!(cols, vec![("ID".to_string(), Some("사번".to_string()))]);
        assert_eq!(
            m.comments_of("HR", "DEPT"),
            Some((None, Vec::new())),
            "NULL 코멘트도 '앎'"
        );
        assert!(m.comments_of("HR", "NOPE").is_none());
        // 2) 뒤에 이름이 등재되면 ObjEntry.comment에도 붙는다(완성 카드·Ctrl 링크 소비자).
        m.load_names(
            "HR",
            &[ObjectKind::Table],
            &[
                (ObjectKind::Table, "EMP".into()),
                (ObjectKind::Table, "DEPT".into()),
            ],
            1,
        );
        let s = m.snapshot();
        let id = s.lookup(&m.names, Some("HR"), "EMP").expect("등재");
        assert_eq!(
            s.objs[id.0 as usize]
                .comment
                .map(|c| m.names.get(c).to_string()),
            Some("사원".to_string())
        );
        assert_eq!(s.col_comments.get(&id).map(|v| v.len()), Some(1));
        // 3) 반대 순서(이름 먼저)도 같다.
        let mut m2 = MetaStore::new(1 << 20);
        m2.set_schemas(&["HR".into()], Some("HR"));
        m2.load_names(
            "HR",
            &[ObjectKind::Table],
            &[(ObjectKind::Table, "EMP".into())],
            1,
        );
        m2.set_schema_comments("HR", &[("emp".into(), Some("사원".into()))], &[]);
        let s2 = m2.snapshot();
        let id2 = s2.lookup(&m2.names, Some("HR"), "EMP").unwrap();
        assert_eq!(
            s2.objs[id2.0 as usize]
                .comment
                .map(|c| m2.names.get(c).to_string()),
            Some("사원".to_string()),
            "이름 대소문자 무관"
        );
    }

    /// ★ 11-09(사용자 "hover 카드 (no description) · 패널엔 코멘트"): 트리 펼침(`load_bucket` · 목록엔 코멘트 없음)이 먼저 붙은 스키마
    ///   코멘트를 지우지 않는다 — 종전 = 항목을 통째 교체해 `comment` None으로 되돌렸고 `comment_known`은 true라 상세도 안 청해 카드가 영영 비었다.
    #[test]
    fn load_bucket_keeps_schema_comments() {
        let mut m = MetaStore::new(1 << 20);
        m.set_schemas(&["HR".into()], Some("HR"));
        // L1 이름 워머 → L2 스키마 코멘트(붙음) → 사용자가 트리를 펼침(전체 목록 · 코멘트 None · 수정 시각 있음).
        m.load_names(
            "HR",
            &[ObjectKind::Table],
            &[(ObjectKind::Table, "EMP".into())],
            1,
        );
        m.set_schema_comments(
            "HR",
            &[("EMP".into(), Some("사원".into()))],
            &[("EMP".into(), "ID".into(), Some("사번".into()))],
        );
        let obj = |n: &str| NewObj {
            name: n.into(),
            modified: Some(7),
            ..NewObj::default()
        };
        m.load_bucket("HR", ObjectKind::Table, &[obj("EMP"), obj("DEPT")], 2);
        let s = m.snapshot();
        let id = s.lookup(&m.names, Some("HR"), "EMP").expect("등재");
        let text = |c: Option<Sym>| c.map(|c| m.names.get(c).to_string());
        assert_eq!(
            text(s.objs[id.0 as usize].comment),
            Some("사원".to_string())
        );
        assert_eq!(text(s.comment_of(&m.names, id)), Some("사원".to_string()));
        assert_eq!(s.col_comments.get(&id).map(|v| v.len()), Some(1));
        assert!(s.comment_known(&m.names, id));
        // 지도에 없는 테이블 = 모름(None) · `comment_known` false → 링크 선적재가 상세(L3)로 보충한다.
        let dept = s.lookup(&m.names, Some("HR"), "DEPT").expect("등재");
        assert!(s.comment_of(&m.names, dept).is_none());
        assert!(!s.comment_known(&m.names, dept));
    }
}
