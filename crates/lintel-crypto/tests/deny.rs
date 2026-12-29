//! `cargo-deny` is not always installed, so guard the offline bans here too.

#[test]
fn deny_toml_keeps_the_offline_bans() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../deny.toml");
    let text = std::fs::read_to_string(path).unwrap();
    for name in [
        "hyper-rustls",
        "rustls-platform-verifier",
        "openssl-sys",
        "curl-sys",
        "hickory-client",
        "hickory-proto",
        "trust-dns-client",
        "dns-lookup",
        "minreq",
        "sentry-core",
        "opentelemetry-otlp",
    ] {
        let ban = format!("{{ crate = \"{name}\" }}");
        assert!(text.contains(&ban), "{name} is not banned");
    }
    for setting in ["unmaintained = \"all\"", "unsound = \"all\""] {
        assert!(text.contains(setting), "missing {setting}");
    }
}
