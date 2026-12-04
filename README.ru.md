# SteamUltraLite

Неофициальный лёгкий клиент библиотеки Steam для Windows x64 на Rust. Поддерживает вход по QR или логину и паролю со Steam Guard, поиск по библиотеке, несколько сохранённых аккаунтов, установку, проверку, обновление, удаление и запуск игр, ручную синхронизацию Steam Cloud. Отдельная вкладка показывает установленные игры независимо от входа. Chromium и WebView не используются.

[Скачать portable ZIP](https://github.com/total911/SteamUltraLite/releases/tag/ultralite-2026-12-04-ru) · [Руководство](docs/ULTRALITE_GUIDE.ru.md) · [Безопасность и данные](docs/ULTRALITE_SECURITY.md) · [English](README.md#english)

Пароль не сохраняется; токен сохранённого входа хранится в Windows Credential Manager. Некоторые игры требуют официальный Steam из-за Steamworks, DRM или античита. EXE не подписан цифровой подписью. SteamUltraLite не связан с Valve.

Проект основан на [SteamInRust](https://github.com/total911/SteamUltraLite/tree/main). Лицензия и авторские уведомления: [LICENSE](LICENSE). Ветка `main` не изменена.