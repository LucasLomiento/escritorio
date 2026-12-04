#!/bin/sh
# Encerra o que o ferramentas/demo/rodar.sh abriu, só pelo PID: o app (passado aqui), os `sleep` de target/demo/pids e
# os guardiões e terminais com XDG_RUNTIME_DIR do mundo de demonstração.
#   ferramentas/demo/parar.sh <pid do app>   (DEMO_PASTA=outra para o mundo de outra pasta)
RAIZ="$(cd "$(dirname "$0")/../.." && pwd)"
PASTA="${DEMO_PASTA:-demo}"
DEMO="$RAIZ/target/$PASTA"
alvos="${1:-}"
[ -f "$DEMO/pids" ] && alvos="$alvos $(cat "$DEMO/pids")"
for d in /proc/[0-9]*; do
  { tr "\0" "\n" < "$d/environ"; } 2>/dev/null | grep -qx "XDG_RUNTIME_DIR=/mnt/repo/target/$PASTA/run" && alvos="$alvos ${d#/proc/}"
done
for p in $alvos; do kill "$p" 2>/dev/null; done
sleep 1
for p in $alvos; do [ -d "/proc/$p" ] && kill -9 "$p" 2>/dev/null; done
rm -f "$DEMO/pids"
echo "encerrados: $alvos"
