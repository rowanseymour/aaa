//! Makes a map from a description of it.

use std::process::ExitCode;

const USAGE: &str = "usage: makemap <description.toml> <map.rmp>

Makes the map a description says, every section written from it alone.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [from, to] = &args[..] else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let made = std::fs::read_to_string(from)
        .map_err(|e| e.to_string())
        .and_then(|text| tgmap::described::Description::parse(&text))
        .and_then(|d| d.make())
        .and_then(|map| map.save(to).map_err(|e| e.to_string()));
    match made {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{from}: {e}");
            ExitCode::FAILURE
        }
    }
}
