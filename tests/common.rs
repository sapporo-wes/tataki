use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use assert_cmd::cargo;

pub struct Out {
    pub stdout: String,
    pub stderr: String,
}

pub fn tataki(targets: &[&str], options: &[&str]) -> Out {
    let mut cmd = cargo::cargo_bin_cmd!();

    cmd.current_dir("tests/");
    let hoge = cmd.args(targets).args(options).assert().success();

    Out {
        stdout: String::from_utf8_lossy(&hoge.get_output().stdout).to_string(),
        stderr: String::from_utf8_lossy(&hoge.get_output().stderr).to_string(),
    }
}

// The input path is relative to tests/, like the targets passed to `tataki`.
pub fn tataki_with_stdin_from(input: &str, options: &[&str]) -> Out {
    let stdin =
        std::fs::read(Path::new("tests").join(input)).expect("Failed to read the stdin input");
    let mut cmd = cargo::cargo_bin_cmd!();

    cmd.current_dir("tests/");
    let assert = cmd
        .arg("-")
        .args(options)
        .write_stdin(stdin)
        .assert()
        .success();

    Out {
        stdout: String::from_utf8_lossy(&assert.get_output().stdout).to_string(),
        stderr: String::from_utf8_lossy(&assert.get_output().stderr).to_string(),
    }
}

pub fn calculate_checksum<P>(path: P) -> io::Result<String>
where
    P: AsRef<Path>,
{
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = Vec::new();

    file.read_to_end(&mut buffer)?;

    hasher.update(&buffer);
    let result = hasher.finalize();

    // sha2's output type (hybrid-array) does not implement LowerHex, and one test helper
    // does not justify a hex crate.
    Ok(result.iter().map(|byte| format!("{byte:02x}")).collect())
}

// check for the existence of a cache_dir directory and create it if it does not exist
pub fn check_and_create_cache_dir() -> io::Result<()> {
    let cache_dir_path = Path::new("tests/cache_dir");
    if !cache_dir_path.exists() {
        std::fs::create_dir_all(cache_dir_path)?;
    }

    Ok(())
}

// whether the current environment is M1 Mac
#[allow(dead_code)]
pub fn is_running_on_m1_mac() -> bool {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    os == "macos" && arch == "aarch64"
}
