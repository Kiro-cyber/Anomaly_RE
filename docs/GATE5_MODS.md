# Gate 5 — поддержка модов оригинальной Anomaly

Цель: **не переписывать моды**, а читать их из установки Anomaly так же, как движок:

1. Базовый `gamedata/` + `.db` / `.xdb`
2. Сверху — папки из `mods/<ИмяМода>/` (или `mods/<Имя>/gamedata/`)
3. Приоритет: **позже смонтированный мод перекрывает** файлы базы и предыдущих модов

## API

```rust
use xray_vfs::{mount_game_with_mods, ModManager, CompatStatus};

let (vfs, mut mods) = mount_game_with_mods(r"D:\Games\Anomaly", true)?;

for row in &mods.matrix {
    println!("{}: {}", row.name, row.status.as_str());
}
mods.set_status("MCM", CompatStatus::Partial, "configs load; UI pending");
```

## Список из 22

Целевой набор совместимости из `RUST_EDITION_MIGRATION.md` — матрица в `ModManager`.
По умолчанию статус `not_yet_tested`.

## Ограничения

- DLTX / runtime-хуки ещё не эмулируются отдельно
- Скриптовые моды требуют Gate 4 (LuaJIT API)
