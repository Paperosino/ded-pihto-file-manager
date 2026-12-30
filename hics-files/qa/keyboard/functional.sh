#!/usr/bin/env bash
# REQ-KBD-131 §8.2. Run from hics-files under the caller's QA lock.
set -euo pipefail
umask 077
if (( $# != 2 )) && [[ $# != 3 || $3 != workflows && $3 != controls ]]; then
    echo "usage: bash qa/keyboard/functional.sh APP OUT [workflows|controls]" >&2
    exit 2
fi
app=$(realpath -e -- "$1")
if [[ ! -f $app || ! -x $app ]]; then
    echo "Not an executable application: $app" >&2
    exit 2
fi
mkdir -- "$2"
out=$(realpath -e -- "$2")

run_suite() {
    local suite=$1 variant=$2 label=$1 rc=0
    shift 2
    local -a options=()
    if [[ -n $variant ]]; then
        label+="-$variant"
        options+=("$variant")
    fi
    local dir="$out/$label" log="$out/$label.log" err="$out/$label.stderr"
    bash "qa/keyboard/$suite.sh" "$app" "$dir" "${options[@]}" 9>&- >"$log" 2>"$err" || rc=$?
    printf '%s\t%d\n' "$label" "$rc" >>"$out/exits.tsv"
    if (( rc != 0 )); then
        echo "Keyboard suite $label exited $rc. See $err and $log" >&2
        exit "$rc"
    fi
    # grep returns 1 only for a readable log without status markers.
    grep -Eq '^(PASS|FAIL|BLOCKED|SKIP(PED)?)([ :]|$)' "$err" || rc=$?
    if (( rc != 1 )) || [[ ! -d $dir || -L $dir ]] ||
       ! printf '%s\n' "$@" | cmp -s - "$log"; then
        echo "Invalid keyboard evidence for $label. See $err and $log" >&2
        exit 1
    fi
}

if [[ ${3:-} == controls ]]; then
    run_suite acl-bits '' "PASS ACL keys "{edit,reopen}" and disk mask"
    run_suite filter-combo '' 'PASS keyboard filter popup cancel plain glob regex fuzzy and reset'
    run_suite search-pages '' 'PASS keyboard pointer filter case glob search pages 1000+1 focus'
    run_suite batch-presets manage 'PASS keyboard batch-presets manage cut paste save delete reload focus and disk'
    run_suite text-actions '' 'PASS keyboard text-actions rename palette unchanged file'
    run_suite tag-cycle '' "PASS keyboard tag-cycle "{create,conflict,rename,remove,reopen}" and disk evidence"
    run_suite tag-cycle local "PASS keyboard tag-cycle local-"{seed,create,conflict,rename,remove,reopen}" and disk evidence"
    run_suite tag-color '' "PASS tag color "{cancel,keyboard,pointer,clear}" and disk evidence"
    run_suite annotation-keys '' "PASS keyboard annotation "{edit,reopen}" and disk evidence"
    run_suite diagnostic '' 'PASS preferences details Tab Backtab'
    run_suite menu-options '' 'PASS menu autoscroll_max_px_s = 800' 'PASS menu drag_open_folder_ms = 900' \
        'PASS menu theme_mode = 2' 'PASS menu ui_scale = 125'
    run_suite panel-actions '' "PASS panel "{consent,properties,permissions,restore,conflict,purge,empty}
    run_suite routes paste-modes "PASS keyboard "{28,29,30}
    run_suite fileview-pairs '' 'PASS fileview-pairs pointer' \
        'PASS hovered b preview properties and portal descriptor z' 'PASS child column properties and return' 'PASS fileview-pairs keys' \
        'RESULT selection file:///work/home/b.txt|file:///work/home/z.txt' \
        'RESULT context file:///work/home/z.txt' 'RESULT preview file:///work/home/z.txt' \
        'RESULT child file:///work/home/a/child.txt'
    echo 'PASS keyboard controls 14 suites'
    exit 0
fi

if [[ ${3:-} == workflows ]]; then
    run_suite view-more '' "PASS view-more "{secondary,glob,branch}
    run_suite group-selection '' 'PASS keyboard groupSelection five original files and one Ctrl+Z'
    run_suite recovery-keys '' 'PASS keyboard journal op_id=01D39ZY06FGSCTVN4T2V9PKHFZ unchanged after Escape'
    run_suite layout-keys '' "PASS keyboard layout "{orthodox,spatial}" and independent evidence"
    echo 'PASS keyboard workflows 4 suites'
    exit 0
fi

run_suite places-extended '' \
    'PASS mixed directories and numeric names' \
    'PASS reversed natural order' \
    'PASS places hide and return to list' \
    'PASS GTK and KDE import twice with duplicates and skips' \
    'PASS empty filter escape and imported label navigation'
run_suite view-restore '' "PASS keyboard view-restore "{configure,restart}" columns mode zoom sort filter and disk evidence"
run_suite ops-extended '' "PASS keyboard ops "{dismiss,cancel-name,second,partial}" and disk evidence"
run_suite storage-auth '' \
    'PASS keyboard FTP anonymous clears credentials' \
    'PASS keyboard FTPS automatic and manual mode' \
    'PASS keyboard SSH agent clears password' \
    'PASS keyboard SSH agent focus Connect' \
    'PASS keyboard storage focus restored'
run_suite search-extended '' "PASS extended "{empty,range,rating,image,content}
run_suite meta-extended restart "PASS keyboard restart "{move,rename,create,trash}" and disk evidence"
run_suite meta-extended conflicts "PASS keyboard conflicts "{replace,merge,replace-folder,replace-all,mixed-replace,mixed-merge}" and disk evidence"
run_suite archive-extended '' \
    "PASS keyboard archive "{zip,tar.zst,7z,rar4,rar5,cancel,confirm,extract,temporary,undo,undo-replaced}" and disk evidence"
run_suite actions-extended '' \
    'PASS extensions cancel before consent and return focus' \
    'PASS extensions responsive during timeout' \
    'PASS extensions typed argv after timeout and return to files' \
    'PASS actions trace exact argv and reaped timeout before recovery'
run_suite remap-extended '' 'PASS keyboard conflict transfer, retained alias, reset and restart'
echo 'PASS keyboard functional 9 suites'
