use anyhow::{anyhow, bail, Result};
use log::{debug, info, warn};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tempfile::{NamedTempFile, TempDir};
use url::Url;

use crate::args::{Args, Ontology, OutputFormat};
use crate::ext_tools::{create_dummy_docker_executable, ensure_docker_presence};
use crate::source::{CompressedFormat, Source};

// A format reported by a module, held in every ontology tataki can output.
#[derive(Debug, Default)]
pub struct FormatRef {
    edam_id: Option<String>,
    edam_label: Option<String>,
    bffo_id: Option<String>,
    bffo_label: Option<String>,
}

impl FormatRef {
    const fn id(&self, ontology: Ontology) -> Option<&String> {
        match ontology {
            Ontology::Edam => self.edam_id.as_ref(),
            Ontology::Bffo => self.bffo_id.as_ref(),
        }
    }

    const fn label(&self, ontology: Ontology) -> Option<&String> {
        match ontology {
            Ontology::Edam => self.edam_label.as_ref(),
            Ontology::Bffo => self.bffo_label.as_ref(),
        }
    }
}

// Struct to store the result of Parser invocation and ExtTools invocation.
#[derive(Debug)]
pub struct ModuleResult {
    input: String,
    is_ok: bool,
    format: FormatRef,
    error_message: Option<String>,
    decompressed: Option<FormatRef>,
}

impl From<&CompressedFormat> for ModuleResult {
    fn from(compressed_format: &CompressedFormat) -> Self {
        match compressed_format {
            // BGZF is left empty even though BFFO has a term for it. The parsers read
            // BGZF in place, so naming the container here would give the BFFO output a
            // different shape from the EDAM output for the very same input.
            CompressedFormat::Bgzf => Self::with_result(None, None),
            CompressedFormat::GZ => {
                let mut result = Self::with_result(
                    Some("GZIP format".to_string()),
                    Some("http://edamontology.org/format_3989".to_string()),
                );
                result.resolve_bffo(Some("gzip"));
                result
            }
            // bzip2 has no term in either ontology. Coining one here would put a value
            // that belongs to neither ontology in a column that names an ontology.
            CompressedFormat::BZ2 => Self::with_result(None, None),
            CompressedFormat::None => Self::with_result(None, None),
        }
    }
}

impl ModuleResult {
    pub const fn with_result(label: Option<String>, id: Option<String>) -> Self {
        Self {
            input: String::new(),
            is_ok: true,
            format: FormatRef {
                edam_id: id,
                edam_label: label,
                bffo_id: None,
                bffo_label: None,
            },
            error_message: None,
            decompressed: None,
        }
    }

    pub const fn label(&self) -> Option<&String> {
        self.format.edam_label.as_ref()
    }

    pub const fn id(&self) -> Option<&String> {
        self.format.edam_id.as_ref()
    }

    pub const fn error_message(&self) -> Option<&String> {
        self.error_message.as_ref()
    }

    pub const fn set_is_ok(&mut self, is_ok: bool) {
        self.is_ok = is_ok;
    }

    pub fn set_error_message(&mut self, error_message: String) {
        self.error_message = Some(error_message);
    }

    pub fn set_input(&mut self, input: String) {
        self.input = input;
    }

    /// Looks up the BFFO term for the format this module reported.
    ///
    /// - `tataki_key`: the built-in parser or compression format name, or `None` for a
    ///   CWL module, which the table identifies by its EDAM id rather than by a name
    pub fn resolve_bffo(&mut self, tataki_key: Option<&str>) {
        if let Some(bffo) =
            crate::bffo::BFFO_MAP.resolve(tataki_key, self.format.edam_id.as_deref())
        {
            self.format.bffo_id = Some(bffo.id.clone());
            self.format.bffo_label = Some(bffo.label.clone());
        }
    }

    pub fn set_bffo(&mut self, id: Option<String>, label: Option<String>) {
        self.format.bffo_id = id;
        self.format.bffo_label = label;
    }

    // Both ontologies move together, so the whole format is swapped rather than each
    // id and label in turn, which would silently leave a new ontology behind.
    fn wrap_with_compressed_format(&mut self, compressed_format: Self) {
        let decompressed = std::mem::replace(&mut self.format, compressed_format.format);
        self.decompressed = Some(decompressed);
    }

    pub fn create_module_results_string(
        module_results: &[Self],
        format: OutputFormat,
        ontology: Ontology,
    ) -> Result<String> {
        match format {
            OutputFormat::Tsv => Self::separated_values_string(module_results, ontology, b'\t'),
            OutputFormat::Csv => Self::separated_values_string(module_results, ontology, b','),
            OutputFormat::Yaml => Ok(serde_yaml::to_string(&Self::output_entries(
                module_results,
                ontology,
            ))?),
            OutputFormat::Json => Ok(serde_json::to_string(&Self::output_entries(
                module_results,
                ontology,
            ))?),
        }
    }

    fn separated_values_string(
        module_results: &[Self],
        ontology: Ontology,
        delimiter: u8,
    ) -> Result<String> {
        let mut data = Vec::new();
        {
            let mut writer = csv::WriterBuilder::new()
                .delimiter(delimiter)
                .from_writer(&mut data);

            writer.write_record(result_columns(ontology))?;

            for module_result in module_results {
                let decompressed = module_result.decompressed.as_ref();
                writer.serialize((
                    &module_result.input,
                    module_result.format.id(ontology),
                    module_result.format.label(ontology),
                    decompressed.and_then(|format| format.id(ontology)),
                    decompressed.and_then(|format| format.label(ontology)),
                ))?;
            }
        }

        let data_str = String::from_utf8_lossy(&data);
        Ok(data_str.into_owned())
    }

    fn output_entries(
        module_results: &[Self],
        ontology: Ontology,
    ) -> HashMap<&str, OutputEntry<'_>> {
        module_results
            .iter()
            .map(|module_result| {
                let decompressed = module_result.decompressed.as_ref();
                (
                    module_result.input.as_str(),
                    OutputEntry {
                        id: module_result.format.id(ontology),
                        label: module_result.format.label(ontology),
                        decompressed: OutputTerm {
                            id: decompressed.and_then(|format| format.id(ontology)),
                            label: decompressed.and_then(|format| format.label(ontology)),
                        },
                    },
                )
            })
            .collect()
    }
}

// The JSON and YAML output share this shape. Building a value map per output format
// instead would let the two formats drift apart from each other.
#[derive(Serialize)]
struct OutputEntry<'a> {
    id: Option<&'a String>,
    label: Option<&'a String>,
    decompressed: OutputTerm<'a>,
}

#[derive(Serialize)]
struct OutputTerm<'a> {
    id: Option<&'a String>,
    label: Option<&'a String>,
}

const fn result_columns(ontology: Ontology) -> [&'static str; 5] {
    match ontology {
        Ontology::Edam => [
            "File Path",
            "Edam ID",
            "Label",
            "Decompressed ID",
            "Decompressed Label",
        ],
        Ontology::Bffo => [
            "File Path",
            "BFFO ID",
            "BFFO Label",
            "Decompressed ID",
            "Decompressed Label",
        ],
    }
}

// Struct to deserialize the contents of the conf file.
#[derive(Debug, Serialize, Deserialize)]
pub struct Config {
    order: Vec<String>,
}

pub struct InvokeOptions {
    /// Read full content of the input or not
    pub tidy: bool,
    /// Skip decompression of the input or not
    pub no_decompress: bool,
    /// Number of records to read
    pub num_records: usize,
}

impl InvokeOptions {
    /// Whether a parser that has already read `read_so_far` records should stop reading.
    pub const fn read_limit_reached(&self, read_so_far: usize) -> bool {
        !self.tidy && read_so_far >= self.num_records
    }
}

impl From<&Args> for InvokeOptions {
    fn from(args: &Args) -> Self {
        Self {
            tidy: args.tidy,
            no_decompress: args.no_decompress,
            num_records: args.num_records,
        }
    }
}

pub fn run(config: Config, args: Args) -> Result<()> {
    crate::logger::init_logger(args.verbose, args.quiet);
    info!("tataki started");
    debug!("Args: {:?}", args);
    debug!("Output format: {:?}", args.get_output_format());

    let invoke_options = InvokeOptions::from(&args);

    let cwl_module_exists = cwl_module_exists(&config)?;

    check_run_condition_cwl_module(&args.input, cwl_module_exists, &invoke_options)?;

    let temp_dir = crate::fetch::create_temporary_dir(&args.cache_dir)?;
    info!("Created temporary directory: {}", temp_dir.path().display());

    let mut module_results: Vec<ModuleResult> = Vec::new();

    // insert "empty" module at the beginning of the module order, so that the empty module is always invoked first.
    let mut config = config;
    config.order.insert(0, "empty".to_string());

    for input in &args.input {
        let mut input = input.clone();
        info!("Processing input: {}", input);

        // Check if the input is stdin or path. If path, download the file if it is a url.
        let (target_source, compressed_format) = match input.parse::<Source>()? {
            Source::FilePath(p) => {
                // Prepare input file path from url or local file path.
                // Download the file and store it in the specified cache directory if input is url.
                let target_file_path = match Url::parse(&p.to_string_lossy()).ok() {
                    Some(url) => {
                        info!("Downloading from {}", url);
                        let path = crate::fetch::download_from_url(&url, &temp_dir)?;
                        info!("Downloaded to {}", path.display());
                        path
                    }
                    None => {
                        let path = PathBuf::from(&input);
                        if !path.exists() {
                            bail!("The specified target file does not exist. Please check the path. : {}" ,path.display()
                            );
                        }
                        path
                    }
                };

                let (source, compressed_format) =
                    Source::decompress_into_tempfile_from_filepath_if_needed(
                        &target_file_path,
                        &invoke_options,
                        &temp_dir,
                        cwl_module_exists,
                    )?;

                match source {
                    Some(source) => (source, compressed_format),
                    None => (Source::FilePath(target_file_path), compressed_format),
                }
            }
            Source::Stdin => {
                info!("Reading from STDIN...");
                input = "STDIN".to_string();
                Source::convert_into_tempfile_from_stdin(&invoke_options, &temp_dir)?
            }
            Source::TempFile(_) => unreachable!(),
            Source::Memory(_) => unreachable!(),
        };

        let mut module_result = run_modules(
            target_source,
            &config,
            cwl_module_exists,
            &temp_dir,
            &invoke_options,
        )?;

        let compressed_format_result = ModuleResult::from(&compressed_format);
        match compressed_format {
            CompressedFormat::None => {}
            CompressedFormat::Bgzf => {}
            _ => {
                module_result.wrap_with_compressed_format(compressed_format_result);
            }
        }

        module_result.set_input(input.clone());
        module_results.push(module_result);
    }

    if args.cache_dir.is_some() {
        info!("Keeping temporary directory: {}", temp_dir.keep().display());
    } else {
        info!(
            "Deleting temporary directory: {}",
            temp_dir.path().display()
        );
        temp_dir.close()?;
    }

    let result_str = ModuleResult::create_module_results_string(
        &module_results,
        args.get_output_format(),
        args.get_ontology(),
    )?;

    if let Some(output_path) = args.output {
        info!("Writing the result to {}", output_path.display());
        std::fs::write(output_path, result_str)?;
    } else {
        println!("{}", result_str);
    }

    Ok(())
}

fn run_modules(
    target_source: Source,
    config: &Config,
    cwl_module_exists: bool,
    temp_dir: &TempDir,
    invoke_options: &InvokeOptions,
) -> Result<ModuleResult> {
    let cwl_input_file_path: Option<NamedTempFile> = if cwl_module_exists {
        let &target_file_path = &target_source.as_path().unwrap();
        Some(crate::ext_tools::make_cwl_input_file(
            target_file_path.to_path_buf(),
            temp_dir,
        )?)
    } else {
        None
    };

    // create a dummy Docker executable just for cwl-inspecter to work properly in Docker container only if there are one or more CWL module in the config file
    let dummy_docker_path = if cwl_module_exists {
        Some(create_dummy_docker_executable(temp_dir)?)
    } else {
        None
    };

    let module_result = config
        .order
        .iter()
        .find_map(|module| {
            let module_path = Path::new(&module);
            let module_extension = module_path
                .extension()
                .and_then(std::ffi::OsStr::to_str)
                .unwrap_or("");

            let result = match module_extension {
                "" => crate::parser::invoke(module, &target_source, invoke_options),
                "cwl" => {
                    // CWL module invocation is skipped if the input is not a file path or URL.
                    let target_file_path = target_source.as_path().unwrap();
                    crate::ext_tools::invoke(
                        module_path,
                        target_file_path,
                        cwl_input_file_path.as_ref().unwrap(),
                        dummy_docker_path.as_ref().unwrap(),
                        invoke_options,)
                },
                _ => Err(anyhow!(
                    "An unsupported file extension '.{}' was specified for the module value in the conf file. Only .cwl is supported for external extension mode.",
                    module_extension
                )),
            };

            match result {
                Ok(module_result) => {
                    if module_result.is_ok {
                        info!("Detected!! {}", module);
                        Some(module_result)
                    } else {
                        debug!(
                            "Module \"{}\" failed. Reason:\n{}",
                            module,
                            module_result.error_message.unwrap_or_else(|| "".to_string())
                        );
                        None
                    }
                },
                Err(e) => {
                    // TODO fix an issue that a error here is absorbed by the find_map function.
                    warn!("An error occurred while trying to invoke the \'{}\' module. Reason:\n{}", module, e);
                    None
                },
            }
        })
        .unwrap_or_else(|| {ModuleResult::with_result(None, None)});

    Ok(module_result)
}

pub fn dry_run(config: Config) -> Result<()> {
    let yaml = serde_yaml::to_string(&config)?;
    println!("{}", yaml);

    Ok(())
}

fn cwl_module_exists(config: &Config) -> Result<bool> {
    for module in &config.order {
        let module_path = Path::new(&module);
        let module_extension = module_path
            .extension()
            .and_then(std::ffi::OsStr::to_str)
            .unwrap_or("");

        if module_extension == "cwl" {
            return Ok(true);
        }
    }
    Ok(false)
}

fn check_run_condition_cwl_module(
    inputs: &[String],
    cwl_module_exists: bool,
    invoke_options: &InvokeOptions,
) -> Result<()> {
    let stdin_exists = inputs.iter().any(|input| input == "-");

    /*
    cwl
    - filepath
        - plain, --no-decompress
            - ok
        - compressed
            - tidy needed
    - stdin
        - tidy needed
     */

    if cwl_module_exists {
        if stdin_exists && !invoke_options.tidy {
            bail!(
                "The `--tidy` option is required when reading from STDIN and invoking CWL modules."
            );
        }

        let docker_path = ensure_docker_presence()?;
        debug!(
            "The path of the docker command in your environment: {:?}.",
            docker_path
        );
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(tidy: bool, num_records: usize) -> InvokeOptions {
        InvokeOptions {
            tidy,
            no_decompress: false,
            num_records,
        }
    }

    #[test]
    fn read_limit_is_reached_once_num_records_have_been_read() {
        let options = options(false, 3);

        assert!(!options.read_limit_reached(2));
        assert!(options.read_limit_reached(3));
    }

    #[test]
    fn read_limit_is_never_reached_when_tidy() {
        let options = options(true, 3);

        assert!(!options.read_limit_reached(3));
        assert!(!options.read_limit_reached(usize::MAX));
    }
}
