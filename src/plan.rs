use crate::{geocode, meta, strings};
use chrono::{Duration, NaiveDateTime};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionKind {
    Archive,
    Duplicate,
    Conflict,
    Skip,
    Recycle,
    Rename,
}

impl ActionKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Archive => strings::ACTION_ARCHIVE,
            Self::Duplicate => strings::ACTION_DUPLICATE,
            Self::Conflict => strings::ACTION_CONFLICT,
            Self::Skip => strings::ACTION_SKIP,
            Self::Recycle => strings::ACTION_RECYCLE,
            Self::Rename => strings::ACTION_RENAME,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanAction {
    pub kind: ActionKind,
    pub source: PathBuf,
    pub target: PathBuf,
    pub copy: bool,
    pub sidecar_sources: Vec<PathBuf>,
    pub skip_reason: Option<SkipReason>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    HashFailed,
    NoTime,
}

impl SkipReason {
    pub fn label(self) -> &'static str {
        match self {
            Self::HashFailed => strings::SKIP_HASH_FAILED,
            Self::NoTime => strings::SKIP_NO_TIME,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ArchiveOptions {
    pub copy: bool,
    pub infer_city: bool,
    pub infer_hours: f64,
    pub use_mtime: bool,
    pub offline: bool,
    pub sidecars: bool,
}

impl Default for ArchiveOptions {
    fn default() -> Self {
        Self {
            copy: false,
            infer_city: true,
            infer_hours: 12.0,
            use_mtime: false,
            offline: false,
            sidecars: false,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct DedupOptions {
    pub infer_city: bool,
    pub infer_hours: f64,
}

impl Default for DedupOptions {
    fn default() -> Self {
        Self {
            infer_city: true,
            infer_hours: 12.0,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct BuiltPlan {
    pub actions: Vec<PlanAction>,
    pub skipped: usize,
    pub inferred: usize,
}

#[derive(Debug, Clone)]
pub struct MediaEntry {
    pub path: PathBuf,
    pub metadata: Option<meta::FileMetadata>,
    pub hash: Option<String>,
    pub modified: Option<NaiveDateTime>,
    pub sidecar_sources: Vec<PathBuf>,
}

#[derive(Debug, Clone, Default)]
pub struct CityContext {
    pub city_by_path: HashMap<PathBuf, Option<String>>,
    pub timeline: Vec<(NaiveDateTime, String)>,
}

pub trait PlanFileStore {
    fn exists(&self, path: &Path) -> bool;
    fn hash(&self, path: &Path) -> Option<String>;
    fn same_file(&self, left: &Path, right: &Path) -> bool;
}

pub fn plan_archive(
    target: &Path,
    entries: &[MediaEntry],
    options: &ArchiveOptions,
    cities: &CityContext,
    store: &dyn PlanFileStore,
) -> anyhow::Result<BuiltPlan> {
    let mut plan = BuiltPlan::default();
    let mut seen_hashes = HashSet::new();
    let mut reserved_targets = HashSet::new();
    for entry in entries {
        let Some(hash) = entry.hash.clone() else {
            plan.skipped += 1;
            plan.actions.push(PlanAction {
                kind: ActionKind::Skip,
                source: entry.path.clone(),
                target: entry.path.clone(),
                copy: false,
                sidecar_sources: Vec::new(),
                skip_reason: Some(SkipReason::HashFailed),
            });
            continue;
        };
        let datetime = entry
            .metadata
            .as_ref()
            .and_then(|metadata| metadata.datetime)
            .or_if(options.use_mtime, || entry.modified);
        let Some(datetime) = datetime else {
            plan.skipped += 1;
            plan.actions.push(PlanAction {
                kind: ActionKind::Skip,
                source: entry.path.clone(),
                target: entry.path.clone(),
                copy: options.copy,
                sidecar_sources: Vec::new(),
                skip_reason: Some(SkipReason::NoTime),
            });
            continue;
        };
        let mut city = cities.city_by_path.get(&entry.path).cloned().flatten();
        if city.is_none() && options.infer_city {
            if let Some(inferred) = infer_city(datetime, &cities.timeline, options.infer_hours) {
                city = Some(inferred);
                plan.inferred += 1;
            }
        }
        let relative = relative_directory(datetime, city.as_deref());
        let destination = target.join(&relative).join(file_name(&entry.path)?);
        if store.same_file(&entry.path, &destination) {
            seen_hashes.insert(hash);
            plan.skipped += 1;
            continue;
        }
        let is_new_hash = seen_hashes.insert(hash.clone());
        let (kind, final_destination) = if !is_new_hash {
            (
                ActionKind::Duplicate,
                duplicate_path(target, &relative, &entry.path, &mut reserved_targets, store)?,
            )
        } else if target_occupied(&destination, &reserved_targets, store) {
            let existing_hash = store.hash(&destination);
            if existing_hash.as_deref() == Some(hash.as_str()) {
                (
                    ActionKind::Duplicate,
                    duplicate_path(target, &relative, &entry.path, &mut reserved_targets, store)?,
                )
            } else {
                (
                    ActionKind::Conflict,
                    duplicate_path(target, &relative, &entry.path, &mut reserved_targets, store)?,
                )
            }
        } else {
            (ActionKind::Archive, destination)
        };
        reserved_targets.insert(final_destination.clone());
        plan.actions.push(PlanAction {
            kind,
            source: entry.path.clone(),
            target: final_destination,
            copy: options.copy,
            sidecar_sources: sidecar_sources(entry, options),
            skip_reason: None,
        });
    }
    Ok(plan)
}

pub fn plan_dedup(
    root: &Path,
    entries: &[MediaEntry],
    options: &DedupOptions,
    cities: &CityContext,
    store: &dyn PlanFileStore,
) -> anyhow::Result<BuiltPlan> {
    let mut plan = BuiltPlan::default();
    let mut seen_hashes = HashSet::new();
    let mut reserved_targets = HashSet::new();
    for entry in entries {
        let Some(hash) = entry.hash.clone() else {
            plan.skipped += 1;
            plan.actions.push(PlanAction {
                kind: ActionKind::Skip,
                source: entry.path.clone(),
                target: entry.path.clone(),
                copy: false,
                sidecar_sources: Vec::new(),
                skip_reason: Some(SkipReason::HashFailed),
            });
            continue;
        };
        let datetime = entry
            .metadata
            .as_ref()
            .and_then(|metadata| metadata.datetime)
            .or(entry.modified);
        let Some(datetime) = datetime else {
            plan.skipped += 1;
            plan.actions.push(PlanAction {
                kind: ActionKind::Skip,
                source: entry.path.clone(),
                target: entry.path.clone(),
                copy: false,
                sidecar_sources: Vec::new(),
                skip_reason: Some(SkipReason::NoTime),
            });
            continue;
        };
        let mut city = cities.city_by_path.get(&entry.path).cloned().flatten();
        if city.is_none() && options.infer_city {
            if let Some(inferred) = infer_city(datetime, &cities.timeline, options.infer_hours) {
                city = Some(inferred);
                plan.inferred += 1;
            }
        }
        let relative = relative_directory(datetime, city.as_deref());
        let expected = root.join(&relative).join(file_name(&entry.path)?);
        if store.same_file(&entry.path, &expected) {
            seen_hashes.insert(hash);
            plan.skipped += 1;
            continue;
        }
        let is_new_hash = seen_hashes.insert(hash.clone());
        let (kind, destination) = if !is_new_hash {
            (
                ActionKind::Recycle,
                unique_name(
                    &recycle_path(root, &entry.path)?,
                    "__dup",
                    &mut reserved_targets,
                    store,
                )?,
            )
        } else if !target_occupied(&expected, &reserved_targets, store) {
            (ActionKind::Rename, expected)
        } else {
            let existing_hash = store.hash(&expected);
            if existing_hash.as_deref() == Some(hash.as_str()) {
                (
                    ActionKind::Recycle,
                    unique_name(
                        &recycle_path(root, &entry.path)?,
                        "__dup",
                        &mut reserved_targets,
                        store,
                    )?,
                )
            } else {
                let conflict = expected.with_file_name(format!(
                    "{}__{}{}",
                    file_stem(&expected),
                    &hash[..6],
                    extension(&expected)
                ));
                (
                    ActionKind::Rename,
                    unique_name(&conflict, "_", &mut reserved_targets, store)?,
                )
            }
        };
        reserved_targets.insert(destination.clone());
        plan.actions.push(PlanAction {
            kind,
            source: entry.path.clone(),
            target: destination,
            copy: false,
            sidecar_sources: Vec::new(),
            skip_reason: None,
        });
    }
    Ok(plan)
}

fn sidecar_sources(entry: &MediaEntry, options: &ArchiveOptions) -> Vec<PathBuf> {
    if options.sidecars {
        entry.sidecar_sources.clone()
    } else {
        Vec::new()
    }
}

pub fn relative_directory(datetime: NaiveDateTime, city: Option<&str>) -> PathBuf {
    let date = datetime.format("%Y-%m-%d").to_string();
    match city.map(geocode::clean_city) {
        Some(city) if !city.is_empty() => {
            PathBuf::from(datetime.format("%Y").to_string()).join(format!("{date}_{city}"))
        }
        _ => PathBuf::from(datetime.format("%Y").to_string()).join(date),
    }
}

fn target_occupied(path: &Path, reserved: &HashSet<PathBuf>, store: &dyn PlanFileStore) -> bool {
    store.exists(path) || reserved.contains(path)
}

fn duplicate_path(
    target: &Path,
    relative: &Path,
    source: &Path,
    reserved: &mut HashSet<PathBuf>,
    store: &dyn PlanFileStore,
) -> anyhow::Result<PathBuf> {
    let path = target
        .join("Duplicates")
        .join(relative.with_file_name(format!(
            "{}#dup",
            relative.file_name().and_then(|value| value.to_str()).unwrap_or_default()
        )))
        .join(file_name(source)?);
    unique_name(&path, "_", reserved, store)
}

fn recycle_path(root: &Path, source: &Path) -> anyhow::Result<PathBuf> {
    let relative = source
        .strip_prefix(root)
        .map_err(|_| anyhow::anyhow!(strings::PLAN_PATH_OUTSIDE_ROOT))?;
    Ok(root.join("_deleted_dups").join(relative))
}

fn unique_name(
    path: &Path,
    separator: &str,
    reserved: &mut HashSet<PathBuf>,
    store: &dyn PlanFileStore,
) -> anyhow::Result<PathBuf> {
    if !target_occupied(path, reserved, store) {
        return Ok(path.to_path_buf());
    }
    for index in 1..=9_999 {
        let candidate = path.with_file_name(format!(
            "{}{}{}{}",
            file_stem(path),
            separator,
            index,
            extension(path)
        ));
        if !target_occupied(&candidate, reserved, store) {
            return Ok(candidate);
        }
    }
    anyhow::bail!(strings::PLAN_TOO_MANY_NAME_CONFLICTS);
}

pub fn infer_city(
    datetime: NaiveDateTime,
    timeline: &[(NaiveDateTime, String)],
    hours: f64,
) -> Option<String> {
    let window = Duration::seconds((hours * 3_600.0).round() as i64);
    let mut cities = HashSet::new();
    for (time, city) in timeline {
        if (*time - datetime).abs() <= window {
            cities.insert(city.clone());
        }
    }
    if cities.len() == 1 {
        cities.into_iter().next()
    } else {
        None
    }
}

fn file_name(path: &Path) -> anyhow::Result<PathBuf> {
    path.file_name()
        .map(PathBuf::from)
        .ok_or_else(|| anyhow::anyhow!(strings::PLAN_INVALID_PATH))
}

pub fn file_stem(path: &Path) -> String {
    path.file_name()
        .and_then(|value| value.to_str())
        .map(|name| name.rsplit_once('.').map_or(name, |(stem, _)| stem))
        .unwrap_or_default()
        .to_string()
}

pub fn extension(path: &Path) -> String {
    path.extension().map_or(String::new(), |value| {
        format!(".{}", value.to_string_lossy())
    })
}

trait OptionExt<T> {
    fn or_if(self, condition: bool, fallback: impl FnOnce() -> Option<T>) -> Option<T>;
}

impl<T> OptionExt<T> for Option<T> {
    fn or_if(self, condition: bool, fallback: impl FnOnce() -> Option<T>) -> Option<T> {
        if condition {
            self.or_else(fallback)
        } else {
            self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct MemoryStore {
        files: BTreeMap<PathBuf, Vec<u8>>,
    }

    impl MemoryStore {
        fn insert(&mut self, path: &Path, data: &[u8]) {
            self.files.insert(path.to_path_buf(), data.to_vec());
        }
    }

    impl PlanFileStore for MemoryStore {
        fn exists(&self, path: &Path) -> bool {
            self.files.contains_key(path)
        }

        fn hash(&self, path: &Path) -> Option<String> {
            let data = self.files.get(path)?;
            Some(format!("{:x}", md5_like(data)))
        }

        fn same_file(&self, left: &Path, right: &Path) -> bool {
            self.files
                .get(left)
                .zip(self.files.get(right))
                .is_some_and(|(left, right)| left == right)
                && left == right
        }
    }

    fn md5_like(data: &[u8]) -> u128 {
        let mut hash: u128 = 0xcbf29ce484222325;
        for byte in data {
            hash ^= u128::from(*byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
        hash
    }

    fn entry(path: &Path, data: &[u8], datetime: NaiveDateTime) -> MediaEntry {
        MediaEntry {
            path: path.to_path_buf(),
            metadata: Some(meta::FileMetadata {
                datetime: Some(datetime),
                ..Default::default()
            }),
            hash: Some(format!("{:x}", md5_like(data))),
            modified: None,
            sidecar_sources: Vec::new(),
        }
    }

    fn time() -> NaiveDateTime {
        chrono::Local
            .with_ymd_and_hms(2026, 3, 1, 10, 0, 0)
            .unwrap()
            .naive_local()
    }

    fn options() -> ArchiveOptions {
        ArchiveOptions {
            copy: false,
            infer_city: false,
            use_mtime: false,
            sidecars: false,
            ..ArchiveOptions::default()
        }
    }

    #[test]
    fn archive_covers_all_four_branches_and_reserves_planned_targets() {
        let root = PathBuf::from("/archive");
        let time = time();
        let mut store = MemoryStore::default();
        let expected = root.join("2026/2026-03-01");
        store.insert(&expected.join("same.jpg"), b"same");
        store.insert(&expected.join("occupied.jpg"), b"target");
        let entries = vec![
            entry(&expected.join("same.jpg"), b"same", time),
            entry(&PathBuf::from("/src/dup.jpg"), b"same", time),
            entry(&PathBuf::from("/src/occupied.jpg"), b"source", time),
            entry(&PathBuf::from("/src/new.jpg"), b"new", time),
            entry(&PathBuf::from("/src/new-second.jpg"), b"new", time),
        ];
        let plan =
            plan_archive(&root, &entries, &options(), &CityContext::default(), &store).unwrap();
        let by_source: HashMap<_, _> = plan
            .actions
            .iter()
            .map(|action| (action.source.clone(), action))
            .collect();
        assert_eq!(plan.skipped, 1);
        assert!(!by_source.contains_key(&expected.join("same.jpg")));
        assert_eq!(
            by_source.get(&PathBuf::from("/src/dup.jpg")).unwrap().kind,
            ActionKind::Duplicate
        );
        assert_eq!(
            by_source
                .get(&PathBuf::from("/src/dup.jpg"))
                .unwrap()
                .target,
            root.join("Duplicates/2026/2026-03-01#dup/dup.jpg")
        );
        assert_eq!(
            by_source
                .get(&PathBuf::from("/src/occupied.jpg"))
                .unwrap()
                .kind,
            ActionKind::Conflict
        );
        assert_eq!(
            by_source
                .get(&PathBuf::from("/src/occupied.jpg"))
                .unwrap()
                .target,
            root.join("Duplicates/2026/2026-03-01#dup/occupied.jpg")
        );
        assert_eq!(
            by_source
                .get(&PathBuf::from("/src/new.jpg"))
                .unwrap()
                .target,
            expected.join("new.jpg")
        );
        assert_eq!(
            by_source
                .get(&PathBuf::from("/src/new-second.jpg"))
                .unwrap()
                .target,
            root.join("Duplicates/2026/2026-03-01#dup/new-second.jpg")
        );
    }

    #[test]
    fn dedup_covers_all_four_branches_and_hash_suffix_is_six_chars() {
        let root = PathBuf::from("/dedup");
        let time = time();
        let expected = root.join("2026/2026-03-01");
        let mut store = MemoryStore::default();
        store.insert(&expected.join("in-place.jpg"), b"in-place");
        store.insert(&expected.join("occupied.jpg"), b"target");
        let entries = vec![
            entry(&expected.join("in-place.jpg"), b"in-place", time),
            entry(&PathBuf::from("/dedup/dup.jpg"), b"in-place", time),
            entry(&PathBuf::from("/dedup/misplaced.jpg"), b"misplaced", time),
            entry(&PathBuf::from("/dedup/occupied.jpg"), b"source", time),
        ];
        let plan = plan_dedup(
            &root,
            &entries,
            &DedupOptions {
                infer_city: false,
                infer_hours: 12.0,
            },
            &CityContext::default(),
            &store,
        )
        .unwrap();
        let by_source: HashMap<_, _> = plan
            .actions
            .iter()
            .map(|action| (action.source.clone(), action))
            .collect();
        assert_eq!(plan.skipped, 1);
        assert!(!by_source.contains_key(&expected.join("in-place.jpg")));
        assert_eq!(
            by_source
                .get(&PathBuf::from("/dedup/dup.jpg"))
                .unwrap()
                .kind,
            ActionKind::Recycle
        );
        assert_eq!(
            by_source
                .get(&PathBuf::from("/dedup/dup.jpg"))
                .unwrap()
                .target,
            root.join("_deleted_dups/dup.jpg")
        );
        assert_eq!(
            by_source
                .get(&PathBuf::from("/dedup/misplaced.jpg"))
                .unwrap()
                .target,
            expected.join("misplaced.jpg")
        );
        let conflict = by_source
            .get(&PathBuf::from("/dedup/occupied.jpg"))
            .unwrap();
        assert_eq!(conflict.kind, ActionKind::Rename);
        let name = conflict
            .target
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_string();
        let hash = name
            .split("__")
            .nth(1)
            .and_then(|value| value.split('.').next())
            .unwrap();
        assert_eq!(hash.len(), 6);
    }

    #[test]
    fn mtime_fallback_and_city_inference_use_supplied_values() {
        let datetime = chrono::Local
            .with_ymd_and_hms(2026, 10, 29, 10, 0, 0)
            .unwrap()
            .naive_local();
        let near = datetime - Duration::hours(1);
        let far = datetime - Duration::hours(13);
        let entries = vec![MediaEntry {
            path: PathBuf::from("/src/no-exif.jpg"),
            metadata: None,
            hash: Some("hash".into()),
            modified: Some(datetime),
            sidecar_sources: Vec::new(),
        }];
        let cities = CityContext {
            timeline: vec![(near, "苏州".into()), (far, "北京".into())],
            city_by_path: HashMap::new(),
        };
        let plan = plan_archive(
            &PathBuf::from("/target"),
            &entries,
            &ArchiveOptions {
                use_mtime: true,
                infer_city: true,
                ..options()
            },
            &cities,
            &MemoryStore::default(),
        )
        .unwrap();
        assert_eq!(plan.inferred, 1);
        assert_eq!(
            plan.actions[0].target,
            PathBuf::from("/target/2026/2026-10-29_苏州/no-exif.jpg")
        );
    }

    #[test]
    fn gps_photo_without_city_can_be_inferred() {
        let datetime = time();
        let entries = vec![entry(&PathBuf::from("/src/gps.jpg"), b"gps", datetime)];
        let mut city_by_path = HashMap::new();
        city_by_path.insert(PathBuf::from("/src/gps.jpg"), None);
        let cities = CityContext {
            city_by_path,
            timeline: vec![(datetime, "上海".into())],
        };
        let plan = plan_archive(
            &PathBuf::from("/target"),
            &entries,
            &ArchiveOptions {
                infer_city: true,
                ..options()
            },
            &cities,
            &MemoryStore::default(),
        )
        .unwrap();
        assert_eq!(plan.inferred, 1);
        assert_eq!(
            plan.actions[0].target,
            PathBuf::from("/target/2026/2026-03-01_上海/gps.jpg")
        );
    }

    #[test]
    fn directory_names_strip_suffix_and_escape_windows_reserved_names() {
        assert_eq!(
            relative_directory(time(), Some("苏州市")),
            PathBuf::from("2026/2026-03-01_苏州")
        );
        assert_eq!(
            relative_directory(time(), Some("CON")),
            PathBuf::from("2026/2026-03-01__CON")
        );
    }

    #[test]
    fn unique_name_returns_error_instead_of_looping_forever() {
        let mut reserved = HashSet::new();
        let path = PathBuf::from("/target/name.jpg");
        for index in 1..=10_000 {
            reserved.insert(path.with_file_name(format!("name_{index}.jpg")));
        }
        let mut store = MemoryStore::default();
        store.insert(&path, b"occupied");
        assert!(unique_name(&path, "_", &mut reserved, &store).is_err());
    }

    #[test]
    fn dedup_entry_outside_root_is_an_error_not_a_silent_no_op() {
        let root = PathBuf::from("/dedup");
        let time = time();
        let entries = vec![
            entry(&PathBuf::from("/outside/a.jpg"), b"same", time),
            entry(&PathBuf::from("/outside/b.jpg"), b"same", time),
        ];
        let result = plan_dedup(
            &root,
            &entries,
            &DedupOptions::default(),
            &CityContext::default(),
            &MemoryStore::default(),
        );
        assert!(result.is_err());
    }
}
