#!/usr/bin/env python3
"""Uma barra falsa para testar o ícone da bandeja sem a barra de verdade: o StatusNotifierWatcher num D-Bus separado.

    B=target/teste/bandeja; mkdir -p $B
    dbus-daemon --config-file=ferramentas/dbus-teste.conf --address=unix:path=$PWD/$B/bus --fork --print-pid=3 3>$B/dbus.pid
    python3 ferramentas/bandeja-falsa.py unix:path=$PWD/$B/bus > $B/barra.log &
    DBUS_DEMO=unix:path=/mnt/repo/$B/bus ferramentas/demo/rodar.sh :146 target/release/escritorio-rs

Use a config de teste (sem <servicedir>): com a do sistema (`--session`), o app pede os portais e o barramento de
teste abre portais, chaveiro e gvfs de verdade. No fim, encerre pelo PID: o do dbus.pid (só a primeira linha) e o
da barra falsa ($! do python).

Anota no stdout cada ícone que se registra (o nome dele no barramento). Depois, com o gdbus, dá para ler o ícone e
clicar no menu dele: `gdbus call --address ... --dest <nome> --object-path /MenuBar
--method com.canonical.dbusmenu.GetLayout 0 -1 []`.
"""
import sys

from gi.repository import Gio, GLib

XML = """
<node>
  <interface name="org.kde.StatusNotifierWatcher">
    <method name="RegisterStatusNotifierItem"><arg name="service" type="s" direction="in"/></method>
    <method name="RegisterStatusNotifierHost"><arg name="service" type="s" direction="in"/></method>
    <property name="RegisteredStatusNotifierItems" type="as" access="read"/>
    <property name="IsStatusNotifierHostRegistered" type="b" access="read"/>
    <property name="ProtocolVersion" type="i" access="read"/>
    <signal name="StatusNotifierItemRegistered"><arg type="s"/></signal>
    <signal name="StatusNotifierItemUnregistered"><arg type="s"/></signal>
    <signal name="StatusNotifierHostRegistered"/>
  </interface>
</node>
"""

itens = []


def metodo(conn, remetente, caminho, interface, nome, params, chamada):
    servico = params.unpack()[0]
    if nome == "RegisterStatusNotifierItem":
        if servico.startswith("/"):
            servico = remetente + servico
        if servico not in itens:
            itens.append(servico)
        print("registrado", servico, flush=True)
        conn.emit_signal(None, caminho, interface, "StatusNotifierItemRegistered", GLib.Variant("(s)", (servico,)))
    chamada.return_value(None)


def propriedade(conn, remetente, caminho, interface, nome):
    return {
        "RegisteredStatusNotifierItems": GLib.Variant("as", itens),
        "IsStatusNotifierHostRegistered": GLib.Variant("b", True),
        "ProtocolVersion": GLib.Variant("i", 0),
    }[nome]


def main():
    conn = Gio.DBusConnection.new_for_address_sync(
        sys.argv[1],
        Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION,
        None,
        None,
    )
    no = Gio.DBusNodeInfo.new_for_xml(XML)
    conn.register_object("/StatusNotifierWatcher", no.interfaces[0], metodo, propriedade, None)
    Gio.bus_own_name_on_connection(conn, "org.kde.StatusNotifierWatcher", Gio.BusNameOwnerFlags.NONE, None, None)
    print("pronta", flush=True)
    GLib.MainLoop().run()


main()
