use earnest_browser::{find_browser_binary, validate_http_url};

#[test]
fn validate_http_url_rejects_non_http_schemes() {
    assert!(validate_http_url("https://huggingface.co").is_ok());
    assert!(validate_http_url("http://127.0.0.1:8000").is_ok());
    assert!(validate_http_url("file:///C:/Windows/win.ini").is_err());
    assert!(validate_http_url("javascript:alert(1)").is_err());
    assert!(validate_http_url("chrome://settings").is_err());
}

#[test]
fn browser_binary_discovery_does_not_panic() {
    let _ = find_browser_binary();
}
