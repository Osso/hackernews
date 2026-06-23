use anyhow::Result;
use reqwest::Client;
use serde::Deserialize;

#[cfg(not(test))]
const BASE_URL: &str = "https://hacker-news.firebaseio.com/v0";

#[derive(Debug, Deserialize)]
pub struct Item {
    pub id: u64,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub by: Option<String>,
    #[serde(default)]
    pub score: Option<i64>,
    #[serde(default)]
    pub time: Option<u64>,
    #[serde(default)]
    pub kids: Option<Vec<u64>>,
    #[serde(default)]
    pub descendants: Option<u64>,
    #[serde(default)]
    pub dead: Option<bool>,
    #[serde(default)]
    pub deleted: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct User {
    pub id: String,
    pub created: u64,
    pub karma: i64,
    #[serde(default)]
    pub about: Option<String>,
}

pub struct HnClient {
    http: Client,
    base_url: String,
}

impl HnClient {
    #[cfg(not(test))]
    pub fn new() -> Self {
        Self::new_with_base_url(BASE_URL.to_string())
    }

    pub fn new_with_base_url(base_url: String) -> Self {
        Self {
            http: Client::new(),
            base_url: base_url.trim_end_matches('/').to_string(),
        }
    }

    pub async fn story_ids(&self, feed: &str) -> Result<Vec<u64>> {
        let url = format!("{}/{feed}.json", self.base_url);
        let ids: Vec<u64> = self.http.get(&url).send().await?.json().await?;
        Ok(ids)
    }

    pub async fn item(&self, id: u64) -> Result<Item> {
        let url = format!("{}/item/{id}.json", self.base_url);
        let item: Item = self.http.get(&url).send().await?.json().await?;
        Ok(item)
    }

    pub async fn items(&self, ids: &[u64]) -> Vec<Item> {
        let futs: Vec<_> = ids.iter().map(|&id| self.item(id)).collect();
        let results = futures::future::join_all(futs).await;
        results.into_iter().filter_map(|r| r.ok()).collect()
    }

    pub async fn user(&self, username: &str) -> Result<User> {
        let url = format!("{}/user/{username}.json", self.base_url);
        let user: User = self.http.get(&url).send().await?.json().await?;
        Ok(user)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpListener};
    use std::sync::{Arc, Mutex};
    use std::thread;

    struct MockHn {
        base_url: String,
        requests: Arc<Mutex<Vec<String>>>,
    }

    impl MockHn {
        fn start() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let requests = Arc::new(Mutex::new(Vec::new()));
            let server_requests = Arc::clone(&requests);

            thread::spawn(move || {
                for stream in listener.incoming() {
                    let mut stream = stream.unwrap();
                    let mut buffer = [0_u8; 4096];
                    let bytes_read = stream.read(&mut buffer).unwrap();
                    let request = String::from_utf8_lossy(&buffer[..bytes_read]).to_string();
                    let request_line = request.lines().next().unwrap_or_default();
                    let (status, body) = response_for(request_line);
                    server_requests.lock().unwrap().push(request);
                    let response = format!(
                        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    stream.write_all(response.as_bytes()).unwrap();
                }
            });

            Self {
                base_url: format!("http://{}", display_addr(addr)),
                requests,
            }
        }

        fn requests(&self) -> Vec<String> {
            self.requests.lock().unwrap().clone()
        }
    }

    fn display_addr(addr: SocketAddr) -> String {
        format!("{}:{}", addr.ip(), addr.port())
    }

    fn response_for(request_line: &str) -> (&'static str, &'static str) {
        if request_line.starts_with("GET /topstories.json") {
            return ("200 OK", "[1,2,500]");
        }
        if request_line.starts_with("GET /item/1.json") {
            return (
                "200 OK",
                r#"{"id":1,"title":"Story","url":"https://example.com/a","by":"alice","score":5,"time":100,"descendants":2,"kids":[2]}"#,
            );
        }
        if request_line.starts_with("GET /item/2.json") {
            return (
                "200 OK",
                r#"{"id":2,"text":"<p>Hi</p>","by":"bob","time":90}"#,
            );
        }
        if request_line.starts_with("GET /item/500.json") {
            return ("500 Internal Server Error", r#"{"error":"boom"}"#);
        }
        if request_line.starts_with("GET /user/alice.json") {
            return (
                "200 OK",
                r#"{"id":"alice","created":50,"karma":123,"about":"A &amp; B","submitted":[1,2]}"#,
            );
        }
        ("404 Not Found", r#"{"error":"missing"}"#)
    }

    #[tokio::test]
    async fn fetches_story_ids_items_and_users_from_configured_base_url() {
        let server = MockHn::start();
        let client = HnClient::new_with_base_url(server.base_url.clone());

        assert_eq!(
            client.story_ids("topstories").await.unwrap(),
            vec![1, 2, 500]
        );
        assert_eq!(
            client.item(1).await.unwrap().title.as_deref(),
            Some("Story")
        );
        assert_eq!(client.user("alice").await.unwrap().karma, 123);

        let requests = server.requests();
        assert!(
            requests
                .iter()
                .any(|request| request.starts_with("GET /topstories.json"))
        );
        assert!(
            requests
                .iter()
                .any(|request| request.starts_with("GET /item/1.json"))
        );
        assert!(
            requests
                .iter()
                .any(|request| request.starts_with("GET /user/alice.json"))
        );
    }

    #[tokio::test]
    async fn items_returns_only_successfully_loaded_items() {
        let server = MockHn::start();
        let client = HnClient::new_with_base_url(server.base_url);

        let items = client.items(&[1, 500, 2]).await;

        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, 1);
        assert_eq!(items[1].id, 2);
    }
}
