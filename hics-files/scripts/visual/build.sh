#!/usr/bin/env bash
set -euo pipefail
out=$(realpath "$1")
cd "$(dirname "$0")"
mkdir -p "$out/generic"
"$(qmake6 -query QT_INSTALL_LIBEXECS)/moc" $(pkg-config --cflags-only-I Qt6Quick) observer.cpp -o "$out/observer.moc"
c++ -std=c++20 -shared -fPIC -Wall -Wextra -Werror -I"$out" observer.cpp $(pkg-config --cflags --libs Qt6Quick) -o "$out/generic/libhicsvisual.so"
cat > "$out/app" <<'WRAPPER'
#!/usr/bin/env bash
set -eu
export QT_PLUGIN_PATH="$(dirname "$0")" QT_QPA_GENERIC_PLUGINS=hicsvisual
exec "$HICS_VISUAL_APP" "$@"
WRAPPER
chmod +x "$out/app"
