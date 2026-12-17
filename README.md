# ⚡ BoooMar

<p align="center">
  <b>Лёгкий консольный Game Booster для Windows на Rust</b>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Rust-1.80%2B-DEA584?style=for-the-badge&logo=rust&logoColor=white" alt="Rust" />
  <img src="https://img.shields.io/badge/Windows-x64-0078D6?style=for-the-badge&logo=windows&logoColor=white" alt="Windows" />
  <img src="https://img.shields.io/badge/Version-1.0.0-2EA043?style=for-the-badge" alt="Version" />
</p>

---

Простая и быстрая утилита, чтобы перед запуском игры в пару кликов закрыть всё лишнее, освободить оперативку/VRAM и не тронуть нужные программы. Почти ничего не весит и почти не ест ОЗУ.

## Что внутри

- **Мониторинг в реальном времени** — сама определяет объём RAM, видеопамять (NVIDIA) и активные программы с понятными названиями.
- **Пресеты и ручной выбор** — можно закрыть всё кроме Discord и Steam, только кроме Discord, всё кроме белого списка, почистить браузеры/музыку или выбрать программы поштучно.
- **Белый список (Whitelist)** — нужные программы и их дочерние процессы остаются под защитой и не закрываются.
- **Дополнительно** — управление **Zapret**, **VPN (INCY)** с пингом серверов и **TgWsProxy**, плюс автозагрузка недостающих утилит в `%LOCALAPPDATA%\MarLanLan\Booomar`.
- **Удобное управление** — работает как с клавиатуры, так и мышкой (наведение, клик, скролл, ПКМ для возврата).

## Сборка

```bash
cargo build --release
```

Готовый файл будет в `target/release/BoooMar.exe`.
