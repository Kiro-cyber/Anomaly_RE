# Anomaly_RE

**Чистый порт движка X-Ray / S.T.A.L.K.E.R. Anomaly на Rust.**

Проект переписывает рантайм Monolith/Anomaly на безопасный Rust: VFS, форматы, **целевой DX11-рендерер**, LuaJIT, сеть, звук и игровой цикл. Цель — Anomaly 1.5.3 + 22 мода на установленном каталоге игры, без C++-рантайма X-Ray.

Текущий workspace ещё содержит **временный DX12** backend; он не является конечной целью (см. `docs/RUST_EDITION_MIGRATION.md`).

> Репозиторий: [github.com/Kiro-cyber/Anomaly_RE](https://github.com/Kiro-cyber/Anomaly_RE)

---

## Статус порта

| Подсистема | Состояние |
|---|---|
| VFS + LTX / OGF / OMF / ANM | Работает |
| LZO (безопасная декомпрессия) | Исправлено |
| **Целевой рендерер DX11** (Gate 1–3) | Scaffold `xray-render-dx11` |
| Renderer-neutral API (Gate 2) | Scaffold `xray-render-api` |
| DX12 runtime (временный) | Работает, **не** конечная цель |
| LuaJIT 5.1 + API (Gate 4) | Scaffold `xray-scripting` |
| HUD / сеть / аудио на текущем runtime | В работе (parity) |
| 22 целевых мода (Gate 5) | Не проверено |
| Упаковка standalone (Gate 6) | Не готово |

**Завершение порта** = gates из [`docs/RUST_EDITION_MIGRATION.md`](docs/RUST_EDITION_MIGRATION.md), матрица: [`docs/REQUIREMENTS_MATRIX.md`](docs/REQUIREMENTS_MATRIX.md).  
DX12-фиксы ≠ завершение DX11-порта.

Ветка: `feature/port-parity`.

---

## Возможности

- **Standalone pure-Rust runtime** — без runtime-зависимости от C++ X-Ray
- **Совместимость с данными Anomaly** — `fsgame.ltx`, уровни, `.scop`/`.scoc` сейвы
- **Целевой DX11** (в разработке) + временный DX12 runtime
- **Первое лицо** — оружие, hands/item, ADS, отдача, muzzle flash
- **Сеть** — P2P UDP, STUN, XRRL relay, co-op sync
- **Звук** — pure-Rust Vorbis + 3D spatial mixer (WASAPI)
- **CLI** — `-level`, `-save`, `-connect`, `--host`, `--stun-query`, `--relay-server`, `--host-ipv6`

---

## Требования

| Компонент | Минимум |
|---|---|
| ОС | Windows 10/11 x64 |
| GPU | **Целевой:** DirectX 11; временно в runtime используется DX12 |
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
  xray-render-dx11   # Целевой backend (Gate 1+)
  xray-render-dx12   # Временный backend
  xray-scripting     # LuaJIT host (Gate 4, scaffold)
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
