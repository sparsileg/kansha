//! The three requests Kansha ever makes, prices (PRC-040), exchange
//! rates (REG-036), and the latest version when asked for (UI-077):
//! blocking HTTPS, 15 seconds each at most. Only this shell touches the
//! network (SECU-070); the core parses the replies.

use std::time::Duration;

/// What a server answered: its HTTP status, and the text.
#[derive(Debug, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub body: String,
}

/// Reuse one agent for several requests to the same server. It asks over
/// https alone, also where an answer sends the request on (SECU-070).
pub fn agent() -> ureq::Agent {
    build(true)
}

fn build(https_only: bool) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(https_only)
        .timeout_global(Some(Duration::from_secs(15)))
        .user_agent(concat!("Kansha/", env!("CARGO_PKG_VERSION")))
        // The text of a 404 says what was not found.
        .http_status_as_error(false)
        .build()
        .into()
}

/// One request. An answer of any status is a [`Reply`]; the error is for
/// no answer at all.
pub fn get(agent: &ureq::Agent, url: &str) -> Result<Reply, String> {
    let no_connection = |e: ureq::Error| format!("no connection ({e})");
    let mut r = agent.get(url).call().map_err(no_connection)?;
    let status = r.status().as_u16();
    let body = r.body_mut().read_to_string();
    let body = if status < 400 {
        body.map_err(no_connection)?
    } else {
        body.unwrap_or_default()
    };
    Ok(Reply { status, body })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// A server that gives one answer; its address and what it was sent.
    fn answer(text: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/x?y=1", server.local_addr().unwrap());
        let asked = std::thread::spawn(move || {
            let (mut s, _) = server.accept().unwrap();
            let mut got = Vec::new();
            let mut buf = [0u8; 1024];
            while !got.ends_with(b"\r\n\r\n") {
                let n = s.read(&mut buf).unwrap();
                assert!(n > 0, "the request was cut short");
                got.extend_from_slice(&buf[..n]);
            }
            s.write_all(text.as_bytes()).unwrap();
            String::from_utf8(got).unwrap()
        });
        (url, asked)
    }

    #[test]
    fn an_answer_gives_its_text_and_names_only_kansha() {
        let (url, asked) =
            answer("HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nhi");
        let r = get(&build(false), &url).unwrap();
        assert_eq!((r.status, r.body.as_str()), (200, "hi"));
        let asked = asked.join().unwrap().to_lowercase();
        assert!(asked.starts_with("get /x?y=1 http/1.1\r\n"), "{asked}");
        let agent = format!("user-agent: kansha/{}\r\n", env!("CARGO_PKG_VERSION"));
        assert!(asked.contains(&agent), "{asked}");
    }

    #[test]
    fn a_404_keeps_its_text() {
        let (url, asked) =
            answer("HTTP/1.1 404 Not Found\r\nContent-Length: 4\r\nConnection: close\r\n\r\nnone");
        let r = get(&build(false), &url).unwrap();
        assert_eq!((r.status, r.body.as_str()), (404, "none"));
        asked.join().unwrap();
    }

    #[test]
    fn no_server_is_no_connection() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", server.local_addr().unwrap());
        drop(server);
        let e = get(&build(false), &url).unwrap_err();
        assert!(e.starts_with("no connection ("), "{e}");
    }

    /// FA-42 a: nothing goes out unencrypted, not even after a redirect.
    #[test]
    fn plain_http_is_refused() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        server.set_nonblocking(true).unwrap();
        let url = format!("http://{}/", server.local_addr().unwrap());
        let e = get(&agent(), &url).unwrap_err();
        assert!(e.contains("https"), "{e}");
        assert!(server.accept().is_err(), "a connection was made");
    }
}
