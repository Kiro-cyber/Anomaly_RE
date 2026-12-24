# Anomaly_RE

**Чистый порт движка X-Ray / S.T.A.L.K.E.R. Anomaly на Rust.**

Проект переписывает рантайм Monolith/Anomaly на безопасный Rust: виртуальная ФС, форматы, DX12-рендер, сеть, звук и игровой цикл. Цель — запускать оригинальные данные Anomaly без C++-рантайма X-Ray.

> Репозиторий: [github.com/Kiro-cyber/Anomaly_RE](https://github.com/Kiro-cyber/Anomaly_RE)

---

## Статус порта

| Подсистема | Состояние |
|---|---|
| VFS + LTX / OGF / OMF / ANM | Работает |
| LZO (безопасная декомпрессия) | Исправлено (overflow-hardened) |
| DX12 render graph (7 стадий) | Работает |
| HUD: idle / locomotion / aim-walk | Работает |
| HUD: выстрел / перезарядка / убирание | Работает |
| HUD: script layers (`.anm`, pivot, L/R) | Работает |
| Hand IK (two-bone + magazine grab) | Базовый solve готов |
| Сеть P2P + STUN / relay CLI | Работает |
| ALife / инвентарь / КПК | В работе |
| Полный single-player parity | Частично |

Активная ветка разработок: `feature/port-parity`.

---

## Возможности

- **Standalone pure-Rust runtime** — без runtime-зависимости от C++ X-Ray
- **Совместимость с данными Anomaly** — `fsgame.ltx`, уровни, `.scop`/`.scoc` сейвы
- **Окно + DX12** — нативный Win32 message pump, 7-стадийный deferred pipeline
- **Первое лицо** — оружие, скелетные hands/item, ADS, отдача, muzzle flash
- **Сеть** — P2P UDP, STUN hole-punch, XRRL relay, co-op sync
- **Звук** — pure-Rust Vorbis + 3D spatial mixer (WASAPI)
- **CLI** — `-level`, `-save`, `-connect`, `--host`, `--stun-query`, `--relay-server`, `--host-ipv6`

---

## Требования

| Компонент | Минимум |
|---|---|
| ОС | Windows 10/11 x64 |
| GPU | DirectX 12 Feature Level 12_0 |
| Rust | **1.85+** (edition 2024) |
| Данные | Установка S.T.A.L.K.E.R. Anomaly (gamedata + levels) |

Опционально: [DirectX Shader Compiler (DXC)](https://github.com/microsoft/DirectXShaderCompiler/releases) в `PATH` для компиляции HLSL.

---

## Сборка

```powershell
git clone https://github.com/Kiro-cyber/Anomaly_RE.git
cd Anomaly_RE

cargo build --release --manifest-path crates/Cargo.toml -p xray-engine

crates\target\release\xray-engine.exe
```

Проверка headless (60 кадров):

```powershell
crates\target\release\xray-engine.exe --headless --max-frames 60
```

Тесты и Clippy:

```powershell
cargo test --offline --locked --manifest-path crates/Cargo.toml
cargo clippy --offline --locked --manifest-path crates/Cargo.toml `
  -p xray-audio -p xray-engine -p xray-core -p xray-vfs -p xray-formats -p xray-net `
  --all-targets --no-deps -- -D warnings
```

---

## Запуск

```text
xray-engine [OPTIONS]

  -fsltx <path>         Путь к fsgame.ltx (по умолчанию ./fsgame.ltx)
  -level <name>         Уровень (l01_escape, zaton, …)
  -save <name>          Сейв (.scop)
  -connect <ip[:port]>  Подключение к co-op хосту (порт по умолчанию 5445)
  --host [port]         Хост co-op сессии
  --host-ipv6           Слушать IPv6
  --stun-query [server] Однократный STUN-запрос (публичный mapped address)
  --relay-server [bind] Запуск XRRL relay forwarder
  --nickname <name>     Ник в co-op (по умолчанию Stalker)
  --width / --height    Размер окна
  --no-vsync            Без VSync
  --headless            Скрытое окно без DX12 (CI)
  --max-frames <n>      Выход после N кадров
  -h, --help            Справка
```

### Примеры

```powershell
# Кордон из установки Anomaly
xray-engine.exe -fsltx D:\Anomaly\fsgame.ltx -level l01_escape

# Сейв, 1080p, без VSync
xray-engine.exe -fsltx D:\Anomaly\fsgame.ltx -level l01_escape -save quicksave --width 1920 --height 1080 --no-vsync

# Хост co-op на Затоне
xray-engine.exe -fsltx D:\Anomaly\fsgame.ltx -level zaton --host 5445 --nickname Сокол

# Клиент
xray-engine.exe -fsltx D:\Anomaly\fsgame.ltx -level zaton -connect 192.168.1.42:5445 --nickname Мёд

# STUN-диагностика
xray-engine.exe --stun-query stun.l.google.com:19302

# Relay
xray-engine.exe --relay-server 0.0.0.0:9000
```

---

## Управление

| Клавиша | Действие |
|---|---|
| `W` `A` `S` `D` | Ходьба |
| `Shift` / `Ctrl` / `Space` | Бег / присед / прыжок |
| `ЛКМ` / `ПКМ` | Огонь / прицел (ADS) |
| `R` / `1`–`6` | Перезарядка / слоты оружия |
| `Tab` или `I` | Инвентарь |
| `P` | КПК (карта, радар co-op, квесты) |
| `E` | Взаимодействие / подтверждение перехода |
| `Esc` | Закрыть модальное окно / меню |

---

## Архитектура workspace

```text
crates/
  xray-core          # Общие типы, математика, утилиты
  xray-vfs           # Виртуальная ФС, LZO, fsgame.ltx
  xray-formats       # OGF / OMF / ANM / LTX / envelopes
  xray-render-dx12   # DX12 backend, G-buffer, CSM, post
  xray-audio         # Vorbis + spatial mixer + WASAPI
  xray-net           # UDP sessions, STUN, XRRL relay
  xray-engine        # Игровой цикл, HUD, физика, UI, CLI
  xray-core-ffi      # Опциональный FFI (не runtime-зависимость)
```

В корне репозитория также лежит **эталонный C++-код** X-Ray/Monolith (`src/`) — только как reference для parity. Рантайм порта его не линкует.

---

## Сеть (P2P co-op)

Три уровня транспорта (`xray-net`):

1. **Прямой UDP** (IPv4/IPv6) — `--host` / `-connect`
2. **STUN / hole punching** — `HolePunchCoordinator`; CLI: `--stun-query`, авто-discovery на `-connect`
3. **XRRL relay** — `RelayServer` / `RelayClient`; CLI: `--relay-server`

Синхронизация:

- Надёжная доставка с ACK-bitmask + ненадёжные `EntityDelta`
- Аватары peer'ов (`.scoc`) на радаре КПК
- Handshake смены уровня (`LevelChangeNotice`)

Для WAN нужны открытые UDP-порты / NAT traversal; публичный rendezvous-сервис в комплект не входит.

---

## Рендер и звук

**DX12 (7 стадий):** Early-Z → G-Buffer → Cascaded Shadow Maps → Deferred Combine (SSFX volumetrics + dynamic lights) → Post (Bloom / ACES) → Forward (небо, трава, wallmarks, искры, **HUD**) → UI.

**Аудио:** pure-Rust Ogg/Vorbis из VFS, 3D attenuation, stereo pan, Doppler, occlusion (`level.som`), footsteps по `gamemtl.xr`, выстрелы и UI.

---

## HUD (parity с Monolith)

| Monolith | Rust |
|---|---|
| `anm_idle` / walk / sprint / crouch | `HudCyclePlayer` + locomotion aliases |
| `anm_idle_aim` / aim-walk | `anm_idle_aim`, `anm_idle_aim_moving` |
| `anm_shots` / `anm_reload` / `anm_hide` | `HudActionPlayback` |
| `script_layer` + `.anm` | `ScriptLayer` + `CameraMotionPlayer` |
| Pivot-bone `B * blend * inv(B)` | `pivot_relative_xform` |
| `m_arm_ik` | `HandIkChain` (two-bone) |
| Muzzle flash light | `hud_dynamic_lights` (fill + muzzle) |

---

## Безопасность и clean-room

- LZO: checked length accumulation (защита от integer overflow при zero-run)
- Нет `build.rs` / `.c` / `.cpp` **внутри** workspace `crates/` как runtime-зависимостей
- Эталонный C++ в `src/` — только для сравнения поведения
- Ассеты игры **не** поставляются: нужен свой каталог Anomaly

Подробнее: [docs/PHASE_E_VERIFICATION.md](docs/PHASE_E_VERIFICATION.md), [docs/PORT_PROGRESS.md](docs/PORT_PROGRESS.md).

---

## Лицензия и данные

Код порта — см. [License.txt](License.txt).  
Игровые данные S.T.A.L.K.E.R. / Anomaly принадлежат правообладателям; в репозиторий не входят.

---

## Участие

1. Форк / ветка от `main` (для порта — `feature/port-parity`)
2. `cargo test` / `cargo clippy` в `crates/`
3. PR с описанием parity-цели и ссылкой на C++ reference path

Вопросы и баги — Issues на GitHub.
