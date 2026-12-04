#[test]
fn systemd_unit_defines_state_restart_and_hardening_boundaries() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../systemd/unifyd.service");
    let unit = std::fs::read_to_string(path).unwrap();
    for directive in [
        "ExecStart=/usr/bin/unifyd",
        "Restart=on-failure",
        "StateDirectory=unify",
        "StateDirectoryMode=0750",
        "LogsDirectory=unify",
        "UMask=0077",
        "NoNewPrivileges=true",
        "ProtectSystem=strict",
        "ProtectHome=true",
        "LimitNOFILE=1024",
        "TimeoutStopSec=15s",
    ] {
        assert!(unit.contains(directive), "missing {directive}");
    }
}
