#!/bin/sh
# O Claude Code de verdade sem rede nenhuma (namespace de rede vazio), para conferir a tela dele no terminal do
# Escritório com uma pasta de conta de teste (CLAUDE_CONFIG_DIR): não loga, não chama modelo, não manda nada.
exec unshare --map-current-user -n claude "$@"
