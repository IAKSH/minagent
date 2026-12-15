use std::net::IpAddr;
use std::time::Duration;

use encoding_rs::Encoding;
use futures_util::StreamExt;
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use reqwest::Client;
use scraper::node::Node;
use scraper::{ElementRef, Html, Selector};

use super::{build_client, normalize_whitespace};
use crate::config::WebConfig;
use crate::tools::truncate_output;

const MAX_FETCH_BYTES: usize = 3 * 1024 * 1024;
const SKIP_TAGS: &[&str] = &[
    "script",
    "style",
    "noscript",
    "template",
    "svg",
    "canvas",
    "iframe",
    "nav",
    "header",
    "footer",
    "aside",
    "form",
    "button",
    "select",
    "option",
    "textarea",
    "input",
];
const BLOCK_TAGS: &[&str] = &[
    "p", "div", "section", "article", "main", "li", "ul", "ol", "tr", "td", "th", "table",
    "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "pre", "figure", "figcaption", "hr",
    "dt", "dd", "dl",
];

struct Page {
    final_url: String,
    title: Option<String>,
    text: String,
}

struct ContentKind {
    html: bool,
    allowed: bool,
}

pub(super) async fn execute_fetch(config: &WebConfig, raw_url: &str) -> Result<String, String> {
    let url = parse_fetch_url(raw_url)?;
    let client = build_client(fetch_redirect_policy());
    let future = fetch_page(&client, url);
    let page = tokio::time::timeout(Duration::from_secs(config.timeout_secs), future)
        .await
        .map_err(|_| format!("网页抓取超时（{} 秒）", config.timeout_secs))??;
    if page.text.trim().is_empty() {
        return Err("未能从页面中提取到正文".to_string());
    }
    let text = truncate_output(&page.text, config.fetch_max_chars);
    let mut output = String::new();
    if let Some(title) = page.title.filter(|title| !title.is_empty()) {
        output.push_str(&format!("标题：{title}\n"));
    }
    output.push_str(&format!("URL：{}\n正文：\n{text}", page.final_url));
    Ok(output)
}

async fn fetch_page(client: &Client, url: reqwest::Url) -> Result<Page, String> {
    let response = client
        .get(url)
        .header(
            ACCEPT,
            "text/html,application/xhtml+xml,text/plain;q=0.8,*/*;q=0.1",
        )
        .send()
        .await
        .map_err(|error| format!("网页请求失败：{error}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("网页返回 HTTP {}", status.as_u16()));
    }
    let final_url = response.url().clone();
    if blocked_host(&final_url) {
        return Err("拒绝访问本机或内网地址".to_string());
    }
    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_string();
    let kind = classify_content_type(&content_type);
    if !kind.allowed {
        let mime = content_type
            .split(';')
            .next()
            .map(str::trim)
            .filter(|mime| !mime.is_empty())
            .unwrap_or("未知类型");
        return Err(format!(
            "仅支持 HTML/文本网页，服务器返回 {mime}（暂不支持 PDF 等二进制内容）"
        ));
    }
    let bytes = read_body_limited(response, MAX_FETCH_BYTES).await?;
    if bytes[..bytes.len().min(8192)].contains(&0) {
        return Err("响应看起来是二进制内容，暂不支持".to_string());
    }
    let decoded = decode_body(&bytes, &content_type);
    let final_url = display_url(&final_url);
    if kind.html {
        let (title, text) = extract_readable(&decoded);
        Ok(Page {
            final_url,
            title,
            text,
        })
    } else {
        Ok(Page {
            final_url,
            title: None,
            text: decoded.trim().to_string(),
        })
    }
}

async fn read_body_limited(
    response: reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| format!("读取网页失败：{error}"))?;
        if body.len() + chunk.len() > max_bytes {
            return Err(format!(
                "网页内容过大（超过 {} KB），已拒绝读取",
                max_bytes / 1024
            ));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn classify_content_type(value: &str) -> ContentKind {
    let mime = value
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if mime.is_empty() {
        return ContentKind {
            html: true,
            allowed: true,
        };
    }
    let html = mime == "text/html" || mime == "application/xhtml+xml";
    ContentKind {
        html,
        allowed: html || mime.starts_with("text/"),
    }
}

fn decode_body(bytes: &[u8], content_type: &str) -> String {
    let encoding = charset_from_content_type(content_type)
        .or_else(|| sniff_meta_charset(bytes))
        .unwrap_or(encoding_rs::UTF_8);
    let (text, _, _) = encoding.decode(bytes);
    text.into_owned()
}

fn charset_from_content_type(value: &str) -> Option<&'static Encoding> {
    let lower = value.to_ascii_lowercase();
    let index = lower.find("charset=")?;
    let after = &value[index + "charset=".len()..];
    let label = after.split(';').next()?.trim().trim_matches('"').trim_matches('\'');
    Encoding::for_label(label.as_bytes())
}

fn sniff_meta_charset(bytes: &[u8]) -> Option<&'static Encoding> {
    let head = &bytes[..bytes.len().min(4096)];
    let text = String::from_utf8_lossy(head);
    let lower = text.to_ascii_lowercase();
    let mut offset = 0;
    while offset < lower.len() {
        let Some(found) = lower[offset..].find("charset=") else {
            break;
        };
        let index = offset + found;
        let after = &text[index + "charset=".len()..];
        let after = after.trim_start();
        let after = after
            .strip_prefix('"')
            .or_else(|| after.strip_prefix('\''))
            .unwrap_or(after);
        let label = after
            .split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ';' | '>' | '/'))
            .next()
            .unwrap_or("");
        if let Some(encoding) = Encoding::for_label(label.as_bytes()) {
            return Some(encoding);
        }
        offset = index + "charset=".len();
    }
    None
}

fn parse_fetch_url(raw: &str) -> Result<reqwest::Url, String> {
    let url = reqwest::Url::parse(raw.trim()).map_err(|_| "URL 格式不合法".to_string())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("只支持 http/https URL".to_string());
    }
    if url.host_str().is_none() {
        return Err("URL 缺少主机名".to_string());
    }
    if blocked_host(&url) {
        return Err("拒绝访问本机或内网地址".to_string());
    }
    Ok(url)
}

fn display_url(url: &reqwest::Url) -> String {
    let mut clean = url.clone();
    if !clean.username().is_empty() {
        let _ = clean.set_username("");
    }
    if clean.password().is_some() {
        let _ = clean.set_password(None);
    }
    clean.to_string()
}

fn fetch_redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 {
            return attempt.error("重定向次数过多".to_string());
        }
        let url = attempt.url();
        if !matches!(url.scheme(), "http" | "https") {
            return attempt.error("不允许重定向到非 http(s) 地址".to_string());
        }
        if blocked_host(url) {
            return attempt.error("不允许重定向到本机或内网地址".to_string());
        }
        attempt.follow()
    })
}

fn blocked_host(url: &reqwest::Url) -> bool {
    let Some(host) = url.host_str() else {
        return true;
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host == "localhost"
        || host.ends_with(".localhost")
        || host == "local"
        || host.ends_with(".local")
        || host.ends_with(".internal")
    {
        return true;
    }
    let ip_host = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = ip_host.parse::<IpAddr>() {
        return ip_blocked(ip);
    }
    false
}

fn ip_blocked(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let octets = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || octets[0] == 0
                || octets[0] >= 240
                || (octets[0] == 100 && (octets[1] & 0xc0) == 64)
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                || (v6.segments()[0] & 0xffc0) == 0xfe80
                || v6
                    .to_ipv4_mapped()
                    .map(|v4| ip_blocked(IpAddr::V4(v4)))
                    .unwrap_or(false)
        }
    }
}

fn extract_readable(html: &str) -> (Option<String>, String) {
    let document = Html::parse_document(html);
    let title_selector = Selector::parse("title").expect("valid selector");
    let title = document
        .select(&title_selector)
        .next()
        .map(|element| normalize_whitespace(&element.text().collect::<String>()))
        .filter(|title| !title.is_empty());
    let article_selector = Selector::parse("article").expect("valid selector");
    let main_selector = Selector::parse("main").expect("valid selector");
    let body_selector = Selector::parse("body").expect("valid selector");

    let mut content = String::new();
    for (index, selector) in [&article_selector, &main_selector, &body_selector]
        .into_iter()
        .enumerate()
    {
        let candidate = longest_text(&document, selector);
        let Some(candidate) = candidate else {
            continue;
        };
        if candidate.chars().count() >= 200 || index == 2 {
            content = candidate;
            break;
        }
        if candidate.chars().count() > content.chars().count() {
            content = candidate;
        }
    }
    (title, content)
}

fn longest_text(document: &Html, selector: &Selector) -> Option<String> {
    let mut best: Option<String> = None;
    for element in document.select(selector) {
        let text = element_text(element);
        if best
            .as_ref()
            .map(|current| text.chars().count() > current.chars().count())
            .unwrap_or(true)
        {
            best = Some(text);
        }
    }
    best.filter(|text| !text.trim().is_empty())
}

fn element_text(element: ElementRef<'_>) -> String {
    let mut buffer = String::new();
    collect_text(element, &mut buffer);
    normalize_lines(&buffer)
}

fn collect_text(element: ElementRef<'_>, out: &mut String) {
    for child in element.children() {
        match child.value() {
            Node::Text(text) => out.push_str(&text.text),
            Node::Element(node) => {
                let name = node.name();
                if SKIP_TAGS.contains(&name) {
                    continue;
                }
                if name == "br" {
                    out.push('\n');
                    continue;
                }
                if let Some(child_element) = ElementRef::wrap(child) {
                    collect_text(child_element, out);
                }
                if BLOCK_TAGS.contains(&name) {
                    out.push('\n');
                }
            }
            _ => {}
        }
    }
}

fn normalize_lines(text: &str) -> String {
    let mut lines = Vec::new();
    for line in text.split('\n') {
        let line = normalize_whitespace(line);
        if !line.is_empty() {
            lines.push(line);
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_article_text_and_skips_scripts_and_navigation() {
        let html = r#"
            <html><head><title>测试 页面</title><script>alert(1)</script></head>
            <body>
              <header>站点导航</header>
              <nav>菜单</nav>
              <article>
                <h1>标题</h1>
                <p>第一段，<b>包含</b> 内联标签。</p>
                <p>第二段。</p>
                <script>document.write("不应出现")</script>
              </article>
              <aside>侧栏</aside>
              <footer>版权信息</footer>
            </body></html>
        "#;
        let (title, text) = extract_readable(html);
        assert_eq!(title.as_deref(), Some("测试 页面"));
        assert!(text.contains("第一段，包含 内联标签。"));
        assert!(text.contains("第二段。"));
        assert!(!text.contains("站点导航"));
        assert!(!text.contains("侧栏"));
        assert!(!text.contains("不应出现"));
    }

    #[test]
    fn blocks_local_and_private_urls() {
        assert!(parse_fetch_url("http://127.0.0.1:8080/").is_err());
        assert!(parse_fetch_url("http://localhost/").is_err());
        assert!(parse_fetch_url("http://[::1]/").is_err());
        assert!(parse_fetch_url("http://192.168.1.2/").is_err());
        assert!(parse_fetch_url("http://10.0.0.1/").is_err());
        assert!(parse_fetch_url("file:///etc/passwd").is_err());
        assert!(parse_fetch_url("https://example.com/").is_ok());
    }

    #[test]
    fn decodes_charset_from_header_and_meta() {
        assert_eq!(
            charset_from_content_type("text/html; charset=GBK"),
            Some(encoding_rs::GBK)
        );
        let html = b"<html><head><meta charset=\"gb2312\"></head><body>ok</body></html>";
        assert_eq!(sniff_meta_charset(html), Some(encoding_rs::GBK));
    }

    #[test]
    fn classifies_content_types() {
        assert!(classify_content_type("text/html; charset=utf-8").html);
        assert!(classify_content_type("text/plain").allowed);
        assert!(!classify_content_type("application/pdf").allowed);
        assert!(!classify_content_type("image/png").allowed);
    }

    #[test]
    fn sanitizes_url_credentials() {
        let url = reqwest::Url::parse("https://user:pass@example.com/a?x=1").unwrap();
        assert_eq!(display_url(&url), "https://example.com/a?x=1");
    }

    #[tokio::test]
    #[ignore = "需要外网访问 example.com"]
    async fn live_fetch_example() {
        let config = WebConfig::default();
        let text = execute_fetch(&config, "https://example.com/")
            .await
            .expect("抓取应成功");
        eprintln!("{text}");
        assert!(text.contains("Example Domain"));
    }
}
