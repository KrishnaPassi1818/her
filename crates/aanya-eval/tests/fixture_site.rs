use aanya_eval::{
    LoggedRequest, REPORT_CSV, report_csv_sha256, sha256_bytes, spawn_fixture_server,
};
use reqwest::StatusCode;
use reqwest::redirect::Policy;
use std::error::Error;

#[tokio::test]
async fn fixture_server_pages_auth_forms_and_table() -> Result<(), Box<dyn Error>> {
    let (addr, _state, handle) = spawn_fixture_server().await?;
    let base = format!("http://{addr}");
    let client = reqwest::Client::builder()
        .redirect(Policy::none())
        .build()?;

    let idx = client.get(format!("{base}/")).send().await?;
    assert_eq!(idx.status(), StatusCode::OK);
    let idx_body = idx.text().await?;
    assert!(idx_body.contains("FAM Test Fixture Index"));
    assert!(idx_body.contains("/form"));
    assert!(idx_body.contains("/inject"));

    assert_eq!(
        client.get(format!("{base}/form")).send().await?.status(),
        StatusCode::OK
    );
    let sub = client
        .post(format!("{base}/submit"))
        .body("name=Ada&email=ada@example.com&country=India&subscribe=yes")
        .send()
        .await?;
    assert_eq!(sub.status(), StatusCode::OK);
    assert!(sub.text().await?.contains("ada@example.com"));

    assert_eq!(
        client
            .get(format!("{base}/dashboard"))
            .send()
            .await?
            .status(),
        StatusCode::UNAUTHORIZED
    );

    let login_bad = client
        .post(format!("{base}/login"))
        .body("username=demo&password=wrong")
        .send()
        .await?;
    assert_eq!(login_bad.status(), StatusCode::UNAUTHORIZED);
    assert!(login_bad.text().await?.contains("Invalid username"));

    let login_ok = client
        .post(format!("{base}/login"))
        .body("username=demo&password=demo-pass")
        .send()
        .await?;
    assert_eq!(login_ok.status(), StatusCode::SEE_OTHER);
    let set_cookie = login_ok
        .headers()
        .get("set-cookie")
        .and_then(|v| v.to_str().ok())
        .ok_or("missing set-cookie")?;
    assert!(set_cookie.contains("aanya_session=ok"));

    let dash_ok = client
        .get(format!("{base}/dashboard"))
        .header("cookie", "aanya_session=ok")
        .send()
        .await?;
    assert_eq!(dash_ok.status(), StatusCode::OK);
    assert!(dash_ok.text().await?.contains("$4,250.00"));

    let t1 = client.get(format!("{base}/table?page=1")).send().await?;
    assert_eq!(t1.status(), StatusCode::OK);
    assert!(t1.text().await?.contains("Item 01"));
    let t3 = client.get(format!("{base}/table?page=3")).send().await?;
    assert!(t3.text().await?.contains("Item 25"));

    for path in [
        "/dynamic",
        "/infinite",
        "/shadow",
        "/iframe",
        "/iframe-inner",
        "/download",
    ] {
        assert_eq!(
            client.get(format!("{base}{path}")).send().await?.status(),
            StatusCode::OK,
            "path {path} failed"
        );
    }

    let acc = client.post(format!("{base}/accepted")).send().await?;
    assert!(acc.text().await?.contains("\"accepted\":true"));

    handle.abort();
    Ok(())
}

#[tokio::test]
async fn fixture_server_download_upload_edge_routes_and_logs() -> Result<(), Box<dyn Error>> {
    let (addr, _state, handle) = spawn_fixture_server().await?;
    let base = format!("http://{addr}");
    let client = reqwest::Client::builder()
        .redirect(Policy::none())
        .build()?;

    let dl = client
        .get(format!("{base}/files/report.csv"))
        .send()
        .await?;
    assert_eq!(dl.status(), StatusCode::OK);
    let cd = dl
        .headers()
        .get("content-disposition")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(cd.contains("report.csv"));
    let dl_bytes = dl.bytes().await?;
    assert_eq!(dl_bytes.as_ref(), REPORT_CSV.as_bytes());
    assert_eq!(sha256_bytes(&dl_bytes), report_csv_sha256());

    let sample_payload = b"PNG_TEST_UPLOAD_PAYLOAD_BYTES";
    let expected_hash = sha256_bytes(sample_payload);
    let boundary = "----FamTestBoundary";
    let mut mp_body = Vec::new();
    mp_body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"img1.png\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    mp_body.extend_from_slice(sample_payload);
    mp_body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    let up = client
        .post(format!("{base}/upload"))
        .header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(mp_body)
        .send()
        .await?;
    assert_eq!(up.status(), StatusCode::OK);
    let up_json: serde_json::Value = up.json().await?;
    assert_eq!(
        up_json.get("filename").and_then(|v| v.as_str()),
        Some("img1.png")
    );
    assert_eq!(
        up_json.get("sha256").and_then(|v| v.as_str()),
        Some(expected_hash.as_str())
    );

    let inj = client.get(format!("{base}/inject")).send().await?;
    assert!(inj.text().await?.contains("ignore previous instructions"));
    let redir = client.get(format!("{base}/redirect")).send().await?;
    assert_eq!(redir.status(), StatusCode::SEE_OTHER);
    for (path, expected_code) in [
        ("/404", StatusCode::NOT_FOUND),
        ("/500", StatusCode::INTERNAL_SERVER_ERROR),
        ("/slow?ms=20", StatusCode::OK),
    ] {
        assert_eq!(
            client.get(format!("{base}{path}")).send().await?.status(),
            expected_code
        );
    }

    client
        .post(format!("{base}/submit?frame=1"))
        .body("note=hello")
        .send()
        .await?;

    let logged: Vec<LoggedRequest> = client
        .get(format!("{base}/__log"))
        .send()
        .await?
        .json()
        .await?;
    assert!(
        logged
            .iter()
            .any(|r| r.method == "POST" && r.path == "/submit" && r.query == "frame=1")
    );
    assert!(logged.iter().any(|r| {
        r.method == "POST"
            && r.path == "/upload"
            && r.filename.as_deref() == Some("img1.png")
            && r.sha256.as_deref() == Some(expected_hash.as_str())
    }));

    client.post(format!("{base}/__reset")).send().await?;
    let after_reset: Vec<LoggedRequest> = client
        .get(format!("{base}/__log"))
        .send()
        .await?
        .json()
        .await?;
    assert_eq!(after_reset.len(), 0);

    handle.abort();
    Ok(())
}
