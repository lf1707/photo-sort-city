use chrono::{DateTime, Local, NaiveDateTime};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DateTimeSource {
    Exif,
    Quicktime,
    #[default]
    None,
}

impl DateTimeSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Exif => "exif",
            Self::Quicktime => "quicktime",
            Self::None => "none",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct FileMetadata {
    pub datetime: Option<NaiveDateTime>,
    pub datetime_source: DateTimeSource,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub make: Option<String>,
    pub model: Option<String>,
    pub hdr_headroom: Option<f64>,
}

pub fn read_metadata(path: &Path) -> anyhow::Result<FileMetadata> {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(extension.as_str(), "mov" | "mp4" | "3gp") {
        return parse_quicktime(path);
    }
    let file = std::fs::File::open(path)?;
    let mut reader = std::io::BufReader::new(file);
    let mut out = FileMetadata::default();
    let exif = exif::Reader::new()
        .continue_on_error(true)
        .read_from_container(&mut reader)
        .or_else(|error| error.distill_partial_result(|_| {}));
    if let Ok(exif) = exif.as_ref() {
        apply_exif(exif, &mut out);
        out.hdr_headroom = apple_hdr_headroom(exif);
    }
    if out.hdr_headroom.is_none() {
        out.hdr_headroom = apple_hdr_headroom_from_dng_private_data(&mut reader);
    }
    if out.hdr_headroom.is_none() {
        if let Ok(exif) = exif.as_ref() {
            out.hdr_headroom = tiff_maker_note_hdr_headroom(exif);
        }
    }
    Ok(out)
}

fn apply_exif(exif: &exif::Exif, out: &mut FileMetadata) {
    out.datetime = exif_datetime(exif);
    out.datetime_source = if out.datetime.is_some() {
        DateTimeSource::Exif
    } else {
        DateTimeSource::None
    };
    out.make = ascii_field(exif, exif::Tag::Make)
        .map(str::trim)
        .map(String::from);
    out.model = ascii_field(exif, exif::Tag::Model)
        .map(str::trim)
        .map(String::from);
    apply_gps(exif, out);
}

fn exif_datetime(exif: &exif::Exif) -> Option<NaiveDateTime> {
    let candidates = [
        (exif::Context::Exif, 0x9003_u16),
        (exif::Context::Tiff, 0x9003),
        (exif::Context::Exif, 0x9004),
        (exif::Context::Tiff, 0x9004),
        (exif::Context::Tiff, 0x0132),
    ];
    for (context, id) in candidates {
        if let Some(value) = ascii_field(exif, exif::Tag(context, id)) {
            if let Some(datetime) = parse_exif_datetime(value.trim()) {
                return Some(datetime);
            }
        }
    }
    None
}

fn apply_gps(exif: &exif::Exif, out: &mut FileMetadata) {
    let latitude = rational_field(exif, 0x0002).and_then(coordinate);
    let longitude = rational_field(exif, 0x0004).and_then(coordinate);
    let latitude = latitude.map(|value| {
        if direction(exif, 0x0001).as_deref() == Some("S") {
            -value
        } else {
            value
        }
    });
    let longitude = longitude.map(|value| {
        if direction(exif, 0x0003).as_deref() == Some("W") {
            -value
        } else {
            value
        }
    });
    if let (Some(lat), Some(lon)) = (latitude, longitude) {
        out.lat = Some(lat);
        out.lon = Some(lon);
    }
}

fn rational_field(exif: &exif::Exif, id: u16) -> Option<Vec<exif::Rational>> {
    match exif
        .get_field(exif::Tag(exif::Context::Gps, id), exif::In::PRIMARY)?
        .value
    {
        exif::Value::Rational(ref values) => Some(values.clone()),
        _ => None,
    }
}

fn coordinate(values: Vec<exif::Rational>) -> Option<f64> {
    if values.len() < 2 {
        return None;
    }
    let degrees = rational_to_f64(values[0])?;
    let minutes = rational_to_f64(values[1])?;
    let seconds = values
        .get(2)
        .and_then(|value| rational_to_f64(*value))
        .unwrap_or(0.0);
    Some(degrees + minutes / 60.0 + seconds / 3600.0)
}

fn rational_to_f64(value: exif::Rational) -> Option<f64> {
    if value.denom == 0 {
        return None;
    }
    Some(f64::from(value.num) / f64::from(value.denom))
}

fn direction(exif: &exif::Exif, id: u16) -> Option<String> {
    ascii_field(exif, exif::Tag(exif::Context::Gps, id))
        .map(|value| value.trim_matches('\0').to_string())
}

fn ascii_field(exif: &exif::Exif, tag: exif::Tag) -> Option<&str> {
    let field = exif.get_field(tag, exif::In::PRIMARY)?;
    match &field.value {
        exif::Value::Ascii(values) => std::str::from_utf8(values.first()?).ok(),
        _ => None,
    }
}

fn apple_hdr_headroom(exif: &exif::Exif) -> Option<f64> {
    for context in [exif::Context::Exif, exif::Context::Tiff] {
        if let Some(data) = maker_note_data(exif, context) {
            if data.starts_with(b"Apple iOS\0") {
                return parse_apple_maker_note_rational(data);
            }
        }
    }
    None
}

fn tiff_maker_note_hdr_headroom(exif: &exif::Exif) -> Option<f64> {
    for context in [exif::Context::Exif, exif::Context::Tiff] {
        if let Some(data) = maker_note_data(exif, context) {
            if let Some(headroom) = parse_ifd_rational(data, 0x_c7a4) {
                return Some(headroom);
            }
        }
    }
    None
}

fn maker_note_data(exif: &exif::Exif, context: exif::Context) -> Option<&[u8]> {
    let field = exif.get_field(exif::Tag(context, 0x927c), exif::In::PRIMARY)?;
    match &field.value {
        exif::Value::Undefined(value, _) | exif::Value::Byte(value) => Some(value),
        _ => None,
    }
}

fn apple_hdr_headroom_from_dng_private_data<R: Read + Seek>(reader: &mut R) -> Option<f64> {
    let file_length = reader.seek(SeekFrom::End(0)).ok()?;
    reader.seek(SeekFrom::Start(0)).ok()?;
    let mut header = [0_u8; 8];
    reader.read_exact(&mut header).ok()?;
    let little = match &header[..4] {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return None,
    };
    let read_u16 = |bytes: &[u8]| -> Option<u16> {
        let bytes: [u8; 2] = bytes.try_into().ok()?;
        Some(if little {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        })
    };
    let read_u32 = |bytes: &[u8]| -> Option<u32> {
        let bytes: [u8; 4] = bytes.try_into().ok()?;
        Some(if little {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        })
    };
    let ifd_offset = usize::try_from(read_u32(&header[4..8])?).ok()?;
    reader.seek(SeekFrom::Start(ifd_offset as u64)).ok()?;
    let mut count = [0_u8; 2];
    reader.read_exact(&mut count).ok()?;
    let entry_count = usize::from(read_u16(&count)?);
    reader.seek(SeekFrom::Start(ifd_offset as u64)).ok()?;
    let table_size = 2_usize
        .checked_add(entry_count.checked_mul(12)?)?
        .checked_add(4)?;
    let ifd_end = ifd_offset.checked_add(table_size)?;
    if u64::try_from(ifd_end).ok()? > file_length {
        return None;
    }
    let mut ifd = vec![0_u8; table_size];
    reader.read_exact(&mut ifd).ok()?;
    for index in 0..entry_count {
        let entry_offset = 2_usize.checked_add(index.checked_mul(12)?)?;
        let entry_end = entry_offset.checked_add(12)?;
        if entry_end > ifd.len() {
            return None;
        }
        let entry = &ifd[entry_offset..entry_end];
        if read_u16(&entry[..2])? != 0x_c634 {
            continue;
        }
        let field_type = read_u16(&entry[2..4])?;
        if !matches!(field_type, 1 | 7) {
            continue;
        }
        let count = usize::try_from(read_u32(&entry[4..8])?).ok()?;
        if count <= 4 {
            let data = entry.get(8..8_usize.checked_add(count)?)?;
            if let Some(headroom) = parse_dng_private_data_makn(data) {
                return Some(headroom);
            }
            continue;
        }
        let value_offset = usize::try_from(read_u32(&entry[8..12])?).ok()?;
        let value_end = value_offset.checked_add(count)?;
        if u64::try_from(value_end).ok()? > file_length {
            return None;
        }
        reader.seek(SeekFrom::Start(value_offset as u64)).ok()?;
        let mut value = vec![0_u8; count];
        reader.read_exact(&mut value).ok()?;
        if let Some(headroom) = parse_dng_private_data_makn(&value) {
            return Some(headroom);
        }
    }
    None
}

fn parse_dng_private_data_makn(data: &[u8]) -> Option<f64> {
    if !data.starts_with(b"Adobe\0") {
        return None;
    }
    let mut offset = 6_usize;
    while data.len().checked_sub(offset)? >= 8 {
        let block_type = data.get(offset..offset.checked_add(4)?)?;
        let length = usize::try_from(u32::from_be_bytes(
            data.get(offset.checked_add(4)?..offset.checked_add(8)?)?
                .try_into()
                .ok()?,
        ))
        .ok()?;
        offset = offset.checked_add(8)?;
        let end = offset.checked_add(length)?;
        if end > data.len() {
            return None;
        }
        if block_type == b"MakN" {
            let maker_note = &data[offset..end];
            let apple_offset = maker_note
                .windows(10)
                .take(16)
                .position(|window| window == b"Apple iOS\0".as_slice())?;
            if let Some(headroom) = parse_apple_maker_note_rational(&maker_note[apple_offset..]) {
                return Some(headroom);
            }
        }
        offset = end;
    }
    None
}

fn parse_apple_maker_note_rational(data: &[u8]) -> Option<f64> {
    // Apple iOS MakerNotes have no TIFF header. After the 10-byte vendor
    // prefix they contain two bytes of private flags, an endian marker, an
    // entry count, and then a 12-byte-per-entry IFD.
    if data.len() < 16 {
        return None;
    }
    let little = match &data[12..14] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let read_u16 = |offset: usize| -> Option<u16> {
        let bytes = data.get(offset..offset + 2)?;
        let bytes: [u8; 2] = bytes.try_into().ok()?;
        Some(if little {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        })
    };
    let read_u32 = |offset: usize| -> Option<u32> {
        let bytes = data.get(offset..offset + 4)?;
        let bytes: [u8; 4] = bytes.try_into().ok()?;
        Some(if little {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        })
    };
    let read_i32 = |offset: usize| -> Option<i32> {
        let bytes = data.get(offset..offset + 4)?;
        let bytes: [u8; 4] = bytes.try_into().ok()?;
        Some(if little {
            i32::from_le_bytes(bytes)
        } else {
            i32::from_be_bytes(bytes)
        })
    };
    let count = usize::from(read_u16(14)?);
    for index in 0..count {
        let entry = 16usize.checked_add(index.checked_mul(12)?)?;
        if read_u16(entry)? != 0x0021 || read_u16(entry + 2)? != 10 {
            continue;
        }
        if read_u32(entry + 4)? != 1 {
            continue;
        }
        // SRATIONAL values are stored out of line. The offset is relative to
        // the first byte of the complete Apple MakerNote blob.
        let value_offset = usize::try_from(read_u32(entry + 8)?).ok()?;
        let numerator = read_i32(value_offset)?;
        let denominator = read_i32(value_offset.checked_add(4)?)?;
        if denominator == 0 {
            return None;
        }
        return Some(f64::from(numerator) / f64::from(denominator));
    }
    None
}

fn parse_ifd_rational(data: &[u8], wanted: u16) -> Option<f64> {
    if data.len() < 8 || &data[2..4] != b"*\0" {
        return None;
    }
    let little = &data[..2] == b"II";
    let read_u16 = |offset: usize| -> Option<u16> {
        let bytes = data.get(offset..offset + 2)?;
        Some(if little {
            u16::from_le_bytes(bytes.try_into().ok()?)
        } else {
            u16::from_be_bytes(bytes.try_into().ok()?)
        })
    };
    let read_u32 = |offset: usize| -> Option<u32> {
        let bytes = data.get(offset..offset + 4)?;
        Some(if little {
            u32::from_le_bytes(bytes.try_into().ok()?)
        } else {
            u32::from_be_bytes(bytes.try_into().ok()?)
        })
    };
    let start = usize::try_from(read_u32(4)?).ok()?;
    let count = usize::from(read_u16(start)?);
    for index in 0..count {
        let entry = start.checked_add(2)?.checked_add(index.checked_mul(12)?)?;
        if read_u16(entry)? != wanted || read_u16(entry + 2)? != 5 {
            continue;
        }
        if read_u32(entry + 4)? != 1 {
            continue;
        }
        let value_offset = usize::try_from(read_u32(entry + 8)?).ok()?;
        let numerator = read_u32(value_offset)?;
        let denominator = read_u32(value_offset.checked_add(4)?)?;
        if denominator == 0 {
            return None;
        }
        return Some(f64::from(numerator) / f64::from(denominator));
    }
    None
}

pub fn sha256(path: &Path) -> anyhow::Result<String> {
    let mut file = std::io::BufReader::new(std::fs::File::open(path)?);
    let mut hash = Sha256::new();
    let mut buffer = [0_u8; 128 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

pub fn parse_exif_datetime(value: &str) -> Option<NaiveDateTime> {
    for format in ["%Y-%m-%d %H:%M:%S", "%Y:%m:%d %H:%M:%S"] {
        if let Ok(value) = NaiveDateTime::parse_from_str(value, format) {
            return Some(value);
        }
    }
    None
}

pub fn parse_iso6709(value: &str) -> Option<(f64, f64)> {
    let value = value.trim().trim_end_matches('/');
    let mut numbers = Vec::new();
    let mut current = String::new();
    let mut sign = 1.0;
    for character in value.chars() {
        if character == '+' || character == '-' {
            if !current.is_empty() {
                numbers.push(sign * current.trim().parse::<f64>().ok()?);
            }
            current.clear();
            sign = if character == '-' { -1.0 } else { 1.0 };
        }
        if character.is_ascii_digit() || character == '.' || character == ' ' {
            current.push(character);
        }
    }
    if !current.is_empty() {
        numbers.push(sign * current.trim().parse::<f64>().ok()?);
    }
    let (lat, lon) = (*numbers.first()?, *numbers.get(1)?);
    if lat.is_finite()
        && lon.is_finite()
        && (-90.0..=90.0).contains(&lat)
        && (-180.0..=180.0).contains(&lon)
    {
        Some((lat, lon))
    } else {
        None
    }
}

fn parse_quicktime(path: &Path) -> anyhow::Result<FileMetadata> {
    let file = std::fs::File::open(path)?;
    let file_size = file.metadata()?.len();
    let mut parser = QuickTimeParser::new(file, file_size);
    let mut metadata = FileMetadata::default();
    parser.parse_movie(&mut metadata)?;
    Ok(metadata)
}

struct QuickTimeParser<R> {
    reader: R,
    file_size: u64,
    depth: usize,
    date_priority: u8,
}

#[derive(Debug, Clone, Copy)]
struct AtomHeader {
    kind: [u8; 4],
    start: u64,
    size: u64,
    content_start: u64,
}

impl AtomHeader {
    fn end(&self) -> Option<u64> {
        self.start.checked_add(self.size)
    }
}

impl<R: Read + Seek> QuickTimeParser<R> {
    fn new(reader: R, file_size: u64) -> Self {
        Self {
            reader,
            file_size,
            depth: 0,
            date_priority: 0,
        }
    }

    fn parse_movie(&mut self, metadata: &mut FileMetadata) -> anyhow::Result<()> {
        let mut offset = 0_u64;
        while let Some(atom) = self.read_header(offset)? {
            let Some(next_offset) = atom.end() else {
                break;
            };
            if next_offset > self.file_size || next_offset <= offset {
                break;
            }
            if atom.kind == *b"moov" {
                self.parse_children(atom, metadata)?;
                break;
            }
            offset = next_offset;
        }
        Ok(())
    }

    fn parse_children(
        &mut self,
        parent: AtomHeader,
        metadata: &mut FileMetadata,
    ) -> anyhow::Result<()> {
        if self.depth > 6 {
            return Ok(());
        }
        self.depth += 1;
        let start = parent.content_start;
        let end = parent.end().unwrap_or(self.file_size).min(self.file_size);
        let mut offset = start;
        while offset < end {
            let Some(atom) = self.read_header(offset)? else {
                break;
            };
            let Some(atom_end) = atom.end() else {
                break;
            };
            if atom_end > end || atom_end > self.file_size {
                break;
            }
            if atom.kind == *b"meta" {
                self.parse_meta(atom, metadata)?;
            } else if atom.kind == *b"udta" || Self::is_container(atom.kind) {
                self.parse_children(atom, metadata)?;
            } else if atom.kind == *b"mvhd" {
                self.parse_mvhd(atom, metadata)?;
            } else if atom.kind == [0xa9, b'd', b'a', b'y'] {
                self.parse_day(atom, metadata)?;
            }
            offset = atom_end;
        }
        self.depth -= 1;
        Ok(())
    }

    fn is_container(kind: [u8; 4]) -> bool {
        kind == *b"moov"
            || kind == *b"trak"
            || kind == *b"mdia"
            || kind == *b"minf"
            || kind == *b"stbl"
            || kind == *b"ilst"
    }

    fn parse_meta(&mut self, atom: AtomHeader, metadata: &mut FileMetadata) -> anyhow::Result<()> {
        let content_start = self.meta_content_start(atom)?;
        let end = atom
            .end()
            .ok_or_else(|| anyhow::anyhow!(crate::strings::META_BAD_QUICKTIME_BOX))?
            .min(self.file_size);
        let mut offset = content_start;
        let mut keys = Vec::new();
        while offset < end {
            let Some(child) = self.read_header(offset)? else {
                break;
            };
            let Some(child_end) = child.end() else {
                break;
            };
            if child_end > end || child_end <= offset {
                break;
            }
            if child.kind == *b"keys" {
                keys = self.read_keys(child)?;
            } else if child.kind == *b"ilst" && !keys.is_empty() {
                self.parse_ilst(child, metadata, &keys)?;
            }
            offset = child_end;
        }
        Ok(())
    }

    fn meta_content_start(&mut self, atom: AtomHeader) -> anyhow::Result<u64> {
        let end = atom
            .end()
            .ok_or_else(|| anyhow::anyhow!(crate::strings::META_BAD_QUICKTIME_BOX))?
            .min(self.file_size);
        let quicktime_candidate = atom.content_start;
        if let Some(child) = self.read_header(quicktime_candidate)? {
            let child_end = child
                .end()
                .ok_or_else(|| anyhow::anyhow!(crate::strings::META_BAD_QUICKTIME_BOX))?;
            if child.kind == *b"hdlr" && child_end <= end {
                return Ok(quicktime_candidate);
            }
        }
        atom.content_start
            .checked_add(4)
            .filter(|value| *value < end)
            .ok_or_else(|| anyhow::anyhow!(crate::strings::META_BAD_QUICKTIME_BOX))
    }

    fn set_datetime(&mut self, datetime: NaiveDateTime, priority: u8, metadata: &mut FileMetadata) {
        if priority >= self.date_priority {
            self.date_priority = priority;
            metadata.datetime = Some(datetime);
            metadata.datetime_source = DateTimeSource::Quicktime;
        }
    }

    fn read_header(&mut self, offset: u64) -> anyhow::Result<Option<AtomHeader>> {
        if offset >= self.file_size || offset.saturating_add(8) > self.file_size {
            return Ok(None);
        }
        self.reader.seek(SeekFrom::Start(offset))?;
        let mut header = [0_u8; 8];
        self.reader.read_exact(&mut header)?;
        let kind = [header[4], header[5], header[6], header[7]];
        let mut size = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as u64;
        let mut content_start = offset.saturating_add(8);
        if size == 1 {
            if offset.saturating_add(16) > self.file_size {
                return Ok(None);
            }
            let mut extended = [0_u8; 8];
            self.reader.read_exact(&mut extended)?;
            size = u64::from_be_bytes(extended);
            content_start = offset.saturating_add(16);
        }
        if size < content_start.saturating_sub(offset) {
            return Ok(None);
        }
        Ok(Some(AtomHeader {
            kind,
            start: offset,
            size,
            content_start,
        }))
    }

    fn read_box(&mut self, atom: AtomHeader) -> anyhow::Result<Vec<u8>> {
        let end = atom
            .end()
            .ok_or_else(|| anyhow::anyhow!(crate::strings::META_BAD_QUICKTIME_BOX))?
            .min(self.file_size);
        let length = usize::try_from(end.saturating_sub(atom.content_start))?;
        if length > 16 * 1024 * 1024 {
            anyhow::bail!(crate::strings::META_QUICKTIME_BOX_TOO_LARGE);
        }
        let mut data = vec![0_u8; length];
        self.reader.seek(SeekFrom::Start(atom.content_start))?;
        self.reader.read_exact(&mut data)?;
        Ok(data)
    }

    fn read_keys(&mut self, atom: AtomHeader) -> anyhow::Result<Vec<String>> {
        let data = self.read_box(atom)?;
        if data.len() < 8 {
            return Ok(Vec::new());
        }
        let count = u32::from_be_bytes([data[4], data[5], data[6], data[7]]) as usize;
        let mut offset: usize = 8;
        let mut keys = Vec::with_capacity(count.min(1024));
        for _ in 0..count {
            if offset.saturating_add(8) > data.len() {
                break;
            }
            let size = u32::from_be_bytes(data[offset..offset + 4].try_into()?) as usize;
            let Some(entry_end) = offset.checked_add(size) else {
                break;
            };
            if size < 8 || entry_end > data.len() || &data[offset + 4..offset + 8] != b"mdta" {
                break;
            }
            keys.push(String::from_utf8_lossy(&data[offset + 8..entry_end]).into_owned());
            offset += size;
        }
        Ok(keys)
    }

    fn parse_ilst(
        &mut self,
        ilst: AtomHeader,
        metadata: &mut FileMetadata,
        keys: &[String],
    ) -> anyhow::Result<()> {
        let end = ilst
            .end()
            .ok_or_else(|| anyhow::anyhow!(crate::strings::META_BAD_QUICKTIME_BOX))?
            .min(self.file_size);
        let mut offset = ilst.content_start;
        while offset < end {
            let Some(item) = self.read_header(offset)? else {
                break;
            };
            let Some(item_end) = item.end() else {
                break;
            };
            if item_end > end {
                break;
            }
            let index = u32::from_be_bytes(item.kind) as usize;
            if index != 0 {
                if let Some(name) = keys.get(index - 1) {
                    if let Some(value) = self.read_data_atom_value(item)? {
                        self.apply_quicktime_key(name, &value, metadata);
                    }
                }
            }
            offset = item_end;
        }
        Ok(())
    }

    fn parse_day(&mut self, day: AtomHeader, metadata: &mut FileMetadata) -> anyhow::Result<()> {
        if let Some(value) = self.read_data_atom_value(day)? {
            if let Some(datetime) = parse_quicktime_utc_date(&value) {
                self.set_datetime(datetime, 2, metadata);
            }
        }
        Ok(())
    }

    fn read_data_atom_value(&mut self, parent: AtomHeader) -> anyhow::Result<Option<String>> {
        let end = parent
            .end()
            .ok_or_else(|| anyhow::anyhow!(crate::strings::META_BAD_QUICKTIME_BOX))?;
        let mut offset = parent.content_start;
        while offset < end {
            let Some(atom) = self.read_header(offset)? else {
                return Ok(None);
            };
            let Some(atom_end) = atom.end() else {
                return Ok(None);
            };
            if atom_end > end {
                return Ok(None);
            }
            if atom.kind == *b"data" {
                let mut data = self.read_box(atom)?;
                if data.len() < 8 {
                    return Ok(None);
                }
                let value_type = u32::from_be_bytes(data[..4].try_into()?);
                if value_type != 1 {
                    return Ok(None);
                }
                data.drain(..8);
                return Ok(Some(
                    String::from_utf8_lossy(&data)
                        .trim_end_matches('\0')
                        .to_string(),
                ));
            }
            offset = atom_end;
        }
        Ok(None)
    }

    fn parse_mvhd(&mut self, atom: AtomHeader, metadata: &mut FileMetadata) -> anyhow::Result<()> {
        let data = self.read_box(atom)?;
        if data.len() < 8 {
            return Ok(());
        }
        let version = data[0];
        let seconds = if version == 1 {
            if data.len() < 12 {
                return Ok(());
            }
            u64::from_be_bytes(data[4..12].try_into()?)
        } else {
            u32::from_be_bytes(data[4..8].try_into()?) as u64
        };
        let Some(timestamp) = seconds.checked_sub(2_082_844_800) else {
            return Ok(());
        };
        let Some(timestamp) = i64::try_from(timestamp).ok() else {
            return Ok(());
        };
        let Some(utc) = DateTime::from_timestamp(timestamp, 0) else {
            return Ok(());
        };
        let local = utc.with_timezone(&Local).naive_local();
        self.set_datetime(local, 1, metadata);
        Ok(())
    }

    fn apply_quicktime_key(&mut self, name: &str, value: &str, metadata: &mut FileMetadata) {
        match name {
            "com.apple.quicktime.creationdate" => {
                if let Some(datetime) = parse_creation_date(value) {
                    self.set_datetime(datetime, 3, metadata);
                }
            }
            "com.apple.quicktime.location.ISO6709" => {
                if let Some((lat, lon)) = parse_iso6709(value) {
                    metadata.lat = Some(lat);
                    metadata.lon = Some(lon);
                }
            }
            "com.apple.quicktime.make" if !value.trim().is_empty() => {
                metadata.make = Some(value.trim().to_owned());
            }
            "com.apple.quicktime.model" if !value.trim().is_empty() => {
                metadata.model = Some(value.trim().to_owned());
            }
            _ => {}
        }
    }
}

fn parse_creation_date(value: &str) -> Option<NaiveDateTime> {
    let local = value.get(..19)?;
    NaiveDateTime::parse_from_str(local, "%Y-%m-%dT%H:%M:%S").ok()
}

fn parse_quicktime_utc_date(value: &str) -> Option<NaiveDateTime> {
    let value = value.trim();
    let parsed = DateTime::parse_from_rfc3339(value)
        .or_else(|_| DateTime::parse_from_rfc3339(&format!("{value}Z")));
    parsed
        .ok()
        .map(|datetime| datetime.with_timezone(&Local).naive_local())
}

#[cfg(test)]
mod tests {
    use super::*;
    use exif::experimental::Writer;
    use exif::{Field, In, Tag, Value};
    use std::io::Cursor;
    use tempfile::tempdir;

    fn ascii_field(tag: Tag, value: &str, context: exif::Context) -> Field {
        Field {
            tag: exif::Tag(context, tag.number()),
            ifd_num: In::PRIMARY,
            value: Value::Ascii(vec![value.as_bytes().to_vec()]),
        }
    }

    fn write_exif(fields: &[Field], path: &std::path::Path) {
        write_exif_endian(fields, path, true);
    }

    fn write_exif_endian(fields: &[Field], path: &std::path::Path, little: bool) {
        let mut writer = Writer::new();
        for field in fields {
            writer.push_field(field);
        }
        let mut buffer = Cursor::new(Vec::new());
        writer.write(&mut buffer, little).unwrap();
        std::fs::write(path, buffer.into_inner()).unwrap();
    }

    fn exif_bytes(fields: &[Field]) -> Vec<u8> {
        let mut writer = Writer::new();
        for field in fields {
            writer.push_field(field);
        }
        let mut buffer = Cursor::new(Vec::new());
        writer.write(&mut buffer, true).unwrap();
        buffer.into_inner()
    }

    fn png_with_exif(exif: &[u8]) -> Vec<u8> {
        let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
        file.extend_from_slice(&(exif.len() as u32).to_be_bytes());
        file.extend_from_slice(b"eXIf");
        file.extend_from_slice(exif);
        file.extend_from_slice(&[0; 4]);
        file
    }

    fn webp_with_exif(exif: &[u8]) -> Vec<u8> {
        let payload_size = exif.len() + exif.len() % 2;
        let riff_size = 4 + 8 + payload_size;
        let mut file = b"RIFF".to_vec();
        file.extend_from_slice(&(riff_size as u32).to_le_bytes());
        file.extend_from_slice(b"WEBP");
        file.extend_from_slice(b"EXIF");
        file.extend_from_slice(&(exif.len() as u32).to_le_bytes());
        file.extend_from_slice(exif);
        if exif.len() % 2 == 1 {
            file.push(0);
        }
        file
    }

    #[test]
    fn parses_both_exif_datetime_formats() {
        assert_eq!(
            parse_exif_datetime("2026:10:29 14:27:40"),
            Some("2026-10-29T14:27:40".parse().unwrap())
        );
        assert_eq!(
            parse_exif_datetime("2026-10-29 14:27:40"),
            Some("2026-10-29T14:27:40".parse().unwrap())
        );
        assert_eq!(parse_exif_datetime("bad"), None);
    }

    #[test]
    fn reads_gps_rationals_and_direction_refs() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("photo.dng");
        let fields = vec![
            ascii_field(
                exif::Tag(exif::Context::Gps, 0x0001),
                "S\0",
                exif::Context::Gps,
            ),
            Field {
                tag: exif::Tag(exif::Context::Gps, 0x0002),
                ifd_num: In::PRIMARY,
                value: Value::Rational(vec![
                    exif::Rational { num: 31, denom: 1 },
                    exif::Rational { num: 15, denom: 1 },
                    exif::Rational { num: 30, denom: 1 },
                ]),
            },
            ascii_field(
                exif::Tag(exif::Context::Gps, 0x0003),
                "W\0",
                exif::Context::Gps,
            ),
            Field {
                tag: exif::Tag(exif::Context::Gps, 0x0004),
                ifd_num: In::PRIMARY,
                value: Value::Rational(vec![
                    exif::Rational { num: 121, denom: 1 },
                    exif::Rational { num: 30, denom: 1 },
                    exif::Rational { num: 0, denom: 1 },
                ]),
            },
        ];
        write_exif(&fields, &path);
        let metadata = read_metadata(&path).unwrap();
        assert!((metadata.lat.unwrap() + 31.258333333).abs() < 1e-8);
        assert!((metadata.lon.unwrap() + 121.5).abs() < 1e-8);
    }

    #[test]
    fn png_and_webp_exif_blocks_are_read() {
        let fields = vec![
            ascii_field(exif::Tag::Make, "Apple\0", exif::Context::Tiff),
            ascii_field(
                exif::Tag(exif::Context::Exif, 0x9003),
                "2026:06:09 08:01:02",
                exif::Context::Exif,
            ),
        ];
        let exif = exif_bytes(&fields);
        let dir = tempdir().unwrap();
        let png = dir.path().join("photo.png");
        let webp = dir.path().join("photo.webp");
        std::fs::write(&png, png_with_exif(&exif)).unwrap();
        std::fs::write(&webp, webp_with_exif(&exif)).unwrap();
        for path in [png, webp] {
            let metadata = read_metadata(&path).unwrap();
            assert_eq!(metadata.make.as_deref(), Some("Apple"));
            assert_eq!(
                metadata.datetime,
                Some("2026-06-09T08:01:02".parse().unwrap())
            );
            assert_eq!(metadata.datetime_source, DateTimeSource::Exif);
        }
    }

    #[test]
    fn leica_ifd0_datetime_original_is_preferred_over_modify_date() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("leica.dng");
        let fields = vec![
            Field {
                tag: exif::Tag(exif::Context::Tiff, 0x9003),
                ifd_num: In::PRIMARY,
                value: Value::Ascii(vec![b"2026:06:09 08:01:02".to_vec()]),
            },
            Field {
                tag: exif::Tag::DateTime,
                ifd_num: In::PRIMARY,
                value: Value::Ascii(vec![b"1999:01:01 00:00:00".to_vec()]),
            },
        ];
        write_exif(&fields, &path);
        let metadata = read_metadata(&path).unwrap();
        assert_eq!(
            metadata.datetime,
            Some("2026-06-09T08:01:02".parse().unwrap())
        );
        assert_eq!(metadata.datetime_source, DateTimeSource::Exif);
    }

    fn make_box(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let size = 8_u32 + body.len() as u32;
        let mut result = size.to_be_bytes().to_vec();
        result.extend_from_slice(kind);
        result.extend_from_slice(body);
        result
    }

    fn typed_box(kind: [u8; 4], body: &[u8]) -> Vec<u8> {
        let size = 8_u32 + body.len() as u32;
        let mut result = size.to_be_bytes().to_vec();
        result.extend_from_slice(&kind);
        result.extend_from_slice(body);
        result
    }

    fn extended_mdat(length: usize) -> Vec<u8> {
        let size = 16_u64 + length as u64;
        let mut result = vec![0, 0, 0, 1];
        result.extend_from_slice(b"mdat");
        result.extend_from_slice(&size.to_be_bytes());
        result.extend(std::iter::repeat_n(0_u8, length));
        result
    }

    fn apple_maker_note_with_value(little: bool, numerator: i32, denominator: i32) -> Vec<u8> {
        let mut data = b"Apple iOS\0".to_vec();
        data.extend_from_slice(&[0, 1]);
        data.extend_from_slice(if little { b"II" } else { b"MM" });
        let count = 1_u16;
        let tag = 0x0021_u16;
        let field_type = 10_u16;
        let field_count = 1_u32;
        let value_offset = 0x5b4_u32;
        if little {
            data.extend_from_slice(&count.to_le_bytes());
            data.extend_from_slice(&tag.to_le_bytes());
            data.extend_from_slice(&field_type.to_le_bytes());
            data.extend_from_slice(&field_count.to_le_bytes());
            data.extend_from_slice(&value_offset.to_le_bytes());
        } else {
            data.extend_from_slice(&count.to_be_bytes());
            data.extend_from_slice(&tag.to_be_bytes());
            data.extend_from_slice(&field_type.to_be_bytes());
            data.extend_from_slice(&field_count.to_be_bytes());
            data.extend_from_slice(&value_offset.to_be_bytes());
        }
        data.resize(0x5b4, 0);
        let numerator_bytes = if little {
            numerator.to_le_bytes()
        } else {
            numerator.to_be_bytes()
        };
        let denominator_bytes = if little {
            denominator.to_le_bytes()
        } else {
            denominator.to_be_bytes()
        };
        data.extend_from_slice(&numerator_bytes);
        data.extend_from_slice(&denominator_bytes);
        data
    }

    fn apple_maker_note(little: bool) -> Vec<u8> {
        apple_maker_note_with_value(little, 135334, 164981)
    }

    fn dng_private_data(maker_note: &[u8], little: bool) -> Vec<u8> {
        let mut data = b"Adobe\0".to_vec();
        let mut makn = if little {
            b"II\0\0\x0d\x04\0\0".to_vec()
        } else {
            b"MM\0\0\x0d\x04\0\0".to_vec()
        };
        data.extend_from_slice(b"MakN");
        makn.extend_from_slice(maker_note);
        data.extend_from_slice(&(makn.len() as u32).to_be_bytes());
        data.extend_from_slice(&makn);
        data
    }

    #[test]
    fn apple_maker_note_reads_offset_rationals_in_both_endians() {
        for little in [true, false] {
            let raw = apple_maker_note(little);
            let headroom = parse_apple_maker_note_rational(&raw).unwrap();
            assert!((headroom - 0.8203005195).abs() < 1e-9);

            let dir = tempdir().unwrap();
            let extension = if little { "heic" } else { "dng" };
            let path = dir.path().join(format!("apple.{extension}"));
            let fields = vec![
                Field {
                    tag: exif::Tag::Make,
                    ifd_num: In::PRIMARY,
                    value: Value::Ascii(vec![b"Apple".to_vec()]),
                },
                Field {
                    tag: exif::Tag(exif::Context::Exif, 0x927c),
                    ifd_num: In::PRIMARY,
                    value: Value::Undefined(raw, 0),
                },
            ];
            write_exif(&fields, &path);
            let metadata = read_metadata(&path).unwrap();
            assert_eq!(metadata.make.as_deref(), Some("Apple"));
            assert!((metadata.hdr_headroom.unwrap() - 0.8203005195).abs() < 1e-9);
        }
    }

    #[test]
    fn apple_dng_private_data_reads_makn_in_both_endians() {
        for little in [true, false] {
            let dir = tempdir().unwrap();
            let path = dir.path().join("converted.dng");
            let private_data = dng_private_data(&apple_maker_note(little), little);
            let fields = vec![
                Field {
                    tag: exif::Tag::Make,
                    ifd_num: In::PRIMARY,
                    value: Value::Ascii(vec![b"Apple".to_vec()]),
                },
                Field {
                    tag: exif::Tag(exif::Context::Tiff, 0x_c634),
                    ifd_num: In::PRIMARY,
                    value: if little {
                        Value::Byte(private_data)
                    } else {
                        Value::Undefined(private_data, 0)
                    },
                },
            ];
            write_exif_endian(&fields, &path, little);
            let metadata = read_metadata(&path).unwrap();
            assert_eq!(metadata.make.as_deref(), Some("Apple"));
            assert!((metadata.hdr_headroom.unwrap() - 0.8203005195).abs() < 1e-9);
        }
    }

    #[test]
    fn apple_dng_private_data_zero_headroom_is_valid() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("zero-headroom.dng");
        let maker_note = apple_maker_note_with_value(false, 0, 1);
        let private_data = dng_private_data(&maker_note, false);
        let fields = vec![
            Field {
                tag: exif::Tag::Make,
                ifd_num: In::PRIMARY,
                value: Value::Ascii(vec![b"Apple".to_vec()]),
            },
            Field {
                tag: exif::Tag(exif::Context::Tiff, 0x_c634),
                ifd_num: In::PRIMARY,
                value: Value::Undefined(private_data, 0),
            },
        ];
        write_exif_endian(&fields, &path, false);
        let metadata = read_metadata(&path).unwrap();
        assert_eq!(metadata.hdr_headroom, Some(0.0));
    }

    #[test]
    fn apple_maker_note_zero_denominator_is_rejected() {
        let raw = apple_maker_note_with_value(true, 1, 0);
        assert_eq!(parse_apple_maker_note_rational(&raw), None);
    }

    #[test]
    fn malformed_dng_private_data_returns_none_without_panic() {
        let maker_note = apple_maker_note(true);
        let mut makn = b"II\0\0\x0d\x04\0\0".to_vec();
        makn.extend_from_slice(&maker_note);
        let truncated = {
            let mut data = b"Adobe\0".to_vec();
            data.extend_from_slice(b"MakN");
            data.extend_from_slice(&(makn.len() as u32).to_be_bytes());
            data
        };
        let overlong = {
            let mut data = b"Adobe\0".to_vec();
            data.extend_from_slice(b"MakN");
            data.extend_from_slice(&(makn.len() as u32 + 1).to_be_bytes());
            data.extend_from_slice(&makn);
            data
        };

        for private_data in [truncated, overlong] {
            let dir = tempdir().unwrap();
            let path = dir.path().join("malformed.dng");
            let fields = vec![
                Field {
                    tag: exif::Tag::Make,
                    ifd_num: In::PRIMARY,
                    value: Value::Ascii(vec![b"Apple".to_vec()]),
                },
                Field {
                    tag: exif::Tag(exif::Context::Tiff, 0x_c634),
                    ifd_num: In::PRIMARY,
                    value: Value::Undefined(private_data, 0),
                },
            ];
            write_exif(&fields, &path);
            let metadata = read_metadata(&path).unwrap();
            assert_eq!(metadata.make.as_deref(), Some("Apple"));
            assert_eq!(metadata.hdr_headroom, None);
        }
    }

    #[test]
    fn non_apple_maker_note_falls_back_to_tiff_ifd() {
        let mut raw = b"II*\0".to_vec();
        raw.extend_from_slice(&8_u32.to_le_bytes());
        raw.extend_from_slice(&1_u16.to_le_bytes());
        raw.extend_from_slice(&0x_c7a4_u16.to_le_bytes());
        raw.extend_from_slice(&5_u16.to_le_bytes());
        raw.extend_from_slice(&1_u32.to_le_bytes());
        raw.extend_from_slice(&24_u32.to_le_bytes());
        raw.extend_from_slice(&0_u16.to_le_bytes());
        raw.extend_from_slice(&17_u32.to_le_bytes());
        raw.extend_from_slice(&4_u32.to_le_bytes());

        let dir = tempdir().unwrap();
        let path = dir.path().join("fallback.jpg");
        let fields = vec![Field {
            tag: exif::Tag(exif::Context::Exif, 0x927c),
            ifd_num: In::PRIMARY,
            value: Value::Undefined(raw.clone(), 0),
        }];
        write_exif(&fields, &path);
        assert_eq!(parse_ifd_rational(&raw, 0x_c7a4), Some(4.25));
        assert_eq!(read_metadata(&path).unwrap().hdr_headroom, Some(4.25));
    }

    fn keys_box(names: &[&str]) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(&0_u32.to_be_bytes());
        body.extend_from_slice(&(names.len() as u32).to_be_bytes());
        for name in names {
            let entry_size = 8 + name.len();
            body.extend_from_slice(&(entry_size as u32).to_be_bytes());
            body.extend_from_slice(b"mdta");
            body.extend_from_slice(name.as_bytes());
        }
        make_box(b"keys", &body)
    }

    #[test]
    fn keys_box_parses_apple_mdta_entries_without_name_length() {
        let names = [
            "com.apple.quicktime.location.accuracy.horizontal",
            "com.apple.quicktime.live-photo.auto",
            "com.apple.quicktime.location.ISO6709",
            "com.apple.quicktime.make",
            "com.apple.quicktime.model",
            "com.apple.quicktime.creationdate",
        ];
        let keys = keys_box(&names);
        let mut parser = QuickTimeParser::new(Cursor::new(keys.clone()), keys.len() as u64);
        let atom = parser.read_header(0).unwrap().unwrap();
        let parsed = parser.read_keys(atom).unwrap();
        let expected: Vec<String> = names.iter().map(|name| name.to_string()).collect();
        assert_eq!(parsed, expected);
    }

    fn data_box(value: &str) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(&1_u32.to_be_bytes());
        body.extend_from_slice(&0_u32.to_be_bytes());
        body.extend_from_slice(value.as_bytes());
        make_box(b"data", &body)
    }

    fn ilst_box(values: &[&str]) -> Vec<u8> {
        let mut body = Vec::new();
        for (index, value) in values.iter().enumerate() {
            let item_kind = (index as u32 + 1).to_be_bytes();
            let data = data_box(value);
            body.extend_from_slice(&typed_box(item_kind, &data));
        }
        make_box(b"ilst", &body)
    }

    fn hdlr_box() -> Vec<u8> {
        make_box(b"hdlr", &[0; 26])
    }

    fn apple_meta_box(quicktime_layout: bool) -> Vec<u8> {
        let names = [
            "com.apple.quicktime.creationdate",
            "com.apple.quicktime.location.ISO6709",
            "com.apple.quicktime.make",
            "com.apple.quicktime.model",
        ];
        let values = [
            "2026-06-09T18:08:04+08:00",
            "+31.2304+121.4737+20/",
            "Apple",
            "iPhone 17 Pro",
        ];
        let mut body = hdlr_box();
        body.extend_from_slice(&keys_box(&names));
        body.extend_from_slice(&ilst_box(&values));
        if quicktime_layout {
            make_box(b"meta", &body)
        } else {
            let mut full_box_body = vec![0, 0, 0, 0];
            full_box_body.extend_from_slice(&body);
            make_box(b"meta", &full_box_body)
        }
    }

    fn movie_with_meta(meta: Vec<u8>) -> Vec<u8> {
        let moov = make_box(b"moov", &meta);
        let mut movie = make_box(b"ftyp", b"isom");
        movie.extend_from_slice(&make_box(b"wide", &[]));
        movie.extend_from_slice(&extended_mdat(1024 * 1024));
        movie.extend_from_slice(&moov);
        movie
    }

    #[test]
    fn quicktime_meta_is_not_a_full_box_and_mdat_is_not_read() {
        struct CountingCursor {
            cursor: Cursor<Vec<u8>>,
            reads: usize,
        }
        impl Read for CountingCursor {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                let count = self.cursor.read(buffer)?;
                self.reads += count;
                Ok(count)
            }
        }
        impl Seek for CountingCursor {
            fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
                self.cursor.seek(position)
            }
        }

        let movie = movie_with_meta(apple_meta_box(true));
        let mut reader = CountingCursor {
            cursor: Cursor::new(movie),
            reads: 0,
        };
        let file_size = reader.cursor.get_ref().len() as u64;
        let mut parser = QuickTimeParser::new(&mut reader, file_size);
        let mut metadata = FileMetadata::default();
        parser.parse_movie(&mut metadata).unwrap();
        assert_eq!(
            metadata.datetime,
            Some("2026-06-09T18:08:04".parse().unwrap())
        );
        assert_eq!(metadata.datetime_source, DateTimeSource::Quicktime);
        assert_eq!(metadata.lat, Some(31.2304));
        assert_eq!(metadata.lon, Some(121.4737));
        assert_eq!(metadata.make.as_deref(), Some("Apple"));
        assert_eq!(metadata.model.as_deref(), Some("iPhone 17 Pro"));
        assert!(reader.reads < 1024, "read {} bytes", reader.reads);
    }

    #[test]
    fn iso_full_box_meta_is_accepted_as_fallback() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("iso.mp4");
        std::fs::write(&path, movie_with_meta(apple_meta_box(false))).unwrap();
        let metadata = read_metadata(&path).unwrap();
        assert_eq!(
            metadata.datetime,
            Some("2026-06-09T18:08:04".parse().unwrap())
        );
        assert_eq!(metadata.datetime_source, DateTimeSource::Quicktime);
        assert_eq!(metadata.lat, Some(31.2304));
        assert_eq!(metadata.lon, Some(121.4737));
    }

    fn movie_with_moov_children(children: &[Vec<u8>]) -> Vec<u8> {
        let mut moov_body = Vec::new();
        for child in children {
            moov_body.extend_from_slice(child);
        }
        let moov = make_box(b"moov", &moov_body);
        let mut movie = make_box(b"ftyp", b"isom");
        movie.extend_from_slice(&extended_mdat(1024 * 1024));
        movie.extend_from_slice(&moov);
        movie
    }

    fn mvhd_box(seconds: u32) -> Vec<u8> {
        let mut body = vec![0, 0, 0, 0];
        body.extend_from_slice(&seconds.to_be_bytes());
        body.extend_from_slice(&seconds.to_be_bytes());
        make_box(b"mvhd", &body)
    }

    fn mvhd_v1_box(seconds: u64) -> Vec<u8> {
        let mut body = vec![1, 0, 0, 0];
        body.extend_from_slice(&seconds.to_be_bytes());
        body.extend_from_slice(&seconds.to_be_bytes());
        make_box(b"mvhd", &body)
    }

    #[test]
    fn non_apple_mp4_uses_mvhd_utc_time() {
        let seconds = 3_863_844_484_u32;
        let expected = DateTime::parse_from_rfc3339("2026-06-09T10:08:04Z")
            .unwrap()
            .with_timezone(&Local)
            .naive_local();
        let dir = tempdir().unwrap();
        let path = dir.path().join("movie.mp4");
        std::fs::write(&path, movie_with_moov_children(&[mvhd_box(seconds)])).unwrap();
        let metadata = read_metadata(&path).unwrap();
        assert_eq!(metadata.datetime, Some(expected));
        assert_eq!(metadata.datetime_source, DateTimeSource::Quicktime);
    }

    #[test]
    fn non_apple_mp4_uses_mvhd_version_1_utc_time() {
        let seconds = 3_863_844_484_u64;
        let expected = DateTime::parse_from_rfc3339("2026-06-09T10:08:04Z")
            .unwrap()
            .with_timezone(&Local)
            .naive_local();
        let dir = tempdir().unwrap();
        let path = dir.path().join("movie-v1.mp4");
        std::fs::write(&path, movie_with_moov_children(&[mvhd_v1_box(seconds)])).unwrap();
        let metadata = read_metadata(&path).unwrap();
        assert_eq!(metadata.datetime, Some(expected));
        assert_eq!(metadata.datetime_source, DateTimeSource::Quicktime);
    }

    #[test]
    fn quicktime_day_overrides_mvhd_and_uses_local_time() {
        let expected = DateTime::parse_from_rfc3339("2026-06-09T10:08:04Z")
            .unwrap()
            .with_timezone(&Local)
            .naive_local();
        let day = typed_box([0xa9, b'd', b'a', b'y'], &data_box("2026-06-09T10:08:04Z"));
        let udta = make_box(b"udta", &day);
        let dir = tempdir().unwrap();
        let path = dir.path().join("quicktime.mov");
        std::fs::write(
            &path,
            movie_with_moov_children(&[mvhd_box(1_782_123_000), udta]),
        )
        .unwrap();
        let metadata = read_metadata(&path).unwrap();
        assert_eq!(metadata.datetime, Some(expected));
        assert_eq!(metadata.datetime_source, DateTimeSource::Quicktime);
    }

    #[test]
    fn iso6709_rejects_invalid_coordinates() {
        assert_eq!(parse_iso6709("+31.2+121.4+10/"), Some((31.2, 121.4)));
        assert_eq!(parse_iso6709("-31.2-121.4+10/"), Some((-31.2, -121.4)));
        assert_eq!(parse_iso6709("+91+121/"), None);
    }
}
