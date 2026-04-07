use crate::client::Item;

pub fn format_time_ago(timestamp: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let diff = now.saturating_sub(timestamp);

    if diff < 60 {
        format!("{diff}s ago")
    } else if diff < 3600 {
        format!("{}m ago", diff / 60)
    } else if diff < 86400 {
        format!("{}h ago", diff / 3600)
    } else {
        format!("{}d ago", diff / 86400)
    }
}

pub fn print_story_list(items: &[Item]) {
    for (i, item) in items.iter().enumerate() {
        let title = item.title.as_deref().unwrap_or("[untitled]");
        let score = item.score.unwrap_or(0);
        let by = item.by.as_deref().unwrap_or("unknown");
        let comments = item.descendants.unwrap_or(0);
        let age = item.time.map(format_time_ago).unwrap_or_default();
        let domain = extract_domain(item.url.as_deref());

        let idx = i + 1;
        println!("{idx:>3}. {title}");
        if let Some(d) = &domain {
            println!("     ({d})");
        }
        println!(
            "     {score} pts | {by} | {age} | {comments} comments | id:{}",
            item.id
        );
        println!();
    }
}

pub fn print_item_detail(item: &Item) {
    let title = item.title.as_deref().unwrap_or("[untitled]");
    let score = item.score.unwrap_or(0);
    let by = item.by.as_deref().unwrap_or("unknown");
    let comments = item.descendants.unwrap_or(0);
    let age = item.time.map(format_time_ago).unwrap_or_default();

    println!("{title}");
    if let Some(url) = &item.url {
        println!("{url}");
    }
    println!("{score} pts | {by} | {age} | {comments} comments");
    println!();

    if let Some(text) = &item.text {
        let decoded = html_escape::decode_html_entities(text);
        let plain = strip_html(&decoded);
        println!("{plain}");
    }
}

pub fn print_comment(item: &Item, depth: usize) {
    if item.deleted.unwrap_or(false) || item.dead.unwrap_or(false) {
        return;
    }
    let indent = "  ".repeat(depth);
    let by = item.by.as_deref().unwrap_or("[deleted]");
    let age = item.time.map(format_time_ago).unwrap_or_default();

    println!("{indent}{by} | {age}");
    if let Some(text) = &item.text {
        let decoded = html_escape::decode_html_entities(text);
        let plain = strip_html(&decoded);
        for line in plain.lines() {
            println!("{indent}  {line}");
        }
    }
    println!();
}

fn extract_domain(url: Option<&str>) -> Option<String> {
    let url = url?;
    let after_scheme = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let host = after_scheme.split('/').next()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    Some(host.to_string())
}

fn strip_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    let mut tag_buf = String::new();

    for ch in s.chars() {
        match ch {
            '<' => {
                in_tag = true;
                tag_buf.clear();
            }
            '>' if in_tag => {
                in_tag = false;
                if tag_buf.eq_ignore_ascii_case("p") || tag_buf.eq_ignore_ascii_case("br") {
                    out.push('\n');
                }
            }
            _ if in_tag => tag_buf.push(ch),
            _ => out.push(ch),
        }
    }
    out
}
