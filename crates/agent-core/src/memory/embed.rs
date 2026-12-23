//! OpenAI-compatible `/embeddings` client used by the memory index.

use std::time::Duration;

use serde::Deserialize;
use serde_json::json;

use super::config::MemoryEmbeddingConfig;
use crate::error::{Error, Result};

#[derive(Clone)]
pub struct EmbeddingClient {
    http: reqwest::Client,
    base_url: String,
    api_key: String,
    model: String,
    dimensions: Option<usize>,
    batch_size: usize,
}

#[derive(Deserialize)]
struct EmbeddingResponse {
    data: Vec<EmbeddingData>,
}

#[derive(Deserialize)]
struct EmbeddingData {
    embedding: Vec<f32>,
    #[serde(default)]
    index: Option<usize>,
}

impl EmbeddingClient {
    pub fn new(config: &MemoryEmbeddingConfig) -> Result<Self> {
        config.validate()?;
        let http = reqwest::Client::builder()
            .user_agent("MinAgent/0.1")
            .timeout(Duration::from_secs(config.timeout_secs))
            .build()
            .map_err(|error| Error::Memory(format!("创建 embedding HTTP 客户端失败: {error}")))?;
        Ok(Self {
            http,
            base_url: config.normalized_base_url(),
            api_key: config.effective_api_key().trim().to_string(),
            model: config.model.trim().to_string(),
            dimensions: config.dimensions,
            batch_size: config.batch_size.max(1),
        })
    }

    /// Embed all inputs, splitting into configured batches. Order is preserved.
    pub async fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>> {
        if inputs.is_empty() {
            return Ok(Vec::new());
        }
        let mut vectors = Vec::with_capacity(inputs.len());
        for batch in inputs.chunks(self.batch_size) {
            let mut batch_vectors = self.embed_batch(batch).await?;
            vectors.append(&mut batch_vectors);
        }
        Ok(vectors)
    }

    async fn embed_batch(&self, batch: &[String]) -> Result<Vec<Vec<f32>>> {
        let mut body = json!({
            "model": self.model,
            "input": batch,
        });
        if let Some(dimensions) = self.dimensions {
            body["dimensions"] = json!(dimensions);
        }
        let url = format!("{}/embeddings", self.base_url);
        let mut last_error = None;
        for attempt in 0..3u64 {
            let response = self
                .http
                .post(&url)
                .bearer_auth(&self.api_key)
                .json(&body)
                .send()
                .await;
            match response {
                Ok(response) if response.status().is_success() => {
                    let value: EmbeddingResponse = response.json().await.map_err(|error| {
                        Error::Memory(format!("embedding 响应不是合法 JSON: {error}"))
                    })?;
                    return parse_response(value, batch.len());
                }
                Ok(response)
                    if matches!(response.status().as_u16(), 429 | 500 | 502 | 503 | 504)
                        && attempt < 2 =>
                {
                    let status = response.status().as_u16();
                    last_error = Some(format!("embedding 服务返回 HTTP {status}"));
                }
                Ok(response) => {
                    let status = response.status().as_u16();
                    let text = response.text().await.unwrap_or_default();
                    return Err(Error::Memory(format!(
                        "embedding 服务返回 HTTP {status}: {}",
                        truncate_chars(&text, 300)
                    )));
                }
                Err(error) if attempt < 2 => {
                    last_error = Some(format!("embedding 请求失败: {error}"));
                }
                Err(error) => {
                    return Err(Error::Memory(format!("embedding 请求失败: {error}")));
                }
            }
            tokio::time::sleep(Duration::from_millis(250 * (attempt + 1))).await;
        }
        Err(Error::Memory(
            last_error.unwrap_or_else(|| "embedding 请求失败".to_string()),
        ))
    }
}

fn parse_response(response: EmbeddingResponse, expected: usize) -> Result<Vec<Vec<f32>>> {
    if response.data.len() != expected {
        return Err(Error::Memory(format!(
            "embedding 返回数量不匹配：期望 {expected}，实际 {}",
            response.data.len()
        )));
    }
    let mut items = response.data;
    if items.iter().all(|item| item.index.is_some()) {
        items.sort_by_key(|item| item.index.unwrap_or(0));
    }
    let mut dimensions = None;
    let mut vectors = Vec::with_capacity(items.len());
    for item in items {
        if item.embedding.is_empty() {
            return Err(Error::Memory("embedding 返回了空向量".to_string()));
        }
        if let Some(expected) = dimensions {
            if expected != item.embedding.len() {
                return Err(Error::Memory(
                    "embedding 批次内向量维度不一致".to_string(),
                ));
            }
        } else {
            dimensions = Some(item.embedding.len());
        }
        if item.embedding.iter().any(|value| !value.is_finite()) {
            return Err(Error::Memory("embedding 包含非有限数值".to_string()));
        }
        vectors.push(item.embedding);
    }
    Ok(vectors)
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut output: String = text.chars().take(max).collect();
        output.push('…');
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn parses_and_orders_batches() {
        let response = EmbeddingResponse {
            data: vec![
                EmbeddingData {
                    embedding: vec![0.0, 1.0],
                    index: Some(1),
                },
                EmbeddingData {
                    embedding: vec![1.0, 0.0],
                    index: Some(0),
                },
            ],
        };
        let vectors = parse_response(response, 2).unwrap();
        assert_eq!(vectors[0], vec![1.0, 0.0]);
    }

    #[test]
    fn rejects_missing_vectors() {
        let response = EmbeddingResponse { data: Vec::new() };
        assert!(parse_response(response, 1).is_err());
    }

    #[tokio::test]
    async fn embeds_against_an_openai_compatible_endpoint() {
        use tiny_http::{Header, Response, Server, StatusCode};

        let server = Arc::new(Server::http("127.0.0.1:0").unwrap());
        let address = server.server_addr().to_ip().unwrap();
        let worker = std::thread::spawn(move || {
            let request = server.recv().unwrap();
            let body = format!(
                r#"{{"data":[{{"index":0,"embedding":[0.5,0.25]}}]}}"#
            );
            let response = Response::from_string(body)
                .with_status_code(StatusCode(200))
                .with_header(Header::from_bytes("content-type", "application/json").unwrap());
            request.respond(response).unwrap();
        });
        let config = MemoryEmbeddingConfig {
            base_url: format!("http://{}/v1", address),
            api_key: "test-key".to_string(),
            model: "test-embed".to_string(),
            dimensions: Some(2),
            batch_size: 8,
            timeout_secs: 5,
        };
        let client = EmbeddingClient::new(&config).unwrap();
        let vectors = client.embed(&["hello".to_string()]).await.unwrap();
        assert_eq!(vectors, vec![vec![0.5, 0.25]]);
        worker.join().unwrap();
    }
}
