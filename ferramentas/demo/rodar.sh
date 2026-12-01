#!/bin/sh
# Abre o Escritório no mundo de demonstração (as fotos do README), num display X (um Xvfb), com a casa falsa em
# /home/ana: um namespace de montagem só deste processo esconde o /home de verdade, então nenhum caminho seu aparece.
# (root só no namespace de fora, para montar; o app roda como usuário comum num namespace de dentro.)
#
#   ferramentas/demo/rodar.sh :143 [binário]
#   TEMA_ZED=~/.config/zed/themes/x.json ferramentas/demo/rodar.sh :143   (um tema do Zed para as cores)
#   ROTEIRO= PEDIDO=pergunta ferramentas/demo/rodar.sh :143   (o Claude falso sem a conversa pronta, com um pedido)
#   AVISOS_FALSOS=1 ...   (pw-play e notify-send falsos: os avisos vão para target/demo/avisos.log, sem som nem notificação)
#
# O mundo é recriado em target/demo. No fim, encerre pelo PID: o do app (o deste script), os `sleep` de
# target/demo/pids e os guardiões dos terminais (processos com XDG_RUNTIME_DIR=/mnt/repo/target/demo/run).
set -eu
RAIZ="$(cd "$(dirname "$0")/../.." && pwd)"
DEMO="$RAIZ/target/demo"
TELA="${1:?uso: rodar.sh <display> [binário]}"
BIN="${2:-target/debug/escritorio-rs}"
[ -e "$DEMO/pids" ] && { echo "encerre os processos de $DEMO/pids e apague o arquivo antes" >&2; exit 1; }
rm -rf "$DEMO"
mkdir -p "$DEMO/casa"
[ -n "${TEMA_ZED:-}" ] && cp "$TEMA_ZED" "$DEMO/tema-zed.json"
exec unshare --user --map-root-user --mount --propagation private sh -eu -c '
  mount -t tmpfs none /mnt
  mkdir /mnt/repo
  mount --bind "$1" /mnt/repo
  mount -t tmpfs none /home
  mkdir /home/ana
  mount --bind /mnt/repo/target/demo/casa /home/ana
  cd /mnt/repo
  python3 ferramentas/demo/montar.py /mnt/repo/target/demo /home/ana > target/demo/ambiente
  . target/demo/ambiente
  cd /home/ana
  CAMINHO=/usr/local/bin:/usr/bin:/bin
  [ -n "${AVISOS_FALSOS:-}" ] && CAMINHO="/mnt/repo/ferramentas/demo/falsos:$CAMINHO"
  exec unshare --user --map-user=1000 --map-group=1000 env -i PATH="$CAMINHO" LANG=C.UTF-8 DISPLAY="$2" HOME="$HOME" USER=ana LOGNAME=ana \
    XDG_DATA_HOME="$XDG_DATA_HOME" XDG_CONFIG_HOME="$XDG_CONFIG_HOME" XDG_RUNTIME_DIR="$XDG_RUNTIME_DIR" \
    ESCRITORIO_CLAUDE_DIRS="$ESCRITORIO_CLAUDE_DIRS" ESCRITORIO_ACCOUNTS="$ESCRITORIO_ACCOUNTS" ESCRITORIO_RS_PORTA="$ESCRITORIO_RS_PORTA" \
    ESCRITORIO_CLAUDE_BIN=/mnt/repo/ferramentas/claude-tui-falso.mjs CLAUDE_FALSO_ROTEIRO="${ROTEIRO-/mnt/repo/ferramentas/demo/roteiro-pix.mjs}" \
    ESCRITORIO_RS_PROMPT="${PEDIDO:-}" \
    CLAUDE_FALSO_SESSAO=3d0f5b8e-2c41-4e6a-9b7d-5a1e0c9f4b21 \
    ESCRITORIO_RS_NOVA=/home/ana/projetos/loja-virtual \
    "/mnt/repo/$3"
' sh "$RAIZ" "$TELA" "$BIN"
