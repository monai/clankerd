use clankerd_commands::{CommandResult, results::*};
use libclankerd::Error;
use serde_json::Value;
use std::io::Write;

pub fn render(output: Output, result: CommandResult) -> Result<u8, Error> {
    for record in result.diagnostics() {
        diagnostic(output, record);
    }
    let code = result.exit_code();
    match result {
        CommandResult::Logs(bytes) => std::io::stdout().write_all(&bytes)?,
        result if output == Output::Json => json(&result.json()),
        CommandResult::Operations(records) => {
            for id in records.into_iter().filter_map(|record| record.id) {
                println!("{id}");
            }
        }
        CommandResult::OciImage(record) => println!("{}", record.id),
        CommandResult::OciImages(records, no_trunc) => {
            let rows = records.iter().flat_map(|record| {
                let id = if no_trunc {
                    record.id.as_str()
                } else {
                    libclankerd::short_image_id(
                        &record.id,
                        records.iter().map(|image| image.id.as_str()),
                    )
                };
                record.rows(id)
            });
            table_rows(OciImageRecord::COLUMNS, rows);
        }
        CommandResult::Machines(records) => table(&records),
        CommandResult::VirtualNetworks(records) => table(&records),
        CommandResult::Volumes(records) => table(&records),
        CommandResult::HelperStatus(record) => table(&[record]),
        result => json(&result.json()),
    }
    Ok(code)
}

pub fn json(value: &Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).expect("serialize CLI result")
    );
}

pub fn diagnostic(output: Output, record: &Diagnostic) {
    if output == Output::Json {
        eprintln!("{}", serde_json::to_string(record).unwrap());
    } else if let Some(target) = &record.target {
        eprintln!("Error: {target}: {}", record.message);
    } else {
        eprintln!("Error: {}", record.message);
    }
}

fn table<T: TableRecord>(records: &[T]) {
    table_rows(T::COLUMNS, records.iter().map(TableRecord::cells));
}
fn table_rows(columns: &[&str], rows: impl Iterator<Item = Vec<String>>) {
    let rows: Vec<_> = rows.collect();
    let widths: Vec<usize> = columns
        .iter()
        .enumerate()
        .map(|(i, c)| {
            rows.iter()
                .map(|r| r[i].len())
                .max()
                .unwrap_or(0)
                .max(c.len())
                + 2
        })
        .collect();
    for row in std::iter::once(columns.iter().map(|s| s.to_string()).collect()).chain(rows) {
        for (i, cell) in row.iter().enumerate() {
            if i + 1 == row.len() {
                print!("{cell}");
            } else {
                print!("{cell:<width$}", width = widths[i]);
            }
        }
        println!();
    }
}
