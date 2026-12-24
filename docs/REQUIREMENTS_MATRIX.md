# Матрица требований порта Anomaly_RE

Статусы отражают проверяемую реализацию в `feature/port-parity`, а не наличие crate или заглушки.
«Scaffold» означает каркас без подтверждённого прохождения gate.

| Gate | Требование | Фактическое состояние | Доказательство / блокер |
|---|---|---|---|
| 0 | Baseline: воспроизводимая Windows x64 сборка и зафиксированные тесты | **частично** | Есть тесты отдельных crates; актуальный полный baseline workspace на Windows в этой матрице не зафиксирован. |
| 1 | Поддерживаемый renderer backend (DX12 обязателен; DX11 — решение уточняется) | **DX12 implementation exists; runtime validation pending** | `xray-engine` currently constructs `Dx12Renderer`. DX12 is retained as a target; do not remove it. DX11 is not assumed to replace it. |
| 2 | Renderer boundary where backend independence is needed | **частично** | `xray-render-api` exists, but engine still directly owns/constructs `Dx12Renderer`. Keep DX12 backend-specific types out of neutral gameplay contracts; backend adapters may use them. |
| 3 | Реальный рендеринг игровой сцены на каждом утверждённом backend | **частично / не подтверждено** | DX12 runtime path exists; scene parity and runtime validation remain outstanding. DX11 target decision is pending. |
| 4 | LuaJIT 5.1 и совместимый X-Ray/Anomaly API | **scaffold / не пройден** | `xray-scripting` содержит загрузку и хранение текста скриптов; `do_file_lua` возвращает `NotImplemented`. В manifest нет LuaJIT runtime dependency. |
| 5 | Совместимость с оригинальным Anomaly и расширяемым набором сторонних модов | **не проверено** | 22 мода — исходный regression baseline, не предел. Нужна поимённая матрица модов и проверка штатной установки/данных/скриптов Anomaly. |
| 6 | Самостоятельный запуск и безопасная упаковка runtime | **частично / не пройден** | В репозитории есть вспомогательные механизмы, но завершённый first-run launcher/package с выбором установки игры и проверкой путей не подтверждён. |

## Правила учёта

- Crate, интерфейс, stub, loader или helper сами по себе не закрывают gate.
- Gate закрывается только после выполнения всех критериев из `docs/RUST_EDITION_MIGRATION.md` и сохранения воспроизводимого доказательства.
- DX12 является сохраняемым целевым backend; исправления его runtime повышают надёжность, но сами по себе не доказывают полную сценовую совместимость.
- 22 мода — исходный контрольный набор, а не ограничение будущей поддержки.
- Полную совместимость нельзя выводить из успешной загрузки конфигураций или ресурсов: Gate 5 требует проверки поведения модов.
