# Проект приёмки восьми требований

Срез от 03f59b13. Все восемь записей остаются partial. Номера условий
ниже начинаются с единицы. Встроенный генератор читает действующие
матрицы и реестр, проверяет привязку к ТЗ и возвращает полные проекты
в stdout. Он сохраняет историю, включая FAIL, и не выдаёт квитанций.
Для проверки из hics-files выполнить

```bash
sed -n '/^\x60\x60\x60python$/,/^\x60\x60\x60$/{ /^\x60/d; p; }' docs/implementation/audits/fast29-budgets-admission.md | python3 -B -
```

## Границы доказательств

- REQ-ARCV-076, 1 и 3. Нужен release на NVMe ext4 с FUSE, все 13
  значений в бюджете, фактическое падение задания при превышении и
  публикация JSON и JUnit одной попытки. SATA с reference=false
  не удовлетворяет условию. Локальные пробы проверяют обработчики.
- REQ-PERF-006, 2. Задать HICS_CHAPTER_REPORT и HICS_CHAPTER_GRAPHS
  для script:chapter-profiles. Нужны совпадение HEAD, отчёт 59 бюджетов,
  34 повторных запуска с CPU-стеками и 59 отдельных SVG с manifest.json.
  На этом хосте command -v не нашёл perf, stackcollapse-perf.pl и
  flamegraph.pl, каталог /var/tmp/dpfm/ext4 отсутствует. Утилиты берутся
  из Linux perf и FlameGraph на выделенном стенде. Проверка выгрузки
  сама по себе не доказывает происхождение стеков.
- REQ-PLAN-003, 8 и 10. Историю с M0 подтверждать журналом PR.
  Для текущего merge SHA нужны dedicated и пять переносимых результатов,
  включая все 59 показателей. Запуск на фикстуре историю не подтверждает.
- REQ-ENG-152, 3 и 5. Нужны кандидат с реальным major-обновлением,
  полная серия и три отчёта, обязательные статусы bench и
  dependency-admission и подтверждённая блокировка регрессии с проверкой отката уже применённого изменения. Нет
  свидетельств удалённого запуска и настроек защиты ветки в этом срезе.
- REQ-SEC-020 и REQ-SEC-021, 41 и 43, REQ-VFS-032, 40 и 42,
  REQ-VFS-033, 40 и 41. Общая часть проверяет метаданные. Дополнительные
  пробы относятся к смене владельца, procfs, правам и UUID. Остаются
  проверка всех остальных открытий, границ inotify и mmap Tantivy,
  интервала проверки и замены, включая SQLite, и сквозной запуск одной
  ревизии Rust, CLI и приложения. В scripts/test-path-boundaries.py
  для meta пока ожидается старое числовое открытие с resolve=0.
  Согласование этой общей трассировки выполняет интегратор.

Команды стендов и проверки публикаций перечислены в [аудите бюджетов](fast29-budgets.md)
и [аудите метаданных](fast29-meta.md). Для смены владельца нужны также
KVM и зависимости scripts/ownership_acceptance.py. Выполнять на общей
ревизии. Для внешних условий нужны ссылки на журналы с SHA и попыткой
в observed, отдельно от результатов перечисленных локальных проб.
Обязательные этапы общего контракта сохраняются. Поле probes у открытых
условий задаёт проект привязки и не активирует этап до подтверждения PASS.

## Матрицы и записи реестра

```python
import json
from pathlib import Path
import sys

sys.path.insert(0, "scripts")
import acceptance_contract as contract
import agent_work

root = Path("docs/implementation")
rows = {r["id"]: r for r in json.loads((root / "requirements.json").read_text())["requirements"]}
ci = ["script:ci-reports"]
archive = ["script:archive-budgets", *ci]
local = "rust:hics-fm-backend-local:"
proc = local + "namespace::tests::proc_directory_belongs_to_the_worker_and_rejects_stale_ownership"
meta = ["script:descriptor-trace"] + ["rust:hics-fm-meta:" + name for name in (
    "file::tests::metadata_rejects_redirects_and_keeps_original_inode",
    "file::tests::xattr_names_stay_on_held_file_and_directory",
    "file::tests::proc_descriptor_is_not_a_metadata_path",
    "own::tests::inspected_edit_rejects_redirect_to_same_inode",
    "own::tests::replacement_during_admission_does_not_receive_a_tag",
    "own::tests::palette_refuses_redirected_ancestor_and_leaf",
    "cache::tests::redirected_parent_cannot_create_metadata_cache",
    "cache::tests::reject_replaced_index_and_redirected_sidecars",
)]
bindings = {
    "ARCV-076": {1: archive, 3: archive},
    "PERF-006": {2: ["script:chapter-profiles"]},
    "PLAN-003": {8: ci + ["script:view-actions", "script:view-budgets"], 10: ci},
    "ENG-152": {3: ci, 5: ci},
    "SEC-020": {41: meta, 43: ["script:ownership-kvm-file", "script:ownership-kvm-policy",
                              local + "capabilities::tests::read_error_categories_are_not_collapsed_to_absence"]},
    "SEC-021": {41: meta, 43: [proc, local + "namespace::tests::watch_path_rejects_regular_targets_and_substituted_entries"]},
    "VFS-032": {40: meta, 42: [proc, local + "permission_edit::tests::replacement_before_open_keeps_both_modes"]},
    "VFS-033": {40: meta, 41: [local + "volume::tests::volume_probe_rejects_redirect_before_scratch_creation",
                              "rust:hics-fm-vfs:mounts::volume::tests::device_alias_uses_path_handle"]},
}
routes = {
    "ARCV-076": ["scripts/check-archive-budgets.py"],
    "PERF-006": ["scripts/chapter_profiles.py", "scripts/chapter_ci.py"],
    "PLAN-003": ["scripts/supply_bench_pr.py", "scripts/chapter_ci.py"],
    "ENG-152": ["scripts/major_gate.py", "scripts/major-budgets.sh"],
}
outcomes = {
    "ARCV-076": ("ZIP 10k на эталоне укладывается в пороги открытия и листинга",
                 "13 из 13, совпадают попытка, digest, JSON и JUnit, превышение блокирует CI"),
    "PERF-006": ("59 SVG из 34 повторов и манифест проходят проверку исходного отчёта на HEAD",),
    "PLAN-003": ("Все PR начиная с M0 содержат проверяемые измерения главы 19",
                 "На merge SHA согласованы dedicated и пять переносимых результатов"),
    "ENG-152": ("Полный набор тестов и бюджетов для каждого major, нарушение приводит к откату",
                "Три отчёта связаны с кандидатом, обязательные статусы не пропускают регрессию"),
    "SEC-020": ("После входа все операции используют удерживаемые dirfd без сборки абсолютного пути",
                "security.capability читается на проверенном fd, ошибка чтения отличима от отсутствия"),
    "SEC-021": ("Проверены BENEATH и NO_MAGICLINKS, запрет ссылок в строгих маршрутах",
                "Таблица fd открывается от procfs для текущего потока, подмена отвергается"),
    "VFS-032": ("Внутри тома операции остаются на удерживаемых дескрипторах",
                "Замена записи не меняет чужие права, procfs помощника разрешён от dirfd"),
    "VFS-033": ("Проверены флаги openat2 на всех открытиях, не более трёх повторов EAGAIN",
                "Проверены те же флаги и лимит повторов для volume probe и UUID"),
}
draft = {}
for suffix, mapping in bindings.items():
    key = "REQ-" + suffix
    row = rows[key]
    path = root / "audits/criteria" / (key + ".json")
    matrix = json.loads(path.read_text())
    criteria = matrix["criteria"]
    pending = {i for i, item in enumerate(criteria, 1) if item["verdict"] != "PASS"}
    if row["status"] != "partial" or pending != mapping.keys():
        raise ValueError(f"{key} изменился, нужна повторная сверка")
    sources = routes.get(suffix, ["crates/hics-fm-meta/src/" + f + ".rs" for f in ("file", "own", "cache")])
    audit = "fast29-budgets.md" if suffix in routes else "fast29-meta.md"
    evidence = [str(path), "docs/implementation/audits/" + audit,
                "docs/implementation/audits/fast29-budgets-admission.md"]
    for field, files in (("implementation_evidence", sources), ("verification_evidence", evidence)):
        for name in files:
            if not Path(name).is_file():
                raise FileNotFoundError(name)
            if name not in row[field]:
                row[field].append(name)
    for (i, probes), expected in zip(mapping.items(), outcomes[suffix], strict=True):
        item = criteria[i - 1]
        item["probes"] = list(dict.fromkeys(item.get("probes", []) + probes))
        if not all(contract.PROBE.fullmatch(p) for p in item["probes"]):
            raise ValueError(key)
        item["check"] = " + ".join(item["probes"])
        item["route"] = evidence[-1] + " — " + key + ", " + str(i)
        item["expected"] = expected
    anchor = Path(row["source"]).read_text().splitlines()[row["line"] - 1].strip()
    agent_work.validate(key, row, matrix, anchor)
    draft[key] = dict(matrix=matrix, requirement=row)
print(json.dumps(draft, ensure_ascii=False, indent=2))
```

## Локальная проверка

`python3 -B scripts/test-chapter-flames.py` прошёл 8 тестов на фикстурах.
Новая проверка отвергает пустой ответ, повтор имени, подмену маршрута
и отсутствие исходной серии до обработки стека. Она допускает отличия
времени при профилировании. Реальные измерения здесь не выполнялись.
На фикстуре пройдены все 34 группы строк. Команда генерации выше
прошла agent_work.validate для восьми проектов с 189 условиями.
