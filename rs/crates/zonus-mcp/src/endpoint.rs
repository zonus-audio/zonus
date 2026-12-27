//! Client for the local agent endpoint. Dropping a call closes its connection.

use std::{io, path::Path, time::Duration};

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::time::timeout;
use zonus_agent_protocol::{Call, ENDPOINT_DIR, PROTOCOL_VERSION, Reply, Request, TOKEN_FILE};

const IO_TIMEOUT: Duration = Duration::from_secs(3);
// The app allows 120 seconds for the request, plus time to deliver the reply.
const REPLY_TIMEOUT: Duration = Duration::from_secs(125);

pub(crate) async fn call(settings: &Path, request: Request) -> io::Result<Reply> {
    let endpoint = settings.join(ENDPOINT_DIR);
    let probe = matches!(request, Request::Probe(_));
    let mut socket = timeout(IO_TIMEOUT, async {
        let token = tokio::fs::read_to_string(endpoint.join(TOKEN_FILE)).await?;
        let mut socket = connect(&endpoint).await?;
        let mut line = serde_json::to_vec(&Call {
            protocol_version: PROTOCOL_VERSION,
            token: Some(token.trim_end().to_owned()),
            request,
        })?;
        line.push(b'\n');
        socket.write_all(&line).await?;
        Ok::<_, io::Error>(socket)
    })
    .await
    .map_err(io::Error::from)
    .and_then(|result| result)
    .map_err(|error| io::Error::new(error.kind(), format!(
        "Cannot connect to the local Zonus endpoint: {error}. Open Zonus and turn on Settings > AI Assistance > Local agent endpoint."
    )))?;

    let mut line = String::new();
    let wait = if probe { IO_TIMEOUT } else { REPLY_TIMEOUT };
    timeout(wait, BufReader::new(&mut socket).read_line(&mut line)).await??;
    if !line.ends_with('\n') {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "Zonus closed the connection before replying",
        ));
    }
    Ok(serde_json::from_str(&line)?)
}

#[cfg(unix)]
async fn connect(dir: &Path) -> io::Result<tokio::net::UnixStream> {
    tokio::net::UnixStream::connect(dir.join(zonus_agent_protocol::UNIX_SOCKET)).await
}

#[cfg(windows)]
async fn connect(dir: &Path) -> io::Result<tokio::net::windows::named_pipe::NamedPipeClient> {
    use tokio::net::windows::named_pipe::ClientOptions;
    use windows_sys::Win32::Foundation::ERROR_PIPE_BUSY;
    use windows_sys::Win32::Storage::FileSystem::SECURITY_IDENTIFICATION;

    let address =
        tokio::fs::read_to_string(dir.join(zonus_agent_protocol::WINDOWS_ADDRESS_FILE)).await?;
    let address = address.trim_end();
    if !address
        .strip_prefix(r"\\.\pipe\zonus-agent-")
        .is_some_and(|id| id.len() == 64 && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid local Zonus pipe address",
        ));
    }
    loop {
        match ClientOptions::new()
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(address)
        {
            Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            result => return result,
        }
    }
}
