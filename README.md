# SteamUltraLite

[Русский](#русский) · [English](#english) · [Скачать / Download](https://github.com/total911/SteamUltraLite/releases/tag/ultralite-2026-12-04-ru)

## Русский

SteamUltraLite — неофициальный лёгкий клиент библиотеки Steam для Windows x64 на Rust. В нём есть вход по QR или логину и паролю со Steam Guard, поиск по библиотеке, несколько сохранённых аккаунтов, установка, проверка, обновление, удаление и запуск игр, ручная синхронизация Steam Cloud. Установленные игры видны отдельно от библиотеки аккаунта. Интерфейс работает без Chromium и WebView.

Скачайте [portable ZIP](https://github.com/total911/SteamUltraLite/releases/tag/ultralite-2026-12-04-ru), проверьте SHA-256 по странице релиза и распакуйте архив. Читайте [руководство](docs/ULTRALITE_GUIDE.ru.md), [хранение данных и безопасность](docs/ULTRALITE_SECURITY.md) и [состояние реализации](docs/ULTRALITE_PLAN.md). Пароль не сохраняется; токен сохранённого входа хранится в Windows Credential Manager. Часть игр требует официальный Steam из-за Steamworks, DRM или античита. EXE не подписан. Проект не связан с Valve.

Исходники этой сборки находятся в ветке `ultralite`. Ветка `main` сохраняет исходный SteamInRust.

## English

SteamUltraLite is an unofficial lightweight Steam library client for Windows x64, written in Rust. It supports QR or password sign-in with Steam Guard, library search, multiple saved accounts, installing, verifying, updating, removing and launching games, and manual Steam Cloud synchronization. Installed games have a separate view. The interface uses neither Chromium nor WebView.

Download the [portable ZIP](https://github.com/total911/SteamUltraLite/releases/tag/ultralite-2026-12-04-ru), compare its SHA-256 with the release page, then extract it. See the [portable instructions](docs/ULTRALITE_PORTABLE.md), [account and data security](docs/ULTRALITE_SECURITY.md), and [implementation plan](docs/ULTRALITE_PLAN.md). Passwords are not saved; saved sign-in tokens use Windows Credential Manager. Some games require the official Steam client because of Steamworks, DRM or anti-cheat. The EXE is unsigned. This project is not affiliated with Valve.

The `ultralite` branch contains this client. The `main` branch retains the original SteamInRust project.

## Происхождение / Attribution

SteamUltraLite основан на [SteamInRust](https://github.com/total911/SteamUltraLite/tree/main). Авторские уведомления и условия использования сохранены в [LICENSE](LICENSE).

SteamUltraLite is based on [SteamInRust](https://github.com/total911/SteamUltraLite/tree/main). Copyright notices and terms are in [LICENSE](LICENSE).
