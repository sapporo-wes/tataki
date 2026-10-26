use std::path::Path;

use crate::module::{InvokeOptions, ModuleResult};
use crate::parser::Parser;

pub struct Sam;

impl Parser for Sam {
    fn determine_from_path(
        &self,
        input_path: &Path,
        options: &InvokeOptions,
    ) -> anyhow::Result<ModuleResult> {
        let mut reader = noodles::sam::reader::Builder::default().build_from_path(input_path)?;
        let header = reader.read_header()?;
        for (result, records_read) in reader.records(&header).zip(1..) {
            #[allow(unused_variables)]
            let record = result?;

            if options.read_limit_reached(records_read) {
                break;
            }
        }

        Ok(ModuleResult::with_result(
            Some("SAM".to_string()),
            Some("http://edamontology.org/format_2573".to_string()),
        ))
    }
}
