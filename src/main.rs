//! gh-skel — скелет GitHub-клиента на Rust (проект 6 серии).
//!
//! Паттерны взяты из rgitui (MIT, 292★):
//! - сетевые git-операции (clone/push) делегируются системному `git` — надёжно,
//!   работает с ключами/токенами пользователя, не надо реализовывать протокол
//! - API (списки, метаданные) — прямой HTTP через reqwest, не octocrab:
//!   меньше зависимостей, полный контроль над эндпоинтами
//!
//! Токен: env GITHUB_TOKEN → либо `gh auth token` (уже настроен у пользователя).
//!
//! CLI: аргументы разбираются вручную (без clap), подкоманды:
//!   repos [--limit N]
//!   pulls <owner/repo> [--state open|closed|all]
//!   issues <owner/repo> [--state open|closed|all]
//!   whoami
//!   git -- <args...>

use serde::Deserialize;

const API: &str = "https://api.github.com";

// ---------------------------------------------------------------------------
// Модели API
// ---------------------------------------------------------------------------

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

/// Pull request: номер, заголовок, автор, состояние, комментарии, дата, URL,
/// плюс draft-флаг, base/head ветки и mergeable.
#[derive(Debug, Deserialize)]
struct Pull {
    number: u64,
    title: String,
    html_url: String,
    state: String,
    #[serde(default)]
    draft: bool,
    comments: u64,
    updated_at: String,
    #[serde(default)]
    mergeable: Option<bool>,
    user: User,
    base: BranchRef,
    head: BranchRef,
}

/// Issue: номер, заголовок, автор, состояние, комментарии, дата, URL.
#[derive(Debug, Deserialize)]
struct Issue {
    number: u64,
    title: String,
    html_url: String,
    state: String,
    comments: u64,
    updated_at: String,
    user: User,
}

#[derive(Debug, Deserialize)]
struct User {
    login: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    email: Option<String>,
}

/// Ссылка на ветку внутри PR (base/head).
#[derive(Debug, Deserialize)]
struct BranchRef {
    #[serde(rename = "ref")]
    ref_name: String,
}

// ---------------------------------------------------------------------------
// Разбор аргументов (чистые функции — покрыты тестами)
// ---------------------------------------------------------------------------

/// Состояние для pulls/issues.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Open,
    Closed,
    All,
}

impl State {
    /// Строковое значение для query-параметра GitHub API.
    fn as_str(self) -> &'static str {
        match self {
            State::Open => "open",
            State::Closed => "closed",
            State::All => "all",
        }
    }

    /// Парсинг значения `--state`; None — невалидное значение.
    fn parse(s: &str) -> Option<State> {
        match s {
            "open" => Some(State::Open),
            "closed" => Some(State::Closed),
            "all" => Some(State::All),
            _ => None,
        }
    }
}

/// Разобранный owner/repo из аргумента вида `owner/repo`.
fn parse_owner_repo(s: &str) -> Result<(String, String), String> {
    let (owner, repo) = s
        .split_once('/')
        .ok_or_else(|| format!("ожидается формат owner/repo, получено: «{s}»"))?;
    if owner.is_empty() || repo.is_empty() {
        return Err(format!("пустой owner или repo в «{s}»"));
    }
    Ok((owner.to_string(), repo.to_string()))
}

/// Команды CLI.
#[derive(Debug, PartialEq, Eq)]
enum Command {
    Repos { limit: usize },
    Pulls { repo: String, state: State },
    Issues { repo: String, state: State },
    Whoami,
    Git(Vec<String>),
}

/// Разбор аргументов командной строки. None — справка/нет команды.
fn parse_args(args: &[String]) -> Result<Option<Command>, String> {
    let Some(first) = args.first() else {
        return Ok(None);
    };
    match first.as_str() {
        "repos" => {
            let mut limit: usize = 15;
            let mut rest = args[1..].iter().map(String::as_str);
            while let Some(a) = rest.next() {
                if a == "--limit" {
                    let v = rest
                        .next()
                        .ok_or_else(|| "--limit требует число".to_string())?;
                    limit = v
                        .parse()
                        .map_err(|_| format!("--limit: не число: «{v}»"))?;
                } else {
                    return Err(format!("неизвестный аргумент для repos: «{a}»"));
                }
            }
            Ok(Some(Command::Repos { limit }))
        }
        "pulls" | "issues" => {
            let repo = args
                .get(1)
                .ok_or_else(|| format!("{first}: нужен аргумент <owner/repo>"))?;
            let mut state = State::Open;
            let mut rest = args[2..].iter().map(String::as_str);
            while let Some(a) = rest.next() {
                if a == "--state" {
                    let v = rest
                        .next()
                        .ok_or_else(|| "--state требует open|closed|all".to_string())?;
                    state = State::parse(v)
                        .ok_or_else(|| format!("--state: невалидное значение «{v}»"))?;
                } else {
                    return Err(format!(
                        "неизвестный аргумент для {first}: «{a}»"
                    ));
                }
            }
            let cmd = if first == "pulls" {
                Command::Pulls {
                    repo: repo.clone(),
                    state,
                }
            } else {
                Command::Issues {
                    repo: repo.clone(),
                    state,
                }
            };
            Ok(Some(cmd))
        }
        "whoami" => Ok(Some(Command::Whoami)),
        "git" => {
            // после `--` идут аргументы системного git
            if args.get(1).map(String::as_str) != Some("--") {
                return Err("git: ожидается `git -- <args...>`".to_string());
            }
            Ok(Some(Command::Git(args[2..].to_vec())))
        }
        other => Err(format!("неизвестная команда: «{other}»")),
    }
}

/// Справка по командам.
fn help() -> String {
    "\
gh-skel — минимальный GitHub-клиент (проект 6)

Команды:
  (без аргументов)                        эта справка
  repos [--limit N]                       мои репозитории (по умолчанию 15)
  pulls <owner/repo> [--state S]          pull request'ы (S: open|closed|all, по умолчанию open)
  issues <owner/repo> [--state S]         issues (S: open|closed|all, по умолчанию open)
  whoami                                  текущий пользователь (GET /user)
  git -- <args...>                        выполнить системный git

Токен: GITHUB_TOKEN, иначе `gh auth token`. Без токена — только публичные запросы."
        .to_string()
}

// ---------------------------------------------------------------------------
// Форматирование вывода (чистые функции — покрыты тестами)
// ---------------------------------------------------------------------------

/// Строка таблицы репозиториев.
fn format_repo(r: &Repo) -> String {
    let lock = if r.private { "🔒 " } else { "" };
    let desc: String = r.description.as_deref().unwrap_or("").chars().take(45).collect();
    format!(
        "{lock}{:<38} ★{:<4} {:<12} {}",
        r.full_name,
        r.stargazers_count,
        r.language.as_deref().unwrap_or("—"),
        desc
    )
}

/// Строка таблицы pull request'ов.
fn format_pull(p: &Pull) -> String {
    let draft = if p.draft { "[draft] " } else { "" };
    let merge = match p.mergeable {
        Some(true) => "✓merge",
        Some(false) => "✗conflict",
        None => "…",
    };
    format!(
        "#{:<5} {:<8} {:<18} {}→{} {:<10} 💬{:<3} {} {}  {}  {}",
        p.number,
        p.state,
        p.user.login,
        p.head.ref_name,
        p.base.ref_name,
        merge,
        p.comments,
        p.updated_at,
        draft,
        p.title,
        p.html_url
    )
}

/// Строка таблицы issues.
fn format_issue(i: &Issue) -> String {
    format!(
        "#{:<5} {:<8} {:<18} 💬{:<3} {} {}  {}",
        i.number,
        i.state,
        i.user.login,
        i.comments,
        i.updated_at,
        i.title,
        i.html_url
    )
}

/// Строка whoami.
fn format_user(u: &User) -> String {
    let mut s = format!("Логин: {}\nИмя: {}", u.login, u.name.as_deref().unwrap_or("—"));
    if let Some(e) = &u.email {
        s.push_str(&format!("\nEmail: {e}"));
    }
    s
}

// ---------------------------------------------------------------------------
// Сеть
// ---------------------------------------------------------------------------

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
        "application/vnd.github+json".parse().expect("valid header value"),
    );
    headers.insert(
        "X-GitHub-Api-Version",
        "2022-11-28".parse().expect("valid header value"),
    );
    if let Some(t) = token() {
        headers.insert(
            reqwest::header::AUTHORIZATION,
            format!("Bearer {t}").parse().expect("valid header value"),
        );
    }
    reqwest::Client::builder()
        .user_agent("gh-skel/0.1 (Hermes)")
        .timeout(std::time::Duration::from_secs(25))
        .default_headers(headers)
        .build()
        .expect("client")
}

/// GET с обязательными заголовками GitHub; при ошибке — код + тело ответа.
async fn get_json(url: &str) -> Result<String, String> {
    let resp = client()
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Сетевая ошибка (проверьте соединение): {e}"))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("GitHub API вернул {status}: {}", truncate(&body, 300)));
    }
    Ok(body)
}

/// Обрезка длинного текста для сообщений об ошибках.
fn truncate(s: &str, max_chars: usize) -> String {
    let t = s.trim();
    let mut out: String = t.chars().take(max_chars).collect();
    if t.chars().count() > max_chars {
        out.push('…');
    }
    out
}

/// Мои репозитории, отсортированные по дате обновления.
async fn my_repos(limit: usize) -> Result<Vec<Repo>, String> {
    let url = format!("{API}/user/repos?sort=updated&per_page={limit}");
    let body = get_json(&url).await?;
    serde_json::from_str(&body).map_err(|e| format!("Не удалось разобрать ответ: {e}"))
}

/// Pull request'ы репозитория.
async fn pulls(repo: &str, state: State) -> Result<Vec<Pull>, String> {
    let (owner, name) = parse_owner_repo(repo)?;
    let url = format!("{API}/repos/{owner}/{name}/pulls?state={}&per_page=30", state.as_str());
    let body = get_json(&url).await?;
    serde_json::from_str(&body).map_err(|e| format!("Не удалось разобрать ответ: {e}"))
}

/// Issues репозитория.
async fn issues(repo: &str, state: State) -> Result<Vec<Issue>, String> {
    let (owner, name) = parse_owner_repo(repo)?;
    let url = format!("{API}/repos/{owner}/{name}/issues?state={}&per_page=30", state.as_str());
    let body = get_json(&url).await?;
    serde_json::from_str(&body).map_err(|e| format!("Не удалось разобрать ответ: {e}"))
}

/// Текущий пользователь (GET /user).
async fn whoami() -> Result<User, String> {
    let url = format!("{API}/user");
    let body = get_json(&url).await?;
    serde_json::from_str(&body).map_err(|e| format!("Не удалось разобрать ответ: {e}"))
}

/// Сетевые git-операции — через системный git (паттерн rgitui).
fn git_network(args: &[String]) -> Result<String, String> {
    let mut cmd = std::process::Command::new("git");
    cmd.args(args);
    cmd.env("GIT_TERMINAL_PROMPT", "0"); // не спрашивать пароль
    let out = cmd.output().map_err(|e| format!("git не запустился: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

// ---------------------------------------------------------------------------
// Точка входа
// ---------------------------------------------------------------------------

/// Выполнение команды; возвращает код выхода процесса.
async fn run(args: &[String]) -> i32 {
    let cmd = match parse_args(args) {
        Ok(Some(c)) => c,
        Ok(None) => {
            println!("{}", help());
            return 0;
        }
        Err(e) => {
            eprintln!("Ошибка аргументов: {e}\n\n{}", help());
            return 1;
        }
    };

    let result = match cmd {
        Command::Repos { limit } => my_repos(limit).await.map(|repos| {
            println!("Мои репозитории ({}):\n", repos.len());
            for r in &repos {
                println!("  {}", format_repo(r));
            }
        }),
        Command::Pulls { repo, state } => pulls(&repo, state).await.map(|list| {
            println!("Pull requests {repo} ({}):\n", list.len());
            for p in &list {
                println!("  {}", format_pull(p));
            }
        }),
        Command::Issues { repo, state } => issues(&repo, state).await.map(|list| {
            println!("Issues {repo} ({}):\n", list.len());
            for i in &list {
                println!("  {}", format_issue(i));
            }
        }),
        Command::Whoami => whoami().await.map(|u| println!("{}", format_user(&u))),
        Command::Git(git_args) => git_network(&git_args).map(|out| println!("{out}")),
    };

    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("Ошибка: {e}");
            1
        }
    }
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(run(&args).await);
}

// ---------------------------------------------------------------------------
// Тесты — только чистые функции, без сети и реального API
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn state_parse_valid() {
        assert_eq!(State::parse("open"), Some(State::Open));
        assert_eq!(State::parse("closed"), Some(State::Closed));
        assert_eq!(State::parse("all"), Some(State::All));
    }

    #[test]
    fn state_parse_invalid() {
        assert_eq!(State::parse("OPEN"), None);
        assert_eq!(State::parse(""), None);
        assert_eq!(State::parse("merged"), None);
    }

    #[test]
    fn state_as_str_roundtrip() {
        for s in ["open", "closed", "all"] {
            assert_eq!(State::parse(s).map(State::as_str), Some(s));
        }
    }

    #[test]
    fn owner_repo_ok() {
        assert_eq!(
            parse_owner_repo("octocat/hello-world"),
            Ok(("octocat".into(), "hello-world".into()))
        );
    }

    #[test]
    fn owner_repo_errors() {
        assert!(parse_owner_repo("no-slash").is_err());
        assert!(parse_owner_repo("/repo").is_err());
        assert!(parse_owner_repo("owner/").is_err());
    }

    #[test]
    fn parse_no_args_is_help() {
        assert_eq!(parse_args(&[]), Ok(None));
    }

    #[test]
    fn parse_repos_default_and_limit() {
        assert_eq!(
            parse_args(&args(&["repos"])),
            Ok(Some(Command::Repos { limit: 15 }))
        );
        assert_eq!(
            parse_args(&args(&["repos", "--limit", "5"])),
            Ok(Some(Command::Repos { limit: 5 }))
        );
    }

    #[test]
    fn parse_repos_bad_limit() {
        assert!(parse_args(&args(&["repos", "--limit", "abc"])).is_err());
        assert!(parse_args(&args(&["repos", "--limit"])).is_err());
    }

    #[test]
    fn parse_pulls_with_state() {
        assert_eq!(
            parse_args(&args(&["pulls", "o/r", "--state", "all"])),
            Ok(Some(Command::Pulls {
                repo: "o/r".into(),
                state: State::All
            }))
        );
    }

    #[test]
    fn parse_pulls_bad_state() {
        assert!(parse_args(&args(&["pulls", "o/r", "--state", "nope"])).is_err());
    }

    #[test]
    fn parse_pulls_missing_repo() {
        assert!(parse_args(&args(&["pulls"])).is_err());
    }

    #[test]
    fn parse_issues_default_open() {
        assert_eq!(
            parse_args(&args(&["issues", "o/r"])),
            Ok(Some(Command::Issues {
                repo: "o/r".into(),
                state: State::Open
            }))
        );
    }

    #[test]
    fn parse_whoami() {
        assert_eq!(parse_args(&args(&["whoami"])), Ok(Some(Command::Whoami)));
    }

    #[test]
    fn parse_git_requires_separator() {
        assert!(parse_args(&args(&["git", "status"])).is_err());
        assert_eq!(
            parse_args(&args(&["git", "--", "status", "-sb"])),
            Ok(Some(Command::Git(vec!["status".into(), "-sb".into()])))
        );
    }

    #[test]
    fn parse_unknown_command() {
        assert!(parse_args(&args(&["frobnicate"])).is_err());
    }

    #[test]
    fn repo_formatting() {
        let r: Repo = serde_json::from_str(
            r#"{"full_name":"me/proj","stargazers_count":3,"private":true}"#,
        )
        .expect("valid json");
        let s = format_repo(&r);
        assert!(s.contains("🔒"));
        assert!(s.contains("me/proj"));
        assert!(s.contains("★3"));
    }

    #[test]
    fn repo_formatting_missing_fields() {
        let r: Repo = serde_json::from_str(
            r#"{"full_name":"me/proj","stargazers_count":0}"#,
        )
        .expect("valid json");
        let s = format_repo(&r);
        assert!(!s.contains("🔒"));
        assert!(s.contains("—")); // язык по умолчанию
    }

    #[test]
    fn pull_formatting() {
        let p: Pull = serde_json::from_str(
            r#"{
                "number": 7, "title": "Fix bug", "html_url": "u", "state": "open",
                "draft": true, "comments": 2, "updated_at": "2026-01-01T00:00:00Z",
                "mergeable": false,
                "user": {"login": "alice"},
                "base": {"ref": "main"}, "head": {"ref": "feature"}
            }"#,
        )
        .expect("valid json");
        let s = format_pull(&p);
        assert!(s.contains("#7"));
        assert!(s.contains("alice"));
        assert!(s.contains("feature→main"));
        assert!(s.contains("✗conflict"));
        assert!(s.contains("[draft]"));
        assert!(s.contains("Fix bug"));
    }

    #[test]
    fn pull_formatting_mergeable_null() {
        let p: Pull = serde_json::from_str(
            r#"{
                "number": 1, "title": "t", "html_url": "u", "state": "open",
                "comments": 0, "updated_at": "x",
                "user": {"login": "bob"},
                "base": {"ref": "main"}, "head": {"ref": "dev"}
            }"#,
        )
        .expect("valid json");
        let s = format_pull(&p);
        assert!(s.contains("…")); // mergeable неизвестен
    }

    #[test]
    fn issue_formatting() {
        let i: Issue = serde_json::from_str(
            r#"{
                "number": 42, "title": "Crash on start", "html_url": "u",
                "state": "closed", "comments": 5, "updated_at": "2026-05-05",
                "user": {"login": "carol"}
            }"#,
        )
        .expect("valid json");
        let s = format_issue(&i);
        assert!(s.contains("#42"));
        assert!(s.contains("carol"));
        assert!(s.contains("closed"));
        assert!(s.contains("Crash on start"));
    }

    #[test]
    fn user_formatting() {
        let u: User =
            serde_json::from_str(r#"{"login":"me","name":"Я","email":"a@b.c"}"#)
                .expect("valid json");
        let s = format_user(&u);
        assert!(s.contains("me"));
        assert!(s.contains("a@b.c"));
    }

    #[test]
    fn user_formatting_defaults() {
        let u: User = serde_json::from_str(r#"{"login":"me"}"#).expect("valid json");
        let s = format_user(&u);
        assert!(s.contains("—"));
    }

    #[test]
    fn truncate_short_and_long() {
        assert_eq!(truncate("hello", 10), "hello");
        let long = "x".repeat(500);
        let t = truncate(&long, 300);
        assert!(t.ends_with('…'));
        assert_eq!(t.chars().count(), 301);
    }
}
