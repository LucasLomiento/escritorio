#!/bin/sh
# Instalador do Office (Linux x86_64). Instala só para o seu usuário, sem sudo:
#   programa em ~/.local/lib/escritorio-rs, comando em ~/.local/bin/escritorio-rs, atalho no menu de aplicativos.
#
#   curl -fsSL https://raw.githubusercontent.com/LucasLomiento/escritorio/main/instalar.sh | sh
#
# Opções:
#   --compilar        compila do código (precisa do Rust; use dentro de um clone do repositório)
#   --pacote <tar.gz> instala de um pacote já baixado
#   --plugins         instala também os plugins do Claude Code sem perguntar
#   --sem-plugins     não pergunta pelos plugins
#   --remover         desinstala (os seus dados ficam em ~/.local/share/escritorio-rs)
set -eu

REPO="LucasLomiento/escritorio"
ARQUIVO="escritorio-rs-x86_64-linux.tar.gz"
URL="https://github.com/$REPO/releases/latest/download/$ARQUIVO"
GLIBC_MINIMA="2.35"

DADOS="${XDG_DATA_HOME:-$HOME/.local/share}"
DESTINO="$HOME/.local/lib/escritorio-rs"
BINARIOS="$HOME/.local/bin"
ATALHO="$DADOS/applications/escritorio-rs.desktop"
ICONE="$DADOS/icons/hicolor/512x512/apps/escritorio-rs.png"

if [ -t 1 ]; then N="$(printf '\033[1m')"; V="$(printf '\033[32m')"; A="$(printf '\033[33m')"; R="$(printf '\033[0m')"; else N= V= A= R=; fi
info() { printf '%s\n' "$*"; }
ok() { printf '%s✓%s %s\n' "$V" "$R" "$*"; }
aviso() { printf '%s!%s %s\n' "$A" "$R" "$*"; }
erro() { printf '%s✗%s %s\n' "$A" "$R" "$*" >&2; exit 1; }
tem() { command -v "$1" >/dev/null 2>&1; }

# pergunta s/n; com o script vindo pelo pipe (curl | sh), lê do terminal
perguntar() {
  [ -r /dev/tty ] || return 1
  printf '%s [s/N] ' "$1" >/dev/tty
  read -r resp </dev/tty || return 1
  case "$resp" in s|S|sim|Sim|y|Y|yes) return 0 ;; *) return 1 ;; esac
}

COMPILAR=0; PACOTE=""; PLUGINS=perguntar; REMOVER=0; ATALHOS=0
while [ $# -gt 0 ]; do
  case "$1" in
    --compilar) COMPILAR=1 ;;
    --pacote) shift; PACOTE="${1:-}"; [ -n "$PACOTE" ] || erro "--pacote precisa do caminho do .tar.gz" ;;
    --plugins) PLUGINS=sim ;;
    --sem-plugins) PLUGINS=nao ;;
    --remover) REMOVER=1 ;;
    --atalhos) ATALHOS=1; PLUGINS=nao ;;
    -h|--help) sed -n '2,14p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) erro "opção desconhecida: $1 (veja --help)" ;;
  esac
  shift
done

# --- desinstalar ---------------------------------------------------------------------------------------------------
if [ "$REMOVER" = 1 ]; then
  [ -L "$BINARIOS/escritorio-rs" ] && case "$(readlink "$BINARIOS/escritorio-rs")" in "$DESTINO"/*) rm -f "$BINARIOS/escritorio-rs" ;; esac
  rm -rf "$DESTINO"
  rm -f "$ATALHO" "$ICONE"
  tem update-desktop-database && update-desktop-database "$DADOS/applications" >/dev/null 2>&1 || true
  ok "Office removido."
  info "Os seus dados continuam em $DADOS/escritorio-rs (apague a pasta se não quiser mais)."
  # os plugins eram lidos da pasta que acabou de sair: tira os dois e o catálogo (da conta ${CLAUDE_CONFIG_DIR:-~/.claude})
  if tem claude && claude plugin list 2>/dev/null | grep -q "@escritorio-rs"; then
    for p in escritorio escritorio-mensagens; do claude plugin uninstall "$p@escritorio-rs" >/dev/null 2>&1 || true; done
    claude plugin marketplace remove escritorio-rs >/dev/null 2>&1 || true
    ok "plugins do Claude Code removidos"
  fi
  exit 0
fi

# --- conferir a máquina --------------------------------------------------------------------------------------------
[ "$(uname -s)" = Linux ] || erro "o Office roda só no Linux."
ARQ="$(uname -m)"
if [ "$COMPILAR" = 0 ] && [ "$ARQ" != x86_64 ]; then
  erro "o pacote pronto é só para x86_64 (aqui é $ARQ). Compile do código: git clone https://github.com/$REPO && cd escritorio && ./instalar.sh --compilar"
fi
if [ "$COMPILAR" = 0 ]; then
  GLIBC="$(getconf GNU_LIBC_VERSION 2>/dev/null | awk '{print $2}')"
  if [ -z "$GLIBC" ]; then
    erro "não achei a glibc (musl? Alpine?). Compile do código: ./instalar.sh --compilar"
  fi
  if [ "$(printf '%s\n%s\n' "$GLIBC_MINIMA" "$GLIBC" | sort -V | head -1)" != "$GLIBC_MINIMA" ]; then
    erro "a glibc daqui ($GLIBC) é mais velha que a $GLIBC_MINIMA do pacote. Compile do código: ./instalar.sh --compilar"
  fi
fi

# --- pegar o programa ----------------------------------------------------------------------------------------------
AQUI="$(cd "$(dirname "$0")" 2>/dev/null && pwd || true)"
TEMP="$(mktemp -d "${TMPDIR:-/tmp}/escritorio-rs.XXXXXX")"
trap 'rm -rf "$TEMP"' EXIT INT TERM

if [ "$ATALHOS" = 1 ]; then
  # A atualização dentro do Office já trocou a pasta inteira. Só registra os atalhos.
  [ -x "$DESTINO/libexec/escritorio-rs" ] || erro "não achei o Office instalado"
  [ ! -e "$BINARIOS/escritorio-rs" ] || [ -L "$BINARIOS/escritorio-rs" ] || erro "já existe um arquivo no lugar do atalho"
  ORIGEM="$DESTINO"
elif [ "$COMPILAR" = 1 ]; then
  [ -f "$AQUI/Cargo.toml" ] && [ -d "$AQUI/crates/app" ] || erro "--compilar roda de dentro do repositório (git clone https://github.com/$REPO)."
  tem cargo || erro "precisa do Rust (cargo): https://rustup.rs"
  info "Compilando (alguns minutos na primeira vez)…"
  (cd "$AQUI" && cargo build --release -p escritorio -p ponte-ias)
  ORIGEM="$TEMP/escritorio-rs"
  mkdir -p "$ORIGEM/bin" "$ORIGEM/libexec" "$ORIGEM/share"
  cp "$AQUI/target/release/escritorio-rs" "$AQUI/target/release/escritorio-ias" "$ORIGEM/libexec/"
  cp "$AQUI/bin/escritorio-rs" "$AQUI/bin/abrir-escritorio" "$ORIGEM/bin/"
  cp "$AQUI/crates/app/assets/brand/icon-512.png" "$ORIGEM/share/escritorio-rs.png"
  cp -r "$AQUI/plugins" "$ORIGEM/plugins"
  cp "$AQUI/LICENSE" "$AQUI/NOTICE.md" "$AQUI/README.md" "$AQUI/instalar.sh" "$ORIGEM/"
  sed -n 's/^version = "\(.*\)"/\1/p' "$AQUI/Cargo.toml" | head -1 > "$ORIGEM/VERSION"
elif [ -x "$AQUI/libexec/escritorio-rs" ] && [ -z "$PACOTE" ]; then
  # rodando de dentro de um pacote já aberto
  ORIGEM="$AQUI"
else
  if [ -z "$PACOTE" ]; then
    PACOTE="$TEMP/$ARQUIVO"
    info "Baixando o Office…"
    if tem curl; then
      curl -fL --progress-bar -o "$PACOTE" "$URL" || erro "não consegui baixar $URL"
      curl -fsSL -o "$PACOTE.sha256" "$URL.sha256" 2>/dev/null || true
    elif tem wget; then
      wget -q --show-progress -O "$PACOTE" "$URL" || erro "não consegui baixar $URL"
      wget -q -O "$PACOTE.sha256" "$URL.sha256" 2>/dev/null || true
    else
      erro "precisa do curl ou do wget para baixar."
    fi
    if [ -s "$PACOTE.sha256" ] && tem sha256sum; then
      ESPERADO="$(awk '{print $1}' "$PACOTE.sha256")"
      [ "$(sha256sum "$PACOTE" | awk '{print $1}')" = "$ESPERADO" ] || erro "o arquivo baixado não confere com o sha256 publicado."
      ok "Download conferido (sha256)."
    fi
  fi
  [ -f "$PACOTE" ] || erro "não achei o pacote $PACOTE"
  tar -xzf "$PACOTE" -C "$TEMP" || erro "o pacote está corrompido"
  ORIGEM="$TEMP/escritorio-rs"
  [ -x "$ORIGEM/libexec/escritorio-rs" ] || erro "o pacote não tem o programa"
fi

# --- instalar ------------------------------------------------------------------------------------------------------
if [ "$ORIGEM" != "$DESTINO" ]; then
  rm -rf "$DESTINO.novo"
  mkdir -p "$(dirname "$DESTINO")"
  cp -r "$ORIGEM" "$DESTINO.novo"
  rm -rf "$DESTINO"
  mv "$DESTINO.novo" "$DESTINO"
fi
chmod 755 "$DESTINO/bin/escritorio-rs" "$DESTINO/bin/abrir-escritorio" "$DESTINO/libexec/escritorio-rs"
# o servidor das outras IAs (um pacote antigo não tem)
[ -f "$DESTINO/libexec/escritorio-ias" ] && chmod 755 "$DESTINO/libexec/escritorio-ias"
mkdir -p "$BINARIOS" "$(dirname "$ATALHO")" "$(dirname "$ICONE")"
ln -sfnT "$DESTINO/bin/escritorio-rs" "$BINARIOS/escritorio-rs"
cp "$DESTINO/share/escritorio-rs.png" "$ICONE"
cat > "$ATALHO" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Office
GenericName=A sala dos agentes do Claude Code
Comment=Os agentes do Claude Code num escritório em pixel art, com IDE e terminal
Exec="$DESTINO/bin/abrir-escritorio"
Icon=escritorio-rs
Terminal=false
Categories=Development;IDE;
Keywords=claude;agentes;terminal;ide;
StartupWMClass=escritorio-rs
DESKTOP
tem update-desktop-database && update-desktop-database "$DADOS/applications" >/dev/null 2>&1 || true
tem gtk-update-icon-cache && gtk-update-icon-cache -q "$DADOS/icons/hicolor" >/dev/null 2>&1 || true
ok "Office $(cat "$DESTINO/VERSION" 2>/dev/null) instalado em $DESTINO"

[ "$ATALHOS" = 0 ] || exit 0

# --- o que falta na máquina ----------------------------------------------------------------------------------------
FALTA=$(ldd "$DESTINO/libexec/escritorio-rs" 2>/dev/null | awk '/not found/ {print $1}' | tr '\n' ' ')
[ -z "$FALTA" ] || aviso "faltam bibliotecas: $FALTA(instale libxkbcommon-x11 e libxcb pelo gerenciador de pacotes)"
if ! { ldconfig -p 2>/dev/null | grep -q 'libvulkan\.so\.1'; } && ! ls /usr/lib*/libvulkan.so.1 /usr/lib/*/libvulkan.so.1 >/dev/null 2>&1; then
  aviso "não achei o Vulkan (libvulkan.so.1): o Office desenha pela GPU. Instale o vulkan-loader e o driver da sua placa (mesa-vulkan-drivers / vulkan-radeon / vulkan-intel / nvidia-utils)."
fi
if tem claude; then
  ok "Claude Code: $(claude --version 2>/dev/null | head -1)"
else
  aviso "não achei o Claude Code (comando claude). O Office mostra as sessões dele: veja https://github.com/anthropics/claude-code"
fi
OPCIONAIS=""
tem git || OPCIONAIS="$OPCIONAIS git (cores e histórico na IDE);"
tem xdg-open || OPCIONAIS="$OPCIONAIS xdg-open (abrir links e pastas);"
tem notify-send || OPCIONAIS="$OPCIONAIS notify-send (notificações);"
tem pw-play || tem paplay || OPCIONAIS="$OPCIONAIS pw-play ou paplay (sons);"
tem gio || OPCIONAIS="$OPCIONAIS gio (mandar para a lixeira);"
tem whisper-cli || OPCIONAIS="$OPCIONAIS whisper-cli (ditado por voz, opcional);"
[ -z "$OPCIONAIS" ] || info "Opcionais que não achei:$OPCIONAIS"
case ":$PATH:" in *":$BINARIOS:"*) ;; *) aviso "$BINARIOS não está no PATH: abra pelo menu de aplicativos ou rode $BINARIOS/escritorio-rs" ;; esac

# --- plugins do Claude Code ----------------------------------------------------------------------------------------
instalar_plugins() {
  claude plugin marketplace add "$DESTINO/plugins" >/dev/null 2>&1 || claude plugin marketplace update escritorio-rs >/dev/null 2>&1 || true
  r=0
  for p in escritorio escritorio-mensagens; do
    if claude plugin install "$p@escritorio-rs" >/dev/null 2>&1; then ok "plugin $p instalado"; else aviso "o plugin $p não instalou (claude plugin install $p@escritorio-rs)"; r=1; fi
  done
  return $r
}
if tem claude && [ "$PLUGINS" != nao ]; then
  if claude plugin list 2>/dev/null | grep -q "escritorio@escritorio-rs"; then
    claude plugin marketplace update escritorio-rs >/dev/null 2>&1 || true
    claude plugin update escritorio@escritorio-rs >/dev/null 2>&1 || true
    claude plugin update escritorio-mensagens@escritorio-rs >/dev/null 2>&1 || true
    ok "plugins do Claude Code atualizados"
  elif [ "$PLUGINS" = sim ] || {
    info ""
    info "${N}Plugins do Claude Code (opcionais):${R} o uso do plano (5 h e semana) nos cartões da barra de cima, o aviso"
    info "embaixo do prompt quando outra sessão precisa de você e a caixa \"Mandar mensagem\". Falam só com o Office"
    info "desta máquina (127.0.0.1). Vão para a conta ${CLAUDE_CONFIG_DIR:-~/.claude}."
    perguntar "Instalar os plugins?"
  }; then
    instalar_plugins || true
  fi
fi

info ""
info "${N}Pronto.${R} Abra o Office pelo menu de aplicativos ou com: escritorio-rs"
info "Para atualizar, abra Configurações > Atualizações no Office. Para desinstalar: $DESTINO/instalar.sh --remover"
