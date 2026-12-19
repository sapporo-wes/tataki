# Tataki

Tataki is a command-line tool designed primarily for detecting file formats in the bioinformatics field. The tool comes with the following features:

- Supports various **file formats mainly used in bioinformatics** as well as common file formats
  - Bioinformatics file formats
    - bam
    - bcf
    - bed
    - cram
    - fasta
    - fastq
    - gff3
    - gtf
    - sam
    - vcf
  - Common file formats
    - csv
    - html
    - json
    - pdf
    - png
    - svg
    - tsv
  - Compression formats
    - gzip
    - bzip2
  - Users can add custom format detection via [CWL documents](#executing-a-cwl-document-with-external-extension-mode)
- Allows for the invocation of a [**CWL document**](https://www.commonwl.org/) and enables users to define their own complex criteria for detection.
- Can target local files, remote URLs and standard input
- Compatible with [EDAM ontology](https://edamontology.org/page), and with [BFFO](https://bffo.org/) via the [`-b|--bffo`](#outputting-bffo-terms) option

## Why Tataki?

Bioinformatics workflows often fail silently due to malformed, truncated, or inconsistent intermediate files, and many tools do not reliably indicate such issues through exit codes. These silent errors propagate through pipelines, consuming computational resources and making failures difficult to diagnose. Tataki addresses this problem by examining actual file contents with strict, domain-aware parsers, detecting anomalies before they propagate to downstream steps. By inserting Tataki between workflow steps, researchers can improve workflow robustness, catch format-related errors early, and ensure more reliable automated analyses.

## Installation

A single binary is available for Linux x86_64 and aarch64.

```shell
curl -fsSL -o ./tataki https://github.com/sapporo-wes/tataki/releases/latest/download/tataki-$(uname -m)
chmod +x ./tataki
./tataki --help
```

You can also install tataki using cargo.

```shell
cargo install -f --git https://github.com/sapporo-wes/tataki.git
```

Or, you can run tataki using Docker.

```shell
docker run --rm -v $PWD:$PWD -w $PWD ghcr.io/sapporo-wes/tataki:latest --help
```

In case you want to execute the CWL document with external extension mode, please make sure to mount `docker.sock`, `/tmp` and any other necessary directories.

```shell
docker run --rm -v /var/run/docker.sock:/var/run/docker.sock -v /tmp:/tmp -v $PWD:$PWD -w $PWD ghcr.io/sapporo-wes/tataki:latest --help
```

### Quick Start

Determine the file format of a local file. By default, tataki checks the first `--num-records` records of the input:

```shell
$ tataki path/to/unknown/file.txt -q
File Path,Edam ID,Label,Decompressed ID,Decompressed Label
path/to/unknown/file.txt,http://edamontology.org/format_2572,BAM,,
```

Determine the file format of a remote file, and output result in YAML format:

```shell
$ tataki https://path/to/unknown/file.txt  -q -f yaml
https://path/to/unknown/file.txt:
  id: http://edamontology.org/format_3989
  label: GZIP format
  decompressed:
    id: http://edamontology.org/format_1930
    label: FASTQ
```

## Usage

Specify the paths of the files as arguments to `tataki`. Local file path, remote URL and standard input (`-`) are supported.

```shell
tataki <FILE|URL|'-'>...
```

For more details:

<!-- BEGIN help -->
```shell
$ tataki --help
Command-line tool for detecting bioinformatics file formats.

Usage: tataki [OPTIONS] [FILE|URL|'-']...

Arguments:
  [FILE|URL|'-']...  Path to the file, URL, or "-" to read from standard input. Multiple inputs can be specified

Options:
  -o, --output <FILE>              Path to the output file [default: stdout]
  -C, --cache-dir <DIR>            Specify the directory in which to create a temporary directory. If this option is not provided, a temporary directory will be created in the default system temporary directory (/tmp)
  -c, --conf <FILE>                Specify the tataki configuration file. If this option is not provided, the default configuration will be used. The option `--dry-run` shows the default configuration file
  -t, --tidy                       Attempt to read the whole lines from the input files
      --no-decompress              Do not try to decompress the input file when detecting the file format
  -n, --num-records <NUM_RECORDS>  Number of records to read from the input file. Recommended to set it to a multiple of 4 to prevent false negatives. Conflicts with `--tidy` option [default: 100000]
      --dry-run                    Output the configuration file in yaml format and exit the program. If `--conf` option is not provided, the default configuration file will be shown
  -b, --bffo                       Output BFFO terms instead of EDAM terms
  -v, --verbose                    Show verbose log messages
  -q, --quiet                      Suppress all log messages except errors
  -h, --help                       Print help
  -V, --version                    Print version

Output Format:
  -f <OUTPUT_FORMAT>  Output format [default: csv] [possible values: yaml, tsv, csv, json]
      --yaml          Same as `-f yaml`
      --json          Same as `-f json`
      --tsv           Same as `-f tsv`

Version: v0.7.1-alpha1
```
<!-- END help -->

## Detailed Usage

Table of Contents

- [Tataki](#tataki)
  - [Why Tataki?](#why-tataki)
  - [Installation](#installation)
    - [Quick Start](#quick-start)
  - [Usage](#usage)
  - [Detailed Usage](#detailed-usage)
    - [Reading from Standard Input](#reading-from-standard-input)
    - [Changing the Number of Records to Read](#changing-the-number-of-records-to-read)
      - [Reading the Whole Lines from the Input](#reading-the-whole-lines-from-the-input)
    - [Handling Compressed Files](#handling-compressed-files)
      - [BGZF Compressed Files](#bgzf-compressed-files)
    - [Outputting BFFO Terms](#outputting-bffo-terms)
    - [Determining Formats in Your Preferred Order](#determining-formats-in-your-preferred-order)
      - [Parser Order Matters](#parser-order-matters)
    - [Executing a CWL Document with External Extension Mode](#executing-a-cwl-document-with-external-extension-mode)
      - [1. Prepare a CWL Document](#1-prepare-a-cwl-document)
      - [2. Add Path to Configuration File](#2-add-path-to-configuration-file)
      - [3. Execute Tataki with `--tidy` Option](#3-execute-tataki-with---tidy-option)
  - [Potentially Unexpected Behaviors](#potentially-unexpected-behaviors)
  - [Contributing](#contributing)
  - [Reporting Issues](#reporting-issues)
  - [Getting Help](#getting-help)
  - [License](#license)

### Reading from Standard Input

Read from standard input by specifying `-` as the file path.

```shell
cat <FILE> | tataki -
```

### Changing the Number of Records to Read

By default, Tataki reads the first 100,000 records of the input. You can change this number by using the `-n|--num-records=<NUM_RECORDS>` option.

```shell
tataki <FILE|URL|'-'> -n 1000
```

#### Reading the Whole Lines from the Input

By using the `-t|--tidy` option, Tataki attempts to read the whole lines from the input. This option helps when the input is truncated or its end is corrupted, and it avoids misidentifying the file formats of corrupted files

```shell
tataki <FILE|URL> -t
```

### Handling Compressed Files

Tataki attempts to automatically decompress the input when detecting the file format. Currently, gzip and bzip2 are supported.

```shell
$ tataki foo.fastq.gz  -q -f yaml
foo.fastq.gz:
  id: http://edamontology.org/format_3989
  label: GZIP format
  decompressed:
    id: http://edamontology.org/format_1930
    label: FASTQ
```

If you want to disable decompression, use the `--no-decompress` option.

```shell
$ tataki foo.fastq.gz  -q -f yaml --no-decompress
foo.fastq.gz:
  id: http://edamontology.org/format_3989
  label: GZIP format
  decompressed:
    id: null
    label: null
```

#### BGZF Compressed Files

BGZF compressed files, such as BCF, BAM, or anything compressed with BGZF, are handled slightly differently. When BGZF files are given as input, Tataki does not attempt to decompress them and passes them directly to the parsers.

```shell
$ tataki foo.bam  -q -f yaml
foo.bam:
  id: http://edamontology.org/format_2572
  label: BAM
  decompressed:
    id: null
    label: null
```

### Outputting BFFO Terms

By default Tataki reports the format it found as an [EDAM ontology](https://edamontology.org/page) Class ID and Preferred Label. The `-b|--bffo` option reports the same detection as a [BFFO](https://bffo.org/) (Bio File Formats & Ontology) term instead.

```shell
$ tataki foo.fastq.gz -q -f yaml
foo.fastq.gz:
  id: http://edamontology.org/format_3989
  label: GZIP format
  decompressed:
    id: http://edamontology.org/format_1930
    label: FASTQ
```

```shell
$ tataki foo.fastq.gz -q -f yaml --bffo
foo.fastq.gz:
  id: https://bffo.org/format/GZIP/
  label: GZIP
  decompressed:
    id: https://bffo.org/format/FASTQ/
    label: FASTQ
```

The option changes what is reported, not what is detected: the parsers and the configured order behave exactly the same either way. In the CSV and TSV output the column names change along with the values, from `Edam ID` and `Label` to `BFFO ID` and `BFFO Label`.

**Formats without a BFFO term** are reported as empty. Tataki supports a few formats that BFFO has no term for, and an input detected as one of them produces an empty `id` and `label` under `--bffo` even though the detection itself succeeded.

```shell
$ tataki foo.html -q -f yaml --bffo
foo.html:
  id: null
  label: null
  decompressed:
    id: null
    label: null
```

The mapping between the formats Tataki detects, their EDAM terms and their BFFO terms is kept in [`src/tataki_formats_edam_bffo.csv`](src/tataki_formats_edam_bffo.csv).

### Determining Formats in Your Preferred Order

Using the `-c|--conf=<FILE>` option allows you to change the order or set of file formats to check for.

The configuration file is in YAML format. For the schema, please refer to the default configuration shown below. To specify a CWL document in the configuration file, see [Add Path to Configuration File](#2-add-path-to-configuration-file).

The default configuration can be achieved by using the `--dry-run` option.

```yaml
# $ tataki --dry-run
order:
  - bam
  - bcf
  - bed
  - cram
  - fasta
  - fastq
  - gff3
  - gtf
  - sam
  - vcf
  - png
  - pdf
  - svg
  - html
  - json
  - tsv
  - csv
```

**Important:** Tataki **only** checks the formats listed in the configuration file, in the order specified. The default configuration includes all supported built-in parsers. If you do not need all formats, create a custom configuration file listing only the formats relevant to your use case. Conversely, if a format is removed from the configuration, tataki will not detect it even if the input file is in that format.

#### Parser Order Matters

Tataki checks formats in the order listed in the configuration and returns the **first match**. The default order is intentional: bioinformatics formats first (bam, bcf, bed, cram, fasta, fastq, gff3, gtf, sam, vcf), then magic-byte formats (png, pdf), then structured markup (svg, html), then text-based formats (json, tsv, csv). This ordering minimizes false positives.

**Security consideration:** Be careful when reordering parsers. For example, an HTML file containing tab characters (e.g., `<!doctype html>\t<body>...`) could be misdetected as TSV if `tsv` is listed before `html` in the configuration. If such a misidentified file is later served on an HTTP server for data distribution, a browser may render the HTML/JavaScript content, creating a potential cross-site scripting (XSS) vulnerability. As a general rule, keep markup format parsers (svg, html) before text-based parsers (json, tsv, csv) in the configuration.

### Executing a CWL Document with External Extension Mode

Tataki can also be used to execute a CWL document with external extension mode. This is useful when determining file formats that are not supported in pre-built mode or when you want to re-use the existing software to parse the input file.

This mode is dependent on Docker, so please ensure that 'docker' is in your PATH.

Here are the steps to execute a CWL document with external extension mode.

1. [Prepare a CWL document](#1-prepare-a-cwl-document)
2. [Add Path to Configuration File](#2-add-path-to-configuration-file)
3. [Execute Tataki with `--tidy` Option](#3-execute-tataki-with---tidy-option)

#### 1. Prepare a CWL Document

Tataki accepts a CWL document in a specific format. The following is an example of a CWL document that executes `samtools view`.

`edam_id` and `label` are the two required fields for the CWL document. Both must have `tataki` prefix which is listed in the `$namespaces` section of the document.

`bffo_id` and `bffo_label` are optional. When they are omitted, Tataki looks the BFFO term up from the `edam_id`, so a CWL document that detects a format Tataki already knows needs no change to work with [`-b|--bffo`](#outputting-bffo-terms). Give them when the format has no EDAM term, or when you want a BFFO term other than the one Tataki would find. Both must be given together; one alone is ignored.

```cwl
cwlVersion: v1.2
class: CommandLineTool

requirements:
  DockerRequirement:
    dockerPull: quay.io/biocontainers/samtools:1.18--h50ea8bc_1
  InlineJavascriptRequirement: {}

baseCommand: [samtools, view]

successCodes: [0, 139]

inputs:
  input_file:
    type: File
    inputBinding:
      position: 1

outputs: {}

$namespaces:
  tataki: https://github.com/sapporo-wes/tataki

tataki:edam_id: http://edamontology.org/format_2573
tataki:label: SAM

# Optional. Omit to let Tataki look the BFFO term up from the edam_id above.
tataki:bffo_id: https://bffo.org/format/SAM/
tataki:bffo_label: SAM
```

#### 2. Add Path to Configuration File

Insert a path to the CWL document in [the configuration file](#determining-formats-in-your-preferred-order). The example shown below executes the CWL document followed by SAM and BAM format detection.

```yaml
order:
  - ./path/to/cwl_document.cwl
  - sam
  - bam
```

#### 3. Execute Tataki with `--tidy` Option

And then, execute `tataki` with the `-c|--conf=<FILE>` option. Remember to use the `--tidy` when executing the CWL document because the whole lines are required for the tool in CWL document to parse.

```shell
tataki <FILE|URL|`-`> -c <CONFIG_FILE> --tidy
```

Also, consider using the `--no-decompress` option when you prefer to pass the input without decompression.

## Potentially Unexpected Behaviors

These are the tricky cases where the result of tataki may not be as expected. Please see [issue #6](https://github.com/sapporo-wes/tataki/issues/6) for the examples of these cases. If you encounter any unusual behavior like these examples, please consider posting to [issue #6](https://github.com/sapporo-wes/tataki/issues/6).

- Files with only header lines

Tataki will output the file as the first format which its spec for header lines matches in the order of the configuration file. If you are running tataki with the default configuration file, and the input file uses `#` as the comment delimiter, the file will be detected as a BED file.

- Gzipped binary files

Gzipped binary files, such as `*.bam.gz`, are not supported by tataki currently. It will fail with the following error message. `Error: stream did not contain valid UTF-8`

- BGZF format

As shown in [BGZF Compressed Files](#bgzf-compressed-files), BGZF compressed files are not decompressed by tataki, and treated as is. Please be aware of this when parsing BGZF compressed files that have a `.gz` file extension, such as `*.vcf.gz`.

```shell
$ tataki SAMPLE_01.pass.vcf.gz --yaml
SAMPLE_01.pass.vcf.gz:
  id: http://edamontology.org/format_3016
  label: VCF
  decompressed:
    id: null
    label: null
```

## Contributing

Please see our [CONTRIBUTING.md](CONTRIBUTING.md) for details on:

- How to add new file format parsers
- How to add CWL documents for external extension mode

## Reporting Issues

If you encounter any bugs or issues, please report them on our [GitHub Issues](https://github.com/sapporo-wes/tataki/issues) page. When reporting an issue, please include:

- Your operating system, version and architecture
- `Tataki` version (`tataki --version`)
- Steps to reproduce the issue
- Expected vs actual behavior
- If possible, a sample file that reproduces the issue

## Getting Help

If you have questions or need support, open a [GitHub Issue](https://github.com/sapporo-wes/tataki/issues) for general questions.

## License

The contents of this repository are basically licensed under the [Apache License 2.0](https://www.apache.org/licenses/LICENSE-2.0). See the [LICENSE](https://github.com/sapporo-wes/tataki/blob/main/LICENSE).
However, the following files are licensed under Creative Commons Attribution Share Alike 4.0 International (<https://spdx.org/licenses/CC-BY-SA-4.0.html>).

- `./src/EDAM_1.25.id_label.csv`
  - Source: <https://github.com/edamontology/edamontology/releases/download/1.25/EDAM_1.25.csv>
  - Processed with `extract_id_label.sh` to remove lines not related to 'format' and columns other than 'Preferred Label' and 'Class ID'

The following file is licensed under Creative Commons Attribution 4.0 International (<https://spdx.org/licenses/CC-BY-4.0.html>).

- `./src/tataki_formats_edam_bffo.csv`
  - Contains BFFO terms from <https://bffo.org/>
