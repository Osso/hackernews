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

async fn cmd_search(query: &str, limit: usize) -> Result<()> {
    let client = reqwest::Client::new();
    let url = format!(
        "https://hn.algolia.com/api/v1/search?query={}&hitsPerPage={limit}",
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
