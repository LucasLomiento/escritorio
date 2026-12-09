#!/bin/sh
# Monta o pacote de lançamento: compila num Ubuntu 22.04 (glibc 2.35, via Docker) e gera
#   target/pacote/escritorio-rs-x86_64-linux.tar.gz (+ .sha256)
# com o binário, os scripts, os plugins, o ícone, as licenças e o instalador.
#
#   ferramentas/empacotar.sh              compila no Docker e empacota
#   ferramentas/empacotar.sh <binário>    só empacota um binário já compilado
set -eu
RAIZ="$(cd "$(dirname "$0")/.." && pwd)"
SAIDA="$RAIZ/target/pacote"
VERSAO="$(sed -n 's/^version = "\(.*\)"/\1/p' "$RAIZ/Cargo.toml" | head -1)"
RUST="$(rustc --version 2>/dev/null | awk '{print $2}')"

if [ $# -ge 1 ]; then
  BIN="$1"
else
  docker build -q -t escritorio-rs-pacote --build-arg RUST="${RUST:-stable}" "$RAIZ/ferramentas/pacote" >/dev/null
  mkdir -p "$RAIZ/target/docker/target" "$RAIZ/target/docker/cargo"
  # o código entra só para leitura; o que a compilação gera fica em target/docker
  docker run --rm --cpu-shares=256 --user "$(id -u):$(id -g)" \
    -v "$RAIZ:/src:ro" -v "$RAIZ/target/docker/target:/alvo" -v "$RAIZ/target/docker/cargo:/cargo" \
    -e CARGO_HOME=/cargo -e CARGO_TARGET_DIR=/alvo -w /src \
    escritorio-rs-pacote nice -n 19 cargo build --release --locked -p escritorio -p ponte-ias
  BIN="$RAIZ/target/docker/target/release/escritorio-rs"
fi

rm -rf "$SAIDA/escritorio-rs"
P="$SAIDA/escritorio-rs"
mkdir -p "$P/bin" "$P/libexec" "$P/share"
cp "$BIN" "$P/libexec/escritorio-rs"
strip "$P/libexec/escritorio-rs" 2>/dev/null || true
# o servidor MCP das outras IAs (crates/ponte-ias), ao lado do programa
cp "$(dirname "$BIN")/escritorio-ias" "$P/libexec/escritorio-ias"
strip "$P/libexec/escritorio-ias" 2>/dev/null || true
cp "$RAIZ/bin/escritorio-rs" "$RAIZ/bin/abrir-escritorio" "$P/bin/"
cp "$RAIZ/crates/app/assets/brand/homeplate-512.png" "$P/share/escritorio-rs.png"
cp -r "$RAIZ/plugins" "$P/plugins"
rm -rf "$P/plugins/"*/.claude-plugin/types "$P/plugins/"*/tsconfig.json
cp "$RAIZ/instalar.sh" "$RAIZ/LICENSE" "$RAIZ/NOTICE.md" "$RAIZ/README.md" "$P/"
echo "$VERSAO" > "$P/VERSION"
chmod 755 "$P/bin/"* "$P/libexec/escritorio-rs" "$P/libexec/escritorio-ias" "$P/instalar.sh"

GLIBC="$(objdump -T "$P/libexec/escritorio-rs" | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1)"
echo "glibc mínima: $GLIBC"
cd "$SAIDA"
tar -czf escritorio-rs-x86_64-linux.tar.gz escritorio-rs
sha256sum escritorio-rs-x86_64-linux.tar.gz > escritorio-rs-x86_64-linux.tar.gz.sha256
ls -la "$SAIDA"
