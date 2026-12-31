use super::*;

pub(super) enum Response {
    Accepted,
    Retry,
    Limited(u64),
}
pub(super) trait Provider {
    fn upload(&self, batch: &[Value], consent: &dyn Fn() -> bool) -> Response;
}

pub(super) struct PostHog(&'static str);
impl PostHog {
    pub(super) fn configured() -> Option<Self> {
        if cfg!(any(debug_assertions, test))
            || option_env!("SALEM_POSTHOG_HOST") != Some("https://us.i.posthog.com")
        {
            return None;
        }
        let token = option_env!("SALEM_POSTHOG_TOKEN")?;
        let key = token.strip_prefix("phc_")?;
        ((16..=128).contains(&key.len())
            && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        .then_some(Self(token))
    }
}

impl Provider for PostHog {
    fn upload(&self, batch: &[Value], consent: &dyn Fn() -> bool) -> Response {
        let body = json!({"api_key":self.0,"batch":batch}).to_string();
        request(
            "https://us.i.posthog.com/batch/",
            &body,
            consent,
            Duration::from_secs(7),
        )
        .unwrap_or(Response::Retry)
    }
}

#[cfg(windows)]
const CURL: &str = r"C:\Windows\System32\curl.exe";
#[cfg(not(windows))]
const CURL: &str = "/usr/bin/curl";

pub(super) fn installed() -> bool {
    Path::new(CURL).is_file()
}

fn request(
    url: &str,
    body: &str,
    consent: &dyn Fn() -> bool,
    timeout: Duration,
) -> Result<Response> {
    let scheme = if cfg!(test) && url.starts_with("http://127.0.0.1:") {
        "=http"
    } else {
        "=https"
    };
    ensure!(consent(), "revoked");
    let mut cmd = Command::new(CURL);
    cmd.env_clear().args([
        "-q",
        "--silent",
        "--proto",
        scheme,
        "--connect-timeout",
        "2",
        "--max-time",
        "5",
        "--max-filesize",
        "4096",
        "--max-redirs",
        "0",
        "--header",
        "Content-Type: application/json",
        "--data-binary",
        "@-",
        "--include",
        url,
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Winsock and Schannel need the system directory even in an otherwise
        // clean process. Never inherit proxy or curl configuration variables.
        cmd.env("SystemRoot", r"C:\Windows")
            .env("WINDIR", r"C:\Windows");
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let start = std::time::Instant::now();
    let result = (|| -> Result<Response> {
        ensure!(consent(), "revoked");
        child
            .stdin
            .take()
            .context("stdin")?
            .write_all(body.as_bytes())?;
        loop {
            if !consent() || start.elapsed() > timeout {
                return Ok(Response::Retry);
            }
            if let Some(status) = child.try_wait()? {
                let mut data = String::new();
                child
                    .stdout
                    .take()
                    .context("stdout")?
                    .take(16384)
                    .read_to_string(&mut data)?;
                #[cfg(test)]
                eprintln!(
                    "loopback process exit {:?}, response bytes {}",
                    status.code(),
                    data.len()
                );
                return Ok(parse(&data, status.success()));
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    })();
    let _ = child.kill();
    let _ = child.wait();
    result
}

fn parse(data: &str, success: bool) -> Response {
    // Windows console runtimes can expand CRLF again on stdout.
    let normalized = data.replace("\r\r\n", "\r\n");
    let Some((head, body)) = normalized
        .split_once("\r\n\r\n")
        .or_else(|| normalized.split_once("\n\n"))
    else {
        return Response::Retry;
    };
    let code = head
        .split_ascii_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok());
    match code {
        Some(429) => {
            let delay = head
                .lines()
                .filter_map(|line| line.split_once(':'))
                .find(|(name, _)| name.eq_ignore_ascii_case("retry-after"))
                .and_then(|(_, n)| n.trim().parse::<u64>().ok())
                .unwrap_or(86400);
            Response::Limited(delay)
        }
        Some(200..=299)
            if success
                && crate::strict::parse(body.as_bytes())
                    .is_ok_and(|x| x["status"] == 1 || x["status"] == "Ok") =>
        {
            Response::Accepted
        }
        _ => Response::Retry,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_response() {
        assert!(matches!(
            parse("HTTP/2 200\r\n\r\n{\"status\":\"Ok\"}", true),
            Response::Accepted
        ));
        assert!(matches!(
            parse("HTTP/1.1 200 OK\r\r\n\r\r\n{\"status\":1}", true),
            Response::Accepted
        ));
        assert!(matches!(
            parse("HTTP/2 200\r\n\r\n{\"status\":1}", true),
            Response::Accepted
        ));
        assert!(matches!(
            parse("HTTP/2 429\r\nRetry-After: 4700\r\n\r\n", true),
            Response::Limited(4700)
        ));
        for s in [
            "HTTP/2 302\r\n\r\n{\"status\":1}",
            "HTTP/2 200\r\n\r\n{\"status\":\"Error\"}",
            "HTTP/2 500\r\n\r\n{\"status\":\"Ok\"}",
            "HTTP/2 200\r\n\r\n{}",
            "HTTP/2 200\r\n\r\ninvalid",
        ] {
            assert!(matches!(parse(s, true), Response::Retry));
        }
    }
    #[test]
    fn loopback_http_and_timeout() {
        if !installed() {
            return;
        }
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut buf = [0; 4096];
            let mut body = vec![];
            while !body.ends_with(b"{}") {
                let n = socket.read(&mut buf).unwrap();
                assert!(n > 0);
                body.extend_from_slice(&buf[..n]);
            }
            socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\nConnection: close\r\n\r\n{\"status\":1}").unwrap();
            drop(socket);
            listener
        });
        let result = request(&address, "{}", &|| true, Duration::from_secs(3));

        assert!(matches!(result, Ok(Response::Accepted)));
        // Keep the port open without responding. A slow curl startup can
        // exhaust the timeout before connecting, so never await a second accept.
        let _silent_listener = worker.join().unwrap();
        assert!(matches!(
            request(&address, "{}", &|| true, Duration::from_millis(80)),
            Ok(Response::Retry)
        ));
    }
}
