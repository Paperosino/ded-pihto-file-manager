#!/usr/bin/env bash
# Run after building the release application in an isolated Cargo target.
set -euo pipefail
d=$(mktemp -d "${TMPDIR:?}/cache-memory.XXXXXXXX")
trap 'rm -rf "$d"' EXIT
deps=${CARGO_TARGET_DIR:?}/release/deps
args=()
for lib in hics_fm_core hics_fm_vfs; do
    files=("$deps"/lib"$lib"-*.rlib)
    [[ ${#files[@]} == 1 ]]
    args+=(--extern "$lib=${files[0]}")
done
file=crates/hics-fm-vfs/src/view_cache.rs
git show "389fa273:hics-files/$file" > "$d/base"
for version in base current; do
    src=$file
    if [[ $version == base ]]; then src=$d/base; fi
    # Keep Cache::put and Cache::get intact, without the global metrics recorder.
    sed '/^\/\/\/ Store only/,$d' "$src" > "$d/$version.rs"
    cat >> "$d/$version.rs" <<'RS'
pub fn main() {
    use hics_fm_core::{EntryId, EntryName};
    let mut cache = Cache::default();
    let long = std::env::args().nth(1).unwrap() == "long";
    let count = if long { 8192 } else { 1024 };
    let limit = POLICY.limit;
    let baseline = allocated().unwrap();
    let mut peak = (0,0);
    for i in 0..if long {1} else {32} {
        let uri = Uri::parse(&format!("file:///probe/{i}")).unwrap();
        let rows: Vec<_> = (0..count).map(|j| {
            let inode = i*count+j+1;
            let name = if long { format!("{j:0128}") } else { j.to_string() };
            let mut row = DirEntry::new(EntryId(inode), EntryName::new(name.into_bytes()).unwrap(),
                                        EntryKind::File);
            row.local_identity = Some(LocalIdentity {
                device_major: 1, device_minor: 2, inode, mount_id: None, birth: None,
            });
            row.size = Some(inode);
            row
        }).collect();
        cache.put(0, &uri, "name", &rows, limit);
        drop(rows);
        let (preview,hits,attempts) = cache.get(&uri, "name", Instant::now(), false, false).unwrap();
        assert_eq!((preview.len(),hits,attempts),(count as usize,count as usize,count as usize));
        assert!(preview.iter().all(|row| row.size == Some(row.id.0)));
        drop(preview);
        peak = peak.max((allocated().unwrap()-baseline, cache.attributes.len()));
    }
    println!("peak_bytes={} peak_rows={} final_rows={}", peak.0, peak.1, cache.attributes.len());
}
RS
    sed -i 's/^use crate::{/use crate::{allocated,/' "$d/$version.rs"
done
{
    echo 'use hics_fm_vfs::{DirEntry,EntryKind,LocalIdentity,FilesystemSpace};'
    echo 'use std::io; use std::ffi as libc; mod base; mod current; fn main(){ if std::env::args().nth(2).unwrap()=="base" {base::main()} else {current::main()} }'
    sed -n '/^#\[link(name = "jemalloc")\]/,$p' crates/hics-fm-backend-local/src/sys/stat_batch/budget.rs
} > "$d/main.rs"
rustc --edition 2024 -C lto=thin -C codegen-units=1 -C opt-level=1 -A dead_code -L dependency="$deps" "${args[@]}" "$d/main.rs" -o "$d/probe"
for version in base current; do
    for mode in short long; do
        printf '%s %s ' "$version" "$mode"
        env -i PATH=/usr/bin:/bin TMPDIR="$TMPDIR" LD_PRELOAD=libjemalloc.so.2 MALLOC_CONF=tcache:false "$d/probe" "$mode" "$version"
    done
done
