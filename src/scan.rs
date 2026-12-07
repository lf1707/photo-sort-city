use std::path::{Path, PathBuf};
use walkdir::WalkDir;

pub const MEDIA_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "png", "tif", "tiff", "webp", "heic", "heif", "gif", "bmp", "dng", "mov", "mp4",
    "avi", "mkv", "3gp",
];

pub fn collect(root: &Path, target_root: Option<&Path>) -> anyhow::Result<Vec<PathBuf>> {
    if !root.is_dir() {
        anyhow::bail!(
            "{}: {}",
            crate::strings::CLI_DIRECTORY_NOT_FOUND,
            root.display()
        );
    }
    let mut output = Vec::new();
    for entry in WalkDir::new(root)
        .into_iter()
        .filter_entry(|entry| !skip_dir(entry.path(), root, target_root))
    {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => return Err(anyhow::Error::new(error).context(root.display().to_string())),
        };
        if !entry.path().is_file() {
            continue;
        }
        if entry.path().is_file()
            && entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with("._") || name == ".DS_Store")
        {
            continue;
        }
        if is_media(&entry.path().to_string_lossy()) {
            output.push(entry.path().to_path_buf());
        }
    }
    output.sort();
    Ok(output)
}

pub fn is_media(name: &str) -> bool {
    let extension = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    name.contains('.') && MEDIA_EXTENSIONS.contains(&extension.as_str())
}

fn skip_dir(path: &Path, root: &Path, target_root: Option<&Path>) -> bool {
    if path == root {
        return false;
    }
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    if name.starts_with('.') {
        return true;
    }
    if matches!(
        name,
        "Duplicates" | "dt_ready" | "ProRAW_originals" | "_deleted_dups"
    ) {
        return target_root.is_none_or(|target| is_same_directory(path, target));
    }
    name.ends_with(".photoslibrary")
        || name.ends_with(".migratedaplibrary")
        || matches!(name, "Capture One Library" | "Photo Booth Library")
}

fn is_same_directory(left: &Path, right: &Path) -> bool {
    match (left.canonicalize(), right.canonicalize()) {
        (Ok(left), Ok(right)) => left.starts_with(&right),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn skips_hidden_libraries_and_managed_directories() {
        let root = tempdir().unwrap();
        for name in [
            ".hidden",
            "Photo Booth Library",
            "Photos Library.photoslibrary",
            "Library.migratedaplibrary",
            "Capture One Library",
        ] {
            fs::create_dir_all(root.path().join(name)).unwrap();
            fs::write(root.path().join(name).join("photo.jpg"), b"hidden").unwrap();
        }
        fs::create_dir_all(root.path().join("target").join("Duplicates")).unwrap();
        fs::write(
            root.path().join("target").join("Duplicates").join("x.jpg"),
            b"managed",
        )
        .unwrap();
        fs::write(root.path().join("normal.jpg"), b"visible").unwrap();
        fs::write(root.path().join("._normal.jpg"), b"junk").unwrap();
        fs::write(root.path().join(".DS_Store"), b"junk").unwrap();
        let found = collect(root.path(), Some(&root.path().join("target"))).unwrap();
        assert_eq!(found, &[root.path().join("normal.jpg")]);
    }

    #[test]
    fn dedup_always_skips_managed_directories() {
        let root = tempdir().unwrap();
        fs::create_dir_all(root.path().join("Duplicates")).unwrap();
        fs::write(root.path().join("Duplicates").join("x.jpg"), b"managed").unwrap();
        fs::write(root.path().join("x.jpg"), b"visible").unwrap();
        let found = collect(root.path(), None).unwrap();
        assert_eq!(found.len(), 1);
        assert!(found[0].ends_with("x.jpg"));
    }

    #[test]
    fn managed_directories_are_skipped_regardless_of_target_path_spelling() {
        let root = tempdir().unwrap();
        struct RestoreCurrentDir(PathBuf);
        impl Drop for RestoreCurrentDir {
            fn drop(&mut self) {
                std::env::set_current_dir(&self.0).unwrap();
            }
        }
        let previous = std::env::current_dir().unwrap();
        let _guard = RestoreCurrentDir(previous);
        std::env::set_current_dir(root.path()).unwrap();
        let target = root.path().join("Sort");
        for directory in [
            "Duplicates",
            "dt_ready",
            "ProRAW_originals",
            "_deleted_dups",
        ] {
            fs::create_dir_all(target.join(directory)).unwrap();
            fs::write(target.join(directory).join("managed.jpg"), b"managed").unwrap();
        }
        let spellings = [
            target,
            PathBuf::from("./Sort"),
            PathBuf::from("Sort"),
            PathBuf::from("Sort/"),
        ];
        for target in spellings {
            let found = collect(Path::new("."), Some(&target)).unwrap();
            assert!(
                found.is_empty(),
                "target spelling {} found {found:?}",
                target.display()
            );
        }
    }

    #[test]
    fn collected_paths_are_deterministic() {
        let root = tempdir().unwrap();
        for name in ["c.jpg", "a.jpg", "b.jpg"] {
            fs::write(root.path().join(name), name.as_bytes()).unwrap();
        }
        let found = collect(root.path(), None).unwrap();
        let names: Vec<_> = found
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, ["a.jpg", "b.jpg", "c.jpg"]);
    }

    #[test]
    fn media_symlinks_are_followed_and_errors_are_reported() {
        let root = tempdir().unwrap();
        let real = root.path().join("real.jpg");
        fs::write(&real, b"photo").unwrap();
        let link = root.path().join("link.jpg");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&real, &link).unwrap();
        #[cfg(not(unix))]
        fs::copy(&real, &link).unwrap();
        let found = collect(root.path(), None).unwrap();
        assert!(found.contains(&link));
        let blocked = root.path().join("blocked");
        fs::create_dir_all(&blocked).unwrap();
        fs::write(blocked.join("photo.jpg"), b"blocked").unwrap();
        let mut permissions = fs::metadata(&blocked).unwrap().permissions();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            permissions.set_mode(0o000);
        }
        fs::set_permissions(&blocked, permissions).unwrap();
        let result = collect(root.path(), None);
        #[cfg(unix)]
        assert!(result.is_err());
        #[cfg(not(unix))]
        let _ = result;
        let mut permissions = fs::metadata(&blocked).unwrap().permissions();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            permissions.set_mode(0o755);
        }
        fs::set_permissions(&blocked, permissions).unwrap();
    }
}
