use std::time::Duration;

use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine as _;
use reqwest::header::{ACCEPT, ACCEPT_LANGUAGE};
use reqwest::Client;
use scraper::{Html, Selector};
use serde_json::Value;

use super::{build_client, normalize_whitespace};
use crate::config::{WebConfig, WebSearchProvider};

const BING_SEARCH_URL: &str = "https://cn.bing.com/search";
const BROWSER_ACCEPT_LANGUAGE: &str = "zh-CN,zh;q=0.9,en;q=0.8";

#[derive(Debug, Clone, PartialEq, Eq)]
struct SearchResult {
    title: String,
    url: String,
    snippet: String,
    published: Option<String>,
}

pub async fn execute_search(
    config: &WebConfig,
    query: &str,
    count: usize,
) -> Result<String, String> {
    config.validate().map_err(|error| error.to_string())?;
    let query = query.trim();
    if query.is_empty() {
        return Err("搜索词不能为空".to_string());
    }
    if query.chars().count() > 400 {
        return Err("搜索词过长（最多 400 字符）".to_string());
    }
    let count = count.clamp(1, config.max_results.max(1));
    let client = build_client(reqwest::redirect::Policy::limited(5));
    let query = query.to_string();
    let future = async {
        match config.provider {
            WebSearchProvider::Bing => bing_search(&client, &query, count).await,
            WebSearchProvider::Searxng => searxng_search(&client, config, &query, count).await,
        }
    };
    let results = tokio::time::timeout(Duration::from_secs(config.timeout_secs), future)
        .await
        .map_err(|_| format!("搜索超时（{} 秒）", config.timeout_secs))??;
    Ok(format_results(query.as_str(), &results))
}

async fn bing_search(
    client: &Client,
    query: &str,
    count: usize,
) -> Result<Vec<SearchResult>, String> {
    let response = client
        .get(BING_SEARCH_URL)
        .query(&[
            ("q", query),
            ("setlang", "zh-Hans"),
            ("cc", "cn"),
            ("count", "10"),
        ])
        .header(ACCEPT_LANGUAGE, BROWSER_ACCEPT_LANGUAGE)
        .header(ACCEPT, "text/html,application/xhtml+xml")
        .send()
        .await
        .map_err(|error| format!("搜索请求失败：{error}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("搜索服务返回 HTTP {}", status.as_u16()));
    }
    let html = response
        .text()
        .await
        .map_err(|error| format!("读取搜索结果失败：{error}"))?;
    let results = parse_bing_html(&html, count);
    if results.is_empty() {
        let lower = html.to_ascii_lowercase();
        if lower.contains("captcha") || lower.contains("验证码") || lower.contains("challenge") {
            return Err(
                "搜索服务返回了验证码或风控页面，请稍后再试，或在设置中改用自建 SearXNG".to_string(),
            );
        }
    }
    Ok(results)
}

fn parse_bing_html(html: &str, limit: usize) -> Vec<SearchResult> {
    let document = Html::parse_document(html);
    let result_selector = Selector::parse("li.b_algo").expect("valid selector");
    let title_selector = Selector::parse("h2 a").expect("valid selector");
    let date_selector = Selector::parse(".news_dt").expect("valid selector");
    let snippet_selectors: Vec<Selector> = [".b_caption p", ".b_lineclamp2", ".b_snippet", "p"]
        .iter()
        .filter_map(|selector| Selector::parse(selector).ok())
        .collect();
    let mut results: Vec<SearchResult> = Vec::new();
    for item in document.select(&result_selector) {
        if results.len() >= limit {
            break;
        }
        let classes = item.value().attr("class").unwrap_or("");
        if classes
            .split_whitespace()
            .any(|name| name == "b_ad" || name == "b_adTop")
        {
            continue;
        }
        let Some(anchor) = item.select(&title_selector).next() else {
            continue;
        };
        let Some(href) = anchor.value().attr("href") else {
            continue;
        };
        let Some(url) = resolve_bing_href(href) else {
            continue;
        };
        let title = normalize_whitespace(&anchor.text().collect::<String>());
        if title.is_empty() || results.iter().any(|result| result.url == url) {
            continue;
        }
        let snippet = snippet_selectors
            .iter()
            .find_map(|selector| {
                let text = item.select(selector).next()?.text().collect::<String>();
                let text = normalize_whitespace(&text);
                (!text.is_empty()).then_some(text)
            })
            .unwrap_or_default();
        let published = item
            .select(&date_selector)
            .next()
            .map(|element| normalize_whitespace(&element.text().collect::<String>()))
            .filter(|text| !text.is_empty());
        results.push(SearchResult {
            title,
            url,
            snippet,
            published,
        });
    }
    results
}

fn resolve_bing_href(href: &str) -> Option<String> {
    let href = href.trim();
    if href.is_empty() || href.starts_with('#') {
        return None;
    }
    let base = reqwest::Url::parse("https://cn.bing.com/").ok()?;
    let url = base.join(href).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    if host.ends_with("bing.com") && url.path().starts_with("/ck/a") {
        let encoded = url
            .query_pairs()
            .find(|(key, _)| key == "u")
            .map(|(_, value)| value.into_owned())?;
        let encoded = encoded.strip_prefix("a1").unwrap_or(&encoded);
        let bytes = URL_SAFE_NO_PAD
            .decode(encoded)
            .or_else(|_| URL_SAFE.decode(encoded))
            .ok()?;
        let decoded = String::from_utf8(bytes).ok()?;
        if decoded.starts_with("http://") || decoded.starts_with("https://") {
            return Some(decoded);
        }
        return None;
    }
    Some(url.into())
}

async fn searxng_search(
    client: &Client,
    config: &WebConfig,
    query: &str,
    count: usize,
) -> Result<Vec<SearchResult>, String> {
    let base = config.searxng_url.trim_end_matches('/');
    let endpoint = if base.ends_with("/search") {
        base.to_string()
    } else {
        format!("{base}/search")
    };
    let url = reqwest::Url::parse(&endpoint)
        .map_err(|_| "SearXNG 地址不是合法 URL".to_string())?;
    let response = client
        .get(url)
        .query(&[
            ("q", query),
            ("format", "json"),
            ("pageno", "1"),
        ])
        .header(ACCEPT, "application/json")
        .send()
        .await
        .map_err(|error| format!("SearXNG 请求失败：{error}"))?;
    let status = response.status();
    if !status.is_success() {
        let hint = if status.as_u16() == 403 {
            "（403 通常表示实例未启用 JSON API，请在 settings.yml 的 search.formats 中加入 json）"
        } else {
            ""
        };
        return Err(format!(
            "SearXNG 返回 HTTP {}{hint}",
            status.as_u16()
        ));
    }
    let text = response
        .text()
        .await
        .map_err(|error| format!("读取 SearXNG 响应失败：{error}"))?;
    parse_searxng_json(&text, count)
}

fn parse_searxng_json(text: &str, limit: usize) -> Result<Vec<SearchResult>, String> {
    let value: Value = serde_json::from_str(text)
        .map_err(|error| format!("SearXNG 返回的不是合法 JSON：{error}"))?;
    let items = value
        .get("results")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut results: Vec<SearchResult> = Vec::new();
    for item in items {
        if results.len() >= limit {
            break;
        }
        let Some(url) = item.get("url").and_then(Value::as_str) else {
            continue;
        };
        let Ok(parsed) = reqwest::Url::parse(url) else {
            continue;
        };
        if !matches!(parsed.scheme(), "http" | "https") {
            continue;
        }
        let url = parsed.to_string();
        if results.iter().any(|result| result.url == url) {
            continue;
        }
        let title = item
            .get("title")
            .and_then(Value::as_str)
            .map(normalize_whitespace)
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| url.clone());
        let snippet = item
            .get("content")
            .and_then(Value::as_str)
            .map(normalize_whitespace)
            .unwrap_or_default();
        let published = item
            .get("publishedDate")
            .and_then(Value::as_str)
            .map(normalize_whitespace)
            .filter(|text| !text.is_empty());
        results.push(SearchResult {
            title,
            url,
            snippet,
            published,
        });
    }
    Ok(results)
}

fn format_results(query: &str, results: &[SearchResult]) -> String {
    if results.is_empty() {
        return format!("未找到与「{query}」相关的结果。");
    }
    let mut output = format!("搜索词：{query}\n共 {} 条结果：\n\n", results.len());
    for (index, result) in results.iter().enumerate() {
        output.push_str(&format!("{}. {}\n   URL: {}\n", index + 1, result.title, result.url));
        if let Some(published) = &result.published {
            output.push_str(&format!("   日期: {published}\n"));
        }
        if !result.snippet.is_empty() {
            output.push_str(&format!("   摘要: {}\n", result.snippet));
        }
        if index + 1 < results.len() {
            output.push('\n');
        }
    }
    output.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bing_results_and_decodes_redirects() {
        let html = r#"
            <html><body><ol id="b_results">
              <li class="b_algo">
                <h2><a href="https://www.bing.com/ck/a?!&&p=abc&u=a1aHR0cHM6Ly9leGFtcGxlLmNvbS9h&ntb=1"><strong>示例</strong> 标题</a></h2>
                <div class="b_caption"><p class="b_lineclamp2">这是<strong>摘要</strong>。</p><span class="news_dt">2026-01-02</span></div>
              </li>
              <li class="b_algo b_ad">
                <h2><a href="https://ads.example.com/">广告</a></h2>
              </li>
              <li class="b_algo">
                <h2><a href="https://example.org/">第二条</a></h2>
                <div class="b_caption"><p>另一个摘要</p></div>
              </li>
            </ol></body></html>
        "#;
        let results = parse_bing_html(html, 10);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].title, "示例 标题");
        assert_eq!(results[0].url, "https://example.com/a");
        assert_eq!(results[0].snippet, "这是摘要。");
        assert_eq!(results[0].published.as_deref(), Some("2026-01-02"));
        assert_eq!(results[1].url, "https://example.org/");
    }

    #[test]
    fn resolves_bing_direct_and_redirect_urls() {
        assert_eq!(
            resolve_bing_href("/relative").as_deref(),
            Some("https://cn.bing.com/relative")
        );
        assert_eq!(
            resolve_bing_href("https://www.bing.com/ck/a?u=a1aHR0cHM6Ly9leGFtcGxlLmNvbS9h").as_deref(),
            Some("https://example.com/a")
        );
        assert_eq!(resolve_bing_href("javascript:alert(1)"), None);
    }

    #[test]
    fn parses_searxng_json() {
        let json = r#"{
            "results": [
                {"title": " 第一条 ", "url": "https://example.com/a", "content": "  摘要\n文本 ", "publishedDate": "2026-01-01"},
                {"title": "", "url": "https://example.com/b", "content": ""},
                {"title": "坏链接", "url": "javascript:alert(1)"}
            ]
        }"#;
        let results = parse_searxng_json(json, 10).unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].title, "第一条");
        assert_eq!(results[0].snippet, "摘要 文本");
        assert_eq!(results[1].title, "https://example.com/b");
    }

    #[test]
    fn formats_results() {
        let results = vec![SearchResult {
            title: "标题".to_string(),
            url: "https://example.com".to_string(),
            snippet: "摘要".to_string(),
            published: None,
        }];
        let text = format_results("rust", &results);
        assert!(text.contains("1. 标题"));
        assert!(text.contains("URL: https://example.com"));
        assert!(text.contains("摘要: 摘要"));
    }

    #[tokio::test]
    #[ignore = "需要外网访问 cn.bing.com"]
    async fn live_bing_search() {
        let config = WebConfig {
            max_results: 3,
            ..WebConfig::default()
        };
        let text = execute_search(&config, "深度求索 DeepSeek", 3)
            .await
            .expect("Bing 搜索应成功");
        eprintln!("{text}");
        assert!(text.contains("http"), "应返回带 URL 的结果");
        assert!(text.contains("URL:"), "应包含 URL 行");
    }

    #[tokio::test]
    async fn queries_searxng_json_endpoint() {
        use tiny_http::{Header, Response, Server, StatusCode};

        let server = Server::http("127.0.0.1:0").unwrap();
        let addr = server.server_addr().to_ip().unwrap();
        let handle = std::thread::spawn(move || {
            let request = server.recv().unwrap();
            let url = request.url().to_string();
            let ok = url.starts_with("/search?")
                && url.contains("q=")
                && url.contains("format=json");
            let response = Response::from_string(
                r#"{"results":[{"title":"Mock 结果","url":"https://example.com/mock","content":"模拟摘要"}]}"#,
            )
            .with_status_code(if ok { StatusCode(200) } else { StatusCode(404) })
            .with_header(
                Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap(),
            );
            request.respond(response).unwrap();
        });
        let config = WebConfig {
            provider: WebSearchProvider::Searxng,
            searxng_url: format!("http://{addr}"),
            max_results: 3,
            ..WebConfig::default()
        };
        let text = execute_search(&config, "测试", 3).await.unwrap();
        assert!(text.contains("Mock 结果"));
        assert!(text.contains("https://example.com/mock"));
        assert!(text.contains("模拟摘要"));
        handle.join().unwrap();
    }
}
