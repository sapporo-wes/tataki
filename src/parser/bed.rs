use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use crate::module::{InvokeOptions, ModuleResult};
use crate::parser::Parser;

pub struct Bed;

impl Parser for Bed {
    fn determine_from_path(
        &self,
        input_path: &Path,
        options: &InvokeOptions,
    ) -> anyhow::Result<ModuleResult> {
        let mut reader = File::open(input_path)
            .map(BufReader::new)
            .map(noodles::bed::Reader::new)?;

        for (result, records_read) in reader.records::<3>().zip(1..) {
            #[allow(unused_variables)]
            let record = result?;

            if options.read_limit_reached(records_read) {
                break;
            }
        }

        Ok(ModuleResult::with_result(
            Some("BED".to_string()),
            Some("http://edamontology.org/format_3003".to_string()),
        ))
    }
}
