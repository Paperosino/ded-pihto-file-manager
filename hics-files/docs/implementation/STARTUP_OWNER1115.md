# REQ-PERF-176 и REQ-PERF-177. Публикация пустого выделения

28.12.2026, код `c581d82c`, ветка `feat/owner-fd-6b064049`. Норма из docs/spec/01-competitive-analysis.md для старта до интерактивности составляет 400 мс от execve до первого кадра. Для нового окна или вкладки предел составляет 120 мс на пустом каталоге и на 10 000 записях. Обе проверки остаются открыты.

## Что изменилось

В `crates/hics-fm-qt/src/model/selection.rs` завершение наблюдения каталога и навигация вкладки вызывают `sync_selection_rows`. Раньше даже при пустом выборе Rust обходил весь индекс, строил массив из N изменений и отправлял его в `FolderModelShim::update_selection`, где Qt повторно обходил N элементов. В `cpp/folder_model_shim.cpp` метод `BatchText::project` задаёт каждой новой строке `selected = false`. Пока в эту модель ни разу не передавались роли выделения, для пустого выбора можно пропустить оба обхода. Для 10 000 строк размер массива изменений при таком вызове снизился с 10 000 до нуля.

Поле `FolderModelRust::selection_roles_written` в `src/model.rs` общее для обычной и виртуальной ветвей. До вызова Qt с непустым массивом ставим флаг, поскольку обработчик dataChanged может тут же очистить выбор. Флаг сохраняется до разрушения модели. Это консервативная граница оптимизации. После первого выделения даже пустой набор по-прежнему проходит через полную синхронизацию, включая возврат к переиспользованным строкам вкладки. Счётчики, контекст, ревизии, ведущая строка и размеры публикуются прежним путём. Если Qt начнёт создавать строки с выставленным выделением или появится другой писатель этой роли, условие пропуска потребуется пересмотреть. Оба исходных файла совпадали с 180e4b21 до этой правки. Изменения 926a06ae в подготовке представления и строках независимы.

## Проверки и воспроизведение

`rustfmt --check --edition 2024 --config skip_children=true` на обоих файлах и `git diff --check` в границах среза прошли. Автономный тест 1/1 проверил пустую модель, выбор последней строки и последующую очистку 10 000 строк. В отдельной пробе с оптимизацией медиана на вызов при пустом выборе составила около 1 нс для раннего выхода и 38 463 нс для полной ветви (при повторе из документа 1 и 33 646 нс соответственно). Малое значение близко к стоимости цикла. Это изолированное сравнение двух ветвей одной функции. В него не входят Qt, построение индекса, рендеринг и запуск процесса. В пробе использован настоящий код Selection и упрощённые структуры EntryId и SelectionChange.

Из корня hics-files с дисковым TMPDIR можно повторить тест и микроизмерение без Cargo. Временный каталог автоматически удаляется.

```bash
python3 -B - <<'PY'
from pathlib import Path
import os, subprocess, tempfile
core = Path("crates/hics-fm-core/src/selection.rs").read_text().split("#[cfg(test)]")[0]
qt = Path("crates/hics-fm-qt/src/model/selection.rs").read_text()
fn = qt[qt.index("fn selection_changes("):qt.index("/// Intersect retained")]
test = qt[qt.index("    #[test]\n    fn pristine_selection"):qt.index("    #[test]\n    fn filtering_retains")]
src = """#![allow(dead_code)]
use std::collections::BTreeMap;
#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord)]
pub struct EntryId(pub u64);
mod qobject {pub struct SelectionChange {pub row:i32, pub selected:bool}}
use core_selection::Selection;
mod core_selection {
""" + core + "}\n" + fn
bench = """
fn main() {
    use std::hint::black_box;
    let rows:BTreeMap<_,_>=(0..10000_u16).map(|i|(EntryId(u64::from(i)),i32::from(i))).collect();
    let s=Selection::default();
    let mut samples=[Vec::new(),Vec::new()];
    for n in 0..21 {
        for i in [n%2,1-n%2] {
            let start=std::time::Instant::now();
            for _ in 0..128 {
                black_box(selection_changes(black_box(&s),black_box(&rows),black_box(i==1)));
            }
            samples[i].push(start.elapsed().as_nanos()/128);
        }
    }
    for mut v in samples {v.sort();println!("{} ns/call",v[10]);}
}
"""
args = "systemd-run --user --scope -q -p MemorySwapMax=0 -p MemoryMax=512M -p CPUQuota=100%".split()
with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as d:
    p = Path(d)/"probe.rs"
    for flag, body in [("--test",test),("-O",bench)]:
        p.write_text(src + body)
        subprocess.run(args + ["rustc","--edition","2024",flag,"-C","codegen-units=1",p,"-o",p.with_suffix("")], check=True)
        subprocess.run(args + [p.with_suffix("")], check=True)
PY
```

Сборка моста, проверка сигналов Qt и измерения GUI переданы ведущему. Под общим qa.lock с выделенным target и лимитами выполнить `cargo test -p hics-fm-qt --lib pristine_selection_skips_rows_but_reused_rows_are_cleared`. На собранном приложении проверить выделение, очистку и возврат между вкладками, включая смену виртуального и локального каталога. Затем выполнить `python3 -B scripts/view-perf.py "$BINARY" --warm-wayland "$WAYLAND_SOCKET" --opengl --strict-warm` на согласованном стенде с одноразовыми данными. Сопоставить результаты с обеими нормами, отдельно проверить новый экземпляр окна, если стенд измеряет только Ctrl+T. Offscreen не подтверждает норматив.
