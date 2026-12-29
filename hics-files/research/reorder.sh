#!/usr/bin/env bash
# Run from hics-files with TMPDIR on disk. Pass the baseline revision.
set -euo pipefail
dir=$(mktemp -d "${TMPDIR:?}/reorder.XXXXXXXX")
trap 'rm -rf "$dir"' EXIT
file=crates/hics-fm-qt/cpp/folder_model_shim.cpp
git show "${1:?baseline}:hics-files/$file" > "$dir/base"
for version in base current; do
    src=$file
    if [[ $version == base ]]; then src=$dir/base; fi
    sed -n '/^bool FolderModelShim::reorder_rows(/,/^}/p' "$src" |
        sed "s/FolderModelShim::reorder_rows/$version/;s/::rust::Slice/std::span/;/requireGuiThread(this);/d" > "$dir/$version.inc"
done
cat > "$dir/test.cpp" <<'CPP'
#include <QtCore>
#include <span>
#include <cassert>
#include <chrono>
using IDs = std::vector<uint64_t>;
struct Model : QAbstractListModel {
    struct CachedRow { quint64 id; int original; };
    QVector<CachedRow> m_rows;
    int count() const { return m_rows.size(); }
    int rowCount(const QModelIndex& = {}) const override { return count(); }
    QVariant data(const QModelIndex&, int) const override { return {}; }
    #include "base.inc"
    #include "current.inc"
};
using Clock = std::chrono::steady_clock;
double run(const IDs& from, const IDs& to, bool current, bool valid, bool check) {
    Model m;
    for (auto id : from) m.m_rows.append({id,m.count()});
    int signalsSeen = 0;
    QList<QPersistentModelIndex> refs;
    if (check) {
        QObject::connect(&m,&Model::layoutAboutToBeChanged,[&] {
            assert(++signalsSeen == 1);
            for (int i=0;i<m.count();++i) refs.append(m.index(i));
        });
        QObject::connect(&m,&Model::layoutChanged,[&] { assert(++signalsSeen == 2); });
    }
    auto start = Clock::now();
    bool ok = current ? m.current(to) : m.base(to);
    double ms = std::chrono::duration<double,std::milli>(Clock::now()-start).count();
    assert(ok == valid);
    if (check) assert(signalsSeen == (valid && from != to ? 2 : 0));
    const auto& expected = valid ? to : from;
    assert(m.m_rows.size() == qsizetype(expected.size()));
    for (int i=0;i<m.count();++i) {
        auto row = m.m_rows.at(i);
        assert(row.id == expected[i] && from.at(row.original) == row.id);
        if (signalsSeen) assert(refs.at(row.original).row() == i);
    }
    return ms;
}
int main() {
    IDs ids;
    for (int n=0;n<=7;++n) {
        auto to = ids;
        do { for (bool v : {false,true}) run(ids,to,v,true,true); }
        while (std::next_permutation(to.begin(),to.end()));
        ids.push_back((1ULL<<40)+17*n);
    }
    for (bool v : {false,true}) {
        run({1,1},{1,1},v,false,true);
        run({1,2},{2,2},v,false,true);
        run({1,2},{1,3},v,false,true);
        run({1,2},{1},v,false,true);
    }
    ids.resize(100000);
    std::iota(ids.begin(),ids.end(),1ULL);
    auto to = ids;
    for (auto mode : {"same","reverse"}) {
        std::vector<double> times[2];
        for (int i=0;i<34;++i) for (int j=0;j<2;++j) {
            int v = (i+j)%2;
            auto ms = run(ids,to,v,true,false);
            if (i>=4) times[v].push_back(ms);
        }
        for (auto& t : times) {
            std::sort(t.begin(),t.end());
            printf("%s %s median %.3f p95 %.3f ms\n",mode,&t==times?"base":"current",
                   (t[14]+t[15])/2,t[28]);
        }
        std::reverse(to.begin(),to.end());
    }
}
CPP
g++ -fPIC -std=c++20 -O2 "$dir/test.cpp" $(pkg-config --cflags --libs Qt6Core) -o "$dir/test"
QT_HASH_SEED=0 "$dir/test"
