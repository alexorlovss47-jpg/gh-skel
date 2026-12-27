# gh-skel

Минимальный GitHub-клиент на Rust — без браузера, без GUI. Проект 6 серии
Rust-разработки.

## Что умеет

```
gh-skel                                 справка со списком команд
gh-skel repos [--limit N]              мои репозитории (по умолчанию 15)
gh-skel pulls <owner/repo> [--state S] pull request'ы (S: open|closed|all)
gh-skel issues <owner/repo> [--state S] issues (S: open|closed|all)
gh-skel whoami                         текущий пользователь
gh-skel git -- <args...>               выполнить системный git
```

## Сборка

```bash
cargo build --release
./target/release/gh-skel repos
```

## Авторизация

Токен берётся из переменной окружения `GITHUB_TOKEN`, иначе — из `gh auth token`
(если установлен и залогинен `gh`). Без токена доступны только публичные
запросы.

## Как это устроено

- **API — прямой HTTP через `reqwest`**, не `octocrab`: меньше зависимостей и
  полный контроль над эндпоинтами. Обязательные заголовки GitHub:
  `Accept: application/vnd.github+json`, `X-GitHub-Api-Version: 2022-11-28`,
  `User-Agent` (без него GitHub отвечает 403).
- **Сетевые git-операции делегируются системному `git`** через
  `std::process::Command` с `GIT_TERMINAL_PROMPT=0` — так работают SSH-ключи и
  credential-helper пользователя, и не надо реализовывать git-протокол.
- **Аргументы разбираются вручную**, без `clap` — бинарник остаётся без
  лишних зависимостей.
- **Ошибки — понятными строками на русском**, без `panic`; код возврата 0 при
  успехе, 1 при ошибке.

## Тесты

```bash
cargo test
```

23 модульных теста на чистые функции: разбор аргументов, `State::parse`,
`parse_owner_repo`, форматтеры вывода, обрезка текста. Реальный API для
тестов не нужен.

## Десктопная версия

Тот же бэкенд используется в графическом клиенте на Tauri 2 —
см. репозиторий `github-client`.

## License

MIT
