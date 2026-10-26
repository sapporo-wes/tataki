use anyhow::{anyhow, bail, Context, Result};
use log::{debug, info};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use tempfile::{Builder, NamedTempFile, TempDir};

use crate::edam;
use crate::module::{InvokeOptions, ModuleResult};

const CWL_INSPECTOR_DOCKER_IMAGE: &str = "ghcr.io/tom-tan/cwl-inspector:v0.1.1";
const LABEL_KEY: &str = "label";
const EDAM_ID_KEY: &str = "edam_id";
const BFFO_LABEL_KEY: &str = "bffo_label";
const BFFO_ID_KEY: &str = "bffo_id";

pub fn invoke(
    cwl_file_path: &Path,
    target_file_path: &Path,
    cwl_input_file_path: &NamedTempFile,
    dummy_docker_path: &NamedTempFile,
    _options: &InvokeOptions,
) -> Result<ModuleResult> {
    info!("Invoking ext_tools {}", cwl_file_path.display());

    let target_file_path = target_file_path.canonicalize().with_context(|| {
        format!(
            "Something went wrong. Target file '{}' does not exist. Please try again.",
            target_file_path.display()
        )
    })?;
    let cwl_file_path = cwl_file_path
        .canonicalize()
        .with_context(|| format!("The specified path of CWL document '{}' does not exist. Please check the path for typos and try again.", cwl_file_path.display()))?;

    let cwl_fields = get_fields_from_cwl_file(&cwl_file_path)?;
    let cwl_edam_info = extract_edam_info_from_fields(&cwl_fields)?;
    validate_id_and_label(&cwl_edam_info, &cwl_file_path)?;

    let inspector_process = std::process::Command::new("docker")
        .args([
            "run",
            "--rm",
            "-i",
            "-v",
            &format!("{}:/usr/bin/docker:ro", dummy_docker_path.path().display()),
            "-v",
            &format!(
                "{}:/workdir/input_file.yaml:ro",
                cwl_input_file_path.path().to_str().unwrap()
            ),
            "-v",
            &format!("{}:/workdir/module.cwl", cwl_file_path.to_str().unwrap()),
            "--workdir=/workdir",
            CWL_INSPECTOR_DOCKER_IMAGE,
            "./module.cwl",
            "commandline",
            "-i",
            "./input_file.yaml",
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()?;

    let tmp_cwl_docker_command = if inspector_process.status.success() {
        String::from_utf8(inspector_process.stdout)?
    } else {
        let stderr = String::from_utf8_lossy(&inspector_process.stderr);
        bail!("Failed to run 'cwl-inspector' image:\n{}", stderr);
    };

    // split the docker command into a vector of strings.
    let tmp_cwl_docker_command_split = shlex::split(&tmp_cwl_docker_command)
        .ok_or_else(|| anyhow!("Failed to create a docker command from the CWL file."))?;

    let mut parts_iter = tmp_cwl_docker_command_split.into_iter();
    let cwl_docker_command_name = parts_iter.next().unwrap();
    let (mut cwl_docker_args_before_v, cwl_docker_args_after_v) =
        split_at_volume_options(parts_iter.collect());

    // add mount option for the input file to the docker command.
    let target_file_name = target_file_path.file_name().ok_or_else(|| {
        anyhow!(
            "Failed to get the file name from {}",
            target_file_path.display()
        )
    })?;
    let input_mount_str = format!(
        "{}:/var/lib/cwl/inputs/{}:ro",
        target_file_path.to_str().unwrap(),
        target_file_name.to_str().unwrap()
    );
    cwl_docker_args_before_v.push("-v".to_string());
    cwl_docker_args_before_v.push(input_mount_str);

    debug!(
        "Running the docker command: '{} {} {}'",
        cwl_docker_command_name,
        cwl_docker_args_before_v.join(" "),
        cwl_docker_args_after_v.join(" ")
    );

    let cwl_docker_process = std::process::Command::new(cwl_docker_command_name)
        .args(cwl_docker_args_before_v)
        .args(cwl_docker_args_after_v)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()?;

    let mut module_result = ModuleResult::with_result(
        cwl_edam_info.get(LABEL_KEY).map(|s| s.to_string()),
        cwl_edam_info.get(EDAM_ID_KEY).map(|s| s.to_string()),
    );

    set_bffo_from_cwl_or_table(&mut module_result, &cwl_edam_info);

    module_result.set_is_ok(cwl_docker_process.status.success());
    if !cwl_docker_process.status.success() {
        let stderr = String::from_utf8_lossy(&cwl_docker_process.stderr);
        module_result.set_error_message(stderr.into_owned());
    };

    Ok(module_result)
}

fn split_at_volume_options(args: Vec<String>) -> (Vec<String>, Vec<String>) {
    let mut before = Vec::new();
    let mut after = Vec::new();
    let mut seen_volume_option = false;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "-v" {
            seen_volume_option = true;
            let _volume_spec = args.next();
        } else if seen_volume_option {
            after.push(arg);
        } else {
            before.push(arg);
        }
    }
    (before, after)
}

pub fn ensure_docker_presence() -> Result<PathBuf> {
    let process = std::process::Command::new("which")
        .arg("docker")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()?;

    if process.status.success() {
        let path = String::from_utf8(process.stdout)?;
        Ok(PathBuf::from(path.trim()))
    } else {
        bail!("Please make sure that the docker command is present in your PATH when invoking CWL modules.");
    }
}

pub fn create_dummy_docker_executable(temp_dir: &TempDir) -> Result<NamedTempFile> {
    let read_execution_permission = std::fs::Permissions::from_mode(0o500);
    let dummy_docker_file = Builder::new()
        .prefix("dummy_docker_")
        .permissions(read_execution_permission)
        .tempfile_in(temp_dir)?;

    Ok(dummy_docker_file)
}

#[derive(Deserialize, Debug)]
struct CwlFields {
    #[serde(flatten)]
    entries: HashMap<String, serde_yaml::Value>,
    #[serde(rename = "$namespaces")]
    namespaces: HashMap<String, String>,
}

fn get_fields_from_cwl_file(cwl_file_path: &Path) -> Result<CwlFields> {
    // Extract the EDAM_ID and LABEL from metadata in the CWL file. ex:
    // $namespaces:
    //   tataki: https://github.com/sapporo-wes/tataki
    // tataki:edam_id: http://edamontology.org/format_2573
    // tataki:label: SAM
    let file = std::fs::File::open(cwl_file_path)?;
    let reader = std::io::BufReader::new(file);
    let cwl_fields: CwlFields = serde_yaml::from_reader(reader)
        .with_context(|| format!("Failed to parse the CWL file: {}", cwl_file_path.display()))?;

    // check if tataki namespace is defined in the CWL file
    let (prefix, _) = cwl_fields.namespaces.iter().next().ok_or_else(|| {
        anyhow!(
            "The CWL file does not have the $namespaces field: {}",
            cwl_file_path.display()
        )
    })?;
    if prefix != "tataki" {
        bail!(
            "The CWL file does not have the 'tataki' namespace: {}",
            cwl_file_path.display()
        );
    }

    // check if dockerRequirement is present in the CWL file.
    let mut is_requirements_present = false;
    for (key, value) in cwl_fields.entries.iter() {
        if key == "requirements" {
            is_requirements_present = true;
            let requirements = value.as_mapping().ok_or_else(|| {
                anyhow!(
                    "The 'requirements' field is present in the CWL file but 'DockerRequirement' is not specified.: {}. Docker image must be specified in the CWL file.",
                    cwl_file_path.display()
                )
            })?;
            let docker_requirement = requirements
                .get("DockerRequirement".to_string())
                .ok_or_else(|| {
                    anyhow!(
                        "The 'DockerRequirement' field in the CWL file is not found: {}. Docker image must be specified in the CWL file.",
                        cwl_file_path.display()
                    )
                })?;
            let docker_pull = docker_requirement
                .get("dockerPull".to_string())
                .ok_or_else(|| {
                    anyhow!(
                        "The 'dockerPull' field in the CWL file is not found: {}. Docker image must be specified in the CWL file.",
                        cwl_file_path.display()
                    )
                })?;
            if let Some(docker_pull) = docker_pull.as_str() {
                debug!(
                    "The docker image '{}' is specified in the CWL file: {}",
                    docker_pull,
                    cwl_file_path.display()
                );
            }
        }
    }
    if !is_requirements_present {
        bail!(
            "The 'requirements' field is not found in the CWL file: {}. Docker image must be specified in the CWL file.",
            cwl_file_path.display()
        );
    }

    Ok(cwl_fields)
}

fn extract_edam_info_from_fields(cwl_fields: &CwlFields) -> Result<HashMap<String, String>> {
    let mut extracted_fields: HashMap<String, String> = HashMap::new();
    let prefix = "tataki".to_owned();
    for (key, value) in cwl_fields.entries.iter() {
        // if the key starts with the prefix "tataki", extract the key and value.
        if let Some(stripped_key) = key.strip_prefix(&format!("{}:", prefix)) {
            let value = serde_yaml::to_string(value)?;
            let value = value.trim_end();
            extracted_fields.insert(stripped_key.to_string(), value.to_owned());
        }
    }
    Ok(extracted_fields)
}

// The document's own term wins over the table. A half-filled pair is taken as absent
// rather than reported as it stands, because the table still holds a complete term for
// the EDAM id.
fn set_bffo_from_cwl_or_table(
    module_result: &mut ModuleResult,
    cwl_edam_info: &HashMap<String, String>,
) {
    match (
        cwl_edam_info.get(BFFO_ID_KEY),
        cwl_edam_info.get(BFFO_LABEL_KEY),
    ) {
        (Some(id), Some(label)) => module_result.set_bffo(Some(id.clone()), Some(label.clone())),
        _ => module_result.resolve_bffo(None),
    }
}

fn validate_id_and_label(parameters: &HashMap<String, String>, cwl_file_path: &Path) -> Result<()> {
    // if both EDAM_ID and LABEL are present, check LABEL are valid.
    if parameters.contains_key(EDAM_ID_KEY) && parameters.contains_key(LABEL_KEY) {
        let id = parameters.get(EDAM_ID_KEY).unwrap();
        let label = parameters.get(LABEL_KEY).unwrap();
        if !edam::EDAM_MAP.correspondence_check_id_and_label(id, label)? {
            info!(
                "The specified edam_id and label do not correspond with each other. Assuming it is a custom label...: edam_id={}, label={}, CWL file={}",
                id,
                label,
                cwl_file_path.display()
            );
        }
    }
    // if both EDAM_ID and LABEL are not present, return error.
    else {
        bail!(
            "The CWL file is missing required fields under the 'tataki' namespace. Please ensure that both 'tataki.{}' and 'tataki.{}' fields are included in the file.: CWL file={}",
            EDAM_ID_KEY,
            LABEL_KEY,
            cwl_file_path.display()
        );
    }
    Ok(())
}

#[derive(Serialize, Deserialize, Debug)]
struct InputFile {
    class: String,
    location: PathBuf,
}

#[derive(Serialize, Deserialize, Debug)]
struct InputFileWrapper {
    #[serde(rename = "input_file")]
    input_file: InputFile,
}

pub fn make_cwl_input_file(target_file_path: PathBuf, temp_dir: &TempDir) -> Result<NamedTempFile> {
    let input_file = InputFile {
        class: "File".to_string(),
        location: target_file_path,
    };

    let input_file_wrapper = InputFileWrapper { input_file };
    let input_file_yaml_str = serde_yaml::to_string(&input_file_wrapper)?;

    let input_file_struct = Builder::new()
        .prefix("cwl_input_file_")
        .suffix(".yaml")
        .tempfile_in(temp_dir)?;

    let mut file = std::fs::File::create(&input_file_struct)?;
    file.write_all(input_file_yaml_str.as_bytes())?;
    Ok(input_file_struct)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn splits_docker_args_at_the_first_volume_option_and_drops_every_volume_option() {
        let args = strings(&[
            "--rm", "-v", "/a:/a", "--env", "X=1", "-v", "/b:/b", "image",
        ]);

        let (before, after) = split_at_volume_options(args);

        assert_eq!(before, strings(&["--rm"]));
        assert_eq!(after, strings(&["--env", "X=1", "image"]));
    }

    #[test]
    fn keeps_every_docker_arg_before_the_split_when_no_volume_option_is_given() {
        let args = strings(&["--rm", "image"]);

        let (before, after) = split_at_volume_options(args);

        assert_eq!(before, strings(&["--rm", "image"]));
        assert!(after.is_empty());
    }
}
