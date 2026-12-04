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
        "PrivateTmp=false",
        "ProtectSystem=false",
        "ProtectHome=false",
        "LimitNOFILE=1024",
        "TimeoutStopSec=15s",
        "KillMode=process",
    ] {
        assert!(unit.contains(directive), "missing {directive}");
    }
    assert!(
        !unit.contains("User=root"),
        "User=root remove CAP_SETUID necessário ao sandbox de download do Pacman; root é o padrão do systemd"
    );
}
