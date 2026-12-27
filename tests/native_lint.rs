use xian_linter::{ContractName, LintMode, lint};

#[test]
fn native_api_reports_compiler_errors_and_name_warnings() {
    let diagnostics = lint("class Bad:\n    pass\n", LintMode::default(), None, None);
    assert_eq!(
        diagnostics[0].code,
        "xian.syntax.unsupported_statement.class_def"
    );

    let diagnostics = lint(
        "@export\ndef f():\n    return ('雪', missing_name)\n",
        LintMode::default(),
        None,
        None,
    );
    let [warning] = diagnostics.as_slice() else {
        panic!("expected one warning: {diagnostics:?}");
    };
    assert_eq!(warning.code, "W001");
    assert_eq!(warning.message, "undefined name 'missing_name'");
    let position = warning.position.as_ref().unwrap();
    assert_eq!((position.line, position.col, position.end_col), (3, 17, 17));
}

#[test]
fn compiler_diagnostics_point_into_the_submitted_text() {
    let source = "@export\ndef ping():\n    return 1\n\n# Keep this note.\n\n\n@export\ndef ping():\n    return 2\n";
    let diagnostics = lint(source, LintMode::V2, None, None);
    let diagnostic = diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "xian.ir.lowering_error")
        .expect("the duplicate definition should be rejected");
    let position = diagnostic.position.as_ref().expect("diagnostic position");
    assert_eq!((position.line, position.col, position.end_line), (9, 0, 10));
}

#[test]
fn unexpected_eof_marks_a_point_in_the_source() {
    let diagnostics = lint("雪 = (", LintMode::V2, None, None);
    let diagnostic = diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "xian.syntax.parse_error")
        .expect("the incomplete expression should be rejected");
    let position = diagnostic.position.as_ref().expect("diagnostic position");
    assert_eq!(
        (
            position.line,
            position.col,
            position.end_line,
            position.end_col
        ),
        (1, 5, 1, 5)
    );
}

#[test]
fn contract_helper_is_a_default_builtin() {
    let source = "@export\ndef info():\n    return Contract.get_info('currency')\n";
    for mode in LintMode::ALL {
        assert!(lint(source, mode, None, None).is_empty(), "{mode:?}");
    }

    let warnings = lint(source, LintMode::V2, Some(&["export"]), None);
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].message, "undefined name 'Contract'");
}

#[test]
fn numeric_helpers_are_default_builtins_only_in_v2() {
    let source = "@export\ndef f():\n    return sqrt(4)\n";
    assert!(lint(source, LintMode::V2, None, None).is_empty());

    for mode in [LintMode::V1, LintMode::Python] {
        assert!(lint(source, mode, None, None).iter().any(|diagnostic| {
            diagnostic.code == "W001" && diagnostic.message == "undefined name 'sqrt'"
        }));
    }
}

#[test]
fn current_profile_reports_public_names_unavailable_to_transactions() {
    for (source, name) in [
        ("@export\ndef _total():\n    return 1\n", "_total"),
        (
            "@export\ndef total(*, _amount: int):\n    return 1\n",
            "_amount",
        ),
    ] {
        let diagnostics = lint(source, LintMode::V2, None, None);
        let [diagnostic] = diagnostics.as_slice() else {
            panic!("expected one ABI diagnostic for {source}: {diagnostics:?}");
        };
        assert_eq!(diagnostic.code, "xian.lint.E025");
        assert!(diagnostic.message.contains(name), "{diagnostic:?}");
        assert!(diagnostic.position.is_some());

        for mode in [LintMode::V1, LintMode::Python] {
            assert!(lint(source, mode, None, None).is_empty());
        }
    }
}

#[test]
fn every_profile_enforces_the_shared_compiler_limits() {
    let limits = xian_compiler_core::compiler_limits();
    let cases = [
        (
            "xian.limit.source_bytes",
            "a".repeat(limits.max_source_bytes + 1),
        ),
        (
            "xian.limit.tokens",
            "a=0\n".repeat(limits.max_tokens / 4 + 1),
        ),
        (
            "xian.limit.logical_line_tokens",
            format!(
                "value = {}True\n",
                "not ".repeat(limits.max_logical_line_tokens)
            ),
        ),
        (
            "xian.limit.syntax_nodes",
            "a=0\n".repeat(limits.max_syntax_nodes / 3 + 1),
        ),
        (
            "xian.limit.syntax_depth",
            format!(
                "@export\ndef value():\n    return {}True\n",
                "not ".repeat(limits.max_syntax_depth)
            ),
        ),
    ];
    for mode in LintMode::ALL {
        for (code, source) in &cases {
            let errors = lint(source, mode, None, None);
            assert_eq!(
                errors
                    .iter()
                    .map(|error| error.code.as_str())
                    .collect::<Vec<_>>(),
                [*code]
            );
        }
    }
}

#[test]
fn warnings_cover_unused_bindings_and_respect_the_exact_whitelist() {
    let source = "import currency\n\n@export\ndef f():\n    unused = 1\n    return my_helper + my_helper_other  # noqa\n";
    let errors = lint(source, LintMode::V2, Some(&["export", "my_helper"]), None);
    let warnings: Vec<_> = errors
        .iter()
        .filter(|error| error.code == "W001")
        .map(|warning| warning.message.as_str())
        .collect();
    assert_eq!(
        warnings,
        [
            "'currency' imported but unused",
            "local variable 'unused' is assigned to but never used",
            "undefined name 'my_helper_other'",
        ]
    );
}

/// A contract with `body` outside its only function.
fn load_diagnostics(body: &str) -> Vec<(String, String)> {
    let source = format!("{body}\n@export\ndef ping():\n    return 1\n");
    lint(&source, LintMode::V2, Some(&[]), None)
        .into_iter()
        .filter(|error| error.code.starts_with("XVM"))
        .map(|error| (error.code, error.message))
        .collect()
}

#[test]
fn a_contract_that_cannot_load_is_reported() {
    for (body, reason) in [
        ("rate = 1 // 0\n", "division by zero"),
        (
            "def f(a: int = 1 // 0):\n    return a\n",
            "division by zero",
        ),
        (
            "started = 0\ndef since():\n    return now\n\nrate = 1 // 0\n",
            "division by zero",
        ),
        ("Bad = LogEvent('Bad', {'x': {'type': list}})\n", "type"),
    ] {
        let diagnostics = load_diagnostics(body);
        let [(code, message)] = diagnostics.as_slice() else {
            panic!("expected one load diagnostic for {body}: {diagnostics:?}");
        };
        assert_eq!(code, "XVM003");
        assert!(message.contains(reason), "{message}");
    }
}

#[test]
fn what_only_a_chain_or_a_long_run_decides_is_not_reported() {
    for body in [
        "started = now\nyear = now.year\nfounder = ctx.caller\nassert block_num > 0\n",
        "assert chain_id == 'xian-1'\n",
        "assert ctx.caller == 'founder'\n",
        "assert now > datetime.datetime(2100, 1, 1)\n",
        "def height():\n    return block_num\n\ndef left():\n    return 100 // (height() - 1)\n\nrate = left()\n",
        "def f(a: int = 100 // (block_num - 1)):\n    return a\n",
        "price = Variable()\nassert price.get() == 5\n",
        "import con_other\nassert con_other.ready() == 5\n",
        "rate = 0\nwhile True:\n    rate += 1\n",
        "big = [0] * 10000\nwhile True:\n    big = sorted(big)\n",
    ] {
        assert_eq!(load_diagnostics(body), [], "{body}");
    }
}

#[test]
fn a_named_contract_cannot_import_itself() {
    let source = "import con_self\n\n@export\ndef f():\n    return con_self.f()\n";
    let self_imports = |name: Option<&ContractName>| {
        lint(source, LintMode::V2, None, name)
            .into_iter()
            .filter(|error| error.code == "xian.lint.E027")
            .map(|error| error.message)
            .collect::<Vec<_>>()
    };
    let named: ContractName = "con_self".parse().unwrap();
    assert_eq!(
        self_imports(Some(&named)),
        ["Contract 'con_self' cannot import itself"]
    );
    assert!(self_imports(None).is_empty());
    let other: ContractName = "con_other".parse().unwrap();
    assert!(self_imports(Some(&other)).is_empty());
}

#[test]
fn contract_names_follow_the_deployment_rule() {
    for name in ["a", "con_x_9", &"c".repeat(64)] {
        assert_eq!(name.parse::<ContractName>().unwrap().as_str(), name);
    }
    for name in [
        "",
        "Con_x",
        "1con",
        "_con",
        "con-x",
        "con_é",
        &"c".repeat(65),
    ] {
        let error = name.parse::<ContractName>().unwrap_err().to_string();
        assert_eq!(
            error,
            format!(
                "Invalid contract name '{name}': contract names are 1 to 64 lowercase ASCII \
                 letters, digits or underscores and start with a letter"
            )
        );
    }
}
