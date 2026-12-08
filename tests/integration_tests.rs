mod common;

use std::fs;
use std::path::Path;

use common::{
    calculate_checksum, check_and_create_cache_dir, serve_over_http, tataki, tataki_with_env,
    tataki_with_stdin_from,
};

/*
test cases:
1. default
2. -f yaml
3. -f json --cache-dir
4. -o file
5. -c conf
6. --dry-run
7. --quiet
8. --verbose
9. -c cwl.conf

new test cases involving new features:
10. --num-records <LINES>
11. --tidy
12. read STDIN
    1. --num-records - (check #lines of a tempfile)
    2. gzipped stdin
    3. conflicts w/ `--tidy`
    4. conflictl w/ cwl extension mode
13. read compressed file
    1. types
        1. read gzipped file
        2. read bz2 file
        3. read bzgf file
    2. --no-decompress
    3. --tidy
    4. conflicts w/ cwl extension mode


13. --no-decompress
14. --bffo
15. --bffo -f yaml
16. read compressed file with --bffo
17. --bffo with a CWL document
18. --help
19. common file formats
20. --help lists the output format shorthands
21. read bz2 and BGZF files
22. --no-decompress
23. read STDIN
24. --num-records <LINES> for csv/tsv
25. read a plain HTTP URL without CA certificates
*/

// Reads the header row as well as the records, because the ontology the run reports
// shows up in the column names and not only in the values.
fn read_csv(text: &str) -> (csv::StringRecord, Vec<csv::StringRecord>) {
    let mut rdr = csv::Reader::from_reader(text.as_bytes());
    let headers = rdr
        .headers()
        .expect("Failed to read the output header")
        .clone();
    let records = rdr
        .records()
        .collect::<Result<Vec<_>, csv::Error>>()
        .expect("Failed to parse the output as CSV");

    (headers, records)
}

fn read_expected_csv(path: &str) -> (csv::StringRecord, Vec<csv::StringRecord>) {
    let mut rdr =
        csv::Reader::from_path(Path::new(path)).expect("Failed to read the expected output file");
    let headers = rdr
        .headers()
        .expect("Failed to read the expected output header")
        .clone();
    let records = rdr
        .records()
        .collect::<Result<Vec<_>, csv::Error>>()
        .expect("Failed to parse the expected output as CSV");

    (headers, records)
}

#[test]
// 1. default
fn output_in_csv() {
    check_and_create_cache_dir().expect("Failed to create the cache directory");

    let out = tataki(&["./inputs/toy.sam", "./inputs/toy.fa"], &[]);

    let stdout = out.stdout;

    let mut rdr = csv::Reader::from_reader(stdout.as_bytes());
    let output_records = rdr
        .records()
        .collect::<Result<Vec<_>, csv::Error>>()
        .expect("Failed to parse the output as CSV");

    let mut expected_output_rdr =
        csv::Reader::from_path(Path::new("tests/outputs/expected_output.csv"))
            .expect("Failed to read the expected output file");
    let expected_output_records = expected_output_rdr
        .records()
        .collect::<Result<Vec<_>, csv::Error>>()
        .expect("Failed to parse the expected output as CSV");

    assert_eq!(output_records, expected_output_records);
}

#[test]
// 2. -f yaml
fn output_in_yaml() {
    check_and_create_cache_dir().expect("Failed to create the cache directory");

    let out = tataki(&["./inputs/toy.sam", "./inputs/toy.fa"], &["-f", "yaml"]);

    let stdout = out.stdout;

    let output_yaml: serde_yaml::Value =
        serde_yaml::from_str(&stdout).expect("Failed to parse the output as YAML");

    let expected_output_str = fs::read_to_string(Path::new("tests/outputs/expected_output.yaml"))
        .expect("Failed to read the expected output file");
    let expected_output_yaml: serde_yaml::Value = serde_yaml::from_str(&expected_output_str)
        .expect("Failed to parse the expected output as YAML");

    assert_eq!(
        output_yaml, expected_output_yaml,
        "The tool's YAML output did not match the expected output."
    );
}

#[test]
// 3. -f json --cache-dir
fn output_in_json_and_can_keep_cache() {
    check_and_create_cache_dir().expect("Failed to create the cache directory");

    let out = tataki(
        &[
            "./inputs/toy.sam",
            "https://github.com/sapporo-wes/tataki/raw/main/tests/inputs/toy.fa",
        ],
        &["--cache-dir", "./cache_dir/", "-f", "json"],
    );

    let stdout = out.stdout;

    let output_json: serde_json::Value =
        serde_json::from_str(&stdout).expect("Failed to parse the output as JSON");

    let expected_output_str = fs::read_to_string(Path::new("tests/outputs/expected_output.json"))
        .expect("Failed to read the expected output file");
    let expected_output_json: serde_json::Value = serde_json::from_str(&expected_output_str)
        .expect("Failed to parse the expected output as JSON");

    assert_eq!(
        output_json, expected_output_json,
        "The tool's JSON output did not match the expected output."
    );

    let stderr = out.stderr;

    let cache_dir = stderr
        .split("Keeping temporary directory:")
        .collect::<Vec<&str>>()[1]
        .split('\n')
        .collect::<Vec<&str>>()[0]
        .trim();
    let cache_dir = Path::new(cache_dir);

    assert!(cache_dir.exists());

    let toy_fa_path = cache_dir.join("toy.fa");

    let toy_fa_sha256 =
        calculate_checksum(toy_fa_path).expect("Failed to calculate the checksum of toy.fa");

    assert_eq!(
        toy_fa_sha256,
        "e97c184fd81943e69d750a0e6bad5248c927a7430cb44598221dbf0263356078"
    );
}

#[test]
// 4. -o file
fn can_output_to_file() {
    check_and_create_cache_dir().expect("Failed to create the cache directory");

    let _ = tataki(
        &["./inputs/toy.sam", "./inputs/toy.fa"],
        &["-o", "./cache_dir/output.csv"],
    );

    let output_path = Path::new("./tests/cache_dir/output.csv");
    assert!(output_path.exists());

    let output_sha256 =
        calculate_checksum(output_path).expect("Failed to calculate the checksum of output.csv");

    assert_eq!(
        output_sha256,
        "b60ee9b2d903fa08aa29575e2a1b719ce3b678b374e2fb57ee64355e10534840"
    );
}

#[test]
// 5. -c conf
// Check if the output becomes null when a conf without sam and fasta is specified.
fn can_use_config_file() {
    check_and_create_cache_dir().expect("Failed to create the cache directory");

    let out = tataki(
        &["./inputs/toy.sam", "./inputs/toy.fa"],
        &["-c", "./conf/module_order_test.conf"],
    );

    let stdout = out.stdout;

    let mut rdr = csv::Reader::from_reader(stdout.as_bytes());
    let output_records = rdr
        .records()
        .collect::<Result<Vec<_>, csv::Error>>()
        .expect("Failed to parse the output as CSV");

    let mut expected_output_rdr =
        csv::Reader::from_path(Path::new("tests/outputs/expected_output_module_order.csv"))
            .expect("Failed to read the expected output file");
    let expected_output_records = expected_output_rdr
        .records()
        .collect::<Result<Vec<_>, csv::Error>>()
        .expect("Failed to parse the expected output as CSV");

    assert_eq!(output_records, expected_output_records);
}

#[test]
// 6. --dry-run
fn can_dry_run() {
    check_and_create_cache_dir().expect("Failed to create the cache directory");

    let out = tataki(&["./inputs/toy.sam", "./inputs/toy.fa"], &["--dry-run"]);

    let stdout = out.stdout;

    let output_yaml: serde_yaml::Value =
        serde_yaml::from_str(&stdout).expect("Failed to parse the output as YAML");

    let expected_output_str = fs::read_to_string(Path::new("src/tataki.conf"))
        .expect("Failed to read the expected output file");
    let expected_output_yaml: serde_yaml::Value = serde_yaml::from_str(&expected_output_str)
        .expect("Failed to parse the expected output as YAML");

    assert_eq!(
        output_yaml, expected_output_yaml,
        "The tool's YAML output did not match the expected output."
    );
}

#[test]
// 7. --quiet
fn can_be_quiet() {
    check_and_create_cache_dir().expect("Failed to create the cache directory");

    let out = tataki(&["./inputs/toy.sam", "./inputs/toy.fa"], &["--quiet"]);

    let stderr = out.stderr;

    assert_eq!(stderr, "");
}

#[test]
// 8. --verbose
fn can_be_verbose() {
    check_and_create_cache_dir().expect("Failed to create the cache directory");

    let out = tataki(&["./inputs/toy.sam", "./inputs/toy.fa"], &["--verbose"]);

    let stderr = out.stderr;

    assert!(stderr.contains("DEBUG"));
}

#[test]
// 9. -c cwl.conf
fn can_run_cwl() {
    check_and_create_cache_dir().expect("Failed to create the cache directory");

    let out = tataki(
        &["./inputs/toy.py", "./inputs/toy.fa"],
        &["-c", "./conf/run_cwl_test.conf"],
    );

    let stdout = out.stdout;

    let mut rdr = csv::Reader::from_reader(stdout.as_bytes());
    let output_records = rdr
        .records()
        .collect::<Result<Vec<_>, csv::Error>>()
        .expect("Failed to parse the output as CSV");

    let mut expected_output_rdr =
        csv::Reader::from_path(Path::new("tests/outputs/expected_output_run_cwl.csv"))
            .expect("Failed to read the expected output file");
    let expected_output_records = expected_output_rdr
        .records()
        .collect::<Result<Vec<_>, csv::Error>>()
        .expect("Failed to parse the expected output as CSV");

    assert_eq!(output_records, expected_output_records);
}

#[test]
// 10. --num-records <LINES>
// Check if tataki only reads a single records. The second line of the input file is in abnormal format. If tataki reads more than one record, this assert fails.
fn can_limit_the_number_of_output_records() {
    check_and_create_cache_dir().expect("Failed to create the cache directory");

    let out = tataki(&["./inputs/toy_invalid_flag.sam"], &["--num-records", "1"]);

    let stdout = out.stdout;

    let mut rdr = csv::Reader::from_reader(stdout.as_bytes());
    let output_records = rdr
        .records()
        .collect::<Result<Vec<_>, csv::Error>>()
        .expect("Failed to parse the output as CSV");

    let mut expected_output_rdr =
        csv::Reader::from_path(Path::new("tests/outputs/expected_output_num_records.csv"))
            .expect("Failed to read the expected output file");
    let expected_output_records = expected_output_rdr
        .records()
        .collect::<Result<Vec<_>, csv::Error>>()
        .expect("Failed to parse the expected output as CSV");

    assert_eq!(output_records, expected_output_records);
}

#[test]
// 11. --tidy
// Check if tataki attempt to read the whole lines of the input file and fail when parsing the line right after `--num-records` lines.
fn can_read_entirety_of_input_file() {
    check_and_create_cache_dir().expect("Failed to create the cache directory");

    let out = tataki(&["./inputs/toy.sam", "./inputs/toy.fa"], &["--tidy"]);

    let stdout = out.stdout;

    let mut rdr = csv::Reader::from_reader(stdout.as_bytes());
    let output_records = rdr
        .records()
        .collect::<Result<Vec<_>, csv::Error>>()
        .expect("Failed to parse the output as CSV");

    let mut expected_output_rdr =
        csv::Reader::from_path(Path::new("tests/outputs/expected_output.csv"))
            .expect("Failed to read the expected output file");
    let expected_output_records = expected_output_rdr
        .records()
        .collect::<Result<Vec<_>, csv::Error>>()
        .expect("Failed to parse the expected output as CSV");

    assert_eq!(output_records, expected_output_records);
}

#[test]
// 13. read compressed file
// Check that the compression format is reported as the format of the input itself and
// the format found inside it is reported as the decompressed one.
fn reports_a_compressed_input_as_the_compression_format() {
    check_and_create_cache_dir().expect("Failed to create the cache directory");

    let out = tataki(&["./inputs/toy.fa.gz"], &[]);

    let (headers, records) = read_csv(&out.stdout);
    let (expected_headers, expected_records) =
        read_expected_csv("tests/outputs/expected_output_compressed.csv");

    assert_eq!(headers, expected_headers);
    assert_eq!(records, expected_records);
}

#[test]
// 14. --bffo
// Check that the BFFO terms replace the EDAM ones in both the values and the column
// names, and that a format BFFO has no term for is reported as empty.
fn outputs_bffo_terms_instead_of_edam_terms() {
    check_and_create_cache_dir().expect("Failed to create the cache directory");

    let out = tataki(
        &["./inputs/toy.sam", "./inputs/toy.fa", "./inputs/toy.html"],
        &["--bffo"],
    );

    let (headers, records) = read_csv(&out.stdout);
    let (expected_headers, expected_records) =
        read_expected_csv("tests/outputs/expected_output_bffo.csv");

    assert_eq!(headers, expected_headers);
    assert_eq!(records, expected_records);
}

#[test]
// 15. --bffo -f yaml
fn outputs_bffo_terms_in_yaml() {
    check_and_create_cache_dir().expect("Failed to create the cache directory");

    let out = tataki(
        &["./inputs/toy.sam", "./inputs/toy.fa", "./inputs/toy.html"],
        &["-b", "-f", "yaml"],
    );

    let output_yaml: serde_yaml::Value =
        serde_yaml::from_str(&out.stdout).expect("Failed to parse the output as YAML");

    let expected_output_str =
        fs::read_to_string(Path::new("tests/outputs/expected_output_bffo.yaml"))
            .expect("Failed to read the expected output file");
    let expected_output_yaml: serde_yaml::Value = serde_yaml::from_str(&expected_output_str)
        .expect("Failed to parse the expected output as YAML");

    assert_eq!(
        output_yaml, expected_output_yaml,
        "The tool's YAML output did not match the expected output."
    );
}

#[test]
// 16. read compressed file with --bffo
// Check that both the compression format and the format inside it move to BFFO together.
fn outputs_bffo_terms_for_a_compressed_input() {
    check_and_create_cache_dir().expect("Failed to create the cache directory");

    let out = tataki(&["./inputs/toy.fa.gz"], &["--bffo"]);

    let (headers, records) = read_csv(&out.stdout);
    let (expected_headers, expected_records) =
        read_expected_csv("tests/outputs/expected_output_bffo_compressed.csv");

    assert_eq!(headers, expected_headers);
    assert_eq!(records, expected_records);
}

#[test]
// 17. --bffo with a CWL document
// Check that the BFFO term a CWL document declares wins over the table. The fixture names
// a term the table does not hold, so a match can only have come from the document itself.
fn outputs_bffo_terms_declared_in_a_cwl_document() {
    check_and_create_cache_dir().expect("Failed to create the cache directory");

    let out = tataki(
        &["./inputs/toy.py"],
        &["-c", "./conf/run_cwl_bffo_test.conf", "--bffo"],
    );

    let (headers, records) = read_csv(&out.stdout);
    let (expected_headers, expected_records) =
        read_expected_csv("tests/outputs/expected_output_bffo_cwl.csv");

    assert_eq!(headers, expected_headers);
    assert_eq!(records, expected_records);
}

#[test]
// 18. --help
// Check that the help opens with the package description instead of a blank line.
fn help_opens_with_the_package_description() {
    let out = tataki(&[], &["--help"]);

    let first_line = out.stdout.lines().next().unwrap_or_default();

    assert!(!first_line.is_empty(), "The help opens with a blank line.");
    assert_eq!(first_line, env!("CARGO_PKG_DESCRIPTION"));
}

#[test]
// 19. common file formats
// Check that each common format survives the formats ordered before it in the default
// conf and is reported as itself.
fn detects_each_common_format_with_the_default_conf() {
    check_and_create_cache_dir().expect("Failed to create the cache directory");

    let out = tataki(
        &[
            "./inputs/toy.png",
            "./inputs/toy.pdf",
            "./inputs/toy.svg",
            "./inputs/toy.html",
            "./inputs/toy.json",
            "./inputs/toy.tsv",
            "./inputs/toy.csv",
        ],
        &[],
    );

    let (headers, records) = read_csv(&out.stdout);
    let (expected_headers, expected_records) =
        read_expected_csv("tests/outputs/expected_output_common_formats.csv");

    assert_eq!(headers, expected_headers);
    assert_eq!(records, expected_records);
}

#[test]
// 20. --help lists the output format shorthands
fn help_lists_the_output_format_shorthands() {
    let out = tataki(&[], &["--help"]);

    for flag in ["--yaml", "--json", "--tsv"] {
        assert!(
            out.stdout.contains(flag),
            "{flag} is missing from the help."
        );
    }
}

fn expected_rows(rows: &[[&str; 5]]) -> Vec<csv::StringRecord> {
    rows.iter()
        .map(|row| csv::StringRecord::from(row.to_vec()))
        .collect()
}

#[test]
// 21. read bz2 and BGZF files
// A bz2 file is decompressed and only the inner format is reported, since bzip2 has no
// term. A BGZF file is handed to the parsers as it is, so the inner format is reported
// as the format of the file itself.
fn decompresses_bz2_files_and_reads_bgzf_files_in_place() {
    check_and_create_cache_dir().expect("Failed to create the cache directory");

    let out = tataki(&["./inputs/toy.sam.bz2", "./inputs/toy.vcf.gz"], &[]);

    let (_, records) = read_csv(&out.stdout);
    assert_eq!(
        records,
        expected_rows(&[
            [
                "./inputs/toy.sam.bz2",
                "",
                "",
                "http://edamontology.org/format_2573",
                "SAM"
            ],
            [
                "./inputs/toy.vcf.gz",
                "http://edamontology.org/format_3016",
                "VCF",
                "",
                ""
            ],
        ])
    );
}

#[test]
// 22. --no-decompress
// Check that only the compression format is reported, for a file and for STDIN alike.
fn reports_only_the_compression_format_without_decompressing() {
    check_and_create_cache_dir().expect("Failed to create the cache directory");

    let from_file = tataki(&["./inputs/toy.fa.gz"], &["--no-decompress"]);
    let from_stdin = tataki_with_stdin_from("./inputs/toy.fa.gz", &["--no-decompress"]);

    let (_, file_records) = read_csv(&from_file.stdout);
    let (_, stdin_records) = read_csv(&from_stdin.stdout);
    assert_eq!(
        file_records,
        expected_rows(&[[
            "./inputs/toy.fa.gz",
            "http://edamontology.org/format_3989",
            "GZIP format",
            "",
            "",
        ]])
    );
    assert_eq!(
        stdin_records,
        expected_rows(&[[
            "STDIN",
            "http://edamontology.org/format_3989",
            "GZIP format",
            "",
            "",
        ]])
    );
}

#[test]
// 23. read STDIN
// Pins how each kind of input read from STDIN is reported today. The BGZF case reports
// nothing at all, unlike the same file given by path; that is recorded as it stands
// rather than as intended behavior.
fn reports_plain_and_compressed_inputs_from_stdin() {
    check_and_create_cache_dir().expect("Failed to create the cache directory");

    let cases = [
        (
            "./inputs/toy.fa",
            [
                "STDIN",
                "http://edamontology.org/format_1929",
                "FASTA",
                "",
                "",
            ],
        ),
        (
            "./inputs/toy.fa.gz",
            [
                "STDIN",
                "http://edamontology.org/format_3989",
                "GZIP format",
                "http://edamontology.org/format_1929",
                "FASTA",
            ],
        ),
        (
            "./inputs/toy.sam.bz2",
            [
                "STDIN",
                "",
                "",
                "http://edamontology.org/format_2573",
                "SAM",
            ],
        ),
        ("./inputs/toy.vcf.gz", ["STDIN", "", "", "", ""]),
    ];

    for (input, expected) in cases {
        let out = tataki_with_stdin_from(input, &[]);

        let (_, records) = read_csv(&out.stdout);
        assert_eq!(records, expected_rows(&[expected]), "input: {input}");
    }
}

#[test]
// 24. --num-records <LINES> for csv/tsv
// The second line of each input has one column more than the first. csv/tsv count lines
// rather than records, and must stop after exactly as many lines as --num-records says.
fn reads_exactly_num_records_lines_of_csv_and_tsv() {
    check_and_create_cache_dir().expect("Failed to create the cache directory");
    let inputs = [
        "./inputs/toy_inconsistent_columns.csv",
        "./inputs/toy_inconsistent_columns.tsv",
    ];

    let first_line_only = tataki(&inputs, &["--num-records", "1"]);
    let both_lines = tataki(&inputs, &["--num-records", "2"]);

    let (_, first_line_records) = read_csv(&first_line_only.stdout);
    let (_, both_lines_records) = read_csv(&both_lines.stdout);
    assert_eq!(
        first_line_records,
        expected_rows(&[
            [
                inputs[0],
                "http://edamontology.org/format_3752",
                "CSV",
                "",
                ""
            ],
            [
                inputs[1],
                "http://edamontology.org/format_3475",
                "TSV",
                "",
                ""
            ],
        ])
    );
    assert_eq!(
        both_lines_records,
        expected_rows(&[[inputs[0], "", "", "", ""], [inputs[1], "", "", "", ""]])
    );
}

#[test]
// 25. read a plain HTTP URL without CA certificates
// A host without CA certificates, such as a minimal container, must still read http://
// URLs; only https:// needs them.
fn reads_a_plain_http_url_on_a_host_without_ca_certificates() {
    check_and_create_cache_dir().expect("Failed to create the cache directory");
    let body = fs::read("tests/inputs/toy.fa").expect("Failed to read toy.fa");
    let url = format!("{}/toy.fa", serve_over_http(body));

    let out = tataki_with_env(
        &[&url],
        &[],
        &[
            ("SSL_CERT_FILE", "/nonexistent/ca-certificates.crt"),
            ("SSL_CERT_DIR", "/nonexistent/certs"),
            ("NO_PROXY", "127.0.0.1"),
        ],
    );

    let (_, records) = read_csv(&out.stdout);
    assert_eq!(
        records,
        expected_rows(&[[&url, "http://edamontology.org/format_1929", "FASTA", "", ""]])
    );
}
