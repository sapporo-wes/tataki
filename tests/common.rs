use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::thread;
use std::time::Duration;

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

pub fn tataki_with_env(targets: &[&str], options: &[&str], envs: &[(&str, &str)]) -> Out {
    let mut cmd = cargo::cargo_bin_cmd!();

    cmd.current_dir("tests/");
    let assert = cmd
        .args(targets)
        .args(options)
        .envs(envs.iter().copied())
        .assert()
        .success();

    Out {
        stdout: String::from_utf8_lossy(&assert.get_output().stdout).to_string(),
        stderr: String::from_utf8_lossy(&assert.get_output().stderr).to_string(),
    }
}

// Serves `body` to every request on a loopback port for the rest of the test process,
// so URL input can be tested without the network.
pub fn serve_over_http(body: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("Failed to bind a local port");
    let address = listener
        .local_addr()
        .expect("Failed to read the local address");

    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            // Without these, a stalled request would leave tataki waiting out its own
            // one-hour download timeout.
            let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
            let mut request = BufReader::new(&stream);
            let mut line = String::new();
            while request.read_line(&mut line).is_ok_and(|read| read > 2) {
                line.clear();
            }
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(&body);
        }
    });

    format!("http://{address}")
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
