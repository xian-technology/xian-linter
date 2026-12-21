use std::{
    env,
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, Read},
    process::ExitCode,
};

use xian_linter::{ContractName, LintMode, LintResponse, lint, server, source_size_diagnostic};

const USAGE: &str =
    "Usage: xian-linter [serve | check [FILE|-] [--mode PROFILE] [--contract-name NAME]]";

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
    let CheckOptions {
        path,
        mode,
        contract,
    } = check_options(args)?;
    let source = read_source(path.unwrap_or_else(|| OsStr::new("-")))?;
    let diagnostics = match source_size_diagnostic(source.len()) {
        Some(diagnostic) => vec![diagnostic],
        None => lint(
            std::str::from_utf8(&source).map_err(|_| "Source must be valid UTF-8")?,
            mode.unwrap_or_default(),
            None,
            contract.as_ref(),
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

#[derive(Default)]
struct CheckOptions<'a> {
    path: Option<&'a OsStr>,
    mode: Option<LintMode>,
    contract: Option<ContractName>,
}

fn check_options<'a>(
    mut args: impl Iterator<Item = &'a OsStr>,
) -> Result<CheckOptions<'a>, CliError> {
    let mut options = CheckOptions::default();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--mode") => set_once(&mut options.mode, &mut args)?,
            Some("--contract-name") => set_once(&mut options.contract, &mut args)?,
            _ if options.path.is_none() && is_input_path(arg) => options.path = Some(arg),
            _ => return Err(USAGE.into()),
        }
    }
    Ok(options)
}

/// Parse an option's value; giving an option twice is a usage error.
fn set_once<'a, T>(
    slot: &mut Option<T>,
    args: &mut impl Iterator<Item = &'a OsStr>,
) -> Result<(), CliError>
where
    T: std::str::FromStr<Err: std::error::Error + Send + Sync + 'static>,
{
    let value = args.next().and_then(OsStr::to_str);
    let (Some(value), None) = (value, &slot) else {
        return Err(USAGE.into());
    };
    *slot = Some(value.parse()?);
    Ok(())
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
