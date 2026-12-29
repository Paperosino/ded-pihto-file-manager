# REQ-ENG-065 · Остановка Edit::Add в ZIP и TAR

База e3904a9cee4640cf74d7a82cc04927c98f4288bd. Условие «Остановка добавления в ZIP и TAR» из startup-191136dc95378683283f9782a8eaf5d522c67041.json связано с REQ-ARCV-043, REQ-ARCV-049 и REQ-ARCV-050. В Qt add_selected после сверки идентичности вызывает edit::apply с Edit::Add. Пробы начинаются на этой границе и используют настоящие файлы во временном каталоге.

1. Отозванный токен должен дать VfsError::Cancelled даже при отсутствующем архиве. С существующим архивом проверяется тот же отказ.
2. Во время записи Checked после успешного write наблюдает размер файла по дескриптору. Одноразовый наблюдатель cfg(test) изолирован в потоке теста. Он отзывает токен при достижении 64 КиБ, когда старый короткий TAR и заголовки уже пройдены. В ZIP добавляемый материал записывается первым через compact::fresh. Вход размером 1 МиБ с детерминированными байтами заставляет сбросить буфер ZIP до конца записи. Требуется вложенная причина VfsError::Cancelled на границе ввода-вывода. Таймеров и подмены ошибок нет.
3. Для позднего отзыва используется штатный guarded с обоими вызовами protection. На втором вызове после sync_all проверяется полное содержимое .part через zip::ZipArchive либо tar::Archive, затем отзывается токен до rename.
4. После каждого отказа проверяются неизменность inode и байтов оригинала, отсутствие .part по symlink_metadata с NotFound. Повтор с новым токеном должен опубликовать ровно два элемента с исходными байтами.

## Команды интегратору

Из hics-files под qa.lock с обычными лимитами и TMPDIR на диске выполнить на одной интеграционной ревизии. Для каждого точного имени требуется один выполненный тест с результатом ok.

```bash
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
cargo test --locked --offline -j1 -p hics-fm-backend-archive --lib edit::add_cancel::zip_add_cancel_preserves_original_and_retries -- --exact --nocapture
cargo test --locked --offline -j1 -p hics-fm-backend-archive --lib edit::add_cancel::tar_add_cancel_preserves_original_and_retries -- --exact --nocapture
```

## Границы

Локально прошли rustfmt --edition 2024 --config skip_children=true --check crates/hics-fm-backend-archive/src/edit{.rs,/add_cancel.rs}, git diff --cached --check и проверка REQ-TEST-006 с нулём пропущенных сообщений.

```bash
python3 -B -c 'import sys,runpy;sys.path.insert(0,"scripts");g=runpy.run_path("scripts/check-test-suite.py");print(*g["check_assertion_messages"](),sep="\n")'
```

Cargo test и GUI здесь не запускались. Пробы не покрывают доставку клавиатурного события Qt. Статусы и центральная схема не изменялись.
