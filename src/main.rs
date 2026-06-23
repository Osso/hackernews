mod client;
mod display;

use anyhow::Result;
use clap::{Parser, Subcommand};
use client::HnClient;

#[derive(Parser)]
#[command(name = "hackernews", about = "Hacker News CLI")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Browse stories (top, new, best, ask, show)
    Feed {
        /// Feed type: top, new, best, ask, show
        #[arg(short, long, default_value = "top")]
        feed: String,
        /// Number of stories to show
        #[arg(short, long, default_value = "25")]
        limit: usize,
    },
    /// Show a specific item (story or comment)
    Item {
        /// Item ID
        id: u64,
    },
    /// Show comments for a story
    Comments {
        /// Story ID
        id: u64,
        /// Max depth of comment tree
        #[arg(short, long, default_value = "3")]
        depth: usize,
    },
    /// Search stories (via Algolia HN Search API)
    Search {
        /// Search query
        query: String,
        /// Number of results
        #[arg(short, long, default_value = "10")]
        limit: usize,
    },
    /// Show user profile
    User {
        /// Username
        username: String,
    },
}

#[tokio::main]
#[cfg(not(test))]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let hn = HnClient::new();

    match cli.command {
        Commands::Feed { feed, limit } => cmd_feed(&hn, &feed, limit).await,
        Commands::Item { id } => cmd_item(&hn, id).await,
        Commands::Comments { id, depth } => cmd_comments(&hn, id, depth).await,
        Commands::Search { query, limit } => cmd_search(&query, limit).await,
        Commands::User { username } => cmd_user(&hn, &username).await,
    }
}

async fn cmd_feed(hn: &HnClient, feed: &str, limit: usize) -> Result<()> {
    let feed_name = match feed {
        "top" => "topstories",
        "new" => "newstories",
        "best" => "beststories",
        "ask" => "askstories",
        "show" => "showstories",
        other => anyhow::bail!("Unknown feed: {other}. Use: top, new, best, ask, show"),
    };
    let ids = hn.story_ids(feed_name).await?;
    let ids: Vec<u64> = ids.into_iter().take(limit).collect();
    let items = hn.items(&ids).await;
    display::print_story_list(&items);
    Ok(())
}

async fn cmd_item(hn: &HnClient, id: u64) -> Result<()> {
    let item = hn.item(id).await?;
    display::print_item_detail(&item);
    Ok(())
}

async fn cmd_comments(hn: &HnClient, id: u64, max_depth: usize) -> Result<()> {
    let item = hn.item(id).await?;
    display::print_item_detail(&item);
    println!("---");
    println!();

    if let Some(kids) = &item.kids {
        print_comment_tree(hn, kids, 0, max_depth).await;
    }
    Ok(())
}

async fn print_comment_tree(hn: &HnClient, ids: &[u64], depth: usize, max_depth: usize) {
    if depth >= max_depth {
        return;
    }
    let items = hn.items(ids).await;
    for item in &items {
        display::print_comment(item, depth);
        if let Some(kids) = &item.kids {
            Box::pin(print_comment_tree(hn, kids, depth + 1, max_depth)).await;
        }
    }
}

#[cfg(not(test))]
async fn cmd_search(query: &str, limit: usize) -> Result<()> {
    cmd_search_with_base_url(query, limit, "https://hn.algolia.com/api/v1").await
}

async fn cmd_search_with_base_url(query: &str, limit: usize, base_url: &str) -> Result<()> {
    let client = reqwest::Client::new();
    let url = format!(
        "{}/search?query={}&hitsPerPage={limit}",
        base_url.trim_end_matches('/'),
        urlencoding::encode(query)
    );
    let resp: serde_json::Value = client.get(&url).send().await?.json().await?;

    let empty = vec![];
    let hits = resp["hits"].as_array().unwrap_or(&empty);
    for (i, hit) in hits.iter().enumerate() {
        let title = hit["title"].as_str().unwrap_or("[untitled]");
        let points = hit["points"].as_u64().unwrap_or(0);
        let author = hit["author"].as_str().unwrap_or("unknown");
        let comments = hit["num_comments"].as_u64().unwrap_or(0);
        let object_id = hit["objectID"].as_str().unwrap_or("");
        let url = hit["url"].as_str();

        let idx = i + 1;
        println!("{idx:>3}. {title}");
        if let Some(u) = url {
            if let Some(d) = extract_search_domain(u) {
                println!("     ({d})");
            }
        }
        println!("     {points} pts | {author} | {comments} comments | id:{object_id}");
        println!();
    }
    Ok(())
}

fn extract_search_domain(url: &str) -> Option<String> {
    let after = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let host = after.split('/').next()?;
    Some(host.strip_prefix("www.").unwrap_or(host).to_string())
}

async fn cmd_user(hn: &HnClient, username: &str) -> Result<()> {
    let user = hn.user(username).await?;
    println!("User: {}", user.id);
    println!("Karma: {}", user.karma);

    let created = display::format_time_ago(user.created);
    println!("Created: {created}");

    if let Some(about) = &user.about {
        let decoded = html_escape::decode_html_entities(about);
        println!();
        println!("{decoded}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpListener};
    use std::sync::{Arc, Mutex};
    use std::thread;

    struct MockApi {
        base_url: String,
        requests: Arc<Mutex<Vec<String>>>,
    }

    impl MockApi {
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
                    let body = response_for(request_line);
                    server_requests.lock().unwrap().push(request);
                    let response = format!(
                        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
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

        fn hn_client(&self) -> HnClient {
            HnClient::new_with_base_url(self.base_url.clone())
        }

        fn requests(&self) -> Vec<String> {
            self.requests.lock().unwrap().clone()
        }
    }

    fn display_addr(addr: SocketAddr) -> String {
        format!("{}:{}", addr.ip(), addr.port())
    }

    fn response_for(request_line: &str) -> &'static str {
        if request_line.starts_with("GET /topstories.json") {
            return "[1,2]";
        }
        if request_line.starts_with("GET /newstories.json")
            || request_line.starts_with("GET /beststories.json")
            || request_line.starts_with("GET /askstories.json")
            || request_line.starts_with("GET /showstories.json")
        {
            return "[1]";
        }
        if request_line.starts_with("GET /item/1.json") {
            return r#"{"id":1,"title":"Story","url":"https://example.com/a","by":"alice","score":5,"time":100,"descendants":1,"kids":[2]}"#;
        }
        if request_line.starts_with("GET /item/2.json") {
            return r#"{"id":2,"text":"<p>Comment</p>","by":"bob","time":90}"#;
        }
        if request_line.starts_with("GET /user/alice.json") {
            return r#"{"id":"alice","created":50,"karma":123,"about":"A &amp; B"}"#;
        }
        if request_line.starts_with("GET /search?") {
            return r#"{"hits":[{"title":"Hit","points":9,"author":"carol","num_comments":4,"objectID":"77","url":"https://www.example.org/post"},{"points":0}]}"#;
        }
        "{}"
    }

    #[test]
    fn parses_cli_commands() {
        assert!(matches!(
            Cli::try_parse_from(["hackernews", "feed", "--feed", "new", "--limit", "5"])
                .unwrap()
                .command,
            Commands::Feed { feed, limit } if feed == "new" && limit == 5
        ));
        assert!(matches!(
            Cli::try_parse_from(["hackernews", "comments", "42", "--depth", "2"])
                .unwrap()
                .command,
            Commands::Comments { id: 42, depth: 2 }
        ));
    }

    #[tokio::test]
    async fn feed_item_comments_and_user_commands_use_hn_client() {
        let server = MockApi::start();
        let hn = server.hn_client();

        cmd_feed(&hn, "top", 1).await.unwrap();
        cmd_feed(&hn, "new", 1).await.unwrap();
        cmd_feed(&hn, "best", 1).await.unwrap();
        cmd_feed(&hn, "ask", 1).await.unwrap();
        cmd_feed(&hn, "show", 1).await.unwrap();
        cmd_item(&hn, 1).await.unwrap();
        cmd_comments(&hn, 1, 2).await.unwrap();
        cmd_comments(&hn, 2, 0).await.unwrap();
        cmd_user(&hn, "alice").await.unwrap();
        assert!(cmd_feed(&hn, "bad", 1).await.is_err());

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
                .any(|request| request.starts_with("GET /item/2.json"))
        );
        assert!(
            requests
                .iter()
                .any(|request| request.starts_with("GET /user/alice.json"))
        );
    }

    #[tokio::test]
    async fn search_uses_encoded_query_and_formats_hits() {
        let server = MockApi::start();

        cmd_search_with_base_url("rust async", 2, &server.base_url)
            .await
            .unwrap();

        let requests = server.requests();
        assert!(requests.iter().any(|request| {
            request.starts_with("GET /search?query=rust%20async&hitsPerPage=2")
        }));
    }

    #[test]
    fn extracts_search_domain() {
        assert_eq!(
            extract_search_domain("https://www.example.com/path"),
            Some("example.com".to_string())
        );
        assert_eq!(extract_search_domain("mailto:test@example.com"), None);
    }
}
