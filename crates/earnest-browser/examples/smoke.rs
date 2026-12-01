use earnest_browser::{browser_close, browser_open, browser_screenshot};

fn main() {
    let snap = browser_open("https://example.com", false).expect("browser_open failed");
    println!(
        "TITLE: {} | ELEMENTS: {}",
        snap["snapshot"]["title"],
        snap["snapshot"]["elements"].as_array().map_or(0, Vec::len)
    );
    let shot = std::env::temp_dir().join("earnest_browser_smoke.png");
    let bytes = browser_screenshot(&shot).expect("screenshot failed");
    println!("SCREENSHOT: {} ({} bytes)", shot.display(), bytes);
    let _ = std::fs::remove_file(&shot);
    browser_close().expect("browser_close failed");
}
