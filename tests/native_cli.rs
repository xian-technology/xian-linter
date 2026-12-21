use std::{
    io::Write,
    process::{Command, Output, Stdio},
};

use serde_json::Value;

fn invoke(args: &[&str], input: impl AsRef<[u8]>) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_xian-linter"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_ref())
        .unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn check_rejects_invalid_utf8() {
    let result = invoke(&["check"], b"@export\ndef f():\n    return '\xff'\n");
    assert_eq!(result.status.code(), Some(2));
    assert!(result.stdout.is_empty());
    assert!(String::from_utf8_lossy(&result.stderr).contains("UTF-8"));
}

#[test]
fn check_reports_findings_and_respects_profile() {
    let source = "@export\ndef f(value: float):\n    return value\n";
    let result = invoke(&["check"], source);
    assert_eq!(result.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["success"], false);
    assert!(
        report["errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|error| error["code"] == "xian.lint.E014")
    );

    let result = invoke(&["check", "-", "--mode", "xian_vm_v1"], source);
    assert_eq!(result.status.code(), Some(0), "{result:?}");
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["errors"].as_array().unwrap().len(), 0);
}

#[test]
fn help_version_and_invalid_usage_have_distinct_exit_status() {
    assert!(invoke(&["--help"], "").status.success());
    assert!(invoke(&["--version"], "").status.success());
    let result = invoke(&["check", "--mode", "unsupported"], "");
    assert_eq!(result.status.code(), Some(2));
    assert!(result.stdout.is_empty());
    assert!(String::from_utf8_lossy(&result.stderr).contains("Unsupported lint mode"));
}

#[test]
fn check_reports_a_self_import_only_for_the_named_contract() {
    let source = "import con_self\n\n@export\ndef f():\n    return con_self.f()\n";
    let result = invoke(&["check", "-", "--contract-name", "con_self"], source);
    assert_eq!(result.status.code(), Some(1), "{result:?}");
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    let codes: Vec<_> = report["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|error| error["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes, ["xian.lint.E027"]);

    assert_eq!(invoke(&["check"], source).status.code(), Some(0));

    let result = invoke(&["check", "--contract-name", "Con_Self"], source);
    assert_eq!(result.status.code(), Some(2));
    assert!(result.stdout.is_empty());
    assert!(String::from_utf8_lossy(&result.stderr).contains("Invalid contract name 'Con_Self'"));
    for args in [
        &["check", "--contract-name"][..],
        &[
            "check",
            "--contract-name",
            "con_a",
            "--contract-name",
            "con_b",
        ],
        &["check", "--mode", "xian_vm_v2", "--mode", "xian_vm_v2"],
    ] {
        assert_eq!(invoke(args, source).status.code(), Some(2), "{args:?}");
    }
}

#[cfg(unix)]
#[test]
fn check_handles_native_paths_that_are_not_utf8() {
    use std::{ffi::OsStr, fs::File, os::unix::ffi::OsStrExt, path::Path};

    let executable = Path::new(env!("CARGO_BIN_EXE_xian-linter"));
    let path = executable.join(OsStr::from_bytes(b"contract-\xff.py"));
    let read_error = File::open(&path).unwrap_err();
    let result = Command::new(executable)
        .arg("check")
        .arg(path)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(2), "{result:?}");
    assert!(result.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&result.stderr).trim_end(),
        format!("xian-linter: {read_error}")
    );
}

#[test]
fn bare_command_listens_on_loopback_and_serves_http() {
    use std::{
        io::{BufRead, BufReader, Read},
        net::TcpStream,
        sync::mpsc,
        thread,
        time::Duration,
    };

    let mut process = Command::new(env!("CARGO_BIN_EXE_xian-linter"))
        .env_remove("XIAN_LINTER_HOST")
        .env_remove("XIAN_LINTER_CORS_ORIGINS")
        .env("XIAN_LINTER_PORT", "0")
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Kill the child if a failed assertion would otherwise leave it running.
    struct Server(std::process::Child);
    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let stderr = process.stderr.take().unwrap();
    let mut server = Server(process);
    let (address, waiting) = mpsc::channel();
    thread::spawn(move || {
        let mut startup = String::new();
        BufReader::new(stderr).read_line(&mut startup).unwrap();
        address.send(startup).unwrap();
    });
    let startup = waiting.recv_timeout(Duration::from_secs(5)).unwrap();
    let socket = startup
        .trim()
        .strip_prefix("Xian linter listening on http://")
        .unwrap();
    assert!(socket.starts_with("127.0.0.1:"), "{socket}");
    let mut stream = TcpStream::connect(socket).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let source = "@export\ndef f():\n    return 1\n";
    write!(stream, "POST /lint HTTP/1.1\r\nHost: {socket}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{source}", source.len()).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let (head, body) = response.split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("HTTP/1.1 200 OK"));
    assert_eq!(
        serde_json::from_str::<Value>(body).unwrap(),
        serde_json::json!({"success": true, "errors": []})
    );
    #[cfg(unix)]
    {
        assert!(
            Command::new("kill")
                .args(["-TERM", &server.0.id().to_string()])
                .status()
                .unwrap()
                .success()
        );
        assert!(server.0.wait().unwrap().success());
    }
    #[cfg(not(unix))]
    server.0.kill().unwrap();
}
