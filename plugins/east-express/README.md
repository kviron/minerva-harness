# Восточный экспресс для Minerva IDE

Самостоятельный плагин OpenIDEA с идентификатором `minerva.east-express`. Версия 0.1.1 добавляет команду **Восточный экспресс: О плагине**. Команда показывает версию загруженного компонента и работает без открытого файла. Для её выполнения не нужны разрешения на доступ к проекту, сети или процессам.

## Установка

1. Откройте **Settings → Plugins** в Minerva IDE.
2. В меню с шестерёнкой выберите **Install Plugin from Package File…** и укажите файл `minerva.east-express-0.1.1.oiplugin`. При локальной установке IDE предупреждает, что пакет без подписи.
3. В окне проекта нажмите **Ctrl+Shift+A** и выполните **Восточный экспресс: О плагине**. Появится уведомление «Восточный экспресс» с текстом «Версия 0.1.1».

Для установки достаточно одного файла `.oiplugin` и Minerva IDE с OpenIDEA Plugin API 1.18 или более поздней версии 1.x. Rust и SDK нужны только разработчику.

## Разработка и сборка

Исходники находятся в `plugins/east-express`. В `plugin.toml` объявлены пакет и команды, обработчики команд находятся в `src/lib.rs`. Rust SDK закреплён на выпуске OpenIDEA `v0.1.55` (Plugin API 1.18), поэтому каталог плагина можно собирать отдельно. При выпуске новой версии обновите номер и в `Cargo.toml`, и в `plugin.toml`.

Из корня репозитория установите CLI для этой версии IDE.

```powershell
cargo install --locked --path crates/ide-host --bin openidea-plugin
```

Соберите пакет и проверьте сам архив.

```powershell
cd plugins/east-express
cargo test --locked
openidea-plugin build
openidea-plugin pack --out dist/minerva.east-express-0.1.1.oiplugin
openidea-plugin check dist/minerva.east-express-0.1.1.oiplugin
```

`build` собирает WebAssembly-компонент для `wasm32-wasip2` и помещает его в `dist/plugin.wasm`. Готовый установочный файл лежит рядом.

Документация OpenIDEA — [создание плагина](https://github.com/l0ng-ai/openidea/blob/v0.1.55/docs/en/plugins/quickstart.mdx) и [формат пакета и установка](https://github.com/l0ng-ai/openidea/blob/v0.1.55/docs/en/plugins/publishing/packaging.mdx).
