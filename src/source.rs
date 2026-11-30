use anyhow::{bail, Result};
use bzip2::read::BzDecoder;
use flate2::read::GzDecoder;
use log::{debug, warn};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::AtomicBool;
use tempfile::{NamedTempFile, TempDir};

use crate::buffered_read_seek::OnetimeRewindableReader;
use crate::module::InvokeOptions;

static STDIN_IS_USED: AtomicBool = AtomicBool::new(false);

#[derive(Debug)]
pub enum Source {
    FilePath(PathBuf),
    TempFile(NamedTempFile),
    Stdin,
    #[allow(dead_code)]
    Memory(Vec<u8>),
}

impl FromStr for Source {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "-" => {
                if STDIN_IS_USED.load(std::sync::atomic::Ordering::Relaxed) {
                    bail!("Only one stdin source is allowed");
                }
                STDIN_IS_USED.store(true, std::sync::atomic::Ordering::Relaxed);
                Ok(Self::Stdin)
            }
            _ => Ok(Self::FilePath(PathBuf::from(s))),
        }
    }
}

impl std::fmt::Display for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::FilePath(p) => p.display().fmt(f),
            Self::TempFile(t) => t.path().display().fmt(f),
            Self::Stdin => write!(f, "STDIN"),
            Self::Memory(_) => write!(f, "MEMORY"), // non expected case
        }
    }
}

impl Source {
    pub fn as_path(&self) -> Option<&Path> {
        match self {
            Self::FilePath(p) => Some(p),
            Self::TempFile(t) => {
                let path = t.path();
                Some(path)
            }
            _ => None,
        }
    }

    /*
    pub fn as_memory(&self) -> Option<&Vec<u8>> {
        match self {
            Self::Memory(m) => Some(m),
            _ => None,
        }
    }
    */

    // if the input is compressed and no_decompress is false, decompress the input, save it into tempfile and return Source::FilePath(tempfile path)
    // if the input is either not compressed or no_decompress is true, return None
    pub fn decompress_into_tempfile_from_filepath_if_needed(
        input_path: &Path,
        options: &InvokeOptions,
        temp_dir: &TempDir,
        cwl_modules_exists: bool,
    ) -> Result<(Option<Self>, CompressedFormat)> {
        let mut file = File::open(input_path)?;

        let mut buffer = [0; 100];
        let bytes_read = file.read(&mut buffer)?;
        file.rewind()?;

        let compressed_format = infer_compressed_format(&buffer[..bytes_read]);

        if !compressed_format.needs_decompression() || options.no_decompress {
            return Ok((None, compressed_format));
        }

        if cwl_modules_exists && !options.tidy {
            bail!("The `--tidy` options is required when using CWL modules with compressed input files. If you want to treat the input file as is and not decompress it, please use the `--no-decompress` option.");
        }
        let mut reader = decompressing_reader(&compressed_format, file);
        let decompressed_tempfile =
            Self::read_numrecords_save_into_tempfile(&mut reader, options, temp_dir, false)?;

        Ok((Some(decompressed_tempfile), compressed_format))
    }

    // if the input from stdin is compressed and no_decompress is false, decompress the input, save it into tempfile and return Source::FilePath(tempfile path)
    // if the input from stdin is either not compressed or no_decompress is true, save it into tempfile and return Source::FilePath(tempfile path)
    #[allow(clippy::significant_drop_tightening)]
    pub fn convert_into_tempfile_from_stdin(
        options: &InvokeOptions,
        temp_dir: &TempDir,
    ) -> Result<(Self, CompressedFormat)> {
        let stdin = std::io::stdin();
        let handle = stdin.lock();

        let mut onetime_reader = OnetimeRewindableReader::new(handle);

        let mut buffer = [0; 100];
        let bytes_read = onetime_reader.read(&mut buffer)?;
        onetime_reader.rewind()?;

        let compressed_format = infer_compressed_format(&buffer[..bytes_read]);

        let is_binary = options.no_decompress || compressed_format == CompressedFormat::Bgzf;
        let mut reader: Box<dyn Read> = if options.no_decompress {
            Box::new(onetime_reader)
        } else {
            decompressing_reader(&compressed_format, onetime_reader)
        };

        let tempfile_from_stdin =
            Self::read_numrecords_save_into_tempfile(&mut reader, options, temp_dir, is_binary)?;

        Ok((tempfile_from_stdin, compressed_format))
    }

    fn read_numrecords_save_into_tempfile<R: Read>(
        reader: &mut R,
        options: &InvokeOptions,
        temp_dir: &TempDir,
        is_binary: bool,
    ) -> Result<Self> {
        // create a writer for tempfile
        let mut tempfile = NamedTempFile::new_in(temp_dir)?;

        // if the input is binary, such as BGZF, read (100 * num_records) bytes and save it into tempfile
        if is_binary {
            let total_bytes_copied: u64 = if options.tidy {
                std::io::copy(reader, &mut tempfile)?
            } else {
                let bytes_to_copy = 100 * options.num_records;
                let mut limited_src = reader.take(bytes_to_copy as u64);
                std::io::copy(&mut limited_src, &mut tempfile)?
            };
            debug!("Bytes read from STDIN: {}", total_bytes_copied);
        }
        // if not in binary, read the first 4 * num_records lines (plus header) and save it into tempfile
        else {
            let mut bufreader = BufReader::new(reader);

            let mut line_buffer = String::new();
            let mut count = 0;
            let mut header_count = 0;
            let numlines_to_read = 4 * options.num_records;
            let max_header_lines = 20;
            while options.tidy || count < numlines_to_read {
                line_buffer.clear();

                let bytes_read = bufreader.read_line(&mut line_buffer)?;
                if bytes_read == 0 {
                    break;
                }

                // if the line read is presumably a comment line, do not count it as a read line until the count reaches the max_header_lines
                if (line_buffer.starts_with('#') || line_buffer.starts_with('@'))
                    && header_count < max_header_lines
                {
                    header_count += 1;
                } else {
                    count += 1
                }

                // write line into tempfile
                tempfile.write_all(line_buffer.as_bytes())?;
            }
        }

        Ok(Self::TempFile(tempfile))
    }
}

fn infer_compressed_format(header: &[u8]) -> CompressedFormat {
    let Some(inferred_type) = infer::get(header) else {
        debug!("Compressed format of the input is not inferrable, or the input is not compressed. Parsing the input as is.");
        return CompressedFormat::None;
    };

    let extension = inferred_type.extension();
    match classify_inferred_extension(extension) {
        InferredKind::Gzip => {
            if is_gzfile_in_bgzf(header) {
                debug!("Provided input is in BGZF format");
                CompressedFormat::Bgzf
            } else {
                debug!("Provided input is in GZ format");
                CompressedFormat::GZ
            }
        }
        InferredKind::Bzip2 => {
            debug!("Provided input is in BZ2 format");
            CompressedFormat::BZ2
        }
        InferredKind::UnsupportedCompression => {
            warn!("Provided input is compressed in {extension}, which this tool does not decompress. Parsing the input as is.");
            CompressedFormat::None
        }
        InferredKind::NotCompressed => {
            debug!("Provided input is inferred as {extension}, which is not a compression format. Parsing the input as is.");
            CompressedFormat::None
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum InferredKind {
    Gzip,
    Bzip2,
    UnsupportedCompression,
    NotCompressed,
}

// The list holds the formats someone would plausibly use to compress a single input file.
// infer's Archive group cannot stand in for it: it also holds pdf, rtf, sqlite and DICOM,
// which tataki reads or passes through as they are, and package or bundle formats such as
// tar, cpio, ar, cab, deb and rpm, which are not how an input file arrives compressed.
fn classify_inferred_extension(extension: &str) -> InferredKind {
    match extension {
        "gz" => InferredKind::Gzip,
        "bz2" => InferredKind::Bzip2,
        "xz" | "zst" | "lz4" | "lz" | "bz3" | "zip" | "7z" | "rar" | "Z" => {
            InferredKind::UnsupportedCompression
        }
        _ => InferredKind::NotCompressed,
    }
}

fn decompressing_reader<'a, R: Read + 'a>(
    format: &CompressedFormat,
    reader: R,
) -> Box<dyn Read + 'a> {
    match format {
        CompressedFormat::GZ => Box::new(GzDecoder::new(reader)),
        CompressedFormat::BZ2 => Box::new(BzDecoder::new(reader)),
        // BGZF stays compressed because the parsers read it in place. FIXME: that holds for
        // file input only; BGZF from STDIN is detected as nothing (integration test 23), and
        // the cause is not yet known.
        CompressedFormat::Bgzf | CompressedFormat::None => Box::new(reader),
    }
}

const fn is_gzfile_in_bgzf(header_buffer: &[u8]) -> bool {
    if header_buffer.len() < 15 {
        return false;
    }

    // GZ Flag = 4, means that there is an extra field
    let flag = header_buffer[3] == 0x04;

    // SI1 field of the extra field is 66
    let si1 = header_buffer[12] == 0x42;

    // SI2 field of the extra field is 67
    let si2 = header_buffer[13] == 0x43;

    // subfield length in the extra field is 2
    let slen = header_buffer[14] == 0x02;

    flag && si1 && si2 && slen
}

#[derive(Debug, PartialEq, Eq)]
pub enum CompressedFormat {
    Bgzf,
    GZ,
    BZ2,
    None,
}

impl CompressedFormat {
    const fn needs_decompression(&self) -> bool {
        matches!(self, Self::GZ | Self::BZ2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn infers_no_compression_for_plain_text() {
        let format = infer_compressed_format(b">seq1\nACGT\n");

        assert_eq!(format, CompressedFormat::None);
    }

    #[test]
    fn infers_gz_for_a_plain_gzip_stream() {
        let format = infer_compressed_format(include_bytes!("../tests/inputs/toy.fa.gz"));

        assert_eq!(format, CompressedFormat::GZ);
    }

    #[test]
    fn infers_bgzf_for_a_gzip_stream_with_the_bc_subfield() {
        let format = infer_compressed_format(include_bytes!("../tests/inputs/toy.vcf.gz"));

        assert_eq!(format, CompressedFormat::Bgzf);
    }

    #[test]
    fn infers_bz2_for_a_bzip2_stream() {
        let format = infer_compressed_format(include_bytes!("../tests/inputs/toy.sam.bz2"));

        assert_eq!(format, CompressedFormat::BZ2);
    }

    #[test]
    fn infers_no_compression_for_a_recognized_format_tataki_does_not_decompress() {
        let format = infer_compressed_format(include_bytes!("../tests/inputs/toy.png"));

        assert_eq!(format, CompressedFormat::None);
    }

    #[test]
    fn classifies_gz_and_bz2_as_the_formats_tataki_decompresses() {
        assert_eq!(classify_inferred_extension("gz"), InferredKind::Gzip);
        assert_eq!(classify_inferred_extension("bz2"), InferredKind::Bzip2);
    }

    #[test]
    fn classifies_compression_formats_tataki_does_not_decompress_as_unsupported() {
        for extension in ["xz", "zst", "lz4", "lz", "bz3", "zip", "7z", "rar", "Z"] {
            assert_eq!(
                classify_inferred_extension(extension),
                InferredKind::UnsupportedCompression,
                "extension: {extension}"
            );
        }
    }

    #[test]
    fn classifies_formats_that_are_not_compression_as_not_compressed() {
        // pdf and sqlite are in infer's Archive group, and tar only bundles files.
        for extension in ["png", "pdf", "xml", "html", "sqlite", "tar"] {
            assert_eq!(
                classify_inferred_extension(extension),
                InferredKind::NotCompressed,
                "extension: {extension}"
            );
        }
    }

    #[test]
    fn classifies_what_infer_reports_for_each_unsupported_compression_as_unsupported() {
        let headers: [(&[u8], &str); 9] = [
            (&[0xfd, 0x37, 0x7a, 0x58, 0x5a, 0x00], "xz"),
            (&[0x28, 0xb5, 0x2f, 0xfd], "zst"),
            (&[0x04, 0x22, 0x4d, 0x18], "lz4"),
            (&[0x4c, 0x5a, 0x49, 0x50], "lz"),
            (b"BZ3v1", "bz3"),
            (&[0x50, 0x4b, 0x03, 0x04], "zip"),
            (&[0x37, 0x7a, 0xbc, 0xaf, 0x27, 0x1c], "7z"),
            (&[0x52, 0x61, 0x72, 0x21, 0x1a, 0x07, 0x00], "rar"),
            (&[0x1f, 0x9d], "Z"),
        ];

        for (header, expected_extension) in headers {
            let extension = infer::get(header)
                .unwrap_or_else(|| {
                    panic!("infer did not recognize the {expected_extension} header")
                })
                .extension();

            assert_eq!(extension, expected_extension);
            assert_eq!(
                classify_inferred_extension(extension),
                InferredKind::UnsupportedCompression,
                "extension: {extension}"
            );
        }
    }

    #[test]
    fn infers_gz_for_a_gzip_header_too_short_to_hold_the_bc_subfield() {
        let format = infer_compressed_format(&[0x1f, 0x8b, 0x08, 0x04, 0x00]);

        assert_eq!(format, CompressedFormat::GZ);
    }
}
