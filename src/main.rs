//! gh-skel — скелет GitHub-клиента на Rust (проект 6 серии).
//!
//! Паттерны взяты из rgitui (MIT, 292★):
//! - сетевые git-операции (clone/push) делегируются системному `git` — надёжно,
//!   работает с ключами/токенами пользователя, не надо реализовывать протокол
//! - API (списки, метаданные) — прямой HTTP через reqwest, не octocrab:
//!   меньше зависимостей, полный контроль над эндпоинтами
//!
//! Токен: env GITHUB_TOKEN → либо `gh auth token` (уже настроен у пользователя).

use serde::Deserialize;

const API: &str = "https://api.github.com";

#[derive(Debug, Deserialize)]
struct Repo {
    full_name: String,
    #[serde(default)]
    description: Option<String>,
    stargazers_count: u64,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    private: bool,
}

/// Токен из окружения или из gh CLI (у Саня gh авторизован).
fn token() -> Option<String> {
    if let Ok(t) = std::env::var("GITHUB_TOKEN") {
        if !t.trim().is_empty() {
            return Some(t.trim().to_string());
        }
    }
    let out = std::process::Command::new("gh")
        .args(["auth", "token"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let t = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if t.is_empty() { None } else { Some(t) }
}

fn client() -> reqwest::Client {
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(
        reqwest::header::ACCEPT,
        "application/vnd.github+json".parse().unwrap(),
    );
    headers.insert("X-GitHub-Api-Version", "2022-11-28".parse().unwrap());
    if let Some(t) = token() {
        headers.insert(
            reqwest::header::AUTHORIZATION,
            format!("Bearer {t}").parse().unwrap(),
        );
    }
    reqwest::Client::builder()
        .user_agent("gh-skel/0.1 (Hermes)")
        .timeout(std::time::Duration::from_secs(25))
        .default_headers(headers)
        .build()
        .expect("client")
}

/// Мои репозитории, отсортированные по дате обновления.
async fn my_repos() -> Result<Vec<Repo>, String> {
    let url = format!("{API}/user/repos?sort=updated&per_page=15");
    let resp = client().get(&url).send().await.map_err(|e| format!("Сеть: {e}"))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("API {status}: {body:.200}"));
    }
    serde_json::from_str(&body).map_err(|e| format!("JSON: {e}"))
}

/// Сетевые git-операции — через системный git (паттерн rgitui).
fn git_network(args: &[&str]) -> Result<String, String> {
    let mut cmd = std::process::Command::new("git");
    cmd.args(args);
    cmd.env("GIT_TERMINAL_PROMPT", "0"); // не спрашивать пароль
    let out = cmd.output().map_err(|e| format!("git не запустился: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[tokio::main]
async fn main() {
    println!("=== gh-skel: живой тест GitHub API ===\n");

    match token() {
        Some(t) => println!("Токен: найден ({}…)", &t[..t.len().min(7)]),
        None => println!("Токен: НЕ найден — только публичные запросы"),
    }

    println!("\n--- Мои репозитории (последние 15) ---");
    match my_repos().await {
        Ok(repos) => {
            println!("Всего: {}\n", repos.len());
            for r in &repos {
                let lock = if r.private { "🔒 " } else { "" };
                let desc: String = r.description.as_deref().unwrap_or("").chars().take(45).collect();
                println!(
                    "  {lock}{:<38} ★{:<4} {:<12} {}",
                    r.full_name,
                    r.stargazers_count,
                    r.language.as_deref().unwrap_or("—"),
                    desc
                );
            }
        }
        Err(e) => println!("  Ошибка: {e}"),
    }

    println!("\n--- Системный git (паттерн делегирования) ---");
    match git_network(&["--version"]) {
        Ok(v) => println!("  ✓ {v}"),
        Err(e) => println!("  ✗ {e}"),
    }
    match git_network(&["config", "--get", "user.name"]) {
        Ok(v) => println!("  git user.name = {v}"),
        Err(_) => println!("  git user.name не задан"),
    }

    println!("\nГотово. Скелет — основа будущего GitHub-клиента (проект 6).");
}
