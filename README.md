# Anomaly_RE

**Чистый порт движка X-Ray / S.T.A.L.K.E.R. Anomaly на Rust.**

Проект переписывает рантайм Monolith/Anomaly на безопасный Rust: VFS, форматы, **DX12-рендерер**, LuaJIT, сеть, звук и игровой цикл. Цель — Anomaly 1.5.3 + 22 мода на установленном каталоге игры, без C++-рантайма X-Ray.

DX12 — единственный поддерживаемый графический backend проекта.

> Репозиторий: [github.com/Kiro-cyber/Anomaly_RE](https://github.com/Kiro-cyber/Anomaly_RE)

---

## Статус порта

| Подсистема | Состояние |
|---|---|
| VFS + LTX / OGF / OMF / ANM | Работает |
| LZO (безопасная декомпрессия) | Исправлено |
| **DX12 renderer** (Gate 1–3) | Основной backend; развитие продолжается |
| Renderer-neutral API (Gate 2) | Contracts and DX12 adapter exist; UI producer migration remains incomplete |
| DX12 runtime | Основной и единственный графический backend |
| LuaJIT 5.1 runtime (Gate 4) | Embedded through `mlua`/vendored LuaJIT; X-Ray/Anomaly API and script parity incomplete |
| HUD / сеть / аудио на текущем runtime | В работе (parity) |
| 22 целевых мода (Gate 5) | Не проверено |
| Упаковка standalone (Gate 6) | Не готово |

**Завершение порта** = gates из [`docs/RUST_EDITION_MIGRATION.md`](docs/RUST_EDITION_MIGRATION.md), матрица: [`docs/REQUIREMENTS_MATRIX.md`](docs/REQUIREMENTS_MATRIX.md).  
DX12 runtime и сцена должны пройти все acceptance gates; наличие backend само по себе не означает завершение порта.

Ветка: `feature/port-parity`.

---

## Возможности

- **Standalone pure-Rust runtime** — без runtime-зависимости от C++ X-Ray
- **Совместимость с данными Anomaly** — `fsgame.ltx`, уровни, `.scop`/`.scoc` сейвы
- **DX12** (единственный поддерживаемый графический backend)
- **Первое лицо** — оружие, hands/item, ADS, отдача, muzzle flash
- **Сеть** — P2P UDP, STUN, XRRL relay, co-op sync
- **Звук** — pure-Rust Vorbis + 3D spatial mixer (WASAPI)
- **CLI** — `-level`, `-save`, `-connect`, `--host`, `--stun-query`, `--relay-server`, `--host-ipv6`

---

## Требования

| Компонент | Минимум |
|---|---|
| ОС | Windows 10/11 x64 |
| GPU | DirectX 12 (единственный поддерживаемый backend) |
| Rust | **1.85+** (edition 2024) |
| Данные | Установка S.T.A.L.K.E.R. Anomaly (gamedata + levels) |

---

## Сборка

```powershell
git clone https://github.com/Kiro-cyber/Anomaly_RE.git
cd Anomaly_RE
cargo build --release --manifest-path crates/Cargo.toml -p xray-engine
crates\target\release\xray-engine.exe
```

```powershell
cargo test --offline --locked --manifest-path crates/Cargo.toml
```

---

## Запуск

```text
xray-engine [OPTIONS]
  -fsltx / -level / -save / -connect / --host
  --host-ipv6 / --stun-query / --relay-server
  --nickname / --width / --height / --no-vsync / --headless / --max-frames
```

---

## Архитектура workspace

```text
crates/
  xray-core          # LTX/DLTX
  xray-vfs           # Архивы, LZO
  xray-formats       # OGF / OMF / ANM / …
  xray-render-api    # Нейтральный API (Gate 2)
  xray-render-dx12   # Единственный графический backend
  xray-scripting     # Embedded LuaJIT host; X-Ray/Anomaly bindings in progress
  xray-audio / xray-net / xray-engine
```

Эталонный C++ в `src/` — только reference для parity.

---

## Безопасность и clean-room

- LZO: checked length accumulation
- Нет C/C++ runtime внутри `crates/`
- Ассеты игры не поставляются

Подробнее: [RUST_EDITION_MIGRATION.md](docs/RUST_EDITION_MIGRATION.md), [REQUIREMENTS_MATRIX.md](docs/REQUIREMENTS_MATRIX.md).

---

## Лицензия и данные

Код — [License.txt](License.txt). Данные S.T.A.L.K.E.R. / Anomaly — правообладателям; в репозиторий не входят.
