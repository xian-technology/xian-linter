use std::{
    env,
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, Read},
    process::ExitCode,
};

use xian_linter::{LintMode, LintResponse, lint, server, source_size_diagnostic};

const USAGE: &str = "Usage: xian-linter [serve | check [FILE|-] [--mode PROFILE]]";

fn main() -> ExitCode {
    match run(&env::args_os().skip(1).collect::<Vec<_>>()) {
        Ok(status) => status,
        Err(error) => {
            eprintln!("xian-linter: {error}");
            ExitCode::from(2)
        }
    }
}

type CliResult = Result<ExitCode, CliError>;

fn run(args: &[OsString]) -> CliResult {
    match args.first().and_then(|arg| arg.to_str()) {
        None if args.is_empty() => server::run().map(|()| ExitCode::SUCCESS),
        Some("serve") if args.len() == 1 => server::run().map(|()| ExitCode::SUCCESS),
        Some("--help" | "-h") | Some("check")
            if args.iter().any(|arg| arg == "--help" || arg == "-h") =>
        {
            println!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        Some("check") => check(args[1..].iter().map(OsString::as_os_str)),
        Some("--version" | "-V") if args.len() == 1 => {
            println!("xian-linter {}", env!("CARGO_PKG_VERSION"));
            Ok(ExitCode::SUCCESS)
        }
        _ => Err(USAGE.into()),
    }
}

fn check<'a>(args: impl Iterator<Item = &'a OsStr>) -> CliResult {
    let (path, mode) = check_options(args)?;
    let source = read_source(path)?;
    let diagnostics = match source_size_diagnostic(source.len()) {
        Some(diagnostic) => vec![diagnostic],
        None => lint(
            std::str::from_utf8(&source).map_err(|_| "Source must be valid UTF-8")?,
            mode,
            None,
        ),
    };
    let response = LintResponse::from(diagnostics);
    println!("{}", serde_json::to_string(&response)?);
    Ok(if response.success {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

type CliError = Box<dyn std::error::Error + Send + Sync>;

fn check_options<'a>(
    mut args: impl Iterator<Item = &'a OsStr>,
) -> Result<(&'a OsStr, LintMode), CliError> {
    let mut path = None;
    let mut mode = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--mode") if mode.is_none() => {
                let value = args.next().and_then(OsStr::to_str).ok_or(USAGE)?;
                mode = Some(value.parse()?);
            }
            _ if path.is_none() && is_input_path(arg) => path = Some(arg),
            _ => return Err(USAGE.into()),
        }
    }
    Ok((
        path.unwrap_or_else(|| OsStr::new("-")),
        mode.unwrap_or_default(),
    ))
}

fn is_input_path(arg: &OsStr) -> bool {
    arg == "-" || !arg.as_encoded_bytes().starts_with(b"-")
}

fn read_source(path: &OsStr) -> io::Result<Vec<u8>> {
    // Read one byte past the compiler's limit so lint still reports its own diagnostic.
    let reader: Box<dyn Read> = if path == "-" {
        Box::new(io::stdin().lock())
    } else {
        Box::new(File::open(path)?)
    };
    let mut bytes = Vec::new();
    reader
        .take(xian_compiler_core::MAX_SOURCE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}
