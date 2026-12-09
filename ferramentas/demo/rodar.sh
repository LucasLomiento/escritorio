#!/bin/sh
# Abre o Escritório no mundo de demonstração (as fotos do README), num display X (um Xvfb), com a casa falsa em
# /home/ana: um namespace de montagem só deste processo esconde o /home de verdade, então nenhum caminho seu aparece.
# (root só no namespace de fora, para montar; o app roda como usuário comum num namespace de dentro.)
#
#   ferramentas/demo/rodar.sh :143 [binário]
#   TEMA_ZED=~/.config/zed/themes/x.json ferramentas/demo/rodar.sh :143   (um tema do Zed para as cores)
#   ROTEIRO= PEDIDO=pergunta ferramentas/demo/rodar.sh :143   (o Claude falso sem a conversa pronta, com um pedido)
#   AVISOS_FALSOS=1 ...   (pw-play e notify-send falsos: os avisos vão para target/demo/avisos.log, sem som nem notificação)
#   DEMO_LANG=pt_BR.UTF-8 ...   (o idioma da interface; sem ele, C.UTF-8, que dá o inglês)
#   WAYLAND_DEMO=/run/user/1000/wayland-1 ...   (abre na tela de verdade, pelo Wayland, em vez do display X; os dados
#                                    continuam os do mundo falso, sem rede)
#   DBUS_DEMO=unix:path=/mnt/repo/target/... ...   (o D-Bus da sessão do app: um barramento de teste, para o ícone da
#                                    bandeja com a barra falsa de ferramentas/bandeja-falsa.py)
#   CLAUDE_REAL=1 PEDIDO=plano ...   (o Claude Code de verdade, com a API falsa de ferramentas/api-falsa.mjs e a conversa
#                                    de ferramentas/demo/roteiro-api.mjs; antes, copie o binário para
#                                    target/teste/claude-real/claude)
#
# Tudo roda num namespace de rede só com o loopback: nada sai do computador.
#
# O mundo é recriado em target/demo (DEMO_PASTA=outra muda a pasta, para dois mundos ao mesmo tempo). No fim, encerre
# com ferramentas/demo/parar.sh <pid> (pelo PID: o app, os `sleep` e a API de <pasta>/pids e os guardiões dos
# terminais, os processos com XDG_RUNTIME_DIR=/mnt/repo/target/<pasta>/run).
set -eu
RAIZ="$(cd "$(dirname "$0")/../.." && pwd)"
PASTA="${DEMO_PASTA:-demo}"
DEMO="$RAIZ/target/$PASTA"
TELA="${1:?uso: rodar.sh <display> [binário]}"
BIN="${2:-target/debug/escritorio-rs}"
[ -e "$DEMO/pids" ] && { echo "encerre os processos de $DEMO/pids e apague o arquivo antes" >&2; exit 1; }
rm -rf "$DEMO"
mkdir -p "$DEMO/casa"
[ -n "${TEMA_ZED:-}" ] && cp "$TEMA_ZED" "$DEMO/tema-zed.json"
exec unshare --user --map-root-user --mount --net --propagation private sh -eu -c '
  mount -t tmpfs none /mnt
  mkdir /mnt/repo
  mount --bind "$1" /mnt/repo
  mount -t tmpfs none /home
  mkdir /home/ana
  mount --bind /mnt/repo/target/$4/casa /home/ana
  cd /mnt/repo
  ip link set lo up
  python3 ferramentas/demo/montar.py /mnt/repo/target/$4 /home/ana > target/$4/ambiente
  . target/$4/ambiente
  CLAUDE_BIN=/mnt/repo/ferramentas/claude-tui-falso.mjs
  if [ -n "${CLAUDE_REAL:-}" ]; then
    node ferramentas/api-falsa.mjs 4800 /mnt/repo/ferramentas/demo/roteiro-api.mjs > target/$4/api-falsa.log 2>&1 &
    echo $! >> target/$4/pids
    CLAUDE_BIN=/mnt/repo/ferramentas/demo/claude-real.sh
  fi
  cd /home/ana
  CAMINHO=/usr/local/bin:/usr/bin:/bin
  [ -n "${AVISOS_FALSOS:-}" ] && CAMINHO="/mnt/repo/ferramentas/demo/falsos:$CAMINHO"
  exec unshare --user --map-user=1000 --map-group=1000 env -i PATH="$CAMINHO" LANG="${DEMO_LANG:-C.UTF-8}" DISPLAY="$2" ${WAYLAND_DEMO:+WAYLAND_DISPLAY=$WAYLAND_DEMO} HOME="$HOME" USER=ana LOGNAME=ana \
    XDG_DATA_HOME="$XDG_DATA_HOME" XDG_CONFIG_HOME="$XDG_CONFIG_HOME" XDG_RUNTIME_DIR="$XDG_RUNTIME_DIR" \
    ESCRITORIO_CLAUDE_DIRS="$ESCRITORIO_CLAUDE_DIRS" ESCRITORIO_ACCOUNTS="$ESCRITORIO_ACCOUNTS" ESCRITORIO_RS_PORTA="$ESCRITORIO_RS_PORTA" \
    ESCRITORIO_CLAUDE_BIN="$CLAUDE_BIN" CLAUDE_FALSO_ROTEIRO="${ROTEIRO-/mnt/repo/ferramentas/demo/roteiro-pix.mjs}" API_FALSA_PORTA=4800 \
    ESCRITORIO_RS_PROMPT="${PEDIDO:-}" ${DBUS_DEMO:+DBUS_SESSION_BUS_ADDRESS=$DBUS_DEMO} \
    CLAUDE_FALSO_SESSAO=3d0f5b8e-2c41-4e6a-9b7d-5a1e0c9f4b21 \
    ESCRITORIO_RS_NOVA=/home/ana/projetos/loja-virtual \
    "/mnt/repo/$3"
' sh "$RAIZ" "$TELA" "$BIN" "$PASTA"
