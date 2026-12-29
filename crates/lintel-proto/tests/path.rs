use lintel_proto::{PathError, RelPath};

fn rejects(raw: &str, want: PathError) {
    assert_eq!(RelPath::parse(raw), Err(want), "{raw:?}");
}

#[test]
fn accepts_and_canonicalises() {
    for raw in ["a", "a/b/c.txt", ".hidden", "...a", "صور/عيد.jpg", "a b/c"] {
        assert_eq!(RelPath::parse(raw).unwrap().as_str(), raw);
    }
    let p = RelPath::parse(r"a\b/c").unwrap();
    assert_eq!(p.as_str(), "a/b/c");
    assert_eq!(p.components().count(), 3);
    for raw in ["CONSOLE", "com0", "COM10", "lpt", "nul_", "xCON", "a.CON"] {
        assert!(RelPath::parse(raw).is_ok(), "{raw}");
    }
}

#[test]
fn rejects_traversal_and_roots() {
    rejects("", PathError::Empty);
    for raw in ["..", ".", "../a", "a/../b", r"a\..\b", "a/.", "./a"] {
        rejects(raw, PathError::DotComponent);
    }
    for raw in ["/etc", r"\windows", r"\\server\share", r"\\?\C:\x", "//x"] {
        rejects(raw, PathError::Absolute);
    }
    for raw in ["C:", r"C:\x", "c:x", "Z:/x"] {
        rejects(raw, PathError::DrivePrefix);
    }
    rejects("a/b:stream", PathError::Colon);
    rejects("a//b", PathError::EmptyComponent);
    rejects("a/", PathError::EmptyComponent);
}

#[test]
fn rejects_control_characters() {
    for raw in ["a\0b", "\0", "a\nb", "a\u{1f}", "a\u{7f}", "a\u{85}"] {
        rejects(raw, PathError::ControlChar);
    }
}

#[test]
fn rejects_illegal_chars_and_bidi_overrides() {
    for raw in ["a<b", "a>b", "a\"b", "a|b", "a?b", "a*b", "dir/file*.txt"] {
        rejects(raw, PathError::IllegalChar);
    }
    let bidi_cases = [
        "invoice\u{202E}gpj.exe",
        "a\u{202A}b",
        "a\u{202B}b",
        "a\u{202C}b",
        "a\u{202D}b",
        "a\u{2066}b",
        "a\u{2067}b",
        "a\u{2068}b",
        "a\u{2069}b",
        "a\u{200E}b",
        "a\u{200F}b",
        "a\u{061C}b",
    ];
    for raw in bidi_cases {
        rejects(raw, PathError::IllegalChar);
    }
}

#[test]
fn rejects_trailing_dots_and_spaces() {
    for raw in ["a.", "a ", "a./b", "a /b", "...", " ", ".. ", "x/.. ."] {
        rejects(raw, PathError::TrailingDotOrSpace);
    }
}

#[test]
fn rejects_reserved_device_names() {
    let mut names: Vec<String> = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"]
        .map(String::from)
        .to_vec();
    for n in ["1", "2", "3", "4", "5", "6", "7", "8", "9", "¹", "²", "³"] {
        names.push(format!("COM{n}"));
        names.push(format!("LPT{n}"));
    }
    for name in names {
        for raw in [
            name.clone(),
            name.to_lowercase(),
            format!("{name}.txt"),
            format!("{name}.tar.gz"),
            format!("{name} .txt"),
            format!("dir/{name}/file"),
        ] {
            rejects(&raw, PathError::ReservedName);
        }
    }
}

#[test]
fn enforces_length_and_depth() {
    assert!(RelPath::parse(&"a".repeat(255)).is_ok());
    rejects(&"a".repeat(256), PathError::ComponentTooLong);
    // The limit is in bytes: 128 two-byte letters are too long.
    rejects(&"é".repeat(128), PathError::ComponentTooLong);
    assert!(RelPath::parse(&["a"; 64].join("/")).is_ok());
    rejects(&["a"; 65].join("/"), PathError::TooDeep);
}

#[test]
fn debug_and_errors_do_not_leak_the_path() {
    let p = RelPath::parse("private-name.txt").unwrap();
    assert!(!format!("{p:?}").contains("private"));
    let err = RelPath::parse("private-name/..").unwrap_err();
    assert!(!format!("{err} {err:?}").contains("private"));
}
