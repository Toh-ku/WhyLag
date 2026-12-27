//! Streaming `Zstd`-compressed JSON Lines codec for `.whylag.jsonl.zst` archives.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;

use crate::error::SchemaError;
use crate::sanitize::validate_record;
use crate::trace::{TraceArchive, TraceHeader, TraceRecord};

/// Default `Zstd` compression level balancing speed and archive size.
pub const DEFAULT_ZSTD_LEVEL: i32 = 3;

/// Streaming writer for `.whylag.jsonl.zst` trace archives.
///
/// Enforces schema invariants on write:
/// - The first record must be [`TraceRecord::Header`].
/// - Subsequent headers are rejected with [`SchemaError::DuplicateHeader`].
/// - Every record passes [`validate_record`] before serialization.
pub struct TraceWriter<W: Write> {
    encoder: zstd::stream::write::Encoder<'static, W>,
    header_written: bool,
}

impl<W: Write> TraceWriter<W> {
    /// Creates a new [`TraceWriter`] with [`DEFAULT_ZSTD_LEVEL`].
    ///
    /// # Errors
    ///
    /// Returns [`SchemaError::Io`] if the `Zstd` encoder fails to initialize.
    pub fn new(writer: W) -> Result<Self, SchemaError> {
        Self::with_compression_level(writer, DEFAULT_ZSTD_LEVEL)
    }

    /// Creates a new [`TraceWriter`] with an explicit `Zstd` compression level.
    ///
    /// # Errors
    ///
    /// Returns [`SchemaError::Io`] if the `Zstd` encoder fails to initialize.
    pub fn with_compression_level(writer: W, level: i32) -> Result<Self, SchemaError> {
        let encoder = zstd::stream::write::Encoder::new(writer, level)?;
        Ok(Self {
            encoder,
            header_written: false,
        })
    }

    /// Validates and writes a single [`TraceRecord`] as one JSON line.
    ///
    /// # Errors
    ///
    /// Returns [`SchemaError::MissingHeader`], [`SchemaError::DuplicateHeader`],
    /// validation errors, JSON errors, or I/O errors.
    pub fn write_record(&mut self, record: &TraceRecord) -> Result<(), SchemaError> {
        match (self.header_written, record) {
            (false, TraceRecord::Header(_)) => {
                validate_record(record)?;
                self.header_written = true;
            }
            (false, _) => return Err(SchemaError::MissingHeader),
            (true, TraceRecord::Header(_)) => return Err(SchemaError::DuplicateHeader),
            (true, _) => validate_record(record)?,
        }

        serde_json::to_writer(&mut self.encoder, record)?;
        self.encoder.write_all(b"\n")?;
        Ok(())
    }

    /// Writes a full [`TraceArchive`] to the stream.
    ///
    /// # Errors
    ///
    /// Returns a [`SchemaError`] if validation, serialization, or I/O fails.
    pub fn write_archive(&mut self, archive: &TraceArchive) -> Result<(), SchemaError> {
        self.write_record(&TraceRecord::Header(archive.header.clone()))?;
        for frame in &archive.frames {
            self.write_record(&TraceRecord::Frame(frame.clone()))?;
        }
        for sample in &archive.telemetry {
            self.write_record(&TraceRecord::Telemetry(sample.clone()))?;
        }
        for marker in &archive.markers {
            self.write_record(&TraceRecord::SessionMarker(marker.clone()))?;
        }
        Ok(())
    }

    /// Flushes and finalizes the `Zstd` stream, returning the inner writer.
    ///
    /// # Errors
    ///
    /// Returns [`SchemaError::MissingHeader`] if no header was ever written, or [`SchemaError::Io`]
    /// if flushing the compressor fails.
    pub fn finish(self) -> Result<W, SchemaError> {
        if !self.header_written {
            return Err(SchemaError::MissingHeader);
        }
        let writer = self.encoder.finish()?;
        Ok(writer)
    }
}

/// Streaming reader for `.whylag.jsonl.zst` trace archives.
pub struct TraceReader<R: Read> {
    reader: BufReader<zstd::stream::read::Decoder<'static, BufReader<R>>>,
    header: TraceHeader,
    line_buf: String,
}

impl<R: Read> TraceReader<R> {
    /// Opens a `Zstd` JSONL stream and eagerly parses and validates the mandatory leading header.
    ///
    /// # Errors
    ///
    /// Returns [`SchemaError::EmptyArchive`], [`SchemaError::MissingHeader`],
    /// [`SchemaError::UnsupportedVersion`], [`SchemaError::Json`], or [`SchemaError::Io`].
    pub fn new(reader: R) -> Result<Self, SchemaError> {
        let decoder = zstd::stream::read::Decoder::new(reader)?;
        let mut buf_reader = BufReader::new(decoder);
        let mut line_buf = String::new();

        let first_record = loop {
            line_buf.clear();
            let bytes = buf_reader.read_line(&mut line_buf)?;
            if bytes == 0 {
                return Err(SchemaError::EmptyArchive);
            }
            let trimmed = line_buf.trim();
            if trimmed.is_empty() {
                continue;
            }
            break serde_json::from_str::<TraceRecord>(trimmed)?;
        };

        validate_record(&first_record)?;
        let TraceRecord::Header(header) = first_record else {
            return Err(SchemaError::MissingHeader);
        };

        Ok(Self {
            reader: buf_reader,
            header,
            line_buf,
        })
    }

    /// Returns the validated [`TraceHeader`] parsed from the first record.
    #[must_use]
    pub const fn header(&self) -> &TraceHeader {
        &self.header
    }

    /// Reads and validates the next non-header [`TraceRecord`], returning `Ok(None)` at EOF.
    ///
    /// # Errors
    ///
    /// Returns [`SchemaError::DuplicateHeader`], validation errors, [`SchemaError::Json`], or
    /// [`SchemaError::Io`].
    pub fn next_record(&mut self) -> Result<Option<TraceRecord>, SchemaError> {
        loop {
            self.line_buf.clear();
            let bytes = self.reader.read_line(&mut self.line_buf)?;
            if bytes == 0 {
                return Ok(None);
            }
            let trimmed = self.line_buf.trim();
            if trimmed.is_empty() {
                continue;
            }
            let record: TraceRecord = serde_json::from_str(trimmed)?;
            if matches!(record, TraceRecord::Header(_)) {
                return Err(SchemaError::DuplicateHeader);
            }
            validate_record(&record)?;
            return Ok(Some(record));
        }
    }

    /// Consumes the reader and materializes all remaining records into a [`TraceArchive`].
    ///
    /// # Errors
    ///
    /// Returns any [`SchemaError`] encountered while streaming records.
    pub fn read_archive(mut self) -> Result<TraceArchive, SchemaError> {
        let mut frames = Vec::new();
        let mut telemetry = Vec::new();
        let mut markers = Vec::new();

        while let Some(record) = self.next_record()? {
            match record {
                TraceRecord::Header(_) => return Err(SchemaError::DuplicateHeader),
                TraceRecord::Frame(frame) => frames.push(frame),
                TraceRecord::Telemetry(sample) => telemetry.push(sample),
                TraceRecord::SessionMarker(marker) => markers.push(marker),
            }
        }

        Ok(TraceArchive {
            header: self.header,
            frames,
            telemetry,
            markers,
        })
    }
}

/// Encodes a [`TraceArchive`] into an in-memory `.whylag.jsonl.zst` byte vector.
///
/// # Errors
///
/// Returns a [`SchemaError`] if validation, serialization, or compression fails.
pub fn write_archive_to_vec(archive: &TraceArchive) -> Result<Vec<u8>, SchemaError> {
    let mut writer = TraceWriter::new(Vec::new())?;
    writer.write_archive(archive)?;
    writer.finish()
}

/// Decodes a [`TraceArchive`] from an in-memory `.whylag.jsonl.zst` byte slice.
///
/// # Errors
///
/// Returns a [`SchemaError`] if decompression, JSON decoding, or validation fails.
pub fn read_archive_from_slice(bytes: &[u8]) -> Result<TraceArchive, SchemaError> {
    let reader = TraceReader::new(bytes)?;
    reader.read_archive()
}

/// Writes a [`TraceArchive`] directly to a `.whylag.jsonl.zst` file on disk.
///
/// # Errors
///
/// Returns a [`SchemaError`] if file creation, validation, or compression fails.
pub fn write_archive_to_path(
    path: impl AsRef<Path>,
    archive: &TraceArchive,
) -> Result<(), SchemaError> {
    let file = File::create(path)?;
    let mut writer = TraceWriter::new(file)?;
    writer.write_archive(archive)?;
    let mut file = writer.finish()?;
    file.flush()?;
    Ok(())
}

/// Reads a [`TraceArchive`] directly from a `.whylag.jsonl.zst` file on disk.
///
/// # Errors
///
/// Returns a [`SchemaError`] if opening the file, decompression, or validation fails.
pub fn read_archive_from_path(path: impl AsRef<Path>) -> Result<TraceArchive, SchemaError> {
    let file = File::open(path)?;
    let reader = TraceReader::new(file)?;
    reader.read_archive()
}
