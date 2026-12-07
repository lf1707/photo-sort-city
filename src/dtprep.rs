use crate::exec::{RunLogLevel, RunObserver};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DtPrepMode {
    Replace,
    DtReady,
}

impl fmt::Display for DtPrepMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Replace => write!(f, "replace"),
            Self::DtReady => write!(f, "dt_ready"),
        }
    }
}

impl std::str::FromStr for DtPrepMode {
    type Err = anyhow::Error;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "replace" => Ok(Self::Replace),
            "dt_ready" => Ok(Self::DtReady),
            _ => Err(anyhow::anyhow!(crate::strings::CLI_INVALID_DTPREP_MODE)),
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DtPrepResult {
    pub processed: usize,
    pub failed: usize,
    pub skipped: usize,
    pub cancelled: bool,
}

pub trait DngConverter {
    fn convert(&self, source: &Path, output_directory: &Path) -> anyhow::Result<PathBuf>;

    fn available(&self) -> bool {
        true
    }

    fn display_path(&self) -> &Path {
        Path::new("converter")
    }
}

pub struct AdobeDngConverter {
    path: PathBuf,
}

impl AdobeDngConverter {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

impl DngConverter for AdobeDngConverter {
    fn available(&self) -> bool {
        self.path.exists()
    }

    fn display_path(&self) -> &Path {
        &self.path
    }

    fn convert(&self, source: &Path, output_directory: &Path) -> anyhow::Result<PathBuf> {
        let status = Command::new(&self.path)
            .arg("-c")
            .arg("-d")
            .arg(output_directory)
            .arg(source)
            .status()?;
        if !status.success() {
            anyhow::bail!(crate::strings::DTPREP_CONVERTER_FAILED);
        }
        let output = output_directory.join(
            source
                .file_name()
                .ok_or_else(|| anyhow::anyhow!(crate::strings::PLAN_INVALID_PATH))?,
        );
        if !output.is_file() {
            anyhow::bail!(crate::strings::DTPREP_CONVERTER_NO_OUTPUT);
        }
        Ok(output)
    }
}

pub fn default_converter_path() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        PathBuf::from("/Applications/Adobe DNG Converter.app/Contents/MacOS/Adobe DNG Converter")
    }
    #[cfg(target_os = "windows")]
    {
        PathBuf::from(r"C:\Program Files\Adobe\Adobe DNG Converter\Adobe DNG Converter.exe")
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        PathBuf::from("Adobe DNG Converter")
    }
}

pub fn prepare(
    root: &Path,
    target: &Path,
    mode: DtPrepMode,
    converter: &dyn DngConverter,
    observer: Option<&mut dyn RunObserver>,
    cancel: Option<&AtomicBool>,
) -> anyhow::Result<DtPrepResult> {
    let mut observer = observer;
    let mut result = DtPrepResult::default();
    let candidates = candidates(root, target)?;
    let total = candidates.len();
    if !converter.available() {
        anyhow::bail!(
            "{}: {}",
            crate::strings::DTPREP_CONVERTER_NOT_FOUND,
            converter.display_path().display()
        );
    }
    for (index, path) in candidates.into_iter().enumerate() {
        if cancel.is_some_and(|cancel| cancel.load(Ordering::SeqCst)) {
            result.cancelled = true;
            if let Some(observer) = observer.as_deref_mut() {
                observer.log(RunLogLevel::Warning, crate::strings::RUN_CANCELLED);
            }
            break;
        }
        if let Some(observer) = observer.as_deref_mut() {
            observer.progress(index, total, &path);
        }
        let metadata = match crate::meta::read_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) => {
                result.failed += 1;
                log_failure(&mut observer, &path, &error);
                continue;
            }
        };
        let Some(make) = metadata.make else {
            result.skipped += 1;
            continue;
        };
        if !make.contains("Apple") || metadata.hdr_headroom.is_none() {
            result.skipped += 1;
            continue;
        }
        let relative = match path.strip_prefix(root) {
            Ok(relative) => relative,
            Err(error) => {
                result.failed += 1;
                log_failure(&mut observer, &path, &error.into());
                continue;
            }
        };
        match process_one(
            &path,
            root,
            target,
            relative,
            mode,
            converter,
            &mut result,
            &mut observer,
        ) {
            Ok(Some(warning)) => {
                result.processed += 1;
                if let Some(observer) = observer.as_deref_mut() {
                    observer.log(RunLogLevel::Warning, &warning);
                    observer.log(
                        RunLogLevel::Info,
                        &format!("{}: {}", crate::strings::DTPREP_PROCESSED, path.display()),
                    );
                }
            }
            Ok(None) => result.processed += 1,
            // Successful processing is logged even when the optional sidecar warning is absent.
            Err(error) => {
                result.failed += 1;
                log_failure(&mut observer, &path, &error);
            }
        }
    }
    Ok(result)
}

pub fn candidates(root: &Path, target: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let files = crate::scan::collect(root, Some(target))?;
    Ok(files
        .into_iter()
        .filter(|path| {
            path.extension()
                .and_then(|value| value.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("dng"))
        })
        .collect())
}

#[allow(clippy::too_many_arguments)]
fn process_one(
    path: &Path,
    root: &Path,
    target: &Path,
    relative: &Path,
    mode: DtPrepMode,
    converter: &dyn DngConverter,
    result: &mut DtPrepResult,
    _observer: &mut Option<&mut dyn RunObserver>,
) -> anyhow::Result<Option<String>> {
    let output = match mode {
        DtPrepMode::Replace => target.join(relative),
        DtPrepMode::DtReady => target.join("dt_ready").join(relative),
    };
    let sidecar = output.with_file_name(format!(
        "{}.xmp",
        output
            .file_name()
            .and_then(|value| value.to_str())
            .ok_or_else(|| anyhow::anyhow!(crate::strings::PLAN_INVALID_PATH))?
    ));
    let backup = target.join("ProRAW_originals").join(relative);
    if mode == DtPrepMode::DtReady && output.exists() {
        result.skipped += 1;
        return Ok(None);
    }
    if mode == DtPrepMode::Replace && backup.exists() && output.exists() {
        result.skipped += 1;
        return Ok(None);
    }
    let output_parent = output
        .parent()
        .ok_or_else(|| anyhow::anyhow!(crate::strings::DTPREP_OUTPUT_PARENT_MISSING))?;
    fs::create_dir_all(output_parent)?;
    let temporary_directory = temporary_directory(output_parent)?;
    fs::create_dir_all(&temporary_directory)?;
    let converted = match converter.convert(path, &temporary_directory) {
        Ok(converted) => converted,
        Err(error) => {
            let _ = fs::remove_dir(&temporary_directory);
            return Err(error);
        }
    };
    let placement = (|| -> anyhow::Result<Option<String>> {
        match mode {
            DtPrepMode::Replace => {
                let backup_parent = backup
                    .parent()
                    .ok_or_else(|| anyhow::anyhow!(crate::strings::DTPREP_BACKUP_PARENT_MISSING))?;
                fs::create_dir_all(backup_parent)?;
                let backup_target = if backup.exists() {
                    unique_path(&backup)?
                } else {
                    backup.clone()
                };
                fs::rename(path, &backup_target)?;
                match fs::rename(&converted, &output) {
                    Ok(()) => {}
                    Err(error) => {
                        if fs::rename(&backup_target, path).is_err() {
                            return Err(anyhow::anyhow!(
                                "{}: {} -> {}: {error}",
                                crate::strings::DTPREP_RESTORE_FAILED,
                                backup_target.display(),
                                path.display()
                            ));
                        }
                        return Err(anyhow::Error::from(error));
                    }
                }
                let sidecar_warning = match write_sidecar_if_absent(&sidecar) {
                    Ok(()) => None,
                    Err(error) => Some(format!(
                        "{}: {}: {error}",
                        crate::strings::EXEC_SIDECAR_FAILED,
                        sidecar.display()
                    )),
                };
                let _ = root;
                Ok(sidecar_warning)
            }
            DtPrepMode::DtReady => {
                if output.exists() {
                    result.skipped += 1;
                    return Ok(None);
                }
                fs::rename(&converted, &output)?;
                match write_sidecar_if_absent(&sidecar) {
                    Ok(()) => Ok(None),
                    Err(error) => Ok(Some(format!(
                        "{}: {}: {error}",
                        crate::strings::EXEC_SIDECAR_FAILED,
                        sidecar.display()
                    ))),
                }
            }
        }
    })();
    let _ = fs::remove_dir(&temporary_directory);
    let outcome = placement?;
    let _ = fs::remove_dir(&temporary_directory);
    Ok(outcome)
}

fn log_failure(observer: &mut Option<&mut dyn RunObserver>, path: &Path, error: &anyhow::Error) {
    if let Some(observer) = observer.as_deref_mut() {
        observer.log(
            RunLogLevel::Error,
            &format!(
                "{}: {}: {error}",
                crate::strings::DTPREP_FAILED,
                path.display()
            ),
        );
    }
}

fn temporary_directory(parent: &Path) -> anyhow::Result<PathBuf> {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let index = COUNTER.fetch_add(1, Ordering::SeqCst);
    Ok(parent.join(format!(
        ".photo_sort_city-dtprep-{}-{index}",
        std::process::id()
    )))
}

fn unique_path(path: &Path) -> anyhow::Result<PathBuf> {
    if !path.exists() {
        return Ok(path.to_path_buf());
    }
    let stem = crate::plan::file_stem(path);
    let extension = crate::plan::extension(path);
    for index in 1..=9_999 {
        let candidate = path.with_file_name(format!("{stem}_{index}{extension}"));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    anyhow::bail!(crate::strings::PLAN_TOO_MANY_NAME_CONFLICTS)
}

pub fn write_sidecar_if_absent(path: &Path) -> anyhow::Result<()> {
    if path.exists() {
        return Ok(());
    }
    let xmp = format!(
        r#"<?xpacket begin="﻿" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:darktable="http://darktable.sf.net/"
    darktable:xmp_version="5"
    darktable:raw_params="0"
    darktable:auto_presets_applied="1"
    darktable:history_end="1"
    darktable:iop_order_version="4">
   <darktable:history>
    <rdf:Seq>
     <rdf:li
      darktable:num="0"
      darktable:operation="exposure"
      darktable:enabled="1"
      darktable:modversion="7"
      darktable:params="{DT_EV_PARAMS}"
      darktable:multi_name=""
      darktable:multi_name_hand_edited="0"
      darktable:multi_priority="0"
      darktable:blendop_version="14"
      darktable:blendop_params="{DT_BLEND_PARAMS}"/>
    </rdf:Seq>
   </darktable:history>
  </rdf:Description>
</rdf:RDF>
</x:xmpmeta>
"#
    );
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!(crate::strings::DTPREP_OUTPUT_PARENT_MISSING))?;
    fs::create_dir_all(parent)?;
    fs::write(path, xmp)?;
    Ok(())
}

pub const DT_EV_PARAMS: &str = "0000000033b7513ae04f6d4000004842000080c00100000001000000";
pub const DT_BLEND_PARAMS: &str =
    "gz08eJxjYGBgYAFiCQYYOOHEgAZY0QWAgBGLGANDgz0Ej1Q+dlAx68oBEMbFxwX+AwGIBgCbGCeh";

#[cfg(test)]
mod tests {
    use super::*;
    use exif::experimental::Writer;
    use exif::{Field, In, Tag, Value};
    use std::io::Cursor;
    use tempfile::tempdir;

    struct CopyConverter;

    impl DngConverter for CopyConverter {
        fn convert(&self, source: &Path, output_directory: &Path) -> anyhow::Result<PathBuf> {
            let output = output_directory.join(source.file_name().unwrap());
            fs::write(&output, b"converted-dng")?;
            Ok(output)
        }
    }

    struct FailingConverter;

    impl DngConverter for FailingConverter {
        fn convert(&self, _source: &Path, _output_directory: &Path) -> anyhow::Result<PathBuf> {
            anyhow::bail!(crate::strings::DTPREP_CONVERTER_FAILED)
        }
    }

    fn apple_maker_note_with_value(numerator: i32, denominator: i32) -> Vec<u8> {
        let mut maker_note = b"Apple iOS\0".to_vec();
        maker_note.extend_from_slice(&[0, 1]);
        maker_note.extend_from_slice(b"II");
        maker_note.extend_from_slice(&1_u16.to_le_bytes());
        maker_note.extend_from_slice(&0x0021_u16.to_le_bytes());
        maker_note.extend_from_slice(&10_u16.to_le_bytes());
        maker_note.extend_from_slice(&1_u32.to_le_bytes());
        maker_note.extend_from_slice(&0x5b4_u32.to_le_bytes());
        maker_note.resize(0x5b4, 0);
        maker_note.extend_from_slice(&numerator.to_le_bytes());
        maker_note.extend_from_slice(&denominator.to_le_bytes());
        maker_note
    }

    fn apple_maker_note() -> Vec<u8> {
        apple_maker_note_with_value(135334, 164981)
    }

    fn synthetic_pro_raw(path: &Path) {
        let maker_note = apple_maker_note();
        let make = Field {
            tag: Tag::Make,
            ifd_num: In::PRIMARY,
            value: Value::Ascii(vec![b"Apple".to_vec()]),
        };
        let maker_note_field = Field {
            tag: exif::Tag(exif::Context::Exif, 0x927c),
            ifd_num: In::PRIMARY,
            value: Value::Undefined(maker_note, 0),
        };
        let mut writer = Writer::new();
        writer.push_field(&make);
        writer.push_field(&maker_note_field);
        let mut buffer = Cursor::new(Vec::new());
        writer.write(&mut buffer, true).unwrap();
        fs::write(path, buffer.into_inner()).unwrap();
    }

    fn synthetic_adobe_converted_pro_raw_with_value(path: &Path, numerator: i32, denominator: i32) {
        let maker_note = apple_maker_note_with_value(numerator, denominator);
        let mut dng_private_data = b"Adobe\0".to_vec();
        let mut makn = b"II\0\0\x0d\x04\0\0".to_vec();
        makn.extend_from_slice(&maker_note);
        dng_private_data.extend_from_slice(b"MakN");
        dng_private_data.extend_from_slice(&(makn.len() as u32).to_be_bytes());
        dng_private_data.extend_from_slice(&makn);
        let make = Field {
            tag: Tag::Make,
            ifd_num: In::PRIMARY,
            value: Value::Ascii(vec![b"Apple".to_vec()]),
        };
        let dng_private_data_field = Field {
            tag: exif::Tag(exif::Context::Tiff, 0x_c634),
            ifd_num: In::PRIMARY,
            value: Value::Undefined(dng_private_data, 0),
        };
        let mut writer = Writer::new();
        writer.push_field(&make);
        writer.push_field(&dng_private_data_field);
        let mut buffer = Cursor::new(Vec::new());
        writer.write(&mut buffer, true).unwrap();
        fs::write(path, buffer.into_inner()).unwrap();
    }

    fn synthetic_adobe_converted_pro_raw(path: &Path) {
        synthetic_adobe_converted_pro_raw_with_value(path, 135334, 164981);
    }

    #[test]
    fn replace_moves_original_to_backup_and_writes_sidecar() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("tree");
        fs::create_dir_all(&root).unwrap();
        let source = root.join("IMG_0001.dng");
        synthetic_pro_raw(&source);
        let result = prepare(
            &root,
            &root,
            DtPrepMode::Replace,
            &CopyConverter,
            None,
            None,
        )
        .unwrap();
        assert_eq!(result.processed, 1);
        assert_eq!(fs::read(&source).unwrap(), b"converted-dng");
        assert_eq!(
            fs::read(root.join("ProRAW_originals/IMG_0001.dng")).unwrap()[0],
            b'I'
        );
        assert!(root.join("IMG_0001.dng.xmp").is_file());
    }

    #[test]
    fn adobe_converted_pro_raw_is_selected_for_processing() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("tree");
        fs::create_dir_all(&root).unwrap();
        let source = root.join("IMG_0002.dng");
        synthetic_adobe_converted_pro_raw(&source);
        let result = prepare(
            &root,
            &root,
            DtPrepMode::DtReady,
            &CopyConverter,
            None,
            None,
        )
        .unwrap();
        assert_eq!(result.processed, 1);
        assert_eq!(result.skipped, 0);
        assert!(root.join("dt_ready/IMG_0002.dng").is_file());
        assert!(root.join("dt_ready/IMG_0002.dng.xmp").is_file());
    }

    #[test]
    fn zero_headroom_adobe_converted_pro_raw_is_selected_for_processing() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("tree");
        fs::create_dir_all(&root).unwrap();
        let source = root.join("IMG_0003.dng");
        synthetic_adobe_converted_pro_raw_with_value(&source, 0, 1);
        let result = prepare(
            &root,
            &root,
            DtPrepMode::DtReady,
            &CopyConverter,
            None,
            None,
        )
        .unwrap();
        assert_eq!(result.processed, 1);
        assert_eq!(result.skipped, 0);
        assert!(root.join("dt_ready/IMG_0003.dng").is_file());
        assert!(root.join("dt_ready/IMG_0003.dng.xmp").is_file());
    }

    #[test]
    fn dt_ready_does_not_modify_original_or_overwrite_output() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("tree");
        fs::create_dir_all(&root).unwrap();
        let source = root.join("IMG_0001.dng");
        synthetic_pro_raw(&source);
        let original = fs::read(&source).unwrap();
        let output = root.join("dt_ready/IMG_0001.dng");
        fs::create_dir_all(output.parent().unwrap()).unwrap();
        fs::write(&output, b"existing").unwrap();
        let result = prepare(
            &root,
            &root,
            DtPrepMode::DtReady,
            &CopyConverter,
            None,
            None,
        )
        .unwrap();
        assert_eq!(result.skipped, 1);
        assert_eq!(fs::read(&source).unwrap(), original);
        assert_eq!(fs::read(&output).unwrap(), b"existing");
    }

    #[test]
    fn converter_failures_are_counted_and_processing_continues() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("tree");
        fs::create_dir_all(&root).unwrap();
        for name in ["one.dng", "two.dng"] {
            synthetic_pro_raw(&root.join(name));
        }
        let result = prepare(
            &root,
            &root,
            DtPrepMode::DtReady,
            &FailingConverter,
            None,
            None,
        )
        .unwrap();
        assert_eq!(result.failed, 2);
        assert!(root.join("one.dng").is_file());
        assert!(root.join("two.dng").is_file());
        assert!(!root.join("dt_ready/one.dng").exists());
    }

    #[test]
    fn cancellation_stops_before_processing() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("tree");
        fs::create_dir_all(&root).unwrap();
        synthetic_pro_raw(&root.join("one.dng"));
        let cancel = AtomicBool::new(true);
        let result = prepare(
            &root,
            &root,
            DtPrepMode::Replace,
            &CopyConverter,
            None,
            Some(&cancel),
        )
        .unwrap();
        assert!(result.cancelled);
        assert!(root.join("one.dng").is_file());
    }

    #[test]
    fn missing_converter_fails_before_touching_files() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("tree");
        fs::create_dir_all(&root).unwrap();
        let source = root.join("one.dng");
        synthetic_pro_raw(&source);
        let converter = AdobeDngConverter::new(PathBuf::from("/nonexistent/DNG"));
        let error = prepare(&root, &root, DtPrepMode::Replace, &converter, None, None).unwrap_err();
        assert!(error.to_string().contains("Adobe DNG Converter"));
        assert!(error.to_string().contains("/nonexistent/DNG"));
        assert!(source.is_file());
        assert!(!root.join("ProRAW_originals").exists());
    }
}
