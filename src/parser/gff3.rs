use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use crate::module::{InvokeOptions, ModuleResult};
use crate::parser::Parser;

pub struct Gff3;

impl Parser for Gff3 {
    fn determine_from_path(
        &self,
        input_path: &Path,
        options: &InvokeOptions,
    ) -> anyhow::Result<ModuleResult> {
        let mut reader = File::open(input_path)
            .map(BufReader::new)
            .map(noodles::gff::Reader::new)?;

        for (result, records_read) in reader.records().zip(1..) {
            #[allow(unused_variables)]
            let record = result?;

            if options.read_limit_reached(records_read) {
                break;
            }
        }

        Ok(ModuleResult::with_result(
            Some("GFF3".to_string()),
            Some("http://edamontology.org/format_1975".to_string()),
        ))
    }
}
