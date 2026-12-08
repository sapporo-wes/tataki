use anyhow::{ensure, Result};
use chrono::Local;
use log::warn;
use std::path::PathBuf;
use std::time;
use std::{fs::File, io::Write};
use tempfile::TempDir;
use url::Url;

pub fn create_temporary_dir(cache_dir: &Option<PathBuf>) -> Result<TempDir> {
    let prefix = format!("tataki_{}_", Local::now().format("%Y-%m%d-%H%M%S"));

    if let Some(cache_dir_path) = cache_dir {
        // create a temporary directory in the specified directory if `--cache-dir` is specified .
        let temp_dir = tempfile::Builder::new()
            .prefix(&prefix)
            .tempdir_in(cache_dir_path)?;
        Ok(temp_dir)
    } else {
        // create a temporary directory in /tmp
        let temp_dir = tempfile::Builder::new().prefix(&prefix).tempdir()?;
        Ok(temp_dir)
    }
}

pub fn download_from_url(url: &Url, temp_dir: &TempDir) -> Result<PathBuf> {
    let client = build_http_client()?;
    let response = client.get(url.as_ref()).send()?;
    let status = response.status();
    let response_bytes = response.bytes()?;

    ensure!(
        status.is_success(),
        "Failed to download from {} with status code {}",
        url.as_str(),
        status
    );

    // write the content of the response to a temporary file
    let file_name = &url
        .path_segments()
        .and_then(|mut segments| segments.next_back())
        .unwrap_or("downloaded_file");
    let file_path = temp_dir.path().join(file_name);
    let mut file = File::create(&file_path)?;
    file.write_all(&response_bytes)?;

    Ok(file_path)
}

fn build_http_client() -> Result<reqwest::blocking::Client> {
    let builder =
        || reqwest::blocking::Client::builder().timeout(time::Duration::from_secs(60 * 60));

    match builder().build() {
        Ok(client) => Ok(client),
        // reqwest loads the system CA store while building the client, before it looks at
        // the URL, so a host without CA certificates would fail even for http:// URLs.
        // Building again with an empty root store keeps http:// working and leaves https://
        // to fail at the handshake. Any build error is caught because reqwest's error type
        // does not say which kind it is; with these fixed settings a missing CA store is the
        // only expected one, and the reason is logged for the rest.
        Err(error) => {
            warn!("Could not build the HTTP client with the system CA certificates; retrying without them, so HTTPS downloads will fail. If the system has no CA certificates, install ca-certificates or set SSL_CERT_FILE. Reason: {:#}", anyhow::Error::new(error));
            Ok(builder()
                .tls_certs_only(Vec::<reqwest::Certificate>::new())
                .build()?)
        }
    }
}
