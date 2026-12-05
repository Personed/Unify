//! Executor limitado exclusivamente para consultas de inventário somente leitura.
//! Não use este encerramento de árvore como cancelamento de transações nativas mutáveis.

use rustix::process::{kill_process_group, Pid, Signal};
use std::{
    env,
    error::Error,
    fmt,
    io::{self, Read},
    path::Path,
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

const SUPERVISORS: &[&str] = &["/usr/bin/setsid", "/bin/setsid"];
const CONTROLLED_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";
const INHERITED_ENVIRONMENT: &[&str] = &[
    "HOME",
    "USER",
    "LOGNAME",
    "XDG_DATA_HOME",
    "XDG_DATA_DIRS",
    "XDG_RUNTIME_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
];

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct QueryLimits {
    pub timeout: Duration,
    pub stdout_limit: usize,
    pub stderr_limit: usize,
}

impl QueryLimits {
    pub const INVENTORY: Self = Self {
        timeout: Duration::from_secs(20),
        stdout_limit: 16 * 1024 * 1024,
        stderr_limit: 1024 * 1024,
    };
}

impl Default for QueryLimits {
    fn default() -> Self {
        Self::INVENTORY
    }
}

#[derive(Debug)]
pub struct QueryOutput {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

#[derive(Debug)]
pub enum QueryError {
    InvalidExecutable {
        executable: String,
    },
    SupervisorUnavailable,
    Spawn {
        executable: String,
        source: io::Error,
    },
    Wait {
        executable: String,
        source: io::Error,
    },
    Read {
        stream: &'static str,
        source: io::Error,
    },
    ReadThreadPanicked {
        stream: &'static str,
    },
    SupervisorProtocol,
    Timeout {
        timeout: Duration,
    },
    OutputLimitExceeded {
        stream: &'static str,
        limit: usize,
        total: u64,
    },
}

impl fmt::Display for QueryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidExecutable { executable } => {
                write!(
                    f,
                    "executável de consulta deve ser um caminho absoluto: {executable}"
                )
            }
            Self::SupervisorUnavailable => {
                write!(f, "supervisor setsid não encontrado em /usr/bin ou /bin")
            }
            Self::Spawn { executable, source } => {
                write!(f, "não foi possível iniciar {executable}: {source}")
            }
            Self::Wait { executable, source } => {
                write!(f, "falha ao aguardar {executable}: {source}")
            }
            Self::Read { stream, source } => {
                write!(f, "falha ao drenar {stream} da consulta: {source}")
            }
            Self::ReadThreadPanicked { stream } => {
                write!(f, "leitor de {stream} da consulta falhou internamente")
            }
            Self::SupervisorProtocol => {
                write!(f, "supervisor da consulta não identificou o processo raiz")
            }
            Self::Timeout { timeout } => {
                write!(f, "consulta excedeu o prazo de {} s", timeout.as_secs())
            }
            Self::OutputLimitExceeded {
                stream,
                limit,
                total,
            } => {
                write!(
                    f,
                    "{stream} da consulta excedeu o limite de {limit} bytes ({total} bytes observados)"
                )
            }
        }
    }
}

impl Error for QueryError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Spawn { source, .. } | Self::Wait { source, .. } | Self::Read { source, .. } => {
                Some(source)
            }
            _ => None,
        }
    }
}

pub fn run_inventory_query(executable: &str, args: &[&str]) -> Result<QueryOutput, QueryError> {
    run_read_query(executable, args, QueryLimits::INVENTORY)
}

pub fn run_read_query(
    executable: &str,
    args: &[&str],
    limits: QueryLimits,
) -> Result<QueryOutput, QueryError> {
    if executable.is_empty() || !Path::new(executable).is_absolute() {
        return Err(QueryError::InvalidExecutable {
            executable: executable.into(),
        });
    }
    let supervisor = SUPERVISORS
        .iter()
        .find(|path| Path::new(path).is_file())
        .ok_or(QueryError::SupervisorUnavailable)?;

    // O shell fixo somente publica o pid líder da sessão e usa exec com os
    // argumentos posicionais intactos; nenhum dado de pacote é interpretado.
    let mut command = Command::new(supervisor);
    command
        .arg("--wait")
        .arg("/bin/sh")
        .arg("-c")
        .arg("printf '%s\\n' \"$$\"; exec \"$@\"")
        .arg("unify-query")
        .arg(executable)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    controlled_environment(&mut command);

    let mut child = command.spawn().map_err(|source| QueryError::Spawn {
        executable: executable.into(),
        source,
    })?;
    let supervisor_pid = Arc::new(PidWatch::new());
    let stdout_limit_hit = Arc::new(AtomicBool::new(false));
    let stderr_limit_hit = Arc::new(AtomicBool::new(false));
    let stdout_thread = thread::spawn({
        let stdout = child.stdout.take().expect("stdout pipeado");
        let limit_hit = Arc::clone(&stdout_limit_hit);
        let supervisor_pid = Arc::clone(&supervisor_pid);
        move || capture_stream(stdout, limits.stdout_limit, limit_hit, Some(supervisor_pid))
    });
    let stderr_thread = thread::spawn({
        let stderr = child.stderr.take().expect("stderr pipeado");
        let limit_hit = Arc::clone(&stderr_limit_hit);
        move || capture_stream(stderr, limits.stderr_limit, limit_hit, None)
    });

    let started = Instant::now();
    let end = loop {
        if let Some(status) = child.try_wait().map_err(|source| QueryError::Wait {
            executable: executable.into(),
            source,
        })? {
            finish_process_tree(&mut child, executable, tree_pid(&supervisor_pid))?;
            break QueryEnd::Exited(status);
        }
        if stdout_limit_hit.load(Ordering::Relaxed) || stderr_limit_hit.load(Ordering::Relaxed) {
            finish_process_tree(&mut child, executable, tree_pid(&supervisor_pid))?;
            break QueryEnd::OutputLimit;
        }
        if started.elapsed() >= limits.timeout {
            finish_process_tree(&mut child, executable, tree_pid(&supervisor_pid))?;
            break QueryEnd::Timeout;
        }
        thread::sleep(Duration::from_millis(5));
    };

    let stdout = stdout_thread
        .join()
        .map_err(|_| QueryError::ReadThreadPanicked { stream: "stdout" })?;
    let stderr = stderr_thread
        .join()
        .map_err(|_| QueryError::ReadThreadPanicked { stream: "stderr" })?;

    if stdout.protocol_error {
        return Err(QueryError::SupervisorProtocol);
    }
    for (stream, capture) in [("stdout", &stdout), ("stderr", &stderr)] {
        if capture.exceeded {
            return Err(QueryError::OutputLimitExceeded {
                stream,
                limit: capture.limit,
                total: capture.total,
            });
        }
    }
    for (stream, capture) in [("stdout", &stdout), ("stderr", &stderr)] {
        if let Some(source) = capture.error.as_ref() {
            return Err(QueryError::Read {
                stream,
                source: io::Error::new(source.kind(), source.to_string()),
            });
        }
    }

    match end {
        QueryEnd::Exited(status) => Ok(QueryOutput {
            status,
            stdout: stdout.bytes,
            stderr: stderr.bytes,
        }),
        QueryEnd::Timeout => Err(QueryError::Timeout {
            timeout: limits.timeout,
        }),
        QueryEnd::OutputLimit => Err(QueryError::OutputLimitExceeded {
            stream: if stdout.exceeded { "stdout" } else { "stderr" },
            limit: if stdout.exceeded {
                stdout.limit
            } else {
                stderr.limit
            },
            total: if stdout.exceeded {
                stdout.total
            } else {
                stderr.total
            },
        }),
    }
}

#[derive(Debug)]
pub struct TransactionOutput {
    pub status: ExitStatus,
    pub log_path: std::path::PathBuf,
}

/// Executa uma transação nativa mutável sem timeout nem encerramento automático.
/// A saída vai para um arquivo em disco para que a morte do serviço não transforme
/// um pipe fechado em interrupção do gerenciador nativo.
pub fn run_native_transaction(
    executable: &str,
    args: &[&str],
    log_path: &Path,
    on_provider_started: impl FnOnce(),
) -> Result<TransactionOutput, QueryError> {
    run_native_transaction_with_environment(executable, args, log_path, &[], on_provider_started)
}

pub fn run_native_transaction_with_environment(
    executable: &str,
    args: &[&str],
    log_path: &Path,
    extra_environment: &[(&str, &str)],
    on_provider_started: impl FnOnce(),
) -> Result<TransactionOutput, QueryError> {
    if executable.is_empty() || !Path::new(executable).is_absolute() {
        return Err(QueryError::InvalidExecutable {
            executable: executable.into(),
        });
    }
    if let Some(parent) = log_path.parent() {
        std::fs::create_dir_all(parent).map_err(|source| QueryError::Spawn {
            executable: executable.into(),
            source,
        })?;
    }
    let stdout = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(log_path)
        .map_err(|source| QueryError::Spawn {
            executable: executable.into(),
            source,
        })?;
    let stderr = stdout.try_clone().map_err(|source| QueryError::Spawn {
        executable: executable.into(),
        source,
    })?;
    let mut command = Command::new(executable);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(stderr);
    controlled_environment(&mut command);
    for (key, value) in extra_environment {
        command.env(key, value);
    }
    let mut child = command.spawn().map_err(|source| QueryError::Spawn {
        executable: executable.into(),
        source,
    })?;
    on_provider_started();
    let status = child.wait().map_err(|source| QueryError::Wait {
        executable: executable.into(),
        source,
    })?;
    Ok(TransactionOutput {
        status,
        log_path: log_path.to_path_buf(),
    })
}

enum QueryEnd {
    Exited(ExitStatus),
    Timeout,
    OutputLimit,
}

fn controlled_environment(command: &mut Command) {
    command.env_clear();
    for key in INHERITED_ENVIRONMENT {
        if let Some(value) = env::var_os(key) {
            command.env(key, value);
        }
    }
    command
        .env("PATH", CONTROLLED_PATH)
        .env("LC_ALL", "C")
        .env("NO_COLOR", "1");
}

struct PidWatch {
    pid: Mutex<Option<i32>>,
    ready: Condvar,
}

impl PidWatch {
    fn new() -> Self {
        Self {
            pid: Mutex::new(None),
            ready: Condvar::new(),
        }
    }

    fn set(&self, pid: i32) {
        *self.pid.lock().expect("pid watch envenenado") = Some(pid);
        self.ready.notify_all();
    }

    fn wait(&self, timeout: Duration) -> Option<i32> {
        let deadline = Instant::now() + timeout;
        let mut guard = self.pid.lock().expect("pid watch envenenado");
        loop {
            if let Some(pid) = *guard {
                return Some(pid);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return None;
            }
            let (new_guard, result) = self
                .ready
                .wait_timeout(guard, remaining)
                .expect("pid watch envenenado");
            guard = new_guard;
            if result.timed_out() {
                return *guard;
            }
        }
    }
}

struct Capture {
    bytes: Vec<u8>,
    total: u64,
    limit: usize,
    exceeded: bool,
    error: Option<io::Error>,
    protocol_error: bool,
}

fn capture_stream(
    mut stream: impl Read,
    limit: usize,
    limit_hit: Arc<AtomicBool>,
    supervisor_pid: Option<Arc<PidWatch>>,
) -> Capture {
    let mut capture = Capture {
        bytes: Vec::new(),
        total: 0,
        limit,
        exceeded: false,
        error: None,
        protocol_error: false,
    };
    let mut header = Vec::new();
    let mut header_pending = supervisor_pid.is_some();
    let mut buffer = [0_u8; 8192];
    loop {
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => {
                let mut data_start = 0;
                if header_pending {
                    let mut header_end = count;
                    for (index, byte) in buffer[..count].iter().enumerate() {
                        if *byte == b'\n' {
                            let pid = std::str::from_utf8(&header)
                                .ok()
                                .and_then(|text| text.parse::<i32>().ok())
                                .filter(|pid| *pid > 0);
                            match (pid, &supervisor_pid) {
                                (Some(pid), Some(target)) => {
                                    target.set(pid);
                                }
                                _ => {
                                    capture.protocol_error = true;
                                    if let Some(target) = &supervisor_pid {
                                        target.set(-1);
                                    }
                                }
                            }
                            header_pending = false;
                            header_end = index + 1;
                            break;
                        }
                        if header.len() >= 32 {
                            capture.protocol_error = true;
                            if let Some(target) = &supervisor_pid {
                                target.set(-1);
                            }
                            header_pending = false;
                            header_end = index + 1;
                            break;
                        }
                        header.push(*byte);
                    }
                    if header_pending {
                        continue;
                    }
                    data_start = header_end;
                }

                let data = &buffer[data_start..count];
                capture.total = capture.total.saturating_add(data.len() as u64);
                let remaining = limit.saturating_sub(capture.bytes.len());
                capture
                    .bytes
                    .extend_from_slice(&data[..data.len().min(remaining)]);
                if capture.total > limit as u64 {
                    capture.exceeded = true;
                    limit_hit.store(true, Ordering::Relaxed);
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => {
                capture.error = Some(error);
                break;
            }
        }
    }
    if header_pending {
        capture.protocol_error = true;
        if let Some(target) = &supervisor_pid {
            target.set(-1);
        }
    }
    capture
}

fn tree_pid(supervisor_pid: &Arc<PidWatch>) -> Option<Pid> {
    supervisor_pid
        .wait(Duration::from_millis(500))
        .filter(|pid| *pid > 0)
        .and_then(Pid::from_raw)
}

fn finish_process_tree(
    child: &mut Child,
    executable: &str,
    tree_pid: Option<Pid>,
) -> Result<(), QueryError> {
    if let Some(pid) = tree_pid {
        let _ = kill_process_group(pid, Signal::KILL);
    }
    let _ = child.kill();
    child.wait().map_err(|source| QueryError::Wait {
        executable: executable.into(),
        source,
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, time::Duration};

    fn limits(timeout: Duration) -> QueryLimits {
        QueryLimits {
            timeout,
            stdout_limit: 4096,
            stderr_limit: 4096,
        }
    }

    #[test]
    fn successful_query_captures_both_streams_with_a_controlled_environment() {
        env::set_var("UNIFY_TEST_ENVIRONMENT_LEAK", "must-not-pass");
        let output = run_read_query("/usr/bin/env", &[], limits(Duration::from_secs(2))).unwrap();
        env::remove_var("UNIFY_TEST_ENVIRONMENT_LEAK");
        assert!(output.status.success());
        let environment = String::from_utf8(output.stdout).unwrap();
        assert!(!environment.contains("UNIFY_TEST_ENVIRONMENT_LEAK"));
        assert!(environment.lines().any(|line| line == "LC_ALL=C"));
        assert!(environment.lines().any(|line| line == "NO_COLOR=1"));
        assert!(environment
            .lines()
            .any(|line| line == format!("PATH={CONTROLLED_PATH}")));

        let output = run_read_query(
            "/bin/sh",
            &["-c", "printf stdout; printf stderr >&2"],
            limits(Duration::from_secs(2)),
        )
        .unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, b"stdout");
        assert_eq!(output.stderr, b"stderr");
    }

    #[test]
    fn failing_query_preserves_its_exit_status_and_stderr() {
        let output = run_read_query(
            "/bin/sh",
            &["-c", "printf failure >&2; exit 7"],
            limits(Duration::from_secs(2)),
        )
        .unwrap();
        assert_eq!(output.status.code(), Some(7));
        assert_eq!(output.stderr, b"failure");
    }

    #[test]
    fn stdout_excess_is_a_typed_error_and_stops_the_query() {
        let error = run_read_query(
            "/bin/sh",
            &["-c", "yes excess"],
            QueryLimits {
                timeout: Duration::from_secs(5),
                stdout_limit: 128,
                stderr_limit: 128,
            },
        )
        .unwrap_err();
        assert!(matches!(
            error,
            QueryError::OutputLimitExceeded {
                stream: "stdout",
                limit: 128,
                ..
            }
        ));
    }

    #[test]
    fn stderr_excess_is_a_typed_error_and_stops_the_query() {
        let error = run_read_query(
            "/bin/sh",
            &["-c", "yes excess >&2"],
            QueryLimits {
                timeout: Duration::from_secs(5),
                stdout_limit: 128,
                stderr_limit: 128,
            },
        )
        .unwrap_err();
        assert!(matches!(
            error,
            QueryError::OutputLimitExceeded {
                stream: "stderr",
                limit: 128,
                ..
            }
        ));
    }

    #[test]
    fn exited_query_does_not_leave_descendants_holding_pipes_open() {
        let directory = tempfile::tempdir().unwrap();
        let pid_file = directory.path().join("descendant-after-exit.pid");
        let script = format!("sleep 30 & echo $! > {}; exit 0", pid_file.display());
        let output = run_read_query(
            "/bin/sh",
            &["-c", script.as_str()],
            limits(Duration::from_secs(2)),
        )
        .unwrap();
        assert!(output.status.success());

        let pid = fs::read_to_string(&pid_file)
            .unwrap()
            .trim()
            .parse::<u32>()
            .unwrap();
        let proc = format!("/proc/{pid}");
        for _ in 0..40 {
            if !Path::new(&proc).exists() {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
        assert!(!Path::new(&proc).exists(), "descendant {pid} survived");
    }

    #[test]
    fn timeout_is_typed_and_kills_descendants_holding_the_process_tree() {
        let directory = tempfile::tempdir().unwrap();
        let pid_file = directory.path().join("descendant.pid");
        let script = format!("sleep 30 & echo $! > {}; wait", pid_file.display());
        let error = run_read_query(
            "/bin/sh",
            &["-c", script.as_str()],
            QueryLimits {
                timeout: Duration::from_millis(100),
                stdout_limit: 128,
                stderr_limit: 128,
            },
        )
        .unwrap_err();
        assert!(matches!(error, QueryError::Timeout { .. }));

        let mut pid = String::new();
        for _ in 0..20 {
            if pid_file.exists() {
                pid = fs::read_to_string(&pid_file).unwrap();
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let pid = pid.trim().parse::<u32>().unwrap();
        let proc = format!("/proc/{pid}");
        for _ in 0..40 {
            if !Path::new(&proc).exists() {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
        assert!(!Path::new(&proc).exists(), "descendant {pid} survived");
    }

    #[test]
    fn relative_executables_are_rejected_before_spawning() {
        let error =
            run_read_query("sh", &["-c", "true"], limits(Duration::from_secs(1))).unwrap_err();
        assert!(matches!(error, QueryError::InvalidExecutable { .. }));
    }

    #[test]
    fn native_transaction_waits_without_timeout_and_preserves_output_in_a_file() {
        let directory = tempfile::tempdir().unwrap();
        let log = directory.path().join("transaction.log");
        let output = run_native_transaction(
            "/bin/sh",
            &["-c", "printf stdout; printf stderr >&2; exit 7"],
            &log,
            || {},
        )
        .unwrap();
        assert_eq!(output.status.code(), Some(7));
        let text = fs::read_to_string(&log).unwrap();
        assert!(text.contains("stdout"));
        assert!(text.contains("stderr"));
    }
}
