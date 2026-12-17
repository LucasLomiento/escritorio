// Ferramenta de teste: clica e digita num display X (o Xvfb dos testes). Uso:
//   xtest clique X Y [botao]   |   xtest texto "abc"   |   xtest tecla Return|Escape|shift+Tab ...
//   xtest arrastar X1 Y1 X2 Y2 (botão esquerdo, em passos)   |   xtest duplo X Y (clique duplo)
//   xtest tamanho L A (redimensiona as janelas do app, como um gerenciador de janelas faria)
//   xtest fechar (pede às janelas do app que fechem, como o atalho de fechar do gerenciador de janelas, o Super+W)
#include <X11/Xlib.h>
#include <X11/extensions/XTest.h>
#include <X11/keysym.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <unistd.h>
static void tecla(Display *d, KeySym ks, int shift) {
  KeyCode kc = XKeysymToKeycode(d, ks);
  KeyCode sh = XKeysymToKeycode(d, XK_Shift_L);
  if (shift) XTestFakeKeyEvent(d, sh, True, 0);
  XTestFakeKeyEvent(d, kc, True, 0); XTestFakeKeyEvent(d, kc, False, 0);
  if (shift) XTestFakeKeyEvent(d, sh, False, 0);
  XFlush(d); usleep(30000);
}
int main(int argc, char **argv) {
  Display *d = XOpenDisplay(NULL);
  if (!d || argc < 2) { fprintf(stderr, "uso: xtest clique X Y | texto T | tecla NOME\n"); return 1; }
  if (!strcmp(argv[1], "clique")) {
    int b = argc > 4 ? atoi(argv[4]) : 1;
    XTestFakeMotionEvent(d, -1, atoi(argv[2]), atoi(argv[3]), 0); XFlush(d); usleep(80000);
    XTestFakeButtonEvent(d, b, True, 0); XFlush(d); usleep(50000);
    XTestFakeButtonEvent(d, b, False, 0); XFlush(d);
  } else if (!strcmp(argv[1], "arrastar") && argc > 5) {
    int x1 = atoi(argv[2]), y1 = atoi(argv[3]), x2 = atoi(argv[4]), y2 = atoi(argv[5]);
    XTestFakeMotionEvent(d, -1, x1, y1, 0); XFlush(d); usleep(80000);
    XTestFakeButtonEvent(d, 1, True, 0); XFlush(d); usleep(60000);
    for (int i = 1; i <= 20; i++) {
      XTestFakeMotionEvent(d, -1, x1 + (x2 - x1) * i / 20, y1 + (y2 - y1) * i / 20, 0); XFlush(d); usleep(25000);
    }
    usleep(60000);
    XTestFakeButtonEvent(d, 1, False, 0); XFlush(d);
  } else if (!strcmp(argv[1], "apertar") && argc > 3) {
    // aperta o botão 1 no ponto e segura (para fotografar no meio de um arrasto)
    XTestFakeMotionEvent(d, -1, atoi(argv[2]), atoi(argv[3]), 0); XFlush(d); usleep(80000);
    XTestFakeButtonEvent(d, 1, True, 0); XFlush(d);
  } else if (!strcmp(argv[1], "largar")) {
    XTestFakeButtonEvent(d, 1, False, 0); XFlush(d);
  } else if (!strcmp(argv[1], "mover") && argc > 3) {
    XTestFakeMotionEvent(d, -1, atoi(argv[2]), atoi(argv[3]), 0); XFlush(d);
  } else if (!strcmp(argv[1], "duplo")) {
    XTestFakeMotionEvent(d, -1, atoi(argv[2]), atoi(argv[3]), 0); XFlush(d); usleep(80000);
    for (int i = 0; i < 2; i++) {
      XTestFakeButtonEvent(d, 1, True, 0); XFlush(d); usleep(30000);
      XTestFakeButtonEvent(d, 1, False, 0); XFlush(d); usleep(60000);
    }
  } else if (!strcmp(argv[1], "texto")) {
    for (const char *p = argv[2]; *p; p++) {
      char nome[2] = {*p, 0};
      KeySym ks; int sh = (*p >= 'A' && *p <= 'Z');
      switch (*p) {
        case ' ': ks = XK_space; break;
        case '.': ks = XK_period; break;
        case ',': ks = XK_comma; break;
        case '/': ks = XK_slash; break;
        case '-': ks = XK_minus; break;
        case '_': ks = XK_minus; sh = 1; break;
        case ':': ks = XK_semicolon; sh = 1; break;
        case '@': ks = XK_2; sh = 1; break;
        case '#': ks = XK_3; sh = 1; break;
        case '?': ks = XK_slash; sh = 1; break;
        case '!': ks = XK_1; sh = 1; break;
        default: ks = XStringToKeysym(nome);
      }
      tecla(d, ks, sh);
    }
  } else if (!strcmp(argv[1], "foco")) {
    // o que um gerenciador de janelas faria: foco do teclado na janela de cima, sob o ponteiro
    Window raiz, filho; int rx, ry, wx, wy; unsigned int m;
    XQueryPointer(d, DefaultRootWindow(d), &raiz, &filho, &rx, &ry, &wx, &wy, &m);
    if (filho) { XSetInputFocus(d, filho, RevertToParent, CurrentTime); XRaiseWindow(d, filho); }
    XFlush(d);
  } else if (!strcmp(argv[1], "tamanho") && argc > 3) {
    // o que um gerenciador de janelas faria: muda o tamanho das janelas de cima (as do app), no canto 0,0
    Window raiz, pai, *filhos; unsigned int n;
    if (XQueryTree(d, DefaultRootWindow(d), &raiz, &pai, &filhos, &n)) {
      for (unsigned int i = 0; i < n; i++) {
        XWindowAttributes at;
        if (XGetWindowAttributes(d, filhos[i], &at) && at.map_state == IsViewable && at.width > 50)
          XMoveResizeWindow(d, filhos[i], 0, 0, atoi(argv[2]), atoi(argv[3]));
      }
      if (filhos) XFree(filhos);
    }
    XFlush(d);
  } else if (!strcmp(argv[1], "fechar")) {
    // o que um gerenciador de janelas faria no atalho de fechar: o WM_DELETE_WINDOW para as janelas de cima
    Atom protocolos = XInternAtom(d, "WM_PROTOCOLS", False), apagar = XInternAtom(d, "WM_DELETE_WINDOW", False);
    Window raiz, pai, *filhos; unsigned int n;
    if (XQueryTree(d, DefaultRootWindow(d), &raiz, &pai, &filhos, &n)) {
      for (unsigned int i = 0; i < n; i++) {
        XWindowAttributes at;
        if (!XGetWindowAttributes(d, filhos[i], &at) || at.map_state != IsViewable || at.width <= 50) continue;
        XEvent ev; memset(&ev, 0, sizeof ev);
        ev.xclient.type = ClientMessage; ev.xclient.window = filhos[i]; ev.xclient.message_type = protocolos;
        ev.xclient.format = 32; ev.xclient.data.l[0] = apagar; ev.xclient.data.l[1] = CurrentTime;
        XSendEvent(d, filhos[i], False, NoEventMask, &ev);
      }
      if (filhos) XFree(filhos);
    }
    XFlush(d);
  } else if (!strcmp(argv[1], "tecla")) {
    // modificadores na frente: ctrl+, alt+, shift+ (em qualquer ordem)
    const char *k = argv[2];
    int ctrl = 0, alt = 0, shift = 0;
    for (;;) {
      if (!strncmp(k, "ctrl+", 5)) { ctrl = 1; k += 5; }
      else if (!strncmp(k, "alt+", 4)) { alt = 1; k += 4; }
      else if (!strncmp(k, "shift+", 6)) { shift = 1; k += 6; }
      else break;
    }
    KeyCode kc = XKeysymToKeycode(d, XStringToKeysym(k));
    KeyCode c = XKeysymToKeycode(d, XK_Control_L), a = XKeysymToKeycode(d, XK_Alt_L), s = XKeysymToKeycode(d, XK_Shift_L);
    if (ctrl) XTestFakeKeyEvent(d, c, True, 0);
    if (alt) XTestFakeKeyEvent(d, a, True, 0);
    if (shift) XTestFakeKeyEvent(d, s, True, 0);
    XTestFakeKeyEvent(d, kc, True, 0); XTestFakeKeyEvent(d, kc, False, 0);
    if (shift) XTestFakeKeyEvent(d, s, False, 0);
    if (alt) XTestFakeKeyEvent(d, a, False, 0);
    if (ctrl) XTestFakeKeyEvent(d, c, False, 0);
    XFlush(d); usleep(30000);
  }
  XCloseDisplay(d);
  return 0;
}
