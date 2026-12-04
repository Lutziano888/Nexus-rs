//! nexus-shot: loads an HTML file without a window and reports parse statistics.
//! Later milestones add PNG output.

use std::process::ExitCode;
use std::time::Instant;

const USAGE: &str = "usage: nexus-shot <file.html> [--dump]";

struct Args {
    path: String,
    dump: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut path = None;
    let mut dump = false;
    for a in std::env::args().skip(1) {
        match a.as_str() {
            "--dump" => dump = true,
            s if s.starts_with("--") => return Err(format!("unknown option {s}\n{USAGE}")),
            _ if path.is_some() => return Err(format!("more than one file given\n{USAGE}")),
            _ => path = Some(a),
        }
    }
    let path = path.ok_or_else(|| USAGE.to_string())?;
    Ok(Args { path, dump })
}

/// WHATWG "binary data byte" sniff on the first 8 KiB: control bytes that never occur
/// in text mean binary. Files with a byte-order mark (e.g. UTF-16) are always text.
fn looks_binary(bytes: &[u8]) -> bool {
    if nexus_dom::encoding_rs::Encoding::for_bom(bytes).is_some() {
        return false;
    }
    bytes[..bytes.len().min(8 * 1024)]
        .iter()
        .any(|&b| matches!(b, 0x00..=0x08 | 0x0B | 0x0E..=0x1A | 0x1C..=0x1F))
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    let bytes = std::fs::read(&args.path).map_err(|e| format!("cannot read {}: {e}", args.path))?;
    if looks_binary(&bytes) {
        return Err("not an HTML/text file".into());
    }

    let start = Instant::now();
    let decoded = nexus_dom::decode_html(&bytes, None);
    let doc = nexus_dom::parse_html(&decoded.text);
    let parse_ms = start.elapsed().as_secs_f64() * 1000.0;
    let ram_mb = nexus_sys::working_set_bytes().unwrap_or(0) as f64 / (1024.0 * 1024.0);

    if args.dump {
        println!("{}", doc.dump());
    }
    println!(
        "nodes={} parse_ms={parse_ms:.1} ram_mb={ram_mb:.1} encoding={}",
        doc.len(),
        decoded.encoding.name()
    );
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if e.starts_with("usage:") {
                eprintln!("{e}");
            } else {
                eprintln!("error: {e}");
            }
            ExitCode::FAILURE
        }
    }
}
