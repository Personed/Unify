use anyhow::{bail, ensure, Context, Result};
use serde_json::Value;
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    path::Path,
    time::Duration,
};
use unify_core::{Capabilities, Installation, Provider, ProviderId, Scope, Source};

pub const SNAPD_SOCKET: &str = "/run/snapd.socket";
const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

pub struct SnapQuery;

impl SnapQuery {
    pub fn available(&self) -> bool {
        Path::new(SNAPD_SOCKET).exists()
    }
}

impl Provider for SnapQuery {
    fn source(&self) -> Source {
        Source::new(ProviderId::Snap, Scope::System)
    }

    fn capabilities(&self) -> Capabilities {
        crate::native_capabilities(ProviderId::Snap)
    }

    fn discover(&self) -> Result<Vec<Installation>> {
        let body = read_snapd_api(Path::new(SNAPD_SOCKET))?;
        let stdout = std::str::from_utf8(&body).context("resposta snapd não está em UTF-8")?;
        parse_snaps(stdout)
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct SnapdHttpResponse {
    pub status_code: u16,
    pub body: Vec<u8>,
}

pub fn snapd_api_request(
    socket_path: &Path,
    method: &str,
    path: &str,
    body: Option<&[u8]>,
) -> Result<SnapdHttpResponse> {
    ensure!(
        matches!(method, "GET" | "POST"),
        "método snapd não permitido"
    );
    ensure!(
        path.starts_with("/v2/") && path.len() <= 2048 && !path.chars().any(char::is_control),
        "caminho snapd inválido"
    );
    let mut socket = UnixStream::connect(socket_path)
        .with_context(|| format!("socket snapd {}", socket_path.display()))?;
    socket.set_read_timeout(Some(Duration::from_secs(10)))?;
    socket.set_write_timeout(Some(Duration::from_secs(10)))?;
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nUser-Agent: unify/0.1\r\nAccept: application/json\r\nConnection: close\r\n"
    );
    if let Some(body) = body {
        ensure!(body.len() <= 64 * 1024, "requisição snapd excede 64 KiB");
        request.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        ));
    }
    request.push_str("\r\n");
    socket.write_all(request.as_bytes())?;
    if let Some(body) = body {
        socket.write_all(body)?;
    }
    let mut raw = Vec::new();
    let mut buffer = [0_u8; 8192];
    loop {
        let read = socket.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        ensure!(
            raw.len() + read <= MAX_RESPONSE_BYTES,
            "resposta snapd excede 16 MiB"
        );
        raw.extend_from_slice(&buffer[..read]);
    }
    parse_http_response_full(&raw)
}

fn read_snapd_api(socket_path: &Path) -> Result<Vec<u8>> {
    let response = snapd_api_request(socket_path, "GET", "/v2/snaps", None)?;
    ensure!(
        response.status_code == 200,
        "snapd respondeu HTTP {}",
        response.status_code
    );
    Ok(response.body)
}

fn parse_http_response_full(raw: &[u8]) -> Result<SnapdHttpResponse> {
    let header_end = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .context("resposta snapd sem cabeçalho HTTP")?;
    let header = std::str::from_utf8(&raw[..header_end]).context("cabeçalho snapd inválido")?;
    let mut lines = header.lines();
    let status = lines.next().context("resposta snapd sem status")?;
    let status_code = status
        .split_ascii_whitespace()
        .nth(1)
        .and_then(|value| value.parse::<u16>().ok())
        .context("resposta snapd sem código HTTP")?;
    let mut chunked = false;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("transfer-encoding")
                && value.trim().eq_ignore_ascii_case("chunked")
            {
                chunked = true;
            }
        }
    }
    let body = &raw[header_end + 4..];
    let body = if chunked {
        decode_chunked(body)?
    } else {
        ensure!(
            body.len() <= MAX_RESPONSE_BYTES,
            "corpo snapd excede 16 MiB"
        );
        body.to_vec()
    };
    Ok(SnapdHttpResponse { status_code, body })
}

fn decode_chunked(input: &[u8]) -> Result<Vec<u8>> {
    let mut output = Vec::new();
    let mut cursor = 0_usize;
    loop {
        let line_end = input[cursor..]
            .windows(2)
            .position(|window| window == b"\r\n")
            .context("chunk snapd sem tamanho")?
            + cursor;
        let size_text = std::str::from_utf8(&input[cursor..line_end])?;
        let size_text = size_text.split(';').next().unwrap_or_default();
        let size =
            usize::from_str_radix(size_text, 16).context("tamanho de chunk snapd inválido")?;
        cursor = line_end + 2;
        if size == 0 {
            ensure!(
                input.len() >= cursor + 2 && &input[cursor..cursor + 2] == b"\r\n",
                "chunk final snapd truncado"
            );
            return Ok(output);
        }
        ensure!(input.len() >= cursor + size + 2, "chunk snapd truncado");
        ensure!(
            output.len() + size <= MAX_RESPONSE_BYTES,
            "corpo snapd excede 16 MiB"
        );
        output.extend_from_slice(&input[cursor..cursor + size]);
        cursor += size;
        ensure!(
            &input[cursor..cursor + 2] == b"\r\n",
            "chunk snapd sem terminador"
        );
        cursor += 2;
    }
}

pub fn parse_snaps(input: &str) -> Result<Vec<Installation>> {
    let response: Value = serde_json::from_str(input).context("JSON snapd inválido")?;
    ensure!(
        response.get("type").and_then(Value::as_str) == Some("sync")
            && response.get("status-code").and_then(Value::as_u64) == Some(200),
        "resposta snapd não é uma listagem sync bem-sucedida"
    );
    let entries = response
        .get("result")
        .and_then(Value::as_array)
        .context("resposta snapd sem lista result")?;
    entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let entry = entry
                .as_object()
                .with_context(|| format!("snap {} não é objeto", index + 1))?;
            let name = required_string(entry.get("name"), "name", index)?;
            let version = required_string(entry.get("version"), "version", index)?;
            let revision = match entry.get("revision") {
                Some(Value::String(value)) if !value.is_empty() => value.clone(),
                Some(Value::Number(value)) => value.to_string(),
                _ => bail!("snap {} sem revisão válida", index + 1),
            };
            let tracking = entry
                .get("tracking-channel")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .or_else(|| {
                    entry
                        .get("channel")
                        .and_then(Value::as_str)
                        .filter(|value| !value.is_empty())
                })
                .unwrap_or("local")
                .to_owned();
            ensure!(
                !name.chars().any(char::is_control)
                    && !version.chars().any(char::is_control)
                    && !revision.chars().any(char::is_control)
                    && !tracking.chars().any(char::is_control),
                "snap {} contém caracteres de controle",
                index + 1
            );
            let mut install = Installation::new(
                ProviderId::Snap,
                Scope::System,
                &name,
                &format!("{name}@{revision}"),
            );
            install.version = Some(version);
            install.origin = Some(tracking);
            Ok(install)
        })
        .collect()
}

fn required_string(value: Option<&Value>, field: &str, index: usize) -> Result<String> {
    match value {
        Some(Value::String(value)) if !value.is_empty() => Ok(value.clone()),
        _ => bail!("snap {} sem campo válido {field}", index + 1),
    }
}

#[cfg(test)]
mod tests {
    use super::{decode_chunked, parse_http_response_full};

    #[test]
    fn decodes_chunked_snapd_response() {
        let raw = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nabcd\r\n3\r\nefg\r\n0\r\n\r\n";
        assert_eq!(parse_http_response_full(raw).unwrap().body, b"abcdefg");
        assert_eq!(decode_chunked(b"0\r\n\r\n").unwrap(), b"");
    }
}
