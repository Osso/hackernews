use anyhow::Result;
use reqwest::Client;
use serde::Deserialize;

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
    #[serde(default, rename = "type")]
    pub item_type: Option<String>,
    #[serde(default)]
    pub kids: Option<Vec<u64>>,
    #[serde(default)]
    pub descendants: Option<u64>,
    #[serde(default)]
    pub parent: Option<u64>,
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
    #[serde(default)]
    pub submitted: Option<Vec<u64>>,
}

pub struct HnClient {
    http: Client,
}

impl HnClient {
    pub fn new() -> Self {
        Self {
            http: Client::new(),
        }
    }

    pub async fn story_ids(&self, feed: &str) -> Result<Vec<u64>> {
        let url = format!("{BASE_URL}/{feed}.json");
        let ids: Vec<u64> = self.http.get(&url).send().await?.json().await?;
        Ok(ids)
    }

    pub async fn item(&self, id: u64) -> Result<Item> {
        let url = format!("{BASE_URL}/item/{id}.json");
        let item: Item = self.http.get(&url).send().await?.json().await?;
        Ok(item)
    }

    pub async fn items(&self, ids: &[u64]) -> Vec<Item> {
        let futs: Vec<_> = ids.iter().map(|&id| self.item(id)).collect();
        let results = futures::future::join_all(futs).await;
        results.into_iter().filter_map(|r| r.ok()).collect()
    }

    pub async fn user(&self, username: &str) -> Result<User> {
        let url = format!("{BASE_URL}/user/{username}.json");
        let user: User = self.http.get(&url).send().await?.json().await?;
        Ok(user)
    }
}
