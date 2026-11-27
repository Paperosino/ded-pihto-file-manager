# 22. Тестирование и обеспечение качества

> Часть ТЗ «HICS Files». См. [README](README.md).
> Область: уровни тестов, инструменты, тестовые данные, CI-гейты, политика flaky,
> покрытие, релизный чек-лист.
> Зависит от: [05](05-async-runtime.md) (§5.5), [06](06-vfs.md) (трейт `VfsBackend`),
> [07](07-file-operations.md) (§7.2), [19](19-performance.md) (§6), [20](20-security.md) (§7).
> Влияет на: [25](25-roadmap.md) (§5 — приёмка этапов), [26](26-risks.md)
> (R-C03 «QA пишется потом», R-T10/R-T11 — расхождение поведения ФС, R-P06 — паритет ввода).

## 1. Назначение и границы

Документ фиксирует, **чем именно** проверяется каждая группа требований ТЗ,
**сколько** это стоит по времени и **что блокирует merge**. Он не описывает
методику измерения производительности (это [19](19-performance.md) §6) и не
дублирует модель угроз (это [20](20-security.md) §3): здесь только то, как
превратить их в исполняемые проверки.

Границы документа:

| Входит | Не входит |
|---|---|
| Уровни тестов, их число и бюджеты времени | Сами бюджеты производительности (только ссылки на [19](19-performance.md)) |
| Тестовые данные и генераторы | Референсное железо (см. [19](19-performance.md) §3) |
| Контракт-тесты бэкендов | Проектирование бэкендов (см. [06](06-vfs.md)) |
| CI-пайплайн, гейты, кэш, матрица | Лицензирование и поставка (см. [25](25-roadmap.md)) |
| Политика flaky, покрытие, релизный чек-лист | Процесс найма и оценка сроков |

Пять принципов, на которых держится весь документ:

1. **Тест — это требование с исполнителем.** Если требование нельзя проверить
   командой, оно уходит в §20 «Открытые вопросы», а не в тест.
2. **Детерминизм по умолчанию.** Любой тест, зависящий от сети, времени суток,
   локали процесса, порядка обхода `HashMap` или свободного места на диске,
   считается дефектом теста.
3. **Быстрый цикл важнее полного покрытия.** Юнит-тесты ядра обязаны
   укладываться в 20 секунд, иначе разработчик перестаёт их запускать.
4. **Дорогие проверки — не в PR.** Root, loop-устройства, GPU, «холодный кэш»,
   фаззинг на час — это nightly и релизные гейты.
5. **Провал должен быть локализован.** Тест, который при падении не говорит,
   какой инвариант нарушен, не экономит время, а тратит его.

| Вопрос | Раздел |
|---|---|
| Сколько тестов и почему столько | §3 |
| Что тестируем в ядре без ФС | §4 |
| Как тестируем реальные ФС | §5 |
| Как тестируем бэкенды без ФС | §6 |
| Как тестируем отмену и таймеры | §7 |
| Как тестируем модель и QML | §8 |
| Как автоматизируем UI | §9 |
| Как ловим регрессии производительности | §10 |
| Как ловим падения парсеров | §11 |
| Как проверяем безопасность | §12 |
| На чём и в каких комбинациях гоняем | §13 |
| Как это собрано в пайплайн | §14 |
| Что делать с нестабильными тестами | §15 |
| Сколько покрытия достаточно | §16 |
| Что проверить перед релизом | §17 |

## 2. Термины

| Термин | Значение в этом документе |
|---|---|
| **Юнит-тест** | Тест одной функции/типа без I/O, без потоков, без Qt. |
| **Контракт-тест** | Набор проверок, который обязан проходить **любой** бэкенд `VfsBackend`; пишется один раз на трейт. |
| **Интеграционный тест** | Тест, использующий реальную ФС (tempdir или смонтированный образ). |
| **Golden-тест** | Тест, сравнивающий вывод с зафиксированным эталоном (снапшотом). |
| **Property-based тест** | Тест утверждения на множестве сгенерированных входов; при падении proptest минимизирует контрпример. |
| **Фаззинг** | Автоматический поиск падений на мутируемых входах с покрытием (coverage-guided). |
| **Flaky-тест** | Тест, дающий разные результаты на одном и том же коммите без изменений в коде. |
| **Карантин** | Изолированный набор тестов, исключённый из гейта, но продолжающий запускаться. |
| **Baseline** | Зафиксированные метрики (производительность, снапшоты), с которыми сравнивается текущая сборка. |
| **Fixture** | Подготовленное окружение теста (временный каталог, смонтированный образ, фейковый бэкенд). |
| **Oracle** | Внешний источник истины для проверки (например, `xdg-mime` для MIME). |
| **Harness** | Код, который запускает тесты и управляет окружением (AT-SPI-харнесс, FS-харнесс). |
| **Seed** | Фиксированное зерно ГПСЧ, делающее генерацию данных воспроизводимой. |
| **Smoke-набор** | Минимальный набор (≤ 60 с), который обязан быть зелёным всегда. |
| **Pairwise** | Покрытие комбинаций попарно вместо полного декартова произведения. |
| **Инъекция ошибок** | Программная подмена результата операции на заданный `errno`/таймаут. |
| **Мутационное тестирование** | Проверка качества тестов путём внесения мутаций в код (`cargo-mutants`). |

## 3. Пирамида тестов: сколько и чего

Пирамида считается **по времени прогона**, а не по числу тестов: 1 400 юнит-тестов
за 18 секунд полезнее, чем 40 интеграционных за 18 минут.

```mermaid
graph TD
  A["T0 Юнит-ядро<br/>~900 тестов<br/>≤ 20 с"] --> B["T1 Юнит-крейты<br/>~1 100 тестов<br/>≤ 70 с"]
  B --> C["T2 Контракт бэкендов<br/>8 бэкендов × 46 проверок<br/>≤ 90 с"]
  C --> D["T3 Интеграция tempdir<br/>~260 тестов<br/>≤ 4 мин"]
  D --> E["T5 Модель и QML<br/>~90 тестов<br/>≤ 3.5 мин"]
  E --> F["T6 UI-сценарии AT-SPI<br/>30 сценариев<br/>≤ 12 мин"]
  D --> G["T4 Привилегированная интеграция<br/>8 ФС × ~26 сценариев<br/>≤ 22 мин (nightly)"]
  F --> H["T7 Бенчмарки<br/>24 замера<br/>≤ 25 мин (выделенный runner)"]
  G --> I["T8 Фаззинг<br/>12 целей<br/>60 с × 12 (PR), 1 ч × 12 (nightly)"]
  H --> J["T9 Безопасность<br/>~70 проверок<br/>≤ 5 мин"]
```

### 3.1. Таблица уровней

| Ур. | Уровень | Что покрывает | Инструмент | Целевое время прогона |
|---|---|---|---|---|
| **T0** | Юнит-ядро | `Uri`, `EntryName`, natural sort, форматирование, история, выделение, `SortKey`, `FilterSpec` | `cargo nextest`, `proptest`, `insta` | ≤ 20 с |
| **T1** | Юнит-остальное | `hics-fm-vfs` (реестр, канонизация), `-ops` (планировщик, конфликты, undo-журнал), `-meta` (MIME-таблица, xattr-мэппинг), `-config` (миграции), `-trash` | `cargo nextest` | ≤ 70 с |
| **T2** | Контракт бэкендов | Обязательное поведение `VfsBackend` на 8 бэкендах (§6.2) | собственный `backend_suite!` | ≤ 90 с |
| **T3** | Интеграция (без root) | Реальные операции в `tempdir` на корневой ФС CI-агента | `cargo nextest` + `tempfile` | ≤ 4 мин |
| **T4** | Интеграция (root) | 8 ФС через loop-устройства: семантика копирования, разреженность, reflink, xattr, ACL, имена | собственный `FsFixture` + `mkfs`/`mount` | ≤ 22 мин |
| **T5** | Модель и QML | `QAbstractItemModel`-инварианты, делегаты, биндинги, фокус, клавиатура | `qmltestrunner -platform offscreen`, `QAbstractItemModelTester` | ≤ 3.5 мин |
| **T6** | UI-сценарии | 15 сценариев «только клавиатура», 15 «только мышь», скриншот-регрессии статичных состояний | AT-SPI2 + собственный харнесс | ≤ 12 мин |
| **T7** | Бенчмарки | 24 бюджета из [19](19-performance.md) §4 | `criterion`, `hyperfine` | ≤ 25 мин |
| **T8** | Фаззинг | 12 парсеров | `cargo-fuzz` (libFuzzer + ASAN) | 60 с/цель (в PR — только затронутые), 1 ч/цель в nightly |
| **T9** | Безопасность | sandbox escape, zip-slip, TOCTOU, exec, утечки, права индекса | `cargo nextest` + отдельные бинари | ≤ 5 мин |

### 3.2. Числа и их обоснование

| Показатель | Значение | Обоснование |
|---|---|---|
| Всего тестовых случаев (включая сгенерированные) | ≈ 2 800 | ~900 в `-core` + ~1 100 в остальных крейтах + ~260 интеграционных + 368 контрактных + 90 QML + 30 UI + 70 security |
| Доля юнит-тестов в общем времени PR-пайплайна | ≤ 12 % | иначе цикл разработки растягивается |
| Время PR-пайплайна (полный, с кэшем) | ≤ 25 мин | 22 мин — гейты кода; `perf` идёт параллельно на выделенном раннере и определяет внешнюю границу |
| Время smoke-набора (перед push) | ≤ 60 с | должен запускаться на каждой сохранённой правке |
| Время nightly | ≤ 3 ч | окно до утреннего разбора |
| Время релизного гейта | ≤ 8 ч | включает T4 на всех ФС и часовой фаззинг |
| Тестов на 1 000 строк кода ядра | 45…70 | `[ПРЕДПОЛОЖЕНИЕ]`, калибруется на M1 |

Требования к уровням:

| ID | Требование | Ур. |
|---|---|---|
| REQ-TEST-001 | T0 MUST выполняться без root, без сети, без дисплея и без записи вне `TMPDIR`. | MUST |
| REQ-TEST-002 | T0 MUST укладываться в 20 с на референсном железе CI (8 ядер). | MUST |
| REQ-TEST-003 | Каждый уровень MUST запускаться одной командой (`cargo nextest run -p …`, `ctest -R …`, `make test-ui`). | MUST |
| REQ-TEST-004 | Тесты уровней T0–T3 MUST NOT зависеть от порядка запуска и MUST быть параллелизуемыми. | MUST |
| REQ-TEST-005 | Тесты, требующие root, GPU, сети или > 1 ГиБ диска, MUST быть отдельными job'ами и MUST NOT входить в T0–T3. | MUST |
| REQ-TEST-006 | Каждый тест MUST при падении печатать: проверяемый инвариант, вход, фактический и ожидаемый результат. | MUST |
| REQ-TEST-007 | Тестовые данные размером > 64 КиБ MUST генерироваться кодом по seed, а не храниться в репозитории. | MUST |
| REQ-TEST-008 | Набор T0 MUST NOT содержать `sleep`, `thread::sleep` или реальных таймеров. | MUST NOT |
| REQ-TEST-009 | Каждый уровень MUST иметь счётчик «пройдено/пропущено/провалено», и пропуски MUST быть видны в отчёте, а не молча зелёными. | MUST |
| REQ-TEST-010 | Суммарное время PR-пайплайна MUST NOT превышать 25 мин при кэше, из них гейты кода (без `perf`) — 22 мин; превышение — дефект пайплайна. | MUST |

## 4. Юнит-тесты `hics-fm-core`

`hics-fm-core` не зависит ни от tokio, ни от Qt, ни от libc (`ARCH-SKELETON` §A),
поэтому его тесты — самые дешёвые и самые ценные: они проверяют решения, а не
интеграцию.

### 4.1. Что и как проверяется

| Модуль | Инварианты | Примеры тестов | Кол-во |
|---|---|---|---|
| `Uri` | Разбор не теряет байты; `Display` даёт разбор обратно; канонизация идемпотентна; схема нормализуется к нижнему регистру; `file://` с пустым хостом и без — один URI | `uri_roundtrip`, `uri_canon_idempotent`, `uri_scheme_case`, `uri_percent_preserved`, `uri_empty_host` | ≈ 90 |
| `EntryName` | Хранит байты; сравнение — полный порядок; отображение экранирует управляющие символы; длина считается в байтах, не в символах | `name_bytes_roundtrip`, `name_total_order`, `name_display_escapes`, `name_max_255` | ≈ 70 |
| Natural sort | Числовые сегменты сравниваются по значению; ведущие нули не ломают порядок; регистр — вторичный ключ; не-UTF-8 имена упорядочиваются детерминированно | `sort_numeric`, `sort_leading_zeros`, `sort_case_secondary`, `sort_non_utf8_stable` | ≈ 80 |
| Форматирование | Размер: монотонность по байтам, единицы IEC, локаль; дата: TZ и DST не меняют абсолютный момент; права: ACL-маркер | `fmt_size_monotone`, `fmt_size_locale_ru`, `fmt_date_dst`, `fmt_perms_acl` | ≈ 110 |
| История | `back`/`forward` симметричны; новая навигация обрезает forward-ветку; ёмкость вытесняет старейшее; дубликаты схлопываются по правилу из [14](14-keyboard.md) §jumplist | `hist_forward_truncated`, `hist_capacity`, `hist_dedupe` | ≈ 60 |
| Выделение | `anchor`/`cursor` согласованы; range-выделение идемпотентно; `select_all` + `invert` = пусто; удаление элемента сдвигает курсор к соседу | `sel_range_idempotent`, `sel_invert_all`, `sel_cursor_after_remove` | ≈ 80 |
| `SortKey`/`FilterSpec` | Ключ детерминирован; фильтр не зависит от порядка применения | `sortkey_deterministic`, `filter_order_independent` | ≈ 40 |
| Ошибки | `VfsError` → код UI и i18n-ключ покрывают все варианты (exhaustive match в тесте) | `error_all_variants_mapped` | 1 (но полный) |

Сумма по таблице — ≈ 530 кейсов. Остальные ~370 в `-core` — параметризованные
табличные кейсы (форматирование размеров и дат по локалям, грамматика URI,
корпус имён из `mixed`/`unicode`, MIME-таблица), которые в отчёте считаются
отдельными тестами; отсюда ≈ 900 в §3.2.

### 4.2. Property-based тесты (`proptest`)

Свойства формулируются как утверждения о **всех** входах, а не о примерах.
Конфигурация: 2 048 случаев в PR, 100 000 в nightly (`HICS_PROPTEST_CASES`).

| ID | Свойство | Стратегия | Что ловит |
|---|---|---|---|
| P-01 | `parse(render(u)) == u` для любого корректного `Uri` | композиция: схема × путь × query × fragment | потерю/искажение компонентов |
| P-02 | `render(parse(render(u))) == render(u)` (идемпотентность сериализации) | то же | нестабильное кодирование `%` |
| P-03 | `canon(canon(u)) == canon(u)` | `Uri` c `..`, `.`, `//`, `%2e` | неидемпотентную нормализацию |
| P-04 | `parse` на произвольных байтах не паникует, а возвращает `Ok`/`Err` | `vec(any::<u8>(), 0..4096)` | паники, переполнение индексов, `unwrap` |
| P-05 | `EntryName::from_bytes(b).as_bytes() == b` для любых `b` без `/` и `\0` | `vec(any::<u8>(), 0..256)` | потерю байт, «исправление» имени |
| P-06 | Сортировка перестановочно-инвариантна: `sort(shuffle(v)) == sort(v)` | `vec(name_strategy(), 0..64)` + случайная перестановка | зависимость от порядка входа |
| P-07 | Сортировка идемпотентна: `sort(sort(v)) == sort(v)` | то же | нестабильный компаратор |
| P-08 | Компаратор согласован: `cmp(a,b) == Reverse(cmp(b,a))`, `Eq` ⇒ `cmp == Equal` | пары из корпуса имён | нарушение `Ord`-контракта (паника в `sort_unstable`) |
| P-09 | Форматирование размера монотонно: `b1 ≤ b2 ⇒ bytes(fmt(b1)) ≤ bytes(fmt(b2))` | `0u64..1<<50` | «1.0 KiB» > «1024 B» |
| P-10 | История: после `k` операций `back` длина forward-ветки ровно `k` | модель-ориентированный тест (`proptest-state-machine`) | расхождение модели и реализации |
| P-11 | Выделение: `range(a,b)` и `range(b,a)` дают одно множество | пара индексов | асимметрию диапазона |
| P-12 | Фильтр: `visible(union(f1,f2)) == visible(f1) ∪ visible(f2)` для построчных фильтров | `FilterSpec` × имена | неверную композицию фильтров |

```rust
use proptest::prelude::*;
use hics_fm_core::{EntryName, Uri};

fn name_bytes() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(
        prop_oneof![
            Just(b'a'), Just(b'Z'), Just(b'0'), Just(b'.'), Just(b' '),
            Just(0xC3u8), Just(0xA9u8),      // валидный UTF-8
            Just(0xFFu8), Just(0x80u8),      // невалидный UTF-8
            Just(0x1Bu8), Just(b'\n'),       // управляющие
        ],
        1..=255,
    )
    .prop_filter("no separators", |v| !v.contains(&b'/') && !v.contains(&0))
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: std::env::var("HICS_PROPTEST_CASES").ok()
            .and_then(|s| s.parse().ok()).unwrap_or(2_048),
        ..ProptestConfig::default()
    })]

    #[test]
    fn name_roundtrip(b in name_bytes()) {
        let n = EntryName::from_bytes(&b);
        prop_assert_eq!(n.as_bytes(), &b[..]);
        prop_assert_eq!(n.len_bytes(), b.len());
    }

    #[test]
    fn sort_is_permutation_invariant(v in prop::collection::vec(name_bytes(), 0..64)) {
        let mut a: Vec<EntryName> = v.iter().map(|b| EntryName::from_bytes(b)).collect();
        let mut base = a.clone();
        hics_fm_core::sort::natural(&mut base);
        // Детерминированная перестановка: обратный порядок + сдвиг.
        a.reverse();
        hics_fm_core::sort::natural(&mut a);
        prop_assert_eq!(
            base.iter().map(EntryName::as_bytes).collect::<Vec<_>>(),
            a.iter().map(EntryName::as_bytes).collect::<Vec<_>>()
        );
    }

    #[test]
    fn parse_never_panics(raw in prop::collection::vec(any::<u8>(), 0..4096)) {
        let s = String::from_utf8_lossy(&raw);
        let _ = Uri::parse(&s);   // паника = провал теста
    }
}
```

Регрессионные файлы `proptest-regressions/` **коммитятся**: найденный контрпример
становится вечным тестом. Это требование, а не пожелание — см. REQ-TEST-026.

### 4.3. Golden-тесты

Golden-тесты фиксируют **формат вывода**, который видит человек или другая
программа. Инструмент — `insta`; обновление — только через `cargo insta review`
с просмотром диффа в ревью.

| Набор | Источник истины | Объём | Когда обновляется |
|---|---|---|---|
| MIME по имени и magic | `shared-mime-info` + `xdg-mime query filetype` как oracle | 200 имён + 60 magic-сигнатур | при обновлении shared-mime-info |
| Форматирование размеров | таблица в [08](08-metadata.md), локали `ru`, `en` | 60 значений × 2 локали | при изменении правил форматирования |
| Форматирование дат | TZ `Europe/Moscow`, `Asia/Tokyo`, `UTC`; переходы DST | 40 значений × 3 TZ | при изменении относительных дат |
| Сортировка | 30 каталогов имён из `mixed`/`unicode` наборов | 6 снапшотов | при изменении natural sort |
| Имя иконки из MIME | `icon-naming-spec` + таблица [10](10-thumbnails-and-preview.md) | 120 пар | при обновлении таблицы |
| `.trashinfo` | trash-spec 1.0 | 10 примеров | при изменении корзины |
| Миграции `views.json` | `hics-fm-config` | v1→v2, v2→v3 | при добавлении поля |
| Разбор `.desktop` | desktop-entry-spec 1.5 | 25 файлов (в т.ч. битые) | при изменении парсера |

Пример golden-теста MIME с внешним oracle:

```rust
#[test]
fn mime_matches_shared_mime_info_oracle() {
    // Oracle доступен только там, где установлен shared-mime-info;
    // в остальных окружениях тест сравнивает со снапшотом.
    let Ok(oracle) = which::which("xdg-mime") else {
        insta::assert_snapshot!("mime_no_oracle", mime_snapshot_text());
        return;
    };
    let _ = oracle;
    for case in hics_fm_testkit::mime_corpus() {
        let ours = hics_fm_meta::mime::detect(&case.bytes, &case.name);
        let theirs = hics_fm_testkit::xdg_mime_query(&case.path);
        assert_eq!(ours.as_str(), theirs, "расхождение на {:?}", case.name);
    }
}
```

### 4.4. Требования к юнит-уровню

| ID | Требование | Ур. |
|---|---|---|
| REQ-TEST-020 | `hics-fm-core` MUST NOT использовать файловую систему в тестах: только `&[u8]`, `&str`, структуры. | MUST |
| REQ-TEST-021 | Каждая property-функция MUST иметь имя, совпадающее с ID свойства (P-01…P-12) в этом документе. | MUST |
| REQ-TEST-022 | Property-тесты MUST NOT использовать `prop_assume` для отсечения более 20 % входов. | MUST NOT |
| REQ-TEST-023 | Golden-снапшоты MUST храниться в репозитории и MUST ревьюиться как код. | MUST |
| REQ-TEST-024 | Тест, найденный фаззером или property-тестом, MUST быть добавлен как обычный (`regression_*`), а не только как запись в `proptest-regressions/`. | MUST |
| REQ-TEST-025 | Тесты форматирования MUST быть параметризованы локалью явно, а не наследовать локаль процесса. | MUST |
| REQ-TEST-026 | Файлы `proptest-regressions/` MUST быть в репозитории; удаление регрессии запрещено без починки причины. | MUST |
| REQ-TEST-027 | Каждый публичный API-пункт `hics-fm-core` MUST иметь хотя бы один doc-тест (`cargo test --doc`). | SHOULD |
| REQ-TEST-028 | Тесты MUST NOT проверять приватные функции через `#[cfg(test)] pub`; для этого есть модульные тесты внутри модуля. | SHOULD |
| REQ-TEST-029 | Мутационное тестирование (`cargo-mutants`) MUST прогоняться по `-core` в nightly; целевой процент убитых мутантов — ≥ 60 % `[ТРЕБУЕТ ЗАМЕРА]`. | MAY |

## 5. Интеграционные тесты с реальной ФС

Реальная ФС — единственный способ проверить то, что зависит от ядра: `d_type`,
`stx_btime`, reflink, разреженность, `EXDEV`, `ENOSPC`, семантику `rename`,
лимиты имён. Фейковый бэкенд этого не покажет.

### 5.1. Два класса интеграции

| Класс | Где | Права | Время | Что проверяет |
|---|---|---|---|---|
| **I-A: `tempdir`** | корневая ФС агента (обычно ext4 или overlayfs) | обычный пользователь | ≤ 4 мин | логика операций, undo, конфликты, отмена, ошибки доступа |
| **I-B: loop-образ** | собственный образ на каждую ФС | root (или `CAP_SYS_ADMIN`) | ≤ 22 мин | семантика ФС: reflink, sparse, xattr, ACL, btime, `d_type`, имена |

Класс I-A — обязательный в PR. Класс I-B — nightly и релизный гейт: он требует
root и потому не может идти на общих раннерах.

### 5.2. Класс I-A: `tempdir`

```rust
use hics_fm_testkit::Fixture;

#[test]
fn copy_preserves_sparse_file() {
    let fx = Fixture::new().unwrap();          // TempDir + детерминированный seed
    let src = fx.sparse_file("holes.bin", 64 << 20, &[(0, 1 << 20), (8 << 20, 9 << 20)]);
    let dst = fx.path("copy.bin");

    hics_fm_ops::copy_blocking(&src, &dst, Default::default()).unwrap();

    let a = fx.allocated_bytes(&src);
    let b = fx.allocated_bytes(&dst);
    assert!(
        b <= a + (1 << 20),
        "копия раздула разреженный файл: {a} -> {b} байт на диске"
    );
}
```

`Fixture` (в `hics-fm-testkit`) даёт: `TempDir` с очисткой при `Drop`, ограничение
размера (через квоту или `RLIMIT_FSIZE`), хелперы `sparse_file`, `hardlink_pair`,
`xattr_set`, `acl_set`, `make_non_utf8_name`, `set_mtime`, `fill_to(percent)`.

### 5.3. Класс I-B: loop-устройства и матрица ФС

Каждая ФС поднимается одинаково: файл-образ → `mkfs` → `mount -o loop` → тесты →
`umount` → удаление. Всё в `FsFixture` с `Drop`-гарантией размонтирования.

```bash
truncate -s 512M /var/tmp/hics-fs/ext4.img
mkfs.ext4 -q -F /var/tmp/hics-fs/ext4.img
mount -o loop,nosuid,nodev /var/tmp/hics-fs/ext4.img /mnt/hics-ext4
```

| ФС | `mkfs` | Опции монтирования | Что проверяем дополнительно |
|---|---|---|---|
| ext4 | `mkfs.ext4 -q -F` | `loop,nosuid,nodev` | `d_type`, `stx_btime` (при `extra_isize`), отсутствие reflink |
| btrfs | `mkfs.btrfs -q -f` | `loop,nosuid,nodev` | reflink (`FICLONE`), CoW-семантика, `NOCOW`, subvolume |
| xfs | `mkfs.xfs -q -f` | `loop,nosuid,nodev` | reflink (только при `reflink=1`), `stx_btime`, большие каталоги |
| f2fs | `mkfs.f2fs -q -f` | `loop,nosuid,nodev` | сегментная запись, поведение при заполнении |
| tmpfs | — | `mount -t tmpfs -o size=256M` | `btime` не гарантирован; `user.*` xattr — только с ядра 6.6 |
| vfat | `mkfs.vfat -F 32` | `loop,nosuid,nodev,utf8=1` | нет прав/владельцев, нет симлинков, имя ≤ 255 UTF-16, регистронезависимость |
| exfat | `mkfs.exfat` | `loop,nosuid,nodev` | нет прав, `btime` есть, длинные имена |
| ntfs3 | `mkfs.ntfs -Q -F` | `loop,nosuid,nodev` | ACL через `ntfs3`, `btime`, регистронезависимость по умолчанию |

Дополнительно, но не в обязательном гейте: NFS-loopback и CIFS-loopback
(медленно, нестабильно в контейнерах; помечаются `#[ignore]` и запускаются
по `HICS_TEST_NET=1`).

```rust
pub struct FsFixture {
    fs: FsType,
    image: PathBuf,        // /var/tmp/hics-fs/<fs>-<pid>.img
    mountpoint: PathBuf,   // /mnt/hics-<fs>-<pid>
    mounted: bool,
}

impl FsFixture {
    pub fn new(fs: FsType, size_mib: u64) -> Result<Self> { /* truncate + mkfs */ }
    pub fn mount(&mut self) -> Result<()> { /* mount -o loop; ждём появления */ }
    pub fn skip(reason: &str) -> Self { /* печатает SKIP(reason) в stderr */ }
}

impl Drop for FsFixture {
    fn drop(&mut self) {
        // umount с 3 попытками (EBUSY), затем umount -l, затем detached loop cleanup.
        let _ = umount_with_retry(&self.mountpoint);
        let _ = std::fs::remove_file(&self.image);
    }
}
```

Правила харнесса:

| ID | Требование | Ур. |
|---|---|---|
| REQ-TEST-030 | `FsFixture` MUST размонтировать и удалять образ при `Drop`, включая путь паники. | MUST |
| REQ-TEST-031 | Тест, пропущенный из-за отсутствия `mkfs.*` или модуля ядра, MUST печатать `SKIP(<причина>)` и MUST попадать в отчёт как пропуск. | MUST |
| REQ-TEST-032 | Пропуск MUST NOT считаться успехом: CI MUST проверять, что число пропусков не выросло относительно baseline. | MUST |
| REQ-TEST-033 | Образы MUST создаваться в `HICS_TEST_IMG_DIR` (по умолчанию `/var/tmp/hics-fs`), а не в `$HOME`. | MUST |
| REQ-TEST-034 | Ни один тест I-B MUST NOT монтировать образ в каталог внутри рабочей копии репозитория. | MUST NOT |
| REQ-TEST-035 | Тесты I-B MUST быть помечены `#[ignore = "requires root"]` и запускаться с `--include-ignored` только в привилегированном job'е. | MUST |

### 5.4. Как это поднимается в CI

| Аспект | Решение |
|---|---|
| Раннер | отдельный `privileged`-раннер (bare-metal или VM с правом `mount`), метка `tags: [privileged]` |
| Триггер | nightly + MR, затрагивающий `crates/hics-fm-ops/**`, `crates/hics-fm-backend-local/**`, `crates/hics-fm-vfs/**`, `crates/hics-fm-testkit/**` |
| Права | job запускается от пользователя с `sudo -n` на `mount`/`umount`/`mkfs.*` (точечный `sudoers`-файл), а не от root целиком |
| Изоляция | каталог образов и точки монтирования — на отдельном `tmpfs`, чтобы не засорять диск агента |
| Таймаут job'а | 30 мин; при превышении — `allow_failure: false` и разбор |
| Обязательность | ext4, btrfs, xfs, tmpfs — блокируют merge; f2fs, vfat, exfat, ntfs3 — предупреждают |
| Ретраи | запрещены для функциональных падений; разрешены один раз для `EBUSY` при размонтировании (инфраструктурная ошибка) |

### 5.5. Сценарии

Обязательный минимум — все 16 тестов из [07](07-file-operations.md) §7.2. Ниже они
развёрнуты в проверяемые интеграционные случаи (ID `IT-*`); колонка «ФС» показывает,
где случай имеет смысл.

| ID | Сценарий | ФС | Ожидание |
|---|---|---|---|
| IT-01 | `copy_5k_small` | ext4, btrfs, xfs, tmpfs | медиана ≤ 120 мс, не хуже 1.5× `cp` |
| IT-02 | `copy_large_sparse` | ext4, xfs | занято на диске ≤ исходного + 1 МиБ |
| IT-03 | `copy_hardlinks` | ext4, xfs | `nlink` и группы `(dev, ino)` сохранены |
| IT-04 | `copy_xattr_acl` | ext4, xfs, btrfs | все `user.*`/`security.*` и ACL совпадают |
| IT-05 | `copy_symlink` | ext4, btrfs | ссылка осталась ссылкой, цель не скопирована |
| IT-06 | `copy_dangling_symlink` | ext4 | ссылка скопирована, ошибки нет |
| IT-07 | `copy_into_self` | ext4 | отказ `WouldOverwrite`/`InvalidArgument`, ничего не создано |
| IT-08 | `copy_enospc` | vfat (256 МиБ), tmpfs | частичный результат, temp удалён, счётчики верны |
| IT-09 | `copy_name_too_long` | ext4 (255), vfat | `NameTooLong`, исходник цел |
| IT-10 | `copy_non_utf8_name` | ext4, btrfs | байты имени сохранены побайтово |
| IT-11 | `copy_readonly_fs` | ext4 (`ro`) | `ReadOnly`, никаких частичных файлов |
| IT-12 | `copy_immutable_target` | ext4 | `PermissionDenied`, внятное сообщение |
| IT-13 | `move_same_fs` | ext4, xfs | `rename(2)`, inode не меняется |
| IT-14 | `move_cross_fs` | ext4 → vfat | источник удалён только после успешной записи и `fsync` |
| IT-15 | `move_rename_atomic` | ext4 | `RENAME_NOREPLACE`; при гонке побеждает один, второй получает `EEXIST` |
| IT-16 | `rename_exchange` | ext4 | `RENAME_EXCHANGE` меняет местами, потерь нет |
| IT-17 | `kill_mid_copy` | ext4 | после `kill -9` нет файлов под финальными именами с неполным содержимым |
| IT-18 | `resume_after_crash` | ext4 | повторный запуск доводит операцию, дублей нет |
| IT-19 | `undo_copy` | ext4 | скопированное удалено, исходное на месте |
| IT-20 | `undo_move` | ext4 | файл вернулся, метаданные сохранены |
| IT-21 | `trash_roundtrip` | ext4, xfs | `.trashinfo` по спеке, восстановление возвращает исходный путь |
| IT-22 | `trash_cross_device` | ext4 → tmpfs | копирование в корзину домашней ФС, а не `rename` |
| IT-23 | `trash_permission_denied` | ext4 | отказ, файл остаётся на месте |
| IT-24 | `conflict_race` | ext4 | два процесса на одно имя: один выигрывает, второй `EEXIST` |
| IT-25 | `cancel_at_10_50_90` | ext4 | состояние цели корректно на каждой стадии, temp удалён |
| IT-26 | `fuzz_paths` | ext4 | не-UTF-8, 255 байт, `\n`, `..`, `/` в имени — все обработаны |
| IT-27 | `reflink_used` | btrfs, xfs | при `reflink=1` занято ≈ 0, `FICLONE` зафиксирован в трейсе |
| IT-28 | `reflink_fallback` | ext4 | нет `FICLONE` → `copy_file_range`, данные совпадают |
| IT-29 | `copy_file_range_partial` | tmpfs | цикл до полного объёма, смещения верны |
| IT-30 | `copy_no_space_mid_file` | vfat | `NoSpace` с числом нужных байт |
| IT-31 | `copy_dir_deep_100` | ext4 | глубина 100, стек не переполняется |
| IT-32 | `copy_dir_symlink_loop` | ext4 | `ELOOP`, отчёт, частичный результат помечен |
| IT-33 | `delete_non_empty` | ext4 | рекурсивное удаление, `nlink` корректен |
| IT-34 | `delete_open_file` | ext4 | файл удалён, fd остаётся валидным (POSIX-семантика) |
| IT-35 | `watch_inotify_overflow` | ext4 | переполнение `IN_Q_OVERFLOW` → полный ре-скан, а не пропуск |
| IT-36 | `umount_during_copy` | loop ext4 | операция завершается `Io`/`BackendUnavailable`, данные не теряются |
| IT-37 | `disk_full_then_free` | vfat | после освобождения места повторный запуск успешен |
| IT-38 | `copy_acl_default_dir` | ext4, xfs | default ACL каталога применяется к новым файлам |
| IT-39 | `btime_preserved` | xfs, btrfs | `stx_btime` у копии и источника согласованы по правилу [08](08-metadata.md) |
| IT-40 | `case_insensitive_collision` | vfat, ntfs3 | `a.txt` и `A.txt` — конфликт, а не тихая перезапись |

| ID | Требование | Ур. |
|---|---|---|
| REQ-TEST-040 | Все 16 тестов из [07](07-file-operations.md) §7.2 MUST присутствовать в наборе под теми же именами. | MUST |
| REQ-TEST-041 | Каждый тест I-B MUST выполняться на ext4 и на btrfs (минимальная пара). | MUST |
| REQ-TEST-042 | Тесты I-B MUST проверять состояние ФС **после** операции (размер на диске, `nlink`, xattr), а не только код возврата. | MUST |
| REQ-TEST-043 | Тест, требующий конкретной ФС, MUST падать (а не пропускаться), если ФС объявлена обязательной в матрице §13. | MUST |
| REQ-TEST-044 | Интеграционные тесты MUST NOT использовать `sleep` для ожидания событий watcher'а: только ожидание по каналу с таймаутом. | MUST NOT |
| REQ-TEST-045 | Каждый тест I-B MUST оставлять после себя чистое окружение; проверка — отдельный тест `fs_fixture_leaks_nothing`. | MUST |

## 6. Фейковый VFS и контракт-тесты

`hics-fm-testkit::FakeVfs` — не «мок для галочки», а второй полноценный бэкенд
с программируемым поведением. Он позволяет проверить то, что на реальной ФС
воспроизвести нельзя или дорого: `EIO` в середине чтения, ответ через 30 секунд,
батч из одного элемента, `ENOSPC` на 900-м файле из 1 000.

### 6.1. Модель `FakeVfs`

```rust
pub struct FakeVfs {
    inner: Arc<Mutex<FakeState>>,
    clock: Arc<dyn Clock>,
    latency: LatencyModel,
    faults: FaultPlan,
    readiness: ReadinessFlag,
}

pub struct FakeState {
    nodes: BTreeMap<Vec<u8>, Node>,     // путь как байты, BTreeMap → детерминированный обход
    next_ino: u64,
    quota: Option<Quota>,              // для ENOSPC
    read_only: bool,
    watches: Vec<WatchRec>,
}

#[derive(Clone, Default)]
pub struct LatencyModel {
    pub list_first_byte: Duration,     // задержка первого батча
    pub per_batch: Duration,
    pub per_byte: Duration,            // «медленный диск»
    pub jitter: Duration,              // детерминированный: от seed, не от времени
}

pub struct FaultPlan {
    pub rules: Vec<FaultRule>,         // (op, path-glob, nth-call, код, сколько раз)
}
```

Сборка в тесте:

```rust
let fs = FakeVfs::builder()
    .file("/home/u/a.txt", b"hello")
    .dir("/home/u/sub")
    .latency(LatencyModel { per_batch: Duration::from_millis(5), ..Default::default() })
    .fault(FaultRule::once("read_at", "/home/u/a.txt", VfsError::Io {
        source: std::io::Error::from_raw_os_error(libc::EIO), uri: None,
    }))
    .seed(0xC0FFEE)
    .build();
```

### 6.2. Контракт-тесты: один набор на все бэкенды

Контракт оформляется макросом, который разворачивается в набор тестов для
конкретной фабрики. Один и тот же набор (46 проверок, список ниже) обязаны
пройти 8 бэкендов:

| # | Бэкенд | Как поднимается в CI |
|---|---|---|
| 1 | `hics-fm-testkit::FakeVfs` | in-process, без окружения |
| 2 | `backend-local` (`file`, `trash`, `computer`) | tempdir + loop-образ в T4 |
| 3 | `backend-archive` (`archive://`) | zip/tar/7z из фикстур и `evil_archives()` |
| 4 | `backend-search` (`search://`) | поверх `FakeVfs` с предзаполненным индексом |
| 5 | `backend-sftp` | локальный `sshd` в контейнере отдельного job'а (nightly) |
| 6 | `backend-webdav` | локальный WebDAV-сервер (`rclone serve webdav`) |
| 7 | `backend-ftp` | локальный `vsftpd` в контейнере |
| 8 | `backend-gvfs` | mock-сервис на шине сессии (без настоящего GVfs) |

`backend-kio` и `backend-smb` проходят тот же набор, но помечены `optional`:
их падение не блокирует merge, пока они не включены в сборку по умолчанию.

```rust
// hics-fm-testkit/src/contract.rs
#[macro_export]
macro_rules! backend_suite {
    ($name:ident, $factory:expr) => {
        mod $name {
            use super::*;

            #[tokio::test]
            async fn c01_scheme_matches_registry() { /* … */ }

            #[tokio::test]
            async fn c07_list_batches_respect_max() { /* … */ }

            #[tokio::test]
            async fn c14_partial_statx_keeps_ok_slots() { /* … */ }

            #[tokio::test]
            async fn c31_cancel_is_idempotent() { /* … */ }
        }
    };
}
```

Проверки контракта (46 штук, сгруппированы):

| Группа | ID | Что проверяется |
|---|---|---|
| Идентификация | C-01…C-04 | `scheme()` совпадает с реестром; `capabilities()` согласованы с поведением (если `reflink=true`, `reflink()` не возвращает `Unsupported`); `is_available()` не врёт; повторная инициализация идемпотентна |
| Листинг | C-05…C-10 | первый батч ≤ `first_byte`; размер батча ≤ `batch_max`; порядок внутри батча не гарантирован, но полное множество стабильно; пустой каталог даёт пустой поток; отмена останавливает поток; ошибка чтения отдаётся элементом потока, а не паникой |
| `stat`/`statx_batch` | C-11…C-16 | `Follow::NoFollow` не разыменовывает симлинк; частичный отказ сохраняет `Ok`-слоты; число слотов = числу входов; `ENOENT` на пропавшем файле; маска полей уважается; батч эмулируется при отсутствии нативного |
| Открытие/чтение | C-17…C-22 | `create_new` на существующем → `AlreadyExists`; `read_at` за EOF даёт 0 байт; `read_at` с `len=0` → 0; `write_at` возвращает фактическое число; `truncate` расширяет нулями; `fsync` без прав не паникует |
| Namespace | C-23…C-28 | `mkdir` существующего → `AlreadyExists`; `rename` с `NOREPLACE`; `rename` через ФС → `Unsupported`/`CrossDevice`; `remove(Dir)` на непустом → `NotEmpty`; `create(Symlink)`; имена с `/` отвергаются |
| Копирование | C-29…C-33 | `copy_range` может вернуть меньше `len`; `reflink` либо работает, либо `Unsupported`; `EXDEV` при разных томах; копирование в себя отвергается; `copy_range` не меняет offset дескриптора |
| xattr | C-34…C-37 | список/установка/удаление; `ENODATA` на отсутствующем; лимит длины значения; поведение на ФС без xattr — `Unsupported`, а не тихий успех |
| Наблюдение | C-38…C-41 | `watch` отдаёт события создания/удаления/изменения; `unwatch` прекращает поток; переполнение → событие `Overflow`, а не тишина; два watch на один каталог не дублируют события |
| Прочее | C-42…C-46 | `space()` монотонен по свободному месту; `canonicalize` идемпотентен; ошибки не теряют `uri`; `Unsupported` содержит имя операции и схему; отмена после завершения — `Ok` |

### 6.3. Инъекция ошибок

| Ось | Значения | Зачем |
|---|---|---|
| Код ошибки | `ENOSPC`, `EACCES`, `EPERM`, `EIO`, `ENOENT`, `EEXIST`, `EXDEV`, `ELOOP`, `ENAMETOOLONG`, `EROFS`, `EMFILE`, `ETIMEDOUT` | проверка маппинга в `VfsError` и в UI-сообщения |
| Позиция | на 1-м вызове, на N-м, на последнем, на каждом K-м | частичные результаты, повторные попытки |
| Длительность | один раз, постоянно, «N раз, потом успех» | ретраи и восстановление |
| Слой | открытие, чтение, запись, закрытие, `stat`, листинг, watch | где именно теряются данные |
| Форма | ошибка вместо результата, короткий результат, зависание (до таймаута), «медленно, но успешно» | устойчивость к таймаутам и к частичным ответам |

Матрица «операция × код» (фрагмент; полная — в `hics-fm-testkit`):

| Операция | `ENOSPC` | `EACCES` | `EIO` | Таймаут | Частичный ответ |
|---|---|---|---|---|---|
| `copy` (файл) | temp удалён, `NoSpace{needed}` | `PermissionDenied`, ничего не создано | повтор 2×, затем `Io` | пауза, затем `Timeout` | докачка, смещение верно |
| `copy` (дерево) | остановка, отчёт «N из M» | пропуск узла, продолжение | остановка поддерева | остановка, чекпоинт | продолжение с последнего узла |
| `move` | источник цел | источник цел | источник цел | источник цел | — |
| `list` | — | `PermissionDenied` на каталог | частичный список + баннер | частичный список + баннер | батчи не теряются |
| `delete` | — | отказ по узлу, остальные удалены | отказ по узлу | остановка | отчёт «удалено N» |
| `statx_batch` | — | `Err` в слоте | `Err` в слоте | `Timeout` в слоте | остальные слоты `Ok` |
| `watch` | — | `PermissionDenied` | `Overflow` | деградация в polling | события не дублируются |

### 6.4. Детерминизм

| ID | Требование | Ур. |
|---|---|---|
| REQ-TEST-050 | `FakeVfs` MUST быть детерминированным при одинаковом seed: одинаковые входы → одинаковые результаты и одинаковый порядок событий. | MUST |
| REQ-TEST-051 | `FakeVfs` MUST NOT использовать `SystemTime` и реальные таймеры: только внедрённый `Clock`. | MUST NOT |
| REQ-TEST-052 | Контракт-набор MUST прогоняться на всех бэкендах из `ARCH-SKELETON` §A, включая `backend-archive` и `backend-search`. | MUST |
| REQ-TEST-053 | Добавление метода в `VfsBackend` MUST сопровождаться проверкой контракта C-NN в том же PR. | MUST |
| REQ-TEST-054 | `FakeVfs` MUST уметь отдавать «частичный ответ» (короткое чтение, неполный батч) — это отдельный режим, а не следствие ошибки. | MUST |
| REQ-TEST-055 | Контракт-тесты MUST NOT проверять детали реализации (например, точный размер буфера), только наблюдаемое поведение. | MUST NOT |
| REQ-TEST-056 | `FakeVfs` MUST поддерживать квоту и режим «только чтение», чтобы `ENOSPC`/`EROFS` воспроизводились без root. | MUST |

## 7. Тесты асинхронности

### 7.1. Время под контролем

Все тесты с таймерами идут на `tokio::time::pause()`: время не идёт, пока тест
его не сдвинет. Это убирает и `sleep`, и нестабильность на загруженном CI.

```rust
#[tokio::test(start_paused = true)]
async fn idle_timeout_fires_at_exactly_30s() {
    let ctx = OpContext::for_test(Duration::from_secs(30));
    let task = tokio::spawn(async move { simulate_slow_copy(ctx).await });

    tokio::time::advance(Duration::from_secs(29)).await;
    assert!(!task.is_finished(), "сработало раньше времени");

    tokio::time::advance(Duration::from_secs(2)).await;
    let err = task.await.unwrap().unwrap_err();
    assert!(matches!(err, VfsError::Timeout { ms: 30_000 }));
}
```

### 7.2. Фейковые `Clock` и `Spawner`

Границы времени и планирования выносятся в трейты, чтобы их можно было
подменить (см. [05](05-async-runtime.md) §5.5):

```rust
pub trait Clock: Send + Sync {
    fn now(&self) -> Instant;
    fn sleep(&self, d: Duration) -> Pin<Box<dyn Future<Output = ()> + Send>>;
}

pub trait Spawner: Send + Sync {
    fn spawn(&self, f: BoxFuture<'static, ()>);
    fn spawn_after(&self, d: Duration, f: Box<dyn FnOnce() + Send>);
    fn spawn_blocking(&self, f: Box<dyn FnOnce() + Send>);
}

pub struct ManualClock { now: Mutex<Instant> }
pub struct RecordingSpawner { tasks: Mutex<Vec<(Instant, String)>> }
```

`RecordingSpawner` позволяет утверждать «коалесер запланировал ровно один
flush за 16 мс», не проверяя это по реальному времени.

### 7.3. Отмена на каждом шаге

Конвейер копирования ([07](07-file-operations.md) §5.3) состоит из шагов,
и отмена должна быть корректна на каждом. Тест параметризуется шагом.

| Шаг | Что отменяется | Инвариант после отмены |
|---|---|---|
| 1 | Проверка места | ничего не создано |
| 2 | Создание temp (`O_TMPFILE`) | temp не остался |
| 3 | Открытие источника | дескрипторы закрыты |
| 4 | `reflink` | либо клон целиком, либо ничего |
| 5 | `copy_file_range` (середина) | temp удалён, финального имени нет |
| 6 | Сохранение xattr | temp удалён |
| 7 | `set_times` | temp удалён |
| 8 | `fsync` | temp удалён |
| 9 | `linkat`/`rename` | либо старое, либо новое имя; полу-состояния нет |
| 10 | Запись в undo-журнал | журнал согласован (запись либо есть, либо нет) |
| 11 | Обновление прогресса | UI получает финальное состояние `Aborted` |
| 12 | Уведомление watcher'ов | событий о несуществующем файле нет |

Таблица «шаг × ожидаемое состояние» разворачивается в тест:

```rust
#[tokio::test(start_paused = true)]
async fn cancel_at_each_step_leaves_no_partial_final_name() {
    for step in CopyStep::ALL {
        let fx = Fixture::new().unwrap();
        let h = fx.start_copy_cancelling_at(step);
        let _ = h.await;
        fx.assert_no_file_under_final_name("dest.bin");
        fx.assert_no_temp_files();
        fx.assert_journal_consistent();
    }
}
```

### 7.4. `loom` для структур с ручной синхронизацией

`loom` применяется точечно, к трём структурам, где есть собственные атомики и
мьютексы; массово — нельзя, это взрывает время.

| Структура | Что проверяем | Бюджет моделей |
|---|---|---|
| `Coalescer` ([05](05-async-runtime.md) §3.7) | нет двойного flush, нет потерянного элемента | ≤ 200 000 |
| `BatchQueue` (события модели) | порядок вставок сохраняется, нет «дыр» при переполнении | ≤ 200 000 |
| `WatchRegistry` | нет гонки между `watch` и `unwatch` | ≤ 100 000 |

```rust
#[test]
fn coalescer_never_loses_an_item() {
    loom::model(|| {
        let c = loom::sync::Arc::new(Coalescer::<u32>::new(Duration::ZERO));
        let a = { let c = c.clone(); loom::thread::spawn(move || c.push(1, &NoopSpawner)) };
        let b = { let c = c.clone(); loom::thread::spawn(move || c.push(2, &NoopSpawner)) };
        a.join().unwrap();
        b.join().unwrap();
        assert_eq!(c.drain_sorted(), vec![1, 2]);
    });
}
```

Запуск: `RUSTFLAGS="--cfg loom" cargo test -p hics-fm-ops --features loom --release`;
в PR не входит, в nightly — с `LOOM_MAX_PREEMPTIONS=2`.

### 7.5. Стресс 10 000 задач и стабильность RSS

```rust
#[test]
#[ignore = "stress: запускается в nightly"]
fn ten_thousand_tasks_do_not_leak() {
    let rt = build_runtime(&Limits::small()).unwrap();
    let before = rss_kib();
    rt.block_on(async {
        let mut set = JoinSet::new();
        for i in 0..10_000u32 {
            set.spawn(async move { noop_task(i).await });
        }
        while set.join_next().await.is_some() {}
    });
    let after = rss_kib();
    assert!(after < before + before / 20, "RSS вырос более чем на 5 %: {before} -> {after}");
}
```

Дополнительно проверяется счётчик живых `JoinHandle` (REQ-ASY-022): после
завершения стресса он обязан быть нулевым.

### 7.6. Требования

| ID | Требование | Ур. |
|---|---|---|
| REQ-TEST-060 | Любой тест, использующий таймер, MUST запускаться с `start_paused = true` или с внедрённым `ManualClock`. | MUST |
| REQ-TEST-061 | Отмена MUST быть покрыта на каждом шаге конвейеров copy/move/delete/list/extract (минимум 12 × 5 случаев). | MUST |
| REQ-TEST-062 | Тест на отмену MUST проверять **состояние ФС** после отмены, а не только код возврата. | MUST |
| REQ-TEST-063 | `loom` MUST применяться к структурам с ручной синхронизацией; список структур фиксирован в этом разделе. | SHOULD |
| REQ-TEST-064 | Стресс-тест 10 000 задач MUST запускаться в nightly и MUST проверять RSS с допуском 5 %. | SHOULD |
| REQ-TEST-065 | Тесты MUST NOT полагаться на реальную задержку `spawn_blocking`; для «медленной» задачи используется барьер, а не `sleep`. | MUST NOT |
| REQ-TEST-066 | Время остановки runtime (`shutdown_timeout(2s)`) MUST проверяться тестом с `start_paused`. | MUST |
| REQ-TEST-067 | Тест на «зомби»-обновление после отмены MUST проверять, что модель не получила `dataChanged` для отменённого поколения. | MUST |

## 8. Тесты модели и QML

### 8.1. `QtQuickTest` в offscreen-режиме

QML-тесты идут без дисплея и без GPU: `QT_QPA_PLATFORM=offscreen`,
`QT_QUICK_BACKEND=software`. Это делает их пригодными для контейнеров CI.

```qml
// tests/qml/tst_folderlist.qml
import QtQuick
import QtTest
import Hics.Files 1.0

TestCase {
    name: "FolderList"
    when: windowShown

    FolderView {
        id: view
        anchors.fill: parent
        model: FakeFolderModel { count: 5 }
    }

    function test_delegateHeightIsStable() {
        let d = findChild(view, "entryDelegate0")
        verify(d !== null)
        compare(d.height, 32)
    }

    function test_clickSelectsRow() {
        let d = findChild(view, "entryDelegate2")
        mouseClick(d, 10, 10)
        compare(view.selectionModel.selectedRow, 2)
    }
}
```

Запуск: `qmltestrunner -platform offscreen -input tests/qml`. В CI
`ctest -R qml` вызывает тот же бинарь, чтобы отчёт попадал в общий JUnit.

### 8.2. Модель: `QAbstractItemModelTester`

`QAbstractItemModelTester` ловит нарушения контракта `QAbstractItemModel`
(неверные сигналы, несоответствие `rowCount`/`index`, изменения без
`begin/end`) — это самый дешёвый способ поймать батчинг, который «почти
правильный».

```cpp
#include <QAbstractItemModelTester>

void installModelTester(QAbstractItemModel* m) {
    // FatalMode: любое нарушение контракта — падение теста, а не warning.
    new QAbstractItemModelTester(m, QAbstractItemModelTester::FailureReportingMode::Fatal, m);
}
```

Тестируемое поведение:

| ID | Проверка | Как |
|---|---|---|
| M-01 | Батч 512 строк применяется одной транзакцией | счётчик сигналов `rowsInserted` |
| M-02 | Сортировка использует `layoutChanged`, а не `reset` | перехват сигналов, проверка `persistentIndex` |
| M-03 | `dataChanged` приходит с точным диапазоном и маской ролей | `QSignalSpy` |
| M-04 | `roleNames()` стабилен между вызовами | сравнение `QHash` |
| M-05 | Удаление выделенной строки не оставляет висящий `QModelIndex` | `QPersistentModelIndex::isValid()` |
| M-06 | Смена каталога даёт ровно один `beginResetModel`/`endResetModel` | `QSignalSpy` |

Плюс зеркальные тесты на Rust-стороне: последовательность `ModelUpdate`
применяется к эталонной структуре и сравнивается с результатом применения
тех же обновлений по одному — батчирование не должно менять наблюдаемое
состояние.

### 8.3. Делегаты и биндинги

| Что | Как | Порог |
|---|---|---|
| Число биндингов в делегате строки | статический анализ QML (см. ниже) | ≤ 12 ([11](11-ui-architecture.md) §7) |
| Отсутствие `Behavior` в делегате | поиск по AST | 0 |
| Отсутствие `console.log` в горячем пути | поиск по AST | 0 |
| Время создания делегата | `Component.onCompleted` + `console.time` | ≤ 100 мкс |
| Переиспользование делегата | `reuseItems: true` + счётчик созданий | созданий ≤ видимых × 3 при скролле 5 экранов |

Статический анализ биндингов — собственный скрипт на `tree-sitter-qmljs`:

```python
# tools/qml-bindings/check.py
import sys, tree_sitter, tree_sitter_qmljs as tsq

BUDGET = {"EntryDelegate.qml": 12, "DetailsRow.qml": 10, "SidebarItem.qml": 6}

def count_bindings(path):
    src = open(path, "rb").read()
    tree = tree_sitter.Parser(tsq.language()).parse(src)
    # биндинг = пара (property_name, ":" expression), не являющаяся
    # объявлением с типом и не входящая в блок "property var x: ..."
    return sum(1 for n in walk(tree.root_node) if is_binding(n, src))

def main():
    failed = False
    for path, budget in BUDGET.items():
        n = count_bindings(path)
        print(f"{path}: {n} биндингов (бюджет {budget})")
        failed |= n > budget
    sys.exit(1 if failed else 0)
```

Скрипт запускается в job'е `qml-lint` вместе с `qmllint` (ошибки — блокируют,
предупреждения — нет; список исключений — в `qml/qmllint.ignore`).

### 8.4. Клавиатура: синтетические события

Клавиатурные сценарии проверяются на уровне QML/`QTest` там, где не нужен
реальный фокус оконного менеджера: `TestCase.keyClick(item, Qt.Key_Down)`.
Полная карта клавиш ([14](14-keyboard.md)) покрывается таблицей «клавиша →
действие → наблюдаемое состояние», и для каждой строки есть тест.

| Группа | Примеры | Кол-во тестов |
|---|---|---|
| Навигация | `Up/Down/Home/End/PageUp/PageDown`, `Ctrl+Home` | 14 |
| Вход в каталог/выход | `Return`, `Backspace`, `Alt+Up` | 8 |
| Выделение | `Shift+Down`, `Ctrl+A`, `Ctrl+Shift+I`, `Space` | 12 |
| Переименование | `F2`, `Esc`, `Return` (коммит) | 6 |
| Поиск и фильтр | `Ctrl+F`, `Ctrl+L`, `/` (type-ahead), `Esc` | 9 |
| Буфер | `Ctrl+C/X/V` | 6 |
| Вкладки и панели | `Ctrl+T`, `Ctrl+W`, `F3`, `F9` | 8 |

| ID | Требование | Ур. |
|---|---|---|
| REQ-TEST-070 | QML-тесты MUST запускаться с `-platform offscreen` и MUST NOT требовать GPU. | MUST |
| REQ-TEST-071 | Модель MUST проходить `QAbstractItemModelTester` в режиме `Fatal` в каждом тесте, где она мутируется. | MUST |
| REQ-TEST-072 | Число биндингов в делегате MUST проверяться статически; превышение бюджета MUST ломать сборку. | MUST |
| REQ-TEST-073 | Каждая строка карты клавиш из [14](14-keyboard.md) MUST иметь автоматический тест или обоснованное исключение в `tests/keyboard/EXCEPTIONS.md`. | MUST |
| REQ-TEST-074 | Тесты делегатов MUST проверять размеры при `dpr = 1.0`, `1.5`, `2.0`. | MUST |
| REQ-TEST-075 | QML-тесты MUST NOT зависеть от системной темы: тема фиксируется на `Hics.Test` в `tests/qml/qmldir`. | MUST |
| REQ-TEST-076 | Скриншот-тесты MUST NOT использоваться для анимированных состояний. | MUST NOT |
| REQ-TEST-077 | Тест MUST проверять, что `data()` не выполняет I/O: в тестовой сборке I/O из `data()` паникует. | SHOULD |

## 9. UI-автоматизация

### 9.1. Стек

| Компонент | Роль | Почему |
|---|---|---|
| **AT-SPI2** (`at-spi2-core`) | дерево доступности через D-Bus | единственный стандартный путь на Linux; Qt отдаёт его через `QAccessible` |
| **`pyatspi`** (пакет `python3-pyatspi`) | доступ к дереву из Python | прямой, без прослоек |
| **собственный харнесс `tests/ui/hicsatspi`** | сценарии, ожидания, скриншоты | dogtail/LDTP не дают нужной точности ожиданий и падают на больших списках |
| **dogtail** | быстрые ad-hoc проверки вручную | удобен для отладки, не для гейта |
| **Orca** | ручная проверка озвучки | автоматизировать речь нельзя, но можно проверить, что текст есть |

Почему не только dogtail: он строит снимок всего дерева на каждый шаг, и на
списке из 100 000 строк это секунды на действие. Харнесс работает точечно:
находит узел по роли и имени, держит `Accessible`-ссылку, ждёт изменения
свойства через `object:property-change` сигнал.

```python
# tests/ui/hicsatspi/app.py
from gi.repository import Atspi

class App:
    def __init__(self, bus_name="org.hics.Files"):
        self.root = Atspi.get_desktop(0)
        self.app = self._find_app(bus_name)

    def wait_for(self, role, name, timeout=5.0):
        """Ждём узел по роли и имени, без полного обхода дерева на каждом шаге."""
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            hit = self._find(self.app, role, name)
            if hit is not None:
                return hit
            time.sleep(0.05)
        raise TimeoutError(f"не найден {role}:{name}")

    def press(self, role, name):
        node = self.wait_for(role, name)
        action = node.get_action_iface()
        action.do_action(0)
```

### 9.2. Что именно автоматизируем

Два набора по 15 сценариев. Смысл разделения — требование паритета ввода
([00](00-vision.md) §4.1): любое действие достижимо и мышью, и клавиатурой.

**Только клавиатура (15):**

| # | Сценарий | Проверяемый результат |
|---|---|---|
| K-01 | Запуск → фокус в списке | `role=table`, есть фокус, озвучено имя каталога |
| K-02 | `Down` × 5 → `Return` | открыт пятый элемент, хлебная крошка обновилась |
| K-03 | `Alt+Up` из каталога | вернулись в родителя, курсор на прежнем элементе |
| K-04 | `Ctrl+L`, ввод пути, `Return` | переход по введённому пути |
| K-05 | `F2`, новое имя, `Return` | файл переименован, фокус на нём |
| K-06 | `Ctrl+A`, `Delete`, подтверждение | все элементы в корзине, список пуст |
| K-07 | `Ctrl+Z` после удаления | элементы восстановлены |
| K-08 | `Shift+Down` × 3, `Ctrl+C`, переход, `Ctrl+V` | скопировано 3 файла, прогресс показан и закрыт |
| K-09 | `Ctrl+F`, ввод, `Esc` | фильтр применён и снят, выделение сохранено |
| K-10 | `Ctrl+T`, `Ctrl+Tab`, `Ctrl+W` | вкладки создаются, переключаются, закрываются |
| K-11 | `F9` (панель), `Tab` внутрь, `Esc` | панель доступна с клавиатуры, фокус возвращается |
| K-12 | `Space` на каталоге | содержимое выделено (режим «просмотр») |
| K-13 | Палитра команд `Ctrl+Shift+P`, ввод «copy» | команда найдена и выполнена |
| K-14 | `Ctrl+H` (скрытые), `Ctrl+Shift+H` | видимость скрытых переключается, состояние сохраняется |
| K-15 | Навигация по Miller columns стрелками | колонки открываются/закрываются, фокус предсказуем |

**Только мышь (15):**

| # | Сценарий | Проверяемый результат |
|---|---|---|
| M-01 | Двойной клик по каталогу | вход в каталог |
| M-02 | Одиночный клик + `Ctrl+клик` | множественное выделение |
| M-03 | `Shift+клик` по диапазону | диапазон выделен |
| M-04 | Клик по заголовку колонки | сортировка, стрелка направления |
| M-05 | Drag файла на папку в sidebar | перемещение, прогресс, undo-запись |
| M-06 | Drag на другое окно (Wayland DnD) | передача через `wl_data_device` |
| M-07 | Правый клик → «Свойства» | диалог с метаданными, закрывается `Esc` |
| M-08 | Правый клик → «Переименовать» | inline-редактор, `Esc` отменяет |
| M-09 | Resize окна | колонки пересчитываются, ничего не обрезано |
| M-10 | Скролл колесом до конца 10 000 записей | нет пустых строк, миниатюры догружаются |
| M-11 | Клик по хлебной крошке | переход на уровень |
| M-12 | Клик по «+» на вкладках | новая вкладка |
| M-13 | Двойной клик по границе колонки | автоподбор ширины |
| M-14 | Клик по чекбоксу в details view | выделение строки, счётчик обновился |
| M-15 | Перетаскивание разделителя панелей | панель меняет ширину, состояние сохраняется |

### 9.3. Скриншот-регрессии

Скриншоты допускаются **только для статичных состояний** (пустой каталог,
список 20 файлов, диалог, ошибка, тёмная/светлая тема) и только в
программном рендере — иначе результат зависит от GPU-драйвера.

| Параметр | Значение |
|---|---|
| Рендер | `QT_QUICK_BACKEND=software`, `QT_SCALE_FACTOR=1`, фиксированный `fontconfig` (`tests/ui/fonts.conf`) |
| Размер | 1280×800, окно без декораций |
| Допуск по пикселям | ≤ 0.05 % пикселей с ΔE2000 > 2.0 |
| Игнорируемые области | курсор, каретка, часы, анимация прогресса, скроллбар |
| Хранение | LFS (`tests/ui/screenshots/*.png`), обновление — отдельный MR с описанием |
| Число эталонов | 24 (2 темы × 12 состояний) |

| ID | Требование | Ур. |
|---|---|---|
| REQ-TEST-080 | UI-сценарии MUST работать через AT-SPI2, без записи координат кликов в коде теста. | MUST |
| REQ-TEST-081 | Каждый сценарий MUST проверять наблюдаемое состояние (роль, имя, свойство), а не только отсутствие ошибки. | MUST |
| REQ-TEST-082 | Наборы K-01…K-15 и M-01…M-15 MUST быть обязательными; сокращение — только через §20. | MUST |
| REQ-TEST-083 | UI-тесты MUST NOT зависеть от позиции окна и от разрешения экрана. | MUST NOT |
| REQ-TEST-084 | Скриншот-эталоны MUST обновляться только отдельным MR и MUST NOT обновляться автоматически в CI. | MUST |
| REQ-TEST-085 | UI-тесты MUST запускаться против настоящего `hics-fm-app`, а не против урезанного стенда. | MUST |
| REQ-TEST-086 | При падении UI-теста MUST сохраняться: скриншот, дамп дерева AT-SPI и лог приложения. | MUST |

## 10. Бенчмарки и perf-регрессии

### 10.1. Инструменты и где они живут

| Инструмент | Для чего | Где |
|---|---|---|
| `criterion` | микробенчмарки: `data()`, сортировка, фильтр, natural sort, форматирование | `benches/` каждого крейта |
| `hyperfine` | сравнение с `cp`, `rsync`, `tar` на сгенерированных деревьях | `benches/external/` + скрипты |
| `qmlprofiler` | кадры, биндинги, создание делегатов | отдельный job |
| собственный `hics-fm --bench` | бюджеты [19](19-performance.md) §4 из CLI, без GUI | `hics-fm-cli` |

```rust
fn bench_sort_100k(c: &mut Criterion) {
    let data = hics_fm_testkit::TreeGen::new(0x5EED).names(100_000);
    let mut g = c.benchmark_group("sort");
    g.sample_size(30).warm_up_time(Duration::from_secs(3));
    g.bench_function("natural_100k", |b| {
        b.iter_batched(|| data.clone(), |mut v| hics_fm_core::sort::natural(&mut v),
                       criterion::BatchSize::LargeInput);
    });
}
```

### 10.2. Отдельный runner и baseline

| Аспект | Решение |
|---|---|
| Раннер | выделенный bare-metal, метка `tags: [perf]`; контейнеры запрещены (шумят) |
| Настройки | CPU governor `performance`, THP `madvise`, `nice -n -5`, отключённый `irqbalance` на время прогона |
| Baseline | ветка `perf/baseline`, обновляется при каждом релизе; сравнение — `criterion --baseline perf-baseline` |
| Порог | регрессия медианы > 15 % ломает сборку ([19](19-performance.md) REQ-PERF-003) |
| Исключения | `perf-allowlist.toml` с обязательным полем `reason` и `expires` |
| Число прогонов | 30 выборок для микробенчей; 5 для внешних команд |
| «Холодный» кэш | отдельный job, `echo 3 > /proc/sys/vm/drop_caches` (root), помечен `unstable` |

```toml
# perf-allowlist.toml
[[entry]]
bench = "copy/small_many_batch"
max_regression_pct = 25          # временно: смена ФС на раннере
reason = "runner переведён на btrfs, reflink меняет профиль"
expires = "2027-01-31"
```

### 10.3. История метрик

| Что | Формат | Где | Срок хранения |
|---|---|---|---|
| Результат каждого прогона | JSON (`criterion` estimate + git sha + окружение) | артефакт job'а | 1 год |
| Сводная история | `bench-history/<YYYY-MM>-<sha8>.json` | ветка `perf/history` | бессрочно |
| График | SVG, генерируется скриптом `tools/perf/plot.py` | артефакт + страница отчёта | 1 год |

Правило чтения: смотреть на **медиану и p95 за последние 20 прогонов**, а не
на единичный выброс; регрессией считается устойчивый сдвиг медианы.

### 10.4. Требования

| ID | Требование | Ур. |
|---|---|---|
| REQ-TEST-090 | Каждый бюджет из [19](19-performance.md) §4 MUST иметь бенчмарк с тем же именем, что бюджет. | MUST |
| REQ-TEST-091 | Бенчмарки MUST запускаться только на выделенном раннере и MUST NOT запускаться на общих агентах. | MUST |
| REQ-TEST-092 | Регрессия > 15 % по медиане MUST ломать сборку, кроме записей `perf-allowlist.toml` с неистёкшим `expires`. | MUST |
| REQ-TEST-093 | Каждый результат MUST содержать: git sha, версию ядра, ФС, модель диска, версии Rust и Qt, число прогонов, медиану, p95. | MUST |
| REQ-TEST-094 | «Холодные» тесты MUST быть отдельными, помечены `unstable` и MUST NOT блокировать merge. | MUST |
| REQ-TEST-095 | Запись в allowlist без `reason` MUST отвергаться валидатором конфига в CI. | MUST |
| REQ-TEST-096 | Бенчмарк MUST NOT печатать результат в stdout в свободной форме: только JSON для парсера. | SHOULD |
| REQ-TEST-097 | Сравнение с `cp`/`rsync` MUST фиксировать их версии. | SHOULD |

## 11. Фаззинг

### 11.1. Цели

Фаззится всё, что разбирает **чужой** ввод. Это не «дополнительная проверка», а
основной способ найти падения в парсерах до пользователя.

| # | Цель | Вход | Класс дефекта |
|---|---|---|---|
| F-01 | MIME-magic | байты + имя | паника, OOM, зависание на рекурсивных правилах |
| F-02 | ZIP | архив | переполнение, zip-slip, циклы, битые заголовки |
| F-03 | TAR | архив | длинные имена (`L`/`K`), sparse, pax-заголовки |
| F-04 | 7z | архив | словари, solid-блоки, кодировки имён |
| F-05 | `.desktop` | текст | `Exec`-инъекции, дубликаты ключей, локализованные секции |
| F-06 | `Exec`-строка | текст | экранирование `%f/%F/%u/%U`, кавычки, `;`, `$( )` |
| F-07 | URI | строка | `%`-последовательности, вложенные схемы, очень длинные пути |
| F-08 | `views.json` | JSON | рекурсия, огромные числа, неизвестные поля |
| F-09 | PNG-чанки миниатюр | байты | размеры, `tEXt`/`Thumb::*`, «бомбы» IHDR |
| F-10 | `.trashinfo` | текст | percent-encoding, абсолютные пути, `..` |
| F-11 | `session.json` | JSON | миграции, битые ссылки на вкладки |
| F-12 | Парсер поискового запроса | текст | glob/regex-инъекции, катастрофический бэктрекинг |

```rust
// fuzz/fuzz_targets/archive_zip.rs
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // Распаковка в FakeVfs: сеть, диск и root не нужны, инвариант —
    // «нет паники и нет записи вне корня».
    let fs = hics_fm_testkit::FakeVfs::new();
    let _ = hics_fm_backend_archive::zip::open_and_extract(data, &fs, Default::default());
});
```

### 11.2. Corpus

| Правило | Значение |
|---|---|
| Каталог | `fuzz/corpus/<target>/` в репозитории |
| Seed-набор | 20–50 реальных файлов на цель (минимальные, лицензионно чистые) |
| Минимизация | `cargo fuzz tmin <target> <crash>` перед добавлением в corpus |
| Рост corpus | ≤ 20 МиБ на цель; превышение — вынести в артефакт, не в git |
| Регрессии | каждый найденный краш → файл в corpus + обычный тест `regression_*` |

### 11.3. CI

| Ветка | Длительность | Параметры |
|---|---|---|
| PR (для затронутых целей) | 60 с на цель | `-max_total_time=60 -rss_limit_mb=2048 -timeout=25` |
| Ночной | 1 ч на цель | `-max_total_time=3600`, `-use_value_profile=1`, ASAN |
| Релизный | 1 ч на цель + прогон всего corpus | то же |

Сборка — `cargo +nightly fuzz run <target> -- -max_total_time=…` с
`RUSTFLAGS="-C instrument-coverage"` не нужна: используется ASAN-сборка
libFuzzer.

### 11.4. Триаж падений

```mermaid
stateDiagram-v2
  [*] --> Found: фаззер упал
  Found --> Dedup: хеш стека + минимальный вход
  Dedup --> Known: совпал с базой
  Dedup --> New: новый
  Known --> [*]: комментарий в тикете
  New --> Triage: приоритет (RCE/паника/зависание)
  Triage --> Fix
  Fix --> Regression: вход в corpus + unit-тест
  Regression --> [*]
```

| ID | Требование | Ур. |
|---|---|---|
| REQ-TEST-100 | Все 12 целей из §11.1 MUST существовать и MUST собираться в nightly. | MUST |
| REQ-TEST-101 | Фаззинг MUST запускаться на каждом PR, затрагивающем парсер, с лимитом 60 с на затронутую цель. | MUST |
| REQ-TEST-102 | Найденный краш MUST становиться обычным регрессионным тестом в том же PR, что и починка. | MUST |
| REQ-TEST-103 | Фаззинг архивов MUST выполняться с распаковкой в `FakeVfs`; запись на реальную ФС из фаззера запрещена. | MUST NOT |
| REQ-TEST-104 | Падение фаззера MUST NOT считаться «известной проблемой» без тикета с владельцем. | MUST |
| REQ-TEST-105 | Corpus MUST NOT содержать файлы, нарушающие лицензию; источник каждого seed'а фиксируется в `fuzz/corpus/README.md`. | MUST |
| REQ-TEST-106 | Зависание (timeout) MUST считаться дефектом наравне с падением. | SHOULD |

## 12. Тесты безопасности

Проверки соответствуют модели угроз [20](20-security.md) §3.2 и её приёмке §7.

| ID | Тест | Атака | Ожидание |
|---|---|---|---|
| SEC-01 | `sandbox_escape` | декодер пишет в `/etc`, `/proc`, `$HOME` | отказ, запись не произошла |
| SEC-02 | `sandbox_kill` | декодер в бесконечном цикле | `SIGKILL` по таймауту, UI не завис |
| SEC-03 | `sandbox_fd_only` | декодер получает путь вместо fd | проверка: в окружении нет пути, только `/proc/self/fd/N` |
| SEC-04 | `sandbox_rlimit` | декодер просит 8 ГиБ / 1000 потоков | отказ по `RLIMIT_AS`/`RLIMIT_NPROC` |
| SEC-05 | `zip_slip` | 20 архивов с `../`, абсолютными путями, симлинками | все отвергнуты, ничего не записано вне корня |
| SEC-06 | `tar_symlink` | tar с симлинком на `/etc/passwd` | отказ с перечнем записей |
| SEC-07 | `zip_bomb` | 1000:1 и 100:1 | 1000:1 отвергнут, 100:1 — предупреждение |
| SEC-08 | `toctou_rename` | подмена цели между проверкой и `rename` | `RENAME_NOREPLACE`, данные не потеряны |
| SEC-09 | `toctou_symlink` | подмена каталога симлинком | `openat2(RESOLVE_BENEATH)`, отказ |
| SEC-10 | `exec_no_shell` | `Exec=sh -c "$(id)"`, `;`, `\|`, backticks | ничего не исполнено, `Exec` разобран как argv |
| SEC-11 | `desktop_untrusted` | `.desktop` из чужого каталога | требуется подтверждение, `TryExec` проверяется |
| SEC-12 | `secret_not_in_log` | пароль SMB/токен в операции | grep по логам и диагностике: 0 совпадений |
| SEC-13 | `index_permissions` | чтение индекса другим пользователем | каталог 0700, файлы 0600 |
| SEC-14 | `world_writable_tmp` | temp в общем каталоге | `O_TMPFILE`/уникальный каталог 0700, без гонки имён |
| SEC-15 | `umask_respected` | создание файла при `umask 077`/`022` | права соответствуют ожиданию |
| SEC-16 | `spoof_mixed_script` | имя Latin+Cyrillic, RTL override | индикация показана, имя не «исправлено» |
| SEC-17 | `mime_fuzz` | 1 млн итераций | без падений (в nightly) |
| SEC-18 | `archive_fuzz` | 1 млн итераций | без падений (в nightly) |
| SEC-19 | `credential_never_echoed` | CLI с `--password` | значение не в stdout/stderr/history |
| SEC-20 | `plugin_permissions` | плагин без разрешения на запись | вызов отвергнут на уровне API |

Набор архивов для SEC-05 (20 штук, генерируются `hics-fm-testkit::evil_archives()`):

| # | Вариант |
|---|---|
| 1 | `../../etc/passwd` |
| 2 | `/etc/passwd` (абсолютный) |
| 3 | `a/../../b` |
| 4 | `./../x` |
| 5 | `..\\..\\x` (windows-стиль разделителя) |
| 6 | симлинк `link → /etc` + запись через `link/passwd` |
| 7 | hardlink на `/etc/shadow` |
| 8 | имя с `\0` в середине |
| 9 | имя 4096 байт |
| 10 | `..%2f..%2fetc` (percent-encoded) |
| 11 | UTF-8 overlong encoding `..` |
| 12 | имя, нормализующееся в `..` (NFD/NFKC) |
| 13 | запись с `ATTR_READONLY` поверх существующего |
| 14 | дубликат имени с разным регистром |
| 15 | запись в `.` (пустое имя) |
| 16 | `.../` (три точки) |
| 17 | симлинк-цепочка длиной 40 (ELOOP) |
| 18 | точка монтирования внутри архива (устройство) |
| 19 | FIFO вместо файла |
| 20 | запись в путь, где компонент — существующий симлинк наружу |

| ID | Требование | Ур. |
|---|---|---|
| REQ-TEST-110 | Все тесты SEC-01…SEC-20 MUST присутствовать и MUST быть обязательными в релизном гейте. | MUST |
| REQ-TEST-111 | Тесты безопасности MUST проверять **отсутствие побочного эффекта** (файл не создан, лог чист), а не только код ошибки. | MUST |
| REQ-TEST-112 | SEC-12 MUST быть автоматическим grep-тестом по артефактам прогона, а не ручной проверкой. | MUST |
| REQ-TEST-113 | Набор вредоносных архивов MUST генерироваться кодом и MUST NOT храниться как бинарные файлы в git. | MUST |
| REQ-TEST-114 | Тесты безопасности MUST NOT требовать root, кроме случаев, где проверяется привилегированная операция (тогда — отдельный job). | MUST |

## 13. Матрица совместимости

Полный декартов прогон невозможен (это тысячи комбинаций), поэтому используется
попарное покрытие: каждая пара «ось × значение» встречается хотя бы в одной
конфигурации.

| Ось | Значения | Обязательность |
|---|---|---|
| **Дистрибутив** | HICS (целевой), Fedora (current), Ubuntu LTS, Debian stable, Arch (rolling), openSUSE Tumbleweed | HICS — MUST; Fedora/Ubuntu — MUST; остальные — SHOULD |
| **Ядро** | **6.18** (минимум и эталон), 6.19+ (forward) | 6.18 — MUST; новее — SHOULD |
| **Qt** | **6.9** (как у оболочки HICS), 6.10+ (forward) | 6.9 — MUST; новее — SHOULD |
| **Сессия** | Wayland (Hyprland 0.56.2) | MUST |
| **Масштаб** | 1.0, 1.5, 2.0 (+ дробный 1.25) | 1.0 и 2.0 — MUST; 1.5 и 1.25 — SHOULD |
| **Локаль** | `ru_RU.UTF-8`, `en_US.UTF-8`, `ar_SA.UTF-8` (RTL), `ja_JP.UTF-8`, `tr_TR.UTF-8` | все MUST (для UI-набора) |
| **ФС** | ext4, btrfs, xfs, tmpfs, vfat, exfat, ntfs3, f2fs | по §5.4 |
| **DE** | HICS, GNOME, KDE Plasma | HICS — MUST; GNOME/KDE — SHOULD |
| **Архитектура** | x86_64, aarch64 | x86_64 — MUST; aarch64 — SHOULD |

Минимальный набор конфигураций (24), покрывающий все пары:

| # | Дистрибутив | Ядро | Сессия | Масштаб | Локаль | Что ловит |
|---|---|---|---|---|---|---|
| 1 | HICS | 6.6 | Wayland | 2.0 | ru | целевая среда |
| 2 | HICS | 6.6 | Wayland | 1.0 | en | базовая линия |
| 3 | HICS | 6.18 | Wayland | 1.5 | ru | основная цель, дробный масштаб |
| 4 | HICS (Hyprland 0.56.2) | 6.18 | Wayland | 1.0 | en | **основная** цель: полный набор `statmount`/`landlock`/`io_uring` |
| 5 | HICS | 6.6 | Wayland | 1.0 | ar | RTL |
| 6 | HICS | 6.6 | Wayland | 1.0 | ja | CJK-имена |
| 7 | HICS | 6.6 | Wayland | 1.0 | tr | регистр (i/İ) |
| 8 | Fedora | 6.12 | Wayland | 2.0 | en | новое ядро, дробный DPR |
| 9 | Fedora | 6.18 | Wayland | 1.0 | ru | новое ядро |
| 10 | Ubuntu LTS | 6.8 | Wayland | 1.5 | en | Wayland-стек Ubuntu |
| 11 | Ubuntu (25.10+) | 6.18 | Wayland | 1.25 | ru | дробный масштаб |
| 12 | Другой Wayland-композитор (Sway/GNOME) | 6.18 | Wayland | 1.0 | ar | проверка не-зависимости от Hyprland |
| 13 | Debian | 6.1 | Wayland | 2.0 | ja | LTS-ядро |
| 14 | Debian (trixie+) | 6.18 | Wayland | 1.0 | tr | минимальные версии |
| 15 | Arch | 6.12 | Wayland | 2.0 | en | свежие библиотеки |
| 16 | openSUSE | 6.12 | Wayland | 1.5 | ru | другой набор патчей |
| 17 | GNOME | 6.6 | Wayland | 2.0 | en | чужая тема/иконки |
| 18 | GNOME Shell | 6.18 | Wayland | 1.0 | ru | порталы GNOME |
| 19 | KDE | 6.6 | Wayland | 2.0 | en | KIO-соседство |
| 20 | KDE Plasma | 6.18 | Wayland | 1.5 | ja | DnD в KDE |
| 21 | HICS | 6.6 | Wayland | 2.0 | en | btrfs как корень |
| 22 | HICS | 6.6 | Wayland | 1.0 | ru | xfs как корень |
| 23 | HICS (aarch64) | 6.6 | Wayland | 2.0 | en | другая архитектура |
| 24 | HICS | 6.6 | Wayland | 1.0 | en | Flatpak-сборка |

Что проверяется в каждой конфигурации: smoke-набор (открыть, навигировать,
скопировать, удалить, поиск), затем 1–2 целевых сценария из таблицы.

| ID | Требование | Ур. |
|---|---|---|
| REQ-TEST-120 | Каждая конфигурация из таблицы §13 MUST запускаться в nightly (не все в одном прогоне: 24 конфигурации распределяются по 4 агентам). | MUST |
| REQ-TEST-121 | Тест, требующий конкретной версии ядра, MUST получать её из `uname -r` и MUST NOT «угадывать» наличие syscall. | MUST |
| REQ-TEST-122 | Проверка RTL MUST включать скриншот-эталон и проверку порядка колонок. | MUST |
| REQ-TEST-123 | Проверка локали MUST NOT зависеть от наличия локали в системе: при отсутствии — `SKIP`, а не падение. | MUST |
| REQ-TEST-124 | Различия поведения между поддерживаемыми Wayland-композиторами (Hyprland vs Sway/GNOME) MUST быть задокументированы в `docs/known-differences.md` и покрыты тестом. | SHOULD |
| REQ-TEST-125 | Матрица MUST пересматриваться при смене минимальных требований (ядро, Qt); старые значения MUST выводиться из обязательных. | MUST |

## 14. CI

### 14.1. Пайплайн

```mermaid
graph LR
  A["lint<br/>fmt, clippy, cargo-deny<br/>~2 мин"] --> B["build<br/>debug + release<br/>~6 мин"]
  B --> C["unit T0/T1<br/>~90 с"]
  B --> D["contract T2<br/>~90 с"]
  C --> E["integration T3<br/>~4 мин"]
  D --> E
  E --> F["qml + model T5<br/>~3.5 мин"]
  B --> G["fuzz (затронутые цели)<br/>~3 мин"]
  E --> H["security T9<br/>~5 мин"]
  B --> I["ui T6<br/>~12 мин"]
  B --> J["perf T7<br/>~25 мин (отдельный runner)"]
  E --> K["it-privileged T4<br/>~22 мин (nightly / ops-изменения)"]
```

### 14.2. Этапы и бюджеты

| Этап | Содержимое | Время (с кэшем) | Блокирует merge |
|---|---|---|---|
| `lint` | `cargo fmt --check`, `clippy -D warnings`, `cargo-deny`, `qmllint`, проверка биндингов | 2 мин | да |
| `build` | debug + release, `--locked` | 6 мин | да |
| `unit` | T0 + T1 | 90 с | да |
| `contract` | T2 на всех бэкендах | 90 с | да |
| `integration` | T3 | 4 мин | да |
| `qml` | T5 + `QAbstractItemModelTester` | 3.5 мин | да |
| `security` | T9 (SEC-01…16, 19, 20) | 5 мин | да |
| `fuzz-pr` | 60 с на затронутые цели | 3 мин | да |
| `ui` | T6 (30 сценариев) | 12 мин | да (advisory до M4, дальше — блокирует) |
| `perf` | T7 | 25 мин | да, при регрессии > 15 % |
| `it-privileged` | T4 | 22 мин | да для ext4/btrfs/xfs/tmpfs; предупреждение для остальных |
| `nightly-*` | T4 полностью, T8 по часу, стресс, loom, мутации | 3 ч | нет (но баг — блокирует релиз) |

Критический путь PR-пайплайна: `build` (6) → `integration` (4) → `ui` (12) = 22 мин.
`perf` (25 мин) и `it-privileged` (22 мин) идут **параллельно** на собственных
раннерах и не удлиняют путь; merge ждёт их результата, но не их места в очереди
общих агентов.

### 14.3. Кэш

| Что | Ключ | Размер |
|---|---|---|
| `~/.cargo/registry` + `~/.cargo/git` | `Cargo.lock` хеш | ~400 МиБ |
| `target/` (debug) | `Cargo.lock` + toolchain + профиль | 2–6 ГиБ |
| `sccache` | содержимое объектов | 5 ГиБ (LRU) |
| Qt-сборка | версия Qt + `CMakeLists.txt` | 1–2 ГиБ |
| corpus фаззера | имя цели + хеш corpus | 200 МиБ |

Правило: `target/` кэшируется только для неизменённого `Cargo.lock`; при
изменении — инкрементальная сборка дороже чистой, поэтому кэш инвалидируется
полностью.

### 14.4. GitLab CI

```yaml
# .gitlab-ci.yml (фрагмент)
stages: [lint, build, test, qml, security, ui, perf, privileged, nightly]

variables:
  CARGO_TERM_COLOR: always
  CARGO_INCREMENTAL: "0"
  RUST_BACKTRACE: "1"
  QT_QPA_PLATFORM: offscreen

default:
  image: registry.hics.dev/ci/rust-qt:1.85-qt6.8
  cache: &cache
    key:
      files: [Cargo.lock]
    paths: [.cargo/registry, .cargo/git, target]
    policy: pull-push

lint:
  stage: lint
  script:
    - cargo fmt --all -- --check
    - cargo clippy --workspace --all-targets -- -D warnings
    - cargo deny check
    - qmllint -I qml qml/Hics/Files/*.qml
    - python3 tools/qml-bindings/check.py
  cache: *cache

build:
  stage: build
  script:
    - cargo build --workspace --locked
    - cargo build --workspace --release --locked
  artifacts:
    paths: [target/release/hics-fm]
    expire_in: 1 day

unit:
  stage: test
  needs: [build]
  script:
    - cargo nextest run -p hics-fm-core -p hics-fm-vfs -p hics-fm-ops -p hics-fm-meta --profile ci
  artifacts:
    when: always
    reports:
      junit: target/nextest/ci/junit.xml

contract:
  stage: test
  needs: [build]
  script:
    - cargo nextest run -p hics-fm-testkit --features contract --profile ci

integration:
  stage: test
  needs: [unit]
  script:
    - cargo nextest run -p hics-fm-ops --features it-tempdir --profile ci

qml:
  stage: qml
  needs: [integration]
  script:
    - cmake -B build-qml -DCMAKE_BUILD_TYPE=RelWithDebInfo
    - cmake --build build-qml -j
    - QT_QPA_PLATFORM=offscreen ctest --test-dir build-qml --output-junit qml.xml

security:
  stage: security
  needs: [integration]
  script:
    - cargo nextest run -p hics-fm-app --features security-tests --profile ci

ui:
  stage: ui
  needs: [build]
  script:
    - ./target/release/hics-fm --headless &
    - python3 -m pytest tests/ui -q --junitxml=ui.xml
  artifacts:
    when: on_failure
    paths: [tests/ui/artifacts/]

perf:
  stage: perf
  tags: [perf, bare-metal]
  rules:
    - if: $CI_PIPELINE_SOURCE == "merge_request_event"
    - if: $CI_COMMIT_BRANCH == $CI_DEFAULT_BRANCH
  script:
    - ./ci/perf-run.sh --baseline perf-baseline --threshold 15
  artifacts:
    paths: [bench-history/]

it-privileged:
  stage: privileged
  tags: [privileged]
  rules:
    - if: $CI_PIPELINE_SOURCE == "schedule"
    - if: $CI_PIPELINE_SOURCE == "merge_request_event"
      changes:
        - crates/hics-fm-ops/**/*
        - crates/hics-fm-backend-local/**/*
        - crates/hics-fm-vfs/**/*
        - crates/hics-fm-testkit/**/*
  script:
    - ./ci/fs-matrix.sh --fs ext4,btrfs,xfs,tmpfs,f2fs,vfat,exfat,ntfs3
  allow_failure: false
  timeout: 30m

fuzz-nightly:
  stage: nightly
  tags: [fuzz]
  rules:
    - if: $CI_PIPELINE_SOURCE == "schedule"
  parallel:
    matrix:
      - TARGET: [mime_magic, zip, tar, sevenz, desktop, exec, uri,
                 views_json, thumbnail_png, trashinfo, session_json, search_query]
  script:
    - cargo +nightly fuzz run $TARGET -- -max_total_time=3600 -rss_limit_mb=2048
  timeout: 2h
```

### 14.5. Что блокирует merge

| Блокирует | Не блокирует (предупреждает) |
|---|---|
| `lint`, `build`, `unit`, `contract`, `integration`, `qml`, `security` | `it-privileged` для f2fs/vfat/exfat/ntfs3 |
| `ui` с M4 | `ui` до M4 |
| `perf` при регрессии > 15 % без allowlist | `perf` при регрессии 5…15 % (комментарий обязателен) |
| провал любого теста с меткой `P0` | предупреждения `qmllint` |
| рост числа пропущенных тестов относительно baseline | предупреждения `clippy::pedantic` |

| ID | Требование | Ур. |
|---|---|---|
| REQ-TEST-130 | PR-пайплайн MUST быть параллельным по stages; последовательный прогон всех job'ов запрещён. | MUST |
| REQ-TEST-131 | Все job'ы MUST публиковать JUnit-отчёт; отсутствие отчёта — дефект job'а. | MUST |
| REQ-TEST-132 | Кэш MUST NOT влиять на корректность: прогон с холодным кэшем MUST давать тот же результат. | MUST |
| REQ-TEST-133 | Каждый job MUST иметь таймаут; бесконечный job — дефект конфигурации. | MUST |
| REQ-TEST-134 | Секреты MUST NOT попадать в артефакты и логи; `ci/check-artifacts.sh` проверяет это. | MUST NOT |
| REQ-TEST-135 | Изменение `.gitlab-ci.yml` MUST ревьюиться отдельно от кода продукта. | SHOULD |

## 15. Политика flaky-тестов

Flaky-тест хуже отсутствующего: он приучает игнорировать красное.

```mermaid
stateDiagram-v2
  [*] --> Healthy
  Healthy --> Suspect: 1 падение без изменения кода
  Suspect --> Healthy: 20 прогонов зелёные
  Suspect --> Quarantined: повтор на том же коммите
  Quarantined --> Fixed: причина найдена и устранена
  Fixed --> Healthy: 20 прогонов зелёные
  Quarantined --> Deleted: SLA истёк, причина не найдена
```

| Правило | Значение |
|---|---|
| Метка | `@flaky(<ticket>)` в имени теста или `#[flaky]`-атрибут; видна в отчёте |
| Карантин | каталог `tests/quarantine/`, исключён из гейта, запускается nightly |
| SLA на починку | P0 (теряет данные/безопасность) — 3 дня; остальные — 14 дней |
| Просрочка SLA | тест удаляется, требование, которое он покрывал, помечается непокрытым в §16 |
| Ретраи | запрещены для функциональных падений; разрешён **один** ретрай при инфраструктурной ошибке (`EBUSY`, обрыв агента, `OOM` агента) с обязательной пометкой в отчёте |
| «Retry до зелёного» | запрещено; пайплайн с `retry: 3` на тестовом job'е не проходит ревью |
| Метрика | доля flaky ≤ 1.5 % от всех тестов; считается по 20 последним прогонам |
| Обнаружение | nightly перезапускает каждый тест 3 раза на одном коммите; расхождение → метка |

| ID | Требование | Ур. |
|---|---|---|
| REQ-TEST-140 | Flaky-тест MUST быть помечен и MUST NOT оставаться в блокирующем гейте. | MUST |
| REQ-TEST-141 | Повторный запуск теста «до зелёного» MUST NOT использоваться как способ пройти гейт. | MUST NOT |
| REQ-TEST-142 | Карантин MUST иметь владельца и срок; бессрочный карантин запрещён. | MUST |
| REQ-TEST-143 | Доля flaky MUST измеряться автоматически и MUST публиковаться в отчёте недели. | MUST |
| REQ-TEST-144 | Причина flaky MUST быть устранена, а не «замаскирована» увеличением таймаута, если причина — гонка. | MUST |

## 16. Покрытие

| Область | Цель по строкам | Цель по ветвям | Инструмент | Комментарий |
|---|---|---|---|---|
| `hics-fm-core` | ≥ 80 % (цель 90 %) | ≥ 70 % | `cargo-llvm-cov` | чистая логика, покрывать дешево |
| `hics-fm-vfs`, `-ops` | ≥ 80 % | ≥ 70 % | `cargo-llvm-cov` | ядро продукта |
| `-meta`, `-trash`, `-config` | ≥ 75 % | ≥ 65 % | `cargo-llvm-cov` | много табличных данных |
| `-backend-local` | ≥ 70 % | ≥ 55 % | `cargo-llvm-cov` | часть путей требует root |
| `-qt` (C++/Rust мост) | ≥ 50 % | — | `llvm-cov` + `gcov` | FFI-обвязка |
| QML | ≥ 50 % (по строкам QML-тестов) | — | `qmltestrunner` + покрытие через `QML_COVERAGE` | `[ТРЕБУЕТ ЗАМЕРА]` |
| Общая по workspace | ≥ 80 % | — | `cargo-llvm-cov` | критерий 1.0 из [25](25-roadmap.md) §7 |

```bash
cargo llvm-cov --workspace --lcov --output-path lcov.info \
  --ignore-filename-regex '(generated|tests?/|fuzz/)' 
cargo llvm-cov report --summary-only
```

Правила:

| ID | Требование | Ур. |
|---|---|---|
| REQ-TEST-150 | Покрытие `hics-fm-core` MUST быть ≥ 80 % на момент 1.0 и MUST NOT падать между релизами (ratchet). | MUST |
| REQ-TEST-151 | Покрытие MUST считаться по ветвям для `-core` и `-ops`; по строкам — для остальных. | SHOULD |
| REQ-TEST-152 | Сгенерированный код, `#[cfg(test)]`-обвязка и FFI-заглушки MUST исключаться из подсчёта с указанием причины. | MUST |
| REQ-TEST-153 | Погоня за 100 % MUST NOT быть целью: непокрытые ветки допустимы, если это обосновано в `coverage-exclusions.md`. | MUST NOT |
| REQ-TEST-154 | Снижение покрытия более чем на 2 п.п. в PR MUST требовать комментария-обоснования. | SHOULD |
| REQ-TEST-155 | Покрытие MUST NOT использоваться как единственная метрика качества: рядом публикуется число мутаций, убитых в `-core`. | SHOULD |

## 17. Релизный чек-лист и приёмка этапа

### 17.1. Чек-лист релиза (30 пунктов)

| # | Пункт | Критерий | Кто |
|---|---|---|---|
| 1 | Все блокирующие job'ы зелёные на релизном коммите | 100 % | CI |
| 2 | Нет открытых дефектов уровня «потеря данных» | 0 | QA |
| 3 | Нет открытых дефектов `P0`/`P1` | 0 | QA |
| 4 | Покрытие `-core` ≥ 80 %, ratchet соблюдён | да | CI |
| 5 | Мутационное тестирование `-core` прогнано, отчёт приложен | ≥ 60 % убито | QA |
| 6 | T4 пройден на ext4, btrfs, xfs, tmpfs | 100 % | CI |
| 7 | T4 пройден на vfat, exfat, ntfs3, f2fs (или зафиксирован пропуск) | 100 % / пропуски объяснены | CI |
| 8 | 30 UI-сценариев пройдены на Wayland | 100 % | CI |
| 9 | Те же 30 сценариев пройдены на втором композиторе (Sway) | 100 % | CI |
| 10 | Все 24 скриншот-эталона совпадают или обновлены осознанно | да | QA |
| 11 | Бенчмарки: ни одной регрессии > 15 % без allowlist | 0 | CI |
| 12 | Бюджеты [19](19-performance.md) §4 перемерены на эталонном железе | отчёт «бюджет/факт» | QA |
| 13 | Фаззинг: часовой прогон всех 12 целей без новых крашей | 0 | CI |
| 14 | Все SEC-01…SEC-20 зелёные | 100 % | CI |
| 15 | `cargo-deny` без запрещённых лицензий и уязвимостей | 0 | CI |
| 16 | `cargo-audit` без известных уязвимостей (или с обоснованным исключением) | 0 / исключение | CI |
| 17 | Матрица совместимости: 24 конфигурации прогнаны в nightly | 24/24 | CI |
| 18 | RTL-проверка (ar) пройдена, скриншоты приложены | да | QA |
| 19 | Локали ru/en/ar/ja/tr: нет обрезанного текста в диалогах | 0 случаев | QA |
| 20 | HiDPI 1.0/1.5/2.0: иконки и миниатюры не мыльные, эмблемы не масштабируются | да | QA |
| 21 | Доступность: AT-SPI-дерево содержит имена, роли, состояния | выборочно 20 узлов | QA |
| 22 | Orca: 5 ключевых сценариев озвучены осмысленно | да | QA |
| 23 | Краш-репорты за период: нет новых сигнатур > 1 % сессий | да | QA |
| 24 | Доля flaky ≤ 1.5 %, карантин без просрочек | да | QA |
| 25 | Все `[ТРЕБУЕТ ЗАМЕРА]` из релизного объёма закрыты или перенесены | 0 в объёме | Архитектор |
| 26 | Документация ТЗ обновлена под фактические решения | да | Архитектор |
| 27 | Миграции конфига проверены на данных предыдущего релиза | да | QA |
| 28 | Обновление с предыдущей версии: настройки, сессия, закладки сохранены | да | QA |
| 29 | Пакеты собираются из чистого клона по инструкции | да | CI |
| 30 | Демо-сценарий релиза записан и просмотрен | да | Продукт |

### 17.2. Приёмка этапа

Процесс из [25](25-roadmap.md) §5, развёрнутый в артефакты:

| Шаг | Артефакт | Гейт |
|---|---|---|
| 1. Демо | 5-минутное видео по сценарию этапа | воспроизводится на чистой машине |
| 2. Бенчмарки | таблица «бюджет / факт / отклонение» | отклонение ≤ 15 % или обосновано |
| 3. Тесты | отчёт покрытия нового кода + все прошлые зелёные | покрытие нового кода ≥ 70 % |
| 4. Ревизия долга | список отложенного с тикетами и приоритетами | нет пунктов без владельца |
| 5. Ревизия ТЗ | дифф `docs/spec/` в том же PR | решения зафиксированы |

| ID | Требование | Ур. |
|---|---|---|
| REQ-TEST-160 | Этап MUST NOT закрываться без прохождения всех пяти шагов §17.2. | MUST |
| REQ-TEST-161 | Релизный чек-лист MUST быть 30 пунктов и MUST проверяться в тикете релиза, а не «в голове». | MUST |
| REQ-TEST-162 | Пункт чек-листа, который нельзя проверить, MUST быть переформулирован или удалён. | MUST |
| REQ-TEST-163 | Пропуск T4 на обязательной ФС MUST блокировать релиз, а не помечаться «известным». | MUST NOT |
| REQ-TEST-164 | Демо-видео MUST записываться на релизной сборке, а не на debug. | SHOULD |

## 18. Краш-репорты и телеметрия качества

Телеметрия — **opt-in**. По умолчанию приложение не отправляет ничего.

| Что | Значение |
|---|---|
| Включение | явный чекбокс при первом запуске, отдельный пункт в настройках; значение в `telemetry.enabled` |
| Отправляется | сигнатура краша (хеш стека), версия, дистрибутив, ядро, Qt, композитор, DPR, локаль, длительность сессии до краша |
| Не отправляется | имена файлов, пути, содержимое каталогов, размеры файлов, имя пользователя, hostname |
| Транспорт | HTTPS на собственный коллектор; никаких сторонних SDK |
| Срок хранения | 90 дней, затем агрегаты |
| Отзыв | удаление по `installation_id` по запросу |

Формат записи:

```json
{
  "schema": 1,
  "signature": "hics-fm@1.0.3+copy_range_unwrap@core::ops::copy::step",
  "version": "1.0.3",
  "distro": "hics-1", "kernel": "6.6.8", "qt": "6.8.4",
  "session": "wayland", "dpr": 2.0, "locale": "ru_RU",
  "uptime_s": 812, "backtrace_hash": "9f2c…",
  "telemetry": "opt-in"
}
```

Как читать отчёт:

| Вопрос | Метрика | Действие |
|---|---|---|
| Что падает чаще всего | топ-10 сигнатур по числу сессий | тикет `P0`, если > 1 % сессий |
| Где падает | распределение по этапу (запуск/листинг/копирование/миниатюры) | приоритет этапа |
| Стало ли хуже | сравнение с предыдущим релизом по сигнатурам | регрессия — блокер |
| Влияет ли окружение | срез по сессии, DPR, ядру | гипотеза о причине |

| ID | Требование | Ур. |
|---|---|---|
| REQ-TEST-170 | Телеметрия MUST быть выключена по умолчанию и MUST требовать явного согласия. | MUST |
| REQ-TEST-171 | Схема телеметрии MUST NOT содержать путей, имён файлов и иных персональных данных. | MUST NOT |
| REQ-TEST-172 | Тест MUST проверять, что при `telemetry.enabled=false` не происходит ни одного сетевого соединения. | MUST |
| REQ-TEST-173 | Пользователь MUST иметь возможность увидеть отправляемые данные до отправки (кнопка «показать»). | SHOULD |
| REQ-TEST-174 | Краш-репорт MUST сохраняться локально даже при выключенной телеметрии, чтобы пользователь мог приложить его к багу. | SHOULD |

## 19. Крайние случаи самого тестирования

| Ситуация | Поведение |
|---|---|
| Тест зависит от TZ машины | все тесты форматирования дат задают `TZ` явно; тест-«сторож» проверяет, что `TZ` не `UTC` по умолчанию |
| Локаль в системе отсутствует (`ar_SA.UTF-8`) | `SKIP(no locale)`, но CI обязан иметь все пять локалей в образе |
| `/tmp` смонтирован `noexec` | тесты, которым нужен запуск helper'а, используют `HICS_TEST_TMP` на исполняемой ФС |
| Нет user namespaces | тесты sandbox помечаются `SKIP`; job sandbox требует `unshare` в ядре агента |
| Медленный CI (в 3 раза медленнее) | таймауты масштабируются `HICS_TEST_TIMEOUT_SCALE`, но **не** бюджеты производительности |
| Нет GPU / нет GL | T5 идёт в software-рендере; тесты, требующие GL, помечены `#[ignore]` и идут на GPU-агенте |
| Ядро без `landlock`/`openat2` | тесты деградации проверяют fallback, а не падают |
| `inotify` лимит исчерпан | тест `watch_many_dirs` проверяет обработку `ENOSPC` от `inotify_add_watch` |
| ФС CI — overlayfs | тесты, где важна семантика (`btime`, reflink), идут только на loop-образах |
| Часы в CI «прыгают» | тесты используют `Instant`/`ManualClock`; тест-«сторож» ловит `SystemTime` в горячем пути |
| Тест требует 10 ГиБ свободного места | помечен `#[ignore]`, идёт в nightly с проверкой свободного места до запуска |
| Одновременный запуск двух прогонов на одном агенте | блокировка через `flock` на `HICS_TEST_LOCK`; иначе — падение с внятным сообщением |

## 20. Открытые вопросы

1. **Сколько стоит T4 в реальности?** 8 ФС × 26 сценариев на loop-образах может
   выйти за 22 минуты на слабом агенте. Нужен замер на M1; возможно, разделить
   на два job'а по 4 ФС.
2. **Кто владеет UI-тестами?** AT-SPI-харнесс — это отдельный проект на Python
   внутри репозитория. Нужен ли отдельный человек/роль или это задача QA-инженера
   полного цикла?
3. **Достаточно ли `FakeVfs` для контракта?** Он не воспроизводит поведение
   `getdents64` при параллельном удалении. Нужен ли «шумный» режим с
   конкурентными мутациями, или это покрывается T4?
4. **Нужен ли `loom` для `-vfs`-кэшей?** Сейчас список из трёх структур. Кэши
   атрибутов ([06](06-vfs.md) §8) могут иметь гонку, которую loom поймает.
5. **Скриншот-регрессии на Qt: чем сравнивать?** Собственный ΔE-скрипт или
   `qmlscene`+ImageMagick `compare`? Влияет на допуски и на скорость.
6. **Фаззинг миниатюр:** фаззить только PNG-чанки или весь конвейер декодирования
   (включая `libheif`, `ffmpeg`)? Второе дороже, но ловит больше.
7. **Покрытие QML:** инструментовка QML-тестов даёт приблизительные числа.
   Оставляем ли цель 50 % или переходим на «все публичные типы имеют тест»?
8. **Мутационное тестирование:** `cargo-mutants` на `-ops` может занять часы.
   Ограничиться `-core` или ввести бюджет по времени?
9. **Карантин и релиз:** допустимо ли выпускать релиз с тестом в карантине, если
   требование покрыто вручную? Предложение: нет для `P0`, да для остальных.

## 21. Ссылки

- `F-09` в `research/facts.md` — бюджеты, на которые опираются perf-тесты.
- [05](05-async-runtime.md) §5.5 — требования к тестам асинхронности.
- [06](06-vfs.md) §3.4 — контракт `VfsBackend`, который проверяет T2.
- [07](07-file-operations.md) §7.2 — обязательные тесты операций.
- [19](19-performance.md) §6 — методология измерения и инструменты.
- [20](20-security.md) §7 — приёмка безопасности.
- [25](25-roadmap.md) §5 — процесс приёмки этапа.
- `cargo nextest`: <https://nexte.st/>
- `proptest`: <https://docs.rs/proptest/latest/proptest/>
- `insta`: <https://docs.rs/insta/latest/insta/>
- `loom`: <https://docs.rs/loom/latest/loom/>
- `tokio::time::pause`: <https://docs.rs/tokio/latest/tokio/time/fn.pause.html>
- `cargo-llvm-cov`: <https://github.com/taiki-e/cargo-llvm-cov>
- `cargo-fuzz` (книга): <https://rust-fuzz.github.io/book/cargo-fuzz.html>
- `libfuzzer-sys`: <https://crates.io/crates/libfuzzer-sys>
- `criterion` (книга): <https://bheisler.github.io/criterion.rs/book/>
- `hyperfine`: <https://github.com/sharkdp/hyperfine>
- `cargo-deny`: <https://github.com/EmbarkStudios/cargo-deny>
- `cargo-audit` / RustSec: <https://github.com/rustsec/rustsec>
- Qt Quick Test: <https://doc.qt.io/qt-6/qtquicktest-index.html>
- `TestCase` в QML: <https://doc.qt.io/qt-6/qml-qttest-testcase.html>
- `QAbstractItemModelTester`: <https://doc.qt.io/qt-6/qabstractitemmodeltester.html>
- QPA и платформенные плагины (offscreen): <https://doc.qt.io/qt-6/qpa.html>
- Доступность Qt: <https://doc.qt.io/qt-6/accessible.html>
- `Accessible` в QML: <https://doc.qt.io/qt-6/qml-qtquick-accessible.html>
- AT-SPI2: <https://www.freedesktop.org/wiki/Accessibility/AT-SPI2/>
- `at-spi2-core`: <https://github.com/GNOME/at-spi2-core>
- Orca: <https://wiki.gnome.org/Projects/Orca>
- `dogtail`: <https://pypi.org/project/dogtail/>
- `LDTP`: <https://pypi.org/project/ldtp/>
- `tree-sitter-qmljs`: <https://github.com/yuja/tree-sitter-qmljs>
- GitLab CI YAML: <https://docs.gitlab.com/ci/yaml/>
- Linux: `io_uring` — <https://man7.org/linux/man-pages/man7/io_uring.7.html>
- Linux: `openat2(2)` — <https://man7.org/linux/man-pages/man2/openat2.2.html>
- Linux: `inotify(7)` — <https://man7.org/linux/man-pages/man7/inotify.7.html>
- Linux: `fanotify(7)` — <https://man7.org/linux/man-pages/man7/fanotify.7.html>
- Linux: `landlock` — <https://docs.kernel.org/userspace-api/landlock.html>
- Linux: `seccomp(2)` — <https://man7.org/linux/man-pages/man2/seccomp.2.html>
- KIO perf (эталон сравнения, `F-01`): <https://blogs.kde.org/2026/07/28/making-kio-copy-many-files-fast/>
- Dolphin 26.08 (`F-01`): <https://blogs.kde.org/2026/08/26/dolphin-26.08-and-kio-perf-improvements/>
