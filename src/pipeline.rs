use crate::{
    config::Settings,
    geocode::{
        validate_proxy_settings, GeocodeCache, ReqwestTransport, ReverseGeocoder, ThreadSleeper,
    },
    meta, plan, scan,
};
use chrono::{DateTime, Local, NaiveDateTime};
use rayon::prelude::*;
use std::path::{Path, PathBuf};

pub struct FileSystemStore;

impl plan::PlanFileStore for FileSystemStore {
    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn hash(&self, path: &Path) -> Option<String> {
        meta::sha256(path).ok()
    }

    fn same_file(&self, left: &Path, right: &Path) -> bool {
        left == right || same_file::is_same_file(left, right).unwrap_or(false)
    }
}

pub fn build_archive(
    source: &Path,
    target: &Path,
    options: &plan::ArchiveOptions,
    settings: &Settings,
) -> anyhow::Result<plan::BuiltPlan> {
    validate_proxy_settings(&settings.proxy)?;
    let copy = archive_copies(options.copy, source_is_read_only(source).ok());
    let files = scan::collect(source, Some(target))?;
    let entries = load_entries(&files, options.sidecars);
    let cities = resolve_cities(&entries, settings, options.offline)?;
    let options = plan::ArchiveOptions {
        copy,
        ..options.clone()
    };
    plan::plan_archive(target, &entries, &options, &cities, &FileSystemStore)
}

pub fn build_dedup(root: &Path, settings: &Settings) -> anyhow::Result<plan::BuiltPlan> {
    validate_proxy_settings(&settings.proxy)?;
    let files = scan::collect(root, None)?;
    let entries = load_entries(&files, false);
    let cities = resolve_cities(&entries, settings, settings.archive.offline)?;
    plan::plan_dedup(
        root,
        &entries,
        &plan::DedupOptions {
            infer_city: settings.archive.infer_city,
            infer_hours: settings.archive.infer_hours,
        },
        &cities,
        &FileSystemStore,
    )
}

pub fn load_entries(files: &[PathBuf], include_sidecars: bool) -> Vec<plan::MediaEntry> {
    files
        .into_par_iter()
        .map(|path| plan::MediaEntry {
            path: path.clone(),
            metadata: meta::read_metadata(path).ok(),
            hash: meta::sha256(path).ok(),
            modified: modified_time(path),
            sidecar_sources: if include_sidecars {
                sidecar_sources(path)
            } else {
                Vec::new()
            },
        })
        .collect()
}

fn sidecar_sources(path: &Path) -> Vec<PathBuf> {
    let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
        return Vec::new();
    };
    [
        path.with_file_name(format!("{name}.xmp")),
        path.with_extension("AAE"),
        path.with_file_name(format!("{name}.json")),
    ]
    .into_iter()
    .filter(|path| path.is_file())
    .collect()
}

fn modified_time(path: &Path) -> Option<NaiveDateTime> {
    let modified = std::fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()?;
    Some(DateTime::<Local>::from(modified).naive_local())
}

fn resolve_cities(
    entries: &[plan::MediaEntry],
    settings: &Settings,
    offline: bool,
) -> anyhow::Result<plan::CityContext> {
    let mut cache = GeocodeCache::load(crate::geocode::cache_path().as_deref());
    let mut context = plan::CityContext::default();
    if offline {
        return Ok(context);
    }
    let transport = ReqwestTransport::default();
    let mut sleeper = ThreadSleeper;
    let mut geocoder = ReverseGeocoder::new(settings, &transport, &mut cache, &mut sleeper);
    for entry in entries {
        let Some(metadata) = entry.metadata.as_ref() else {
            continue;
        };
        let Some(lat) = metadata.lat else {
            continue;
        };
        let Some(lon) = metadata.lon else {
            continue;
        };
        let Some(datetime) = metadata.datetime else {
            continue;
        };
        let city = geocoder.reverse_city(lat, lon);
        if let Some(city) = city.as_ref() {
            context.timeline.push((datetime, city.clone()));
        }
        context.city_by_path.insert(entry.path.clone(), city);
    }
    let _ = cache.save(crate::geocode::cache_path().as_deref());
    context.timeline.sort_by_key(|entry| entry.0);
    Ok(context)
}

fn source_is_read_only(source: &Path) -> anyhow::Result<bool> {
    let metadata = std::fs::metadata(source)?;
    Ok(metadata.permissions().readonly())
}

fn archive_copies(options_copy: bool, readonly_probe: Option<bool>) -> bool {
    options_copy || readonly_probe == Some(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn modified_time_uses_local_wall_clock() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("photo.jpg");
        std::fs::write(&path, b"photo").unwrap();
        let expected = chrono::Local.with_ymd_and_hms(2026, 3, 1, 3, 0, 0).unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_times(std::fs::FileTimes::new().set_modified(expected.into()))
            .unwrap();
        assert_eq!(modified_time(&path), Some(expected.naive_local()));
    }

    #[test]
    fn sidecar_candidates_use_full_photo_filename() {
        let dir = tempdir().unwrap();
        let photo = dir.path().join("IMG_0002.dng");
        std::fs::write(&photo, b"photo").unwrap();
        std::fs::write(dir.path().join("IMG_0002.dng.xmp"), b"xmp").unwrap();
        std::fs::write(dir.path().join("IMG_0002.AAE"), b"aae").unwrap();
        std::fs::write(dir.path().join("IMG_0002.xmp"), b"wrong").unwrap();
        assert_eq!(sidecar_sources(&photo).len(), 2);
        assert!(sidecar_sources(&photo).contains(&dir.path().join("IMG_0002.dng.xmp")));
        assert!(sidecar_sources(&photo).contains(&dir.path().join("IMG_0002.AAE")));
    }

    #[test]
    fn archive_copy_decision_covers_probe_results() {
        assert!(!archive_copies(false, None));
        assert!(!archive_copies(false, Some(false)));
        assert!(archive_copies(false, Some(true)));
        assert!(archive_copies(true, Some(false)));
    }

    #[cfg(unix)]
    #[test]
    fn readonly_unix_source_forces_copy_in_archive_plan() {
        let dir = tempdir().unwrap();
        let source = dir.path().join("source");
        let target = dir.path().join("target");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("photo.jpg"), b"photo").unwrap();
        let mut permissions = fs::metadata(&source).unwrap().permissions();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            permissions.set_mode(0o555);
        }
        fs::set_permissions(&source, permissions).unwrap();
        let options = plan::ArchiveOptions {
            use_mtime: true,
            offline: true,
            ..plan::ArchiveOptions::default()
        };
        let built = build_archive(&source, &target, &options, &Settings::default()).unwrap();
        assert!(!built.actions.is_empty());
        assert!(built.actions.iter().all(|action| action.copy));
        let mut permissions = fs::metadata(&source).unwrap().permissions();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            permissions.set_mode(0o755);
        }
        fs::set_permissions(&source, permissions).unwrap();
    }
}
