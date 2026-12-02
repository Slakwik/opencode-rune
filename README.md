# vcode

**vcode** — настольный клиент ВЕЛИС, форк [OpenCode (Rune)](https://github.com/anomalyco/opencode-rune):
OpenCode Desktop, переписанный с нуля на Rust поверх GPU-фреймворка [Rune](https://github.com/anomalyco/rune).
Нативные окна на Linux, Windows и macOS; тот же код собирается под браузер (WebGPU).

vcode — рабочее название форка (репозиторий `velis/opencode-rune` на GitFlic). Внутренние имена
крейтов — `vcode-*`, Luau-модуль хоста — `@vcode/plugin`; внешние артефакты, которые приложение
получает от апстрима (сайдкары браузера и Office, OpenCode-сервер и CLI), сохраняют свои имена.

## Что внутри

См. [ARCHITECTURE.md](ARCHITECTURE.md): четыре уровня (`plugins/` Luau → `features/` Rust-фичи →
`crates/` → `apps/`), ядро shell (`vcode-kernel`), headless-runtime, storage, i18n (63 локали),
терминал на Ghostty-VT, встроенный браузер (ленивый CEF-сайдкар), предпросмотр Office, Luau-плагины
с горячей перезагрузкой.

## VELIS в vcode

vcode — клиент платформы ВЕЛИС (`velis/velis-core`): войдите командой **«VELIS: войти…»**
(сервер, доменный логин, пароль) — токен и cookie сессии хранятся в связке ключей ОС. После входа:

- **модели** — личный ключ LiteLLM и каталог моделей записываются в `opencode.json` сервера
  OpenCode как провайдер `velis` (страница настроек «VELIS» показывает, сколько моделей и куда
  записано);
- **навыки** — каталог `/api/client-bridge/skills` становится MCP-инструментами `velis_*` для агента;
- **оповещения** — пилюля «VELIS · N» в титлбаре, диалог с лентой и действиями, значок приложения;
- **задачи** — «VELIS: мои задачи…»: список, фильтры, смена статуса;
- **история** — «VELIS: отправить диалог в историю» синхронизирует сообщения сессии с сервером.

Клиентская часть — `crates/vcode-velis-client` (машина состояний сессии, транспорт),
`features/velis` (воркер, ключи, провайдер) и Luau-плагин `plugins/velis`. Про выпуск —
`docs/releasing-vcode.md`.

## Сборка и запуск из исходников

Нужен Rust (версия — в `rust-toolchain.toml`) и Node.js 18+ или Bun для guardrails; на Linux —
`clang cmake nasm pkg-config libfontconfig1-dev libxkbcommon-dev libwayland-dev libx11-dev
libxcb1-dev libdbus-1-dev libudev-dev libssl-dev`.

```sh
cargo run -p vcode-desktop -- --live        # полный debug-профиль
scripts/dev-fast.sh                          # быстрый цикл: --profile dev-fast, без office/stories, Luau hot-reload
```

Приложение — клиент OpenCode-сервера: оно находит `opencode serve --service` (`service.json`) или
запускает его само из bundled `opencode-cli` (`scripts/fetch-cli.mjs`) или из `PATH`.

### Другие цели

| Цель | Команда |
| --- | --- |
| Standalone `session-view` playground (без сервера) | `cargo run -p session-view --example read_only` |
| Браузерная сборка `wasm32`/WebGPU (`apps/web`) | `pwsh scripts/web.ps1` |
| Пакеты Linux (AppImage/deb/rpm) | `apps/desktop/scripts/package-linux.sh` |

## Проверки

Тестов в репозитории нет — осознанная политика апстрима («код приложения — истина»). Перед push:

```sh
scripts/guardrails.sh          # слои, размеры файлов/папок, диалоги, таблицы, cursor-allow
scripts/clippy.sh              # -D warnings по всем feature-set (медленно)
```

## Обновления

Сборки vcode **не проверяют обновления**, пока не задан `VCODE_UPDATE_SERVICE_URL` во время сборки
(feed: `{service}/{VCODE_UPDATE_APP_NAME:-vcode}/{VCODE_UPDATE_ARTIFACT:-vcode}/dev.json`).
Сайдкары браузера и Office по-прежнему скачиваются с feed апстрима (`anoma.ly`) под именами
`opencode-browser-engine` / `opencode-office-engine` — это внешние артефакты с проверкой ревизии.

## Синхронизация с апстримом

Ветка `dev` — зеркало `anomalyco/opencode-rune`; работа ведётся в `custom`. После каждого merge
из `dev` выполнять `node scripts/rename/vcode-rename.mjs` (кодмод имён), затем `scripts/guardrails.sh`.

## Лицензия и атрибуция

vcode — форк OpenCode (Rune) © Anomaly Innovations и контрибьюторов, лицензия MIT
(см. [LICENSE](LICENSE)); сторонние компоненты — [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
OpenCode™ и его фирменный стиль принадлежат Anomaly Innovations, Inc.; vcode не является
официальным продуктом Anomaly.