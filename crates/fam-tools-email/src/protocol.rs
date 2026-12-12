//! Minimal async IMAP & SMTP protocol client over TCP or TLS (`rustls`),
//! keeping credentials wrapped in `secrecy::SecretString` and never logging secrets.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use rustls::pki_types::ServerName;
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

/// Connection configuration for an external or local test IMAP/SMTP mailbox.
#[derive(Clone)]
pub struct ImapSmtpConfig {
    pub imap_host: String,
    pub imap_port: u16,
    pub imap_tls: bool,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_tls: bool,
    pub username: String,
    pub password: SecretString,
    pub from_address: String,
}

impl std::fmt::Debug for ImapSmtpConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImapSmtpConfig")
            .field("imap_host", &self.imap_host)
            .field("imap_port", &self.imap_port)
            .field("imap_tls", &self.imap_tls)
            .field("smtp_host", &self.smtp_host)
            .field("smtp_port", &self.smtp_port)
            .field("smtp_tls", &self.smtp_tls)
            .field("username", &self.username)
            .field("password", &"[REDACTED]")
            .field("from_address", &self.from_address)
            .finish()
    }
}

/// Raw email summary/message parsed from IMAP or fixture storage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmailMessage {
    pub id: String,
    pub folder: String,
    pub from: String,
    pub to: String,
    pub subject: String,
    /// ISO-8601 UTC timestamp for deterministic sorting (e.g. `2026-12-12T10:00:00Z`).
    pub date: String,
    pub snippet: String,
    pub body: String,
}

fn tls_connector() -> TlsConnector {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let cfg = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    TlsConnector::from(Arc::new(cfg))
}

trait AsyncStream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> AsyncStream for T {}

async fn open_stream(host: &str, port: u16, use_tls: bool) -> Result<Box<dyn AsyncStream>, String> {
    let addr = format!("{host}:{port}");
    let tcp = TcpStream::connect(&addr)
        .await
        .map_err(|e| format!("failed to connect to {addr}: {e}"))?;
    if !use_tls {
        return Ok(Box::new(tcp));
    }
    let connector = tls_connector();
    let server_name = ServerName::try_from(host.to_owned())
        .map_err(|e| format!("invalid TLS server name '{host}': {e}"))?;
    let tls = connector
        .connect(server_name, tcp)
        .await
        .map_err(|e| format!("TLS handshake failed for {addr}: {e}"))?;
    Ok(Box::new(tls))
}

async fn read_smtp_reply<R: AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
) -> Result<(u16, String), String> {
    let mut full = String::new();
    let mut code = 0_u16;
    loop {
        let mut line = String::new();
        let n = reader
            .read_line(&mut line)
            .await
            .map_err(|e| format!("SMTP read error: {e}"))?;
        if n == 0 {
            return Err("SMTP server closed connection unexpectedly".to_owned());
        }
        full.push_str(&line);
        if line.len() >= 3
            && let Some(prefix) = line.get(..3)
        {
            code = prefix
                .parse::<u16>()
                .map_err(|e| format!("invalid SMTP status code '{prefix}': {e}"))?;
            let sep = line.as_bytes().get(3).copied().unwrap_or(b' ');
            if sep != b'-' {
                break;
            }
        } else {
            break;
        }
    }
    Ok((code, full))
}

/// Sends one message via SMTP (`EHLO`, optional `AUTH PLAIN`, `MAIL FROM`, `RCPT TO`, `DATA`).
pub async fn smtp_send_message(
    cfg: &ImapSmtpConfig,
    to: &str,
    subject: &str,
    body: &str,
) -> Result<String, String> {
    let stream = open_stream(&cfg.smtp_host, cfg.smtp_port, cfg.smtp_tls).await?;
    let (rd, mut wr) = tokio::io::split(stream);
    let mut reader = BufReader::new(rd);

    let (greet_code, greet_msg) = read_smtp_reply(&mut reader).await?;
    if greet_code >= 400 {
        return Err(format!(
            "SMTP greeting rejected ({greet_code}): {greet_msg}"
        ));
    }

    wr.write_all(b"EHLO aanya.local\r\n")
        .await
        .map_err(|e| format!("SMTP EHLO write error: {e}"))?;
    wr.flush()
        .await
        .map_err(|e| format!("SMTP flush error: {e}"))?;
    let (ehlo_code, ehlo_resp) = read_smtp_reply(&mut reader).await?;
    if ehlo_code >= 400 {
        return Err(format!("SMTP EHLO rejected ({ehlo_code}): {ehlo_resp}"));
    }

    if !cfg.username.is_empty() {
        let auth_raw = format!("\0{}\0{}", cfg.username, cfg.password.expose_secret());
        let encoded = STANDARD.encode(auth_raw.as_bytes());
        let cmd = format!("AUTH PLAIN {encoded}\r\n");
        wr.write_all(cmd.as_bytes())
            .await
            .map_err(|e| format!("SMTP AUTH write error: {e}"))?;
        wr.flush()
            .await
            .map_err(|e| format!("SMTP flush error: {e}"))?;
        let (auth_code, auth_msg) = read_smtp_reply(&mut reader).await?;
        if auth_code >= 400 {
            return Err(format!("SMTP AUTH failed ({auth_code}): {auth_msg}"));
        }
    }

    for cmd in [
        format!("MAIL FROM:<{}>\r\n", cfg.from_address),
        format!("RCPT TO:<{to}>\r\n"),
    ] {
        wr.write_all(cmd.as_bytes())
            .await
            .map_err(|e| format!("SMTP envelope write error: {e}"))?;
        wr.flush()
            .await
            .map_err(|e| format!("SMTP flush error: {e}"))?;
        let (c, msg) = read_smtp_reply(&mut reader).await?;
        if c >= 400 {
            return Err(format!("SMTP rejected recipient/sender ({c}): {msg}"));
        }
    }

    wr.write_all(b"DATA\r\n")
        .await
        .map_err(|e| format!("SMTP DATA write error: {e}"))?;
    wr.flush()
        .await
        .map_err(|e| format!("SMTP flush error: {e}"))?;
    let (data_code, data_msg) = read_smtp_reply(&mut reader).await?;
    if data_code != 354 {
        return Err(format!("SMTP DATA rejected ({data_code}): {data_msg}"));
    }

    let safe_body = body.replace("\r\n.", "\r\n..").replace("\n.", "\n..");
    let payload = format!(
        "From: {}\r\nTo: {to}\r\nSubject: {subject}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{safe_body}\r\n.\r\n",
        cfg.from_address
    );
    wr.write_all(payload.as_bytes())
        .await
        .map_err(|e| format!("SMTP payload write error: {e}"))?;
    wr.flush()
        .await
        .map_err(|e| format!("SMTP flush error: {e}"))?;
    let (sent_code, sent_msg) = read_smtp_reply(&mut reader).await?;
    if sent_code >= 400 {
        return Err(format!("SMTP send rejected ({sent_code}): {sent_msg}"));
    }

    let _ = wr.write_all(b"QUIT\r\n").await;
    let _ = wr.flush().await;
    Ok(sent_msg.trim().to_owned())
}

async fn imap_command<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    reader: &mut BufReader<R>,
    writer: &mut W,
    tag: &str,
    cmd: &str,
) -> Result<String, String> {
    let line = format!("{tag} {cmd}\r\n");
    writer
        .write_all(line.as_bytes())
        .await
        .map_err(|e| format!("IMAP write error: {e}"))?;
    writer
        .flush()
        .await
        .map_err(|e| format!("IMAP flush error: {e}"))?;

    let mut collected = String::new();
    let ok_prefix = format!("{tag} OK");
    let bad_prefix = format!("{tag} ");
    loop {
        let mut resp_line = String::new();
        let n = reader
            .read_line(&mut resp_line)
            .await
            .map_err(|e| format!("IMAP read error: {e}"))?;
        if n == 0 {
            return Err("IMAP server closed connection".to_owned());
        }
        // Check for IMAP literal `{N}\r\n`
        if let Some(open) = resp_line.rfind('{')
            && let Some(close) = resp_line.rfind("}\r\n")
            && open < close
            && let Some(num_str) = resp_line.get(open + 1..close)
            && let Ok(lit_len) = num_str.parse::<usize>()
        {
            collected.push_str(&resp_line);
            let mut buf = vec![0_u8; lit_len.min(256 * 1024)];
            reader
                .read_exact(&mut buf)
                .await
                .map_err(|e| format!("IMAP literal read error: {e}"))?;
            collected.push_str(&String::from_utf8_lossy(&buf));
            continue;
        }
        collected.push_str(&resp_line);
        if resp_line.starts_with(&ok_prefix) {
            return Ok(collected);
        }
        if resp_line.starts_with(&bad_prefix) {
            return Err(format!("IMAP command failed: {}", resp_line.trim()));
        }
    }
}

fn extract_header_value(raw: &str, header: &str) -> String {
    let target = format!("{}:", header.to_ascii_lowercase());
    for line in raw.lines() {
        let trimmed = line.trim_end_matches('\r');
        if trimmed.to_ascii_lowercase().starts_with(&target) {
            return trimmed.get(target.len()..).unwrap_or("").trim().to_owned();
        }
    }
    String::new()
}

/// Fetches recent messages from an IMAP folder (`LOGIN`, `EXAMINE`, `SEARCH ALL`, `FETCH`).
pub async fn imap_list_messages(
    cfg: &ImapSmtpConfig,
    folder: &str,
    limit: usize,
) -> Result<Vec<EmailMessage>, String> {
    let stream = open_stream(&cfg.imap_host, cfg.imap_port, cfg.imap_tls).await?;
    let (rd, mut wr) = tokio::io::split(stream);
    let mut reader = BufReader::new(rd);

    let mut greeting = String::new();
    reader
        .read_line(&mut greeting)
        .await
        .map_err(|e| format!("IMAP greeting error: {e}"))?;

    let login_cmd = format!(
        "LOGIN \"{}\" \"{}\"",
        cfg.username.replace('"', "\\\""),
        cfg.password.expose_secret().replace('"', "\\\"")
    );
    imap_command(&mut reader, &mut wr, "A1", &login_cmd).await?;
    imap_command(&mut reader, &mut wr, "A2", &format!("EXAMINE \"{folder}\"")).await?;
    let search_out = imap_command(&mut reader, &mut wr, "A3", "SEARCH ALL").await?;

    let mut uids: Vec<String> = search_out
        .lines()
        .find(|l| l.starts_with("* SEARCH"))
        .map_or_default(|l| {
            l.trim_start_matches("* SEARCH")
                .split_whitespace()
                .map(ToOwned::to_owned)
                .collect()
        });
    if uids.len() > limit {
        let keep_from = uids.len().saturating_sub(limit);
        uids = uids.split_off(keep_from);
    }

    let mut messages = Vec::new();
    for (idx, uid) in uids.into_iter().rev().enumerate() {
        let tag = format!("F{}", idx + 1);
        let fetched = imap_command(
            &mut reader,
            &mut wr,
            &tag,
            &format!(
                "FETCH {uid} (BODY.PEEK[HEADER.FIELDS (FROM TO SUBJECT DATE)] BODY.PEEK[TEXT])"
            ),
        )
        .await?;
        let subject = extract_header_value(&fetched, "Subject");
        let from = extract_header_value(&fetched, "From");
        let to = extract_header_value(&fetched, "To");
        let date = extract_header_value(&fetched, "Date");
        let body = fetched
            .split("\r\n\r\n")
            .nth(1)
            .unwrap_or("")
            .trim()
            .chars()
            .take(4000)
            .collect::<String>();
        let snippet = body
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(140)
            .collect();
        messages.push(EmailMessage {
            id: uid,
            folder: folder.to_owned(),
            from,
            to,
            subject,
            date,
            snippet,
            body,
        });
    }

    let _ = imap_command(&mut reader, &mut wr, "AZ", "LOGOUT").await;
    Ok(messages)
}
