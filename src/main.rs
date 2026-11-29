use std::{
    env,
    fs::File,
    io::{self, Read},
    path::Path,
    process::ExitCode,
};

use xian_linter::{LintMode, LintResponse, lint, server};

const USAGE: &str = "Usage: xian-linter [serve | check [FILE|-] [--mode PROFILE]]";

fn main() -> ExitCode {
    match run(env::args().skip(1).collect::<Vec<_>>().as_slice()) {
        Ok(status) => status,
        Err(error) => {
            eprintln!("xian-linter: {error}");
            ExitCode::from(2)
        }
    }
}

type CliResult = Result<ExitCode, CliError>;

fn run(args: &[String]) -> CliResult {
    match args.first().map(String::as_str) {
        None => server::run().map(|()| ExitCode::SUCCESS),
        Some("serve") if args.len() == 1 => server::run().map(|()| ExitCode::SUCCESS),
        Some("--help" | "-h") | Some("check")
            if args
                .iter()
                .any(|arg| matches!(arg.as_str(), "--help" | "-h")) =>
        {
            println!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        Some("check") => check(args[1..].iter().map(String::as_str)),
        Some("--version" | "-V") if args.len() == 1 => {
            println!("xian-linter {}", env!("CARGO_PKG_VERSION"));
            Ok(ExitCode::SUCCESS)
        }
        _ => Err(USAGE.into()),
    }
}

fn check<'a>(args: impl Iterator<Item = &'a str>) -> CliResult {
    let (path, mode) = check_options(args)?;
    let source = read_source(path)?;
    let response = LintResponse::from(lint(&source, mode, None));
    println!("{}", serde_json::to_string(&response)?);
    Ok(if response.success {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

type CliError = Box<dyn std::error::Error + Send + Sync>;

fn check_options<'a>(
    mut args: impl Iterator<Item = &'a str>,
) -> Result<(&'a str, LintMode), CliError> {
    let mut path = None;
    let mut mode = None;
    while let Some(arg) = args.next() {
        match arg {
            "--mode" if mode.is_none() => mode = Some(args.next().ok_or(USAGE)?.parse()?),
            _ if path.is_none() && is_input_path(arg) => path = Some(arg),
            _ => return Err(USAGE.into()),
        }
    }
    Ok((path.unwrap_or("-"), mode.unwrap_or_default()))
}

fn is_input_path(arg: &str) -> bool {
    arg == "-" || !arg.starts_with('-')
}

fn read_source(path: &str) -> io::Result<String> {
    // Read one byte past the compiler's limit so lint still reports its own diagnostic.
    let reader: Box<dyn Read> = if path == "-" {
        Box::new(io::stdin().lock())
    } else {
        Box::new(File::open(Path::new(path))?)
    };
    let mut bytes = Vec::new();
    reader
        .take(xian_compiler_core::MAX_SOURCE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
