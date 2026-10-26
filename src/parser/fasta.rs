use std::path::Path;

use crate::module::{InvokeOptions, ModuleResult};
use crate::parser::Parser;

pub struct Fasta;

impl Parser for Fasta {
    fn determine_from_path(
        &self,
        input_path: &Path,
        options: &InvokeOptions,
    ) -> anyhow::Result<ModuleResult> {
        let mut reader = noodles::fasta::reader::Builder.build_from_path(input_path)?;

        for (result, records_read) in reader.records().zip(1..) {
            #[allow(unused_variables)]
            let record = result?;

            if options.read_limit_reached(records_read) {
                break;
            }
        }

        Ok(ModuleResult::with_result(
            Some("FASTA".to_string()),
            Some("http://edamontology.org/format_1929".to_string()),
        ))
    }
}
