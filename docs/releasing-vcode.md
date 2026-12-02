# Выпуск vcode

vcode собирается из этого репозитория (форк `anomalyco/opencode-rune`), публикуется в GitFlic
(`velis/opencode-rune` → релизы `slakwik/opencode-rune` или репозиторий компании) и, при наличии
feed, обновляется само. Это описание форка; `docs/releasing.md` — процесс апстрима, справочно.

## 1. Сборка и пакеты (Linux)

```sh
scripts/release/vcode-release.sh 0.1.0 --channel dev --sequence 3 --service https://velis.itbg.ru/release
```

Скрипт: `cargo build --profile release-quick -p vcode-desktop` с переменными сборки
(`VCODE_VERSION`, `VCODE_BUILD_CHANNEL`, `VCODE_UPDATE_SERVICE_URL`, `VCODE_URL_SCHEME`,
`VCODE_BUNDLE_ID`, `VCODE_WINDOW_TITLE`), затем `apps/desktop/scripts/package-linux.sh`
(AppImage, deb, rpm с именами `vcode-<версия>-linux-<arch>-<format>.*`), затем feed.

Windows (setup) и macOS (dmg) собираются на своих машинах по шагам апстрима
(`.github/workflows/release.yml`); пакеты кладутся в тот же каталог с теми же именами.

## 2. Feed обновлений

`scripts/release/vcode-feed.mjs` пишет `<channel>.json` в формате, который читает
`features/updater` («Anomaly Release protocol v1», `protocol.rs`): `{schema:1, app, artifact,
channel, sequence, release:{version, rollout_percent, required, notes_url?, targets{<os>-<arch>-<format>:
{url, size, sha256, format?, patches[]}}}}`. Путь на сервере:
`{VCODE_UPDATE_SERVICE_URL}/vcode/vcode/<channel>.json`, пакеты — рядом.

**Сборка без `VCODE_UPDATE_SERVICE_URL` не имеет feed и никогда не проверяет обновления** —
так нельзя случайно подменить vcode сборкой OpenCode. Первый собственный feed публикуется,
когда решено, где он живёт (статический каталог velis-core `/velis-code/…` или GitFlic
releases с прямым URL на файлы).

## 3. GitFlic

- Утилита `.gitflic/gf` (копия из VELIS-репозиториев): `gf release create`, `gf pipeline …`,
  `gf api`. Токен — `GF_TOKEN`, `~/.config/gf/token` или git credential.
- CI: `gitflic-ci.yaml` — `guardrails` на каждый push, `package-linux` на тег (runner с тегом
  `velis-build`; на хосте нужны rustup с toolchain из `rust-toolchain.toml`, зависимости Linux
  из README, Node 18+, jq). Публикация — при `VCODE_RELEASE_PUBLISH=1`.
- Push тега не запускает конвейер сам: `.gitflic/gf pipeline start vX.Y.Z --tag`.

## 4. Что ещё не сделано (этап 9 плана интеграции)

- Перенос данных из Electron VELIS Code (`userData`) — после исследования `velis/velis-code`.
- Перехват схемы `velis-code://` установщиком Windows (сейчас регистрируется `vcode://`).
- Маркетплейс плагинов и миграция с Electron-клиента на пользователях.